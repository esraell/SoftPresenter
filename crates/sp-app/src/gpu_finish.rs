//! When the graphics finish each picture handed to them, for the log: only where they draw in
//! software, and only with `SOFTPRESENTER_TRACE_GPU` set. There all of them (the screens', the
//! preview's, the operator's window's, the thumbnails') stand in one line, seconds long, and
//! nothing else says whose pictures fill it. Everywhere else [`handed`] looks at one flag.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use sp_render::wgpu;

/// How often the graphics are asked how far they have got while something is unfinished: how
/// exact the times said are.
const LOOK: Duration = Duration::from_millis(5);
/// How long they are asked for after the last picture handed over, at most.
const LOOK_FOR: Duration = Duration::from_secs(60);

static ON: AtomicBool = AtomicBool::new(false);
static HANDED: AtomicU64 = AtomicU64::new(0);
static FINISHED: AtomicU64 = AtomicU64::new(0);
/// When the last one finished.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// The graphics that draw were chosen, at the start or after they were lost.
pub fn chosen(software: bool) {
    let asked = crate::testing_aids::any_copy_var("SOFTPRESENTER_TRACE_GPU").is_some_and(|asked| asked.trim() != "0");
    ON.store(software && asked, Ordering::Relaxed);
}

/// `what` has just been handed to the graphics: the log is told when they finish it.
pub fn handed(device: &wgpu::Device, queue: &wgpu::Queue, what: &'static str) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let number = HANDED.fetch_add(1, Ordering::AcqRel) + 1;
    let at = Instant::now();
    queue.on_submitted_work_done(move || {
        let now = Instant::now();
        FINISHED.fetch_add(1, Ordering::AcqRel);
        let before = LAST.lock().unwrap_or_else(PoisonError::into_inner).replace(now);
        crate::applog::event("gpu", &words(what, number, at, before, now));
    });
    // Nobody else may ask the graphics for a while (after the last picture of a Clear, say).
    static ASKER: OnceLock<Sender<wgpu::Device>> = OnceLock::new();
    let asker = ASKER.get_or_init(|| {
        let (tell, told) = channel::<wgpu::Device>();
        let asks = move || {
            for device in told {
                let until = Instant::now() + LOOK_FOR;
                while FINISHED.load(Ordering::Acquire) < HANDED.load(Ordering::Acquire) && Instant::now() < until {
                    if device.poll(wgpu::PollType::Poll).is_err() {
                        break;
                    }
                    std::thread::sleep(LOOK);
                }
            }
        };
        // (With no thread to be had, the times are as exact as the app's own asking.)
        let _ = std::thread::Builder::new().name("gpu finish".to_owned()).spawn(asks);
        tell
    });
    let _ = asker.send(device.clone());
}

/// The log's line for one: how long it stood in line and was worked on, and how long the
/// graphics were at it alone (since it was handed over, or since they finished the one before).
fn words(what: &str, number: u64, at: Instant, before: Option<Instant>, now: Instant) -> String {
    let began = before.map_or(at, |before| before.max(at));
    let ms = |since: Instant| now.saturating_duration_since(since).as_secs_f64() * 1000.0;
    format!("finished no. {number}, {what}: {:.0} ms after it was handed over, {:.0} ms on it alone", ms(at), ms(began))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_tells_the_wait_in_line_from_the_work() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // Handed over at 100, behind one that was finished at 1100; finished at 1400.
        let line = words("a thumbnail", 7, at(100), Some(at(1100)), at(1400));
        assert_eq!(line, "finished no. 7, a thumbnail: 1300 ms after it was handed over, 300 ms on it alone");
        // Nothing before it, or nothing since it was handed over: all of it was its own.
        for before in [None, Some(at(50))] {
            let line = words("a thumbnail", 8, at(100), before, at(1400));
            assert!(line.ends_with("1300 ms after it was handed over, 1300 ms on it alone"), "{line}");
        }
    }
}
