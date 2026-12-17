//! A run of a video whose pictures a decoder of the computer's own decodes ([`crate::chip`]):
//! FFmpeg only takes its access units out of the file, as FLV with their times; one thread
//! reads them, another hands them to the decoder and puts each picture out at its time, as
//! the pipe's reader does for FFmpeg's own pictures.
//!
//! Each picture's time is its own (the file's, through FFmpeg's `-copyts`), not counted: a run
//! from part way in starts at the key picture before that place (FFmpeg can't start a copy
//! anywhere else), and the decoder's pictures before it are let go unseen.

use std::io::BufReader;
use std::path::Path;
use std::process::{ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Clock, Decoded, PlaneLayout, Room, Slot, picture_wait, quiet, trace, trace_picture, tracing};
use crate::Colours;
use crate::flv::{Flv, Unit};

/// The decoder's name, as a video's decoder is named (`Direct::hardware`).
pub(super) const CHIP: &str = "bcm2835-codec";

/// What FFmpeg adds to every time it gives (in seconds), so none is below zero: FLV has no
/// times before its start, and a video's first pictures are decoded before zero.
const OFFSET: f64 = 10.0;

/// How many access units wait between the two threads (at 60 a second, a quarter of a second).
const UNITS_AHEAD: usize = 16;

/// How long the decoder may take to give its first picture after its first access unit: a
/// decoder that gives none by then is taken to have failed, and FFmpeg decodes the video.
const FIRST_PICTURE_WITHIN: Duration = Duration::from_secs(5);

/// FFmpeg asked for a video's access units from `from` seconds, untouched, with the file's own
/// times; for `limit` seconds of the file at most.
pub(super) fn command(ffmpeg: &Path, path: &Path, from: f64, goes_round: bool, limit: Option<f64>) -> Command {
    let mut command = quiet(ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if goes_round {
        command.args(["-stream_loop", "-1"]);
    }
    // (As an input option: as an output one it would count from the file's own times.)
    if let Some(limit) = limit {
        command.args(["-t", &format!("{limit:.6}")]);
    }
    command.args(["-ss", &format!("{from:.3}"), "-copyts", "-i"]).arg(path).stdin(Stdio::null());
    command
        .args(["-map", "0:v:0", "-an", "-sn", "-dn", "-c:v", "copy"])
        .args(["-output_ts_offset", &format!("{OFFSET}"), "-f", "flv", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// What a run's picture thread is given, as the pipe's reader is (see `Direct::start_at`).
pub(super) struct ChipRun {
    pub(super) hardware_failed: Arc<AtomicBool>,
    /// With `hardware_failed`: the decoder had no place for the video (it decodes as many as
    /// it can already), which says nothing about the video or its kind.
    pub(super) refused: Arc<AtomicBool>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) ended: Arc<AtomicBool>,
    pub(super) ran_out: Arc<AtomicBool>,
    pub(super) clock: Arc<Clock>,
    pub(super) slot: Arc<Mutex<Slot>>,
    pub(super) pace: Arc<crate::pace::Pace>,
    pub(super) first: Arc<OnceLock<Instant>>,
    pub(super) picture_out: Arc<AtomicBool>,
    pub(super) heard_after: Option<Duration>,
    pub(super) sound_drives: bool,
    pub(super) from: f64,
    /// The file's own time of its start (ffprobe's `start_time`).
    pub(super) start: f64,
    pub(super) limit: Option<f64>,
    pub(super) looping: bool,
    pub(super) fps: f64,
    pub(super) colours: Colours,
    /// The video's decoder from its run before, if that left one; and where this run leaves
    /// its own.
    pub(super) kept: crate::chip::KeptDecoder,
}

/// Starts the run's two threads, reading FFmpeg's `out`; their handles go to `threads`.
pub(super) fn spawn(out: ChildStdout, run: ChipRun, threads: &mut Vec<JoinHandle<()>>) {
    let (send, units) = sync_channel(UNITS_AHEAD);
    let out = BufReader::with_capacity(1 << 18, out);
    let stop = run.stop.clone();
    // The access units, as FFmpeg gives them; ends at FFmpeg's end (or its pipe closed).
    threads.push(std::thread::spawn(move || {
        let mut flv = Flv::new(out);
        while !stop.load(Ordering::Relaxed) {
            match flv.next_unit() {
                Ok(Some(unit)) => {
                    if send.send(Ok(unit)).is_err() {
                        return;
                    }
                }
                Ok(None) => return,
                Err(e) => {
                    let _ = send.send(Err(e.to_string()));
                    return;
                }
            }
        }
    }));
    let run = Pictures { run };
    threads.push(std::thread::spawn(move || run.go(units)));
}

struct Pictures {
    run: ChipRun,
}

/// How a run's picture thread ends.
enum End {
    /// The stream ended: after `shown` pictures.
    Stream(u64),
    /// The decoder couldn't go on, after `shown` pictures.
    Failed(u64, String),
    /// The decoder had no place for the video.
    Refused(String),
    Stopped,
}

impl Pictures {
    fn go(self, units: Receiver<Result<Unit, String>>) {
        let mut decoder = None;
        let end = self.pictures(&units, &mut decoder);
        // The decoder is left for the video's next run (a seek, or its going round), unless
        // it failed or the pictures changed their layout on the way (`pictures`).
        if matches!(end, End::Stream(_) | End::Stopped)
            && let Ok(mut kept) = self.run.kept.lock()
        {
            *kept = decoder.take();
        }
        drop(decoder);
        // The reader stops at its next unit, and FFmpeg once its pipe is closed.
        drop(units);
        let ChipRun { hardware_failed, refused, stop, ended, ran_out, clock, limit, looping, .. } = self.run;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let shown = match end {
            End::Stopped => return,
            End::Stream(shown) => shown,
            End::Refused(why) => {
                if tracing() {
                    trace(format!("the computer's own H.264 decoder did not take the video: {why}"));
                }
                refused.store(true, Ordering::Relaxed);
                hardware_failed.store(true, Ordering::Relaxed);
                return;
            }
            End::Failed(shown, why) => {
                // The decoder couldn't take the video, or couldn't go on with it: FFmpeg's own
                // decoder is asked instead, from where the video is (see `start_again_from`),
                // as for a graphics chip's decoder that fails to start. It says what's wrong
                // with the file, if anything is.
                if tracing() {
                    trace(format!("the computer's own H.264 decoder stopped after {shown} pictures: {why}"));
                }
                hardware_failed.store(true, Ordering::Relaxed);
                return;
            }
        };
        if shown == 0 {
            // Not one picture to show (FFmpeg stopped at once, or the place asked for is past
            // the last): FFmpeg's own decoder is asked, and says what's wrong, if anything is.
            hardware_failed.store(true, Ordering::Relaxed);
            return;
        }
        if let Some(limit) = limit {
            // The clock (and the sound) can still have part of the last picture left.
            while !stop.load(Ordering::Relaxed) && clock.elapsed().is_none_or(|elapsed| elapsed < limit) {
                let ms = if clock.paused() { 30 } else { 2 };
                std::thread::sleep(Duration::from_millis(ms));
            }
        }
        if !looping {
            ended.store(true, Ordering::Relaxed);
        } else if !stop.load(Ordering::Relaxed) {
            ran_out.store(true, Ordering::Relaxed);
        }
    }

    /// Decodes and puts out the run's pictures until the stream ends, the decoder fails, or
    /// the run is stopped.
    ///
    /// The decoder is the one the video's run before left, made ready again, when there is
    /// one: opened anew beside it (the closed one's last picture is still shown), it would be
    /// one more than the video had, and a Raspberry Pi 4's firmware runs two. It is put in
    /// `holder`, and stays there for whoever keeps it for the next run; taken out where it
    /// must not be used again.
    fn pictures(
        &self,
        units: &Receiver<Result<Unit, String>>,
        holder: &mut Option<Box<dyn crate::ChipDecoder>>,
    ) -> End {
        let run = &self.run;
        let kept = run.kept.lock().ok().and_then(|mut kept| kept.take());
        let again = kept.and_then(|mut decoder| match decoder.again() {
            Ok(()) => Some(decoder),
            Err(e) => {
                if tracing() {
                    trace(format!("the video's decoder could not be used again ({e}): another is opened"));
                }
                None
            }
        });
        let opened = match again {
            Some(decoder) => decoder,
            None => match crate::chip::decoders().map(|decoders| decoders.open()) {
                Some(Ok(decoder)) => decoder,
                Some(Err(e)) if e.kind() == std::io::ErrorKind::ResourceBusy => return End::Refused(e.to_string()),
                Some(Err(e)) => return End::Failed(0, format!("it could not be opened ({e})")),
                None => return End::Failed(0, "there is none".to_owned()),
            },
        };
        let decoder = holder.insert(opened);
        let mut changed = false;
        let end = self.decode(units, decoder, &mut changed);
        if changed || !matches!(end, End::Stream(_) | End::Stopped) {
            *holder = None;
        }
        end
    }

    /// [`Pictures::pictures`] with the decoder; `changed` when another was opened on the way.
    fn decode(
        &self,
        units: &Receiver<Result<Unit, String>>,
        decoder: &mut Box<dyn crate::ChipDecoder>,
        changed: &mut bool,
    ) -> End {
        let run = &self.run;
        let mut feeder = Feeder::default();
        let half = 0.5 / run.fps.max(1.0);
        let mut shown: u64 = 0;
        let mut decoded = false;
        loop {
            if run.stop.load(Ordering::Relaxed) {
                return End::Stopped;
            }
            if let Err(why) = feeder.feed(decoder.as_mut(), units) {
                return End::Failed(shown, why);
            }
            let picture = match decoder.picture() {
                Ok(Some(picture)) => picture,
                // The stream goes on with pictures laid out another way (`Feeder::changes`):
                // the decoder has given the last of those before, and another takes the rest.
                // Its buffers are of one size for good, and a display may still show one, so
                // they are not made again in place.
                Ok(None) if decoder.ended() && feeder.changes => {
                    *changed = true;
                    *decoder = match crate::chip::decoders().map(|decoders| decoders.open()) {
                        Some(Ok(decoder)) => decoder,
                        Some(Err(e)) => return End::Failed(shown, format!("it could not be opened again ({e})")),
                        None => return End::Failed(shown, "there is none".to_owned()),
                    };
                    feeder.goes_on();
                    // The new decoder is given as long for its first picture as the first was.
                    decoded = false;
                    if tracing() {
                        trace(format!("the video's pictures change after {shown}: another decoder takes the rest"));
                    }
                    continue;
                }
                Ok(None) if decoder.ended() => return End::Stream(shown),
                Ok(None) if !decoded && feeder.first_fed.is_some_and(|fed| fed.elapsed() > FIRST_PICTURE_WITHIN) => {
                    return End::Failed(shown, format!("no picture came in {} s", FIRST_PICTURE_WITHIN.as_secs()));
                }
                Ok(None) => {
                    if let Err(e) = decoder.wait(Duration::from_millis(4)) {
                        return End::Failed(shown, e.to_string());
                    }
                    continue;
                }
                Err(e) => return End::Failed(shown, e.to_string()),
            };
            decoded = true;
            // Its place in the video, and how long after the run's start it is due.
            let place = picture.micros as f64 / 1e6 - OFFSET - run.start;
            let after = place - run.from;
            if shown == 0 && after < -half {
                // Decoded from the key picture before the place asked for: not shown.
                continue;
            }
            if run.limit.is_some_and(|limit| after >= limit - half) {
                return End::Stream(shown);
            }
            // The first is put out at once, before the clock starts (as the pipe's first is).
            let due = if shown == 0 { 0.0 } else { after.max(0.0) };
            shown += 1;
            if !run.sound_drives {
                run.clock.start();
            }
            let wait = picture_wait(run.heard_after, run.clock.handed_behind(), crate::live::shown_after(false));
            loop {
                if run.stop.load(Ordering::Relaxed) {
                    return End::Stopped;
                }
                let now = run.clock.elapsed();
                let rest = match now {
                    _ if due <= 0.0 => break,
                    Some(now) if now + 0.002 >= due + wait => break,
                    Some(_) if run.clock.paused() => 0.03,
                    Some(now) => (due + wait - now).min(0.004),
                    None => 0.005,
                };
                // The decoder is kept fed while the picture waits for its time.
                if let Err(why) = feeder.feed(decoder.as_mut(), units) {
                    return End::Failed(shown, why);
                }
                std::thread::sleep(Duration::from_secs_f64(rest));
            }
            if tracing() && shown.is_multiple_of(run.fps.round().max(1.0) as u64) {
                trace_picture(due, &run.clock, wait, run.heard_after);
            }
            let late = run.clock.elapsed().map_or(0.0, |now| (now - due - wait).max(0.0));
            let due_at = Instant::now().checked_sub(Duration::from_secs_f64(late)).unwrap_or_else(Instant::now);
            run.pace.decoded();
            let (width, height, chroma_at) = (picture.width, picture.height, picture.chroma_at);
            let len = chroma_at + crate::Planes::bytes(width, height) - width as usize * height as usize;
            let out = Decoded {
                width,
                height,
                bytes: Room::decoded(picture.room, len),
                planes: Some((PlaneLayout::Nv12At(chroma_at), run.colours)),
                at: run.from + due,
                due: due_at,
            };
            if let Ok(mut slot) = run.slot.lock() {
                slot.put_counted(out, &run.pace);
            }
            if shown == 1 {
                run.picture_out.store(true, Ordering::Release);
            }
            let _ = run.first.set(Instant::now());
        }
    }
}

/// Hands the decoder the access units read so far, as far as it takes them.
#[derive(Default)]
struct Feeder {
    /// A unit it had no room for.
    pending: Option<Unit>,
    finished: bool,
    /// When it was given its first.
    first_fed: Option<Instant>,
    /// The stream's sequence parameter set (what says how its pictures are laid out), as last
    /// read.
    sequence: Option<Vec<u8>>,
    /// A unit came with another sequence parameter set (a video joined from two sizes): it
    /// waits in `pending`, the decoder was told its stream has ended, and nothing more is fed
    /// until another decoder takes the rest (`goes_on`). A decoder handed the new set itself
    /// stops with the pictures before the change still in it.
    changes: bool,
}

/// An access unit's NAL units (Annex B, each after a four-byte start code, as `Flv` writes
/// them), without their start codes.
fn nal_units(unit: &[u8]) -> impl Iterator<Item = &[u8]> {
    const START: [u8; 4] = [0, 0, 0, 1];
    let mut rest = unit;
    std::iter::from_fn(move || {
        loop {
            let from = rest.windows(4).position(|bytes| bytes == START)? + 4;
            let after = &rest[from..];
            let to = after.windows(4).position(|bytes| bytes == START).unwrap_or(after.len());
            rest = &after[to..];
            if to > 0 {
                return Some(&after[..to]);
            }
        }
    })
}

/// Whether a NAL unit is a sequence parameter set.
fn is_sequence(nal: &[u8]) -> bool {
    nal.first().is_some_and(|first| first & 0x1f == 7)
}

/// The last sequence parameter set in an access unit: the one its pictures are decoded with
/// (a file's own comes first, and one in the stream after it).
fn sequence_of(unit: &[u8]) -> Option<&[u8]> {
    nal_units(unit).filter(|nal| is_sequence(nal)).last()
}

/// An access unit with one sequence parameter set, `sequence`, where it has several: a file
/// joined from two sizes says the first size's with every key picture (it is the file's own),
/// and the second size's after it in the stream. A decoder given both would take each key
/// picture after the join for two changes of size.
fn with_one_sequence(unit: Vec<u8>, sequence: &[u8]) -> Vec<u8> {
    if nal_units(&unit).filter(|nal| is_sequence(nal)).all(|nal| nal == sequence) {
        return unit;
    }
    let mut kept = Vec::with_capacity(unit.len());
    for nal in nal_units(&unit).filter(|nal| !is_sequence(nal) || *nal == sequence) {
        kept.extend_from_slice(&[0, 0, 0, 1]);
        kept.extend_from_slice(nal);
    }
    kept
}

impl Feeder {
    /// Another decoder takes the stream from the unit that waits.
    fn goes_on(&mut self) {
        self.changes = false;
        self.finished = false;
        self.first_fed = None;
    }

    fn feed(
        &mut self,
        decoder: &mut dyn crate::ChipDecoder,
        units: &Receiver<Result<Unit, String>>,
    ) -> Result<(), String> {
        loop {
            if self.changes {
                return Ok(());
            }
            let unit = match self.pending.take() {
                Some(unit) => unit,
                None => match units.try_recv() {
                    Ok(Ok(unit)) => unit,
                    Ok(Err(why)) => return Err(why),
                    Err(TryRecvError::Empty) => return Ok(()),
                    Err(TryRecvError::Disconnected) => {
                        if !self.finished {
                            self.finished = true;
                            decoder.finish().map_err(|e| e.to_string())?;
                        }
                        return Ok(());
                    }
                },
            };
            let mut unit = unit;
            if let Some(sequence) = sequence_of(&unit.bytes).map(<[u8]>::to_vec) {
                let changes = self.sequence.as_ref().is_some_and(|before| *before != sequence);
                unit.bytes = with_one_sequence(unit.bytes, &sequence);
                self.sequence = Some(sequence);
                if changes {
                    // The pictures change here (most often their size; a set that differs in
                    // anything is taken for one, which costs a decoder opened for nothing).
                    // This decoder gets no more, and gives what it has; the unit waits for
                    // the next one.
                    self.pending = Some(unit);
                    self.changes = true;
                    if !self.finished {
                        self.finished = true;
                        decoder.finish().map_err(|e| e.to_string())?;
                    }
                    return Ok(());
                }
            }
            match decoder.feed(&unit.bytes, unit.millis * 1000) {
                Ok(true) => {
                    self.first_fed.get_or_insert_with(Instant::now);
                }
                Ok(false) => {
                    self.pending = Some(unit);
                    return Ok(());
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_access_units_are_asked_for_with_the_files_own_times_and_an_input_limit() {
        let args = |from: f64, goes_round: bool, limit: Option<f64>| {
            command(Path::new("ffmpeg"), Path::new("clip.mp4"), from, goes_round, limit)
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let plain = args(5.0, false, None);
        let at = |args: &[String], what: &str| args.iter().position(|arg| arg == what);
        let input = at(&plain, "-i").expect("an input");
        assert!(at(&plain, "-ss").is_some_and(|ss| ss < input) && at(&plain, "-copyts").is_some());
        assert!(plain.windows(2).any(|pair| pair == ["-c:v", "copy"]));
        assert!(plain.windows(2).any(|pair| pair == ["-f", "flv"]));
        assert!(plain.windows(2).any(|pair| pair == ["-output_ts_offset", "10"]));
        assert!(at(&plain, "-stream_loop").is_none() && at(&plain, "-t").is_none());
        let limited = args(0.0, true, Some(2.5));
        let input = at(&limited, "-i").expect("an input");
        assert!(at(&limited, "-t").is_some_and(|t| t < input), "the limit reads less of the file: {limited:?}");
        assert!(at(&limited, "-stream_loop").is_some_and(|looped| looped < input));
    }

    /// A decoder that notes what it is fed and ends when told to.
    #[derive(Default)]
    struct Noting {
        fed: Vec<Vec<u8>>,
        finished: bool,
    }

    impl crate::ChipDecoder for Noting {
        fn feed(&mut self, unit: &[u8], _micros: i64) -> std::io::Result<bool> {
            self.fed.push(unit.to_vec());
            Ok(true)
        }
        fn finish(&mut self) -> std::io::Result<()> {
            self.finished = true;
            Ok(())
        }
        fn wait(&mut self, _most: Duration) -> std::io::Result<()> {
            Ok(())
        }
        fn picture(&mut self) -> std::io::Result<Option<crate::ChipPicture>> {
            Ok(None)
        }
        fn ended(&self) -> bool {
            self.finished
        }
    }

    fn unit_of(nals: &[&[u8]]) -> Unit {
        let bytes = nals.iter().flat_map(|nal| [&[0, 0, 0, 1][..], nal].concat()).collect();
        Unit { bytes, millis: 0, key: true }
    }

    const SMALL: &[u8] = &[0x67, 1, 2];
    const LARGE: &[u8] = &[0x67, 9, 9, 9];
    const PICTURE_SET: &[u8] = &[0x68, 5];
    const KEY: &[u8] = &[0x65, 7, 7];
    const BETWEEN: &[u8] = &[0x41, 3];

    #[test]
    fn an_access_units_nal_units_are_found_between_its_start_codes() {
        let unit = unit_of(&[SMALL, PICTURE_SET, KEY]);
        assert_eq!(nal_units(&unit.bytes).collect::<Vec<_>>(), [SMALL, PICTURE_SET, KEY]);
        assert_eq!(sequence_of(&unit.bytes), Some(SMALL));
        assert_eq!(sequence_of(&unit_of(&[SMALL, LARGE, KEY]).bytes), Some(LARGE), "the last one counts");
        assert_eq!(sequence_of(&unit_of(&[BETWEEN]).bytes), None);
        assert_eq!(nal_units(&[1, 2, 3]).count(), 0);
        // One set is left as it is; of two, only the one decoded with stays.
        assert_eq!(with_one_sequence(unit.bytes.clone(), SMALL), unit.bytes);
        let both = unit_of(&[SMALL, PICTURE_SET, LARGE, KEY]).bytes;
        assert_eq!(with_one_sequence(both, LARGE), unit_of(&[PICTURE_SET, LARGE, KEY]).bytes);
    }

    /// A stream joined from two sizes: the first decoder is fed up to the change and told the
    /// stream has ended, and nothing more until another takes the rest, from the unit with the
    /// new size, which says only that size from there on.
    #[test]
    fn a_change_of_the_pictures_size_ends_one_decoder_and_the_next_takes_the_rest() {
        let (send, units) = std::sync::mpsc::sync_channel(8);
        let stream = [
            unit_of(&[SMALL, PICTURE_SET, KEY]),
            unit_of(&[BETWEEN]),
            unit_of(&[SMALL, PICTURE_SET, KEY]),
            unit_of(&[SMALL, PICTURE_SET, LARGE, KEY]),
            unit_of(&[BETWEEN]),
            unit_of(&[SMALL, PICTURE_SET, LARGE, KEY]),
        ];
        for unit in stream {
            send.send(Ok(unit)).unwrap();
        }
        let mut feeder = Feeder::default();
        let mut first = Noting::default();
        feeder.feed(&mut first, &units).unwrap();
        assert_eq!(first.fed.len(), 3, "the same set again changes nothing");
        assert!(first.finished && feeder.changes);
        // Until another decoder takes over, nothing is fed.
        feeder.feed(&mut first, &units).unwrap();
        assert_eq!(first.fed.len(), 3);

        feeder.goes_on();
        let mut second = Noting::default();
        feeder.feed(&mut second, &units).unwrap();
        let large_key = unit_of(&[PICTURE_SET, LARGE, KEY]).bytes;
        assert_eq!(second.fed, [large_key.clone(), unit_of(&[BETWEEN]).bytes, large_key]);
        assert!(!second.finished && !feeder.changes);
        // The stream's end is told to the decoder that has it then.
        drop(send);
        feeder.feed(&mut second, &units).unwrap();
        assert!(second.finished);
    }
}
