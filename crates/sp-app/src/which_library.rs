//! Which ProPresenter library is on this computer, or in a folder a person chose, and how much is
//! in it, for a church moving from that program. Nothing comes in here and nothing is changed.
//!
//! The program keeps its library in one of three ways, by its version: a folder of files in
//! Documents (up to 19), the same folder of files in a hidden place, one for each workspace (20
//! and 21), or a database (22). An upgrade to 22 leaves the old folder where it was, unused, so
//! the folder that is easy to find may be last season's songs: a library with a newer one beside
//! it says so ([`Survey::beside`]).
//!
//! Only folders are listed, and only names, times and the system's marks are looked at: no file
//! is ever opened, the database least of all. What names can't tell (how many playlists are in the
//! one file that holds them, anything in a database) is said as not known, never as none. Where
//! each version keeps its library was learnt as `docs/licences/song-documents.md` says.
//!
//! The look can be stopped and is bounded in files, depth and time. One call to a drive that
//! doesn't answer can't be stopped, so it has a thread of its own ([`look_apart`]), which the
//! search for songs waits for only so long. No link is followed (but for the place itself being one), and a folder
//! that is only in the cloud isn't opened, which could have it fetched.

use std::collections::HashSet;
use std::fs::DirEntry;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::find_songs::{Ended, Limits, MOST_DEPTH, Marks};
use crate::i18n::{count, t, tf};

/// How far the look goes, at most: it ends by itself before it is waited for no longer.
pub const LIMITS: Limits = Limits { entries: 200_000, time: Duration::from_secs(18), ..Limits::NORMAL };
/// How long the look is waited for, at most.
pub const WAIT: Duration = Duration::from_secs(20);
/// How long a look waits for the one before it to end, at most.
const BEFORE: Duration = Duration::from_secs(1);
/// How often a wait looks whether it was stopped.
const TURN: Duration = Duration::from_millis(20);
/// How much later the newer kind of library was changed for the older one to be left behind: a
/// church that tried the new version once, or is moving this week, may still use the old one.
const LEFT_BEHIND: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How many folders down from a chosen one a library is looked for.
const MOST_DOWN: usize = 3;
/// How far ahead of this computer's clock a file's time may be and still count.
const AHEAD: Duration = Duration::from_secs(24 * 60 * 60);
/// How many folders that couldn't be looked in are named; the rest are counted.
const MOST_NAMED: usize = 5;

/// Version 22's list of its workspaces, beside their folders. Never opened.
const REGISTRY: &str = "registry-v1.sqlite3";
/// The folder 20 and 21 keep their workspaces in, on Windows and on a Mac.
const WINDOWS_WORKSPACES: &str = "LocalWorkspaces";
const MAC_WORKSPACES: &str = "UserWorkspaces";

/// How a library is kept, the older way before the newer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A folder of files: versions up to 19, a copy, or a folder the program exported.
    Folder,
    /// A workspace of 20 or 21: the same folder of files, in a hidden place.
    Workspace,
    /// A workspace of 22, in a database.
    Database,
}

impl Kind {
    /// As `sp songs find` says it.
    fn english(self) -> &'static str {
        match self {
            Kind::Folder => "a folder library (version 19 or before, a copy or an export)",
            Kind::Workspace => "a workspace of version 20 or 21",
            Kind::Database => "a workspace of version 22, kept in a database",
        }
    }

    /// The word its JSON gives.
    fn word(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Workspace => "workspace",
            Kind::Database => "database",
        }
    }
}

/// What a place looked in may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// The library itself, where versions up to 19 keep it.
    Library,
    /// A folder for each workspace of 20 or 21. `sure`: the program's maker names the place;
    /// else one other project's word is all there is for it.
    Workspaces { sure: bool },
    /// Version 22's workspaces.
    Databases,
    /// A folder a person chose, at any level: what it is has to be found out.
    Chosen,
}

/// A place to look in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub folder: PathBuf,
    pub holds: Holds,
}

/// The places the program keeps its library in: in the Documents folders, and in the folder where
/// programs keep their data (`support`: Application Support on a Mac, `%APPDATA%` on Windows).
/// The newest version's first, so a look that runs out has missed the old library, not the new.
pub fn usual_places(documents: &[PathBuf], support: Option<&Path>, windows: bool) -> Vec<Place> {
    let mut places = Vec::new();
    if let Some(support) = support {
        let program = support.join("RenewedVision").join("ProPresenter");
        let (workspaces, sure) = if windows { (WINDOWS_WORKSPACES, true) } else { (MAC_WORKSPACES, false) };
        places.push(Place { folder: program.join("Workspaces"), holds: Holds::Databases });
        places.push(Place { folder: program.join(workspaces), holds: Holds::Workspaces { sure } });
    }
    places.extend(
        documents.iter().map(|documents| Place { folder: documents.join("ProPresenter"), holds: Holds::Library }),
    );
    places
}

/// What is in a library kept as files, as far as folders and names tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub songs: usize,
    /// How many of the songs are only in the cloud.
    pub in_cloud: usize,
    /// The folders of songs.
    pub libraries: usize,
    /// The one file that holds all the playlists is there. How many it holds only reading tells.
    pub playlist_file: bool,
    pub themes: usize,
    pub media: usize,
}

/// What was passed over, so that nothing not looked at is taken for nothing there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unseen {
    /// The folders that couldn't be read.
    pub closed: Vec<PathBuf>,
    /// Links, never followed.
    pub links: usize,
    /// Folders only in the cloud, never opened.
    pub in_cloud: usize,
    /// Folders deeper than a look goes.
    pub deeper: usize,
}

impl Unseen {
    fn add(&mut self, other: Unseen) {
        self.closed.extend(other.closed);
        self.links += other.links;
        self.in_cloud += other.in_cloud;
        self.deeper += other.deeper;
    }

    /// What was passed over, a sentence for each kind, in English.
    fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .closed
            .iter()
            .take(MOST_NAMED)
            .map(|folder| format!("Couldn\u{2019}t look in {}.", shown(folder)))
            .collect();
        if self.closed.len() > MOST_NAMED {
            let more = self.closed.len() - MOST_NAMED;
            lines.push(format!("Couldn\u{2019}t look in {} either.", many(more, "more folder", "more folders")));
        }
        if self.links > 0 {
            lines.push(format!("{} not followed.", many(self.links, "link was", "links were")));
        }
        if self.in_cloud > 0 {
            let folders = many(self.in_cloud, "folder is", "folders are");
            lines.push(format!("{folders} only in the cloud, so not looked in."));
        }
        if self.deeper > 0 {
            lines.push(format!("{} too deep to look in.", many(self.deeper, "folder was", "folders were")));
        }
        lines
    }
}

/// A library found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    pub kind: Kind,
    /// The folder's name. Version 22 keeps a workspace's name in the database: not known.
    pub name: Option<String>,
    pub path: PathBuf,
    /// False when the place, or what marks it, is known from one project only: found there, not
    /// known to be the program's library.
    pub sure: bool,
    /// It is where the program keeps one on this computer, not in a folder chosen.
    pub usual: bool,
    /// When the newest of its files was changed (media aside), as far as their times tell.
    pub changed: Option<SystemTime>,
    /// `None`: not known, as for a database, or a folder that couldn't be read.
    pub counts: Option<Counts>,
    /// Only the folder of songs was there, without the playlists, themes and media beside it.
    pub songs_only: bool,
    pub unseen: Unseen,
    /// The look ended before it had counted everything in it.
    pub cut: bool,
}

/// How a library stands to another on this computer, by its place in [`Survey::libraries`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// That one is newer, for sure: this one was left behind.
    Older(usize),
    /// Both are there, and only the church can tell which it uses.
    Unsure(usize),
}

/// The libraries found, the one changed last first. None of them is chosen here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Survey {
    pub libraries: Vec<Library>,
    /// What was passed over outside the libraries.
    pub unseen: Unseen,
    /// How the look ended.
    pub ended: Ended,
}

impl Survey {
    /// Nothing to say: no library, no place that couldn't be looked in, and all looked at.
    pub fn is_empty(&self) -> bool {
        self.libraries.is_empty() && self.unseen.closed.is_empty() && self.ended == Ended::Everywhere
    }

    /// How the library at this place stands to another on this computer that may be the one in use.
    /// Workspaces of one version side by side are all in use, so nothing is said of them.
    ///
    /// `Older` tells a church to leave a library alone, so it takes proof ([`left_behind`]);
    /// anything less is `Unsure`.
    pub fn beside(&self, at: usize) -> Option<Beside> {
        let this = self.libraries.get(at)?;
        let (other, library) = self
            .libraries
            .iter()
            .enumerate()
            .filter(|(place, other)| *place != at && other.usual)
            // Of two Documents folders (the person's, the shared one, OneDrive's) either may be a
            // copy, whatever its dates: both say so.
            .filter(|(_, other)| {
                other.kind > this.kind || (this.usual && this.kind == Kind::Folder && other.kind == this.kind)
            })
            .max_by_key(|(_, other)| (left_behind(this, other), other.kind, other.changed))?;
        Some(if left_behind(this, library) { Beside::Older(other) } else { Beside::Unsure(other) })
    }

    /// What to say of songs found in this folder, when it is in a library with a newer one, or
    /// perhaps a newer one, beside it, or when the look ended before it could tell: in the
    /// language set, for the row's line of caution.
    pub fn caution_for(&self, folder: &Path) -> Option<String> {
        let at = (0..self.libraries.len())
            .filter(|at| folder.starts_with(&self.libraries[*at].path))
            .max_by_key(|at| self.libraries[*at].path.components().count());
        if let Some(beside) = at.and_then(|at| self.beside(at)) {
            return Some(self.words(beside));
        }
        (self.ended != Ended::Everywhere).then(|| {
            t(
                "settings.find.caution.not_all_looked",
                "Looking for ProPresenter libraries ended early, so a newer one may be on this computer. Make sure this is the one your church uses",
            )
            .to_owned()
        })
    }

    fn words(&self, beside: Beside) -> String {
        match beside {
            Beside::Older(other) if self.libraries[other].kind == Kind::Database => t(
                "settings.find.caution.older_database",
                "An older ProPresenter library. A newer one, from version 22, was found on this computer. SoftPresenter can\u{2019}t read that one: export it from ProPresenter to a folder, then look in that folder",
            )
            .to_owned(),
            Beside::Older(other) => tf(
                "settings.find.caution.older",
                "An older ProPresenter library. A newer one was found on this computer: look in {folder} instead",
                &[("folder", &shown(&self.libraries[other].path))],
            ),
            Beside::Unsure(_) => t(
                "settings.find.caution.other",
                "Another ProPresenter library was found on this computer too. Make sure this is the one your church uses",
            )
            .to_owned(),
        }
    }

    /// The answer as `sp songs find` gives it, line by line, in English (with the language set to
    /// it): each library, how much is in it, and what to know of it.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.libraries.is_empty() {
            lines.push("ProPresenter libraries found, the one changed last first:".to_owned());
        }
        for (at, library) in self.libraries.iter().enumerate() {
            let name = library.name.as_ref().map_or_else(|| "(name not known)".to_owned(), |name| clean(name));
            let changed = library.day("%-d %B %Y").map_or_else(
                || "when it was last changed isn\u{2019}t known".to_owned(),
                |day| format!("last changed {day}"),
            );
            lines.push(format!("  {name}  \u{2014}  {}  \u{2014}  {changed}", library.kind.english()));
            let mut notes = vec![shown(&library.path), library.holding()];
            if !library.sure {
                notes.push(
                    "Found where one other project says this version keeps it; not confirmed by the program\u{2019}s maker."
                        .to_owned(),
                );
            }
            if library.kind == Kind::Database {
                notes.push(
                    "SoftPresenter can\u{2019}t read this one. Export it from ProPresenter to a folder, then: sp songs find --in FOLDER"
                        .to_owned(),
                );
            }
            if library.songs_only {
                notes.push(
                    "Only its songs are here: playlists, themes and media are kept in the folder above.".to_owned(),
                );
            }
            notes.extend(self.beside(at).map(|beside| format!("{}.", self.words(beside))));
            notes.extend(library.unseen.lines());
            if library.cut {
                notes.push("The look ended before everything in it was counted: there may be more.".to_owned());
            }
            lines.extend(notes.into_iter().map(|note| format!("      {note}")));
        }
        lines.extend(self.unseen.lines());
        if self.ended != Ended::Everywhere {
            lines.push("Looking for ProPresenter libraries ended early: there may be others.".to_owned());
        }
        lines
    }

    /// The same as `--json` gives it.
    pub fn json(&self) -> serde_json::Value {
        let closed = |unseen: &Unseen| unseen.closed.iter().map(|folder| shown(folder)).collect::<Vec<_>>();
        let libraries: Vec<serde_json::Value> = self
            .libraries
            .iter()
            .enumerate()
            .map(|(at, library)| {
                let (beside, other) = match self.beside(at) {
                    Some(Beside::Older(other)) => (Some("older"), Some(other)),
                    Some(Beside::Unsure(other)) => (Some("unsure"), Some(other)),
                    None => (None, None),
                };
                serde_json::json!({
                    "kind": library.kind.word(),
                    "name": library.name.as_deref().map(clean),
                    "path": shown(&library.path),
                    "sure": library.sure,
                    "usual_place": library.usual,
                    "changed": library.day("%Y-%m-%d"),
                    "songs": library.counts.map(|counts| counts.songs),
                    "songs_in_cloud": library.counts.map(|counts| counts.in_cloud),
                    "libraries": library.counts.map(|counts| counts.libraries),
                    "playlist_file": library.counts.map(|counts| counts.playlist_file),
                    "themes": library.counts.map(|counts| counts.themes),
                    "media": library.counts.map(|counts| counts.media),
                    "songs_only": library.songs_only,
                    "needs_export": library.kind == Kind::Database,
                    "beside": beside,
                    "beside_path": other.map(|other| shown(&self.libraries[other].path)),
                    "not_read": closed(&library.unseen),
                    "links": library.unseen.links,
                    "folders_in_cloud": library.unseen.in_cloud,
                    "too_deep": library.unseen.deeper,
                    "cut": library.cut,
                })
            })
            .collect();
        serde_json::json!({
            "libraries": libraries,
            "not_read": closed(&self.unseen),
            "ended": self.ended.english(),
        })
    }
}

impl Library {
    /// The day it was last changed, on this computer's calendar, written this way.
    fn day(&self, format: &str) -> Option<String> {
        let since = self.changed?.duration_since(UNIX_EPOCH).ok()?;
        let at = crate::when::local_at(i64::try_from(since.as_secs()).ok()?)?;
        Some(at.strftime(format).to_string())
    }

    /// How much is in it, in English.
    fn holding(&self) -> String {
        let Some(counts) = self.counts else {
            return match self.kind {
                Kind::Database => "How much is in it isn\u{2019}t known: that is in the database.".to_owned(),
                _ => "How much is in it isn\u{2019}t known: it couldn\u{2019}t be read.".to_owned(),
            };
        };
        let songs = many(counts.songs, "song", "songs");
        let libraries = many(counts.libraries, "library", "libraries");
        let mut said = format!("{songs} in {libraries}");
        if counts.in_cloud > 0 {
            said.push_str(&format!(" ({} of them only in the cloud)", count(counts.in_cloud as u64)));
        }
        if !self.songs_only {
            let themes = many(counts.themes, "theme", "themes");
            let media = many(counts.media, "media file", "media files");
            let playlists = if counts.playlist_file {
                "playlists, all in one file, so not counted"
            } else {
                "no file of playlists"
            };
            said.push_str(&format!(" \u{b7} {themes} \u{b7} {media} \u{b7} {playlists}"));
        }
        said
    }
}

/// "1 song", "1,240 songs".
fn many(n: usize, one: &str, other: &str) -> String {
    format!("{} {}", count(n as u64), if n == 1 { one } else { other })
}

/// A name as it can be shown: a folder's name may hold signs a terminal obeys, or that turn the
/// text round them or hide in it.
fn clean(name: &str) -> String {
    name.chars().filter(|letter| !letter.is_control() && !crate::mcp::formats_text(*letter)).collect()
}

/// Whether `this` library was surely left behind for `other`: a newer kind, in a place known to be
/// the program's, with something in it, changed well after `this`, which was seen whole (its own
/// newest file may otherwise be one not seen).
fn left_behind(this: &Library, other: &Library) -> bool {
    let holds = other.kind == Kind::Database || other.counts.is_some_and(|counts| counts.songs > 0);
    let whole = !this.cut && this.unseen == Unseen::default();
    let later = match (this.changed, other.changed) {
        (Some(this), Some(other)) => other.duration_since(this).is_ok_and(|later| later >= LEFT_BEHIND),
        _ => false,
    };
    this.usual && other.usual && other.sure && other.kind > this.kind && holds && whole && later
}

/// A path as a person writes it.
fn shown(path: &Path) -> String {
    clean(&crate::applog::plain_paths(&path.to_string_lossy()))
}

/// A folder's own name, in small letters.
fn lower_name(folder: &Path) -> String {
    folder.file_name().map_or_else(String::new, |name| name.to_string_lossy().to_lowercase())
}

/// Whether an error only says that no such folder is there.
fn missing(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Takes the later of the time so far and this file's own, from the folder's word of it. A time
/// well ahead of this computer's clock is a wrong one, and says nothing.
fn newest(changed: &mut Option<SystemTime>, entry: &DirEntry, now: SystemTime) {
    let at = entry.metadata().ok().and_then(|meta| meta.modified().ok());
    if let Some(at) = at.filter(|at| at.duration_since(now).is_ok_and(|ahead| ahead <= AHEAD) || *at <= now) {
        *changed = (*changed).max(Some(at));
    }
}

/// What a look on a thread of its own is asked: where to look, and whether the thread of a look
/// before it is still at work (kept by the asker, one for all its looks).
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub places: Vec<Place>,
    pub busy: Arc<AtomicBool>,
}

/// Says that a look's thread is at work until it is dropped, however the thread ends.
struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// [`look`]s on a thread of its own and waits for it, `wait` at most: a place on a server that
/// doesn't answer holds that thread, not the caller. While such a thread hangs no second one is
/// started. A look not waited for, stopped or gone wrong gives no library, and how it ended.
pub fn look_apart(asked: Asked, marks: fn(&DirEntry) -> Marks, stop: &Arc<AtomicBool>, wait: Duration) -> Survey {
    let Asked { places, busy } = asked;
    if places.is_empty() {
        return Survey::default();
    }
    let without = |ended: Ended| Survey { ended, ..Survey::default() };
    let began = Instant::now();
    // One just stopped needs a moment to end.
    while busy.swap(true, Ordering::AcqRel) {
        if stop.load(Ordering::Relaxed) {
            return without(Ended::Stopped);
        }
        if began.elapsed() >= BEFORE {
            return without(Ended::TooLong);
        }
        std::thread::sleep(TURN);
    }
    let working = Busy(busy);
    let given_up = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let (stopped, late) = (stop.clone(), given_up.clone());
    let thread = std::thread::Builder::new().name("find libraries".to_owned()).spawn(move || {
        let _working = working;
        let until = || stopped.load(Ordering::Relaxed) || late.load(Ordering::Relaxed);
        // A panic is in the log; the songs are looked for all the same.
        let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            look(&places, LIMITS, SystemTime::now(), marks, &until)
        }));
        let _ = tx.send(looked.unwrap_or_else(|_| Survey { ended: Ended::Failed, ..Survey::default() }));
    });
    if thread.is_err() {
        return without(Ended::Failed);
    }
    let began = Instant::now();
    let survey = loop {
        match rx.recv_timeout(TURN) {
            Ok(survey) => break survey,
            Err(RecvTimeoutError::Disconnected) => break without(Ended::Failed),
            Err(RecvTimeoutError::Timeout) if stop.load(Ordering::Relaxed) => break without(Ended::Stopped),
            Err(RecvTimeoutError::Timeout) if began.elapsed() >= wait => break without(Ended::TooLong),
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    given_up.store(true, Ordering::Relaxed);
    survey
}

/// Looks in these places and says which libraries are there. `marks` is what the system says of a
/// file or folder without opening it (`find_songs`' own), and `stop` ends the look at the next
/// file.
pub fn look(
    places: &[Place],
    limits: Limits,
    now: SystemTime,
    marks: fn(&DirEntry) -> Marks,
    stop: &dyn Fn() -> bool,
) -> Survey {
    let mut look = Look { limits, now, marks, stop, began: Instant::now(), entries: 0, survey: Survey::default() };
    // The program's own places first: a folder chosen that is one of them is known as such.
    let (chosen, usual): (Vec<&Place>, Vec<&Place>) = places.iter().partition(|place| place.holds == Holds::Chosen);
    for place in usual.into_iter().chain(chosen) {
        if look.cut() {
            break;
        }
        look.place(place);
    }
    let ended = look.ended();
    let mut survey = look.survey;
    survey.ended = ended;
    survey
        .libraries
        .sort_by(|a, b| b.changed.cmp(&a.changed).then(b.kind.cmp(&a.kind)).then_with(|| a.path.cmp(&b.path)));
    survey
}

/// Something in a folder: neither a link nor hidden by its name.
struct Inside {
    entry: DirEntry,
    name: String,
    folder: bool,
}

/// The folders a library kept as files is made of.
#[derive(Default)]
struct Parts {
    libraries: Option<PathBuf>,
    playlists: Option<PathBuf>,
    themes: Option<PathBuf>,
    media: Option<PathBuf>,
    configuration: Option<PathBuf>,
}

impl Parts {
    fn of(inside: &[Inside]) -> Parts {
        let mut parts = Parts::default();
        for one in inside.iter().filter(|one| one.folder) {
            let part = match one.name.to_lowercase().as_str() {
                "libraries" => &mut parts.libraries,
                "playlists" => &mut parts.playlists,
                "themes" => &mut parts.themes,
                "media" => &mut parts.media,
                "configuration" => &mut parts.configuration,
                _ => continue,
            };
            *part = Some(one.entry.path());
        }
        parts
    }

    /// Whether any part but the songs is there.
    fn others(&self) -> bool {
        [&self.playlists, &self.themes, &self.media, &self.configuration].into_iter().any(Option::is_some)
    }
}

/// One look through its places.
struct Look<'a> {
    limits: Limits,
    now: SystemTime,
    marks: fn(&DirEntry) -> Marks,
    stop: &'a dyn Fn() -> bool,
    began: Instant,
    entries: usize,
    survey: Survey,
}

impl Look<'_> {
    fn ended(&self) -> Ended {
        if (self.stop)() {
            Ended::Stopped
        } else if self.entries >= self.limits.entries {
            Ended::TooMany
        } else if self.began.elapsed() >= self.limits.time {
            Ended::TooLong
        } else {
            Ended::Everywhere
        }
    }

    fn cut(&self) -> bool {
        self.ended() != Ended::Everywhere
    }

    fn has(&self, path: &Path) -> bool {
        self.survey.libraries.iter().any(|library| library.path == path)
    }

    fn place(&mut self, place: &Place) {
        // The place itself may be a link: a church that moved its library leaves one.
        let looked = place.folder.canonicalize().and_then(|folder| match place.holds {
            Holds::Library => {
                self.folder(&folder, Kind::Folder, true, true);
                Ok(())
            }
            Holds::Workspaces { sure } => self.workspaces(&folder, sure, true),
            Holds::Databases => self.databases(&folder, true),
            Holds::Chosen => self.chosen(&folder),
        });
        if let Err(e) = looked
            && !missing(&e)
        {
            self.survey.unseen.closed.push(place.folder.clone());
        }
    }

    /// What is in a folder, each thing counted as it is listed, so a folder of millions is never
    /// all held. An error for a folder that can't be read, in part or whole.
    fn list(&mut self, folder: &Path, unseen: &mut Unseen) -> io::Result<Vec<Inside>> {
        let mut inside = Vec::new();
        for entry in std::fs::read_dir(folder)? {
            if self.cut() {
                break;
            }
            self.entries += 1;
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            // One gone since the folder was listed.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() {
                unseen.links += 1;
            } else if kind.is_dir() && (self.marks)(&entry).cloud {
                unseen.in_cloud += 1;
            } else if kind.is_dir() || kind.is_file() {
                inside.push(Inside { entry, name, folder: kind.is_dir() });
            }
        }
        Ok(inside)
    }

    /// Goes through a folder and those in it, handing over each thing with the folder it is in
    /// and how many folders down that is.
    fn through(&mut self, top: &Path, unseen: &mut Unseen, each: &mut dyn FnMut(&Inside, &Path, usize)) {
        let mut waiting = vec![(top.to_path_buf(), 0_usize)];
        while let Some((folder, depth)) = waiting.pop() {
            if self.cut() {
                return;
            }
            let inside = match self.list(&folder, unseen) {
                Ok(inside) => inside,
                Err(e) => {
                    if !missing(&e) {
                        unseen.closed.push(folder);
                    }
                    continue;
                }
            };
            for one in &inside {
                // Each may cost a question to the drive, so not only between folders.
                if self.cut() {
                    return;
                }
                each(one, &folder, depth);
                if one.folder && depth < MOST_DEPTH {
                    waiting.push((one.entry.path(), depth + 1));
                } else if one.folder {
                    unseen.deeper += 1;
                }
            }
        }
    }

    /// The library in a folder where the program keeps one. A workspace is one whatever is in it;
    /// another folder only with the parts of one. One that can't be read is listed as such.
    fn folder(&mut self, path: &Path, kind: Kind, sure: bool, usual: bool) {
        if self.has(path) {
            return;
        }
        let mut unseen = Unseen::default();
        match self.list(path, &mut unseen) {
            Ok(inside) => {
                let parts = Parts::of(&inside);
                if kind == Kind::Workspace || parts.libraries.is_some() || parts.others() {
                    let library = self.library(path, &parts, kind, sure, usual, unseen);
                    self.survey.libraries.push(library);
                } else {
                    self.survey.unseen.add(unseen);
                }
            }
            Err(e) if missing(&e) => {}
            Err(_) => {
                unseen.closed.push(path.to_path_buf());
                self.survey.libraries.push(Library {
                    kind,
                    name: name_of(path),
                    path: path.to_path_buf(),
                    sure,
                    usual,
                    changed: None,
                    counts: None,
                    songs_only: false,
                    unseen,
                    cut: false,
                });
            }
        }
    }

    /// Counts what is in a library kept as files.
    fn library(
        &mut self,
        path: &Path,
        parts: &Parts,
        kind: Kind,
        sure: bool,
        usual: bool,
        mut unseen: Unseen,
    ) -> Library {
        let (marks, now) = (self.marks, self.now);
        let mut counts = Counts::default();
        let mut changed = None;
        if let Some(libraries) = &parts.libraries {
            // Each folder directly in it is a library, and so is one deeper that holds songs.
            let mut holding: HashSet<PathBuf> = HashSet::new();
            self.through(libraries, &mut unseen, &mut |one, folder, depth| {
                if one.folder {
                    if depth == 0 {
                        holding.insert(one.entry.path());
                    }
                } else if crate::load::is_song_document(Path::new(&one.name)) {
                    counts.songs += 1;
                    counts.in_cloud += usize::from(marks(&one.entry).cloud);
                    if depth > 0 {
                        holding.insert(folder.to_path_buf());
                    }
                    newest(&mut changed, &one.entry, now);
                }
            });
            counts.libraries = holding.len();
        }
        if let Some(playlists) = &parts.playlists {
            self.through(playlists, &mut unseen, &mut |one, _, depth| {
                if !one.folder {
                    counts.playlist_file |= depth == 0 && one.name.eq_ignore_ascii_case("Library");
                    newest(&mut changed, &one.entry, now);
                }
            });
        }
        if let Some(themes) = &parts.themes {
            self.through(themes, &mut unseen, &mut |one, _, _| {
                // A theme is a folder with a file of this name in it, beside its pictures.
                if !one.folder && one.name.eq_ignore_ascii_case("Theme") {
                    counts.themes += 1;
                    newest(&mut changed, &one.entry, now);
                }
            });
        }
        if let Some(configuration) = &parts.configuration {
            self.through(configuration, &mut unseen, &mut |one, _, _| {
                if !one.folder {
                    newest(&mut changed, &one.entry, now);
                }
            });
        }
        // Last, as the most files are here: a look that runs out has counted the songs.
        if let Some(media) = &parts.media {
            self.through(media, &mut unseen, &mut |one, _, _| counts.media += usize::from(!one.folder));
        }
        Library {
            kind,
            name: name_of(path),
            path: path.to_path_buf(),
            sure,
            usual,
            changed,
            counts: Some(counts),
            songs_only: parts.libraries.is_some() && !parts.others(),
            unseen,
            cut: self.cut(),
        }
    }

    /// The workspaces of 20 or 21 in the folder that holds them.
    fn workspaces(&mut self, folder: &Path, sure: bool, usual: bool) -> io::Result<()> {
        let mut unseen = Unseen::default();
        let inside = self.list(folder, &mut unseen)?;
        self.survey.unseen.add(unseen);
        for one in inside.iter().filter(|one| one.folder) {
            if self.cut() {
                break;
            }
            self.folder(&one.entry.path(), Kind::Workspace, sure, usual);
        }
        Ok(())
    }

    /// Version 22's workspaces: a folder for each, beside the list of them. Only the files' times
    /// are asked for.
    fn databases(&mut self, folder: &Path, usual: bool) -> io::Result<()> {
        let now = self.now;
        let mut unseen = Unseen::default();
        let inside = self.list(folder, &mut unseen)?;
        self.survey.unseen.add(unseen);
        let sure = inside.iter().any(is_registry);
        // The list's own time, and that of the files a database in use keeps beside it.
        let mut listed = None;
        for one in inside.iter().filter(|one| !one.folder && one.name.to_lowercase().starts_with(REGISTRY)) {
            newest(&mut listed, &one.entry, now);
        }
        let mut found = Vec::new();
        for one in inside.iter().filter(|one| one.folder) {
            if self.cut() {
                break;
            }
            let (mut unseen, mut changed) = (Unseen::default(), None);
            let path = one.entry.path();
            self.through(&path, &mut unseen, &mut |one, _, _| {
                if !one.folder {
                    newest(&mut changed, &one.entry, now);
                }
            });
            found.push((path, changed.or(listed), unseen));
        }
        if found.is_empty() && sure {
            found.push((folder.to_path_buf(), listed, Unseen::default()));
        }
        for (path, changed, unseen) in found {
            if !self.has(&path) {
                self.survey.libraries.push(Library {
                    kind: Kind::Database,
                    name: None,
                    path,
                    sure,
                    usual,
                    changed,
                    counts: None,
                    songs_only: false,
                    unseen,
                    cut: self.cut(),
                });
            }
        }
        Ok(())
    }

    /// What a folder chosen is: the library, its folder of songs, one library in that, or a
    /// folder above any of them.
    fn chosen(&mut self, folder: &Path) -> io::Result<()> {
        if let Some(above) = self.above(folder) {
            return self.known(&above).map(|_| ());
        }
        let mut waiting = vec![(folder.to_path_buf(), 0_usize)];
        while let Some((folder, depth)) = waiting.pop() {
            if self.cut() {
                break;
            }
            match self.known(&folder) {
                Ok(inside) if depth < MOST_DOWN => {
                    waiting.extend(inside.into_iter().map(|folder| (folder, depth + 1)));
                }
                Ok(_) => {}
                Err(e) if depth == 0 => return Err(e),
                Err(e) if missing(&e) => {}
                Err(_) => self.survey.unseen.closed.push(folder),
            }
        }
        Ok(())
    }

    /// The library, or the folder of version 22's workspaces, that a folder chosen is a part of.
    fn above(&mut self, folder: &Path) -> Option<PathBuf> {
        let parent = folder.parent()?;
        if parent.join(REGISTRY).symlink_metadata().is_ok_and(|meta| meta.is_file()) {
            return Some(parent.to_path_buf());
        }
        let root = folder.ancestors().take(2).find(|folder| lower_name(folder) == "libraries")?.parent()?;
        let inside = self.list(root, &mut Unseen::default()).ok()?;
        Parts::of(&inside).others().then(|| root.to_path_buf())
    }

    /// Lists the library, or libraries, a folder is or holds. The folders in it when it is none,
    /// to look in next.
    fn known(&mut self, folder: &Path) -> io::Result<Vec<PathBuf>> {
        let mut unseen = Unseen::default();
        let inside = self.list(folder, &mut unseen)?;
        // SoftPresenter's own library is no other program's.
        if folder.join(crate::library_folder::MARKER).symlink_metadata().is_ok() {
            return Ok(Vec::new());
        }
        if inside.iter().any(is_registry) {
            self.databases(folder, false)?;
            return Ok(Vec::new());
        }
        let name = lower_name(folder);
        let on_windows = name == WINDOWS_WORKSPACES.to_lowercase();
        if on_windows || name == MAC_WORKSPACES.to_lowercase() {
            self.workspaces(folder, on_windows, false)?;
            return Ok(Vec::new());
        }
        let mut parts = Parts::of(&inside);
        if parts.libraries.is_none() && name == "libraries" {
            parts.libraries = Some(folder.to_path_buf());
        }
        if parts.libraries.is_some() {
            if self.has(folder) {
                return Ok(Vec::new());
            }
            let library = self.library(folder, &parts, Kind::Folder, true, false, std::mem::take(&mut unseen));
            // A folder named Libraries alone may be anyone's: it takes a song in it.
            let songs = library.counts.is_some_and(|counts| counts.songs > 0);
            if parts.others() || songs || !library.unseen.closed.is_empty() {
                self.survey.libraries.push(library);
                return Ok(Vec::new());
            }
        }
        self.survey.unseen.add(unseen);
        Ok(inside
            .iter()
            .filter(|one| one.folder && !crate::find_songs::passed_over(&one.name))
            .map(|one| one.entry.path())
            .collect())
    }
}

/// Whether this is version 22's list of its workspaces.
fn is_registry(one: &Inside) -> bool {
    !one.folder && one.name.eq_ignore_ascii_case(REGISTRY)
}

/// A folder's own name.
fn name_of(folder: &Path) -> Option<String> {
    folder.file_name().map(|name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
