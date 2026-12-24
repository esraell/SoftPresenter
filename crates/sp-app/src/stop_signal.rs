//! The system telling the app to stop, on a Mac and Linux: SIGTERM, which systemd sends a
//! service at `systemctl stop`, a restart and a shut-down of the computer, and a desktop's
//! programs as their person logs out. (A Mac's log-out, restart and shut-down, and the Dock's
//! Quit, come through the window library instead, and Windows' through the window: see
//! `App::leave_at_once` and `App::leave_for_session_end`.)
//!
//! Left alone, the signal ends a program where it stands: the last second's changes were lost,
//! and the next start said the run had crashed or been closed from outside. Here it is one more
//! event of the app's loop ([`AppEvent::Stop`]), which saves and stops as at any end the system
//! makes (`App::leave_as_told`), and nobody is asked anything.
//!
//! Nothing of the app runs inside the signal: its handler (`sp_winapi::stop_signal`) writes a byte
//! to a pipe, and a thread waits for that. The programs the app starts don't take the handler over.
//!
//! - **While the app starts** nothing has been changed and no loop answers yet (a message may even
//!   be open): the run is noted as ended, and the signal does what it always did.
//! - **A second signal** ends the app at once, as the first did before.
//! - **An app that can't stop** (a thread that hangs) is ended after [`AT_MOST`], unless files are
//!   still being written: those are waited for, for as long as the system gives.
//!
//! In both of those the run's note stays (`applog::last_run`), so the next start tells of it.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use sp_winapi::stop_signal::end_by_it;
use winit::event_loop::EventLoopProxy;

use crate::AppEvent;
use crate::applog;

/// How long stopping may take with nothing left to write. A service's own limit can be as short
/// as 20 seconds, after which systemd kills it.
const AT_MOST: Duration = Duration::from_secs(12);

/// What a signal is handed to, once the app has started.
struct Running {
    waker: EventLoopProxy<AppEvent>,
    files_left: Box<dyn Fn() -> usize + Send>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

/// Takes the signal from here on. Where it can't be, it does what it always did.
pub(crate) fn take() {
    // The thread first: without one, nobody would hear a signal taken.
    let _ = std::thread::Builder::new().name("stop signal".to_owned()).spawn(|| {
        if let Ok(mut signal) = sp_winapi::stop_signal::take()
            && signal.wait().is_ok()
        {
            told();
        }
    });
}

/// The app has started: a signal goes to its loop from now on. `files_left`: how many files its
/// writer still has to write.
pub(crate) fn started(waker: EventLoopProxy<AppEvent>, files_left: impl Fn() -> usize + Send + 'static) {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner) = Some(Running { waker, files_left: Box::new(files_left) });
}

/// The first signal.
fn told() {
    let Some(running) = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        applog::event("quit", "told to stop (SIGTERM) while still starting: stopped there");
        applog::last_run::ended();
        end_by_it();
        return;
    };
    // (An error: the loop has ended, and the app is on its way out already.)
    let _ = running.waker.send_event(AppEvent::Stop);
    let _ = std::thread::Builder::new().name("stop limit".to_owned()).spawn(move || {
        std::thread::sleep(AT_MOST);
        while (running.files_left)() > 0 {
            std::thread::sleep(Duration::from_millis(200));
        }
        applog::problem("quit", &format!("not stopped {} s after being told to: ended", AT_MOST.as_secs()));
        end_by_it();
    });
}
