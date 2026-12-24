//! Waking the operator's window from the screens' thread, by a thread of its own.
//!
//! A wake posts a message to the window's event loop, and the system can hold that call up for
//! as long as the window's own thread stands: on a Windows PC, whose window's thread stood in
//! its graphics driver, the screens' thread stood in this call for 21.7 seconds, and with it the
//! audience's screens, their video and NDI. So the screens' thread only says that a wake is
//! wanted, and the thread here makes the call. If that stands, it stands alone. The word that the
//! graphics device is lost goes the same way (`graphics_lost`): any thread that draws may find out.

use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use super::Waker;

/// A call that took this long is said in the log: the window's thread stood, or was busy.
const LONG: Duration = Duration::from_millis(100);

/// A waker that never holds its caller up: it has `post` called on a thread of its own, at least
/// once after each time it is asked. Asked again before that call begins, one call serves for
/// both, so at most one more waits behind one under way. The thread ends once the waker and its
/// copies are let go and the last call asked for is made; nobody waits for it.
pub(crate) fn on_its_own_thread(post: Waker) -> Waker {
    // Room for one: a full channel means that a call is still to begin.
    let (wanted, asked) = sync_channel::<()>(1);
    let theirs = post.clone();
    let started = std::thread::Builder::new().name("window wake".to_owned()).spawn(move || {
        while asked.recv().is_ok() {
            let began = Instant::now();
            theirs();
            let took = began.elapsed();
            if took >= LONG {
                crate::applog::event("output", &long_words(took));
            }
        }
    });
    match started {
        Ok(_) => Arc::new(move || {
            let _ = wanted.try_send(());
        }),
        Err(e) => {
            crate::applog::problem("output", &format!("Could not start the window wake thread: {e}"));
            post
        }
    }
}

fn long_words(took: Duration) -> String {
    format!(
        "Waking the operator's window took {:.0} ms: its thread stood or was busy. The screens didn't wait for it.",
        took.as_secs_f64() * 1000.0
    )
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;

    const SOON: Duration = Duration::from_secs(10);
    const NOT_COMING: Duration = Duration::from_millis(100);

    /// A post that says it has begun, then stands until it is let go.
    fn held() -> (Waker, Receiver<()>, Sender<()>) {
        let (begun, begins) = channel();
        let (let_go, held) = channel::<()>();
        let (begun, held) = (Mutex::new(begun), Mutex::new(held));
        let post: Waker = Arc::new(move || {
            let _ = begun.lock().unwrap().send(());
            let _ = held.lock().unwrap().recv();
        });
        (post, begins, let_go)
    }

    #[test]
    fn a_wake_that_stands_holds_nobody_up_and_none_is_lost() {
        let (post, begins, let_go) = held();
        let wake = on_its_own_thread(post);
        wake();
        begins.recv_timeout(SOON).expect("the first is under way, and stands");
        // Asked again and again meanwhile, on another thread so that a wait here fails the test
        // instead of holding it up.
        let (done, went_on) = channel();
        std::thread::spawn(move || {
            for _ in 0..1000 {
                wake();
            }
            let _ = done.send(wake);
        });
        let wake = went_on.recv_timeout(SOON).expect("the caller waits for nothing");
        // One more for all of those, though they came while the first stood; and no others.
        let_go.send(()).unwrap();
        begins.recv_timeout(SOON).expect("what was asked for meanwhile is not lost");
        let_go.send(()).unwrap();
        assert_eq!(begins.recv_timeout(NOT_COMING), Err(RecvTimeoutError::Timeout), "one served for all of them");
        // And it goes on working.
        wake();
        begins.recv_timeout(SOON).expect("asked for after a stand");
        let_go.send(()).unwrap();
    }

    #[test]
    fn the_wake_thread_makes_the_last_call_and_ends_once_its_waker_is_let_go() {
        let (called, calls) = channel();
        let called = Mutex::new(called);
        let wake = on_its_own_thread(Arc::new(move || {
            let _ = called.lock().unwrap().send(());
        }));
        let copy = wake.clone();
        copy();
        drop((copy, wake));
        assert_eq!(calls.recv_timeout(SOON), Ok(()), "the last one asked for is made");
        // Its end lets go of the post, and with it the only sender.
        assert_eq!(calls.recv_timeout(SOON), Err(RecvTimeoutError::Disconnected));
    }
}
