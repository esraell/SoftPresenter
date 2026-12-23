//! What a crash that no panic notes was (an access violation in a graphics driver or a system library,
//! an abort, a stack that ran out), as the system itself wrote it down. **Nothing of ours runs inside a
//! process that is crashing:** there is no signal handler and no exception filter. The watcher reads,
//! after the end, what the system keeps of every crash anyway:
//!
//! - **Windows**: the code the process ended with (for a crash, the exception's code) and the
//!   "Application Error" record in the Application log (the module and the offset), through
//!   `sp_winapi::ended`.
//! - **A Mac**: the crash file the system writes in `~/Library/Logs/DiagnosticReports` (the exception,
//!   the signal and the first steps of the thread that crashed, as a module's name and an offset).
//!   Without that file in time the end is not called a crash.
//! - **Linux**: nothing says how the app ended.
//!
//! No path, memory or symbol is read into the report, and a module is named only when it is the
//! program (always `softpresenter`, whatever its file is called) or the system's.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::CrashRecord;

/// How long the system's record is waited for, and how often it is looked for.
const SYSTEM_WAIT: Duration = Duration::from_secs(3);
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How many steps of the thread that crashed are kept.
const STEPS: usize = 12;

/// What the system wrote of a crash: what ended the process, and the first steps of the thread
/// that crashed, each a module's name (or "other") and an offset into it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Native {
    /// `EXC_BAD_ACCESS (SIGSEGV)`, `exception c0000005`.
    pub what: String,
    pub thread: Option<String>,
    pub steps: Vec<(String, u64)>,
}

impl Native {
    /// The crash as a record like a panic's, which the reporter makes into a crash report: the
    /// message says what ended the process, and each step is a line of the backtrace.
    pub fn record(&self, uptime_s: u64) -> CrashRecord {
        CrashRecord {
            message: format!("Ended by {}", self.what),
            location: String::new(),
            thread: self.thread.clone().unwrap_or_default(),
            backtrace: self
                .steps
                .iter()
                .enumerate()
                .map(|(at, (module, offset))| format!("{at:4}: {module} + 0x{offset:x}"))
                .collect::<Vec<_>>()
                .join("\n"),
            uptime_s,
        }
    }
}

/// Which system's folders are the system's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mac,
    Windows,
}

/// Where each system keeps its own libraries and drivers. Not all of `/System`, whose `Volumes` leads to
/// everybody's files too, nor all of the Windows folder, where any program may leave one (`Temp`).
const MAC_SYSTEM: [&str; 6] = [
    "/System/Library/",
    "/System/iOSSupport/",
    "/System/Cryptexes/",
    "/System/Volumes/Preboot/Cryptexes/",
    "/usr/lib/",
    "/Library/Apple/",
];
const WINDOWS_SYSTEM: [&str; 3] = ["\\system32\\", "\\syswow64\\", "\\winsxs\\"];

/// A module's name for a report, from its whole path: `softpresenter` for the program itself, the
/// file's name for a module in the system's own folders, if it holds nothing but letters, digits and
/// `. _ + -`; "other" for any other. The path, which may hold an account's name, is never kept, nor what
/// the program's own file or folder was renamed to.
pub fn module_name(path: &str, kind: Kind, program: &Path, windows_folder: &str) -> String {
    let plain_path = |path: &str| match kind {
        Kind::Mac => path.to_owned(),
        Kind::Windows => path.to_lowercase().replace('/', "\\"),
    };
    let whole = plain_path(path);
    if !whole.is_empty() && program.to_str().is_some_and(|program| plain_path(program) == whole) {
        return "softpresenter".to_owned();
    }
    let known = match kind {
        Kind::Mac => MAC_SYSTEM.iter().any(|root| whole.starts_with(root)),
        Kind::Windows => {
            let windows = plain_path(windows_folder);
            let windows = windows.trim_end_matches('\\');
            !windows.is_empty()
                && whole
                    .strip_prefix(windows)
                    .is_some_and(|rest| WINDOWS_SYSTEM.iter().any(|folder| rest.starts_with(folder)))
        }
    };
    let climbs = path.split(['/', '\\']).any(|part| part == "..");
    let name = path.rsplit(if kind == Kind::Mac { &['/'][..] } else { &['\\', '/'] }).next().unwrap_or_default();
    let plain = (1..=48).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric());
    if known && !climbs && plain { name.to_owned() } else { "other".to_owned() }
}

/// The crashed thread's name, when it is one of the two that draw; another may be named by a library,
/// after anything.
fn thread_name(thread: &serde_json::Value) -> Option<String> {
    let said = |key: &str, name: &str| thread[key].as_str() == Some(name);
    if said("queue", "com.apple.main-thread") || said("name", "main") {
        Some("main".to_owned())
    } else {
        said("name", "output").then(|| "output".to_owned())
    }
}

/// A word of capitals, digits and `_`, as the system names exceptions and signals.
fn capitals(word: &str, most: usize) -> bool {
    (3..=most).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// What a Mac's crash file (`.ips`: a line of JSON about the file, then the report as JSON)
/// says of the crash of process `pid`; nothing when the file is about another process, isn't a
/// crash's, or has another shape. Only the exception's and the signal's names, the crashed
/// thread's name when it is a plain one, and its first steps are read.
pub fn mac_crash(text: &str, pid: u32, program: &Path) -> Option<Native> {
    let (head, body) = text.split_once('\n')?;
    let head: serde_json::Value = serde_json::from_str(head).ok()?;
    // 309 is a crash; a hang's or a spin's file has another number.
    if head["bug_type"].as_str() != Some("309") {
        return None;
    }
    let body: serde_json::Value = serde_json::from_str(body).ok()?;
    if body["pid"].as_u64() != Some(u64::from(pid)) {
        return None;
    }
    // The program's own path as the file has it (a Mac may write a folder of the person's another way
    // there): by its name it must be this program, whose number another may have had since.
    let own = Path::new(body["procPath"].as_str()?);
    if own.file_name().is_none() || own.file_name() != program.file_name() {
        return None;
    }
    let kind = body["exception"]["type"].as_str().filter(|word| capitals(word, 40))?;
    let signal = body["exception"]["signal"].as_str().filter(|word| capitals(word, 12));
    let threads = body["threads"].as_array();
    let crashed = body["faultingThread"]
        .as_u64()
        .and_then(|at| threads?.get(usize::try_from(at).ok()?))
        .or_else(|| threads?.iter().find(|thread| thread["triggered"].as_bool() == Some(true)));
    let images = body["usedImages"].as_array();
    let steps = crashed
        .and_then(|thread| thread["frames"].as_array())
        .into_iter()
        .flatten()
        .take(STEPS)
        .filter_map(|frame| {
            let image = images?.get(usize::try_from(frame["imageIndex"].as_u64()?).ok()?)?;
            let name = module_name(image["path"].as_str().unwrap_or_default(), Kind::Mac, own, "");
            Some((name, frame["imageOffset"].as_u64()?))
        })
        .collect();
    let thread = crashed.and_then(thread_name);
    Some(Native { what: signal.map_or_else(|| kind.to_owned(), |signal| format!("{kind} ({signal})")), thread, steps })
}

/// The same from the older kind of crash file (`.crash`, plain text, before macOS 12): only what
/// ended the process, from its `Process:` and `Exception Type:` lines.
pub fn mac_crash_text(text: &str, pid: u32, program: &Path) -> Option<Native> {
    let line = |name: &str| text.lines().take(60).find_map(|line| line.strip_prefix(name)).map(str::trim);
    // The program's name, then its number, which another program may have had since.
    let (name, number) = line("Process:")?.rsplit_once('[')?;
    if number.strip_suffix(']') != Some(pid.to_string().as_str()) || program.file_name()?.to_str()? != name.trim_end() {
        return None;
    }
    let mut words = line("Exception Type:")?.split_whitespace();
    let kind = words.next().filter(|word| capitals(word, 40))?;
    let signal = words.next().map(|word| word.trim_matches(['(', ')'])).filter(|word| capitals(word, 12));
    Some(Native {
        what: signal.map_or_else(|| kind.to_owned(), |signal| format!("{kind} ({signal})")),
        thread: None,
        steps: Vec::new(),
    })
}

/// Looks in the folder a Mac keeps its crash files in for the one about process `pid`, written
/// since `since`: the newest few files only, none over 4 MB.
fn mac_crash_in(folder: &Path, pid: u32, since: SystemTime, program: &Path) -> Option<Native> {
    let mut files: Vec<(SystemTime, PathBuf, bool)> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let ips = match path.extension()?.to_str()? {
                "ips" => true,
                "crash" => false,
                _ => return None,
            };
            let meta = entry.metadata().ok()?;
            let changed = meta.modified().ok()?;
            (meta.is_file() && meta.len() <= 4 * 1024 * 1024 && changed >= since).then_some((changed, path, ips))
        })
        .collect();
    files.sort();
    files.into_iter().rev().take(8).find_map(|(_, path, ips)| {
        let text = std::fs::read_to_string(path).ok()?;
        if ips { mac_crash(&text, pid, program) } else { mac_crash_text(&text, pid, program) }
    })
}

/// How a process ended on Windows, from the code it ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsEnd {
    /// It quit.
    Clean,
    /// A panic ended it (Rust's code for one); the panic's record says the rest.
    Panic,
    /// Windows, or the program's own abort, ended it for a fault: the exception's code.
    Crash(u32),
    /// Anything else: Task Manager, a log-off, a shutdown, an exit with an error.
    Outside,
}

/// A process's end from its code. A crash is an exception's code (Windows' error codes, which
/// begin 0xC…), but not the ones Windows uses for an end that was asked for from outside: a
/// Ctrl-C or a closed console (0xC000013A), a program started while the session ends
/// (0xC0000142), a program that stopped responding and was closed by the person (0xCFFFFFFF); and the C library's abort (3).
pub fn windows_end(code: u32) -> WindowsEnd {
    match code {
        0 => WindowsEnd::Clean,
        101 => WindowsEnd::Panic,
        0xC000_013A | 0xC000_0142 | 0xCFFF_FFFF => WindowsEnd::Outside,
        3 | 0x8000_0003 => WindowsEnd::Crash(code),
        code if code >= 0xC000_0000 => WindowsEnd::Crash(code),
        _ => WindowsEnd::Outside,
    }
}

/// A Windows crash as a report says it: the code, and the module and offset when Windows wrote
/// them down for the same code.
pub fn windows_native(
    code: u32,
    fault: Option<&sp_winapi::ended::Fault>,
    program: &Path,
    windows_folder: &str,
) -> Native {
    let steps = fault
        .filter(|fault| fault.code == code)
        .map(|fault| (module_name(&fault.module_path, Kind::Windows, program, windows_folder), fault.offset))
        .into_iter()
        .collect();
    Native { what: format!("exception {code:08x}"), thread: None, steps }
}

/// What the system wrote of the crash of `app`, waited for at most [`SYSTEM_WAIT`]; nothing when it
/// wrote nothing in time (the app was closed from outside, or the system keeps no such record).
/// `watched`: the process, held since it surely ran, so that its number can't be another's by now.
pub fn what_crashed(app: u32, watched: Option<&sp_winapi::ended::Watched>, ended: SystemTime) -> Option<Native> {
    let program = std::env::current_exe().ok()?;
    // A Mac's crash file has the program's real path, whatever link it was started through.
    let program = if cfg!(target_os = "macos") { program.canonicalize().unwrap_or(program) } else { program };
    let began = Instant::now();
    if cfg!(windows) {
        let WindowsEnd::Crash(code) = windows_end(watched?.ended_with(2_000)?) else { return None };
        let name = program.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        let since = ended.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs()).saturating_sub(30);
        loop {
            let fault = sp_winapi::ended::application_error(app, name, since);
            if fault.is_some() || began.elapsed() >= SYSTEM_WAIT {
                return Some(windows_native(code, fault.as_ref(), &program, &windows));
            }
            std::thread::sleep(LOOK_EVERY);
        }
    } else if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
        let reports = PathBuf::from(home).join("Library/Logs/DiagnosticReports");
        let since = ended.checked_sub(Duration::from_secs(5)).unwrap_or(ended);
        loop {
            let native = mac_crash_in(&reports, app, since, &program);
            if native.is_some() || began.elapsed() >= SYSTEM_WAIT {
                return native;
            }
            std::thread::sleep(LOOK_EVERY);
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
