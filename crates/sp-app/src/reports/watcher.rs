//! The watcher: this program started beside the app, in a mode that opens nothing, to wait for the
//! app to end. A panic that ends the app leaves its record (`crash-<time>.json`) on disk and no time
//! to send it, and the next start, which would, may never come; a crash in a driver or a system library
//! leaves no record of ours at all. The watcher makes the crash's report, of the panic's record or of
//! what the system wrote down (`native`), and sends it within a few seconds of the end.
//!
//! **It sends a crash's report and nothing else.** What the run had gathered, and how it ended, are
//! kept in `this-run` and are the next start's to take and send (`this_run`); the queue is the
//! reporter's. So the two never have the same file to send, but for a crash's record, which is
//! whose deleting it succeeds ([`claim`]).
//!
//! **The link** is a pipe, the watcher's standard input. The app writes `q` as it quits and `x`
//! when reports are switched off; either ends the watcher at once, having done nothing. The pipe
//! closing without one is an end without quitting. While it waits the watcher sits in one blocking
//! read: no timer, no window, no socket, and on a Mac and Linux no file of the app's (it closes
//! every one it was handed). After an end without quitting it is gone within [`AT_MOST`].
//!
//! **Who gets one.** The reporter starts it only once it may send itself: reports on, the person
//! told, not a test copy, and past the first minute after being told. At the end the watcher reads
//! the settings again, and works out where it may send as the app does (`environment`).

mod native;

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
#[cfg(not(windows))]
use std::sync::atomic::AtomicU32;
#[cfg(not(windows))]
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use super::format::{self, CrashRecord};
use super::{Outcome, Saved, Target, info, region, this_run};

/// The argument that starts this program as the watcher ([`run`]).
pub const WATCH: &str = "--report-watcher";

/// How long the watcher lives after the app, at the very most: a thread of its own ends the program
/// then, whatever the sending is doing.
const AT_MOST: Duration = Duration::from_secs(14);
/// How long the sending may take in all, and how long the computer is asked what it is where the app
/// had not kept a report that says it.
const SEND_WITHIN: Duration = Duration::from_secs(4);
const ASK_WITHIN: Duration = Duration::from_secs(3);

// ---------------------------------------------------------------------------------------------
// The app's side

struct Link {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
}

/// The watcher this run started, and what the run has decided of it.
struct Keeper {
    link: Mutex<Option<Link>>,
    /// One was started, or could not be: it is not tried again at every round.
    tried: AtomicBool,
    /// The app is quitting: none is started any more, and one being started this moment is told so by
    /// the thread that starts it.
    quitting: AtomicBool,
}

static KEEPER: Keeper = Keeper::new();

/// Its process number, or 0: the readings of what the app's own programs use leave it out (`sample`; on
/// Windows `sp_winapi` does, as it counts).
#[cfg(not(windows))]
static PID: AtomicU32 = AtomicU32::new(0);

#[cfg(not(windows))]
pub(super) fn pid() -> u32 {
    PID.load(Relaxed)
}

/// How long the end of the app waits for the watcher: once for its start to be over, if it is being
/// started this moment, and once for it to be gone.
const QUIT_WAITS: Duration = Duration::from_millis(300);

impl Keeper {
    const fn new() -> Keeper {
        Keeper { link: Mutex::new(None), tried: AtomicBool::new(false), quitting: AtomicBool::new(false) }
    }

    fn link(&self) -> MutexGuard<'_, Option<Link>> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, start: impl FnOnce() -> Option<Link>) {
        let mut link = self.link();
        if self.quitting.load(SeqCst) {
            return;
        }
        if !self.tried.swap(true, SeqCst) {
            *link = start();
            // A start can be held up (a virus scanner looks at the new process first), and a quit
            // meanwhile doesn't wait for it.
            if self.quitting.load(SeqCst) {
                say(&mut link, b'q');
            }
        } else if let Some(link) = link.as_mut() {
            // One that ended early (it was closed) is not left as a zombie.
            let _ = link.child.try_wait();
        }
    }

    /// Called on the window's thread as the app ends, so it never waits without a limit: where the
    /// watcher is still being started, `keep` says the word once it is.
    fn quit(&self) {
        self.quitting.store(true, SeqCst);
        let began = Instant::now();
        loop {
            match self.link.try_lock() {
                Ok(mut link) => return say(&mut link, b'q'),
                Err(TryLockError::Poisoned(link)) => return say(&mut link.into_inner(), b'q'),
                Err(TryLockError::WouldBlock) if began.elapsed() < QUIT_WAITS => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => return,
            }
        }
    }
}

/// The reporter may send: the watcher is started, once. On the reporter's thread, so the start of the
/// app never waits for it; a failure is passed over, and the next start sends what waits.
pub(super) fn keep() {
    KEEPER.keep(spawn);
}

/// Starts the watcher: this program, with the app's process number. No console window, a process
/// group of its own (a Ctrl-C in the terminal the app was started from is not for it), nothing printed.
fn spawn() -> Option<Link> {
    let mut command = std::process::Command::new(std::env::current_exe().ok()?);
    command
        .arg(WATCH)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        const NEW_GROUP: u32 = 0x0000_0200;
        command.creation_flags(NO_WINDOW | NEW_GROUP);
    }
    let mut child = command.spawn().ok()?;
    #[cfg(not(windows))]
    PID.store(child.id(), Relaxed);
    #[cfg(windows)]
    sp_winapi::leave_out_of_stats(child.id());
    let stdin = child.stdin.take();
    Some(Link { child, stdin })
}

fn say(link: &mut Option<Link>, word: u8) {
    let Some(mut link) = link.take() else { return };
    if let Some(mut stdin) = link.stdin.take() {
        let _ = stdin.write_all(&[word]);
    }
    // It ends on that word. It is waited for a moment, so that it is gone before the app is (an
    // update or the installer finds no program running); never for long.
    let began = Instant::now();
    while began.elapsed() < QUIT_WAITS && matches!(link.child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The app has quit: the watcher ends having done nothing. Called where the reports hear that the app
/// quit (`reports::ended`), so the two agree.
pub(super) fn quit() {
    KEEPER.quit();
}

/// Reports are off: the same. One is started again if they are switched back on.
pub(super) fn stop() {
    say(&mut KEEPER.link(), b'x');
    KEEPER.tried.store(false, SeqCst);
}

/// The same from the window's thread, which never waits: if the reporter's thread holds the link this
/// moment (it is starting the watcher), its next round stops it.
pub(super) fn stop_soon() {
    if let Ok(mut link) = KEEPER.link.try_lock()
        && let Some(link) = link.as_mut()
        && let Some(mut stdin) = link.stdin.take()
    {
        let _ = stdin.write_all(b"x");
    }
}

// ---------------------------------------------------------------------------------------------
// The watcher itself

/// What the link said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    /// `q` or `x`: the app quit, or reports were switched off. Nothing is done.
    Nothing,
    /// The pipe closed without a word: the app ended some other way.
    Ended,
}

/// Reads the link until it says something or closes.
fn listen(mut link: impl Read) -> Said {
    let mut byte = [0u8; 1];
    loop {
        match link.read(&mut byte) {
            Ok(1) if matches!(byte[0], b'q' | b'x') => return Said::Nothing,
            Ok(1) => {}
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return Said::Ended,
        }
    }
}

/// The app's process number, the only argument. Nothing else is taken from outside: where the
/// reports' folder is and where reports go are worked out as the app works them out.
fn asked(args: &[String]) -> Option<u32> {
    let [pid] = args else { return None };
    pid.bytes().all(|b| b.is_ascii_digit()).then(|| pid.parse().ok())?
}

/// The program started as the watcher (`main` hands over before it opens or reads anything).
/// It always ends with success: nothing reads how it went, and nothing is shown.
pub fn run(args: &[String]) -> ExitCode {
    let Some(app) = asked(args) else { return ExitCode::SUCCESS };
    #[cfg(unix)]
    close_what_was_handed_over();
    // On Windows the process is held from now, while it surely runs, for the code it ends with.
    let (watched, since) = (sp_winapi::ended::Watched::open(app), Instant::now());
    if listen(std::io::stdin().lock()) == Said::Nothing {
        return ExitCode::SUCCESS;
    }
    let (ended, ran) = (SystemTime::now(), since.elapsed().as_secs());
    // Whatever happens below, the watcher is gone a few seconds after the app.
    let _ = std::thread::Builder::new().name("the end".to_owned()).spawn(|| {
        std::thread::sleep(AT_MOST);
        std::process::exit(0);
    });
    if let Some(folder) = super::reports_folder()
        && let Some(target) = super::environment(false, |name| std::env::var(name).ok())
    {
        after_the_end(app, &target, &folder, || {
            native::what_crashed(app, watched.as_ref(), ended).map(|native| native.record(ran))
        });
    }
    ExitCode::SUCCESS
}

/// Closes every file, folder and socket this process was handed open by the app (a library of
/// the app's may have opened one in a way that lets it pass to the programs the app starts), so it
/// holds no lock, socket or library file of the app's. The standard three stay. Only those kinds: the
/// system's own descriptors (a queue of events, which a Mac guards against being closed) are of other
/// kinds and are left alone.
#[cfg(unix)]
fn close_what_was_handed_over() {
    use std::os::unix::fs::FileTypeExt;
    let list = if cfg!(target_os = "linux") { "/proc/self/fd" } else { "/dev/fd" };
    let open: Vec<i32> = std::fs::read_dir(list)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .filter(|fd| (3..65_536).contains(fd))
        .collect();
    for fd in open {
        let Ok(kind) = std::fs::metadata(format!("{list}/{fd}")).map(|meta| meta.file_type()) else { continue };
        if kind.is_file() || kind.is_dir() || kind.is_socket() {
            let _ = nix::unistd::close(fd);
        }
    }
}

/// Whether reports may go, by the settings as they are on disk: the person was told, and reports are
/// on (their choice, or with no choice made, how they start where the computer is).
fn may_send(saved: &Saved, starts_on: impl FnOnce() -> bool) -> bool {
    saved.seen && saved.enabled.unwrap_or_else(starts_on)
}

/// Sends the crashes that wait or, where none does, the one the system wrote down (`native`). What can't
/// go is left for the next start.
fn after_the_end(app: u32, target: &Target, folder: &Path, native: impl FnOnce() -> Option<CrashRecord>) {
    let files = super::crash_files(folder);
    let saved = super::read_saved(folder);
    if !may_send(&saved, || region::starts_on(region::read().as_deref())) {
        return;
    }
    // A panic's record says more than the system does.
    let native = if files.is_empty() { native() } else { None };
    if files.is_empty() && native.is_none() {
        return;
    }
    let about = Computer::of(app, folder, &saved);
    if let Some(body) = native.and_then(|record| about.crash(&record)) {
        send(target, folder, &saved, &body, SEND_WITHIN);
    }
    let began = Instant::now();
    for file in files {
        let left = SEND_WITHIN.saturating_sub(began.elapsed());
        if left < Duration::from_millis(500) {
            return;
        }
        if let Some(record) = read(&file)
            && let Some(body) = about.crash(&record)
            && claim(&file)
        {
            send(target, folder, &saved, &body, left);
        }
    }
}

fn read(file: &Path) -> Option<CrashRecord> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Takes a crash's record that has been read: only the one whose deleting it succeeds may send it, this
/// watcher or an app started again meanwhile.
pub(super) fn claim(file: &Path) -> bool {
    std::fs::remove_file(file).is_ok()
}

/// Sends one report. One that doesn't go waits in the queue for the next start, unless the choice or
/// the install's number changed meanwhile (an app started again): then it is dropped.
fn send(target: &Target, folder: &Path, saved: &Saved, body: &[u8], within: Duration) {
    let still = || super::read_saved(folder) == *saved;
    if let Outcome::Failed(_) = super::post(target, body, within, &still)
        && still()
        && let Some(file) = super::put_in_queue(folder, body)
        && !still()
    {
        // Changed while it was being written: it goes again.
        let _ = std::fs::remove_file(file);
    }
}

/// What the reports of the run that ended say of the computer.
struct Computer<'a> {
    saved: &'a Saved,
    /// The report the run had kept, which says all of it, or else what the computer answers now.
    kept: Option<Vec<u8>>,
    hardware: info::Hardware,
}

impl Computer<'_> {
    fn of<'a>(app: u32, folder: &Path, saved: &'a Saved) -> Computer<'a> {
        let kept = this_run::kept_by(folder, app);
        let hardware = if kept.as_deref().is_some_and(format::says_the_computer) {
            info::Hardware::of_the_build()
        } else {
            let (answer, asking) = std::sync::mpsc::channel();
            let _ = std::thread::Builder::new()
                .name("reports computer".to_owned())
                .spawn(move || answer.send(info::Hardware::read()));
            asking.recv_timeout(ASK_WITHIN).unwrap_or_else(|_| info::Hardware::of_the_build())
        };
        Computer { saved, kept, hardware }
    }

    /// A crash's report, compressed; nothing when it doesn't pass the format's check.
    fn crash(&self, record: &CrashRecord) -> Option<Vec<u8>> {
        let about = format::About {
            install_id: &self.saved.install_id,
            session: "",
            hardware: &self.hardware,
            gpu: None,
            facts: None,
            ffmpeg: false,
            uptime_s: 0,
            now_unix: crate::when::unix_now(),
        };
        let body = format::fit(format::crash(&about, record, &crate::log_scrub::Scrubber::from_env()))?;
        let whole = self.kept.as_deref().and_then(|kept| format::with_computer_of(&body, kept));
        Some(whole.unwrap_or(body))
    }
}

// ---------------------------------------------------------------------------------------------
// Testing aid

/// Testing aid: `SOFTPRESENTER_END_BADLY=panic@<seconds>` ends a test copy that many seconds after it
/// started as a panic on the main thread does: the panic is noted, and the program is gone at once,
/// with no time for its reporter. `abort` and `overflow` end it as a failed check in a library and a
/// stack that ran out do: real crashes, of which the system makes its own record.
pub fn end_badly_if_asked() {
    let Some(asked) = crate::testing_aids::var("SOFTPRESENTER_END_BADLY") else { return };
    let Some((how, after)) = asked.split_once('@') else { return };
    let Ok(after) = after.trim().parse::<f64>() else { return };
    let how = how.to_owned();
    let _ = std::thread::Builder::new().name("testing aid".to_owned()).spawn(move || {
        std::thread::sleep(Duration::from_secs_f64(after.clamp(0.0, 3600.0)));
        match how.as_str() {
            "panic" => {
                let _ = std::panic::catch_unwind(|| panic!("testing aid"));
                std::process::exit(101);
            }
            "abort" => std::process::abort(),
            "overflow" => {
                #[allow(unconditional_recursion)]
                fn deeper(depth: u64) -> u64 {
                    let room = std::hint::black_box([depth; 64]);
                    deeper(depth + 1) + room[0]
                }
                std::hint::black_box(deeper(0));
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests;
