//! The system telling the app to stop, on a Mac and Linux: SIGTERM, which systemd sends a
//! service at `systemctl stop`, a restart and a shut-down of the computer. (A Mac's log-out, restart and shut-down, and the Dock's
//! Quit, come through the window library instead, and Windows' through the window: see
//! `App::leave_at_once` and `App::leave_for_session_end`.)
//!
//! Left alone, the signal ends a program where it stands: the last second's changes were lost,
//! and the next start said the run had crashed or been closed from outside. Here it is one more
//! event of the app's loop ([`AppEvent::Stop`]), which saves and stops as at any end the system
//! makes (`App::leave_as_told`), and nobody is asked anything.
//!
//! Nothing of the app runs inside the signal: its handler (`sp_winapi::stop_signal`) writes a byte
//! to a socket, and a thread waits for that. The programs the app starts don't take the handler over.
//!
//! - **While the app starts** nothing has been changed and no loop answers yet (a message may even
//!   be open): the run is noted as ended, and the signal does what it always did. A start that has
//!   gone on for [`HANGS`] is one that hangs, ended by someone who gave up on it: its note stays, so
//!   it counts as a start that never finished, and after two of those the next tries software
//!   graphics (`unfinished_start`).
//! - **A second signal** ends the app at once, as the first did before.
//! - **An app that can't stop** (a thread that hangs) is ended after [`AT_MOST`] with no file being
//!   written: files are waited for, for as long as the system gives, and what the app does once the
//!   last is written has its time too.
//!
//! In the last two the run's note stays (`applog::last_run`), so the next start tells of it.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use sp_winapi::stop_signal::end_by_it;

use crate::AppEvent;
use crate::applog;
use crate::applog::last_run::{self, Starting};
use crate::host::LoopWaker;

/// How long stopping may take with nothing left to write. A service's own limit can be as short
/// as 20 seconds, after which systemd kills it; and the settings files saved apart from the writer may
/// take ten of them (`gear::here::LEAVE_WITHIN`, from the first moment, so while the screens stop), and
/// what follows up to [`REST`].
const AT_MOST: Duration = Duration::from_secs(15);
/// What an end does once those are saved or given up: the video players' programs are waited for (a
/// second), and the helpers and the control socket go.
#[cfg(test)]
const REST: Duration = Duration::from_secs(4);
/// How often it is looked whether files are still being written.
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// A start told to stop after this long, its window still not up, hangs.
const HANGS: Duration = Duration::from_secs(20);

/// What a signal is handed to, once the app has started.
struct Running {
    waker: LoopWaker,
    files_left: Box<dyn Fn() -> usize + Send>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Takes the signal from here on. Where it can't be, it does what it always did.
pub(crate) fn take() {
    let began = Instant::now();
    // The thread first: without one, nobody would hear a signal taken.
    let _ = std::thread::Builder::new().name("stop signal".to_owned()).spawn(move || {
        if let Ok(mut signal) = sp_winapi::stop_signal::take()
            && signal.wait().is_ok()
        {
            told(began);
        }
    });
}

/// The app has started: a signal goes to its loop from now on. `files_left`: how many files its
/// writer still has to write.
pub(crate) fn started(waker: LoopWaker, files_left: impl Fn() -> usize + Send + 'static) {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(Running { waker, files_left: Box::new(files_left) });
}

/// The first signal, to an app that `began` to start then.
fn told(began: Instant) {
    let Some(running) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        // (One that failed waits at its message, for as long as nobody closes it.)
        if began.elapsed() >= HANGS && last_run::starting() != Some(Starting::SaysWhyNot) {
            let seconds = began.elapsed().as_secs();
            let said = format!("told to stop (SIGTERM) after {seconds} s of starting: a start that never finished");
            applog::problem("quit", &said);
        } else {
            applog::event("quit", "told to stop (SIGTERM) while still starting: stopped there");
            last_run::ended();
        }
        end_by_it();
        return;
    };
    // (An error: the loop has ended, and the app is on its way out already.)
    let _ = running.waker.send_event(AppEvent::Stop);
    let _ = std::thread::Builder::new().name("stop limit".to_owned()).spawn(move || {
        wait_while_writing(&running.files_left, AT_MOST, LOOK_EVERY);
        let seconds = AT_MOST.as_secs();
        applog::problem("quit", &format!("told to stop, and not stopped with no file to write for {seconds} s: ended"));
        end_by_it();
    });
}

/// Returns once no file has been left to write for `at_most`, looking every `look_every`. The time
/// counts anew from the last file: the app does the rest of its stopping only then.
fn wait_while_writing(files_left: impl Fn() -> usize, at_most: Duration, look_every: Duration) {
    let mut last_writing = Instant::now();
    while last_writing.elapsed() < at_most {
        std::thread::sleep(look_every);
        if files_left() > 0 {
            last_writing = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app that waits for the settings files as long as it may still ends by itself, and before
    /// systemd's shortest limit.
    #[test]
    fn the_time_to_stop_has_room_for_the_settings_files_and_the_rest() {
        assert!(AT_MOST >= crate::gear::here::LEAVE_WITHIN + REST && AT_MOST < Duration::from_secs(20));
    }

    #[test]
    fn the_time_to_stop_counts_anew_from_the_last_file_written() {
        let (at_most, look_every) = (Duration::from_millis(200), Duration::from_millis(5));
        let began = Instant::now();
        wait_while_writing(|| 0, at_most, look_every);
        assert!(began.elapsed() >= at_most, "nothing to write: {:?}", began.elapsed());
        // Files take longer than all of it.
        let began = Instant::now();
        let last = std::cell::Cell::new(began);
        let files = || {
            let writing = began.elapsed() < at_most * 2;
            if writing {
                last.set(Instant::now());
            }
            usize::from(writing)
        };
        wait_while_writing(files, at_most, look_every);
        assert!(last.get().elapsed() >= at_most, "since the last file: {:?}", last.get().elapsed());
    }
}
