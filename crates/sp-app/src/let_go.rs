//! A limit on letting go of everything as the program ends.
//!
//! The window's loop has ended by then, every change is saved, and what may still write to a disk
//! has been waited for: windows, graphics, sound and connections are left. There a driver is waited
//! for with no limit of its own: letting go of a window's surface, the graphics library asks the
//! queue to finish and waits until it says so. With DirectX 12 drawing in software it sometimes
//! never does. A copy that stays keeps its hold on the data folder, so SoftPresenter can't be
//! started again, and an update waits behind it. After [`WITHIN`] the program ends without the
//! rest: the system takes back what a program held, however it ends.

use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// How long letting go may take. It takes about a tenth of a second.
const WITHIN: Duration = Duration::from_secs(10);
/// How long the usual way out may take after that ([`end`]).
const WAY_OUT_WITHIN: Duration = Duration::from_secs(5);

/// What is still to be done once everything is let go, or once that has taken too long: by
/// whichever of the two threads comes to it first, and only by that one.
pub struct Limit {
    after: Arc<Mutex<Option<After>>>,
    /// The thread that waits, and what ends its wait when let go of.
    waiting: Option<(mpsc::Sender<()>, std::thread::JoinHandle<()>)>,
}

type After = Box<dyn FnOnce(Ended) + Send>;

/// How letting go went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Everything was let go.
    Whole,
    /// It hadn't ended within the limit.
    Late,
}

impl Limit {
    /// Starts counting. If [`Limit::done`] isn't said in time, `after` is done on a thread of its
    /// own and the program ends ([`end`]).
    pub fn start(code: u8, after: impl FnOnce(Ended) + Send + 'static) -> Limit {
        Limit::start_with(WITHIN, after, move || end(code))
    }

    fn start_with(
        within: Duration,
        after: impl FnOnce(Ended) + Send + 'static,
        end: impl FnOnce() + Send + 'static,
    ) -> Limit {
        let after: Arc<Mutex<Option<After>>> = Arc::new(Mutex::new(Some(Box::new(after))));
        let (going_on, waiting) = mpsc::channel::<()>();
        let theirs = after.clone();
        // Without the thread there is no limit, as before.
        let started = std::thread::Builder::new().name("let go".to_owned()).spawn(move || {
            if waiting.recv_timeout(within) != Err(mpsc::RecvTimeoutError::Timeout) {
                return;
            }
            let after = theirs.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(after) = after {
                // The program ends even when a panic (logged as any) cuts the last steps short.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| after(Ended::Late)));
                end();
            }
        });
        Limit { after, waiting: started.ok().map(|thread| (going_on, thread)) }
    }

    /// All is let go: does what comes after it. If the limit was over just before, the other thread
    /// is doing that and then ends the program: it is waited for here for as long as it takes, as it
    /// may be putting a library back.
    pub fn done(self) {
        let after = self.after.lock().unwrap_or_else(PoisonError::into_inner).take();
        match after {
            Some(after) => after(Ended::Whole),
            None => {
                if let Some((_, thread)) = self.waiting {
                    let _ = thread.join();
                }
            }
        }
    }
}

/// Ends the program though a thread of it still stands in a driver. The usual way out has every
/// library do its last work first, the driver too, and may stand still in the same place.
fn end(code: u8) {
    // Windows ends the other threads before the libraries' last work, so nothing could cut that
    // short: it is left out. The program's exit code then says it ended early.
    if cfg!(windows) {
        std::process::abort();
    }
    // Elsewhere threads live on through it.
    let _ = std::thread::Builder::new().name("the end".to_owned()).spawn(|| {
        std::thread::sleep(WAY_OUT_WITHIN);
        std::process::abort();
    });
    std::process::exit(i32::from(code));
}

/// Testing aid: `SOFTPRESENTER_LET_GO_LATE=SECONDS` has letting go take that much longer, as with
/// a driver that doesn't answer.
pub fn late_aid() {
    if let Some(seconds) = crate::testing_aids::var("SOFTPRESENTER_LET_GO_LATE").and_then(|it| it.trim().parse().ok()) {
        crate::applog::event("quit", &format!("Testing aid: letting go takes {seconds} s longer"));
        // Inside a wait nothing answers, as in the graphics library's.
        let (_nobody, answer) = mpsc::channel::<()>();
        let _ = answer.recv_timeout(Duration::from_secs(seconds));
    }
}

/// What the log says when the limit is over.
pub fn late_words(loop_ended: Instant) -> String {
    format!(
        "letting go of everything hadn't ended after {} s; the program ends without the rest. Every \
         change was saved before",
        loop_ended.elapsed().as_secs()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(within: Duration) -> (Limit, mpsc::Receiver<Ended>, mpsc::Receiver<()>) {
        let ((say, said), (end, ended)) = (mpsc::channel(), mpsc::channel());
        let limit = Limit::start_with(within, move |how| say.send(how).unwrap(), move || end.send(()).unwrap());
        (limit, said, ended)
    }

    #[test]
    fn what_comes_after_is_done_once_and_the_program_is_not_ended_when_all_was_let_go() {
        let (limit, said, ended) = limit(Duration::from_secs(60));
        limit.done();
        assert_eq!(said.iter().collect::<Vec<_>>(), [Ended::Whole]);
        assert!(ended.recv().is_err(), "the waiting thread ended without ending the program");
    }

    #[test]
    fn letting_go_that_never_ends_has_the_rest_done_and_the_program_ended() {
        let (limit, said, ended) = limit(Duration::from_millis(20));
        assert_eq!(said.recv(), Ok(Ended::Late));
        assert_eq!(ended.recv(), Ok(()));
        limit.done();
        assert!(said.recv().is_err(), "nothing is left for the thread that was late");
    }

    #[test]
    fn last_steps_under_way_are_waited_for_however_long_they_take() {
        let (began, under_way) = mpsc::channel();
        let (go_on, waiting) = mpsc::channel::<()>();
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let end = ended.clone();
        let steps = move |_| {
            began.send(()).unwrap();
            waiting.recv().unwrap();
        };
        let end = move || end.store(true, std::sync::atomic::Ordering::SeqCst);
        let limit = Limit::start_with(Duration::from_millis(1), steps, end);
        under_way.recv().unwrap();
        // Let go after all, while the other thread is in the last steps.
        let main = std::thread::spawn(move || limit.done());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!main.is_finished(), "the program doesn't end under them");
        go_on.send(()).unwrap();
        main.join().unwrap();
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn the_program_ends_even_when_the_last_steps_panic() {
        let (end, ended) = mpsc::channel();
        let limit = Limit::start_with(
            Duration::from_millis(1),
            |_| panic!("in the last steps"),
            move || {
                end.send(()).unwrap();
            },
        );
        assert_eq!(ended.recv(), Ok(()));
        limit.done();
    }
}
