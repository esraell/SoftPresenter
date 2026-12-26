//! The app ends whatever a driver does. Once everything is saved and written, all that is left is
//! to let go of the graphics, the sound and the windows, and that is the drivers' work: NVIDIA's
//! on Linux closes its own connection to the display there, finds the display gone, and ends the
//! program from inside (Xlib's `exit`), where the graphics' loader waits for ever for a lock held
//! further up. The app then stood there with nothing on screen, a SIGTERM did nothing, and the next
//! start was turned away, as this copy still held its data folder.
//!
//! So a thread watches from there on ([`begin`], in `App::leaving`), and never before: what is saved
//! first may take any time on a slow disk. What comes after the letting go ([`After`]) is done by
//! `main` as it always was, however long it takes (a copy put back is never cut short), or by the
//! watch when the letting go hasn't ended in [`WITHIN`]. Then the program's own end is watched in the
//! same way, as the libraries' exit handlers run there ([`ending`]).
//!
//! The watch ends the program without running those handlers ([`end_now`]), with the exit code it
//! would have had. Two ends differ. Where a Mac or Linux can't start `sh`, the program ends by the
//! signal SIGTERM, and that is what its exit code says. And on Windows it is ended from outside, by
//! the system's own taskkill, whose exit code is always 1: no way out from inside leaves the
//! libraries' last work out (ExitProcess stops the other threads and then does it, so nothing could
//! cut it short) but an abort, which Windows takes for a crash.
//!
//! Where no graphics card or chip draws, the letting go is slow and not stuck: it waits for the
//! pictures already handed over, each up to a second's work for the processor. With no limit, every
//! quit measured on Windows in software (DirectX 12, December 2026) ended by itself, right after a
//! change in 4 to 20 s and after five panics made on purpose in up to 32 s. So there it has
//! [`WITHIN_IN_SOFTWARE`]. The run's note says that this copy is closing, and for how long at most, so a
//! start made meanwhile waits for it (`one_copy`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::{applog, move_app, one_copy, safety_copy};

pub mod limits;

#[cfg(windows)]
use limits::TASKKILL_WITHIN;
use limits::{WITHIN, WITHIN_IN_SOFTWARE};

static IN_SOFTWARE: AtomicBool = AtomicBool::new(false);

/// The graphics that draw were chosen, at the start or after they were lost.
pub fn drawn_in_software(software: bool) {
    IN_SOFTWARE.store(software, Ordering::Relaxed);
}

/// How long the letting go may take here. (One that a test has stand still for ever is never
/// waited for longer than a graphics card's.)
fn letting_go_within(software: bool, stands_still: bool) -> Duration {
    limits::letting_go(software && !stands_still)
}

/// What is done once everything is let go.
#[derive(Default)]
pub struct After {
    /// Moved to an Applications folder: the copy there is started.
    pub moved_to: Option<move_app::Moved>,
    /// A copy is put back, or the version before put in.
    pub leaving: Option<safety_copy::leave::Leaving>,
    pub quiet: bool,
    /// The start failed, so the exit code says so.
    pub failed: bool,
    /// When the app's own Quit began, if it did.
    pub quit_began: Option<Instant>,
}

impl After {
    /// Does it. `said`: the log's last line of this run.
    fn finish(self, said: &str) {
        // The moved copy starts once this program has ended.
        if let Some(moved) = &self.moved_to {
            move_app::start_moved(moved, self.quiet);
        }
        applog::event("quit", said);
        // A copy put back, or the version before put in, now that nothing uses the library; this
        // copy's hold on the data folder goes last, so no other start opens it meanwhile.
        let start_again = self.leaving.as_ref().is_some_and(safety_copy::leave::leave);
        // The next start doesn't say that this run crashed, and no crash report is made of it.
        applog::last_run::ended();
        if start_again {
            one_copy::let_go();
            safety_copy::leave::start_again(self.quiet);
        }
    }
}

/// How far the end has come.
enum Stage {
    /// The app runs, or still saves: nothing is watched.
    Running,
    /// Being let go of, since then: what, for the log, and what comes after.
    LettingGo { since: Instant, what: &'static str, after: Box<After> },
    /// What comes after is being done, by `main` or by the watch, whichever took it.
    Finishing,
    /// Nothing is left but the program's own end, with this exit code.
    Ending(i32),
}

/// What wasn't done in time.
enum Late {
    LettingGo { what: &'static str, after: Box<After> },
    Ending(i32),
}

struct Watch {
    stage: Mutex<Stage>,
    changed: Condvar,
}

static WATCH: Watch = Watch::new();

impl Watch {
    const fn new() -> Watch {
        Watch { stage: Mutex::new(Stage::Running), changed: Condvar::new() }
    }

    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this is the first time.
    fn begin(&self, what: &'static str, after: After) -> bool {
        let mut stage = self.stage();
        let first = matches!(*stage, Stage::Running);
        if first {
            *stage = Stage::LettingGo { since: Instant::now(), what, after: Box::new(after) };
        }
        first
    }

    /// Everything is let go: what comes after, for the caller to do, and since when it was let go of.
    /// `None`: it isn't the caller's to do (nothing was begun, or the watch does it already).
    fn take(&self) -> Option<(Instant, Box<After>)> {
        let mut stage = self.stage();
        if !matches!(*stage, Stage::LettingGo { .. }) {
            return None;
        }
        let Stage::LettingGo { since, after, .. } = std::mem::replace(&mut *stage, Stage::Finishing) else {
            return None;
        };
        self.changed.notify_all();
        Some((since, after))
    }

    fn ending(&self, code: i32) {
        let mut stage = self.stage();
        if !matches!(*stage, Stage::Running) {
            *stage = Stage::Ending(code);
            self.changed.notify_all();
        }
    }

    /// Waits until something isn't done in its time: the letting go in `letting_go`, the program's own
    /// end in `end`. What `main` does in between has all the time it needs. The program's end ends the
    /// wait otherwise.
    fn late(&self, letting_go: Duration, end: Duration) -> Late {
        let waited = self
            .changed
            .wait_timeout_while(self.stage(), letting_go, |stage| matches!(stage, Stage::LettingGo { .. }))
            .unwrap_or_else(PoisonError::into_inner);
        let mut stage = waited.0;
        if matches!(*stage, Stage::LettingGo { .. })
            && let Stage::LettingGo { what, after, .. } = std::mem::replace(&mut *stage, Stage::Finishing)
        {
            return Late::LettingGo { what, after };
        }
        loop {
            if let Stage::Ending(code) = *stage {
                drop(stage);
                std::thread::sleep(end);
                return Late::Ending(code);
            }
            stage = self.changed.wait(stage).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Everything is saved and written: `what` is let go of from here on, and watched. Once in a run.
pub fn begin(what: &'static str, after: After) {
    if !WATCH.begin(what, after) {
        return;
    }
    let software = IN_SOFTWARE.load(Ordering::Relaxed) || late_by().is_some();
    // Without a thread nothing is watched, and the app ends as it always did.
    let _ = std::thread::Builder::new().name("quit watch".to_owned()).spawn(move || {
        let within = letting_go_within(software, hangs().is_some());
        let late = WATCH.late(within, WITHIN);
        end_now(code_of(|| do_the_rest(late, within)));
    });
    applog::last_run::closing(limits::at_most(software));
}

/// Says what stands still and does what was to come after it. Gives the program's exit code.
fn do_the_rest(late: Late, within: Duration) -> i32 {
    match late {
        Late::LettingGo { what, after } => {
            let code = i32::from(after.failed);
            applog::problem("quit", &not_let_go(what, within));
            let since = after.quit_began.map_or(String::new(), |began| {
                format!(", {:.1} s after the quit began", began.elapsed().as_secs_f64())
            });
            after.finish(&format!("the program is ended{since}, and its hold on the data folder goes now"));
            code
        }
        Late::Ending(code) => {
            applog::problem("quit", &not_ended(WITHIN.as_secs()));
            applog::last_run::ended();
            code
        }
    }
}

/// The exit code `work` gives, or a panic's: `main` may be waiting for this thread to end the
/// program, so a panic here must not end the thread alone. (The panic is in the log and in the run's
/// note, by the panic hook.)
fn code_of(work: impl FnOnce() -> i32) -> i32 {
    const PANICKED: i32 = 101;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(PANICKED)
}

fn not_let_go(what: &str, within: Duration) -> String {
    let why = if within == WITHIN_IN_SOFTWARE {
        "the graphics draw in software, which is slow, or stand still there"
    } else {
        "a driver stands still there"
    };
    format!(
        "everything is saved, but letting go of {what} hasn't ended in {} s: {why}, so the program is ended \
         without it",
        within.as_secs()
    )
}

fn not_ended(seconds: u64) -> String {
    format!(
        "everything is saved and let go, but the program's own end hasn't come in {seconds} s: a library stands \
         still there, so the program is ended without it"
    )
}

/// What is let go of now, for the log. The time goes on.
pub fn now(letting_go_of: &'static str) {
    if let Stage::LettingGo { what, .. } = &mut *WATCH.stage() {
        *what = letting_go_of;
    }
}

/// [`Watch::take`] on the main thread. Where the watch does what comes after already (the letting go
/// ended after all, too late), waits for it to end the program: a copy put back isn't cut short.
/// `None`: nothing was begun.
fn take_or_wait() -> Option<(Instant, Box<After>)> {
    let taken = WATCH.take();
    while taken.is_none() && matches!(*WATCH.stage(), Stage::Finishing) {
        std::thread::park_timeout(Duration::from_secs(1));
    }
    taken
}

/// On the main thread, with everything let go: does what comes after.
pub fn finish() {
    let Some((since, after)) = take_or_wait() else { return };
    let said = one_copy::ending_words(after.quit_began.map(|began| began.elapsed()), since.elapsed());
    after.finish(&said);
}

/// The window system failed, which may be said in a message first: nothing is watched until [`ending`].
pub fn hold_off() {
    drop(take_or_wait());
}

/// Nothing is left but the program's own end, with this exit code. (Nothing is watched of an app that
/// never came to [`begin`]: it may still be saving.)
pub fn ending(failed: bool) {
    WATCH.ending(i32::from(failed));
}

/// Testing aid: SOFTPRESENTER_LETTING_GO_HANGS=graphics has the letting go stand still for ever, and
/// `=end` the program's own end, as a driver does.
pub fn stand_still_if_asked(at: &str) {
    if hangs().is_some_and(|asked| asked == at) {
        applog::event("quit", &format!("Testing aid: standing still for ever ({at})"));
        loop {
            std::thread::park();
        }
    }
}

/// Testing aid: SOFTPRESENTER_LETTING_GO_LATE=<seconds> has the letting go take that much longer, as
/// where the graphics draw in software, with the time it has there.
pub fn late_if_asked() {
    if let Some(late) = late_by() {
        applog::event("quit", &format!("Testing aid: letting go takes {} s longer", late.as_secs()));
        std::thread::sleep(late);
    }
}

fn late_by() -> Option<Duration> {
    let asked = crate::testing_aids::var("SOFTPRESENTER_LETTING_GO_LATE")?;
    asked.trim().parse().ok().map(Duration::from_secs)
}

fn hangs() -> Option<String> {
    crate::testing_aids::var("SOFTPRESENTER_LETTING_GO_HANGS")
}

/// Ends the program at once, running no exit handler of any library: they are what stands still.
///
/// On a Mac and Linux the program becomes `sh`, which ends with this exit code: the system stops every
/// other thread and closes the files, and none of the program's own code runs again. (`_exit` does the
/// same, but only through `unsafe`.) Should `sh` not start, a SIGTERM ends the program as surely, and
/// the exit code is then that signal's.
#[cfg(not(windows))]
fn end_now(code: i32) -> ! {
    use std::os::unix::process::CommandExt;
    let mut sh = std::process::Command::new("/bin/sh");
    let failed = sh.args(["-c", "exit \"$0\"", &code.to_string()]).env_clear().exec();
    applog::problem("quit", &format!("the program couldn't become sh ({failed}): ended by SIGTERM"));
    // Twice: the first may only reach the app's own handler, which is there for one. Never
    // `exit`, which waits for ever where the main thread stands still in it.
    sp_winapi::stop_signal::end_by_it();
    sp_winapi::stop_signal::end_by_it();
    std::process::exit(code)
}

/// Ends the program at once, running no exit handler of any library: they are what stands still.
///
/// Windows' own taskkill ends it from outside (its TerminateProcess), with the exit code 1, whatever
/// `_code` says: what Task Manager's End task gives too, and no crash to Windows or to the reports'
/// watcher. Should it not start, or not have ended the program in [`TASKKILL_WITHIN`], an abort does,
/// which Windows' event log then holds as an error.
#[cfg(windows)]
fn end_now(_code: i32) -> ! {
    // Testing aid: SOFTPRESENTER_NO_TASKKILL=1 has it not start.
    let asked = if crate::testing_aids::var("SOFTPRESENTER_NO_TASKKILL").is_some() {
        Err(std::io::Error::other("Testing aid"))
    } else {
        let mut taskkill = crate::convert::windows_tool("taskkill.exe");
        taskkill.args(["/F", "/PID", &std::process::id().to_string()]);
        taskkill.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()
    };
    let why = match asked {
        Ok(_) => {
            std::thread::sleep(TASKKILL_WITHIN);
            format!("taskkill hasn't ended the program in {} s", TASKKILL_WITHIN.as_secs())
        }
        Err(e) => format!("taskkill couldn't be started ({e})"),
    };
    applog::problem("quit", &format!("{why}: it ends by an abort"));
    std::process::abort()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHORT: Duration = Duration::from_millis(50);

    #[test]
    fn a_letting_go_that_stands_still_is_the_watchs_to_end_and_no_longer_mains() {
        let watch = Watch::new();
        assert!(watch.begin("the windows", After { quiet: true, ..After::default() }));
        let Late::LettingGo { what, after } = watch.late(SHORT, SHORT) else { panic!("it stood still") };
        assert!(what == "the windows" && after.quiet);
        assert!(watch.take().is_none(), "done once");
    }

    #[test]
    fn what_main_does_after_the_letting_go_is_never_cut_short() {
        let watch = Watch::new();
        assert!(watch.begin("the windows", After::default()));
        assert!(!watch.begin("the windows", After::default()), "once in a run");
        assert!(watch.take().is_some());
        std::thread::scope(|scope| {
            let late = scope.spawn(|| watch.late(SHORT, SHORT));
            std::thread::sleep(SHORT * 4);
            assert!(!late.is_finished(), "a copy put back takes as long as it takes");
            watch.ending(1);
            assert!(matches!(late.join().expect("the watch"), Late::Ending(1)));
        });
    }

    #[test]
    fn an_app_that_still_saves_is_not_watched() {
        let watch = Watch::new();
        watch.ending(0);
        assert!(matches!(*watch.stage(), Stage::Running));
        assert!(watch.take().is_none());
    }

    #[test]
    fn a_panic_in_what_comes_after_still_gives_the_program_its_end() {
        assert_eq!(code_of(|| 1), 1);
        assert_eq!(code_of(|| std::panic::resume_unwind(Box::new("a fault"))), 101);
    }

    #[test]
    fn a_start_made_just_after_the_quit_outlasts_the_watch() {
        assert!(WITHIN < one_copy::ASK_WITHIN);
    }

    #[test]
    fn a_letting_go_drawn_in_software_has_longer_and_the_log_says_why() {
        assert_eq!(letting_go_within(false, false), WITHIN);
        assert_eq!(letting_go_within(true, false), WITHIN_IN_SOFTWARE);
        assert_eq!(letting_go_within(true, true), WITHIN, "a test's never ends");
        let said = not_let_go("the graphics and the sound", WITHIN_IN_SOFTWARE);
        assert!(said.contains("hasn't ended in 45 s: the graphics draw in software"), "{said}");
        let said = not_let_go("the graphics and the sound", WITHIN);
        assert!(said.contains("hasn't ended in 8 s: a driver stands still there"), "{said}");
    }
}
