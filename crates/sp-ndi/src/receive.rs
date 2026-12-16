//! Finding NDI sources on the network and receiving their pictures, on threads of their own:
//! nothing here waits on NDI or the network on the thread that asks. The NDI runtime is the one
//! [`crate::installed`] looks for and sending opens, found the same way.
//!
//! A receiver asks NDI for the newest picture and hands it to a function of the caller's, which
//! copies what it wants and returns; the picture is freed straight after. Nothing is queued, so
//! what is shown is never older than the one picture being handled.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::runtime;

/// One received picture, lent for the length of the call it is handed to.
pub use runtime::{Asked, AudioRef as Audio, Layout, VideoRef as Video};

/// What a [`Finder`] is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinderState {
    Starting,
    /// Looking; `sources` is what it has found so far.
    Looking,
    /// It could not start (no runtime, say), in plain words.
    Failed(String),
}

#[derive(Default)]
struct FinderShared {
    sources: Mutex<Vec<String>>,
    state: Mutex<Option<FinderState>>,
    stop: AtomicBool,
    again: AtomicBool,
}

/// Looks for NDI sources on the network while it is held. Dropping it stops looking.
pub struct Finder {
    shared: Arc<FinderShared>,
    _thread: JoinHandle<()>,
}

impl Finder {
    pub fn start() -> Finder {
        let shared = Arc::new(FinderShared::default());
        let own = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("ndi-find".to_owned())
            .spawn(move || find_loop(&own))
            .unwrap_or_else(|_| std::thread::spawn(|| {}));
        Finder { shared, _thread: thread }
    }

    /// The sources found, as NDI names them (`"COMPUTER (Source)"`), in order. Never waits.
    pub fn sources(&self) -> Vec<String> {
        self.shared.sources.lock().map(|sources| sources.clone()).unwrap_or_default()
    }

    pub fn state(&self) -> FinderState {
        self.shared.state.lock().ok().and_then(|state| state.clone()).unwrap_or(FinderState::Starting)
    }

    /// Starts looking afresh, as if the finder had just been made.
    pub fn look_again(&self) {
        self.shared.again.store(true, Ordering::Relaxed);
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn find_loop(shared: &FinderShared) {
    let set_state = |now: FinderState| {
        if let Ok(mut state) = shared.state.lock() {
            *state = Some(now);
        }
    };
    let runtime = match runtime::get() {
        Ok(runtime) => runtime,
        Err(problem) => return set_state(FinderState::Failed(problem)),
    };
    while !shared.stop.load(Ordering::Relaxed) {
        let finder = match runtime::Finder::new(runtime) {
            Ok(finder) => finder,
            Err(problem) => return set_state(FinderState::Failed(problem)),
        };
        set_state(FinderState::Looking);
        if let Ok(mut sources) = shared.sources.lock() {
            sources.clear();
        }
        loop {
            // A short wait, so a stop or a look again is noticed within a moment.
            let changed = finder.wait(250);
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            if shared.again.swap(false, Ordering::Relaxed) {
                break;
            }
            if changed {
                let mut found = finder.sources();
                found.sort();
                if let Ok(mut sources) = shared.sources.lock() {
                    *sources = found;
                }
            }
        }
    }
}

/// What an [`Incoming`] is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IncomingState {
    /// Looking for the runtime and connecting.
    Starting,
    /// Connected to something that is sending.
    Receiving,
    /// No longer connected: the source went away, or never answered.
    Waiting,
    /// It could not start, in plain words.
    Failed(String),
}

struct IncomingShared {
    state: Mutex<IncomingState>,
    stop: AtomicBool,
    /// The pictures received and dropped, as NDI counts them, read about once a second.
    pictures: Mutex<Option<(u64, u64)>>,
}

/// How often a receiver asks NDI for its counts of pictures.
const COUNT_EVERY: Duration = Duration::from_millis(500);

/// One source's pictures, received on a thread of its own while this is held. Dropping it lets
/// the source go.
pub struct Incoming {
    shared: Arc<IncomingShared>,
}

impl Incoming {
    /// Starts receiving `source` (an NDI name as the finder gives it): the full stream, or with
    /// `light` the sender's lighter one. `on_video` is called on the receiver's thread with each
    /// picture as it arrives, and should only copy what it needs and return; pictures that arrive
    /// while it works are not kept.
    pub fn start(source: &str, light: bool, on_video: impl FnMut(&Video<'_>) + Send + 'static) -> Incoming {
        Self::start_inner(source, light, Asked::Rgba, on_video, None)
    }

    /// Starts receiving the full stream including sound.
    pub fn start_with_audio(
        source: &str,
        on_video: impl FnMut(&Video<'_>) + Send + 'static,
        on_audio: impl FnMut(&Audio<'_>) + Send + 'static,
    ) -> Incoming {
        Self::start_with_audio_as(source, Asked::Rgba, on_video, on_audio)
    }

    /// Starts receiving the full stream including sound, its pictures as `asked` says.
    pub fn start_with_audio_as(
        source: &str,
        asked: Asked,
        on_video: impl FnMut(&Video<'_>) + Send + 'static,
        on_audio: impl FnMut(&Audio<'_>) + Send + 'static,
    ) -> Incoming {
        Self::start_inner(source, false, asked, on_video, Some(Box::new(on_audio)))
    }

    fn start_inner(
        source: &str,
        light: bool,
        asked: Asked,
        mut on_video: impl FnMut(&Video<'_>) + Send + 'static,
        mut on_audio: Option<Box<runtime::OnAudio>>,
    ) -> Incoming {
        let shared = Arc::new(IncomingShared {
            state: Mutex::new(IncomingState::Starting),
            stop: AtomicBool::new(false),
            pictures: Mutex::new(None),
        });
        let own = Arc::clone(&shared);
        let source = source.to_owned();
        let set_state = move |own: &IncomingShared, now: IncomingState| {
            if let Ok(mut state) = own.state.lock()
                && *state != now
            {
                *state = now;
            }
        };
        let _ = std::thread::Builder::new().name("ndi-receive".to_owned()).spawn(move || {
            let receiver = runtime::get()
                .and_then(|runtime| runtime::Receiver::new(runtime, &source, light, on_audio.is_some(), asked));
            let receiver = match receiver {
                Ok(receiver) => receiver,
                Err(problem) => return set_state(&own, IncomingState::Failed(problem)),
            };
            let mut counted = std::time::Instant::now();
            while !own.stop.load(Ordering::Relaxed) {
                if counted.elapsed() >= COUNT_EVERY {
                    counted = std::time::Instant::now();
                    if let Ok(mut pictures) = own.pictures.lock() {
                        *pictures = receiver.pictures();
                    }
                }
                match receiver.capture(100, &mut on_video, on_audio.as_deref_mut()) {
                    runtime::Captured::Video => set_state(&own, IncomingState::Receiving),
                    runtime::Captured::Audio => {}
                    runtime::Captured::Nothing | runtime::Captured::Error => {
                        if receiver.connections() <= 0 {
                            set_state(&own, IncomingState::Waiting);
                        } else {
                            // Connected, with nothing yet: wait without spinning.
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    }
                }
            }
        });
        Incoming { shared }
    }

    pub fn state(&self) -> IncomingState {
        self.shared.state.lock().map_or(IncomingState::Waiting, |state| state.clone())
    }

    /// The pictures received and dropped since it connected, as NDI counts them; `None` until
    /// it has counted, and with a runtime that doesn't count.
    pub fn pictures(&self) -> Option<(u64, u64)> {
        *self.shared.pictures.lock().ok()?
    }

    /// One that receives nothing and starts nothing, not even NDI's runtime: for tests of what
    /// holds a receiver, on a computer whose network mustn't be touched.
    pub fn idle() -> Incoming {
        let state = Mutex::new(IncomingState::Starting);
        Incoming { shared: Arc::new(IncomingShared { state, stop: AtomicBool::new(true), pictures: Mutex::new(None) }) }
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Needs the NDI runtime and a few seconds of discovery on this computer's own network, so
    /// it is run by hand: `cargo test -p sp-ndi -- --ignored a_source_sent`.
    #[test]
    #[ignore = "needs the NDI runtime and the network"]
    fn a_source_sent_here_is_found_received_and_lost() {
        if !crate::installed() {
            return;
        }
        let name = format!("sp-ndi-test-{}", std::process::id());
        let sender = crate::NdiOutput::start(&name).expect("starts");
        let finder = Finder::start();
        let began = Instant::now();
        let found = loop {
            if let Some(found) = finder.sources().into_iter().find(|n| n.ends_with(&format!("({name})"))) {
                break found;
            }
            assert!(began.elapsed() < Duration::from_secs(15), "the source is never found");
            std::thread::sleep(Duration::from_millis(100));
        };
        let seen = Arc::new(Mutex::new((0u32, 0u32, 0u32)));
        let into = Arc::clone(&seen);
        let incoming = Incoming::start(&found, false, move |video| {
            if let Ok(mut seen) = into.lock() {
                *seen = (seen.0 + 1, video.width, video.height);
            }
        });
        let began = Instant::now();
        while seen.lock().unwrap().0 == 0 {
            // A source sends only while someone watches, and then what it is handed.
            sender.show(64, 36, vec![200; 64 * 36 * 4], crate::Sent::Opaque);
            assert!(began.elapsed() < Duration::from_secs(15), "no picture arrives");
            std::thread::sleep(Duration::from_millis(50));
        }
        let (count, width, height) = *seen.lock().unwrap();
        assert!(count > 0 && (width, height) == (64, 36));
        drop(incoming);
    }

    /// Measures, by hand, how NDI itself paces a source's sends (`clock_video`): how long a
    /// send takes by itself, straight after another, and some milliseconds after a picture sent
    /// again a turn late, at 59.94 a second with a receiver watching in this same program.
    /// What the source's own rule for sending again rests on:
    /// `cargo test -p sp-ndi -- --ignored --nocapture how_ndi_paces`.
    #[test]
    #[ignore = "needs the NDI runtime and the network"]
    fn how_ndi_paces_a_sources_sends_is_said() {
        let Ok(runtime) = crate::runtime::get() else { return };
        let rate = crate::Rate::R59_94;
        let name = format!("sp-ndi-pacing-{}", std::process::id());
        let source = crate::runtime::Source::new(runtime, &name, rate).expect("starts");
        let finder = Finder::start();
        let began = Instant::now();
        let found = loop {
            if let Some(found) = finder.sources().into_iter().find(|n| n.ends_with(&format!("({name})"))) {
                break found;
            }
            assert!(began.elapsed() < Duration::from_secs(15), "the source is never found");
            std::thread::sleep(Duration::from_millis(100));
        };
        let incoming = Incoming::start(&found, false, |_| {});
        let (w, h) = (1920u32, 1080u32);
        // Two pictures that differ, with something in them to compress.
        let picture = |shift: usize| -> Vec<u8> {
            (0..w as usize * h as usize * 4).map(|i| ((i / 4 + shift * 97) % 251) as u8).collect()
        };
        let pictures = [picture(0), picture(1)];
        let began = Instant::now();
        while source.receivers().unwrap_or(0) == 0 {
            source.send(w, h, &pictures[0], false);
            assert!(began.elapsed() < Duration::from_secs(15), "nobody ever watches");
        }
        let ms = |took: Duration| took.as_secs_f64() * 1000.0;
        let until = |at: Instant| {
            while Instant::now() < at {
                std::hint::spin_loop();
            }
        };
        // One send begun at `at`: when it began and when it returned.
        let send = |at: Instant, which: usize| {
            until(at);
            let began = Instant::now();
            source.send(w, h, &pictures[which % 2], false);
            (began, Instant::now())
        };
        let rest = || std::thread::sleep(Duration::from_millis(200));
        let frame = rate.frame();
        println!("one picture's time: {:.2} ms", ms(frame));
        for _ in 0..5 {
            rest();
            let (began, ended) = send(Instant::now(), 0);
            println!("by itself: took {:.1} ms", ms(ended - began));
        }
        for after in [2.0, 5.0, 10.0, 14.0, 18.0, 25.0, 33.4] {
            for _ in 0..3 {
                rest();
                let (first, first_ended) = send(Instant::now(), 0);
                let (began, ended) = send(first + Duration::from_secs_f64(after / 1000.0), 1);
                println!(
                    "{after} ms after another began (which took {:.1}): began {:.1} after, took {:.1}, returned {:.1} \
                     after the first began",
                    ms(first_ended - first),
                    ms(began - first),
                    ms(ended - began),
                    ms(ended - first)
                );
            }
        }
        // As the source does now: a new picture, the same again two turns after its send
        // returned, and the next new one some milliseconds after that.
        for after in [0.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0] {
            for _ in 0..3 {
                rest();
                let (_, new_ended) = send(Instant::now(), 0);
                let (again, again_ended) = send(new_ended + frame * 2, 0);
                let (began, ended) = send(again + Duration::from_secs_f64(after / 1000.0), 1);
                println!(
                    "sent again two turns on (took {:.1}), next new one handed {after} ms after that began: began \
                     {:.1} after, took {:.1}; {:.1} ms between the two new ones",
                    ms(again_ended - again),
                    ms(began - again),
                    ms(ended - began),
                    ms(ended - new_ended)
                );
            }
        }
        // One after another with no wait, and one every two turns.
        for (what, every) in [("no wait", Duration::ZERO), ("two turns", frame * 2), ("one turn", frame)] {
            rest();
            let start = Instant::now();
            let mut took = Vec::new();
            let mut at = start;
            for index in 0..120 {
                let (began, ended) = send(at, index);
                took.push(ended - began);
                at = if every.is_zero() { ended } else { at + every };
            }
            let all = Instant::now() - start;
            took.sort();
            println!(
                "120 sends, {what} between them: {:.1} a second; a send took {:.1} ms least, {:.1} middle, {:.1} most",
                120.0 / all.as_secs_f64(),
                ms(took[0]),
                ms(took[60]),
                ms(took[119])
            );
        }
        drop(incoming);
    }

    /// Testing aid: SOFTPRESENTER_NDI_WATCH=NAME or NAME:SECONDS watches the source on the
    /// network whose name holds NAME (a SoftPresenter screen sent over NDI, say) for that many
    /// seconds (20 without), as a receiver does, and says how its pictures arrived: how many,
    /// how many of them differed from the one before, and how long the waits between them were.
    /// For measuring by hand what a receiver sees while the sender's windows are held up:
    /// `SOFTPRESENTER_NDI_WATCH="Stream" cargo test -p sp-ndi -- --ignored --nocapture a_named_source`.
    #[test]
    #[ignore = "needs the NDI runtime, the network and a source to watch"]
    fn a_named_source_is_watched_and_how_its_pictures_arrive_is_said() {
        let Ok(asked) = std::env::var("SOFTPRESENTER_NDI_WATCH") else { return };
        let (name, seconds) = match asked.rsplit_once(':') {
            Some((name, seconds)) if seconds.trim().parse::<f32>().is_ok() => (name, seconds.trim().parse().unwrap()),
            _ => (asked.as_str(), 20.0),
        };
        let finder = Finder::start();
        let began = Instant::now();
        let found = loop {
            if let Some(found) = finder.sources().into_iter().find(|source| source.contains(name)) {
                break found;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "no source named {name:?}: {:?}", finder.sources());
            std::thread::sleep(Duration::from_millis(100));
        };
        // When each picture arrived, and a sum of some of its pixels to tell a new one by.
        let seen: Arc<Mutex<Vec<(Instant, u64)>>> = Arc::default();
        let into = Arc::clone(&seen);
        let incoming = Incoming::start(&found, false, move |video| {
            let rows = video.rows;
            let sum =
                rows.iter().step_by(1009).fold(0u64, |sum, byte| sum.wrapping_mul(31).wrapping_add(u64::from(*byte)));
            if let Ok(mut seen) = into.lock() {
                seen.push((Instant::now(), sum));
            }
        });
        let began = Instant::now();
        while seen.lock().unwrap().is_empty() {
            assert!(began.elapsed() < Duration::from_secs(30), "no picture arrives from {found:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs_f32(seconds));
        drop(incoming);
        let seen = seen.lock().unwrap().clone();
        let ms = |took: Duration| took.as_secs_f64() * 1000.0;
        let gaps: Vec<Duration> = seen.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
        let new: Vec<Instant> = seen.windows(2).filter(|pair| pair[1].1 != pair[0].1).map(|pair| pair[1].0).collect();
        let longest = gaps.iter().max().copied().unwrap_or_default();
        let over = |than: f64| gaps.iter().filter(|gap| ms(**gap) > than).count();
        let mut sorted = gaps.clone();
        sorted.sort();
        let middle = sorted.get(sorted.len() / 2).copied().unwrap_or_default();
        println!(
            "watched {found:?} for {seconds} s: {} pictures arrived ({:.1} a second), {} of them new; waits between \
             pictures: middle {:.1} ms, longest {:.1} ms, {} over 50 ms, {} over 67 ms, {} over 100 ms, {} over 500 ms",
            seen.len(),
            seen.len() as f64 / f64::from(seconds),
            new.len(),
            ms(middle),
            ms(longest),
            over(50.0),
            over(67.0),
            over(100.0),
            over(500.0),
        );
    }
}
