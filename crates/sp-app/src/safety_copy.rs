//! A copy of the user's work before every update, and the way back to one.
//!
//! **What a copy is.** A dated folder in the library, `Safety copies/2026-12-23 14.05 before
//! 1.2.0`, holding one zip (the songs, playlists, themes, settings and the screens' setup, each as
//! its file was) and `copy.json`, which says what it is. One zip, because thousands of new files
//! take minutes on some Windows computers. Pictures, videos and Bibles aren't in it, only what
//! refers to them; the library's tidy counts what a copy refers to, so those files stay
//! (`sweep.rs`).
//!
//! **A half copy is never offered.** It is made in a folder of another name (`.making-…`), the zip
//! first, then read back and its SHA-256 taken, then `copy.json`, each flushed to the disk, and
//! only then renamed. Only a folder with a whole `copy.json` is listed, and the zip is checked
//! against it before anything is put back from it.
//!
//! **When.** Before Update and Restart and Update When I Quit put a newer version in (`app.rs`),
//! and at the first start of a newer version that came some other way (the system's updates, an
//! installer, a disk image: [`at_start`]). The last [`KEEP`] made before updates are kept; an older
//! one goes only once a new one is whole. Copies of the work done since ([`Why::PutBack`],
//! [`Why::GoingBack`]) are never deleted by the app.
//!
//! **Putting one back** ([`put_back`]) first copies the library as it is, then writes each file of
//! the copy that differs, and takes away the songs, themes and settings that came since (they are
//! in the copy just made). It is done with the app closed over the library: as it ends
//! (`leave.rs`). A note says it is under way, so one a power cut stopped is finished at the next
//! start, and one that fails is undone from the copy just made.
//!
//! **Settings a version before didn't know** ([`bring_back`]). A version gone back to leaves out of
//! its files what it doesn't know. The copy made before going back has it all, and the first
//! start of that newer version (or a later one) puts back what is missing, leaving everything
//! changed meanwhile as it is.
//!
//! Never copied: Remote Control's password and devices, the rooms, what AI assistants may do (an
//! old copy must not give back a permission taken away), the update keys' record, and what the
//! app makes again by itself. A copy holds what the settings files hold and has their protection:
//! only this user may read it on a Mac and Linux.

use std::collections::{BTreeMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::i18n::t;
use crate::updates::Version;

pub mod app;
pub mod leave;
pub mod window;

#[cfg(test)]
mod tests;

/// The folder in the library the copies are in.
pub const FOLDER: &str = "Safety copies";
/// A copy's two files.
pub const ZIP: &str = "Songs and settings.zip";
const RECORD: &str = "copy.json";
/// The start of the name of a copy being made.
const MAKING: &str = ".making-";
/// The note that a copy is being put back.
const PUTTING_BACK: &str = ".putting-back.json";
/// The note that this library was gone back with: the copy that holds what the older version
/// leaves out.
const WENT_BACK: &str = ".went-back.json";
/// How putting a copy back went, for the next start to say once.
const PUT_BACK: &str = ".put-back.json";
/// How many copies made before updates are kept.
pub const KEEP: usize = 3;
/// The form of `copy.json` this build writes and reads.
const FORMAT: u32 = 1;
/// The room left free on the disk beside a copy.
const LEAVE_FREE: u64 = 50 * 1024 * 1024;
/// The longest a start waits for a copy.
const START_WAITS: Duration = Duration::from_secs(90);

/// The settings files in the library's folder that no copy holds (see the module's notes).
const NOT_COPIED: [&str; 3] = ["ai-assistants.json", "song-ids-index.json", "ndi-check.json"];
/// The one file at the library's top, not JSON, that is copied.
const THEMES_IN_USE: &str = "themes-in-use.txt";
/// TimelyChurch's note of what came from it: only its lists go back ([`with_lists_of`]).
const TIMELYCHURCH: &str = "TimelyChurch/settings.json";
/// Canva Sync's list: put back only where there is none.
const CANVA: &str = "canva-sync.json";

/// Why a copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// Before a newer version.
    Update,
    /// The library as it was when another copy was put back.
    PutBack,
    /// The library as it was when an older version was gone back to.
    GoingBack,
}

/// What `copy.json` says of a copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub format: u32,
    /// When it was made (seconds since 1970).
    pub made: i64,
    pub why: Why,
    /// The version that used the library until then, and the one that came after.
    pub from: String,
    pub to: String,
    pub songs: u64,
    pub files: u64,
    /// The zip's size and SHA-256.
    pub bytes: u64,
    pub sha256: String,
    /// What the files copied were (names, sizes and times), to tell a library not changed since.
    pub state: String,
}

/// A whole copy on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// Its folder's name in [`FOLDER`].
    pub name: String,
    pub record: Record,
}

/// Why a copy couldn't be made or put back, for the window; the log has the system's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Problem {
    Full,
    NotAllowed,
    TooLong,
    /// Something went on the screens, or it was called off.
    Stopped,
    /// The copy isn't whole.
    Damaged,
    Other,
}

impl Problem {
    fn of(error: &io::Error) -> Problem {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Problem::Full,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Problem::NotAllowed,
            io::ErrorKind::TimedOut => Problem::TooLong,
            io::ErrorKind::Interrupted => Problem::Stopped,
            io::ErrorKind::InvalidData => Problem::Damaged,
            _ => Problem::Other,
        }
    }

    /// Why, in a few words, after "couldn't be copied: ".
    pub fn words(self) -> &'static str {
        match self {
            Problem::Full => t("notices.reason.disk_full", "the disk is full"),
            Problem::NotAllowed => t("notices.reason.not_allowed", "SoftPresenter isn't allowed to write there"),
            Problem::TooLong => t("safety.why.too_long", "it took too long"),
            Problem::Stopped => t("safety.why.stopped", "it was stopped"),
            Problem::Damaged => t("safety.why.damaged", "the copy is damaged"),
            Problem::Other => t("safety.why.other", "a file couldn\u{2019}t be read or written"),
        }
    }
}

/// A failure: what kind, and the log's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub why: Problem,
    pub detail: String,
}

impl Failed {
    fn at(what: &str, error: &io::Error) -> Failed {
        Failed { why: Problem::of(error), detail: format!("{what}: {error}") }
    }
}

type Made<T> = Result<T, Failed>;

/// What a copy is asked for.
#[derive(Clone, Debug)]
pub struct Ask<'a> {
    pub why: Why,
    pub from: &'a str,
    pub to: &'a str,
    pub now: i64,
}

/// A step of the work, as a test's stand-in for the disk sees it before it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The copy's folder is made.
    Folder,
    /// The numbered file goes into the zip, or is put back from it.
    File(usize),
    /// `copy.json` is written.
    Record,
    /// The copy gets its name.
    Name,
}

/// Asked before each step: an error is taken as the disk's (or as the call to stop).
pub type Gate<'a> = dyn Fn(Step) -> io::Result<()> + 'a;

/// Stops with [`Problem::TooLong`] once `until` has passed.
pub fn within(until: Instant) -> impl Fn(Step) -> io::Result<()> {
    move |_| if Instant::now() > until { Err(io::ErrorKind::TimedOut.into()) } else { Ok(()) }
}

// ---------------------------------------------------------------------------------------------
// What is copied

/// A file a copy holds: its name in the library (with `/`), and how it looks.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Item {
    name: String,
    path: PathBuf,
    size: u64,
    changed: u128,
}

/// Whether a file of this name in the library is one a copy holds. A copy's own list of names is
/// held to this too as it is read, so nothing else is ever written from one.
fn is_covered(name: &str) -> bool {
    let plain = |file: &str| {
        !file.is_empty()
            && !file.starts_with('.')
            && !file.contains(['/', '\\', ':', '\0'])
            && !file.contains(" (could not be read")
    };
    let has = |file: &str, endings: &[&str]| {
        file.rsplit_once('.').is_some_and(|(_, ending)| endings.iter().any(|e| ending.eq_ignore_ascii_case(e)))
    };
    match name.split_once('/') {
        Some(("Songs", file)) => plain(file) && has(file, &["sppres", "pcpres"]),
        Some(("Themes", file)) => plain(file) && has(file, &["sptheme", "pctheme"]),
        Some(_) => name == TIMELYCHURCH,
        None => name == THEMES_IN_USE || (plain(name) && has(name, &["json"]) && !NOT_COPIED.contains(&name)),
    }
}

/// Every file of `library` a copy holds, in the order of their names.
fn covered(library: &Path) -> io::Result<Vec<Item>> {
    let mut found = Vec::new();
    for (folder, start) in [("", ""), ("Songs", "Songs/"), ("Themes", "Themes/"), ("TimelyChurch", "TimelyChurch/")] {
        let entries = match std::fs::read_dir(library.join(folder)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(|name| format!("{start}{name}")) else { continue };
            if !is_covered(&name) {
                continue;
            }
            // Followed where it is a link, as the app reads it.
            let meta = match std::fs::metadata(entry.path()) {
                Ok(meta) if meta.is_file() => meta,
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            let changed = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
            found.push(Item { name, path: entry.path(), size: meta.len(), changed });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the files are, in one short text: their names, sizes and times.
fn state_of(items: &[Item]) -> String {
    let mut hash = Sha256::new();
    for item in items {
        hash.update(format!("{}\0{}\0{}\n", item.name, item.size, item.changed));
    }
    hex(&hash.finalize())
}

/// How many songs there are.
fn songs_in(items: &[Item]) -> u64 {
    items.iter().filter(|item| item.name.starts_with("Songs/")).count() as u64
}

fn sha256_of(path: &Path) -> io::Result<String> {
    let (mut file, mut hash, mut buffer) = (std::fs::File::open(path)?, Sha256::new(), vec![0u8; 256 * 1024]);
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hex(&hash.finalize())),
            Ok(got) => hash.update(&buffer[..got]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Making one

/// Copies `library`'s songs and settings, or gives the newest copy when it holds just what the
/// library has now (made for the same step). Nothing of the library is changed; on any failure
/// nothing of the copy is left, and those made before are as they were.
pub fn make(library: &Path, ask: &Ask, gate: &Gate) -> Made<Copy> {
    let items = covered(library).map_err(|e| Failed::at("the library could not be listed", &e))?;
    let state = state_of(&items);
    if let Some(same) = list(library).into_iter().find(|copy| {
        let r = &copy.record;
        r.state == state && r.why == ask.why && r.from == ask.from && r.to == ask.to
    }) && read(library, &same).is_ok()
    {
        return Ok(same);
    }
    let folder = library.join(FOLDER);
    // Its own for each: one called off may still be ending as the next begins.
    static MADE: AtomicU64 = AtomicU64::new(0);
    let making = folder.join(format!("{MAKING}{}-{}", std::process::id(), MADE.fetch_add(1, Relaxed)));
    let made = make_in(&folder, &making, items, ask, gate);
    if made.is_err() {
        let _ = std::fs::remove_dir_all(&making);
        let _ = std::fs::remove_dir(&folder);
    }
    let made = made?;
    prune(library, &made);
    Ok(made)
}

fn make_in(folder: &Path, making: &Path, items: Vec<Item>, ask: &Ask, gate: &Gate) -> Made<Copy> {
    let step = |step: Step, what: &str| gate(step).map_err(|e| Failed::at(what, &e));
    step(Step::Folder, "the folder could not be made")?;
    std::fs::create_dir_all(folder).map_err(|e| Failed::at("the folder could not be made", &e))?;
    let needed = items.iter().map(|item| item.size).sum::<u64>() + LEAVE_FREE;
    if crate::pack::free_space(folder).is_some_and(|free| free < needed) {
        return Err(Failed { why: Problem::Full, detail: format!("less than {needed} bytes are free") });
    }
    let _ = std::fs::remove_dir_all(making);
    std::fs::create_dir(making).map_err(|e| Failed::at("the folder could not be made", &e))?;
    only_ours(making);
    let zip = making.join(ZIP);
    write_zip(&zip, &items, gate)?;
    let sha256 = sha256_of(&zip).map_err(|e| Failed::at("the copy could not be read back", &e))?;
    let bytes = std::fs::metadata(&zip).map_err(|e| Failed::at("the copy could not be read back", &e))?.len();
    let record = Record {
        format: FORMAT,
        made: ask.now,
        why: ask.why,
        from: ask.from.to_owned(),
        to: ask.to.to_owned(),
        songs: songs_in(&items),
        files: items.len() as u64,
        bytes,
        sha256,
        state: state_of(&items),
    };
    step(Step::Record, "copy.json could not be written")?;
    let text = serde_json::to_vec_pretty(&record)
        .map_err(|e| Failed { why: Problem::Other, detail: format!("copy.json could not be made: {e}") })?;
    crate::whole_file::write_new(&making.join(RECORD), &text)
        .map_err(|e| Failed::at("copy.json could not be written", &e))?;
    crate::whole_file::flush_folder(making);
    step(Step::Name, "the copy could not be named")?;
    let name = free_name(folder, &folder_name(&record))
        .ok_or_else(|| Failed { why: Problem::Other, detail: "no name is free".to_owned() })?;
    std::fs::rename(making, folder.join(&name)).map_err(|e| Failed::at("the copy could not be named", &e))?;
    crate::whole_file::flush_folder(folder);
    Ok(Copy { name, record })
}

/// Only this user may read what a copy holds (its settings files say the same of themselves).
fn only_ours(folder: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = folder;
}

fn write_zip(to: &Path, items: &[Item], gate: &Gate) -> Made<()> {
    let bad = |what: &str, e: zip::result::ZipError| Failed::at(what, &e.into());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(to).map_err(|e| Failed::at("the copy could not be made", &e))?;
    let mut zip = zip::ZipWriter::new(io::BufWriter::with_capacity(256 * 1024, file));
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (at, item) in items.iter().enumerate() {
        gate(Step::File(at)).map_err(|e| Failed::at(&item.name, &e))?;
        // A file taken away since the list was made is no more in the library.
        let bytes = match std::fs::read(&item.path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(Failed::at(&item.name, &e)),
        };
        #[cfg(unix)]
        let plain = {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&item.path).map_or(0o644, |meta| meta.permissions().mode() & 0o777);
            plain.unix_permissions(mode)
        };
        zip.start_file(item.name.as_str(), plain).map_err(|e| bad(&item.name, e))?;
        zip.write_all(&bytes).map_err(|e| Failed::at(&item.name, &e))?;
    }
    let file = zip.finish().map_err(|e| bad("the copy could not be finished", e))?;
    let file = file.into_inner().map_err(|e| Failed::at("the copy could not be finished", e.error()))?;
    file.sync_all().map_err(|e| Failed::at("the copy could not be finished", &e))
}

/// A copy's folder name: when it was made, on this computer's clock, and before what.
fn folder_name(record: &Record) -> String {
    let when = crate::when::local_at(record.made)
        .map_or_else(|| record.made.to_string(), |at| crate::when::written("%Y-%m-%d %H.%M", &at));
    match record.why {
        Why::Update => format!("{when} before {}", record.to),
        Why::PutBack => format!("{when} before putting a copy back"),
        Why::GoingBack => format!("{when} before going back to {}", record.to),
    }
}

/// `name`, or `name 2` and so on, where nothing is yet.
fn free_name(folder: &Path, name: &str) -> Option<String> {
    std::iter::once(name.to_owned())
        .chain((2..1000).map(|n| format!("{name} {n}")))
        .find(|name| std::fs::symlink_metadata(folder.join(name)).is_err())
}

/// The whole copies there are, the newest first.
pub fn list(library: &Path) -> Vec<Copy> {
    let Ok(entries) = std::fs::read_dir(library.join(FOLDER)) else { return Vec::new() };
    let mut copies: Vec<Copy> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if name.starts_with('.') {
                return None;
            }
            let record: Record = serde_json::from_slice(&std::fs::read(entry.path().join(RECORD)).ok()?).ok()?;
            let plain = |version: &str| version.len() <= 64 && Version::parse(version).is_some();
            let whole = record.format == FORMAT
                && plain(&record.from)
                && plain(&record.to)
                && std::fs::metadata(entry.path().join(ZIP)).is_ok_and(|meta| meta.len() == record.bytes);
            whole.then_some(Copy { name, record })
        })
        .collect();
    copies.sort_by(|a, b| (b.record.made, &b.name).cmp(&(a.record.made, &a.name)));
    copies
}

/// Deletes the copies made before updates beyond the last [`KEEP`], `new` just made among them;
/// and first one made within a day for the same update (tried again), which `new` stands for.
fn prune(library: &Path, new: &Copy) {
    const SAME_TRY: i64 = 24 * 60 * 60;
    let before_updates: Vec<Copy> = list(library).into_iter().filter(|copy| copy.record.why == Why::Update).collect();
    // The one just made must be there and whole, or nothing goes.
    if new.record.why != Why::Update || !before_updates.contains(new) {
        return;
    }
    let same_try = |copy: &Copy| {
        let (old, new) = (&copy.record, &new.record);
        old.from == new.from && old.to == new.to && (0..SAME_TRY).contains(&(new.made - old.made))
    };
    let (tries, rest): (Vec<Copy>, Vec<Copy>) =
        before_updates.into_iter().partition(|copy| copy != new && same_try(copy));
    let others = rest.into_iter().filter(|copy| copy != new).skip(KEEP - 1);
    for copy in tries.into_iter().chain(others) {
        let folder = library.join(FOLDER).join(&copy.name);
        // The record first: what is left of one deleted half-way is never offered.
        let gone = std::fs::remove_file(folder.join(RECORD))
            .and_then(|()| std::fs::remove_file(folder.join(ZIP)))
            .and_then(|()| std::fs::remove_dir(&folder));
        crate::applog::event(
            "safety copy",
            &match gone {
                Ok(()) => format!("\u{201c}{}\u{201d} deleted: the last {KEEP} are kept", copy.name),
                Err(e) => format!("\u{201c}{}\u{201d} could not be deleted: {e}", copy.name),
            },
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Reading one

/// A file in a copy: its bytes and, on a Mac and Linux, who may read it.
struct Held {
    bytes: Vec<u8>,
    #[cfg_attr(not(unix), allow(dead_code))]
    mode: Option<u32>,
}

/// Everything in a copy, by name, once its SHA-256 is the one `copy.json` says and every name in
/// it is one a copy holds. [`Problem::Damaged`] otherwise.
fn read(library: &Path, copy: &Copy) -> Made<BTreeMap<String, Held>> {
    let zip = library.join(FOLDER).join(&copy.name).join(ZIP);
    let damaged = |detail: String| Failed { why: Problem::Damaged, detail };
    let got = sha256_of(&zip).map_err(|e| Failed::at("the copy could not be read", &e))?;
    if got != copy.record.sha256 {
        return Err(damaged(format!("\u{201c}{}\u{201d} is not as it was made", copy.name)));
    }
    let file = std::fs::File::open(&zip).map_err(|e| Failed::at("the copy could not be read", &e))?;
    let mut archive = zip::ZipArchive::new(io::BufReader::new(file)).map_err(|e| damaged(e.to_string()))?;
    let mut held = BTreeMap::new();
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at).map_err(|e| damaged(e.to_string()))?;
        let name = entry.name().map_err(|e| damaged(e.to_string()))?.into_owned();
        if !is_covered(&name) {
            return Err(damaged(format!("it holds {name}")));
        }
        let mode = entry.unix_mode().map(|mode| mode & 0o777);
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| damaged(format!("{name}: {e}")))?;
        held.insert(name, Held { bytes, mode });
    }
    if held.len() as u64 > copy.record.files {
        return Err(damaged("it holds more files than it says".to_owned()));
    }
    Ok(held)
}

/// The names of the files in a copy.
fn names(library: &Path, copy: &Copy) -> Made<HashSet<String>> {
    let damaged = |e: zip::result::ZipError| Failed { why: Problem::Damaged, detail: e.to_string() };
    let file = std::fs::File::open(library.join(FOLDER).join(&copy.name).join(ZIP))
        .map_err(|e| Failed::at("the copy could not be read", &e))?;
    let archive = zip::ZipArchive::new(io::BufReader::new(file)).map_err(damaged)?;
    archive.file_names().map(|name| name.map(std::borrow::Cow::into_owned).map_err(damaged)).collect()
}

/// Each file in the zip of a copy at `zip`, for the library's tidy: what a copy refers to stays.
/// Fails for a zip that can't be read whole.
pub fn each_file(zip: &Path, mut note: impl FnMut(&[u8])) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(io::BufReader::new(file)).map_err(|e| e.to_string())?;
    for at in 0..archive.len() {
        let mut bytes = Vec::new();
        archive.by_index(at).map_err(|e| e.to_string())?.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        note(&bytes);
    }
    Ok(())
}

/// Whether a file in the library is a copy's zip.
pub fn is_a_zip(library: &Path, path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == ZIP)
        && path.parent().and_then(Path::parent) == Some(library.join(FOLDER).as_path())
}

// ---------------------------------------------------------------------------------------------
// Putting one back

/// What [`PUTTING_BACK`] says: the copy being put back, and the one of the library as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Under {
    copy: String,
    before: String,
}

/// How putting a copy back went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Back {
    /// The copy of the library as it was.
    pub before: Copy,
    /// Files written, and taken away.
    pub written: usize,
    pub removed: usize,
}

fn find(library: &Path, name: &str) -> Made<Copy> {
    list(library).into_iter().find(|copy| copy.name == name).ok_or_else(|| Failed {
        why: Problem::Damaged,
        detail: format!("there is no whole copy \u{201c}{name}\u{201d}"),
    })
}

/// Puts the copy `name` back: checks it, copies the library as it is, then makes the songs,
/// themes and settings what the copy holds. `version`: the one running. With nothing of the app
/// using the library. On a failure the library is put back as it was, from the copy just made.
pub fn put_back(library: &Path, name: &str, version: &str, now: i64, gate: &Gate) -> Made<Back> {
    let copy = find(library, name)?;
    let held = read(library, &copy)?;
    let ask = Ask { why: Why::PutBack, from: version, to: &copy.record.from, now };
    let before = make(library, &ask, &|step| match step {
        // The numbers a test counts are the files put back.
        Step::File(_) => Ok(()),
        step => gate(step),
    })?;
    let note = library.join(FOLDER).join(PUTTING_BACK);
    let under = Under { copy: copy.name.clone(), before: before.name.clone() };
    let text = serde_json::to_vec(&under).unwrap_or_default();
    crate::whole_file::replace_note(&note, &text).map_err(|e| Failed::at("the note could not be written", &e))?;
    let done = names(library, &before).and_then(|safe| write_back(library, &held, &safe, gate));
    match done {
        Ok((written, removed)) => {
            let _ = std::fs::remove_file(&note);
            Ok(Back { before, written, removed })
        }
        Err(failed) => {
            // As it was. If even that can't be done, the note stays, and the next start tries.
            let safe = held.keys().cloned().collect();
            let undone = read(library, &before).and_then(|held| write_back(library, &held, &safe, &|_| Ok(())));
            match undone {
                Ok(_) => {
                    let _ = std::fs::remove_file(&note);
                    Err(failed)
                }
                Err(undo) => {
                    let swapped = Under { copy: before.name.clone(), before: copy.name.clone() };
                    let _ = crate::whole_file::replace_note(&note, &serde_json::to_vec(&swapped).unwrap_or_default());
                    Err(Failed { detail: format!("{}; and undoing it: {}", failed.detail, undo.detail), ..failed })
                }
            }
        }
    }
}

/// Leaves how putting a copy back went for the next start to say ([`at_start`]).
fn note_put_back(library: &Path, went: Result<(i64, i64), Problem>) {
    let text = serde_json::to_vec(&went).unwrap_or_default();
    let _ = crate::whole_file::replace_note(&library.join(FOLDER).join(PUT_BACK), &text);
}

/// At a start: finishes what a power cut stopped. `None` when nothing was under way. What can't be
/// finished is left noted, for the next start.
fn finish_putting_back(library: &Path) -> Option<Made<()>> {
    let note = library.join(FOLDER).join(PUTTING_BACK);
    let bytes = std::fs::read(&note).ok()?;
    let done = serde_json::from_slice::<Under>(&bytes)
        .map_err(|e| Failed { why: Problem::Damaged, detail: format!("the note is damaged: {e}") })
        .and_then(|under| {
            let safe = names(library, &find(library, &under.before)?)?;
            let held = read(library, &find(library, &under.copy)?)?;
            write_back(library, &held, &safe, &|_| Ok(()))
        });
    // A note that names no whole copy can never be finished: nothing was half-written by it.
    if done.as_ref().map_or_else(|failed| failed.why == Problem::Damaged, |_| true) {
        let _ = std::fs::remove_file(&note);
    }
    Some(done.map(|_| ()))
}

/// Makes the library's songs, themes and settings what `held` has: each file that differs is
/// written whole under another name and renamed, all flushed, and those `held` hasn't are taken
/// away, but only where another copy has them (`safe`, its names): a file that came meanwhile
/// (from a synced folder, say) stays. Doing it again after a stop does what is left. How many were
/// written and taken away.
fn write_back(
    library: &Path,
    held: &BTreeMap<String, Held>,
    safe: &HashSet<String>,
    gate: &Gate,
) -> Made<(usize, usize)> {
    let mut written: Vec<PathBuf> = Vec::new();
    for (at, (name, file)) in held.iter().enumerate() {
        gate(Step::File(at)).map_err(|e| Failed::at(name, &e))?;
        let path = library.join(name);
        // Where it is a link, the file it leads to, as every save does.
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let now = std::fs::read(&path).ok();
        let bytes = match (name.as_str(), &now) {
            (CANVA, Some(_)) => continue,
            (TIMELYCHURCH, Some(now)) => with_lists_of(now, &file.bytes).unwrap_or_else(|| now.clone()),
            (TIMELYCHURCH, None) => continue,
            _ => file.bytes.clone(),
        };
        if now.as_deref() == Some(&bytes) {
            continue;
        }
        write_one(&path, &bytes, file.mode).map_err(|e| Failed::at(name, &e))?;
        written.push(path);
    }
    let mut removed = 0;
    for item in covered(library).map_err(|e| Failed::at("the library could not be listed", &e))? {
        if held.contains_key(&item.name)
            || !safe.contains(&item.name)
            || [CANVA, TIMELYCHURCH].contains(&item.name.as_str())
        {
            continue;
        }
        std::fs::remove_file(&item.path).map_err(|e| Failed::at(&item.name, &e))?;
        removed += 1;
    }
    // What is kept of these files elsewhere is made again.
    for made_again in ["song-ids-index.json", "TimelyChurch/services.json"] {
        let _ = std::fs::remove_file(library.join(made_again));
    }
    flush_all(&written)?;
    for folder in ["", "Songs", "Themes", "TimelyChurch"] {
        crate::whole_file::flush_folder(&library.join(folder));
    }
    Ok((written.len(), removed))
}

/// Writes a file whole under another name beside it, then renames it over; flushed later
/// ([`flush_all`]), with the rest.
fn write_one(path: &Path, bytes: &[u8], mode: Option<u32>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let _ = std::fs::remove_file(&part);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode.unwrap_or(0o644));
    }
    #[cfg(not(unix))]
    let _ = mode;
    let done =
        options.open(&part).and_then(|mut file| file.write_all(bytes)).and_then(|()| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Flushes the files written, several at once: each waits for the disk.
fn flush_all(files: &[PathBuf]) -> Made<()> {
    let flushed = crate::load::by_readers(files, |path| {
        std::fs::OpenOptions::new().write(true).open(path).and_then(|file| file.sync_all())
    });
    for (path, flushed) in files.iter().zip(flushed) {
        flushed.map_err(|e| Failed::at(&path.display().to_string(), &e))?;
    }
    Ok(())
}

/// TimelyChurch's settings as they are `now`, with the songs and services seen, and those let go,
/// of the copy's, when it is the same church: whether it is connected, and its permissions, stay.
/// `None` where nothing is to change.
fn with_lists_of(now: &[u8], copied: &[u8]) -> Option<Vec<u8>> {
    let (mut now, copied): (Value, Value) = (serde_json::from_slice(now).ok()?, serde_json::from_slice(copied).ok()?);
    if now.get("church_id") != copied.get("church_id") {
        return None;
    }
    let fields = now.as_object_mut()?;
    for list in ["songs", "services", "let_go"] {
        match copied.get(list) {
            Some(value) => fields.insert(list.to_owned(), value.clone()),
            None => fields.remove(list),
        };
    }
    serde_json::to_vec_pretty(&now).ok()
}

// ---------------------------------------------------------------------------------------------
// Settings the version gone back to didn't know

/// What [`WENT_BACK`] says: the copy made before going back, from which version to which.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WentBack {
    copy: String,
    from: String,
    to: String,
}

/// Notes in the library that `copy` holds what the version gone back to leaves out.
pub fn note_going_back(library: &Path, copy: &Copy) -> Made<()> {
    let note = WentBack { copy: copy.name.clone(), from: copy.record.from.clone(), to: copy.record.to.clone() };
    let text = serde_json::to_vec(&note).unwrap_or_default();
    crate::whole_file::replace_note(&library.join(FOLDER).join(WENT_BACK), &text)
        .map_err(|e| Failed::at("the note could not be written", &e))
}

/// At the first start of the version gone back from, or a later one: puts back what the older
/// version left out of the files it saved. `None` when this library wasn't gone back with (or
/// `this` is older still); else how many files got something back.
fn bring_back(library: &Path, this: &Version) -> Option<Made<usize>> {
    let note = library.join(FOLDER).join(WENT_BACK);
    let went: WentBack = serde_json::from_slice(&std::fs::read(&note).ok()?).ok()?;
    if Version::parse(&went.from).is_none_or(|from| *this < from) {
        return None;
    }
    let done = bring_back_from(library, &went);
    if done.as_ref().map_or_else(|failed| failed.why == Problem::Damaged, |_| true) {
        let _ = std::fs::remove_file(&note);
    }
    Some(done)
}

fn bring_back_from(library: &Path, went: &WentBack) -> Made<usize> {
    let full = read(library, &find(library, &went.copy)?)?;
    // What the older version is known to know: whatever was in its own files, as each copy made
    // before it was updated has them.
    let its_own: Vec<BTreeMap<String, Held>> = list(library)
        .into_iter()
        .filter(|copy| copy.record.why == Why::Update && copy.record.from == went.to)
        .filter_map(|copy| read(library, &copy).ok())
        .collect();
    let mut changed = Vec::new();
    for (name, file) in &full {
        if [CANVA, TIMELYCHURCH].contains(&name.as_str()) {
            continue;
        }
        let path = library.join(name);
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let Ok(now) = std::fs::read(&path) else { continue };
        if now == file.bytes {
            continue;
        }
        let (Ok(base), Ok(mut value)) =
            (serde_json::from_slice::<Value>(&file.bytes), serde_json::from_slice::<Value>(&now))
        else {
            continue;
        };
        let mut known = HashSet::new();
        for own in its_own.iter().filter_map(|copy| copy.get(name)) {
            if let Ok(own) = serde_json::from_slice::<Value>(&own.bytes) {
                note_fields(&own, "", &mut known);
            }
        }
        if add_missing(&base, &mut value, "", &known) == 0 {
            continue;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&value) else { continue };
        write_one(&path, &bytes, file.mode).map_err(|e| Failed::at(name, &e))?;
        changed.push(path);
    }
    flush_all(&changed)?;
    Ok(changed.len())
}

/// Every field named in `value`, by the fields it is in (a list's items as one).
fn note_fields(value: &Value, at: &str, known: &mut HashSet<String>) {
    match value {
        Value::Object(fields) => {
            for (name, inside) in fields {
                let at = format!("{at}/{name}");
                note_fields(inside, &at, known);
                known.insert(at);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| note_fields(item, at, known)),
        _ => {}
    }
}

/// Puts into `now` each field `base` has and it hasn't, but for those the older version knew (it
/// left them out because they were set back to the usual): in objects, and in lists' items of
/// the same `id`. Nothing there is changed, no item comes back into a list. How many were put in.
fn add_missing(base: &Value, now: &mut Value, at: &str, known: &HashSet<String>) -> usize {
    match (base, now) {
        (Value::Object(base), Value::Object(now)) => {
            let mut added = 0;
            for (name, value) in base {
                let at = format!("{at}/{name}");
                match now.get_mut(name) {
                    Some(inside) => added += add_missing(value, inside, &at, known),
                    None if known.contains(&at) => {}
                    None => {
                        now.insert(name.clone(), value.clone());
                        added += 1;
                    }
                }
            }
            added
        }
        (Value::Array(base), Value::Array(now)) => {
            let id = |item: &Value| item.get("id").filter(|id| !id.is_null()).cloned();
            now.iter_mut()
                .filter_map(|item| {
                    let wanted = id(item)?;
                    let same = base.iter().find(|item| id(item).as_ref() == Some(&wanted))?;
                    Some(add_missing(same, item, at, known))
                })
                .sum()
        }
        _ => 0,
    }
}

// ---------------------------------------------------------------------------------------------
// At the start

/// What a start did, for the window to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The copy before this version couldn't be made.
    NotCopied {
        to: String,
        why: Problem,
    },
    /// The copy made then was put back as the app closed; the library as it was is in the copy
    /// made at `before`.
    PutBack {
        made: i64,
        before: i64,
    },
    /// A copy couldn't be put back, and the library is as it was.
    NotPutBack(Problem),
    /// Putting a copy back, which something stopped, was finished now.
    Finished,
    /// It couldn't be finished.
    NotFinished(Problem),
    /// What the version gone back to left out was put back.
    BroughtBack,
    NotBroughtBack(Problem),
}

/// A start of version `this` on `library`, before anything reads it: finishes a copy half put
/// back; copies the library when an older version (`last`) used it last and no copy was made for
/// that yet; then puts back what a version gone back to left out. What the window and the log say.
pub fn at_start(library: &Path, this: &str, last: Option<&str>, now: i64, gate: &Gate) -> (Vec<Said>, Vec<String>) {
    let (mut said, mut log) = (Vec::new(), Vec::new());
    tidy(library);
    let note = library.join(FOLDER).join(PUT_BACK);
    if let Ok(bytes) = std::fs::read(&note) {
        let _ = std::fs::remove_file(&note);
        if let Ok(went) = serde_json::from_slice::<Result<(i64, i64), Problem>>(&bytes) {
            said.push(match went {
                Ok((made, before)) => Said::PutBack { made, before },
                Err(why) => Said::NotPutBack(why),
            });
        }
    }
    match finish_putting_back(library) {
        None => {}
        Some(Ok(())) => {
            log.push("a copy half put back was finished".to_owned());
            said.push(Said::Finished);
        }
        Some(Err(failed)) => {
            log.push(format!("a copy half put back couldn't be finished: {}", failed.detail));
            said.push(Said::NotFinished(failed.why));
        }
    }
    let Some(version) = Version::parse(this) else { return (said, log) };
    if let Some(last) = last.filter(|last| Version::parse(last).is_some_and(|last| last < version))
        && !copied_for(library, last, this, now)
    {
        let began = Instant::now();
        match make(library, &Ask { why: Why::Update, from: last, to: this, now }, gate) {
            Ok(copy) => log.push(format!(
                "{} files of {last}'s copied to \u{201c}{}\u{201d} before {this} opened them ({:.1} s)",
                copy.record.files,
                copy.name,
                began.elapsed().as_secs_f64()
            )),
            Err(failed) => {
                log.push(format!("{last}'s songs and settings couldn't be copied: {}", failed.detail));
                said.push(Said::NotCopied { to: this.to_owned(), why: failed.why });
            }
        }
    }
    match bring_back(library, &version) {
        None => {}
        Some(Ok(0)) => log.push("the version gone back to had left nothing out".to_owned()),
        Some(Ok(files)) => {
            log.push(format!("what the version gone back to left out of {files} files was put back"));
            said.push(Said::BroughtBack);
        }
        Some(Err(failed)) => {
            log.push(format!("what the version gone back to left out couldn't be put back: {}", failed.detail));
            said.push(Said::NotBroughtBack(failed.why));
        }
    }
    (said, log)
}

/// Whether the copy for this update was made just before it went in (Update and Restart, or at
/// quit): the same versions, within the hour, or with nothing changed since.
fn copied_for(library: &Path, from: &str, to: &str, now: i64) -> bool {
    let newest = list(library).into_iter().find(|copy| copy.record.why == Why::Update);
    newest.is_some_and(|copy| {
        let r = &copy.record;
        r.from == from
            && r.to == to
            && ((0..60 * 60).contains(&(now - r.made))
                || covered(library).is_ok_and(|items| state_of(&items) == r.state))
    })
}

/// Takes away what a copy stopped half-way left.
fn tidy(library: &Path) {
    let Ok(entries) = std::fs::read_dir(library.join(FOLDER)) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(MAKING) && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The version before `this` one, as the newest copy made for `this` says it.
pub fn version_before(library: &Path, this: &str) -> Option<String> {
    list(library)
        .into_iter()
        .find(|copy| copy.record.why == Why::Update && copy.record.to == this)
        .map(|copy| copy.record.from)
}
