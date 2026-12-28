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
//! one goes only once a new one is whole ([`prune`]). Of the copies of the work done since
//! ([`Why::PutBack`], [`Why::GoingBack`]) the last [`KEEP_SINCE`] are kept, and any that putting
//! back or going back still needs ([`prune_since`]).
//!
//! **Putting one back** ([`put_back`]) first copies the library as it is, then writes each file of
//! the copy that differs, and takes away the songs, themes and settings that came since (they are
//! in the copy just made). Every file is written beside the one it replaces and flushed before the
//! first is replaced, so a full disk changes nothing; and a file that is in neither copy (changed
//! meanwhile by another computer, say) is left as it is. It is done with the app closed over the
//! library: as it ends (`leave.rs`). A note says it is under way, so one a power cut stopped is
//! finished at the next start, and one that fails is undone from the copy just made.
//!
//! **Nothing is allowed again by it.** A copy must not give back what was taken away since: a
//! phone or a program let in, what an assistant may do, a room, the sound desk's or the video
//! switcher's connection and automations, an output or a source that was removed. So only the
//! files named in [`WORK`], the songs and the themes are ever written back ([`goes_back`]); every
//! other settings file, one a later version adds too, stays as it is now, or stays gone. Two files
//! have both work and such a choice in them, and keep today's choice ([`wanted`]). What stays is
//! still in the copy (but for [`NOT_COPIED`]), for a person to take out by hand. Remote Control's
//! folder and the rooms' are never in it.
//!
//! **Settings a version before didn't know** ([`bring_back`]). A version gone back to leaves out of
//! its files what it doesn't know. The copy made before going back has it all, and the first
//! start of that newer version (or a later one) puts back the fields named in [`ADDED`] as newer
//! than the version gone back to, and no others: a label or a note missing now was cleared there.
//! Everything changed meanwhile stays as it is; and only the files that go back are read, so
//! nothing is allowed again here either.
//!
//! A copy holds what the settings files hold and has their protection: only this user may read it
//! on a Mac and Linux.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::i18n::t;
use crate::updates::Version;

pub mod app;
pub mod leave;
mod sign;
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
/// And how many of those made before one was put back or an older version gone back to.
pub const KEEP_SINCE: usize = 5;
/// The form of `copy.json` this build writes and reads.
const FORMAT: u32 = 1;
/// The room left free on the disk beside a copy.
const LEAVE_FREE: u64 = 50 * 1024 * 1024;
/// The empty file in a copy's folder that says its newer version has used the library since: the
/// copy is no longer of an update being tried, and another try never takes its place.
const WENT_IN: &str = "went-in";
/// The longest a start waits for a copy.
const START_WAITS: Duration = Duration::from_secs(30);

/// The settings files in the library's folder that no copy holds: what assistants may do, a test
/// copy's stand-in for the store of secrets, and what the app makes again by itself.
const NOT_COPIED: [&str; 4] =
    ["ai-assistants.json", "canva-test-sign-in.json", "song-ids-index.json", "ndi-check.json"];
/// The one file at the library's top, not JSON, that is copied.
const THEMES_IN_USE: &str = "themes-in-use.txt";
/// The files at the library's top that a copy puts back: the work, and how things look. None says
/// who or what may do something, or connects to anything; a file that does never goes here.
/// AirPlay's settings (`mirror.json`) are such a file though nothing in them is secret: whether
/// devices on the network find this computer, and whether each is asked about before its picture
/// comes in. A copy holds them, and what is chosen now stays.
const WORK: [&str; 15] = [
    "audio.json",
    BIBLE_HISTORY,
    "bible-page.json",
    "libraries.json",
    "live-values.json",
    "macros.json",
    MEDIA,
    "messages.json",
    PREFERENCES,
    "props.json",
    SCREENS,
    SERVICES,
    "stage-layouts.json",
    THEMES_IN_USE,
    TIMERS,
];
/// The small choices, one of which lets the app ask for newer versions by itself: off now, it
/// stays off ([`with_checks_off`]).
const PREFERENCES: &str = "preferences.json";
const SCREENS: &str = "screens.json";
const TIMERS: &str = "timers.json";
const MEDIA: &str = "media.json";
/// The playlists.
const SERVICES: &str = "services.json";
const BIBLE_HISTORY: &str = "bible-history.json";
/// TimelyChurch's note of what came from it: only its lists go back ([`with_lists_of`]).
const TIMELYCHURCH: &str = "TimelyChurch/settings.json";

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
    /// The numbered file, written beside the one it replaces, takes its place.
    Swap(usize),
    /// Putting a copy back failed, and is about to be undone.
    Undo,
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

/// Whether a copy's file of this name is written back; every other stays as it is now.
fn goes_back(name: &str) -> bool {
    name == TIMELYCHURCH || name.starts_with("Songs/") || name.starts_with("Themes/") || WORK.contains(&name)
}

/// Every file of `library` a copy holds, in the order of their names. Fails when the library isn't
/// there at all (its drive is unplugged): never an empty copy in its place.
fn covered(library: &Path) -> io::Result<Vec<Item>> {
    let mut found = Vec::new();
    std::fs::read_dir(library)?;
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
/// and first one made within a day for the same update (tried again), which `new` stands for,
/// unless the newer version has used the library since: then only the older copy may have the work
/// as it was before that version. Nothing goes for a copy without a song, nor one being put back.
fn prune(library: &Path, new: &Copy) {
    const SAME_TRY: i64 = 24 * 60 * 60;
    let before_updates: Vec<Copy> = list(library).into_iter().filter(|copy| copy.record.why == Why::Update).collect();
    // The one just made must be there and whole, or nothing goes.
    if new.record.why != Why::Update || new.record.songs == 0 || !before_updates.contains(new) {
        return;
    }
    let folder = library.join(FOLDER);
    let under = under_way(library).and_then(Result::ok);
    let needed = |copy: &Copy| under.as_ref().is_some_and(|under| [&under.copy, &under.before].contains(&&copy.name));
    let same_try = |copy: &Copy| {
        let (old, new) = (&copy.record, &new.record);
        old.from == new.from
            && old.to == new.to
            && (0..SAME_TRY).contains(&(new.made - old.made))
            && !folder.join(&copy.name).join(WENT_IN).exists()
    };
    let (tries, rest): (Vec<Copy>, Vec<Copy>) =
        before_updates.into_iter().partition(|copy| copy != new && same_try(copy));
    let others = rest.into_iter().filter(|copy| copy != new).skip(KEEP - 1);
    for copy in tries.into_iter().chain(others).filter(|copy| !needed(copy)) {
        delete(library, &copy, KEEP);
    }
}

/// Deletes one copy, of a kind of which the last `kept` are kept.
fn delete(library: &Path, copy: &Copy, kept: usize) {
    let folder = library.join(FOLDER).join(&copy.name);
    // The record first: what is left of one deleted half-way is never offered.
    let gone = std::fs::remove_file(folder.join(RECORD))
        .and_then(|()| std::fs::remove_file(folder.join(ZIP)))
        .and_then(|()| match std::fs::remove_file(folder.join(WENT_IN)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => std::fs::remove_dir(&folder),
        });
    crate::applog::event(
        "safety copy",
        &match gone {
            Ok(()) => format!("\u{201c}{}\u{201d} deleted: the last {kept} are kept", copy.name),
            Err(e) => format!("\u{201c}{}\u{201d} could not be deleted: {e}", copy.name),
        },
    );
}

/// Deletes the copies of the work done since beyond the last [`KEEP_SINCE`] that are as they were
/// made. Never one that a putting back under way goes by, one that a newer version is still to
/// find its settings in, or the newest whole copy of any kind that has songs. A damaged one
/// counts for none, and stays. Called when nothing is being put back: at a start, and after one
/// was put back.
fn prune_since(library: &Path) {
    let since = |copy: &&Copy| copy.record.why != Why::Update;
    if list(library).iter().filter(since).count() <= KEEP_SINCE {
        return;
    }
    let under = under_way(library).and_then(Result::ok);
    // A note that can't be read: nobody knows what it needs.
    if under.is_none() && library.join(FOLDER).join(PUTTING_BACK).exists() {
        return;
    }
    let went = went_back(library);
    let whole = list_checked(library);
    let last_good = whole.iter().find(|copy| copy.record.songs > 0);
    let needed = |copy: &Copy| {
        Some(copy) == last_good
            || under.as_ref().is_some_and(|under| [&under.copy, &under.before].contains(&&copy.name))
            || went.iter().any(|went| went.copy == copy.name)
    };
    for copy in whole.iter().filter(since).skip(KEEP_SINCE).filter(|copy| !needed(copy)) {
        delete(library, copy, KEEP_SINCE);
    }
}

/// How many bytes the copies take, damaged ones too.
pub fn room_taken(library: &Path) -> u64 {
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten();
    inside(library.join(FOLDER))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .flat_map(|copy| inside(copy.path()))
        .filter_map(|file| file.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|meta| meta.len())
        .sum()
}

// ---------------------------------------------------------------------------------------------
// Reading one

/// A file in a copy: its bytes and, on a Mac and Linux, who may read it.
#[derive(Clone)]
struct Held {
    bytes: Vec<u8>,
    #[cfg_attr(not(unix), allow(dead_code))]
    mode: Option<u32>,
}

/// A copy's files, by name.
type Files = BTreeMap<String, Held>;

/// Everything in a copy, by name, once its SHA-256 is the one `copy.json` says and every name in
/// it is one a copy holds. [`Problem::Damaged`] otherwise.
fn read(library: &Path, copy: &Copy) -> Made<Files> {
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

/// The copies that are as they were made, by their SHA-256: the ones to offer. A damaged one is
/// said in the log. Each is read whole only when it is new or changed since the last time.
pub fn list_checked(library: &Path) -> Vec<Copy> {
    type Seen = (PathBuf, u64, Option<std::time::SystemTime>);
    static CHECKED: Mutex<Vec<(Seen, bool)>> = Mutex::new(Vec::new());
    let whole = |copy: &Copy| {
        let zip = library.join(FOLDER).join(&copy.name).join(ZIP);
        let Ok(meta) = std::fs::metadata(&zip) else { return false };
        let seen = (zip, meta.len(), meta.modified().ok());
        let known = |checked: &Vec<(Seen, bool)>| checked.iter().find(|(one, _)| *one == seen).map(|(_, whole)| *whole);
        if let Some(whole) = known(&CHECKED.lock().unwrap_or_else(PoisonError::into_inner)) {
            return whole;
        }
        let whole = sha256_of(&seen.0).is_ok_and(|got| got == copy.record.sha256);
        if !whole {
            let said = format!("\u{201c}{}\u{201d} is not as it was made: it isn't offered", copy.name);
            crate::applog::problem("safety copy", &said);
        }
        CHECKED.lock().unwrap_or_else(PoisonError::into_inner).push((seen, whole));
        whole
    };
    list(library).into_iter().filter(whole).collect()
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
    /// It failed, and the library is being made what `before` has again.
    #[serde(default)]
    undo: bool,
}

/// What is noted to be under way; an error for a note that can't be read.
fn under_way(library: &Path) -> Option<Made<Under>> {
    let bytes = std::fs::read(library.join(FOLDER).join(PUTTING_BACK)).ok()?;
    Some(
        serde_json::from_slice(&bytes)
            .map_err(|e| Failed { why: Problem::Damaged, detail: format!("the note is damaged: {e}") }),
    )
}

/// How putting a copy back went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Back {
    /// The copy of the library as it was.
    pub before: Copy,
    pub changed: Changed,
}

/// The files written and taken away, and those left as they are because no copy has them so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    pub written: usize,
    pub removed: usize,
    pub left: usize,
}

fn find(library: &Path, name: &str) -> Made<Copy> {
    list(library).into_iter().find(|copy| copy.name == name).ok_or_else(|| Failed {
        why: Problem::Damaged,
        detail: format!("there is no whole copy \u{201c}{name}\u{201d}"),
    })
}

/// What putting `copy` back makes the library's files, which are `today`'s now: the work as the
/// copy has it, and nothing allowed that isn't today. What isn't named stays as it is.
fn wanted(copy: &Files, today: &Files) -> Files {
    let mut wanted: Files = copy
        .iter()
        .filter(|(name, _)| goes_back(name) && *name != TIMELYCHURCH)
        .map(|(name, held)| (name.clone(), held.clone()))
        .collect();
    if let (Some(then), Some(now)) = (wanted.get_mut(PREFERENCES), today.get(PREFERENCES))
        && let Some(bytes) = with_checks_off(&now.bytes, &then.bytes)
    {
        then.bytes = bytes;
    }
    // Connected or not, and to which church, as it is now.
    if let Some(now) = today.get(TIMELYCHURCH) {
        let lists = copy.get(TIMELYCHURCH).and_then(|then| with_lists_of(&now.bytes, &then.bytes));
        let bytes = lists.unwrap_or_else(|| now.bytes.clone());
        wanted.insert(TIMELYCHURCH.to_owned(), Held { bytes, mode: now.mode });
    }
    wanted
}

/// The files of a copy that putting one back changes, as they are in it: what an undo goes by.
fn as_it_was(before: &Files) -> Files {
    before.iter().filter(|(name, _)| goes_back(name)).map(|(name, held)| (name.clone(), held.clone())).collect()
}

/// Puts the copy `name` back: checks it, copies the library as it is, then makes the songs,
/// themes and settings what the copy holds ([`wanted`]). `version`: the one running. With nothing
/// of the app using the library. On a failure the library is put back as it was, from the copy just
/// made.
pub fn put_back(library: &Path, name: &str, version: &str, now: i64, gate: &Gate) -> Made<Back> {
    let copy = find(library, name)?;
    let held = read(library, &copy)?;
    let ask = Ask { why: Why::PutBack, from: version, to: &copy.record.from, now };
    let before = make(library, &ask, &|step| match step {
        // The numbers a test counts are the files put back.
        Step::File(_) => Ok(()),
        step => gate(step),
    })?;
    // Read back whole before anything it is to vouch for is changed.
    let today = read(library, &before)?;
    let (then, today) = (wanted(&held, &today), as_it_was(&today));
    let note = library.join(FOLDER).join(PUTTING_BACK);
    let say = |undo: bool| {
        let under = Under { copy: copy.name.clone(), before: before.name.clone(), undo };
        crate::whole_file::replace_note(&note, &serde_json::to_vec(&under).unwrap_or_default())
    };
    say(false).map_err(|e| Failed::at("the note could not be written", &e))?;
    let failed = match write_back(library, &then, &today, gate) {
        Ok(changed) => {
            let _ = std::fs::remove_file(&note);
            prune_since(library);
            return Ok(Back { before, changed });
        }
        Err(failed) => failed,
    };
    // As it was. If even that can't be done, the note stays, and the next start tries.
    let _ = say(true);
    let undone = gate(Step::Undo)
        .map_err(|e| Failed::at("undoing it", &e))
        .and_then(|()| write_back(library, &today, &then, &|_| Ok(())));
    match undone {
        Ok(_) => {
            let _ = std::fs::remove_file(&note);
            Err(failed)
        }
        Err(undo) => Err(Failed { detail: format!("{}; and undoing it: {}", failed.detail, undo.detail), ..failed }),
    }
}

/// Leaves how putting a copy back went for the next start to say ([`at_start`]).
fn note_put_back(library: &Path, went: Result<(i64, i64), Problem>) {
    let text = serde_json::to_vec(&went).unwrap_or_default();
    let _ = crate::whole_file::replace_note(&library.join(FOLDER).join(PUT_BACK), &text);
}

/// At a start: finishes what a power cut stopped, or the undoing of what failed (`true`). `None`
/// when nothing was under way. What can't be finished is left noted, for the next start.
fn finish_putting_back(library: &Path) -> Option<Made<bool>> {
    let done = under_way(library)?.and_then(|under| {
        let today = read(library, &find(library, &under.before)?)?;
        let held = read(library, &find(library, &under.copy)?)?;
        let (then, today) = (wanted(&held, &today), as_it_was(&today));
        let (to, from) = if under.undo { (&today, &then) } else { (&then, &today) };
        write_back(library, to, from, &|_| Ok(())).map(|_| under.undo)
    });
    // A note whose copies aren't whole any more can never be finished.
    if done.as_ref().map_or_else(|failed| failed.why == Problem::Damaged, |_| true) {
        let _ = std::fs::remove_file(library.join(FOLDER).join(PUTTING_BACK));
    }
    Some(done)
}

/// What tells one file from another on the disk (see [`file_at`]).
#[cfg(unix)]
type FileId = (u64, u64);
#[cfg(not(unix))]
type FileId = PathBuf;

/// Which file a path leads to: the same for two spellings of one, whatever its letters. An error
/// where there is none, or it can't be told. On a Mac and Linux it is the file's own number on its
/// disk: on Linux a disk that ignores capitals (a USB stick, a network folder) gives a path back in
/// the letters asked with. Writing a file anew gives it another number.
fn file_at(path: &Path) -> io::Result<FileId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).map(|meta| (meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        std::fs::canonicalize(path)
    }
}

/// Names by their letters alone, whatever the capitals.
fn by_letters(files: &Files) -> HashMap<String, Vec<&str>> {
    let mut names: HashMap<String, Vec<&str>> = HashMap::new();
    for name in files.keys() {
        names.entry(name.to_lowercase()).or_default().push(name);
    }
    names
}

/// The files a folder of the library has, by the names the disk itself gives them.
fn listed_in(library: &Path, folder: &str) -> io::Result<Vec<String>> {
    let entries = std::fs::read_dir(library.join(folder))?;
    entries.map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned())).collect()
}

/// Whether a file that isn't among those `kept` ([`by_letters`]) may be taken away, as far as its
/// name says. One that differs from a kept name only in its capitals may only where the folder's
/// own listing has both: on a disk that ignores capitals they are one file, listed once. `listed`:
/// what a folder of the library has now.
fn may_go(
    name: &str,
    kept: &HashMap<String, Vec<&str>>,
    listed: &dyn Fn(&str) -> io::Result<Vec<String>>,
) -> io::Result<bool> {
    let Some(alike) = kept.get(&name.to_lowercase()) else { return Ok(true) };
    let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
    let listed = listed(folder)?;
    let has = |file: &str| listed.iter().any(|listed| listed == file);
    Ok(has(file) && alike.iter().all(|kept| has(kept.rsplit_once('/').map_or(*kept, |(_, file)| file))))
}

/// Makes the library's files, which are `from`'s, what `to` has: those that differ are written,
/// and those `to` hasn't are taken away. Only what another copy has is ever replaced or taken
/// away: a file that is neither `from`'s nor `to`'s (changed meanwhile, from a synced folder, say)
/// stays. Doing it again after a stop does what is left.
///
/// Which file a name leads to is asked of the disk, never told from its letters ([`file_at`]): on
/// most Macs and Windows computers "foo" and "Foo" are one file, on most Linux disks two. One
/// renamed only in its capitals since the copy is the copy's file still. It is asked again after
/// the writes, which make new files. **What can't be told for sure is kept**: a song too many is
/// better than one too few.
fn write_back(library: &Path, to: &Files, from: &Files, gate: &Gate) -> Made<Changed> {
    let mut changed = Changed::default();
    let mut writes = Vec::new();
    let read_now = |path: &Path, name: &str| match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Failed::at(name, &e)),
    };
    let left = |name: &str| {
        crate::applog::event("safety copy", &format!("{name} was changed meanwhile: it stays as it is"));
    };
    let others: Vec<(&String, &Held)> = from.iter().filter(|(name, _)| !to.contains_key(*name)).collect();
    let were: Vec<Option<FileId>> = others.iter().map(|(name, _)| file_at(&library.join(name)).ok()).collect();
    // What each file is to hold: two names can lead to one, by a link.
    let mut meant: HashMap<PathBuf, &[u8]> = HashMap::new();
    for (name, file) in to {
        // Where it is a link, the file it leads to, as every save does.
        let path = library.join(name);
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(bytes) = meant.get(&path) {
            if *bytes != file.bytes.as_slice() {
                left(name);
                changed.left += 1;
            }
            continue;
        }
        meant.insert(path.clone(), &file.bytes);
        let now = read_now(&path, name)?;
        if now.as_ref() == Some(&file.bytes) {
            continue;
        }
        let renamed = || {
            let this = file_at(&path).ok()?;
            let at = were.iter().position(|file| file.as_ref() == Some(&this))?;
            Some(others[at].1)
        };
        if now.is_some() && now.as_ref() != from.get(name).or_else(renamed).map(|file| &file.bytes) {
            left(name);
            changed.left += 1;
            continue;
        }
        writes.push(Writing { name, path, bytes: &file.bytes, mode: file.mode });
    }
    write_all(library, &writes, gate)?;
    changed.written = writes.len();
    // Where one of `to`'s can't be found now, any of the others may be it.
    let kept: io::Result<HashSet<FileId>> = if others.is_empty() {
        Ok(HashSet::new())
    } else {
        to.keys().map(|name| file_at(&library.join(name))).collect()
    };
    let letters = if others.is_empty() { HashMap::new() } else { by_letters(to) };
    for (name, file) in others {
        let path = library.join(name);
        let one_of_them = match (&kept, file_at(&path)) {
            (_, Err(e)) if e.kind() == io::ErrorKind::NotFound => continue,
            (Ok(kept), Ok(this)) if kept.contains(&this) => Ok(true),
            (Ok(_), Ok(_)) => {
                may_go(name, &letters, &|folder| listed_in(library, folder)).map(|may| !may).map_err(|e| e.to_string())
            }
            (Err(e), _) => Err(e.to_string()),
            (_, Err(e)) => Err(e.to_string()),
        };
        match one_of_them {
            Ok(false) => {}
            Ok(true) => continue,
            Err(why) => {
                let said = format!("{name} stays: whether it is a file of the copy can't be told ({why})");
                crate::applog::event("safety copy", &said);
                changed.left += 1;
                continue;
            }
        }
        match read_now(&path, name)? {
            None => {}
            Some(now) if now == file.bytes => {
                std::fs::remove_file(&path).map_err(|e| Failed::at(name, &e))?;
                changed.removed += 1;
            }
            Some(_) => {
                left(name);
                changed.left += 1;
            }
        }
    }
    // What is kept of these files elsewhere is made again.
    for made_again in ["song-ids-index.json", "TimelyChurch/services.json"] {
        let _ = std::fs::remove_file(library.join(made_again));
    }
    flush_folders(library);
    Ok(changed)
}

/// A file to be written in the library.
struct Writing<'a> {
    name: &'a str,
    path: PathBuf,
    bytes: &'a [u8],
    #[cfg_attr(not(unix), allow(dead_code))]
    mode: Option<u32>,
}

/// Writes each file whole beside the one it replaces and flushes them all, and only then puts them
/// in place, one after another: a full disk is met before anything is replaced, and a power cut
/// leaves each file as it was or as it is to be.
fn write_all(library: &Path, writes: &[Writing], gate: &Gate) -> Made<()> {
    let parts: Vec<PathBuf> = writes
        .iter()
        .map(|write| {
            let mut part = write.path.as_os_str().to_owned();
            part.push(".part");
            PathBuf::from(part)
        })
        .collect();
    let done = (|| -> Made<()> {
        for (at, (write, part)) in writes.iter().zip(&parts).enumerate() {
            gate(Step::File(at)).and_then(|()| write_part(part, write)).map_err(|e| Failed::at(write.name, &e))?;
        }
        flush_all(&parts)?;
        for (at, (write, part)) in writes.iter().zip(&parts).enumerate() {
            gate(Step::Swap(at))
                .and_then(|()| crate::whole_file::rename_into_place(part, &write.path))
                .map_err(|e| Failed::at(write.name, &e))?;
        }
        Ok(())
    })();
    if done.is_err() {
        for part in &parts {
            let _ = std::fs::remove_file(part);
        }
    }
    flush_folders(library);
    done
}

fn write_part(part: &Path, write: &Writing) -> io::Result<()> {
    if let Some(folder) = part.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::remove_file(part) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(write.mode.unwrap_or(0o644));
    }
    options.open(part)?.write_all(write.bytes)
}

/// Flushes the folders a copy's files are in.
fn flush_folders(library: &Path) {
    for folder in ["", "Songs", "Themes", "TimelyChurch"] {
        crate::whole_file::flush_folder(&library.join(folder));
    }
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
    let was = now.clone();
    let fields = now.as_object_mut()?;
    for list in ["songs", "services", "let_go"] {
        match copied.get(list) {
            Some(value) => fields.insert(list.to_owned(), value.clone()),
            None => fields.remove(list),
        };
    }
    if now == was {
        return None;
    }
    serde_json::to_vec_pretty(&now).ok()
}

/// The small choices of a copy with the daily check for newer versions off, when it is off `now`
/// and wasn't in the copy (a file that doesn't say has it on). `None` where nothing is to change.
fn with_checks_off(now: &[u8], copied: &[u8]) -> Option<Vec<u8>> {
    const CHECKS: &str = "updates_daily";
    let off = |value: &Value| value.get(CHECKS) == Some(&Value::Bool(false));
    let (now, mut copied): (Value, Value) = (serde_json::from_slice(now).ok()?, serde_json::from_slice(copied).ok()?);
    if !off(&now) || off(&copied) {
        return None;
    }
    copied.as_object_mut()?.insert(CHECKS.to_owned(), Value::Bool(false));
    serde_json::to_vec_pretty(&copied).ok()
}

// ---------------------------------------------------------------------------------------------
// Settings the version gone back to didn't know

/// A field a version added to the work it saves, which the versions before it drop.
struct Added {
    /// The first version that has it, written with `-0`, the earliest there can be of it: a
    /// development build of that version knows the field too.
    version: &'static str,
    of: Holder,
    field: &'static str,
}

/// What a field belongs to, and where that is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holder {
    /// The small choices, at the top of their file.
    Preferences,
    /// A screen. One that goes somewhere else now gets nothing back: its part, its format
    /// and its measures were for the display it was on.
    Screen,
    /// An object of a slide, a theme's template, a prop or a stage layout. One made another kind
    /// of object meanwhile gets nothing back.
    Object,
    /// A gradient of an object or of its words. One that runs another way or to another colour now
    /// gets nothing back.
    Gradient,
    /// A timer. One set to count another way meanwhile gets nothing back.
    Timer,
    /// The same as [`Holder::Object`], of one kind only: another kind can have a field of that
    /// name from before.
    ObjectOf(&'static str),
    /// The look of a text box's words.
    Style,
    /// Some of the words of a text box ([`bring_in_parts`]).
    Words,
    /// One of the lines of a text box ([`bring_in_parts`]).
    Line,
    /// A media playlist.
    MediaPlaylist,
    /// A picture or video in the media bin. One with another file meanwhile gets nothing back: its
    /// name, what is still to be copied and what it is a copy of were the other file's.
    MediaItem,
    /// A Bible passage of a playlist, told by its reference and numbering ([`bring_in_passages`]).
    Passage,
    /// A passage of the Bible history, told the same way.
    HistoryEntry,
}

/// Every field added since 1.0.2, with the version that added it. **A version that adds a field to
/// the songs, themes, or files of [`WORK`] names it here** (`tests.rs` fails until it does). A
/// field inside a new one, or in a new file, needs no line: an older version drops the outer one
/// whole and never writes the file.
///
/// Two are not here on purpose. That AirPlay went off by itself (`off_by_itself` in
/// `mirror.json`): an older version drops it only as AirPlay's settings are changed there, and off
/// is then somebody's choice, which stays; that file never goes back. And a video's `fit_by_shape`,
/// which 1.0.2 added and 1.0.1 drops: `media-scaling.json` keeps what it says (`media.rs`).
static ADDED: [Added; 36] = [
    Added { version: "1.1.0-0", of: Holder::Object, field: "value_links" },
    Added { version: "1.1.0-0", of: Holder::ObjectOf("image"), field: "mask" },
    Added { version: "1.1.0-0", of: Holder::ObjectOf("image"), field: "corner" },
    Added { version: "1.1.0-0", of: Holder::ObjectOf("mirror"), field: "sound" },
    Added { version: "1.1.0-0", of: Holder::Screen, field: "picture" },
    Added { version: "1.1.0-0", of: Holder::Screen, field: "part" },
    Added { version: "1.1.0-0", of: Holder::Screen, field: "format" },
    Added { version: "1.1.0-0", of: Holder::Preferences, field: "room_name" },
    Added { version: "1.1.0-0", of: Holder::Preferences, field: "pictures_lost" },
    Added { version: "1.1.0-0", of: Holder::Preferences, field: "songbooks_part_in" },
    Added { version: "1.1.0-0", of: Holder::Preferences, field: "packs_part_in" },
    Added { version: "1.1.0-0", of: Holder::Preferences, field: "pack_folder" },
    Added { version: "1.2.0-0", of: Holder::Object, field: "outline" },
    Added { version: "1.2.0-0", of: Holder::ObjectOf("text"), field: "paragraphs" },
    Added { version: "1.2.0-0", of: Holder::Object, field: "line_look" },
    Added { version: "1.2.0-0", of: Holder::ObjectOf("image"), field: "plays_once" },
    Added { version: "1.2.0-0", of: Holder::Gradient, field: "stops" },
    Added { version: "1.2.0-0", of: Holder::Gradient, field: "path" },
    Added { version: "1.2.0-0", of: Holder::Gradient, field: "smooth" },
    Added { version: "1.2.0-0", of: Holder::Preferences, field: "slow_screens_closed" },
    Added { version: "1.2.0-0", of: Holder::Screen, field: "last_row" },
    Added { version: "1.2.0-0", of: Holder::Screen, field: "seen" },
    Added { version: "1.2.0-0", of: Holder::Timer, field: "days" },
    Added { version: "1.2.0-0", of: Holder::Timer, field: "clear_after_zero" },
    Added { version: "1.2.0-0", of: Holder::MediaPlaylist, field: "announce" },
    Added { version: "1.2.0-0", of: Holder::MediaItem, field: "name" },
    Added { version: "1.2.0-0", of: Holder::MediaItem, field: "to_library" },
    Added { version: "1.2.0-0", of: Holder::MediaItem, field: "copied_from" },
    Added { version: "1.2.0-0", of: Holder::Passage, field: "counted_by" },
    Added { version: "1.2.0-0", of: Holder::HistoryEntry, field: "counted_by" },
    Added { version: "1.2.0-0", of: Holder::Style, field: "columns" },
    Added { version: "1.2.0-0", of: Holder::Words, field: "raised" },
    Added { version: "1.2.0-0", of: Holder::Words, field: "capitals" },
    Added { version: "1.2.0-0", of: Holder::Words, field: "highlight" },
    Added { version: "1.3.0-0", of: Holder::Line, field: "marker_picture" },
    Added { version: "1.3.0-0", of: Holder::Object, field: "words_along" },
];

impl Added {
    fn since(&self, version: &Version) -> bool {
        Version::parse(self.version).is_some_and(|added| added > *version)
    }

    /// Whether it is a field of this thing, as it was and as it is now: one of the list named
    /// `list` in the file named `file` (at its top, no list).
    fn belongs(&self, file: &str, list: &str, was: &Map<String, Value>, now: &Map<String, Value>) -> bool {
        let same = |field: &str| was.get(field) == now.get(field);
        match self.of {
            Holder::Preferences => file == PREFERENCES && list.is_empty(),
            Holder::Screen => file == SCREENS && list == "screens" && same("output"),
            Holder::Timer => {
                let counts = |timer: &Map<String, Value>| timer.get("kind").and_then(|kind| kind.get("type")).cloned();
                file == TIMERS && list.is_empty() && counts(was) == counts(now)
            }
            Holder::MediaPlaylist => file == MEDIA && list == "playlists",
            Holder::MediaItem => file == MEDIA && list == "entries" && same("path"),
            Holder::Passage => file == SERVICES && list == "items" && same("lookup") && same("numbering"),
            Holder::HistoryEntry => file == BIBLE_HISTORY && list.is_empty() && same("passage") && same("numbering"),
            // (An outline stands in for the shape it was given: not for one chosen since.)
            Holder::Object if self.field == "outline" => {
                list == "objects" && ["kind", "shape", "corner"].into_iter().all(same)
            }
            // (Nor how a line is dashed for another line.)
            Holder::Object if self.field == "line_look" => list == "objects" && same("kind") && same("stroke"),
            Holder::Gradient => {
                matches!(list, "gradient" | "background_gradient") && ["kind", "to", "angle"].into_iter().all(same)
            }
            Holder::Object => list == "objects" && same("kind"),
            // (The looks of single lines are for the words they were given to, and for the box's look.)
            Holder::ObjectOf("text") if self.field == "paragraphs" => {
                list == "objects" && ["kind", "text", "style"].into_iter().all(same)
            }
            Holder::Style => list == "style",
            Holder::Words | Holder::Line => false,
            // (Said of the video it was given to, not of one chosen since.)
            Holder::ObjectOf("image") if self.field == "plays_once" => {
                list == "objects" && ["kind", "file"].into_iter().all(same)
            }
            Holder::ObjectOf(kind) => {
                list == "objects" && same("kind") && was.get("kind").and_then(Value::as_str) == Some(kind)
            }
        }
    }
}

/// What [`WENT_BACK`] says: the copy made before going back, from which version to which.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WentBack {
    copy: String,
    from: String,
    to: String,
}

/// What is noted of going back, the last time last: gone back twice (1.3 to 1.2, then to 1.1), each
/// copy has what the version after it leaves out.
fn went_back(library: &Path) -> Vec<WentBack> {
    std::fs::read(library.join(FOLDER).join(WENT_BACK))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn note_went_back(library: &Path, went: &[WentBack]) -> io::Result<()> {
    let note = library.join(FOLDER).join(WENT_BACK);
    if went.is_empty() {
        return std::fs::remove_file(&note);
    }
    crate::whole_file::replace_note(&note, &serde_json::to_vec(went)?)
}

/// Notes in the library that `copy` holds what the version gone back to leaves out.
pub fn note_going_back(library: &Path, copy: &Copy) -> Made<()> {
    let mut went = went_back(library);
    went.push(WentBack { copy: copy.name.clone(), from: copy.record.from.clone(), to: copy.record.to.clone() });
    note_went_back(library, &went).map_err(|e| Failed::at("the note could not be written", &e))
}

/// At the first start of the version gone back from, or a later one: puts back what the older
/// version left out of the files it saved. `None` when this library wasn't gone back with (or
/// `this` is older still); else how many files got something back.
fn bring_back(library: &Path, this: &Version) -> Option<Made<usize>> {
    let (mine, mut left): (Vec<WentBack>, Vec<WentBack>) =
        went_back(library).into_iter().partition(|went| Version::parse(&went.from).is_some_and(|from| *this >= from));
    if mine.is_empty() {
        return None;
    }
    let (mut files, mut failure) = (0, None);
    // The last first: what it brings back is what the one before it goes by.
    for went in mine.into_iter().rev() {
        match bring_back_from(library, &went) {
            Ok(changed) => files += changed,
            Err(failed) => {
                if failed.why != Problem::Damaged {
                    left.push(went);
                }
                failure = Some(failed);
            }
        }
    }
    if let Err(e) = note_went_back(library, &left) {
        crate::applog::event("safety copy", &format!("the note of going back couldn't be changed: {e}"));
    }
    Some(failure.map_or(Ok(files), Err))
}

fn bring_back_from(library: &Path, went: &WentBack) -> Made<usize> {
    // What the version gone back to didn't know. It knew all the rest, and what is missing of
    // that was cleared there.
    let lost: Vec<&Added> = match Version::parse(&went.to) {
        Some(older) => ADDED.iter().filter(|added| added.since(&older)).collect(),
        None => Vec::new(),
    };
    if lost.is_empty() {
        return Ok(0);
    }
    let full = read(library, &find(library, &went.copy)?)?;
    let mut changed = Vec::new();
    let mut seen = HashSet::new();
    // Never a file that allows something, nor TimelyChurch's: they are as they were left.
    for (name, file) in full.iter().filter(|(name, _)| goes_back(name) && *name != TIMELYCHURCH) {
        let path = library.join(name);
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        // Once, where two names lead to one file.
        if !seen.insert(path.clone()) {
            continue;
        }
        let Ok(now) = std::fs::read(&path) else { continue };
        if now == file.bytes {
            continue;
        }
        let (Ok(base), Ok(mut value)) =
            (serde_json::from_slice::<Value>(&file.bytes), serde_json::from_slice::<Value>(&now))
        else {
            continue;
        };
        let added = bring_in(&base, &mut value, name, "", &lost) + bring_in_passages(base, &mut value, name, &lost);
        if added == 0 {
            continue;
        }
        let Ok(bytes) = serde_json::to_vec_pretty(&value) else { continue };
        changed.push((name, path, bytes, file.mode));
    }
    let writes: Vec<Writing> = changed
        .iter()
        .map(|(name, path, bytes, mode)| Writing { name, path: path.clone(), bytes, mode: *mode })
        .collect();
    write_all(library, &writes, &|_| Ok(()))?;
    Ok(writes.len())
}

/// Puts into `now` the `lost` fields `was` has and it hasn't: in objects, and in lists' items of
/// the same `id`. Nothing there is changed, no item comes back into a list. How many were put in.
/// `file` is the file's name in the library, `list` the field they are in.
fn bring_in(was: &Value, now: &mut Value, file: &str, list: &str, lost: &[&Added]) -> usize {
    match (was, now) {
        (Value::Object(was), Value::Object(now)) => {
            let mut added = 0;
            // (What is inside first: some fields only come back where another is as it was.)
            for (name, inside) in now.iter_mut() {
                if let Some(was) = was.get(name) {
                    added += bring_in(was, inside, file, name, lost);
                }
            }
            for lost in lost {
                if let Some(value) = was.get(lost.field)
                    && !now.contains_key(lost.field)
                    && lost.belongs(file, list, was, now)
                {
                    now.insert(lost.field.to_owned(), value.clone());
                    added += 1;
                }
            }
            if list == "objects" {
                added += usize::from(bring_in_parts::<sp_model::TextSpan>(was, now, lost));
                added += usize::from(bring_in_parts::<sp_model::ParagraphStyle>(was, now, lost));
            }
            added
        }
        (Value::Array(was), Value::Array(now)) => {
            let id = |item: &Value| item.get("id").filter(|id| !id.is_null()).cloned();
            now.iter_mut()
                .filter_map(|item| {
                    let wanted = id(item)?;
                    let same = was.iter().find(|item| id(item).as_ref() == Some(&wanted))?;
                    Some(bring_in(same, item, file, list, lost))
                })
                .sum()
        }
        _ => 0,
    }
}

/// The looks of parts of a box's text: of some of its words, or of its lines.
trait OfText: PartialEq + serde::de::DeserializeOwned {
    /// The object's field they are in, what they are to [`ADDED`], and the fields of the object they are
    /// for.
    const FIELD: &'static str;
    const HOLDER: Holder;
    const FOR: &'static [&'static str];
    /// As a version makes them fit the text when it reads them.
    fn as_read(all: Vec<Self>, text: &str) -> Vec<Self>;
}

impl OfText for sp_model::TextSpan {
    const FIELD: &'static str = "spans";
    const HOLDER: Holder = Holder::Words;
    const FOR: &'static [&'static str] = &["kind", "text"];
    fn as_read(all: Vec<Self>, text: &str) -> Vec<Self> {
        sp_model::TextSpan::normalize(all, text.chars().count())
    }
}

impl OfText for sp_model::ParagraphStyle {
    const FIELD: &'static str = "paragraphs";
    const HOLDER: Holder = Holder::Line;
    const FOR: &'static [&'static str] = &["kind", "text", "style"];
    fn as_read(all: Vec<Self>, text: &str) -> Vec<Self> {
        sp_model::paragraphs::normalize(all, text)
    }
}

/// [`bring_in`] for the looks of parts of a box's text, which have no id: they come back where the
/// text and all the looks the older version knows were left as they were, and nowhere else.
fn bring_in_parts<T: OfText>(was: &Map<String, Value>, now: &mut Map<String, Value>, lost: &[&Added]) -> bool {
    let fields: Vec<&str> = lost.iter().filter(|lost| lost.of == T::HOLDER).map(|lost| lost.field).collect();
    let Some(before) = was.get(T::FIELD).filter(|_| T::FOR.iter().all(|f| was.get(*f) == now.get(*f))) else {
        return false;
    };
    let mut known = before.clone();
    let mut gone = 0;
    for span in known.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
        gone += fields.iter().filter(|field| span.remove(**field).is_some()).count();
    }
    if gone == 0 {
        return false;
    }
    // What the older version made of them as it read them.
    let text = was.get("text").and_then(Value::as_str).unwrap_or_default();
    let as_read = |looks: Option<&Value>| -> Option<Vec<T>> {
        let looks = looks.map_or(Some(Vec::new()), |looks| serde_json::from_value(looks.clone()).ok())?;
        Some(T::as_read(looks, text))
    };
    let same = as_read(Some(&known)).is_some_and(|known| as_read(now.get(T::FIELD)) == Some(known));
    if same {
        now.insert(T::FIELD.to_owned(), before.clone());
    }
    same
}

/// [`bring_in`] for the passages of the playlists and of the Bible history, which have no id: one
/// is known again by its reference and numbering, wherever it is now. Where several were written
/// alike and differ in the field, none gets it.
fn bring_in_passages(mut was: Value, now: &mut Value, file: &str, lost: &[&Added]) -> usize {
    let list = if file == SERVICES { "items" } else { "" };
    let was = passages(&mut was, file);
    let mut added = 0;
    for now in passages(now, file) {
        for lost in lost.iter().filter(|lost| !now.contains_key(lost.field)).collect::<Vec<_>>() {
            let mut same = was.iter().filter(|was| lost.belongs(file, list, was, now)).map(|was| was.get(lost.field));
            if let Some(Some(value)) = same.next()
                && same.all(|other| other == Some(value))
            {
                now.insert(lost.field.to_owned(), value.clone());
                added += 1;
            }
        }
    }
    added
}

/// The items of every playlist, or the entries of the Bible history; nothing in another file.
fn passages<'a>(value: &'a mut Value, file: &str) -> Vec<&'a mut Map<String, Value>> {
    let mut all: Vec<&'a mut Value> = Vec::new();
    match file {
        SERVICES => {
            for playlist in value.get_mut("list").and_then(Value::as_array_mut).into_iter().flatten() {
                all.extend(playlist.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten());
            }
        }
        BIBLE_HISTORY => all.extend(value.as_array_mut().into_iter().flatten()),
        _ => {}
    }
    all.into_iter().filter_map(Value::as_object_mut).collect()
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
        // (That it couldn't be put back was said already, by the note above.)
        Some(Ok(true)) => log.push("putting a copy back had failed: the library is as it was again".to_owned()),
        Some(Ok(false)) => {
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
    if last != Some(this) {
        note_went_in(library, this);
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
    prune_since(library);
    (said, log)
}

/// Marks the copies made before `this` version went in: from now on it uses the library.
fn note_went_in(library: &Path, this: &str) {
    for copy in list(library).into_iter().filter(|copy| copy.record.why == Why::Update && copy.record.to == this) {
        let _ = std::fs::write(library.join(FOLDER).join(&copy.name).join(WENT_IN), "");
    }
}

/// Whether the copy for this update was made just before it went in (Update and Restart, or at
/// quit): the same versions, within the hour and not gone in with before, or with nothing changed
/// since.
fn copied_for(library: &Path, from: &str, to: &str, now: i64) -> bool {
    let newest = list(library).into_iter().find(|copy| copy.record.why == Why::Update);
    newest.is_some_and(|copy| {
        let r = &copy.record;
        r.from == from
            && r.to == to
            && (((0..60 * 60).contains(&(now - r.made))
                && !library.join(FOLDER).join(&copy.name).join(WENT_IN).exists())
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
