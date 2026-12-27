//! Settings files read whole or kept aside, and files written whole.
//!
//! - **A settings file that is there but can't be read** (cut short by a power cut, filled with
//!   zeros, not text, damaged, or made by a newer SoftPresenter) is kept beside itself, as
//!   `screens (could not be read).json` (then `screens (could not be read 2).json`, and so on,
//!   never over a copy kept before), and the app starts from the usual settings. So what was in
//!   it is never saved over. The operator is told once, in the notices ([`tell`]), and the log
//!   says why. A file that isn't there is the usual settings, and nothing is said.
//! - **A file is written whole** ([`replace`]): under a name of its own beside it, flushed to the
//!   disk, then renamed into place (on Windows by a rename written through to the disk,
//!   `sp_winapi::move_written_through`), and its folder flushed after (on a Mac and Linux:
//!   Windows can't open a folder to flush it), so a power cut leaves the old file or the new one,
//!   never an empty or half-written one. A save that fails takes its half-written file away.
//!
//! A file whose bytes the app never got is left where it is: nothing says that it is damaged, and the
//! next start may read it. One the app isn't allowed to open (macOS kept it out of Documents) is only
//! in the log at the start: what keeps the app out is
//! said once elsewhere (`library_folder.rs`), not once for each settings file. One that can't be
//! opened or read for another reason (another program has it open, a disk that fails for a moment), or
//! a damaged one that can't be moved,
//! is told, saying the old file couldn't be kept. Either way **no save goes over it for the rest
//! of the run** ([`refuses`]), even once the app could write there (the operator lets it into
//! Documents, the other program lets the file go): what is in it may be the church's real
//! settings, and the app is running on the usual ones. The first save refused of a file not told
//! at the start says so ([`refusal`]); starting the app again reads the file.
//!
//! - **A settings file, list or bin that something else saved since the app read or last wrote it**
//!   (another computer with the library in a synced or shared folder, a person, a script) is kept
//!   beside itself before the app's own goes over it ([`keep_changed_elsewhere`]), as
//!   `services (changed elsewhere 2026-12-23 23.20.05).json`, the newest [`CHANGED_KEPT`] of each
//!   file. The notices say where, once a run for each file. Nothing is asked or put together, and
//!   nothing stops the save. A file only touched, or copied again as it was, is left at that.
//!
//! These files are small, but flushing one waits for the disk: on an Apple silicon Mac about
//! 5.4 ms a file, 10.8 ms with its folder. So none is written on the window's thread or the
//! screens': every one goes to the library's writer (`writer.rs`), which flushes a folder once
//! after a run of files into it, and the small settings files are paced (`writer::Paced`), so a
//! slider dragged doesn't write one at every step. The outputs', the sources', the mixer's and
//! AirPlay's each have a thread of their own (`gear::here::Saver`), and say a save that fails as
//! the library's writer does ([`trying_again`], [`saved_now`]). The ATEM's is saved at once, as it
//! is changed ([`save_now`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::i18n::{t, tf};
use crate::outside::{self, Stamp};

/// The most read of one of the app's own files (a settings file, a list, the media bin, a theme). A file
/// over it is told of, stays as it is, and isn't saved over ([`leave_unread`]).
///
/// At least ten times the largest honest one, as nothing limits what the app writes: a list grown past
/// it would save well all day, and no start after that would read it or let it be changed. Worked out
/// from the fields each keeps, with Russian names and long paths (24 Dec 2026): the playlists of three
/// services a week for 20 years 23 MB, 10,000 media bin items each in three playlists 14 MB, 500 props
/// 5 MB, 10,000 audio tracks 3 MB, one large theme 2 MB.
pub const LARGEST_OWN: u64 = 512 * 1024 * 1024;

/// The most read of a song file of the library, by whatever reads them (the start, Reload, the look for
/// changes made outside, the tidy, the ids), and the most written of one (`writer`): one saved all day
/// opens at the next start. A song is a few kilobytes, a presentation of tables some 2 kB a cell.
/// SoftPresenter's own song files are taken from outside the library up to it too; what comes from other
/// programs has smaller limits of its own.
pub const LARGEST_SONG: u64 = 64 * 1024 * 1024;

/// [`LARGEST_SONG`]. Testing aid: SOFTPRESENTER_LARGEST_SONG=<bytes> takes it to be this instead.
pub fn largest_song() -> u64 {
    crate::testing_aids::var("SOFTPRESENTER_LARGEST_SONG").and_then(|most| most.parse().ok()).unwrap_or(LARGEST_SONG)
}

/// Whether a song (a presentation) isn't too large to be brought into the library. One of SoftPresenter's
/// `own` files may take as much as a library holds; what other programs made at most half of that, so that
/// what is changed in it afterwards has room.
pub fn may_come_in(song: &sp_model::Presentation, own: bool) -> bool {
    sp_model::library_json_fits(song, if own { largest_song() } else { largest_song() / 2 })
}

/// What is said of a file, or of a song in one, that may not ([`may_come_in`]).
pub fn too_large_to_come_in(name: &str) -> String {
    tf(
        "notices.import.too_large_to_keep",
        "{name} was not imported: it holds too much for one presentation. Split it into smaller files and import those.",
        &[("name", name)],
    )
}

/// Bytes as whole megabytes, for a notice's number.
fn megabytes(bytes: u64) -> String {
    crate::i18n::count(bytes.div_ceil(1024 * 1024))
}

/// A file's bytes, `most` at the most, however long it says it is: a larger one isn't read, and the
/// error (`FileTooLarge`) says so in the language set. What is no file (a pipe, a device), which may
/// never end, isn't opened.
pub fn read_most(path: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let too_large = || {
        let said =
            tf("notices.reason.too_large", "the file is too large: more than {n} MB", &[("n", &megabytes(most))]);
        std::io::Error::new(std::io::ErrorKind::FileTooLarge, said)
    };
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    if meta.is_file() && meta.len() > most {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    // (It may grow while it is read.)
    std::fs::File::open(path)?.take(most.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most { Err(too_large()) } else { Ok(bytes) }
}

/// The same of a file of text.
pub fn read_text_most(path: &Path, most: u64) -> std::io::Result<String> {
    String::from_utf8(read_most(path, most)?).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Which settings file it is, which says what the operator is told when it can't be read or
/// saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Screens,
    Settings,
    MediaList,
    Audio,
    Macros,
    Timers,
    LiveValues,
    Playlists,
    Libraries,
    Messages,
    Props,
    StageLayouts,
    BiblePage,
    BibleHistory,
    Mixer,
    Atem,
    Sources,
    Outputs,
}

impl What {
    /// What is in the file, as the start of what the window says of it.
    fn named(self) -> &'static str {
        match self {
            What::Screens => t("notices.changed_elsewhere.what.screens", "The screens"),
            What::Settings => t("notices.changed_elsewhere.what.settings", "The settings"),
            What::MediaList => t("notices.changed_elsewhere.what.media", "The media list"),
            What::Audio => t("notices.changed_elsewhere.what.audio", "The audio list"),
            What::Macros => t("notices.changed_elsewhere.what.macros", "The macros"),
            What::Timers => t("notices.changed_elsewhere.what.timers", "The timers"),
            What::LiveValues => t("notices.changed_elsewhere.what.live_values", "The live values"),
            What::Playlists => t("notices.changed_elsewhere.what.playlists", "The playlists"),
            What::Libraries => t("notices.changed_elsewhere.what.libraries", "The libraries"),
            What::Messages => t("notices.changed_elsewhere.what.messages", "The messages"),
            What::Props => t("notices.changed_elsewhere.what.props", "The props"),
            What::StageLayouts => t("notices.changed_elsewhere.what.stage_layouts", "The stage layouts"),
            What::BiblePage => t("notices.changed_elsewhere.what.bible_page", "The Bible page's settings"),
            What::BibleHistory => t("notices.changed_elsewhere.what.bible_history", "The Bible history"),
            What::Mixer => t("notices.changed_elsewhere.what.mixer", "The mixer's settings"),
            What::Atem => t("notices.changed_elsewhere.what.atem", "The ATEM's settings"),
            What::Sources => t("notices.changed_elsewhere.what.sources", "The live values' sources"),
            What::Outputs => t("notices.changed_elsewhere.what.outputs", "The outputs"),
        }
    }

    /// What the window says when the file couldn't be written: a plain sentence with the
    /// system's reason.
    pub fn not_saved(self, error: &std::io::Error) -> String {
        let error = crate::notices::write_problem(error);
        let error = [("error", error.as_str())];
        match self {
            What::Screens => tf("screens.not_saved", "Could not save the screens: {error}", &error),
            What::Settings => tf("notices.save.settings", "Could not save the settings: {error}", &error),
            What::MediaList => tf("media.not_saved", "Could not save the media list: {error}", &error),
            What::Audio => tf("tools.audio.not_saved", "Could not save the audio list: {error}", &error),
            What::Macros => tf("tools.macros.not_saved", "Could not save the macros: {error}", &error),
            What::LiveValues => tf("live_values.not_saved", "Could not save the live values: {error}", &error),
            What::Timers => tf("tools.timers.not_saved", "Could not save the timers: {error}", &error),
            What::Playlists => tf("notices.save.services", "Could not save the playlists: {error}", &error),
            What::Libraries => tf("notices.save.libraries", "Could not save the libraries: {error}", &error),
            What::Messages => tf("tools.messages.not_saved", "Could not save the messages: {error}", &error),
            What::Props => tf("tools.props.not_saved", "Could not save the props: {error}", &error),
            What::StageLayouts => tf("tools.stage.not_saved", "Could not save the stage layouts: {error}", &error),
            What::BiblePage => {
                tf("notices.save.bible_page", "Could not save the Bible page's settings: {error}", &error)
            }
            What::BibleHistory => tf("notices.save.bible_history", "Could not save the Bible history: {error}", &error),
            What::Mixer => tf("notices.save.mixer", "Could not save the mixer's settings: {error}", &error),
            What::Atem => tf("notices.save.atem", "Could not save the ATEM's settings: {error}", &error),
            What::Sources => tf("notices.save.sources", "Could not save the live values' sources: {error}", &error),
            What::Outputs => tf("notices.save.outputs", "Could not save the outputs: {error}", &error),
        }
    }
}

/// A settings file that was there but couldn't be read, and where it was kept.
#[derive(Debug, PartialEq)]
pub struct Unread {
    pub what: What,
    /// The copy kept, or why none could be kept (a plain sentence).
    pub kept: Result<PathBuf, String>,
    /// The file, still where it was, and the most that is read of one, when it is over that.
    pub too_large: Option<(PathBuf, u64)>,
}

impl Unread {
    /// What the operator is told, in the language set.
    pub fn told(&self) -> String {
        let first = match self.what {
            What::Screens => t(
                "notices.unread.screens",
                "SoftPresenter couldn't read its screen settings, so it started with new ones.",
            ),
            What::Settings => t(
                "notices.unread.settings",
                "SoftPresenter couldn't read its settings, so it started with the usual ones.",
            ),
            What::MediaList => t(
                "notices.unread.media",
                "SoftPresenter couldn't read its media bin and media playlists, so they start empty.",
            ),
            What::Audio => {
                t("notices.unread.audio", "SoftPresenter couldn't read its audio playlists, so they start empty.")
            }
            What::Macros => {
                t("notices.unread.macros", "SoftPresenter couldn't read its macros, so it started with none.")
            }
            What::LiveValues => {
                t("live_values.unread", "SoftPresenter couldn't read its live values, so it started with none.")
            }
            What::Timers => {
                t("notices.unread.timers", "SoftPresenter couldn't read its timers, so it started with none.")
            }
            What::Playlists => t(
                "notices.unread.playlists",
                "SoftPresenter couldn't read its playlists, so it started with an empty one.",
            ),
            What::Libraries => {
                t("notices.unread.libraries", "SoftPresenter couldn't read its libraries, so it started with none.")
            }
            What::Messages => {
                t("notices.unread.messages", "SoftPresenter couldn't read its messages, so it started with none.")
            }
            What::Props => t("notices.unread.props", "SoftPresenter couldn't read its props, so it started with none."),
            What::StageLayouts => t(
                "notices.unread.stage_layouts",
                "SoftPresenter couldn't read its stage layouts, so it started with the usual ones.",
            ),
            What::BiblePage => t(
                "notices.unread.bible_page",
                "SoftPresenter couldn't read how the Bible page was set up, so it opens as usual.",
            ),
            What::BibleHistory => t(
                "notices.unread.bible_history",
                "SoftPresenter couldn't read the Bible passages looked up before, so the history starts empty.",
            ),
            What::Mixer => t(
                "notices.unread.mixer",
                "SoftPresenter couldn't read its mixer settings, so no mixer is set up and nothing is sent to it.",
            ),
            What::Atem => t(
                "notices.unread.atem",
                "SoftPresenter couldn't read its ATEM settings, so no ATEM is set up and nothing is sent to it.",
            ),
            What::Sources => t(
                "notices.unread.sources",
                "SoftPresenter couldn't read the sources of its live values, so it started with none.",
            ),
            What::Outputs => t(
                "notices.unread.outputs",
                "SoftPresenter couldn't read where it sends what is on screen, so it started with no outputs.",
            ),
        };
        let shown = |file: &Path| crate::applog::plain_paths(&file.display().to_string()).into_owned();
        // Starting again alone reads it no better. Renamed there, not moved out: the tidy takes what a
        // list of the library's names for unused once the list is gone (`sweep.rs`).
        if let Some((file, most)) = &self.too_large {
            let then = tf(
                "notices.unread.too_large",
                "The file {file} is too large (more than {n} MB). It stays as it is, and changes you make here aren't saved. Rename it in the same folder, keeping .json at its end, then start SoftPresenter again.",
                &[("file", &shown(file)), ("n", &megabytes(*most))],
            );
            return format!("{first} {then}");
        }
        let then = match &self.kept {
            Ok(kept) => tf("notices.unread.kept", "The old file is kept as {file}.", &[("file", &shown(kept))]),
            Err(error) => tf(
                "notices.unread.not_kept",
                "The old file could not be kept ({error}), so SoftPresenter won't save over that file until you start SoftPresenter again.",
                &[("error", error)],
            ),
        };
        format!("{first} {then}")
    }
}

/// A settings file's save, for the library's writer to write (`writer`), paced
/// (`writer::Paced`): over whatever is there, its folder made if it isn't.
pub fn settings_save(path: PathBuf, what: What, bytes: Vec<u8>) -> crate::writer::Save {
    let mut save =
        crate::writer::Save::new(path, crate::writer::Kind::Settings(what), crate::writer::Guard::Any, || bytes);
    save.make_folder = true;
    save
}

/// Tells the operator of each settings file kept aside: trouble in the notices, once each (and
/// so in the log too).
pub fn tell(notices: &mut crate::notices::Notices, unread: impl IntoIterator<Item = Unread>) {
    for unread in unread {
        notices.trouble(unread.told());
    }
}

/// Reads a settings file whole: `Ok(None)` when there is none. One that isn't text, or that `parse`
/// refuses (with a reason, for the log), is kept aside and comes back as the [`Unread`] to tell the
/// operator. One whose bytes can't be had stays where it is, and comes back as that too, but for one the
/// app isn't allowed to open: `Ok(None)`, said only in the log (see the module's notes). One that is
/// there and neither read nor kept aside is never saved over this run ([`refuses`]).
pub fn read<T>(path: &Path, what: What, parse: impl FnOnce(&str) -> Result<T, String>) -> Result<Option<T>, Unread> {
    read_within(path, what, LARGEST_OWN, parse)
}

fn read_within<T>(
    path: &Path,
    what: What,
    most: u64,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<Option<T>, Unread> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
    // From before it is read: a file changed meanwhile isn't taken for the one read.
    let stamp = outside::stamp(path);
    let bytes = match read_most(path, most) {
        Ok(bytes) => {
            note_seen(path, stamp.map(|stamp| stamp.holding(&bytes)));
            bytes
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            note_seen(path, None);
            return Ok(None);
        }
        Err(e) => {
            let refused = e.kind() == std::io::ErrorKind::PermissionDenied;
            let why = format!("{name} could not be read ({e}).");
            // A folder of that name is no settings file, and would be in every save's way.
            let kept = if std::fs::metadata(path).is_ok_and(|there| there.is_dir()) {
                set_aside(path, None, &why)
            } else {
                crate::applog::problem("settings", &format!("{why} It stays as it is, and isn't saved over."));
                Err(crate::notices::write_problem(&e))
            };
            return match kept {
                Err(_) if refused => {
                    leave_unread(path, false);
                    Ok(None)
                }
                kept => {
                    if kept.is_err() {
                        leave_unread(path, true);
                    }
                    let too_large = e.kind() == std::io::ErrorKind::FileTooLarge;
                    Err(Unread { what, kept, too_large: too_large.then(|| (path.to_path_buf(), most)) })
                }
            };
        }
    };
    let parsed = match std::str::from_utf8(&bytes) {
        Ok(text) => parse(text),
        Err(e) => Err(format!("it is not text (byte {} is not UTF-8)", e.valid_up_to() + 1)),
    };
    parsed.map(Some).map_err(|why| {
        let kept = set_aside(path, Some(&bytes), &format!("{name}: {}.", why.trim_end_matches('.')));
        if kept.is_err() {
            leave_unread(path, true);
        }
        Unread { what, kept, too_large: None }
    })
}

/// A settings file this run found there but could neither read nor keep aside.
struct NotRead {
    path: PathBuf,
    /// Whether the operator has been told no save goes over it (at the start, or at the first
    /// save refused).
    told: bool,
}

/// The settings files this run found there but could neither read nor keep aside, for the whole
/// run: one process, one library, one run (the one-copy lock keeps other copies out).
static NOT_READ: Mutex<Vec<NotRead>> = Mutex::new(Vec::new());

fn not_read() -> std::sync::MutexGuard<'static, Vec<NotRead>> {
    NOT_READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Notes a file there at the start that was neither read nor kept aside (a settings file, or a
/// theme's), so no save goes over it this run; `told` when the start's notice says so already.
pub fn leave_unread(path: &Path, told: bool) {
    crate::applog::problem(
        "settings",
        &format!("{} is not saved over until SoftPresenter starts again.", path.display()),
    );
    let mut left = not_read();
    if !left.iter().any(|left| left.path == path) {
        left.push(NotRead { path: path.to_path_buf(), told });
    }
}

/// Whether a save of `path` is refused this run: the file was there at the start and could be
/// neither read nor kept aside, so what is in it may be the church's real settings. The library's
/// writer asks before every save (`writer`).
pub fn refuses(path: &Path) -> bool {
    not_read().iter().any(|left| left.path == path)
}

/// A file the start couldn't read has been read since (it was put right outside the app): it may
/// be saved over again.
pub fn read_since(path: &Path) {
    not_read().retain(|left| left.path != path);
}

/// Why a save of `path` was refused, for the end of a notice ("Could not save the screens: …"),
/// the first time only, and never when the start's notice said so already (`None` then; the log
/// has each).
pub fn refusal(path: &Path) -> Option<String> {
    let mut left = not_read();
    let left = left.iter_mut().find(|left| left.path == path && !left.told)?;
    left.told = true;
    Some(not_read_reason().to_owned())
}

fn not_read_reason() -> &'static str {
    t(
        "notices.reason.not_read",
        "the file couldn't be read when SoftPresenter started, so it won't be saved over until SoftPresenter is started again",
    )
}

/// How the app last read or wrote a settings file, list or bin (with what it held; `None`: there
/// was none), and what the operator has been told this run of something else changing it: that its
/// version was kept (`Some(true)`), or couldn't be.
struct Seen {
    stamp: Option<Stamp>,
    told: Option<bool>,
}

/// The files [`keep_changed_elsewhere`] looks after, for the whole run (as [`NOT_READ`] is).
static SEEN: Mutex<BTreeMap<PathBuf, Seen>> = Mutex::new(BTreeMap::new());

fn seen() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, Seen>> {
    SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Notes how a file is, as the app has just read or written it.
fn note_seen(path: &Path, stamp: Option<Stamp>) {
    seen().entry(path.to_path_buf()).or_insert(Seen { stamp: None, told: None }).stamp = stamp;
}

/// Notes the `bytes` the app has just written at `path`, found there as `stamp`.
pub fn note_written(path: &Path, stamp: Option<Stamp>, bytes: &[u8]) {
    note_seen(path, stamp.map(|stamp| stamp.holding(bytes)));
}

/// How many copies of one file changed elsewhere are kept whatever their age: the newest. An older
/// one goes once it is past [`CHANGED_DAYS`] too: two computers saving in turn make a copy at each
/// turn, and one of them may be all there is of what somebody made there.
pub const CHANGED_KEPT: usize = 5;

/// How many days a copy past those is kept, by the date in its name.
const CHANGED_DAYS: i64 = 30;

/// How many are kept at most, so they never fill the folder: past that the oldest go, however new.
const CHANGED_MOST: usize = 50;

/// What such a copy's name has after the file's own, before the date and time.
pub const CHANGED_ELSEWHERE: &str = " (changed elsewhere ";

/// The date and time in its name, which sort as text.
const CHANGED_WHEN: &str = "%Y-%m-%d %H.%M.%S";

/// Before the app's own (`ours`) goes over a settings file, list or bin: one that isn't as the app
/// last read or wrote it is copied beside itself, and the notices say so ([`take_unsaid`]), once a
/// run for each file; the log has each. Nothing here stops the save: a copy that can't be made is
/// said. Called on the thread that writes the file.
///
/// A file whose date changed but not what it holds (a sync program touched it) is left at that, and
/// so is one that holds what the app is about to write. One this run never read isn't known.
///
/// A file over the limit is copied without being held in memory, and always taken as changed.
pub fn keep_changed_elsewhere(path: &Path, what: What, ours: &[u8]) {
    keep_changed_within(path, what, ours, LARGEST_OWN);
}

fn keep_changed_within(path: &Path, what: What, ours: &[u8], most: u64) {
    let now = outside::stamp(path);
    let last = match seen().get(path) {
        Some(seen) => seen.stamp,
        None => return,
    };
    // Gone, or as it was by its date and size.
    if now.is_none() || outside::same(now, last) {
        return;
    }
    let (theirs, copied) = match read_most(path, most) {
        Ok(theirs) if theirs == ours || last.is_some_and(|last| last.held(&theirs)) => {
            note_seen(path, now.map(|now| now.holding(&theirs)));
            return;
        }
        Ok(theirs) => {
            let copied = keep_beside(path, |kept| write_new_private(kept, &theirs));
            (Some(theirs), copied)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        // (Many network drives and exFAT disks can't give a file a second name, as below.)
        Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
            (None, keep_beside(path, |kept| copy_new_private(path, kept)))
        }
        Err(e) => (None, Err(e)),
    };
    // With no room for a copy, or a file that can't be read, the file itself is given the copy's name
    // as well, which takes no room: the save then puts the app's own at `path` as a new file. (Not
    // renamed: should the save fail, the file is still there.)
    let kept = copied.or_else(|error| keep_beside(path, |kept| std::fs::hard_link(path, kept)).map_err(|_| error));
    if kept.is_ok() {
        // Noted, so a save that fails and is tried again doesn't keep it twice.
        note_seen(path, now.map(|now| theirs.as_deref().map_or(now, |theirs| now.holding(theirs))));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let said = match &kept {
        Ok(kept) => {
            crate::applog::event(
                "saving",
                &format!("{name} was changed outside the app: kept as {}, and saved over", kept.display()),
            );
            tf(
                "notices.changed_elsewhere.kept",
                "{what}: another computer or program changed this while SoftPresenter was running. SoftPresenter keeps its own version; the other one is kept as {file}.",
                &[("what", what.named()), ("file", &crate::applog::plain_paths(&kept.display().to_string()))],
            )
        }
        Err(error) => {
            crate::applog::problem(
                "saving",
                &format!("{name} was changed outside the app and is saved over; it couldn't be kept: {error}"),
            );
            tf(
                "notices.changed_elsewhere.not_kept",
                "{what}: another computer or program changed this while SoftPresenter was running. SoftPresenter keeps its own version; the other one couldn't be kept: {error}",
                &[("what", what.named()), ("error", &crate::notices::write_problem(error))],
            )
        }
    };
    let news = seen().get_mut(path).is_some_and(|seen| {
        let news = seen.told.is_none() || (seen.told == Some(false) && kept.is_ok());
        if news {
            seen.told = Some(kept.is_ok());
        }
        news
    });
    if news {
        say(said);
    }
}

/// Has `put` keep the file at `path` beside it, under its name with the date and time, never over a
/// file there, and lets old copies go. Where it went.
fn keep_beside(path: &Path, put: impl Fn(&Path) -> std::io::Result<()>) -> std::io::Result<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let when = crate::when::now().strftime(CHANGED_WHEN);
    let kept = (1..=KEPT_MOST).find_map(|n| {
        let more = if n == 1 { String::new() } else { format!(" {n}") };
        let kept = path.with_file_name(format!("{stem}{CHANGED_ELSEWHERE}{when}{more}).{ending}"));
        match put(&kept) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
            put => Some(put.map(|()| kept)),
        }
    });
    let kept = kept.unwrap_or_else(|| Err(std::io::Error::other("no free name")))?;
    let_old_copies_go(path, &kept);
    Ok(kept)
}

/// Deletes the copies of `path` changed elsewhere that are past [`CHANGED_KEPT`] and older than
/// [`CHANGED_DAYS`], and any past [`CHANGED_MOST`]; never the one just `kept`.
fn let_old_copies_go(path: &Path, kept: &Path) {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let (before, after) = (format!("{stem}{CHANGED_ELSEWHERE}"), format!(").{ending}"));
    // By the date and time in their names, the newest last.
    let mut copies: Vec<(String, PathBuf)> = std::fs::read_dir(path.parent().unwrap_or(Path::new(".")))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let when = name.strip_prefix(&before)?.strip_suffix(&after)?.to_owned();
            Some((when, entry.path()))
        })
        .collect();
    copies.sort();
    let old = crate::when::local_at(crate::when::unix_now() - CHANGED_DAYS * 24 * 60 * 60)
        .map_or_else(String::new, |at| at.strftime(CHANGED_WHEN).to_string());
    let past = copies.len().saturating_sub(CHANGED_KEPT);
    let too_many = copies.len().saturating_sub(CHANGED_MOST);
    for (at, (when, copy)) in copies.iter().take(past).enumerate() {
        if copy.as_path() == kept || (at >= too_many && *when >= old) {
            continue;
        }
        if let Err(e) = std::fs::remove_file(copy) {
            crate::applog::problem("saving", &format!("{} couldn't be let go: {e}", copy.display()));
        }
    }
}

/// What the operator is still to be told of files saved outside the window's thread: a save refused
/// ([`save_refused`]) or that failed (`gear::here`), and a file changed elsewhere
/// ([`keep_changed_elsewhere`]), each an error; and one saved after all.
static UNSAID: Mutex<Vec<Result<String, String>>> = Mutex::new(Vec::new());

fn unsaid() -> std::sync::MutexGuard<'static, Vec<Result<String, String>>> {
    UNSAID.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// For the settings files the library's writer doesn't save (the mixer's, the ATEM's, the
/// sources' and the outputs'): why a save of `path` is refused this run ([`refuses`]), a sentence;
/// `None` when it isn't. The first one refused of a file not told at the start is kept for the
/// notices ([`take_unsaid`]).
pub fn save_refused(path: &Path, what: What) -> Option<String> {
    if !refuses(path) {
        return None;
    }
    if let Some(reason) = refusal(path) {
        say(what.not_saved(&std::io::Error::other(reason)));
    }
    Some(what.not_saved(&std::io::Error::other(not_read_reason())))
}

/// Keeps a problem to tell the operator until the window's thread takes it ([`take_unsaid`]).
pub fn say(problem: String) {
    unsaid().push(Err(problem));
}

/// The same for what is saved after all, once that it wasn't was said.
pub fn say_saved(said: String) {
    unsaid().push(Ok(said));
}

/// Takes back a problem not told yet; false when it was.
pub fn unsay(problem: &str) -> bool {
    let mut unsaid = unsaid();
    let at = unsaid.iter().position(|said| said.as_ref().is_err_and(|said| said == problem));
    at.map(|at| unsaid.remove(at)).is_some()
}

/// What was kept for the notices, once.
pub fn take_unsaid() -> Vec<Result<String, String>> {
    std::mem::take(&mut *unsaid())
}

/// Where this computer keeps what the last saves of a quit had to tell, for the next start: with its
/// own files, never in the library, which other computers may use.
fn untold_file() -> Option<PathBuf> {
    crate::applog::learned_decoding_file().map(|file| file.with_file_name("not-told.json"))
}

/// The app has quit, its last saves done: what they had to tell, with no window left to say it, is
/// kept for the next start ([`untold`]).
pub fn keep_untold() {
    if let Some(file) = untold_file() {
        keep_untold_in(&file, take_unsaid().into_iter().filter_map(Result::err).collect());
    }
}

/// What the last run couldn't tell any more, once.
pub fn untold() -> Vec<String> {
    untold_file().map(|file| take_untold(&file)).unwrap_or_default()
}

/// Adds `said` to what `file` has already (a quit may save more than once).
fn keep_untold_in(file: &Path, said: Vec<String>) {
    if said.is_empty() {
        return;
    }
    let mut all = read_untold(file);
    all.extend(said);
    let folder = file.parent().map_or(Ok(()), std::fs::create_dir_all);
    let bytes = serde_json::to_vec_pretty(&all).unwrap_or_default();
    if let Err(e) = folder.and_then(|()| replace_note(file, &bytes)) {
        crate::applog::problem("saving", &format!("what the next start should say couldn't be kept: {e}"));
    }
}

fn read_untold(file: &Path) -> Vec<String> {
    std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn take_untold(file: &Path) -> Vec<String> {
    let said = read_untold(file);
    let _ = std::fs::remove_file(file);
    said
}

/// Saves a small settings file whole, at once: for the ATEM's, saved only when somebody changes
/// one, who is answered with the error. Never over a file the start could neither read nor keep
/// aside. The error is a sentence.
pub fn save_now(path: &Path, what: What, bytes: &[u8]) -> Result<(), String> {
    if let Some(refused) = save_refused(path, what) {
        return Err(refused);
    }
    replace_in_folder(path, bytes).map_err(|error| what.not_saved(&error))
}

/// [`replace_note`], its folder made if it isn't there.
pub fn replace_in_folder(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    replace_note(path, bytes)
}

/// What the operator is told, once, of a save that failed (`problem`) and is tried again.
pub fn trying_again(problem: &str) -> String {
    let then = t(
        "notices.save.trying_again",
        "SoftPresenter tries again in a moment; if it still can't when it quits, it keeps the change in the library's Not saved folder.",
    );
    format!("{problem} {then}")
}

/// What the operator is told, once, of a song that has become too large to save ([`LARGEST_SONG`]).
pub fn song_too_large(name: &str) -> String {
    tf(
        "notices.save.song_too_large",
        "{name} is too large to save now, so your last changes to it aren't saved. Undo them, or delete some of its slides, so that it can be saved.",
        &[("name", name)],
    )
}

/// What the next start tells of such a song, after a quit kept the change in "Not saved". That copy is too
/// large to be opened, too.
pub fn song_too_large_at_quit(name: &str) -> String {
    tf(
        "notices.quit.song_too_large",
        "When SoftPresenter last closed, {name} was too large to save, so your last changes to it weren't saved. A copy with them is in the library's Not saved folder, but SoftPresenter can't open one that large.",
        &[("name", name)],
    )
}

/// What the operator is told once a save that failed is written.
pub fn saved_now(name: &str) -> String {
    tf("notices.save.saved_now", "{name} is saved now.", &[("name", name)])
}

/// [`read`], with the usual value when there is no file or it was kept aside.
pub fn read_or_default<T: Default>(
    path: &Path,
    what: What,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> (T, Option<Unread>) {
    match read(path, what, parse) {
        Ok(value) => (value.unwrap_or_default(), None),
        Err(unread) => (T::default(), Some(unread)),
    }
}

/// How many copies of one file are kept at most; past that, the next isn't.
const KEPT_MOST: u32 = 999;

/// Keeps a settings file the app can't read beside itself, under a name no file has yet
/// (`screens (could not be read).json`, then `screens (could not be read 2).json`…), so what the
/// app uses instead is never saved over it, and logs why (`why`, a sentence). The file is renamed;
/// where it can't be (Windows won't rename a file another program has open), the `bytes` read
/// from it are written there instead, to a file only its user may read (mode 600 on a Mac and on
/// Linux: a settings file can hold keys, as `sources.json`'s headers do). Returns the copy kept,
/// or why none could be.
pub fn set_aside(path: &Path, bytes: Option<&[u8]>, why: &str) -> Result<PathBuf, String> {
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let ending = path.extension().map_or_else(|| "json".to_owned(), |e| e.to_string_lossy().into_owned());
    let free = (1..=KEPT_MOST)
        .map(|n| {
            let more = if n == 1 { String::new() } else { format!(" {n}") };
            path.with_file_name(format!("{stem} (could not be read{more}).{ending}"))
        })
        // Looked at without following it: a link of that name is a file there too.
        .find(|candidate| std::fs::symlink_metadata(candidate).is_err());
    let Some(aside) = free else {
        crate::applog::problem(
            "settings",
            &format!("{why} It could not be kept: {KEPT_MOST} copies of it are kept already."),
        );
        let n = KEPT_MOST.to_string();
        return Err(tf("notices.reason.kept_most", "{n} copies of it are kept already", &[("n", &n)]));
    };
    let kept = std::fs::rename(path, &aside).or_else(|renaming| match bytes {
        Some(bytes) => write_new_private(&aside, bytes).map_err(|_| renaming),
        None => Err(renaming),
    });
    match kept {
        Ok(()) => {
            if let Some(folder) = path.parent() {
                flush_folder(folder);
            }
            crate::applog::problem("settings", &format!("{why} It was kept as {}.", aside.display()));
            Ok(aside)
        }
        Err(e) => {
            crate::applog::problem("settings", &format!("{why} It could not be kept: {e}"));
            Err(crate::notices::write_problem(&e))
        }
    }
}

/// Writes `bytes` to a new file at `path`, flushed to the disk, never over a file there (one that
/// came meanwhile). A copy that can't be finished is taken away.
pub fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_new_with(path, std::fs::OpenOptions::new(), |file| std::io::Write::write_all(file, bytes))
}

/// [`write_new`], to a file only its user may read (made so, never changed after).
pub fn write_new_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_new_with(path, for_its_user(), |file| std::io::Write::write_all(file, bytes))
}

/// The same with what is in the file `from`, copied in pieces, however large it is.
fn copy_new_private(from: &Path, path: &Path) -> std::io::Result<()> {
    let mut from = std::fs::File::open(from)?;
    write_new_with(path, for_its_user(), |file| std::io::copy(&mut from, file).map(|_| ()))
}

/// How a file only its user may read is made.
fn for_its_user() -> std::fs::OpenOptions {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix has a mode to set"))]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

fn write_new_with(
    path: &Path,
    mut options: std::fs::OpenOptions,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut file = options.write(true).create_new(true).open(path)?;
    let written = write(&mut file).and_then(|()| flush(&file));
    if written.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    written
}

/// Writes a small note whole: `bytes` go to a new file beside `path`, made new so that it is
/// never a file already there nor written through a link, flushed to the disk, then renamed over
/// `path`. A link at `path` is replaced, not followed. For the notes the app keeps in the data
/// folder now and then, not the library's files, which the writer saves.
pub fn replace_note(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.{}.part", std::process::id()));
    // One left by a copy that ended part of the way goes first (a link there is removed itself,
    // not what it points to); anything put there meanwhile makes `write_new` refuse.
    let _ = std::fs::remove_file(&temporary);
    write_new(&temporary, bytes)?;
    rename_into_place(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

/// Writes `bytes` into `temporary`, flushes it to the disk and renames it to `path`. The folder
/// is left for the caller to flush ([`flush_folder`]): the library's writer flushes it once after
/// a run of files into it. A failure takes `temporary` away.
pub fn replace(path: &Path, temporary: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let written = (|| {
        let mut file = std::fs::File::create(temporary)?;
        std::io::Write::write_all(&mut file, bytes)?;
        flush(&file)?;
        drop(file);
        rename_into_place(temporary, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(temporary);
    }
    written
}

/// Renames a file just written into place. On Windows the rename itself is written through to
/// the disk, as its folder can't be flushed; one it doesn't take (a path longer than Windows' old
/// limit) is renamed as before, and the log says so the first time, so a computer where it never
/// takes is seen.
pub fn rename_into_place(temporary: &Path, path: &Path) -> std::io::Result<()> {
    if !cfg!(windows) {
        return std::fs::rename(temporary, path);
    }
    sp_winapi::move_written_through(temporary, path).or_else(|error| {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        #[cfg(test)]
        FELL_BACK_HERE.with(|count| count.set(count.get() + 1));
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            crate::applog::problem(
                "saving",
                &format!(
                    "{} couldn't be renamed into place written through to the disk ({error}); renamed as before \
                     (said once a run)",
                    path.display()
                ),
            );
        }
        std::fs::rename(temporary, path)
    })
}

// How many renames on this thread the written-through rename didn't take: for the test that it
// is used.
#[cfg(test)]
thread_local! {
    static FELL_BACK_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Flushes a file's bytes to the disk (on a Mac, past the disk's own cache too). A disk that
/// can't be asked to (some network folders) has the file as it was written.
pub fn flush(file: &std::fs::File) -> std::io::Result<()> {
    match file.sync_all() {
        Err(e) if matches!(e.kind(), std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput) => Ok(()),
        flushed => flushed,
    }
}

/// Flushes a folder's list of files to the disk, so a file just renamed into it is there after a
/// power cut. Where the system can (a Mac, Linux); Windows can't open a folder as a file to flush
/// it. A disk that can't be asked to (some network folders) is left as it is.
pub fn flush_folder(folder: &Path) {
    #[cfg(unix)]
    {
        let _ = std::fs::File::open(folder).and_then(|folder| folder.sync_all());
    }
    #[cfg(not(unix))]
    let _ = folder;
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::notices::{Kind, Notices};

    #[test]
    fn a_file_over_the_limit_is_not_read() {
        let dir = TestDir::new("read-most");
        let path = dir.0.join("Long.txt");
        std::fs::write(&path, "12345").unwrap();
        assert_eq!(read_most(&path, 5).unwrap(), b"12345");
        let refused = read_text_most(&path, 4).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::FileTooLarge);
        assert_eq!(refused.to_string(), "the file is too large: more than 1 MB");
        assert_eq!(read_most(&dir.0.join("gone"), 4).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        assert!(read_most(&dir.0, 4).is_err(), "a folder");
        // A device that never ends.
        #[cfg(unix)]
        assert!(read_most(Path::new("/dev/zero"), 4).is_err());
    }

    /// A church's own file over the limit is told of, stays where and as it is, and no save goes over it.
    #[test]
    fn a_settings_file_over_the_limit_is_told_and_never_saved_over() {
        let dir = TestDir::new("own-too-large");
        let path = dir.0.join("media.json");
        std::fs::write(&path, "[1, 2, 3]").unwrap();
        let read = |most| read_within(&path, What::MediaList, most, |text| Ok(text.len()));
        assert_eq!(read(9), Ok(Some(9)));
        let unread = read(8).unwrap_err();
        let told = unread.told();
        let said = format!("The file {} is too large (more than 1 MB). It stays as it is", path.display());
        assert!(told.contains("media bin") && told.contains(&said), "{told}");
        assert!(
            told.ends_with("Rename it in the same folder, keeping .json at its end, then start SoftPresenter again.")
        );
        assert!(refuses(&path));
        let writer = crate::writer::Writer::start(|| {});
        writer.write(settings_save(path.clone(), What::MediaList, b"[]".to_vec()));
        writer.drain();
        assert!(matches!(writer.finished().as_slice(), [crate::writer::Done::NotRead { .. }]));
        assert_eq!(std::fs::read(&path).unwrap(), b"[1, 2, 3]", "as it was");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "and where it was");
        read_since(&path);
    }

    /// Writes a save as the library's writer does, and waits for it to be written.
    pub fn written(save: crate::writer::Save) {
        let writer = crate::writer::Writer::start(|| {});
        writer.write(save);
        writer.drain();
        let done = writer.finished();
        assert!(done.iter().all(|done| matches!(done, crate::writer::Done::Written { .. })), "{done:?}");
    }

    /// A folder of a test's own, removed after.
    pub struct TestDir(pub PathBuf);

    impl TestDir {
        pub fn new(name: &str) -> TestDir {
            static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir =
                crate::test_folder::folder().join(format!("softpresenter-whole-{}-{n}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TestDir(dir)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The ways a settings file is found damaged: cut short (a power cut part way through a
    /// save), empty or filled with zeros (a power cut before its blocks were written), and not
    /// UTF-8 (saved again as UTF-16 by a text editor).
    pub fn damaged(good: &[u8]) -> [(&'static str, Vec<u8>); 4] {
        let text = std::str::from_utf8(good).expect("a good file is text");
        let mut utf16 = vec![0xFF, 0xFE];
        utf16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        [
            ("cut short", good[..good.len() / 2].to_vec()),
            ("empty", Vec::new()),
            ("zeros", vec![0; good.len()]),
            ("UTF-16", utf16),
        ]
    }

    /// Checks one settings file's loader and saver: each damaged file is kept aside whole, as
    /// `<stem> (could not be read).json` beside it, a save afterwards never goes over the copy
    /// kept, and the operator is told where it is. `good` is a file the saver wrote, with
    /// something in it; `load` reads the file at a path and says what it couldn't read; `save`
    /// saves the usual settings there.
    pub fn check_loader(
        file: &str,
        what: What,
        good: &[u8],
        load: impl Fn(&Path) -> Option<Unread>,
        save: impl Fn(&Path),
    ) {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for (how, bytes) in damaged(good) {
                let dir = TestDir::new(file);
                let path = dir.0.join(file);
                // A good file reads, and says nothing.
                std::fs::write(&path, good).unwrap();
                assert!(load(&path).is_none(), "{file}: a good file reads");
                assert_eq!(std::fs::read(&path).unwrap(), good, "{file}: a good file is left as it is");
                // A damaged one is kept aside, whole.
                std::fs::write(&path, &bytes).unwrap();
                let unread = load(&path).unwrap_or_else(|| panic!("{file} {how}: not kept aside"));
                assert_eq!(unread.what, what, "{file} {how}");
                let stem = Path::new(file).file_stem().unwrap().to_string_lossy().into_owned();
                let kept = dir.0.join(format!("{stem} (could not be read).json"));
                assert_eq!(unread.kept.as_ref().ok(), Some(&kept), "{file} {how}: {:?}", unread.kept);
                assert_eq!(std::fs::read(&kept).unwrap(), bytes, "{file} {how}: the bytes are kept");
                // The usual settings are saved over the file, never over the copy kept.
                save(&path);
                assert_eq!(std::fs::read(&kept).unwrap(), bytes, "{file} {how}: the copy survives a save");
                assert!(load(&path).is_none(), "{file} {how}: what was saved reads");
                assert!(!dir.0.join(format!("{file}.part")).exists(), "{file} {how}: no half-written file is left");
                // The operator is told, once, where it is.
                let mut notices = Notices::default();
                tell(&mut notices, [unread]);
                let said: Vec<_> = notices.entries().collect();
                assert_eq!(said.len(), 1, "{file} {how}");
                assert_eq!(said[0].kind, Kind::Trouble, "{file} {how}");
                assert!(said[0].text.starts_with("SoftPresenter couldn't read "), "{}", said[0].text);
                assert!(
                    said[0].text.ends_with(&format!(" The old file is kept as {}.", kept.display())),
                    "{}",
                    said[0].text
                );
            }
        });
    }

    #[test]
    fn a_note_replaces_a_link_in_its_place_and_never_writes_through_it() {
        let dir = TestDir::new("note");
        let note = dir.0.join(".last-used-by");
        crate::whole_file::replace_note(&note, b"one\n").unwrap();
        crate::whole_file::replace_note(&note, b"two\n").unwrap();
        assert_eq!(std::fs::read(&note).unwrap(), b"two\n");
        #[cfg(unix)]
        {
            // A link put where the note goes (by another program) is replaced; what it points
            // to stays as it was.
            let elsewhere = dir.0.join("elsewhere.txt");
            std::fs::write(&elsewhere, b"not the app's").unwrap();
            std::fs::remove_file(&note).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &note).unwrap();
            crate::whole_file::replace_note(&note, b"three\n").unwrap();
            assert_eq!(std::fs::read(&elsewhere).unwrap(), b"not the app's");
            assert!(!std::fs::symlink_metadata(&note).unwrap().file_type().is_symlink());
            assert_eq!(std::fs::read(&note).unwrap(), b"three\n");
            // So is one put where the part-written file goes.
            let part = dir.0.join(format!("..last-used-by.{}.part", std::process::id()));
            std::os::unix::fs::symlink(&elsewhere, &part).unwrap();
            crate::whole_file::replace_note(&note, b"four\n").unwrap();
            assert_eq!(std::fs::read(&elsewhere).unwrap(), b"not the app's");
            assert_eq!(std::fs::read(&note).unwrap(), b"four\n");
        }
        let names: Vec<String> = std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|name| !name.ends_with(".part")), "no part-written file is left: {names:?}");
    }

    #[test]
    fn a_file_set_aside_takes_a_name_of_its_own_and_never_one_kept_before() {
        let dir = TestDir::new("aside");
        let path = dir.0.join("screens.json");
        for n in 1..=3 {
            std::fs::write(&path, format!("damaged {n}")).unwrap();
            let kept = set_aside(&path, None, "screens.json is damaged.").unwrap();
            let more = if n == 1 { String::new() } else { format!(" {n}") };
            assert_eq!(kept, dir.0.join(format!("screens (could not be read{more}).json")));
            assert!(!path.exists(), "the file is moved, not copied");
        }
        // Each copy kept before is as it was.
        for (n, name) in ["screens (could not be read).json", "screens (could not be read 2).json"].iter().enumerate() {
            assert_eq!(std::fs::read_to_string(dir.0.join(name)).unwrap(), format!("damaged {}", n + 1));
        }
        // A gap is filled first: only a name no file has is taken.
        std::fs::remove_file(dir.0.join("screens (could not be read 2).json")).unwrap();
        std::fs::write(&path, "damaged 4").unwrap();
        assert_eq!(set_aside(&path, None, "again.").unwrap(), dir.0.join("screens (could not be read 2).json"));
        assert_eq!(std::fs::read_to_string(dir.0.join("screens (could not be read 3).json")).unwrap(), "damaged 3");
        // Nothing to move: said, and nothing is made.
        assert!(set_aside(&path, None, "gone.").is_err());
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 3);
    }

    /// Where the file can't be moved, the copy written in its place may hold what it held (a
    /// source's keys): only its user may read it.
    #[cfg(unix)]
    #[test]
    fn a_copy_written_where_the_file_cant_be_moved_is_for_its_user_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("private-copy");
        // Nothing at the path to move: the bytes read from it are written instead.
        let path = dir.0.join("sources.json");
        let kept = set_aside(&path, Some(b"{\"key\": \"s3cret\"}"), "sources.json is damaged.").unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"{\"key\": \"s3cret\"}");
        assert_eq!(std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_copy_written_where_the_file_cant_be_moved_never_goes_over_another() {
        let dir = TestDir::new("copy");
        let kept = dir.0.join("screens (could not be read).json");
        write_new(&kept, b"first").unwrap();
        assert!(write_new(&kept, b"second").is_err());
        assert_eq!(std::fs::read(&kept).unwrap(), b"first");
    }

    #[test]
    fn a_file_that_cant_be_opened_is_kept_aside_too() {
        // A folder where the file should be: it can't be read as a file, so it is moved aside.
        let dir = TestDir::new("folder");
        let path = dir.0.join("screens.json");
        std::fs::create_dir_all(path.join("inside")).unwrap();
        let unread = read(&path, What::Screens, |_| -> Result<(), String> { panic!("nothing to parse") })
            .expect_err("kept aside");
        let kept = dir.0.join("screens (could not be read).json");
        assert_eq!(unread.kept.as_ref().ok(), Some(&kept));
        assert!(kept.join("inside").is_dir(), "moved whole");
        assert!(!path.exists());
    }

    /// A file whose bytes can't be had for a moment is no damaged one: it stays where it is, no save goes
    /// over it this run, and the next start reads it.
    #[cfg(unix)]
    #[test]
    fn a_file_whose_bytes_cant_be_had_stays_where_it_is() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("not-had");
        let path = dir.0.join("timers.json");
        std::fs::write(&path, "[]").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        // The system's administrator reads every file: nothing to check then.
        let shut = std::fs::read(&path).is_err();
        let unread = shut.then(|| read(&path, What::Timers, |_| -> Result<u32, String> { Ok(1) }));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let Some(unread) = unread else { return };
        assert!(!matches!(unread, Ok(Some(_))), "{unread:?}");
        assert!(refuses(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "nothing beside it");
    }

    /// The same for another reason than leave (here a link that leads round to itself, which nobody can
    /// open): the start tells it, and that no save goes over it, so the first save refused says no more.
    #[cfg(unix)]
    #[test]
    fn a_file_nobody_can_open_stays_where_it_is_and_the_start_tells_it() {
        let dir = TestDir::new("round");
        let path = dir.0.join("timers.json");
        std::os::unix::fs::symlink("timers.json", &path).unwrap();
        let error = std::fs::read(&path).expect_err("it leads nowhere");
        assert_ne!(error.kind(), std::io::ErrorKind::PermissionDenied);
        let unread = read(&path, What::Timers, |_| -> Result<u32, String> { Ok(1) }).expect_err("told");
        assert_eq!(unread.kept, Err(crate::notices::write_problem(&error)));
        assert!(refuses(&path));
        let done = saved(settings_save(path.clone(), What::Timers, b"[1]".to_vec()));
        assert!(refused_as_not_read(&done, What::Timers), "{done:?}");
        assert_eq!(std::fs::read_link(&path).unwrap(), Path::new("timers.json"), "as it was");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "nothing beside it");
        assert_eq!(refusal(&path), None, "the start's notice said so already");
    }

    /// A file the app isn't allowed to open that can't be moved either (its folder can't be
    /// changed) is left as it is, and not told: no save can go over it. One that can't be opened
    /// for another reason is told, saying it couldn't be kept.
    #[cfg(unix)]
    #[test]
    fn a_file_that_can_be_neither_opened_nor_moved_is_left_and_not_told() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("shut");
        let folder = dir.0.join("shut");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("timers.json");
        std::fs::write(&path, "[]").unwrap();
        // A folder where the macros should be can't be opened as a file either, but not for want
        // of leave.
        let other = folder.join("macros.json");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Run as the system's administrator, which every file lets in, there is nothing to check.
        let checked = std::fs::read(&path).is_err().then(|| {
            let timers = read(&path, What::Timers, |_| -> Result<u32, String> { Ok(1) });
            let saved = replace(&path, &folder.join("timers.json.part"), b"[1]");
            let other = read(&other, What::Macros, |_| -> Result<u32, String> { Ok(1) });
            (
                matches!(timers, Ok(None)),
                saved.is_err(),
                other.err().map(|unread| crate::i18n::with_language(crate::i18n::Language::English, || unread.told())),
            )
        });
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        if let Some((usual, not_saved, other)) = checked {
            assert!(usual, "the usual settings, said only in the log");
            assert!(not_saved, "and no save can go over it");
            assert_eq!(std::fs::read(&path).unwrap(), b"[]", "left as it was");
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "nothing else made there");
            let told = other.expect("the other is told");
            assert_eq!(
                told,
                "SoftPresenter couldn't read its macros, so it started with none. The old file could not be kept \
                 (SoftPresenter isn't allowed to write there), so SoftPresenter won't save over that file until \
                 you start SoftPresenter again."
            );
        }
    }

    /// Hands one save to a writer of its own and says what became of it.
    fn saved(save: crate::writer::Save) -> Vec<crate::writer::Done> {
        let writer = crate::writer::Writer::start(|| {});
        writer.write(save);
        writer.drain();
        writer.finished()
    }

    fn refused_as_not_read(done: &[crate::writer::Done], what: What) -> bool {
        matches!(done, [crate::writer::Done::NotRead { kind: crate::writer::Kind::Settings(w), .. }] if *w == what)
    }

    /// A damaged file that can't be kept aside (every name a copy could take is taken) is never
    /// saved over this run: the save is refused, the file is left as it was, and the start's
    /// notice says so, so the refusal adds none. Another file there is saved as usual.
    #[test]
    fn a_file_neither_read_nor_kept_aside_is_never_saved_over_this_run() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let dir = TestDir::new("not-kept");
            let path = dir.0.join("macros.json");
            for n in 1..=KEPT_MOST {
                let more = if n == 1 { String::new() } else { format!(" {n}") };
                std::fs::write(dir.0.join(format!("macros (could not be read{more}).json")), "older").unwrap();
            }
            let damaged = br#"[{"name":"Before the serv"#;
            std::fs::write(&path, damaged).unwrap();
            let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).map_err(|e| e.to_string());
            let unread = read(&path, What::Macros, parse).expect_err("not read");
            assert_eq!(unread.kept, Err("999 copies of it are kept already".to_owned()));
            assert_eq!(
                unread.told(),
                "SoftPresenter couldn't read its macros, so it started with none. The old file could not be kept \
                 (999 copies of it are kept already), so SoftPresenter won't save over that file until you start \
                 SoftPresenter again."
            );
            assert!(refuses(&path));
            let done = saved(settings_save(path.clone(), What::Macros, b"[]".to_vec()));
            assert!(refused_as_not_read(&done, What::Macros), "{done:?}");
            assert_eq!(std::fs::read(&path).unwrap(), damaged, "left as it was");
            assert!(!dir.0.join("macros.json.part").exists());
            assert_eq!(refusal(&path), None, "the start's notice said so already");
            let timers = dir.0.join("timers.json");
            assert!(!refuses(&timers));
            written(settings_save(timers.clone(), What::Timers, b"[]".to_vec()));
            assert_eq!(std::fs::read(&timers).unwrap(), b"[]");
        });
    }

    /// A file the app was kept out of at the start (macOS kept it out of Documents) is not
    /// saved over once it is let in while it runs: the start read none of it, so it runs on the
    /// usual settings, and the file may hold the church's real ones. The first save refused says
    /// so, once.
    #[cfg(unix)]
    #[test]
    fn a_file_the_app_was_kept_out_of_is_not_saved_over_once_it_is_let_in() {
        use std::os::unix::fs::PermissionsExt;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let dir = TestDir::new("let-in");
            let folder = dir.0.join("shut");
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("screens.json");
            std::fs::write(&path, "the church's screens").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
            // Run as the system's administrator, which every file lets in, there is nothing to
            // check.
            let shut = std::fs::read(&path).is_err();
            let read = shut.then(|| read(&path, What::Screens, |_| -> Result<u32, String> { Ok(1) }));
            // The operator lets the app in.
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            let Some(read) = read else { return };
            assert!(matches!(read, Ok(None)), "the usual settings, said only in the log");
            let done = saved(settings_save(path.clone(), What::Screens, b"{}".to_vec()));
            assert!(refused_as_not_read(&done, What::Screens), "{done:?}");
            assert_eq!(std::fs::read(&path).unwrap(), b"the church's screens", "never saved over");
            let said = refusal(&path).expect("said the first time");
            assert_eq!(
                crate::writer::Kind::Settings(What::Screens).problem(&path, &std::io::Error::other(said)),
                "Could not save the screens: the file couldn't be read when SoftPresenter started, so it won't be \
                 saved over until SoftPresenter is started again"
            );
            assert_eq!(refusal(&path), None, "once");
            assert!(refused_as_not_read(
                &saved(settings_save(path.clone(), What::Screens, b"{}".to_vec())),
                What::Screens
            ));
        });
    }

    /// The copies of `file` kept because something else changed it, the oldest first.
    fn changed_copies(folder: &Path, stem: &str) -> Vec<String> {
        let mut copies: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(&format!("{stem}{CHANGED_ELSEWHERE}")))
            .collect();
        copies.sort();
        copies
    }

    /// Takes what is kept for the notices and `ours` picks out: other tests keep theirs in the same
    /// list, and they stay in it.
    pub fn take_unsaid_of(ours: impl Fn(&str) -> bool) -> Vec<String> {
        let mut unsaid = unsaid();
        let (taken, others): (Vec<_>, Vec<_>) = std::mem::take(&mut *unsaid)
            .into_iter()
            .partition(|said| ours(said.as_ref().unwrap_or_else(|problem| problem)));
        *unsaid = others;
        taken.into_iter().map(|said| said.unwrap_or_else(|problem| problem)).collect()
    }

    /// Those that name something in `folder`.
    fn unsaid_of(folder: &Path) -> Vec<String> {
        let folder = folder.display().to_string();
        take_unsaid_of(|said| said.contains(&folder))
    }

    fn any(text: &str) -> Result<String, String> {
        Ok(text.to_owned())
    }

    /// The playlists another computer saved in a shared folder while the app ran are kept beside
    /// the app's own, which are saved as ever, and the operator is told once, with where.
    #[test]
    fn a_list_another_computer_saved_is_kept_before_the_apps_own_goes_over_it() {
        let dir = TestDir::new("elsewhere");
        let path = dir.0.join("services.json");
        std::fs::write(&path, "as the app read it").unwrap();
        assert!(read(&path, What::Playlists, any).unwrap().is_some());
        let save = |text: &str| {
            let bytes = text.as_bytes().to_vec();
            let mut save = settings_save(path.clone(), What::Playlists, bytes);
            save.kind = crate::writer::Kind::Playlists;
            written(save);
        };
        // The app's own saves, one after another, keep nothing.
        save("the app's first");
        save("the app's second");
        assert!(changed_copies(&dir.0, "services").is_empty());
        std::fs::write(&path, "Sunday, made on the office computer").unwrap();
        save("the app's third");
        assert_eq!(std::fs::read(&path).unwrap(), b"the app's third", "nothing stops the save");
        let copies = changed_copies(&dir.0, "services");
        assert_eq!(copies.len(), 1, "{copies:?}");
        let kept = dir.0.join(&copies[0]);
        assert_eq!(std::fs::read(&kept).unwrap(), b"Sunday, made on the office computer");
        let said = unsaid_of(&dir.0);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains(&copies[0]) && !said[0].contains("services.json"), "{said:?}");
        // Changed again: kept too, and not said again.
        std::fs::write(&path, "and changed there again, later").unwrap();
        save("the app's fourth");
        assert_eq!(changed_copies(&dir.0, "services").len(), 2);
        assert!(unsaid_of(&dir.0).is_empty(), "once a run");
        // One made where there was none.
        let other = dir.0.join("timers.json");
        assert!(read(&other, What::Timers, any).unwrap().is_none());
        std::fs::write(&other, "another computer's timers").unwrap();
        written(settings_save(other, What::Timers, b"[]".to_vec()));
        assert_eq!(changed_copies(&dir.0, "timers").len(), 1);
    }

    /// A sync program that touches a file, or copies it again as it was, changes nothing: nothing
    /// is kept or said. Nor when the file holds what the app is about to save.
    #[test]
    fn a_file_only_touched_keeps_no_copy_and_says_nothing() {
        let dir = TestDir::new("touched");
        let path = dir.0.join("media.json");
        std::fs::write(&path, "the bin").unwrap();
        assert!(read(&path, What::MediaList, any).unwrap().is_some());
        let touch = |days: u64| {
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60);
            file.set_modified(when).unwrap();
        };
        touch(3);
        written(settings_save(path.clone(), What::MediaList, b"the bin, changed".to_vec()));
        touch(2);
        written(settings_save(path.clone(), What::MediaList, b"the bin, changed twice".to_vec()));
        std::fs::write(&path, "the same on both computers").unwrap();
        written(settings_save(path.clone(), What::MediaList, b"the same on both computers".to_vec()));
        assert!(changed_copies(&dir.0, "media").is_empty());
        assert!(unsaid_of(&dir.0).is_empty());
    }

    /// Two computers that save one file in turn make a copy at each turn: today's all stay, however
    /// many, and those past the newest five go once they are a month old. No other file's go for them.
    #[test]
    fn a_copy_of_a_file_changed_elsewhere_goes_only_once_it_is_old() {
        let dir = TestDir::new("newest");
        let path = dir.0.join("preferences.json");
        let day = |days: i64| {
            let at = crate::when::local_at(crate::when::unix_now() - days * 24 * 60 * 60).unwrap();
            at.strftime("%Y-%m-%d").to_string()
        };
        let copy = |day: &str, n: u32| dir.0.join(format!("preferences (changed elsewhere {day} 00.00.0{n}).json"));
        let (today, old) = (day(0), day(60));
        for n in 1..=7 {
            std::fs::write(copy(&today, n), "today's").unwrap();
            std::fs::write(copy(&old, n), "two months old").unwrap();
        }
        let others = dir.0.join("media (changed elsewhere 2025-01-01 10.00.00).json");
        std::fs::write(&others, "another file's").unwrap();
        std::fs::write(&path, "{}").unwrap();
        assert!(read(&path, What::Settings, any).unwrap().is_some());
        std::fs::write(&path, "changed on the other computer").unwrap();
        written(settings_save(path.clone(), What::Settings, b"the app's".to_vec()));
        let copies = changed_copies(&dir.0, "preferences");
        assert!((1..=7).all(|n| copy(&today, n).is_file()), "{copies:?}");
        assert!((1..=7).all(|n| !copy(&old, n).exists()), "{copies:?}");
        assert_eq!(copies.len(), 8, "with the one just made: {copies:?}");
        assert!(others.is_file(), "another file's stay");
    }

    /// There is a most, so they never fill the folder; the one just made is never among those that go.
    #[test]
    fn the_copies_of_a_file_changed_elsewhere_have_a_most() {
        let dir = TestDir::new("most");
        let path = dir.0.join("timers.json");
        // The day once: asked for at each name, it changed part of the way at midnight.
        let when = crate::when::now().strftime("%Y-%m-%d").to_string();
        let copy = |n: usize| dir.0.join(format!("timers (changed elsewhere {when} 00.00.00 {n:03}).json"));
        (1..=CHANGED_MOST + 4).for_each(|n| std::fs::write(copy(n), "today's").unwrap());
        let_old_copies_go(&path, &copy(1));
        let left: Vec<usize> = (1..=CHANGED_MOST + 4).filter(|n| copy(*n).is_file()).collect();
        assert_eq!(left, std::iter::once(1).chain(5..=CHANGED_MOST + 4).collect::<Vec<_>>());
    }

    /// A file changed elsewhere that can't be copied (here it can't be read) is kept all the same, by
    /// giving it the copy's name, and the save goes on.
    #[cfg(unix)]
    #[test]
    fn a_file_changed_elsewhere_that_cant_be_copied_is_kept_itself() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("not-copied");
        let path = dir.0.join("macros.json");
        std::fs::write(&path, "[]").unwrap();
        assert!(read(&path, What::Macros, any).unwrap().is_some());
        std::fs::write(&path, "the other computer's macros").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        written(settings_save(path.clone(), What::Macros, b"the app's".to_vec()));
        assert_eq!(std::fs::read(&path).unwrap(), b"the app's");
        let copies = changed_copies(&dir.0, "macros");
        assert_eq!(copies.len(), 1, "{copies:?}");
        let kept = dir.0.join(&copies[0]);
        std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"the other computer's macros");
    }

    /// One over the limit is copied too, whole and as a file of its own: a disk that can't give a file
    /// a second name keeps it as well. Never over a copy there.
    #[test]
    fn a_file_changed_elsewhere_and_over_the_limit_is_copied_too() {
        let dir = TestDir::new("elsewhere-large");
        let path = dir.0.join("services.json");
        std::fs::write(&path, "as read").unwrap();
        assert!(read(&path, What::Playlists, any).unwrap().is_some());
        let theirs = "Sunday, made on the office computer, ".repeat(5_000);
        std::fs::write(&path, &theirs).unwrap();
        keep_changed_within(&path, What::Playlists, b"the app's", 8);
        // (Written into, not replaced: with a second name on it, the copy would change as well.)
        std::fs::write(&path, "the app's").unwrap();
        let copies = changed_copies(&dir.0, "services");
        assert_eq!(copies.len(), 1, "{copies:?}");
        let kept = dir.0.join(&copies[0]);
        assert!(std::fs::read_to_string(&kept).unwrap() == theirs, "whole, and a file of its own");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let said = unsaid_of(&dir.0);
        assert!(matches!(said.as_slice(), [said] if said.contains(&copies[0])), "{said:?}");
        let refused = copy_new_private(&path, &kept).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists);
        assert!(std::fs::read_to_string(&kept).unwrap() == theirs, "as it was");
        // One that can't be finished (here a folder, which can't be read) leaves nothing.
        let half = dir.0.join("half.json");
        assert!(copy_new_private(&dir.0, &half).is_err());
        assert!(!half.exists());
    }

    /// What the last saves of a quit had to tell is said at the next start, all of it, once.
    #[test]
    fn what_a_quit_couldnt_tell_is_told_at_the_next_start_once() {
        let dir = TestDir::new("untold");
        let file = dir.0.join("made/not-told.json");
        keep_untold_in(&file, Vec::new());
        assert!(!file.exists(), "nothing to tell, nothing kept");
        keep_untold_in(&file, vec!["The playlists: \u{2026}".to_owned()]);
        keep_untold_in(&file, vec!["The macros: \u{2026}".to_owned()]);
        assert_eq!(take_untold(&file), ["The playlists: \u{2026}", "The macros: \u{2026}"]);
        assert!(take_untold(&file).is_empty(), "once");
    }

    /// The files the library's writer doesn't save are left alone the same way: a mixer's or an
    /// ATEM's file the app was kept out of at the start keeps its names and address, and the first
    /// save refused is kept for the notices.
    #[cfg(unix)]
    #[test]
    fn the_studios_files_the_app_was_kept_out_of_are_not_saved_over() {
        use std::os::unix::fs::PermissionsExt;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let dir = TestDir::new("studio-shut");
            let folder = dir.0.join("shut");
            std::fs::create_dir_all(&folder).unwrap();
            let files = [What::Mixer, What::Atem].map(|what| (what, folder.join(format!("{what:?}.json"))));
            for (_, path) in &files {
                std::fs::write(path, r#"{"address": "192.168.1.20"}"#).unwrap();
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o000)).unwrap();
            }
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
            // The system's administrator is let in everywhere: nothing to check then.
            let shut = std::fs::read(&files[0].1).is_err();
            let mixer = shut.then(|| crate::mixer::store::load(Some(&files[0].1), None));
            let atem = shut.then(|| crate::atem::load(Some(&files[1].1), None));
            // The app is let in.
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            for (_, path) in &files {
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
            }
            let (Some((mixer, no_mixer_told)), Some((atem, no_atem_told))) = (mixer, atem) else { return };
            assert!(mixer.address.is_empty() && atem.address.is_empty());
            assert_eq!((no_mixer_told, no_atem_told), (None, None), "said only in the log so far");
            let saver = crate::mixer::store::saver(&files[0].1, None);
            saver.save_gear(&mixer, (false, false));
            saver.wait();
            let refused = [
                saver.saving().done().expect("done").expect_err("refused"),
                crate::atem::save(Some(&files[1].1), &atem, None).expect_err("refused"),
            ];
            let unsaid = take_unsaid_of(|said| refused.iter().any(|refused| refused == said));
            for ((what, path), said) in files.iter().zip(&refused) {
                assert_eq!(std::fs::read(path).unwrap(), br#"{"address": "192.168.1.20"}"#, "{what:?}: as it was");
                assert!(said.contains("won't be saved over until SoftPresenter is started again"), "{said}");
                assert!(unsaid.contains(said), "{what:?}: for the notices");
                assert!(save_refused(path, *what).is_some(), "{what:?}: for the rest of the run");
            }
        });
    }

    /// A file another program had open at the start (Windows won't read or rename it then) is
    /// told, in plain words, and not saved over once that program lets it go.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_held_at_the_start_is_not_saved_over_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let dir = TestDir::new("held");
            let path = dir.0.join("screens.json");
            std::fs::write(&path, "the church's screens").unwrap();
            // Opened sharing nothing, as some sync tools and virus scanners open a file.
            let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
            let unread = read(&path, What::Screens, |_| -> Result<u32, String> { Ok(1) }).expect_err("told");
            assert_eq!(unread.kept, Err("another program has the file open".to_owned()));
            assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "it stays, and nothing is beside it");
            drop(held);
            let done = saved(settings_save(path.clone(), What::Screens, b"{}".to_vec()));
            assert!(refused_as_not_read(&done, What::Screens), "{done:?}");
            assert_eq!(std::fs::read(&path).unwrap(), b"the church's screens", "never saved over");
            assert_eq!(refusal(&path), None, "the start's notice said so already");
        });
    }

    #[test]
    fn no_file_is_the_usual_settings_and_nothing_is_kept_or_said() {
        let dir = TestDir::new("none");
        let path = dir.0.join("timers.json");
        let read = read(&path, What::Timers, |_| -> Result<u32, String> { panic!("nothing to parse") });
        assert!(matches!(read, Ok(None)));
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "nothing is made");
    }

    #[test]
    fn a_file_the_parser_refuses_is_kept_aside_with_its_reason() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let dir = TestDir::new("refused");
            let path = dir.0.join("screens.json");
            std::fs::write(&path, r#"{"format":"softpresenter-screens","version":2,"screens":[]}"#).unwrap();
            let read =
                read(&path, What::Screens, |_| -> Result<(), String> { Err("made by a newer SoftPresenter".into()) });
            let unread = read.expect_err("refused");
            let kept = dir.0.join("screens (could not be read).json");
            assert_eq!(unread.kept.as_ref().ok(), Some(&kept));
            assert_eq!(
                unread.told(),
                format!(
                    "SoftPresenter couldn't read its screen settings, so it started with new ones. The old file is kept as {}.",
                    kept.display()
                )
            );
        });
    }

    /// Not a check: how long one settings file's save takes on this computer, flushed as the
    /// writer flushes it, and 300 songs through the library's writer. In the system's temporary
    /// folder (`TEMP` on Windows, `TMPDIR` elsewhere):
    /// `cargo test -p sp-app whole_file::tests::how_long_flushed_saves_take -- --ignored --nocapture`
    #[test]
    #[ignore = "a timing, not a check"]
    fn how_long_flushed_saves_take() {
        let dir = TestDir::new("timing");
        let body = vec![b' '; 3000];
        let (path, part) = (dir.0.join("preferences.json"), dir.0.join("preferences.json.part"));
        const RUNS: u32 = 50;
        let began = std::time::Instant::now();
        for _ in 0..RUNS {
            replace(&path, &part, &body).unwrap();
            flush_folder(&dir.0);
        }
        let one = began.elapsed() / RUNS;
        let songs = dir.0.join("Songs");
        std::fs::create_dir_all(&songs).unwrap();
        let writer = crate::writer::Writer::start(|| {});
        let began = std::time::Instant::now();
        for n in 0..300 {
            let body = body.clone();
            let song = songs.join(format!("{n}.sppres"));
            writer.write(crate::writer::Save::new(
                song,
                crate::writer::Kind::Song,
                crate::writer::Guard::Any,
                move || body,
            ));
        }
        writer.drain();
        let all = began.elapsed();
        eprintln!(
            "TIMING one settings save: {:.1} ms; 300 songs through the writer: {:.2} s ({:.1} ms a song)",
            one.as_secs_f64() * 1000.0,
            all.as_secs_f64(),
            all.as_secs_f64() * 1000.0 / 300.0
        );
    }

    /// On Windows a save takes the place of the file there by the rename written through to the
    /// disk, never the plain rename it falls back on.
    #[cfg(windows)]
    #[test]
    fn on_windows_a_save_is_renamed_over_the_file_there_written_through() {
        let dir = TestDir::new("through");
        let path = dir.0.join("preferences.json");
        std::fs::write(&path, "before").unwrap();
        let before = FELL_BACK_HERE.with(std::cell::Cell::get);
        replace(&path, &dir.0.join("preferences.json.part"), b"after").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"after");
        assert_eq!(FELL_BACK_HERE.with(std::cell::Cell::get), before, "renamed written through, not as before");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "only the file");
        // A song's save, into a folder of its own, the same way.
        let songs = dir.0.join("Songs");
        std::fs::create_dir_all(&songs).unwrap();
        let song = songs.join("a.sppres");
        replace(&song, &songs.join(".a.sppres.saving"), b"{}").unwrap();
        replace(&song, &songs.join(".a.sppres.saving"), b"{ }").unwrap();
        assert_eq!(std::fs::read(&song).unwrap(), b"{ }");
        assert_eq!(FELL_BACK_HERE.with(std::cell::Cell::get), before);
    }

    #[test]
    fn a_file_is_written_whole_and_a_failed_save_leaves_nothing_half_written() {
        let dir = TestDir::new("write");
        let path = dir.0.join("macros.json");
        let part = |path: &Path| path.with_file_name(format!("{}.part", path.file_name().unwrap().to_string_lossy()));
        replace(&path, &part(&path), b"[1]").unwrap();
        replace(&path, &part(&path), b"[1, 2]").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"[1, 2]");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "only the file");
        // A save that can't be renamed into place (a folder is in the way) takes its half-written
        // file away.
        let blocked = dir.0.join("timers.json");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(replace(&blocked, &part(&blocked), b"[3]").is_err());
        assert!(!dir.0.join("timers.json.part").exists(), "no half-written file is left");
        // So does a song's.
        let saving = dir.0.join(".song.sppres.saving");
        std::fs::create_dir_all(dir.0.join("Songs")).unwrap();
        assert!(replace(&dir.0.join("Songs"), &saving, b"{}").is_err());
        assert!(!saving.exists(), "no half-written file is left");
        flush_folder(&dir.0);
    }
}
