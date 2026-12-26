//! How the last run ended. While the app runs, a small file named `running` beside the log says
//! which version started when; quitting removes it. A start that finds one left behind says once,
//! in the log, that the last run ended without quitting: it crashed, when a panic was noted in
//! the file (the panic hook notes it there as it writes the crash to the log and the crash
//! report), or else it crashed in a way no panic notes, or was closed from outside (Task Manager,
//! Force Quit, a shutdown).
//!
//! The file is kept beside the log, as the anonymous reports' folder is: in the data folder of a
//! copy that has one of its own, and on a Mac in `~/Library/Logs/SoftPresenter`, this computer's
//! own place, not in the library in Documents, which may be synced to another computer (on Windows
//! and Linux the log and the file are in the data folder). On a Mac and Linux the copy that wrote
//! it holds it locked as long as it runs, so a second copy started on the same folder sees it is
//! in use and leaves it alone rather than taking it for one left behind. It is all done on a
//! thread of its own, and whatever goes wrong with it is passed over.
//!
//! The file also says whether the start finished: `starting` from the first, and `opened` once the
//! window is up. A run that left the first without the second ended while it was starting, and the
//! next start is told so ([`Running::unfinished`]), with how many in a row did
//! (`unfinished_start` says it to the person). Only a crash, or a start closed from outside, counts:
//! not a quit (the file goes), not a start that ended with a message of its own (the same), not one
//! the sign-in ended with (a shut-down, a restart, a sign-out), and not a quiet copy killed (a
//! test's). A file left by a version that didn't write `starting` says nothing of its start. The
//! start waits for that answer, as the graphics are chosen by it, but only for [`TELL_WITHIN`]:
//! a disk that doesn't answer never holds it up for longer.
//!
//! A run that ended as it should, but with changes it could save nowhere (a full disk, and nobody
//! to say it to), leaves the file too: `quit`, and a `lost` line for each ([`not_saved`]). The next
//! start says those were not saved, and that run isn't one that ended without quitting. Each is
//! written as it is known, so it is told also when the app is ended before it is done; one saved after
//! all is taken back by a `saved` line ([`saved`]).
//!
//! What draws goes by the same file: a start that tries software graphics writes `software` in it,
//! so the start after one of those that never finished tries the computer's own again, and so on
//! in turn (`unfinished_start::tries_software`). A second file, `software-graphics` ([`WORKED`]),
//! is kept from a start that software graphics got through until one the computer's own do: with
//! it, one more unfinished start is enough to go back to software graphics.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

/// The file's name, in the log's folder.
const NAME: &str = "running";
/// Beside it, while the last start to finish did so with software graphics after others hadn't.
const WORKED: &str = "software-graphics";

/// This run's file, held (and locked) from the start until it quits, and where it is.
static HELD: Mutex<Option<(File, PathBuf)>> = Mutex::new(None);
/// The thread that looks at how the last run ended and notes this one.
static LOOKING: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// What this run couldn't save as it ended ([`not_saved`]).
static LOST: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The most that is read of the file, and the most the names of what is lost may take at one time.
/// (A long quit adds a line for each name, and one for each taken back: many times that.)
const READ_AT_MOST: usize = 1024 * 1024;
const LOST_AT_MOST: usize = 3000;
/// What of that is kept free of titles, for the names that always go in ([`not_saved_always`]).
const FOR_ALWAYS: usize = 400;

/// This run's window is up ([`opened`]), for a file not held yet by then.
static OPENED: AtomicBool = AtomicBool::new(false);
/// What draws this run, for [`WORKED`] once its window is up ([`drawn_with`]).
static DRAWN_WITH: Mutex<Option<DrawnWith>> = Mutex::new(None);
/// How long, at most, the start waits to be told how the last one ended.
const TELL_WITHIN: Duration = Duration::from_secs(2);
/// How long, at most, a start tries again for a file in use before it takes it for another copy's
/// ([`until`]): the start waits for the answer meanwhile, so well within [`TELL_WITHIN`].
const TRY_FOR: Duration = Duration::from_millis(500);

/// Notes, when it goes, that the app quit: kept by `main` for as long as the app runs. One that
/// goes as a panic unwinds leaves the file, which says the run crashed.
pub struct Running {
    /// How many starts in a row, up to the last one, ended before the window was up; 0 when the
    /// last one didn't, or nothing is known of it.
    pub unfinished: u32,
    /// This start tries software graphics (`unfinished_start::tries_software`).
    pub software: bool,
    /// What the last run couldn't save as it ended ([`not_saved`]).
    pub lost: Vec<String>,
}

/// What draws a run whose graphics nobody chose for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrawnWith {
    /// Software graphics, tried because starts before it never finished.
    Software,
    /// The usual choice.
    Usual,
}

impl Drop for Running {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            ended();
        }
    }
}

/// As the app starts, on a thread of its own: says in the log how the last run ended, if it
/// didn't quit, and notes this run in its place (`quiet`: nobody watches it;
/// `may_try_software`: software graphics may be tried here). Waits a moment for how the last start
/// ended.
pub fn begin(quiet: bool, may_try_software: bool) -> Running {
    let ordinary = Told { unfinished: 0, software: false, lost: Vec::new() };
    let Some(folder) = super::folder() else { return ordinary.running() };
    let (tell, told) = mpsc::channel();
    let looking = std::thread::Builder::new().name("last run".to_owned()).spawn(move || {
        let this = This {
            version: crate::updates::VERSION,
            now: ZonedDateTime::now(),
            sign_in: sign_in(),
            quiet,
            may_try_software,
        };
        // Told before this run is written in the file, and to nobody if the wait is over.
        let tell = move |told| tell.send(told).is_ok();
        match begin_in(&folder, &this, until(Instant::now() + TRY_FOR), computer_started, tell) {
            Begun::Held(file, said) => {
                if let Some(said) = said {
                    super::event("start", &said);
                }
                let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
                let (file, _) = held.insert((file, folder.join(NAME)));
                if OPENED.load(Ordering::Relaxed) {
                    add(file, "opened");
                }
            }
            Begun::InUse => super::event(
                "start",
                "another SoftPresenter is running with this folder, so how this run ends isn't noted",
            ),
            Begun::Failed => {}
        }
    });
    if let Ok(looking) = looking {
        *LOOKING.lock().unwrap_or_else(PoisonError::into_inner) = Some(looking);
    }
    // Nothing is told where the thread or the file couldn't be had: an ordinary start.
    told.recv_timeout(TELL_WITHIN).unwrap_or(ordinary).running()
}

/// The window is up: the start finished, noted in this run's file. A run that ends from here on
/// isn't an unfinished start.
pub fn opened() {
    OPENED.store(true, Ordering::Relaxed);
    if let Some((file, _)) = HELD.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        add(file, "opened");
    }
    let drawn = *DRAWN_WITH.lock().unwrap_or_else(PoisonError::into_inner);
    if let (Some(folder), Some(drawn)) = (super::folder(), drawn) {
        finished_with(&folder, drawn);
    }
}

/// What draws this run, said once its device is made; never said where the person chose it.
pub fn drawn_with(drawn: DrawnWith) {
    *DRAWN_WITH.lock().unwrap_or_else(PoisonError::into_inner) = Some(drawn);
}

/// A start finished with these graphics: noted for the next ones, or, with the usual ones, what
/// was noted goes.
fn finished_with(folder: &Path, drawn: DrawnWith) {
    let noted = folder.join(WORKED);
    let _ = match drawn {
        DrawnWith::Software => std::fs::write(noted, "The last start to finish did so with software graphics.\n"),
        DrawnWith::Usual => std::fs::remove_file(noted),
    };
}

/// Everything is saved and the app lets go of the rest, which takes so long `at_most`: noted for a start
/// made meanwhile, which waits for it ([`closes_within`]).
pub fn closing(at_most: Duration) {
    if let Some((file, _)) = HELD.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        add(file, &format!("closing {}", at_most.as_secs()));
    }
}

/// Whether the copy running with this data folder is closing, and how long that takes at most.
pub fn closes_within() -> Option<Duration> {
    let left = std::fs::read_to_string(super::folder()?.join(NAME)).ok()?;
    Left::read(&left)?.closing.map(Duration::from_secs)
}

/// The start failed and says so in a message of its own, open from now on: a start turned away
/// meanwhile leads to it (`one_copy`).
pub fn says_why_it_failed() {
    if let Some((file, _)) = HELD.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        add(file, "message");
    }
}

/// A panic, noted in this run's file. Called from the panic hook: it never waits for the file,
/// and passes over every failure. A panic caught where a file couldn't be read is noted too, as
/// it is in the crash report; a run that goes on to quit removes the note with the file.
pub fn crashed() {
    let Ok(mut held) = HELD.try_lock() else { return };
    if let Some((file, _)) = held.as_mut() {
        add(file, "crashed");
    }
}

/// A change (to the song, theme or list of this name) that could be saved nowhere as the app ends,
/// not even in "Not saved", or that it still waits for: the next start says so. `false`: there is no
/// room for one more.
pub fn not_saved(name: &str) -> bool {
    lose(name, LOST_AT_MOST - FOR_ALWAYS)
}

/// [`not_saved`], for the few short names there is always room for: the settings files saved apart from
/// the library's writer, and the lines that stand for many changes.
pub fn not_saved_always(name: &str) {
    lose(name, LOST_AT_MOST);
}

fn lose(name: &str, most: usize) -> bool {
    let name = in_a_line(name);
    let mut lost = LOST.lock().unwrap_or_else(PoisonError::into_inner);
    if lost.contains(&name) {
        return true;
    }
    let fits = has_room(&lost, &name, most);
    if fits {
        note(&format!("lost {name}"));
        lost.push(name);
    }
    fits
}

/// Whether there is room for one more name.
fn has_room(lost: &[String], name: &str, most: usize) -> bool {
    lost.iter().map(|name| name.len() + 6).sum::<usize>() + name.len() < most
}

/// What [`not_saved`] was told of is saved after all.
pub fn saved(name: &str) {
    let name = in_a_line(name);
    let mut lost = LOST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = lost.iter().position(|lost| *lost == name) {
        lost.remove(at);
        note(&format!("saved {name}"));
    }
}

/// A name as the file has it, the same when it is one already: two long titles may have one.
pub fn in_a_line(name: &str) -> String {
    let start: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    start.trim_end().to_owned()
}

/// Adds a line to this run's file, if it is held.
fn note(line: &str) {
    if let Some((file, _)) = HELD.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        add(file, line);
    }
}

/// For a test that names more than a few, or minds how many fit: one at a time.
#[cfg(test)]
pub fn alone() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What [`not_saved`] was told so far.
#[cfg(test)]
pub fn lost() -> Vec<String> {
    LOST.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The app quits: this run's file goes, or says what couldn't be saved. The thread that wrote it is waited for, but it was done
/// long before.
pub fn ended() {
    let looking = LOOKING.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(looking) = looking {
        let _ = looking.join();
    }
    let held = HELD.lock().unwrap_or_else(PoisonError::into_inner).take();
    let lost = std::mem::take(&mut *LOST.lock().unwrap_or_else(PoisonError::into_inner));
    if let Some((file, path)) = held {
        end(file, &path, &lost);
    }
    // The anonymous reports keep a note of their own, only while they are on.
    crate::reports::ended();
}

/// How the start went with the file.
enum Begun {
    /// This run's file, held, and what the log says of the last run if it didn't quit.
    Held(File, Option<String>),
    /// Another copy running on the same folder holds it.
    InUse,
    /// It couldn't be opened or made.
    Failed,
}

/// This run, as its file says it.
struct This<'a> {
    version: &'a str,
    now: ZonedDateTime,
    /// What tells this sign-in, or this run of the computer, from another ([`sign_in`]).
    sign_in: Option<String>,
    quiet: bool,
    may_try_software: bool,
}

/// What the start is told of those before it.
#[derive(Clone)]
struct Told {
    unfinished: u32,
    software: bool,
    lost: Vec<String>,
}

impl Told {
    fn running(self) -> Running {
        Running { unfinished: self.unfinished, software: self.software, lost: self.lost }
    }
}

/// Waits a moment before the file is tried again; `false`, at once, when `end` has come.
fn until(end: Instant) -> impl FnMut() -> bool {
    move || {
        let left = end.saturating_duration_since(Instant::now());
        std::thread::sleep(left.min(Duration::from_millis(20)));
        !left.is_zero()
    }
}

/// Opens the file in `folder` (made if it isn't there) and takes it. In use, it is opened anew and
/// tried again for as long as `again` says: a copy that is just quitting removes it, and a program
/// started by a run before this one may hold it for a moment more.
fn open_in(folder: &Path, mut again: impl FnMut() -> bool) -> Result<File, Begun> {
    loop {
        let opened = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(folder.join(NAME));
        let Ok(file) = opened else { return Err(Begun::Failed) };
        if take(&file) {
            return Ok(file);
        }
        drop(file);
        if !again() {
            return Err(Begun::InUse);
        }
    }
}

/// Takes the file in `folder` if no other copy holds it (`again`: [`open_in`]), tells
/// how many starts in a row up to the last didn't finish and what this one draws with (`tell`,
/// which says whether it was still waited for), says how the run that left it ended, and
/// writes this run in it. `computer_started` is asked only of a start that may have crashed.
fn begin_in(
    folder: &Path,
    this: &This<'_>,
    again: impl FnMut() -> bool,
    computer_started: impl FnOnce() -> Option<i64>,
    tell: impl FnOnce(Told) -> bool,
) -> Begun {
    let mut file = match open_in(folder, again) {
        Ok(file) => file,
        Err(why) => return why,
    };
    let mut left = Vec::new();
    let _ = (&file).take(READ_AT_MOST as u64).read_to_end(&mut left);
    let left = Left::read(&String::from_utf8_lossy(&left));
    let unfinished = left.as_ref().map_or(0, |left| left.unfinished_starts(this.sign_in.as_deref(), computer_started));
    let last_software = left.as_ref().is_some_and(|left| left.software);
    let worked = folder.join(WORKED).exists();
    let software = this.may_try_software && crate::unfinished_start::tries_software(unfinished, last_software, worked);
    let lost = left.as_ref().map(|left| left.lost.clone()).unwrap_or_default();
    let heard = tell(Told { unfinished, software, lost });
    let said = left.map(|left| left.how_it_ended(&this.now));
    let mut words = format!("SoftPresenter {}\nstarted {}\n", this.version, crate::when::rfc3339(&this.now));
    if let Some(sign_in) = &this.sign_in {
        words.push_str(&format!("sign-in {sign_in}\n"));
    }
    if this.quiet {
        words.push_str("quiet\n");
    }
    if unfinished > 0 {
        words.push_str(&format!("unfinished {unfinished}\n"));
    }
    // Not where the start no longer waited, and draws as usual.
    if software && heard {
        words.push_str("software\n");
    }
    words.push_str("starting\n");
    let _ = file.set_len(0);
    let _ = file.seek(SeekFrom::Start(0));
    let _ = file.write_all(words.as_bytes());
    let _ = file.sync_data();
    Begun::Held(file, said)
}

/// What tells this sign-in from any other: Windows' own number for it, Linux's for this run of the
/// computer. `None` where there is none (a Mac: [`computer_started`] is asked there).
fn sign_in() -> Option<String> {
    let said = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()
    } else {
        sp_winapi::sign_in()
    };
    said.map(|said| said.trim().to_owned()).filter(|said| !said.is_empty())
}

/// When a Mac last started, as Unix time. It runs a small program of the system's, so it is asked
/// only of a start that may have crashed. `None` on other systems, which have [`sign_in`].
fn computer_started() -> Option<i64> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let said = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "kern.boottime"]).output().ok()?;
    boot_time(&String::from_utf8_lossy(&said.stdout))
}

/// The seconds in what `sysctl -n kern.boottime` says: `{ sec = 1766380000, usec = 1234 } Mon …`.
fn boot_time(said: &str) -> Option<i64> {
    said.split_once("sec = ")?.1.split(',').next()?.trim().parse().ok()
}

/// A copy whose window isn't up yet, as its file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starting {
    /// It has been starting for this long.
    For(Duration),
    /// It couldn't start, and its message saying why is open.
    SaysWhyNot,
}

/// Whether the copy running with this data folder is still starting: `None` when its window is up,
/// or there is no file, or one that doesn't say (an older version's). Read by a start that copy
/// turned away (`one_copy`).
pub fn starting() -> Option<Starting> {
    let left = std::fs::read_to_string(super::folder()?.join(NAME)).ok()?;
    Left::read(&left)?.starting_now(&ZonedDateTime::now())
}

/// Takes the file for this copy, unless another copy running holds it. On a Mac and Linux it is
/// locked for as long as this copy runs. Not on Windows, where a lock would keep every other
/// program from reading the file, and so copying the data folder while the app is open would fail
/// on it: two copies on one folder there aren't told apart. A disk that can't lock files is taken
/// all the same.
fn take(file: &File) -> bool {
    #[cfg(unix)]
    if let Err(std::fs::TryLockError::WouldBlock) = file.try_lock() {
        return false;
    }
    #[cfg(not(unix))]
    let _ = file;
    true
}

/// Adds a line to the file: a panic (`crashed`), or the window being up (`opened`).
fn add(file: &mut File, line: &str) {
    let _ = file.seek(SeekFrom::End(0));
    let _ = file.write_all(format!("{line}\n").as_bytes());
}

/// Removes this run's file. Emptied first, so a copy that opens it at that moment finds nothing
/// left behind. With changes `lost` it stays, and says them: added to what is there, as a full disk
/// has no room for a new file; or in its place, where there is no room for that either. If neither
/// can be written it stays as it is, and the next start says at least that this run ended badly.
fn end(mut file: File, path: &Path, lost: &[String]) {
    if !lost.is_empty() {
        let lines: Vec<String> = lost.iter().map(|name| format!("lost {name}")).collect();
        let words = format!("quit\n{}\n", lines.join("\n"));
        let mut write = |at| -> std::io::Result<()> {
            file.seek(at)?;
            file.write_all(words.as_bytes())?;
            file.sync_data()
        };
        if let Err(error) = write(SeekFrom::End(0)) {
            super::event("quit", &format!("no room to add what wasn't saved to the run's note ({error})"));
            if file.set_len(0).and_then(|()| file.seek(SeekFrom::Start(0))).is_ok() {
                let _ = file.write_all(words.as_bytes()).and_then(|()| file.sync_data());
            }
        }
        return;
    }
    let _ = file.set_len(0);
    let removed = std::fs::remove_file(path).is_ok();
    drop(file);
    if !removed {
        let _ = std::fs::remove_file(path);
    }
}

/// What a run left in its file.
#[derive(Default)]
struct Left {
    version: Option<String>,
    started: Option<ZonedDateTime>,
    /// A panic was noted.
    crashed: bool,
    /// It says when its window is up, which it did if `opened`.
    starting: bool,
    opened: bool,
    /// It had saved everything and was letting go of the rest, for so many seconds at most.
    closing: Option<u64>,
    quiet: bool,
    /// It tried software graphics.
    software: bool,
    /// It couldn't start, and said so in a message.
    message: bool,
    /// It ended as it should, with changes saved nowhere.
    quit: bool,
    /// Those changes, also of a run ended while it quit.
    lost: Vec<String>,
    sign_in: Option<String>,
    /// How many starts in a row before it didn't finish.
    unfinished: u32,
}

impl Left {
    /// What the file holds, or `None` when it is empty (nothing was left). Lines it doesn't know
    /// are passed over, as an older version passes over these.
    fn read(left: &str) -> Option<Left> {
        if left.trim().is_empty() {
            return None;
        }
        let mut read = Left::default();
        for line in left.lines() {
            if let Some(said) = line.strip_prefix("SoftPresenter ") {
                read.version = Some(said.trim().chars().take(40).collect::<String>());
            } else if let Some(at) = line.strip_prefix("started ") {
                read.started = crate::when::read_rfc3339(at.trim()).map(|at| at.with_time_zone(TimeZone::system()));
            } else if let Some(said) = line.strip_prefix("sign-in ") {
                read.sign_in = Some(said.trim().to_owned());
            } else if let Some(name) = line.strip_prefix("lost ") {
                if !read.lost.iter().any(|lost| lost == name) {
                    read.lost.push(name.to_owned());
                }
            } else if let Some(name) = line.strip_prefix("saved ") {
                read.lost.retain(|lost| lost != name);
            } else if let Some(said) = line.strip_prefix("closing ") {
                // (Never longer than any limit there is, whatever a damaged file says.)
                read.closing = said.trim().parse().ok().map(|seconds: u64| seconds.min(120));
            } else if let Some(said) = line.strip_prefix("unfinished ") {
                read.unfinished = said.trim().parse().unwrap_or(0);
            } else {
                match line.trim() {
                    "crashed" => read.crashed = true,
                    "starting" => read.starting = true,
                    "opened" => read.opened = true,
                    "quiet" => read.quiet = true,
                    "software" => read.software = true,
                    "message" => read.message = true,
                    "quit" => read.quit = true,
                    _ => {}
                }
            }
        }
        Some(read)
    }

    /// How many starts in a row up to this one ended before the window was up: 0 when this one's
    /// was, or it doesn't say, or what ended it was no crash. A panic noted is a crash whatever
    /// else; without one, a quiet copy was killed by its test, one that said why it failed
    /// was closed at its message, and one of another sign-in, or from
    /// before the computer last started, went with a shut-down, a restart or a sign-out.
    fn unfinished_starts(&self, sign_in: Option<&str>, computer_started: impl FnOnce() -> Option<i64>) -> u32 {
        if !self.starting || self.opened || self.quit {
            return 0;
        }
        if !self.crashed {
            let another_sign_in = matches!((self.sign_in.as_deref(), sign_in), (Some(its), Some(this)) if its != this);
            if self.quiet || self.message || another_sign_in {
                return 0;
            }
            if let (Some(at), Some(computer)) = (&self.started, computer_started())
                && at.timestamp().as_second() < computer
            {
                return 0;
            }
        }
        self.unfinished.saturating_add(1)
    }

    /// Whether a copy still running is starting, or `None` when its window is up or it doesn't
    /// say. A clock put back since counts as no time.
    fn starting_now(&self, now: &ZonedDateTime) -> Option<Starting> {
        let started = self.started.as_ref().filter(|_| self.starting && !self.opened)?;
        if self.message {
            return Some(Starting::SaysWhyNot);
        }
        let seconds = now.timestamp().as_second() - started.timestamp().as_second();
        Some(Starting::For(Duration::from_secs(u64::try_from(seconds).unwrap_or(0))))
    }

    /// What the log says of a run that left its file behind.
    fn how_it_ended(&self, now: &ZonedDateTime) -> String {
        let when = self.started.as_ref().map(|at| {
            let format = if at.date() == now.date() { "%H:%M" } else { "%Y-%m-%d %H:%M" };
            format!("started {}", crate::when::written(format, at))
        });
        let about = match (&self.version, when) {
            (Some(version), Some(when)) => format!(" ({version}, {when})"),
            (Some(said), None) => format!(" ({said})"),
            (None, Some(said)) => format!(" ({said})"),
            (None, None) => String::new(),
        };
        if self.quit {
            return format!("the last run{about} quit with changes it could not save: {}", self.lost.join(", "));
        }
        let how = if self.crashed {
            "it crashed".to_owned()
        } else {
            let outside = if cfg!(windows) {
                "Task Manager"
            } else if cfg!(target_os = "macos") {
                "Force Quit"
            } else {
                "a kill"
            };
            format!("it crashed, or was closed from outside ({outside}, a shutdown)")
        };
        let lost = match self.lost.as_slice() {
            [] => String::new(),
            lost => format!(", with changes it had not saved yet: {}", lost.join(", ")),
        };
        format!("the last run{about} ended without quitting: {how}{lost}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_is_closing_says_for_how_long_at_most() {
        let closing = |left: &str| Left::read(left).unwrap().closing;
        let runs = "SoftPresenter 1.2.0\nstarting\nopened\n";
        assert_eq!(closing(runs), None);
        assert_eq!(closing(&format!("{runs}closing 58\n")), Some(58));
        assert_eq!(closing(&format!("{runs}closing 99999\n")), Some(120));
        assert_eq!(closing(&format!("{runs}closing soon\n")), None);
    }

    /// A copy that died while it was closing leaves a note that says so: the next one to run writes its
    /// own in its place, or every start after that would wait for a copy that isn't going.
    #[test]
    fn the_copy_after_one_that_died_closing_is_not_taken_for_closing() {
        let folder = folder("died-closing");
        let closing = || Left::read(&std::fs::read_to_string(folder.join(NAME)).unwrap()).unwrap().closing;
        let (mut file, _) = start(&folder, "2026-12-26T10:00:00+01:00");
        add(&mut file, "opened");
        add(&mut file, "closing 58");
        assert_eq!(closing(), Some(58));
        drop(file);
        let (mut file, said) = start(&folder, "2026-12-26T10:05:00+01:00");
        assert!(said.is_some(), "it never quit");
        assert_eq!(closing(), None, "while it starts");
        add(&mut file, "opened");
        assert_eq!(closing(), None, "and while it runs");
        end(file, &folder.join(NAME), &[]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn folder(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("softpresenter-last-run-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn at(time: &str) -> ZonedDateTime {
        crate::when::read_rfc3339(time).unwrap().with_time_zone(TimeZone::system())
    }

    fn this(version: &'static str, now: ZonedDateTime) -> This<'static> {
        This { version, now, sign_in: Some("one".to_owned()), quiet: false, may_try_software: true }
    }

    /// One start in `folder` by `this`: its file held, and what the log said of the last run. The start
    /// before let the file go, but a program another test starts at that moment has it too, until it
    /// runs: its lock goes a moment later.
    fn held(
        folder: &Path,
        this: &This<'_>,
        computer_started: Option<i64>,
        tell: impl FnOnce(Told) -> bool,
    ) -> (File, Option<String>) {
        match begin_in(folder, this, until(long_enough()), || computer_started, tell) {
            Begun::Held(file, said) => (file, said),
            Begun::InUse => panic!("the file was in use for 10 seconds"),
            Begun::Failed => panic!("the file couldn't be made"),
        }
    }

    fn long_enough() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    /// The start: the file held, and what the log said of the last run.
    fn start(folder: &Path, time: &str) -> (File, Option<String>) {
        held(folder, &this("0.9.0-dev.7", at(time)), None, |_| true)
    }

    /// What the log says of the run started at that time and left without quitting.
    fn said_of(time: &str, how: &str) -> String {
        format!("the last run (0.9.0-dev.7, started {}) ended without quitting: {how}", at(time).strftime("%H:%M"))
    }

    const OUTSIDE: &str = if cfg!(windows) {
        "it crashed, or was closed from outside (Task Manager, a shutdown)"
    } else if cfg!(target_os = "macos") {
        "it crashed, or was closed from outside (Force Quit, a shutdown)"
    } else {
        "it crashed, or was closed from outside (a kill, a shutdown)"
    };

    #[test]
    fn a_run_left_behind_is_said_once_and_a_quit_leaves_nothing() {
        let folder = folder("left");
        let marker = folder.join(NAME);
        let (file, said) = start(&folder, "2026-11-26T10:15:00+01:00");
        assert_eq!(said, None, "the first run: nothing before it");
        assert!(std::fs::read_to_string(&marker).unwrap().starts_with("SoftPresenter 0.9.0-dev.7\nstarted 2026-11-"));
        end(file, &marker, &[]);
        assert!(!marker.exists(), "quitting leaves no file");
        let (file, said) = start(&folder, "2026-11-26T11:00:00+01:00");
        assert_eq!(said, None, "the run before quit");
        // Closed from outside: the file is let go without being removed, as when the app is killed.
        drop(file);
        let (file, said) = start(&folder, "2026-11-26T11:30:00+01:00");
        assert_eq!(said.as_deref(), Some(said_of("2026-11-26T11:00:00+01:00", OUTSIDE).as_str()));
        end(file, &marker, &[]);
        let (file, said) = start(&folder, "2026-11-26T12:00:00+01:00");
        assert_eq!(said, None, "said once: the run that said it quit");
        end(file, &marker, &[]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A run that quit with changes saved nowhere: the next start says which, once, and it is no crash
    /// and no unfinished start.
    #[test]
    fn changes_a_quit_could_save_nowhere_are_told_to_the_next_start_once() {
        let folder = folder("lost");
        let marker = folder.join(NAME);
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let (_, file) = told_all(&folder, &run, None);
        end(file, &marker, &["Hill Road".to_owned(), "Молитва".to_owned()]);
        let mut told = None;
        let (file, said) = held(&folder, &run, None, |now| {
            told = Some(now);
            true
        });
        let told = told.expect("told");
        assert_eq!((told.unfinished, told.lost), (0, vec!["Hill Road".to_owned(), "Молитва".to_owned()]));
        let said = said.expect("said");
        assert!(said.ends_with(") quit with changes it could not save: Hill Road, Молитва"), "{said}");
        end(file, &marker, &[]);
        let (told, _file) = told_all(&folder, &run, None);
        assert!(told.lost.is_empty() && !marker.metadata().unwrap().len().eq(&0), "said once");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// However many long titles are named, the lines that stand for the rest go in, in every language,
    /// and so do the settings files saved apart from the library's writer.
    #[test]
    fn there_is_always_room_for_the_lines_that_stand_for_many_changes() {
        let mut lost = Vec::new();
        let title = |number: usize| in_a_line(&format!("{number} {}", "Господь ".repeat(20)));
        while has_room(&lost, &title(lost.len()), LOST_AT_MOST - FOR_ALWAYS) {
            lost.push(title(lost.len()));
        }
        assert!(lost.len() > 5);
        for language in crate::i18n::Language::ALL {
            let mut lost = lost.clone();
            let lines = crate::i18n::with_language(language, crate::writer::lines_for_many);
            for name in lines.into_iter().chain(["outputs", "sources", "mixer", "mirror"]) {
                assert!(has_room(&lost, name, LOST_AT_MOST), "{language:?}: {name}");
                lost.push(name.to_owned());
            }
        }
    }

    /// A long quit that named one song after another, each written after all, and then one more: the next
    /// start reads its whole note, so it tells only that one, and that the run quit, if it did.
    #[test]
    fn a_note_with_many_names_taken_back_tells_only_what_is_still_lost() {
        let folder = folder("lost-many");
        let marker = folder.join(NAME);
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let (_, mut file) = told_all(&folder, &run, None);
        add(&mut file, "opened");
        for number in 0..200 {
            add(&mut file, &format!("lost Господь мой пастырь {number}"));
            add(&mut file, &format!("saved Господь мой пастырь {number}"));
        }
        add(&mut file, "lost Hill Road");
        assert!(marker.metadata().unwrap().len() > 8192);
        let left = std::fs::read_to_string(&marker).unwrap();
        drop(file);
        let (told, file) = told_all(&folder, &run, None);
        assert_eq!((told.unfinished, told.lost), (0, vec!["Hill Road".to_owned()]));
        drop(file);

        // The same, and it quit in the end: without that line, its start would count as unfinished.
        std::fs::write(&marker, left.replace("opened\n", "")).unwrap();
        let file = OpenOptions::new().read(true).write(true).open(&marker).unwrap();
        end(file, &marker, &["Hill Road".to_owned()]);
        let (told, _file) = told_all(&folder, &run, None);
        assert_eq!((told.unfinished, told.lost), (0, vec!["Hill Road".to_owned()]));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A run ended while its quit still waited for changes to be saved: the next start names those not
    /// saved by then, each once.
    #[test]
    fn a_run_ended_while_it_still_saved_names_what_was_not_saved_by_then() {
        let folder = folder("lost-midway");
        let marker = folder.join(NAME);
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let (_, mut file) = told_all(&folder, &run, None);
        for line in ["opened", "lost outputs", "lost mixer", "lost sources", "saved mixer", "lost outputs"] {
            add(&mut file, line);
        }
        drop(file);
        let (told, file) = told_all(&folder, &run, None);
        assert_eq!((told.unfinished, told.lost), (0, vec!["outputs".to_owned(), "sources".to_owned()]));
        end(file, &marker, &[]);
        let left = Left::read("SoftPresenter 1.1.0\nstarting\nopened\nlost outputs\nlost mixer\nsaved mixer\n");
        let said = left.expect("a run").how_it_ended(&at("2026-12-23T10:00:00+01:00"));
        assert!(said.contains("ended without quitting") && said.ends_with("not saved yet: outputs"), "{said}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A file left by a version that wrote its start with chrono, to a millionth of a second.
    #[test]
    fn a_file_left_by_an_older_version_says_when_it_started() {
        let left = "SoftPresenter 0.9.0-dev.35\nstarted 2026-12-13T16:30:12.345678-06:00\n";
        let started = at("2026-12-13T16:30:12-06:00");
        let next_week = started.checked_add(jiff::SignedDuration::from_hours(24 * 7)).unwrap();
        assert_eq!(
            Left::read(left).map(|left| left.how_it_ended(&next_week)).as_deref(),
            Some(
                format!(
                    "the last run (0.9.0-dev.35, started {}) ended without quitting: {OUTSIDE}",
                    started.strftime("%Y-%m-%d %H:%M")
                )
                .as_str()
            )
        );
    }

    #[test]
    fn a_run_that_panicked_crashed_and_one_from_another_day_says_its_date() {
        let folder = folder("crashed");
        let (mut file, _) = start(&folder, "2026-11-26T10:15:00+01:00");
        add(&mut file, "crashed");
        drop(file);
        let (file, said) = start(&folder, "2026-11-26T10:20:00+01:00");
        assert_eq!(said.as_deref(), Some(said_of("2026-11-26T10:15:00+01:00", "it crashed").as_str()));
        drop(file);
        let started = at("2026-11-26T10:20:00+01:00");
        let next_day = started.checked_add(jiff::SignedDuration::from_hours(24)).unwrap();
        let said = held(&folder, &this("0.9.0-dev.8", next_day.clone()), None, |_| true).1.unwrap();
        assert_eq!(
            said,
            format!(
                "the last run (0.9.0-dev.7, started {}) ended without quitting: {OUTSIDE}",
                started.strftime("%Y-%m-%d %H:%M")
            )
        );
        // A file that holds something else still says the run didn't quit; an empty one says nothing.
        assert_eq!(
            Left::read("garbled\n").map(|left| left.how_it_ended(&next_day)).as_deref(),
            Some(format!("the last run ended without quitting: {OUTSIDE}").as_str())
        );
        assert!(Left::read("").is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// One start in `folder` by `this`: how many starts before it in a row it was told didn't
    /// finish, with its file held.
    fn told(folder: &Path, this: &This<'_>, computer_started: Option<i64>) -> (u32, File) {
        let (told, file) = told_all(folder, this, computer_started);
        (told.unfinished, file)
    }

    /// The same, with whether it tries software graphics.
    fn told_all(folder: &Path, this: &This<'_>, computer_started: Option<i64>) -> (Told, File) {
        let mut said = None;
        let (file, _) = held(folder, this, computer_started, |told| {
            said = Some(told);
            true
        });
        (said.expect("told before the file is held"), file)
    }

    /// Starts that never finish go from the computer's own graphics to software's and back, each
    /// in turn, whichever ends them: no crash of the one keeps the other from being tried, not even
    /// one a panic noted, which counts after a restart too.
    #[test]
    fn unfinished_starts_try_software_graphics_and_the_computers_own_in_turn() {
        let folder = folder("turns");
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let mut tried = Vec::new();
        for start in 0..7 {
            let after_a_restart = This { sign_in: Some(format!("sign-in {start}")), ..this("1.1.0", run.now.clone()) };
            let (told, mut file) = told_all(&folder, &after_a_restart, None);
            assert_eq!(told.unfinished, start);
            tried.push(told.software);
            add(&mut file, "crashed");
        }
        assert_eq!(tried, [false, false, true, false, true, false, true]);
        // Where they may not be tried (a Mac, graphics the person chose) they never are.
        let never = This { may_try_software: false, ..this("1.1.0", run.now.clone()) };
        assert!(!told_all(&folder, &never, None).0.software);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Graphics that end every start: once software graphics got one through, one more dead start is
    /// enough to go back to them, until the computer's own get one through.
    #[test]
    fn after_software_graphics_worked_one_dead_start_is_enough_until_the_usual_ones_work() {
        let folder = folder("worked");
        let marker = folder.join(NAME);
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let dead = |software| {
            let (told, _) = told_all(&folder, &run, None);
            assert_eq!(told.software, software, "after {} unfinished", told.unfinished);
        };
        let finishes = |software| {
            let (told, mut file) = told_all(&folder, &run, None);
            assert_eq!(told.software, software, "after {} unfinished", told.unfinished);
            add(&mut file, "opened");
            finished_with(&folder, if software { DrawnWith::Software } else { DrawnWith::Usual });
            end(file, &marker, &[]);
        };
        dead(false);
        dead(false);
        finishes(true);
        for _ in 0..2 {
            dead(false);
            finishes(true);
        }
        finishes(false);
        assert!(!folder.join(WORKED).exists(), "the usual graphics work: all is forgotten");
        dead(false);
        dead(false);
        finishes(true);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The start went on without waiting for the answer, so it draws as usual, and says so.
    #[test]
    fn a_start_that_was_not_told_in_time_does_not_say_it_tried_software_graphics() {
        let folder = folder("late");
        std::fs::write(folder.join(NAME), "unfinished 1\nstarting\ncrashed\n").unwrap();
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        assert!(matches!(
            begin_in(&folder, &run, until(long_enough()), || None, |told| !told.software),
            Begun::Held(..)
        ));
        let note = std::fs::read_to_string(folder.join(NAME)).unwrap();
        assert!(note.contains("unfinished 2\n") && !note.contains("software"), "{note}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn starts_that_end_before_the_window_is_up_are_counted_until_one_finishes() {
        let folder = folder("unfinished");
        let marker = folder.join(NAME);
        let run = this("1.1.0", at("2026-12-23T10:00:00+01:00"));
        let (unfinished, file) = told(&folder, &run, None);
        assert_eq!(unfinished, 0, "the first start of all");
        // It ends there: a crash no panic noted, the file let go as it is.
        drop(file);
        let (unfinished, mut file) = told(&folder, &run, None);
        assert_eq!(unfinished, 1);
        add(&mut file, "crashed");
        drop(file);
        let (unfinished, file) = told(&folder, &run, None);
        assert_eq!(unfinished, 2, "two in a row");
        drop(file);
        let (unfinished, mut file) = told(&folder, &run, None);
        assert_eq!(unfinished, 3, "and on, until one finishes");
        add(&mut file, "opened");
        drop(file);
        let (unfinished, file) = told(&folder, &run, None);
        assert_eq!(unfinished, 0, "that one's window was up: whatever ended it wasn't the start");
        // One that ends by itself (a quit, a failed start's message) leaves nothing.
        end(file, &marker, &[]);
        assert_eq!(told(&folder, &run, None).0, 0);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_start_ended_by_a_shut_down_a_test_or_an_older_version_is_no_crash() {
        let started = at("2026-12-23T10:00:00+01:00");
        let second = started.timestamp().as_second();
        let time = crate::when::rfc3339(&started);
        let left = |lines: &str| Left::read(&format!("SoftPresenter 1.1.0\nstarted {time}\n{lines}")).unwrap();
        let count = |lines: &str, sign_in: Option<&str>, computer| left(lines).unfinished_starts(sign_in, || computer);
        assert_eq!(count("sign-in one\nstarting\n", Some("one"), None), 1, "the same sign-in: a crash");
        assert_eq!(count("sign-in one\nstarting\n", Some("two"), None), 0, "another: signed out, or shut down");
        assert_eq!(count("sign-in one\nstarting\n", None, None), 1, "not known now");
        assert_eq!(count("starting\n", None, Some(second - 60)), 1, "the computer has run since before it");
        assert_eq!(count("starting\n", None, Some(second + 60)), 0, "the computer started again after it");
        assert_eq!(count("quiet\nstarting\n", None, None), 0, "a test's copy, killed");
        assert_eq!(count("starting\nmessage\n", None, None), 0, "it had said why it couldn't start");
        // A panic is a crash whatever came after it, in a quiet copy too.
        assert_eq!(count("sign-in one\nstarting\ncrashed\n", Some("two"), Some(second + 60)), 1);
        assert_eq!(count("quiet\nunfinished 1\nstarting\ncrashed\n", None, None), 2);
        // Version 1.0.0 and before never said whether the start finished.
        assert_eq!(count("", None, None), 0);
        assert_eq!(count("crashed\n", None, None), 0);
        assert_eq!(count("unfinished many\nstarting\n", None, None), 1, "a count that can't be read");
        assert_eq!(count(&format!("unfinished {}\nstarting\n", u32::MAX), None, None), u32::MAX);
        assert_eq!(boot_time("{ sec = 1766380000, usec = 123456 } Mon Dec 22 01:46:40 2025\n"), Some(1_766_380_000));
        assert_eq!(boot_time(""), None);
    }

    #[test]
    fn a_copy_still_starting_says_for_how_long_and_one_whose_window_is_up_does_not() {
        let started = at("2026-12-23T10:00:00+01:00");
        let time = crate::when::rfc3339(&started);
        let after = |seconds| started.checked_add(jiff::SignedDuration::from_secs(seconds)).unwrap();
        let starting = |lines: &str, seconds| {
            Left::read(&format!("SoftPresenter 1.1.0\nstarted {time}\n{lines}")).unwrap().starting_now(&after(seconds))
        };
        let whole = |seconds| Some(Starting::For(Duration::from_secs(seconds)));
        assert_eq!(starting("starting\n", 95), whole(95));
        assert_eq!(starting("starting\nmessage\n", 3600), Some(Starting::SaysWhyNot));
        assert_eq!(starting("starting\n", -3600), whole(0), "the clock was put back");
        assert_eq!(starting("starting\nopened\n", 95), None);
        assert_eq!(starting("", 95), None, "an older version doesn't say");
        assert!(Left::read("starting\n").unwrap().starting_now(&started).is_none(), "no time to go by");
    }

    /// The copy before is still quitting as this one starts: its file is tried again, and taken once
    /// it is let go.
    #[cfg(unix)]
    #[test]
    fn a_file_in_use_for_a_moment_is_tried_again_and_taken() {
        let folder = folder("moment");
        let mut first = Some(start(&folder, "2026-11-26T10:15:00+01:00").0);
        let mut wait = until(long_enough());
        let again = || {
            if let Some(first) = first.take() {
                end(first, &folder.join(NAME), &[]);
            }
            wait()
        };
        let run = this("0.9.0-dev.8", at("2026-11-26T10:16:00+01:00"));
        let Begun::Held(file, said) = begin_in(&folder, &run, again, || None, |_| true) else {
            panic!("it was let go");
        };
        assert!(first.is_none(), "it was in use at first");
        assert_eq!(said, None, "the one before had quit");
        let noted = std::fs::read_to_string(folder.join(NAME)).unwrap();
        assert!(noted.contains("0.9.0-dev.8"), "this run's own file: {noted}");
        end(file, &folder.join(NAME), &[]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The waiting ends when its time has come, well before the start stops waiting to be told.
    #[test]
    fn a_file_in_use_is_not_tried_for_longer_than_the_start_waits() {
        assert!(TRY_FOR < TELL_WITHIN);
        assert!(!until(Instant::now())(), "its time has come");
        let mut wait = until(Instant::now() + Duration::from_millis(50));
        // Each wait but the last is at least a moment long, so it ends after a few.
        assert!((0..1000).any(|_| !wait()), "it comes to an end");
    }

    #[cfg(unix)]
    #[test]
    fn a_second_copy_on_the_same_folder_leaves_the_first_ones_file_alone() {
        let folder = folder("two");
        let other = self::folder("two-other");
        let (first, _) = start(&folder, "2026-11-26T10:15:00+01:00");
        // Tried once more, and still held.
        let mut more = true;
        assert!(
            matches!(
                begin_in(
                    &folder,
                    &this("0.9.0-dev.99", ZonedDateTime::now()),
                    || std::mem::take(&mut more),
                    || None,
                    |_| panic!("nothing is told")
                ),
                Begun::InUse
            ),
            "the first copy holds it"
        );
        // Another data folder has a file of its own.
        let (elsewhere, said) = start(&other, "2026-11-26T10:16:00+01:00");
        assert_eq!(said, None);
        let held = std::fs::read_to_string(folder.join(NAME)).unwrap_or_default();
        assert!(!held.contains("dev.99"), "unchanged by the second copy: {held}");
        end(first, &folder.join(NAME), &[]);
        assert!(!folder.join(NAME).exists());
        end(elsewhere, &other.join(NAME), &[]);
        assert!(!other.join(NAME).exists());
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&other);
    }
}
