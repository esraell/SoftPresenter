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
    pub(super) drained: JoinHandle<()>,
    pub(super) first_error: Arc<Mutex<String>>,
    pub(super) problem: Arc<Mutex<Option<String>>>,
    pub(super) hardware_failed: Arc<AtomicBool>,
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
    pub(super) size: (u32, u32),
    pub(super) colours: Colours,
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
    Stopped,
}

impl Pictures {
    fn go(self, units: Receiver<Result<Unit, String>>) {
        let end = self.pictures(&units);
        let ChipRun {
            drained, first_error, problem, hardware_failed, stop, ended, ran_out, clock, limit, looping, ..
        } = self.run;
        let (shown, why) = match end {
            End::Stopped => return,
            End::Stream(shown) => (shown, None),
            End::Failed(shown, why) => (shown, Some(why)),
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if shown == 0 {
            // Not one picture: the decoder couldn't take the video (FFmpeg itself would have
            // said why it stopped). FFmpeg's own decoder is asked instead, as for a hardware
            // decoder that fails to start; it says what's wrong with the file, if anything is.
            let _ = drained.join();
            if let Some(why) =
                why.or_else(|| first_error.lock().ok().map(|said| said.clone()).filter(|said| !said.is_empty()))
                && tracing()
            {
                trace(format!("chip decoder gave no picture: {why}"));
            }
            hardware_failed.store(true, Ordering::Relaxed);
            return;
        }
        if let Some(why) = why
            && let Ok(mut problem) = problem.lock()
        {
            *problem = Some(format!("The computer's own H.264 decoder stopped part way: {why}"));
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
    fn pictures(&self, units: &Receiver<Result<Unit, String>>) -> End {
        let run = &self.run;
        let mut decoder = match crate::chip::decoders().map(|decoders| decoders.open(run.size)) {
            Some(Ok(decoder)) => decoder,
            Some(Err(e)) => return End::Failed(0, format!("it could not be opened ({e})")),
            None => return End::Failed(0, "there is none".to_owned()),
        };
        let mut feeder = Feeder { pending: None, finished: false, first_fed: None };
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
                Ok(None) if decoder.ended() => return End::Stream(shown),
                Ok(None) if !decoded && feeder.first_fed.is_some_and(|fed| fed.elapsed() > FIRST_PICTURE_WITHIN) => {
                    return End::Failed(0, format!("no picture came in {} s", FIRST_PICTURE_WITHIN.as_secs()));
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
            if let Ok(mut slot) = run.slot.lock()
                && slot.put(out)
            {
                run.pace.replaced_untaken();
            }
            if shown == 1 {
                run.picture_out.store(true, Ordering::Release);
            }
            let _ = run.first.set(Instant::now());
        }
    }
}

/// Hands the decoder the access units read so far, as far as it takes them.
struct Feeder {
    /// A unit it had no room for.
    pending: Option<Unit>,
    finished: bool,
    /// When it was given its first.
    first_fed: Option<Instant>,
}

impl Feeder {
    fn feed(
        &mut self,
        decoder: &mut dyn crate::ChipDecoder,
        units: &Receiver<Result<Unit, String>>,
    ) -> Result<(), String> {
        loop {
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
}
