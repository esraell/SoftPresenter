//! What is kept on disk of the run that is going, so that it isn't lost when the run ends without
//! quitting: a freeze ended with Force Quit, a crash in a driver, a power cut. All of it is in one
//! folder, `this-run`, among the anonymous reports' own files (`anonymous-reports`, beside the
//! log):
//!
//! | File | What it says | Written | Removed |
//! |---|---|---|---|
//! | `pid` | the number the system gave the program | as the folder is made | with the folder |
//! | `report.json.gz` | the next report, just as it would go if it went now (the format of `format`, checked, as in the queue) | once a minute, and within 15 s of a freeze (at once for the first) | as the report itself is queued; one with nothing new in it takes its place |
//! | `starting` | the window isn't up yet (empty) | as the folder is made, by a run whose reports are on from its start | within a second or so of the window being up |
//! | `frozen` | the window's thread or the screens' has been busy over three seconds (empty) | by the watchdog, as it notes the freeze | by the watchdog, once neither is frozen |
//! | `panicked` | there was a panic (empty; what it said is in `crash-<time>.json`, beside the folder) | by the panic hook | a minute later, if the app is still going |
//! | `quit` | the app has quit (empty) | as the app has quit | with the folder, usually at once: it stays only when `report.json.gz` had no time to be queued |
//!
//! The folder is there only while reports are on and the person has been told: the reporter makes
//! it then ([`begin`]), nothing here writes without it, and turning reports off deletes it. So one
//! whose program is gone was left by a run whose reports were on, and unless it has `quit`, that
//! run ended without quitting. How is said by a code, the first of these that is so: `ended_panic`
//! (`panicked`), `ended_starting` (`starting`), `ended_frozen` (`frozen`), or else `ended_unknown`,
//! which is all that can be said of the rest: from here a crash no panic notes, a kill, a shut-down
//! and a power cut look the same.
//!
//! **Taking it.** Whoever takes what a run left first renames the folder ([`take`]), and only the
//! one whose rename succeeds may queue anything of it: that is what keeps an end from being counted
//! twice, by this program's next start and by any other that looks. Look at `pid` first, and again
//! after the rename: a folder may be the next run's by then.
//!
//! The marks are written by the watchdog, the panic hook and the quit, not by the reporter, which
//! may be waiting for the network at that moment. The one lock here is held for a small write at a
//! time, and never by a thread that is drawing: a frozen thread can't be holding it.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::format::MAX_SENT;

const FOLDER: &str = "this-run";
/// A folder being taken is called this, and the number of the program that takes it.
const TAKEN: &str = "this-run-taken-";
const REPORT: &str = "report.json.gz";
const PID: &str = "pid";

/// A mark on the run that is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Starting,
    Frozen,
    Panicked,
    Quit,
}

impl Mark {
    fn name(self) -> &'static str {
        match self {
            Mark::Starting => "starting",
            Mark::Frozen => "frozen",
            Mark::Panicked => "panicked",
            Mark::Quit => "quit",
        }
    }
}

/// The folder is this program's own: made by [`begin`]. Another copy that couldn't be kept off
/// this one's folder writes nothing in it.
static OURS: AtomicBool = AtomicBool::new(false);
/// This program has quit: a reporter still at work then begins no folder, which would look like that
/// of a run that ended without quitting.
static ENDED: AtomicBool = AtomicBool::new(false);
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn folder(reports: &Path) -> PathBuf {
    reports.join(FOLDER)
}

/// What a run that is over left.
#[derive(Debug, PartialEq, Eq)]
pub struct Left {
    /// The report it would have sent next, compressed, if it had kept one yet.
    pub report: Option<Vec<u8>>,
    /// The code of how it ended, unless it quit.
    pub ended: Option<&'static str>,
}

/// Takes what the last run left, and the folder with it. Nothing when it left nothing, or another
/// program takes it.
pub fn take(reports: &Path) -> Option<Left> {
    let _held = lock();
    // One that was being taken when that program was killed: nobody comes back for it, and taking it
    // now might count its end twice.
    clear_taken(reports);
    let taken = reports.join(format!("{TAKEN}{}", std::process::id()));
    std::fs::rename(folder(reports), &taken).ok()?;
    let has = |mark: Mark| taken.join(mark.name()).exists();
    let ended = if has(Mark::Quit) {
        None
    } else if has(Mark::Panicked) {
        Some("ended_panic")
    } else if has(Mark::Starting) {
        Some("ended_starting")
    } else if has(Mark::Frozen) {
        Some("ended_frozen")
    } else {
        Some("ended_unknown")
    };
    let left = Left { report: read_report(&taken.join(REPORT)), ended };
    let _ = std::fs::remove_dir_all(&taken);
    Some(left)
}

/// A report that was kept or waits, if it is no longer than one that is sent may be: a longer file isn't one.
pub fn read_report(file: &Path) -> Option<Vec<u8>> {
    let mut report = Vec::new();
    std::fs::File::open(file).ok()?.take(MAX_SENT as u64 + 1).read_to_end(&mut report).ok()?;
    (report.len() <= MAX_SENT).then_some(report)
}

/// The report the program with this number has kept, looked at and left where it is, for the watcher
/// (`watcher`): what it says of the computer is so of a crash that ended that program too.
pub fn kept_by(reports: &Path, program: u32) -> Option<Vec<u8>> {
    let folder = folder(reports);
    let noted = std::fs::read_to_string(folder.join(PID)).ok()?;
    (noted == program.to_string()).then(|| read_report(&folder.join(REPORT)))?
}

/// Makes this run's folder. `starting`: its window isn't up yet. Where a folder is there already
/// (one that couldn't be taken), nothing is kept of this run rather than mixed with it.
pub fn begin(reports: &Path, starting: bool) {
    let _held = lock();
    if ENDED.load(Relaxed) {
        return;
    }
    let folder = folder(reports);
    let _ = std::fs::create_dir_all(reports);
    let made = std::fs::create_dir(&folder).is_ok();
    OURS.store(made, Relaxed);
    if made {
        let _ = std::fs::write(folder.join(PID), std::process::id().to_string());
        if starting {
            put(reports, Mark::Starting);
        }
    }
}

/// Puts a mark on this run.
pub fn mark(reports: &Path, mark: Mark) {
    let _held = lock();
    put(reports, mark);
}

/// The same from the panic hook, which never waits.
pub fn mark_now(reports: &Path, mark: Mark) {
    if let Ok(_held) = LOCK.try_lock() {
        put(reports, mark);
    }
}

fn put(reports: &Path, mark: Mark) {
    // Without the folder the write fails, which is right: nothing is kept of this run.
    let file = folder(reports).join(mark.name());
    if OURS.load(Relaxed) && !file.exists() {
        let _ = std::fs::write(file, "");
    }
}

/// Takes a mark off this run again.
pub fn unmark(reports: &Path, mark: Mark) {
    let _held = lock();
    if OURS.load(Relaxed) {
        let _ = std::fs::remove_file(folder(reports).join(mark.name()));
    }
}

/// Keeps the next report as it stands, in place of the one kept before.
pub fn keep(reports: &Path, report: &[u8]) {
    let _held = lock();
    if !OURS.load(Relaxed) {
        return;
    }
    let folder = folder(reports);
    let part = folder.join("report.part");
    if std::fs::write(&part, report).is_ok() {
        let _ = std::fs::rename(part, folder.join(REPORT));
    }
}

/// Lets the kept report go: what it holds is about to be queued.
pub fn let_go(reports: &Path) {
    let _held = lock();
    if OURS.load(Relaxed) {
        let _ = std::fs::remove_file(folder(reports).join(REPORT));
    }
}

/// The app has quit. The folder goes, or, when the last report had no time to be queued and may
/// still be sent (`stays`), it stays with the mark of a quit, for the next start to queue it.
pub fn quit(reports: &Path, stays: bool) {
    let _held = lock();
    ENDED.store(true, Relaxed);
    if !OURS.load(Relaxed) {
        return;
    }
    // First, so that a folder that can't be deleted says so too.
    put(reports, Mark::Quit);
    let folder = folder(reports);
    if !stays {
        let _ = std::fs::remove_file(folder.join(REPORT));
    }
    if !folder.join(REPORT).exists() {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// Deletes all of it: reports were turned off, or the install has a new number. Whether nothing is
/// left. (While something is, the folder is still this run's, so that a quit can say so.)
pub fn clear(reports: &Path) -> bool {
    let _held = lock();
    let folder = folder(reports);
    let gone = !folder.exists() || std::fs::remove_dir_all(&folder).is_ok();
    if gone {
        OURS.store(false, Relaxed);
    }
    clear_taken(reports) && gone
}

/// Deletes what was being taken by a program that ended before it was done.
fn clear_taken(reports: &Path) -> bool {
    let mut all = true;
    for entry in std::fs::read_dir(reports).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(TAKEN) {
            all &= std::fs::remove_dir_all(entry.path()).is_ok();
        }
    }
    all
}

/// The tests' programs start one after another in one.
#[cfg(test)]
pub fn another_program() {
    ENDED.store(false, Relaxed);
}
