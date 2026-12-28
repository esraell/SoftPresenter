//! A run of a video whose pictures a decoder of the computer's own decodes ([`crate::chip`]):
//! FFmpeg only takes its access units out of the file, with their times (H.264 as FLV, HEVC
//! as an MPEG transport stream, which every FFmpeg writes HEVC into); one thread reads them,
//! another hands them to the decoder and puts each picture out at its time, as the pipe's
//! reader does for FFmpeg's own pictures.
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

use super::{Clock, Decoded, PlaneLayout, Room, Slot, quiet, trace, trace_picture, tracing};
use crate::Colours;
use crate::chip::Own;
use crate::flv::{Flv, Unit};
use crate::ts::Ts;

/// The decoders' names, as a video's decoder is named (`Direct::hardware`): a Raspberry
/// Pi 4's for H.264, and a Raspberry Pi 5's and 4's for HEVC.
pub(super) const CHIP: &str = "bcm2835-codec";
pub(super) const CHIP_HEVC: &str = "rpi-hevc-dec";

/// Which of the computer's own decoders a video's decoder is, if it is one.
pub(super) fn own(hardware: Option<&str>) -> Option<Own> {
    match hardware {
        Some(CHIP) => Some(Own::H264),
        Some(CHIP_HEVC) => Some(Own::Hevc),
        _ => None,
    }
}

impl Own {
    /// As the log names it.
    pub(super) fn words(self) -> &'static str {
        match self {
            Own::H264 => "H.264",
            Own::Hevc => "HEVC",
        }
    }
}

/// What FFmpeg adds to every time it gives (in seconds), so none is below zero: FLV has no
/// times before its start, and a video's first pictures are decoded before zero.
const OFFSET: f64 = 10.0;

/// How many access units wait between the two threads (at 60 a second, a quarter of a second).
const UNITS_AHEAD: usize = 16;

/// How long the decoder may take to give its first picture after its first access unit: a
/// decoder that gives none by then is taken to have failed, and FFmpeg decodes the video.
const FIRST_PICTURE_WITHIN: Duration = Duration::from_secs(5);

/// FFmpeg asked for a video's access units from `from` seconds (the file being read from `read`, see
/// [`super::read_from`]), untouched, with the file's own
/// times; for `limit` seconds of the file at most. For `own`'s decoder: H.264 as FLV, HEVC as
/// a transport stream, whose writer is told to leave the times as they are (it adds 1.4 s of
/// its own otherwise).
pub(super) fn command(
    ffmpeg: &Path,
    path: &Path,
    (from, read): (f64, f64),
    goes_round: bool,
    limit: Option<f64>,
    own: Own,
) -> Command {
    let mut command = quiet(ffmpeg);
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if goes_round {
        command.args(["-stream_loop", "-1"]);
    }
    // (The pictures from where the file is read to the start are left out here, as those between a
    // keyframe and any other start are. As an input option: as an output one it would count from the file's own times.)
    if let Some(limit) = limit {
        let limit = limit + (from - read);
        command.args(["-t", &format!("{limit:.6}")]);
    }
    if read > 0.0 {
        command.args(["-ss", &format!("{read:.3}")]);
    }
    command.args(["-copyts", "-i"]).arg(path).stdin(Stdio::null());
    command
        .args(["-map", "0:v:0", "-an", "-sn", "-dn", "-c:v", "copy"])
        .args(["-output_ts_offset", &format!("{OFFSET}")]);
    match own {
        Own::H264 => command.args(["-f", "flv"]),
        Own::Hevc => command.args(["-muxdelay", "0", "-muxpreload", "0", "-mpegts_copyts", "1", "-f", "mpegts"]),
    };
    command.arg("pipe:1").stdout(Stdio::piped()).stderr(Stdio::piped());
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
    /// See `Run::none_there`.
    pub(super) none_there: Arc<AtomicBool>,
    pub(super) clock: Arc<Clock>,
    pub(super) slot: Arc<Mutex<Slot>>,
    pub(super) pace: Arc<crate::pace::Pace>,
    pub(super) first: Arc<OnceLock<Instant>>,
    pub(super) heard_after: Option<Duration>,
    pub(super) sound_drives: bool,
    pub(super) from: f64,
    /// It begins later than the video's start (its start point).
    pub(super) later: bool,
    /// The video has given pictures before, in a run this one goes on from or another player.
    pub(super) has_played: bool,
    /// How long after its beginning the video's pictures end, where the file says.
    pub(super) left: Option<f64>,
    /// The file's own time of its start (ffprobe's `start_time`).
    pub(super) start: f64,
    pub(super) limit: Option<f64>,
    pub(super) looping: bool,
    pub(super) fps: f64,
    pub(super) colours: Colours,
    /// Which of the computer's own decoders decodes it.
    pub(super) own: Own,
    /// The video's decoder from its run before, if that left one; and where this run leaves
    /// its own.
    pub(super) kept: crate::chip::KeptDecoder,
}

/// Starts the run's two threads, reading FFmpeg's `out`; their handles go to `threads`.
pub(super) fn spawn(out: ChildStdout, then: Option<ChildStdout>, run: ChipRun, threads: &mut Vec<JoinHandle<()>>) {
    let (send, units) = sync_channel(UNITS_AHEAD);
    let out = BufReader::with_capacity(1 << 18, out);
    let stop = run.stop.clone();
    // For a second FFmpeg's units, which follow the first's (`super::joins_start`): where its
    // pictures' times start, and how far apart two pictures are, in milliseconds.
    let origin = ((OFFSET + run.start) * 1000.0).round() as i64;
    let (apart, from) = ((1000.0 / run.fps.max(1.0)).round() as i64, (run.from * 1000.0).round() as i64);
    let mut then = then.map(|then| BufReader::with_capacity(1 << 18, then));
    let own = run.own;
    // The access units, as FFmpeg gives them; ends at FFmpeg's end (or its pipe closed).
    threads.push(std::thread::spawn(move || {
        let mut flv = Units::new(out, own);
        flv.near(origin.saturating_add(from));
        // The latest picture's time so far, and what is added to a unit's time.
        let (mut latest, mut added) = (None::<i64>, 0);
        let mut starts = Starts::default();
        while !stop.load(Ordering::Relaxed) {
            match flv.next_unit() {
                Ok(Some(mut unit)) => {
                    unit.millis += added;
                    latest = Some(latest.map_or(unit.millis, |latest| latest.max(unit.millis)));
                    if own == Own::Hevc {
                        starts.mark(&mut unit);
                    }
                    if send.send(Ok(unit)).is_err() {
                        return;
                    }
                }
                // The second FFmpeg's follow, their times going on from the first's last.
                Ok(None) if then.is_some() => {
                    let Some(then) = then.take() else { return };
                    added = joined_times(latest, origin, from, apart);
                    flv = Units::new(then, own);
                    flv.near(origin);
                    starts.joins();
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

/// FFmpeg's access units out of the container each decoder's are asked in ([`command`]).
enum Units<R> {
    Flv(Flv<R>),
    Ts(Ts<R>),
}

impl<R: std::io::Read> Units<R> {
    fn new(from: R, own: Own) -> Units<R> {
        match own {
            Own::H264 => Units::Flv(Flv::new(from)),
            Own::Hevc => Units::Ts(Ts::new(from, hevc::is_key)),
        }
    }

    /// Says about when the first unit is shown, in milliseconds.
    fn near(&mut self, millis: i64) {
        match self {
            Units::Flv(flv) => flv.near(millis),
            Units::Ts(ts) => ts.near(millis),
        }
    }

    fn next_unit(&mut self) -> std::io::Result<Option<Unit>> {
        match self {
            Units::Flv(flv) => flv.next_unit(),
            Units::Ts(ts) => ts.next_unit(),
        }
    }
}

/// Marks the HEVC units a stream starts again at: the first of a second FFmpeg's, and the
/// first of each pass of one that goes round by itself (`-stream_loop`), which is the same
/// unit, byte for byte, as its first. Such a unit is given an end of sequence before it, so
/// the decoder shows what it still held of the pass before and takes the unit as a stream's
/// start: a stream may start with pictures predicted from ones before it (after a cut, or
/// part way in), which are not decoded there, and decoded at the join they would be made of
/// the wrong pictures. (H.264's decoder is the chip's firmware, which reads the stream
/// itself.) A unit that only happens to equal the first, in a video that stands still, costs
/// nothing seen: at most the few pictures of that kind after it are not shown, and those
/// are of the same still picture.
#[derive(Default)]
struct Starts {
    first: Option<Vec<u8>>,
    joined: bool,
}

impl Starts {
    fn joins(&mut self) {
        (self.first, self.joined) = (None, true);
    }

    fn mark(&mut self, unit: &mut Unit) {
        let again = self.first.as_ref().is_some_and(|first| *first == unit.bytes);
        if self.first.is_none() {
            self.first = Some(unit.bytes.clone());
        }
        if again || std::mem::take(&mut self.joined) {
            hevc::starts_again(&mut unit.bytes);
        }
    }
}

/// What the units' thread and the feeder read of an HEVC access unit: its NAL units' kinds.
/// (The decoder reads the rest: `sp_kms`'s.)
pub(super) mod hevc {
    /// An end of sequence, after a start code: the NAL unit of kind 36.
    const SEQUENCE_END: [u8; 6] = [0, 0, 0, 1, 36 << 1, 1];
    /// The kinds: slices are below 32, those a stream can start at are 16 to 23, a sequence
    /// parameter set is 33; below 16, the even ones are pictures no other of their layer is
    /// made from.
    const FIRST_KEY: u8 = 16;
    const LAST_KEY: u8 = 23;
    const AFTER_SLICES: u8 = 32;
    const SEQUENCE: u8 = 33;

    /// An access unit's NAL units (Annex B, each after a start code of three or four bytes),
    /// without their start codes.
    pub(super) fn nals(unit: &[u8]) -> impl Iterator<Item = &[u8]> {
        const START: [u8; 3] = [0, 0, 1];
        let after = |bytes: &[u8]| bytes.windows(3).position(|bytes| bytes == START);
        let mut rest = after(unit).map(|at| &unit[at + 3..]);
        std::iter::from_fn(move || {
            loop {
                let now = rest?;
                let to = after(now);
                let nal = &now[..to.unwrap_or(now.len())];
                rest = to.map(|to| &now[to + 3..]);
                // (A NAL unit never ends with a zero byte: those before a start code are the
                // start code's own.)
                let end = nal.iter().rposition(|byte| *byte != 0).map_or(0, |last| last + 1);
                if end > 0 {
                    return Some(&nal[..end]);
                }
            }
        })
    }

    /// A NAL unit's kind, and its temporal layer.
    fn kind(nal: &[u8]) -> Option<(u8, u8)> {
        let [first, second, ..] = nal else { return None };
        Some(((first >> 1) & 0x3f, (second & 7).saturating_sub(1)))
    }

    /// Whether a unit holds a picture a stream can start at.
    pub(super) fn is_key(unit: &[u8]) -> bool {
        nals(unit).filter_map(kind).any(|(kind, _)| (FIRST_KEY..=LAST_KEY).contains(&kind))
    }

    /// Whether no other picture is made from an access unit's: every slice of it is of a kind
    /// that says so of its own temporal layer, and that layer is the stream's highest
    /// (`top_layer`, from its sequence parameter set), which no other is made from.
    pub(super) fn is_unused(unit: &[u8], top_layer: Option<u8>) -> bool {
        let Some(top) = top_layer else { return false };
        let mut slices = nals(unit).filter_map(kind).filter(|(kind, _)| *kind < AFTER_SLICES).peekable();
        slices.peek().is_some() && slices.all(|(kind, layer)| kind < FIRST_KEY && kind % 2 == 0 && layer >= top)
    }

    /// The last sequence parameter set in an access unit.
    pub(super) fn sequence_of(unit: &[u8]) -> Option<&[u8]> {
        nals(unit).filter(|nal| kind(nal).is_some_and(|(kind, _)| kind == SEQUENCE)).last()
    }

    /// The highest temporal layer a sequence parameter set says its stream has.
    pub(super) fn top_layer(sequence: &[u8]) -> Option<u8> {
        sequence.get(2).map(|byte| (byte >> 1) & 7)
    }

    /// Puts an end of sequence before a unit.
    pub(super) fn starts_again(unit: &mut Vec<u8>) {
        unit.splice(0..0, SEQUENCE_END);
    }
}

/// What is added to the times of a second FFmpeg's units, which start at `origin`, so that
/// its first picture comes one picture's time (`apart`) after the first FFmpeg's `latest`: the
/// pictures' times go on as one stream's. (After no unit at all, from the place the run was
/// asked for, `from` past the origin.) All in milliseconds.
fn joined_times(latest: Option<i64>, origin: i64, from: i64, apart: i64) -> i64 {
    latest.map_or(from, |latest| latest + apart - origin)
}

struct Pictures {
    run: ChipRun,
}

/// How a run's picture thread ends.
enum End {
    /// The stream ended: after `shown` pictures.
    Stream(u64),
    /// The stream ended, and every picture of it was before the place asked for.
    Past,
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
        if matches!(end, End::Stream(_) | End::Past | End::Stopped)
            && let Ok(mut kept) = self.run.kept.lock()
        {
            *kept = decoder.take();
        }
        drop(decoder);
        // The reader stops at its next unit, and FFmpeg once its pipe is closed.
        drop(units);
        let ChipRun { hardware_failed, refused, stop, ended, ran_out, clock, limit, looping, own, later, left, .. } =
            self.run;
        let begun_past = matches!(end, End::Past);
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let shown = match end {
            End::Stopped => return,
            // From its start point, or with no picture yet to stand on: a run from its start is to
            // give one.
            End::Past
                if !looping
                    && self.run.from > 0.0
                    && (!later || !self.run.has_played && self.run.first.get().is_none()) =>
            {
                self.run.none_there.store(true, Ordering::Relaxed);
                return;
            }
            // Begun past its last picture, or in it, it is at its end, as if it had played there:
            // what is left of its sound, and its time, go on.
            End::Past if later && !looping => {
                clock.picture_is_out();
                if !self.run.sound_drives {
                    clock.start();
                }
                1
            }
            End::Past if later => {
                ran_out.store(true, Ordering::Relaxed);
                return;
            }
            End::Past => 0,
            End::Stream(shown) => shown,
            End::Refused(why) => {
                if tracing() {
                    trace(format!("the computer's own {} decoder did not take the video: {why}", own.words()));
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
                    trace(format!("the computer's own {} decoder stopped after {shown} pictures: {why}", own.words()));
                }
                hardware_failed.store(true, Ordering::Relaxed);
                return;
            }
        };
        if shown == 0 {
            // Not one picture to show (FFmpeg stopped at once): FFmpeg's own decoder is asked, and
            // says what's wrong, if anything is.
            hardware_failed.store(true, Ordering::Relaxed);
            return;
        }
        // The clock (and the sound) can still have part of the last picture left. And a video
        // paused on its last picture, or moved there paused, has ended only once it plays on.
        let limit = if begun_past { left } else { limit };
        while !stop.load(Ordering::Relaxed)
            && (clock.paused() || limit.is_some_and(|limit| clock.elapsed().is_none_or(|elapsed| elapsed < limit)))
        {
            let ms = if clock.paused() { 30 } else { 2 };
            std::thread::sleep(Duration::from_millis(ms));
        }
        // (Stopped to start it elsewhere or decoded otherwise: that is no end of the video.)
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if !looping {
            ended.store(true, Ordering::Relaxed);
        } else {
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
            None => match crate::chip::decoders(run.own).map(|decoders| decoders.open()) {
                Some(Ok(decoder)) => decoder,
                Some(Err(e)) if no_place(&e) => return End::Refused(e.to_string()),
                Some(Err(e)) => return End::Failed(0, format!("it could not be opened ({e})")),
                None => return End::Failed(0, "there is none".to_owned()),
            },
        };
        let decoder = holder.insert(opened);
        let mut changed = false;
        let end = self.decode(units, decoder, &mut changed);
        if changed || !matches!(end, End::Stream(_) | End::Past | End::Stopped) {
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
        let mut feeder = Feeder::new(run.own);
        let half = 0.5 / run.fps.max(1.0);
        let mut shown: u64 = 0;
        let mut decoded = false;
        // The time of the last picture the decoder gave, in milliseconds.
        let mut last = None;
        let mut second = Second::default();
        let feed = run.slot.lock().map_or(0, |slot| slot.feed);
        loop {
            if run.stop.load(Ordering::Relaxed) {
                return End::Stopped;
            }
            if let Err(why) = feeder.feed(decoder.as_mut(), units) {
                return feeder.failed(shown, why);
            }
            if tracing() {
                second.say(decoder.as_ref(), &feeder);
            }
            let picture = match decoder.picture() {
                Ok(Some(picture)) => picture,
                // The stream goes on with pictures laid out another way (`Feeder::changes`):
                // the decoder has given the last of those before, and another takes the rest.
                // Its buffers are of one size for good, and a display may still show one, so
                // they are not made again in place.
                Ok(None) if decoder.ended() && feeder.changes => {
                    *changed = true;
                    *decoder = match crate::chip::decoders(run.own).map(|decoders| decoders.open()) {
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
                // It ended by itself, with the stream still going on: whatever it took last, the
                // video isn't over.
                Ok(None) if decoder.ended() && !feeder.finished => {
                    return End::Failed(shown, "it ended before the video did".to_owned());
                }
                Ok(None) if decoder.ended() => {
                    return match feeder.stopped_short(last) {
                        Some(why) => End::Failed(shown, why),
                        None if shown == 0 && last.is_some() => End::Past,
                        None => End::Stream(shown),
                    };
                }
                Ok(None) if !decoded && feeder.first_fed.is_some_and(|fed| fed.elapsed() > FIRST_PICTURE_WITHIN) => {
                    return End::Failed(shown, format!("no picture came in {} s", FIRST_PICTURE_WITHIN.as_secs()));
                }
                Ok(None) => {
                    let waits = Instant::now();
                    if let Err(e) = decoder.wait(Duration::from_millis(4)) {
                        return End::Failed(shown, e.to_string());
                    }
                    second.for_decoder += waits.elapsed();
                    continue;
                }
                Err(e) => return End::Failed(shown, e.to_string()),
            };
            decoded = true;
            last = Some(picture.micros / 1000);
            second.came += 1;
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
            let (mut wait, mut known);
            loop {
                // (As it stands now: the sound, as it starts, says how far the clock is past
                // the sound handed over, and for which refreshes the pictures are put out.)
                (wait, known) = run.clock.picture_timing(run.heard_after, crate::live::shown_after(false));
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
                    return feeder.failed(shown, why);
                }
                std::thread::sleep(Duration::from_secs_f64(rest));
                second.for_time += Duration::from_secs_f64(rest);
            }
            if tracing() && shown.is_multiple_of(run.fps.round().max(1.0) as u64) {
                trace_picture(due, &run.clock, wait, run.heard_after);
            }
            let late = run.clock.elapsed().map_or(0.0, |now| (now - due - wait).max(0.0));
            let due_at = Instant::now().checked_sub(Duration::from_secs_f64(late)).unwrap_or_else(Instant::now);
            second.latest = second.latest.max(late);
            if shown > 1 {
                // (None is late while the wait isn't known.)
                feeder.keeps_up.came(if known { late } else { 0.0 }, run.fps, picture.micros / 1000);
            }
            if let Some(heard_after) = run.heard_after {
                crate::live::note_put_out_late(feed, late);
                // (Not of the run's first, which goes out before the clock starts.)
                if due > 0.0 {
                    let heard = heard_after.as_secs_f64() + run.clock.handed_behind().unwrap_or(0.0);
                    crate::live::note_heard_after_due(feed, heard - wait);
                }
            }
            run.pace.decoded();
            let (width, height, chroma_at) = (picture.width, picture.height, picture.chroma_at);
            // (A packed picture's room is the display's to read, whole.)
            let (len, layout) = match picture.packed {
                true => (usize::MAX, PlaneLayout::Packed),
                false => {
                    let len = chroma_at + crate::Planes::bytes(width, height) - width as usize * height as usize;
                    (len, PlaneLayout::Nv12At(chroma_at))
                }
            };
            let out = Decoded {
                width,
                height,
                bytes: Room::decoded(picture.room, len),
                planes: Some((layout, run.colours)),
                at: run.from + due,
                due: due_at,
            };
            if let Ok(mut slot) = run.slot.lock() {
                let replaced = slot.put_counted(out, &run.pace);
                feeder.keeps_up.put_out(replaced);
            }
            if shown == 1 {
                run.clock.picture_is_out();
            }
            let _ = run.first.set(Instant::now());
        }
    }
}

/// The sync trace's line for a second of the decoder's pictures: how many came, how long the
/// thread waited for the decoder with none ready and how long for the pictures' times, and how
/// late the latest was put out.
#[derive(Default)]
struct Second {
    since: Option<Instant>,
    came: u32,
    for_decoder: Duration,
    for_time: Duration,
    latest: f64,
}

impl Second {
    fn say(&mut self, decoder: &dyn crate::ChipDecoder, feeder: &Feeder) {
        let now = Instant::now();
        let since = *self.since.get_or_insert(now);
        let took = now.duration_since(since);
        if took < Duration::from_secs(1) {
            return;
        }
        let queued = decoder.queued().map_or(String::new(), |(units, pictures)| {
            format!("; the decoder holds {units} access units and has room for {pictures} pictures")
        });
        trace(
            format!(
                "sync decoder: {} pictures came in {:.2} s, the thread waited {:.0} ms for the decoder and {:.0} ms for \
             pictures' times; the latest was put out {:.1} ms after its time{queued}{}",
                self.came,
                took.as_secs_f64(),
                self.for_decoder.as_secs_f64() * 1000.0,
                self.for_time.as_secs_f64() * 1000.0,
                self.latest * 1000.0,
                if feeder.pending.is_some() { "; a unit waits for room in it" } else { "" },
            ) + &format!(
                "; {} units left out so far to keep up, {} times up to a key picture",
                feeder.keeps_up.count.0, feeder.keeps_up.count.1
            ),
        );
        *self = Second { since: Some(now), ..Second::default() };
    }
}

/// Whether an error says the decoder has no place for one more video: it decodes as many as
/// it can, or there is no memory for another's pictures. Nothing is wrong with it or with
/// the video.
fn no_place(error: &std::io::Error) -> bool {
    matches!(error.kind(), std::io::ErrorKind::ResourceBusy | std::io::ErrorKind::OutOfMemory)
}

/// Hands the decoder the access units read so far, as far as it takes them.
struct Feeder {
    own: Own,
    /// The decoder had no place for the video's pictures ([`no_place`]).
    refused: bool,
    /// An HEVC stream's highest temporal layer, as its sequence parameter set says.
    top_layer: Option<u8>,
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
    /// Which units the decoder is not given, while its pictures come after their times.
    keeps_up: KeepsUp,
    /// The latest time of the units the decoder took, in milliseconds.
    latest_fed: Option<i64>,
}

/// Pictures this far behind their times, in a stream with no unit that can be left out by
/// itself (or one where leaving those out has not been enough), are left out up to the next
/// key picture, in seconds; and so are pictures this far behind in any stream.
const JUMPS_BEHIND: f64 = 0.5;
const JUMPS_BEHIND_ANYWAY: f64 = 2.0;

/// How many units back a unit that can be left out by itself must have come for the stream to
/// count as having such units.
const UNUSED_WITHIN: u32 = 120;

/// Keeps a decoder's pictures with their times when it can't decode them all: a Raspberry
/// Pi 4's gives a 1080p60 video about 58 pictures a second while it decodes another video
/// too, and each picture then came later than the one before (0.8 s behind its sound after
/// 27 s). Decoding can't be made faster and the sound is never held, so the decoder is given
/// less: for each picture's time the pictures are behind (from half of one), one access unit
/// that no other picture is made from is left out, and its picture is never decoded (the one before stays
/// up for its time). A stream with no such units, once [`JUMPS_BEHIND`] behind, is left out
/// up to its next key picture instead: the picture stands until then, and is with its sound
/// from there.
#[derive(Default)]
struct KeepsUp {
    /// How many pictures' times after its own the last picture came out, to the nearest.
    behind: u32,
    /// The same in seconds.
    late: f64,
    /// The times of the units left out that the pictures coming out have not passed yet:
    /// their effect is still to come.
    left_out: std::collections::VecDeque<i64>,
    /// Everything is left out up to the next key picture.
    jumps: bool,
    /// How many units ago one came that could be left out by itself; `None` before any.
    unused_ago: Option<u32>,
    /// How large a share of the last pictures put out replaced one that nobody had taken
    /// (smoothed, 0 to 1), and whether that is most of them: the video is not seen, or the
    /// screens show a few of its pictures a second.
    untaken: f32,
    unseen: bool,
    /// The time of the key picture the units were left out up to: the pictures from before
    /// it, which the decoder still holds, come out as late as they were, and say nothing.
    after: Option<i64>,
    /// For the trace: how many were left out, and how many jumps were made.
    count: (u64, u64),
}

impl KeepsUp {
    /// A picture of the time `millis` came out `late` seconds after its time, of a video of
    /// `fps` pictures a second.
    fn came(&mut self, late: f64, fps: f64, millis: i64) {
        if self.jumps || self.after.is_some_and(|after| millis < after) {
            return;
        }
        self.after = None;
        self.late = late.max(0.0);
        // (From half a picture's time on: left until a whole one, the pictures stayed that
        // much later, 17 to 35 ms and more for a 60 fps video on a Raspberry Pi 4.)
        self.behind = (self.late * fps.max(1.0) + 0.5).floor().min(100_000.0) as u32;
        while self.left_out.front().is_some_and(|left| *left <= millis) {
            self.left_out.pop_front();
        }
    }

    /// A picture was put out; `replaced` when the one before it was never taken. A video most
    /// of whose pictures nobody takes (it is covered by another, as a slide's video under an
    /// announcement that fills the screen) has every unit left out that no other picture is
    /// made from: nothing seen changes, it is where it should be the moment it is seen again,
    /// and the decoder has that much more time for the videos that are seen. (A Raspberry
    /// Pi 4's decoder gave a 1080p60 video 52 to 58 pictures a second beside a covered 1080p30
    /// one decoded whole.)
    fn put_out(&mut self, replaced: bool) {
        self.untaken += (f32::from(u8::from(replaced)) - self.untaken) / 8.0;
        self.unseen = if self.unseen { self.untaken > 0.25 } else { self.untaken > 0.6 };
    }

    /// Whether the next unit, of the time `millis`, is left out: `key` for a key picture,
    /// `unused` for one no other picture is made from.
    fn leaves_out(&mut self, key: bool, unused: bool, millis: i64) -> bool {
        if key {
            if std::mem::take(&mut self.jumps) {
                self.after = Some(millis);
            }
            return false;
        }
        if self.jumps {
            self.count.0 += 1;
            return true;
        }
        self.unused_ago = if unused { Some(0) } else { self.unused_ago.map(|ago| ago.saturating_add(1)) };
        let has_unused = self.unused_ago.is_some_and(|ago| ago <= UNUSED_WITHIN);
        // (Counted without what was left out already: those pictures' times are made good
        // once the pictures coming out have passed them.)
        let owed = (self.behind as usize).saturating_sub(self.left_out.len());
        if self.late >= JUMPS_BEHIND_ANYWAY || (self.late >= JUMPS_BEHIND && !has_unused && owed > 0) {
            self.jumps = true;
            self.count = (self.count.0 + 1, self.count.1 + 1);
            self.left_out.clear();
            // (Nothing more is asked until a picture has come out after the jump.)
            (self.behind, self.late) = (0, 0.0);
            return true;
        }
        if unused && owed > 0 {
            self.left_out.push_back(millis);
            self.count.0 += 1;
            return true;
        }
        if unused && self.unseen {
            self.count.0 += 1;
            return true;
        }
        false
    }
}

/// Whether no other picture is made from an access unit's: every slice of it says so (its
/// NAL units of kinds 1 to 5, with the two bits that say whether it is referred to at 0).
fn is_unused(unit: &[u8]) -> bool {
    let mut slices =
        nal_units(unit).filter(|nal| nal.first().is_some_and(|first| (1..=5).contains(&(first & 0x1f)))).peekable();
    slices.peek().is_some() && slices.all(|nal| nal[0] & 0x60 == 0)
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
    fn new(own: Own) -> Feeder {
        Feeder {
            own,
            refused: false,
            top_layer: None,
            pending: None,
            finished: false,
            first_fed: None,
            sequence: None,
            changes: false,
            keeps_up: KeepsUp::default(),
            latest_fed: None,
        }
    }

    /// Why a decoder that has ended, its last picture of the time `last`, stopped in the middle
    /// of what it was given: its pictures end a second or more before the units it took do.
    /// `None` where they end together, as for a file cut short, which has only ended.
    fn stopped_short(&self, last: Option<i64>) -> Option<String> {
        let (last, fed) = (last? as f64 / 1000.0, self.latest_fed? as f64 / 1000.0);
        super::stopped_in_the_middle(last, Some(fed))
            .then(|| format!("it gave no pictures of the last {:.1} s it was handed", fed - last))
    }

    /// How the run ends after `feed` failed, saying `why`.
    fn failed(&self, shown: u64, why: String) -> End {
        if self.refused { End::Refused(why) } else { End::Failed(shown, why) }
    }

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
            let (unit, fresh) = match self.pending.take() {
                Some(unit) => (unit, false),
                None => match units.try_recv() {
                    Ok(Ok(unit)) => (unit, true),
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
            let sequence = match self.own {
                Own::H264 => sequence_of(&unit.bytes),
                Own::Hevc => hevc::sequence_of(&unit.bytes),
            };
            if let Some(sequence) = sequence.map(<[u8]>::to_vec) {
                let changes = self.sequence.as_ref().is_some_and(|before| *before != sequence);
                match self.own {
                    Own::H264 => unit.bytes = with_one_sequence(unit.bytes, &sequence),
                    Own::Hevc => self.top_layer = hevc::top_layer(&sequence),
                }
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
            // (Asked once of each unit, as it comes: not again of one that waited for room.)
            let unused = match self.own {
                Own::H264 => is_unused(&unit.bytes),
                Own::Hevc => hevc::is_unused(&unit.bytes, self.top_layer),
            };
            let jumping = self.keeps_up.jumps;
            if fresh && self.keeps_up.leaves_out(unit.key, unused, unit.millis) {
                continue;
            }
            // The key picture a jump ends at is where the HEVC stream starts again: the
            // pictures after it that are predicted from ones left out are not decoded.
            if fresh && jumping && unit.key && self.own == Own::Hevc {
                hevc::starts_again(&mut unit.bytes);
            }
            match decoder.feed(&unit.bytes, unit.millis * 1000) {
                Ok(true) => {
                    self.first_fed.get_or_insert_with(Instant::now);
                    self.latest_fed = self.latest_fed.max(Some(unit.millis));
                }
                Ok(false) => {
                    self.pending = Some(unit);
                    return Ok(());
                }
                Err(e) => {
                    self.refused = no_place(&e);
                    return Err(e.to_string());
                }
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
            let read = if from < 0.25 { 0.0 } else { from };
            command(Path::new("ffmpeg"), Path::new("clip.mp4"), (from, read), goes_round, limit, Own::H264)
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
        assert!(at(&limited, "-ss").is_none(), "a start is looked for only further in: {limited:?}");
        let near = args(0.1, false, Some(2.5));
        assert!(at(&near, "-ss").is_none() && near.windows(2).any(|pair| pair == ["-t", "2.600000"]), "{near:?}");
        // HEVC as a transport stream, its times left as they are.
        let hevc = command(Path::new("ffmpeg"), Path::new("clip.mp4"), (5.0, 5.0), false, None, Own::Hevc)
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert!(
            hevc.windows(2).any(|pair| pair == ["-f", "mpegts"]) && hevc.last().is_some_and(|last| last == "pipe:1")
        );
        assert!(hevc.windows(2).any(|pair| pair == ["-mpegts_copyts", "1"]));
        assert!(hevc.windows(2).any(|pair| pair == ["-muxdelay", "0"]));
        assert!(hevc.windows(2).any(|pair| pair == ["-output_ts_offset", "10"]));
        assert_eq!(plain.last().map(String::as_str), Some("pipe:1"));
    }

    /// An HEVC NAL unit of a kind in a temporal layer, after a start code of `zeros` zero
    /// bytes and a one.
    fn hevc_nal(zeros: usize, kind: u8, layer: u8, body: &[u8]) -> Vec<u8> {
        let mut nal = vec![0; zeros];
        nal.extend_from_slice(&[1, kind << 1, layer + 1]);
        nal.extend_from_slice(body);
        nal
    }

    #[test]
    fn an_hevc_units_kinds_are_read_after_start_codes_of_either_length() {
        // A sequence parameter set of three temporal layers, then a key picture's slice.
        let mut key = hevc_nal(3, 33, 0, &[0x04, 9]);
        key.extend(hevc_nal(3, 34, 0, &[7]));
        key.extend(hevc_nal(2, 19, 0, &[0xaf, 0x80]));
        let nals: Vec<&[u8]> = hevc::nals(&key).collect();
        assert_eq!(nals, [&[66, 1, 4, 9][..], &[68, 1, 7], &[38, 1, 0xaf, 0x80]]);
        assert!(hevc::is_key(&key));
        assert_eq!(hevc::sequence_of(&key), Some(&[66, 1, 4, 9][..]));
        assert_eq!(hevc::sequence_of(&key).and_then(hevc::top_layer), Some(2));
        assert!(!hevc::is_unused(&key, Some(0)));
        // A picture no other of its layer is made from is unused only in the top layer, and
        // only once the stream has said which that is.
        let low = hevc_nal(2, 0, 0, &[0x80]);
        let top = hevc_nal(2, 0, 2, &[0x80]);
        assert!(!hevc::is_key(&low));
        assert!(hevc::is_unused(&low, Some(0)) && !hevc::is_unused(&low, Some(2)) && !hevc::is_unused(&low, None));
        assert!(hevc::is_unused(&top, Some(2)));
        // One others are made from; and one of two slices, one of each kind.
        assert!(!hevc::is_unused(&hevc_nal(2, 1, 0, &[0x80]), Some(0)));
        let mut mixed = low.clone();
        mixed.extend(hevc_nal(2, 1, 0, &[0x80]));
        assert!(!hevc::is_unused(&mixed, Some(0)));
        // Nothing, bytes that hold no NAL unit, and a start code at the very end.
        assert_eq!(
            hevc::nals(&[]).count() + hevc::nals(&[0, 0, 0, 0, 5]).count() + hevc::nals(&[9, 0, 0, 1]).count(),
            0
        );
        assert!(!hevc::is_unused(&[], Some(0)) && !hevc::is_key(&[0, 0, 1, 38]));
    }

    #[test]
    fn an_hevc_stream_that_starts_again_is_told_so_with_an_end_of_sequence() {
        let unit = |bytes: Vec<u8>| Unit { bytes, millis: 0, key: true };
        let first = hevc_nal(3, 21, 0, &[1, 2, 3]);
        let other = hevc_nal(3, 1, 0, &[4, 5]);
        let ended = |bytes: &[u8]| [&[0, 0, 0, 1, 72, 1][..], bytes].concat();
        let mut starts = Starts::default();
        let marked = |starts: &mut Starts, bytes: &[u8]| {
            let mut unit = unit(bytes.to_vec());
            starts.mark(&mut unit);
            unit.bytes
        };
        // The first as it is; the same unit again is the next pass's first.
        assert_eq!(marked(&mut starts, &first), first);
        assert_eq!(marked(&mut starts, &other), other);
        assert_eq!(marked(&mut starts, &first), ended(&first));
        assert_eq!(marked(&mut starts, &other), other);
        // A second FFmpeg's first unit, whatever it is; then its own passes.
        starts.joins();
        assert_eq!(marked(&mut starts, &other), ended(&other));
        assert_eq!(marked(&mut starts, &first), first);
        assert_eq!(marked(&mut starts, &other), ended(&other));
        // The end of sequence reads as a NAL unit of its kind.
        assert_eq!(hevc::nals(&ended(&first)).next(), Some(&[72, 1][..]));
    }

    #[test]
    fn the_hevc_feeder_starts_the_stream_again_at_the_key_picture_a_jump_ends_at() {
        let (send, units) = sync_channel(8);
        let key = hevc_nal(3, 19, 0, &[0x80]);
        let between = hevc_nal(3, 1, 0, &[0x80]);
        for (bytes, key, millis) in [(&key, true, 0), (&between, false, 33), (&between, false, 66), (&key, true, 100)] {
            send.send(Ok(Unit { bytes: bytes.clone(), millis, key })).unwrap();
        }
        let mut feeder = Feeder::new(Own::Hevc);
        // Two seconds behind: everything is left out up to the next key picture.
        feeder.keeps_up.late = JUMPS_BEHIND_ANYWAY;
        let mut decoder = Noting::default();
        feeder.feed(&mut decoder, &units).unwrap();
        let mut again = key.clone();
        hevc::starts_again(&mut again);
        assert_eq!(decoder.fed, [key, again]);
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

    /// A decoder that gives a small picture for each unit.
    #[derive(Default)]
    struct Gives {
        times: std::collections::VecDeque<i64>,
        finished: bool,
    }

    struct Grey(Vec<u8>);

    impl crate::LentRoom for Grey {
        fn bytes(&self) -> &[u8] {
            &self.0
        }
        fn bytes_mut(&mut self) -> &mut [u8] {
            &mut self.0
        }
        fn number(&self) -> usize {
            0
        }
    }

    impl crate::ChipDecoder for Gives {
        fn feed(&mut self, _unit: &[u8], micros: i64) -> std::io::Result<bool> {
            self.times.push_back(micros);
            Ok(true)
        }
        fn finish(&mut self) -> std::io::Result<()> {
            self.finished = true;
            Ok(())
        }
        fn wait(&mut self, most: Duration) -> std::io::Result<()> {
            std::thread::sleep(most);
            Ok(())
        }
        fn picture(&mut self) -> std::io::Result<Option<crate::ChipPicture>> {
            let Some(micros) = self.times.pop_front() else { return Ok(None) };
            let room = Box::new(Grey(vec![128; crate::Planes::bytes(64, 36)]));
            Ok(Some(crate::ChipPicture { room, micros, width: 64, height: 36, chroma_at: 64 * 36, packed: false }))
        }
        fn ended(&self) -> bool {
            self.finished && self.times.is_empty()
        }
        fn again(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// While the system opens another sound output nobody takes a video's sound: its pictures go
    /// on without it after a second here too, begun at its start and past its last picture.
    #[test]
    fn a_start_on_the_computers_own_decoder_does_not_wait_for_the_sound_for_ever() {
        for (from, left) in [(0.0, None), (5.0, Some(0.05))] {
            let run = ChipRun {
                hardware_failed: Arc::default(),
                refused: Arc::default(),
                stop: Arc::default(),
                ended: Arc::default(),
                ran_out: Arc::default(),
                none_there: Arc::default(),
                clock: Arc::default(),
                slot: Arc::default(),
                pace: Arc::default(),
                first: Arc::default(),
                heard_after: None,
                sound_drives: true,
                from,
                later: from > 0.0,
                // (Begun past its last picture after it has played, with no picture of this run yet:
                // it ends there. One that has never played says "none there" and is begun again
                // from its start, so without `has_played` in that rule this case never ends.)
                has_played: from > 0.0,
                left,
                start: 0.0,
                limit: None,
                looping: false,
                fps: 30.0,
                colours: Colours { matrix: crate::Matrix::Bt709, full_range: false },
                own: Own::H264,
                kept: Arc::new(Mutex::new(Some(Box::new(Gives::default())))),
            };
            let (stop, ended, clock) = (run.stop.clone(), run.ended.clone(), run.clock.clone());
            let (send, units) = sync_channel(3);
            for n in 0..3 {
                let millis = (OFFSET * 1000.0) as i64 + n * 33;
                send.send(Ok(Unit { millis, ..unit_of(&[SMALL, PICTURE_SET, KEY]) })).unwrap();
            }
            drop(send);
            let began = Instant::now();
            let pictures = std::thread::spawn(move || Pictures { run }.go(units));
            while !pictures.is_finished() && began.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Relaxed);
            pictures.join().unwrap();
            assert!(ended.load(Ordering::Relaxed), "begun at {from} s, the pictures stand still for good");
            assert!(clock.has_picture() && clock.elapsed().is_some());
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

    /// A decoder that gives 58 pictures of 60 a second: one unit no other picture is made
    /// from is left out for each picture's time the pictures are behind, and no more
    /// while what was left out has still to show.
    #[test]
    fn a_unit_nothing_is_made_from_is_left_out_for_each_pictures_time_behind() {
        let mut keeps_up = KeepsUp::default();
        assert!(!keeps_up.leaves_out(false, true, 100), "in time: everything is decoded");
        keeps_up.came(0.007, 60.0, 50);
        assert!(!keeps_up.leaves_out(false, true, 117), "less than half a picture's time behind");
        keeps_up.came(0.012, 60.0, 67);
        assert!(!keeps_up.leaves_out(false, false, 133), "other pictures are made from this one");
        assert!(!keeps_up.leaves_out(true, false, 150), "a key picture never");
        assert!(keeps_up.leaves_out(false, true, 167));
        assert!(!keeps_up.leaves_out(false, true, 183), "one picture's time behind: one left out");
        // The pictures coming out have not reached the one left out: still nothing more.
        keeps_up.came(0.014, 60.0, 150);
        assert!(!keeps_up.leaves_out(false, true, 200));
        // Past it, and behind again by two.
        keeps_up.came(0.030, 60.0, 183);
        assert!(keeps_up.leaves_out(false, true, 217));
        assert!(keeps_up.leaves_out(false, true, 233));
        assert!(!keeps_up.leaves_out(false, true, 250));
        assert_eq!(keeps_up.count, (3, 0));
    }

    /// A stream whose every picture others are made from can only be left out up to its next
    /// key picture: once half a second behind. One with units to leave out is, only once it is
    /// two seconds behind.
    #[test]
    fn pictures_far_behind_are_left_out_up_to_the_next_key_picture() {
        let mut keeps_up = KeepsUp::default();
        keeps_up.came(0.3, 60.0, 0);
        assert!(!keeps_up.leaves_out(false, false, 17), "not yet half a second behind");
        keeps_up.came(0.6, 60.0, 17);
        assert!(keeps_up.leaves_out(false, false, 33));
        assert!(keeps_up.leaves_out(false, false, 50));
        assert!(keeps_up.leaves_out(false, true, 67));
        assert!(!keeps_up.leaves_out(true, false, 83), "the key picture is decoded");
        assert!(!keeps_up.leaves_out(false, false, 100), "and what follows it");
        // A picture from before the key picture comes out late still: not a second jump.
        keeps_up.came(0.7, 60.0, 17);
        assert!(!keeps_up.leaves_out(false, false, 117));
        keeps_up.came(0.0, 60.0, 83);
        keeps_up.came(0.6, 60.0, 100);
        assert!(keeps_up.leaves_out(false, false, 133), "behind again after it: another");
        assert_eq!(keeps_up.count, (4, 2));

        let mut keeps_up = KeepsUp::default();
        assert!(!keeps_up.leaves_out(false, true, 0));
        keeps_up.came(0.6, 60.0, 0);
        assert!(!keeps_up.leaves_out(false, false, 17), "units can be left out one by one: no jump");
        assert!(keeps_up.leaves_out(false, true, 33));
        assert!(!keeps_up.jumps);
        keeps_up.came(2.1, 60.0, 17);
        assert!(keeps_up.leaves_out(false, false, 50), "two seconds behind: up to the next key picture");
        assert!(keeps_up.jumps);
    }

    /// A video whose pictures nobody takes is decoded without the units nothing is made from,
    /// and whole again soon after its pictures are taken.
    #[test]
    fn a_video_nobody_takes_pictures_from_has_its_unused_units_left_out() {
        let mut keeps_up = KeepsUp::default();
        for _ in 0..4 {
            keeps_up.put_out(true);
        }
        assert!(!keeps_up.leaves_out(false, true, 0), "a few pictures not taken say nothing yet");
        for _ in 0..30 {
            keeps_up.put_out(true);
        }
        assert!(keeps_up.leaves_out(false, true, 17));
        assert!(!keeps_up.leaves_out(false, false, 33), "other pictures are made from this one");
        assert!(!keeps_up.leaves_out(true, false, 50));
        for _ in 0..30 {
            keeps_up.put_out(false);
        }
        assert!(!keeps_up.leaves_out(false, true, 67), "taken again: decoded whole");
    }

    /// A 20 s video at 60 pictures a second, opened 13 s in: its last picture is at 19.983 s,
    /// and the first of the same video from its start, which follows, is given 20.000 s.
    #[test]
    fn a_second_ffmpegs_pictures_go_on_from_the_firsts_last() {
        let origin = 10_000;
        let added = joined_times(Some(origin + 19_983), origin, 13_000, 17);
        assert_eq!(origin + added, origin + 20_000);
        assert_eq!(joined_times(None, origin, 13_000, 17), 13_000, "after no picture: from the place asked for");
    }

    /// FFmpeg itself, asked as a run asks it but with the times 14 s before each container's
    /// clock starts again (as a background that has gone round for a day, or for weeks): the
    /// 30 s video's pictures come one after another, none back at 0.
    #[test]
    fn ffmpegs_times_go_on_past_the_end_of_each_containers_clock() {
        let Some(ffmpeg) = super::super::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: its times past a container's clock weren't read");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-long-times-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (own, codec, offset) in [(Own::Hevc, "libx265", 95_430), (Own::H264, "libx264", 2_147_470)] {
            let clip = dir.join(format!("{codec}.mp4"));
            let made = Command::new(&ffmpeg)
                .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=30"])
                .args(["-c:v", codec, "-preset", "ultrafast", "-bf", "2", "-pix_fmt", "yuv420p"])
                .arg(&clip)
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            if !made {
                crate::skipped(&format!("this FFmpeg has no {codec}: its times past the clock weren't read"));
                continue;
            }
            let asked = command(&ffmpeg, &clip, (0.0, 0.0), false, None, own);
            let mut args: Vec<std::ffi::OsString> = asked.get_args().map(Into::into).collect();
            let at = args.iter().position(|arg| arg == "-output_ts_offset").expect("an offset");
            args[at + 1] = offset.to_string().into();
            let said = Command::new(&ffmpeg).args(&args).stdin(Stdio::null()).output().expect("FFmpeg runs");
            assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
            let mut units = Units::new(&said.stdout[..], own);
            let mut millis: Vec<i64> =
                std::iter::from_fn(|| units.next_unit().expect("read")).map(|unit| unit.millis).collect();
            millis.sort_unstable();
            assert_eq!(millis.len(), 900, "{codec}");
            assert_eq!(millis[0], offset * 1000, "{codec}");
            assert!(millis.windows(2).all(|two| (32..=35).contains(&(two[1] - two[0]))), "{codec}: {millis:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_unit_is_one_nothing_is_made_from_when_all_its_slices_say_so() {
        const UNUSED: &[u8] = &[0x01, 3];
        const DELIMITER: &[u8] = &[0x09, 0xf0];
        assert!(is_unused(&unit_of(&[DELIMITER, UNUSED, UNUSED]).bytes));
        assert!(!is_unused(&unit_of(&[DELIMITER, UNUSED, BETWEEN]).bytes));
        assert!(!is_unused(&unit_of(&[SMALL, PICTURE_SET, KEY]).bytes));
        assert!(!is_unused(&unit_of(&[DELIMITER]).bytes), "no slice at all");
    }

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
        let mut feeder = Feeder::new(Own::H264);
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
