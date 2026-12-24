//! Settings › Song files › Find songs on this computer (the owner, 26 November 2026: "a button
//! somewhere in the settings to search computer for existing songs … show maybe the song books
//! and just library and the name of it and how much in there and then how many duplicates it
//! found and not gonna import them").
//!
//! A search looks, on a thread of its own, for what the song import already reads:
//! SoftProjector's songbooks (`.sps`, its database `spData.sqlite`, and zips holding them),
//! folders of song documents (`.pro`, as the setup's Look for a Song Library finds them), and
//! folders of song files (ChordPro and lyric files, SoftPresenter's own, and `.txt` whose words
//! read as a song). It looks in Documents, Downloads, Desktop and SoftProjector's own folder,
//! and in folders added, bounded: no hidden folder, no app or library bundle, no
//! `node_modules` or cache, no link followed, so many folders deep, files and seconds at most,
//! and never the app's own library or data folder.
//!
//! Each source found is read there and then, as a dry run: its songs counted, and those the
//! library has already, by the import's own rule (word for word under the same title, after the
//! tidy an import gives them: `load::as_imported`, `load::import_key`). Nothing is written until
//! the operator ticks some and imports them (`find_songs_cli`), each through the import's own
//! path, a songbook into a library of its name, with only its new songs.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use sp_model::carried::{Carried, LeftBehind, LeftKind, NotRead, Said};
use sp_model::{NoWords, Presentation, Uuid};

use crate::i18n::{count, t, tf, tn};
use crate::import_ahead::{Room, held};
use crate::load;
use crate::playlists_in;
use crate::which_library;

/// How many folders deep a place is looked through.
pub const MOST_DEPTH: usize = 8;
/// How many files and folders a search looks at, at most.
pub const MOST_ENTRIES: usize = 200_000;
/// How long a search looks for more, at most. What it found by then is read to its end: only Stop cuts
/// that short.
pub const MOST_TIME: Duration = Duration::from_secs(90);
/// How many bytes the playlists of all the libraries a search finds may hold together, at most.
pub const MOST_LISTS: usize = 64 * 1024 * 1024;

/// How far a search goes: how many files and folders it looks at, and for how long, at most.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub entries: usize,
    pub time: Duration,
    /// How many bytes the playlists of all it finds may hold.
    pub lists: usize,
}

impl Limits {
    pub const NORMAL: Limits = Limits { entries: MOST_ENTRIES, time: MOST_TIME, lists: MOST_LISTS };
}

/// How a search ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ended {
    /// It looked everywhere it was to look.
    #[default]
    Everywhere,
    /// It was stopped: Stop, or another search started.
    Stopped,
    /// It had looked at as many files and folders as a search looks at.
    TooMany,
    /// It had looked for as long as a search looks.
    TooLong,
    /// Something went wrong on its thread (the log says what).
    Failed,
}

impl Ended {
    /// What the card says of a search that ended before it had looked everywhere.
    pub fn words(self) -> Option<String> {
        Some(match self {
            Ended::Everywhere => return None,
            Ended::Stopped => {
                t("settings.find.ended.stopped", "It was stopped before it had looked everywhere.").to_owned()
            }
            Ended::TooMany => tn(
                "settings.find.ended.files",
                MOST_ENTRIES as u64,
                "It stopped after looking at {n} file or folder, the most it looks at, before it had looked everywhere.",
                "It stopped after looking at {n} files and folders, the most it looks at, before it had looked everywhere.",
                &[],
            ),
            Ended::TooLong => tn(
                "settings.find.ended.time",
                MOST_TIME.as_secs(),
                "It stopped after {n} second, the longest it looks, before it had looked everywhere.",
                "It stopped after {n} seconds, the longest it looks, before it had looked everywhere.",
                &[],
            ),
            Ended::Failed => t(
                "settings.find.ended.failed",
                "Something went wrong, so it stopped before it had looked everywhere. Report or Request\u{2026} can send us what happened.",
            )
            .to_owned(),
        })
    }

    /// The word `sp songs find --json` gives it.
    pub fn english(self) -> &'static str {
        match self {
            Ended::Everywhere => "everywhere",
            Ended::Stopped => "stopped",
            Ended::TooMany => "files",
            Ended::TooLong => "time",
            Ended::Failed => "failed",
        }
    }
}

/// A search or a dry run stopped part way: what it was reading is not listed in part.
#[derive(Debug, PartialEq)]
pub struct Cut;
/// The largest `.txt` whose words are read to tell whether it is a song.
const LARGEST_TEXT: u64 = 256 * 1024;

/// Folders never looked in, by name: other programs' stores and caches, and the system's own.
const PASSED_OVER: &[&str] = &[
    "node_modules",
    "bower_components",
    "__pycache__",
    "site-packages",
    "Pods",
    "DerivedData",
    "__MACOSX",
    "$RECYCLE.BIN",
    "System Volume Information",
];

/// The endings of folders that are bundles or libraries of another program (a Mac shows them as
/// one file): never looked into.
const BUNDLES: &[&str] = &[
    "app",
    "bundle",
    "framework",
    "plugin",
    "kext",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "imovielibrary",
    "fcpbundle",
    "lrlibrary",
    "aplibrary",
    "logicx",
    "band",
    "xcodeproj",
    "xcworkspace",
    "xcassets",
    "playground",
    "sparsebundle",
    "pkg",
    "mpkg",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "lproj",
    // Safari's download under way: a folder holding the part fetched so far.
    "download",
];

/// The places a search always looks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Usual {
    Documents,
    Downloads,
    Desktop,
    SoftProjector,
    /// OpenLP's folder of data: looked in only where there is one.
    OpenLp,
}

impl Usual {
    /// Those a search always names.
    pub const ALL: [Usual; 4] = [Usual::Documents, Usual::Downloads, Usual::Desktop, Usual::SoftProjector];

    /// Its name, as the card's chips and rows say it.
    pub fn name(self) -> &'static str {
        match self {
            Usual::Documents => t("settings.find.documents", "Documents"),
            Usual::Downloads => t("settings.find.downloads", "Downloads"),
            Usual::Desktop => t("settings.find.desktop", "Desktop"),
            Usual::SoftProjector => t("settings.find.softprojector", "SoftProjector\u{2019}s folder"),
            Usual::OpenLp => t("settings.find.openlp", "OpenLP\u{2019}s folder"),
        }
    }
}

/// A place a search looks in, by name: a usual one, or a folder added (by its own name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceName {
    Usual(Usual),
    Folder(String),
}

impl PlaceName {
    /// Its name in the language set.
    pub fn words(&self) -> String {
        match self {
            PlaceName::Usual(usual) => usual.name().to_owned(),
            PlaceName::Folder(name) => name.clone(),
        }
    }
}

/// Where a source is: its place, and the folders inside it on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Where {
    pub place: PlaceName,
    pub parts: Vec<String>,
}

impl Where {
    /// As the card says it: "SoftProjector", "Documents › Worship".
    pub fn words(&self) -> String {
        let first = match &self.place {
            PlaceName::Usual(Usual::SoftProjector) => "SoftProjector".to_owned(),
            PlaceName::Usual(Usual::OpenLp) => "OpenLP".to_owned(),
            other => other.words(),
        };
        std::iter::once(first).chain(self.parts.iter().cloned()).collect::<Vec<_>>().join(" \u{203a} ")
    }
}

/// What a source found is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A SoftProjector songbook, or one songbook of its database.
    Songbook,
    /// Another worship program's songs, kept in two databases side by side (`load::song_pair`).
    Database,
    /// Another program's library that is a folder as a whole, or one file (`load::library`).
    Folder,
    /// A folder of song documents.
    Library,
    /// A folder of song files of other kinds.
    SongFiles,
    /// A place that couldn't be looked in.
    Place,
}

impl Kind {
    /// The word the card says it with.
    pub fn name(self) -> &'static str {
        match self {
            // The owner (26 November): what SoftProjector keeps shows as a library, as it comes in
            // as one ("Library · from SoftProjector").
            Kind::Songbook | Kind::Database | Kind::Folder | Kind::Library => {
                t("settings.find.kind.library", "Library")
            }
            Kind::SongFiles => t("settings.find.kind.song_files", "Song files"),
            Kind::Place => t("settings.find.kind.place", "Folder"),
        }
    }

    /// The word `sp` says it with.
    pub fn english(self) -> &'static str {
        match self {
            Kind::Songbook | Kind::Database | Kind::Folder | Kind::Library => "library",
            Kind::SongFiles => "song files",
            Kind::Place => "folder",
        }
    }
}

/// How a source is read again to import it.
#[derive(Clone, Debug, PartialEq)]
pub enum Read {
    /// A songbook file: its songs of this songbook (`None`: those naming no songbook).
    Songbook { file: PathBuf, book: Option<String> },
    /// The songs of another program's library, the file or folder at this place, by its reader.
    Library { at: PathBuf, kind: load::library::Kind },
    /// These song files, all in one folder.
    Files(Vec<PathBuf>),
    /// Nothing: a place that couldn't be looked in.
    Nothing,
}

/// What one song of a source is to an import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    /// New to the library, by its import key's hash.
    New(u64),
    /// In the library already.
    Here,
    /// A song before it in the source over again, by its import key's hash.
    Twice(u64),
    /// In a library of the source that is left out ([`Source::leave_out`]), and not in the app's.
    Left(u64),
    /// It can't come, and why.
    Out(NoWords),
}

/// One song of a source, for its list (Choose Songs…).
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub title: String,
    pub is: Is,
    /// The library it is in there, when the source is another program's.
    pub library: Option<Arc<str>>,
}

/// Which of the libraries in a source stay out: an old copy, say, or another group's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Libraries {
    /// Those left out, by name.
    pub out: HashSet<Arc<str>>,
    /// The songs of those that come all the same, by their keys there, as a playlist chosen names
    /// them: set for an import.
    pub but: HashSet<String>,
    /// The new songs its playlists name, each by its playlist's place, its hash, and the library the
    /// playlist takes it from.
    pub named: Vec<(usize, u64, Arc<str>)>,
    /// How many songs of each come only with the playlists ticked, for its row.
    pub with_lists: Vec<(Arc<str>, usize)>,
}

/// A songbook, library or folder of song files found, as its dry run read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Its name: the songbook's own, or the folder's (a place that couldn't be looked in:
    /// the place's, from `place`).
    pub name: String,
    pub kind: Kind,
    /// What its songs are from, when that is said and `kind` doesn't tell.
    pub from: Option<load::library::Origin>,
    /// Where it is (a place that couldn't be looked in: the place itself).
    pub place: Where,
    /// The file or folder it is.
    pub path: PathBuf,
    pub read: Read,
    /// How many songs it has.
    pub songs: usize,
    /// How many of them the library has already.
    pub here: usize,
    /// How many of those are taken for the library's by the names of their files alone.
    pub by_name: usize,
    /// How many of them are in it twice over (or more): each such song comes in once.
    pub twice: usize,
    /// Why it couldn't be read: the importer's own reason, said when it is shown.
    pub why: Option<load::Why>,
    /// What the operator should know of one that can be read, in a few words under its row: that
    /// it was copied while SoftProjector had it open, or ends part way through a song (the
    /// importer's own cautions, `load::Caution`), or that more of its song files are in the
    /// cloud.
    pub caution: Option<String>,
    /// What its reader said of the library as a whole, for its row and the import's report. Never
    /// for the log: it may name a song.
    pub said: Vec<sp_model::carried::Said>,
    /// It is only in the cloud (iCloud Drive, OneDrive), not on this computer: never read, which
    /// would download it.
    pub cloud: bool,
    /// Its songs new to the library, by their import key's hash, so songs new in two sources
    /// ticked together are counted once.
    pub new: Vec<u64>,
    /// Every song in it, by its library there and its title, with what it is to an import.
    pub listed: Vec<Listed>,
    /// Which of its libraries stay out.
    pub libraries: Libraries,
    /// Its playlists, in its own order.
    pub playlists: Vec<playlists_in::Found>,
    /// What else is in it that doesn't come, a count of each kind.
    pub left: Vec<LeftBehind>,
}

impl Source {
    /// What is said under its row: its caution, and what its reader said of the whole library, in
    /// the language set.
    pub fn notes(&self) -> Option<String> {
        let mut all: Vec<String> = self.caution.iter().cloned().chain(self.said.iter().map(load::said_words)).collect();
        if self.kind == Kind::Database && self.can_import() {
            all.push(
                t("settings.find.words_only", "How its songs looked and their pictures don\u{2019}t come in")
                    .to_owned(),
            );
        }
        if self.by_name > 0 {
            all.push(by_name_words(self.by_name).trim_end_matches('.').to_owned());
        }
        if !self.libraries.out.is_empty() {
            let mut out: Vec<&str> = self.libraries.out.iter().map(|name| &**name).collect();
            out.sort_unstable();
            all.push(tf("settings.find.libraries_out", "Left out: {names}", &[("names", &out.join(", "))]));
        }
        all.extend(self.libraries.with_lists.iter().map(|(library, songs)| {
            tn(
                "settings.find.with_lists",
                *songs as u64,
                "{n} song from {library} comes with your playlists",
                "{n} songs from {library} come with your playlists",
                &[("library", library)],
            )
        }));
        (!all.is_empty()).then(|| all.join(". "))
    }

    /// Its libraries, as its songs are listed, each with how many songs new to the app's; none when
    /// there is only one.
    pub fn library_counts(&self) -> Vec<(Arc<str>, usize)> {
        let mut all: Vec<(Arc<str>, usize)> = Vec::new();
        for song in &self.listed {
            let Some(library) = &song.library else { continue };
            let new = usize::from(matches!(song.is, Is::New(_) | Is::Left(_)));
            match all.last_mut() {
                Some((name, count)) if name == library => *count += new,
                _ => all.push((library.clone(), new)),
            }
        }
        if all.len() > 1 { all } else { Vec::new() }
    }

    /// Whether a song of this library in it (`None`: of none by name) is left out with it.
    pub fn is_out(&self, library: Option<&str>) -> bool {
        self.libraries.out.contains(library.unwrap_or(&self.name))
    }

    /// Whether an import passes over the song: its library is left out, and no playlist names it.
    fn passes(&self, library: Option<&str>, key: &str) -> bool {
        self.is_out(library) && !self.libraries.but.contains(key)
    }

    /// How many of its songs that can come are in libraries left out.
    pub fn passed_over(&self) -> usize {
        if self.libraries.out.is_empty() {
            return 0;
        }
        let out = |song: &&Listed| !matches!(song.is, Is::Out(_)) && self.is_out(song.library.as_deref());
        self.listed.iter().filter(out).count()
    }

    /// Leaves a library in it out, or takes it back in, and works out anew which songs are new: a
    /// song that is in another library of it too comes from there.
    pub fn leave_out(&mut self, library: &str, out: bool) {
        if out {
            self.libraries.out.insert(Arc::from(library));
        } else {
            self.libraries.out.remove(library);
        }
        self.new.clear();
        self.twice = 0;
        let mut seen = HashSet::new();
        for song in &mut self.listed {
            let (Is::New(hash) | Is::Twice(hash) | Is::Left(hash)) = song.is else { continue };
            song.is = if song.library.as_ref().is_some_and(|library| self.libraries.out.contains(library)) {
                Is::Left(hash)
            } else if seen.insert(hash) {
                self.new.push(hash);
                Is::New(hash)
            } else {
                self.twice += 1;
                Is::Twice(hash)
            };
        }
    }

    /// How many of its songs are new to the library.
    pub fn fresh(&self) -> usize {
        self.new.len()
    }

    /// Whether its songs can be chosen one by one: something to bring in, or left out to be named.
    pub fn can_choose(&self) -> bool {
        self.why.is_none() && !self.cloud && self.listed.len() > 1
    }

    /// Whether it can be ticked: read, and with something new (in a library left out, too).
    pub fn can_import(&self) -> bool {
        self.why.is_none() && !self.cloud && (self.fresh() > 0 || !self.libraries.out.is_empty())
    }
}

/// What was left out of a source, by library and by song ([`Card::ticks`]).
#[derive(Debug)]
pub struct Ticks {
    out: HashSet<Arc<str>>,
    without: HashSet<u64>,
}

/// What an import takes of one source.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// Its place among those found.
    pub source: usize,
    /// Its new songs, but for those unticked one by one.
    pub songs: bool,
    /// These playlists, and the songs they name whatever is ticked.
    pub lists: Vec<playlists_in::Found>,
}

/// How many songs new to the library these sources have together, a song new in two of them
/// counted once.
pub fn new_in<'a>(sources: impl Iterator<Item = &'a Source>) -> usize {
    let mut all: HashSet<u64> = HashSet::new();
    sources.for_each(|source| all.extend(source.new.iter().copied()));
    all.len()
}

/// The library a search compares what it finds with: the songs an import looks in (all but
/// the deleted and the app's own), and every id given out. Arcs of the songs, so it is made on
/// the window's thread at no cost; their keys are worked out on the search's thread.
#[derive(Clone, Default)]
pub struct Library {
    pub songs: Vec<Arc<Presentation>>,
    pub ids: HashSet<Uuid>,
    /// The files of its media bin.
    pub bin: load::Bin,
}

/// The hash a song's import key is known by.
pub fn key_hash(key: &(String, String)) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// What the library has, as a dry run looks a song up.
struct Known {
    /// (Changed as songs are looked up: those without words read before, and what their files hold.)
    songs: RefCell<load::Lookup>,
    ids: HashSet<Uuid>,
}

impl Known {
    fn of(library: &Library) -> Known {
        let songs = library.songs.iter().cloned().enumerate();
        Known { songs: RefCell::new(load::Lookup::new(songs, library.bin.clone())), ids: library.ids.clone() }
    }
}

/// A dry run's count of songs read for an import (each with the file it came from), against the
/// library and against one another: how many, how many are here already, how many are a song
/// before them over again (it comes in once), and the new ones' hashes. Only the hashes and the
/// titles are kept, never the songs.
#[derive(Default)]
struct Counted {
    all: usize,
    here: usize,
    twice: usize,
    /// How many are taken for the library's by the names of their files alone.
    by_name: usize,
    seen: HashSet<u64>,
    new: Vec<u64>,
    listed: Vec<Listed>,
}

impl Counted {
    /// Counts a song with the files it shows. Gives the hash the song is known by.
    fn count(
        &mut self,
        (song, files): (Presentation, load::Files),
        path: &Path,
        other_keys: &[(String, String)],
        known: &Known,
        until: &dyn Fn() -> bool,
    ) -> u64 {
        let song = load::as_imported(song, path);
        let mut songs = known.songs.borrow_mut();
        let settled = songs.settle(&song, &files, until);
        let hash = key_hash(&settled.key);
        self.all += 1;
        let others = || other_keys.iter().map(key_hash);
        if settled.at.is_some()
            || known.ids.contains(&song.id)
            || other_keys.iter().any(|key| songs.keys.contains_key(key))
        {
            self.here += 1;
            self.by_name += usize::from(settled.by_name);
            self.listed.push(Listed { title: song.title, is: Is::Here, library: None });
        } else if others().any(|key| self.seen.contains(&key)) || !self.seen.insert(hash) {
            self.twice += 1;
            self.listed.push(Listed { title: song.title, is: Is::Twice(hash), library: None });
        } else {
            self.new.push(hash);
            self.listed.push(Listed { title: song.title, is: Is::New(hash), library: None });
        }
        hash
    }

    /// The songs listed, library by library when they are in several: those that can't come first,
    /// to be seen, then all by their titles, small letters and capitals as one.
    fn by_title(&mut self) -> Vec<Listed> {
        let mut listed = std::mem::take(&mut self.listed);
        listed.sort_by_cached_key(|song| {
            (song.library.clone(), !matches!(song.is, Is::Out(_)), song.title.to_lowercase())
        });
        listed
    }
}

/// What a search's thread says, as it goes.
#[derive(Debug)]
pub enum Found {
    /// It is looking in this place now.
    Looking(PlaceName),
    /// Which libraries of ProPresenter's are there, said before the places are looked through.
    Libraries(which_library::Survey),
    Source(Box<Source>),
    /// It has ended, and how.
    Done(Ended),
}

/// A search under way: its messages, its stop, and its thread.
pub struct Search {
    /// Its number, so the messages of one stopped are never taken for a later one's.
    pub id: u64,
    stop: Arc<AtomicBool>,
    rx: Receiver<(u64, Found)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Search {
    /// Stops it at once: its thread stops at the next file it looks at, or the next song of the
    /// file it is reading.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Stops it, and gives its thread, for the next search to wait for: two searches never look
    /// at once.
    pub fn into_thread(mut self) -> Option<std::thread::JoinHandle<()>> {
        self.stop();
        self.thread.take()
    }

    /// What it has said since the last look. A thread that ended without saying how went
    /// wrong: the search ended as failed.
    pub fn said(&self) -> Vec<Found> {
        let mut said = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok((id, found)) if id == self.id => said.push(found),
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if !matches!(said.last(), Some(Found::Done(_))) {
                        said.push(Found::Done(Ended::Failed));
                    }
                    break;
                }
            }
        }
        said
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop();
    }
}

impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Search({})", self.id)
    }
}

/// Where a search looks: each place's name and its folders. A usual place has no folder on a
/// computer without it (no SoftProjector), or in a test copy without
/// `SOFTPRESENTER_FIND_SONGS_HOME`.
#[derive(Clone, Debug, PartialEq)]
pub struct Looked {
    pub name: PlaceName,
    pub folders: Vec<PathBuf>,
    /// SoftProjector's folder: looked in for songbooks only, not through.
    pub shallow: bool,
}

/// The places a search looks in: the usual ones, then the folders added.
pub fn places(added: &[PathBuf]) -> Vec<Looked> {
    let home = search_home();
    let mut places: Vec<Looked> = Usual::ALL
        .iter()
        .map(|usual| Looked {
            name: PlaceName::Usual(*usual),
            folders: home.as_ref().map(|home| usual_folders(*usual, home)).unwrap_or_default(),
            shallow: *usual == Usual::SoftProjector,
        })
        .collect();
    let its: Vec<PathBuf> = home.iter().flat_map(|home| usual_folders(Usual::OpenLp, home)).collect();
    if its.iter().any(|folder| folder.is_dir()) {
        places.push(Looked { name: PlaceName::Usual(Usual::OpenLp), folders: its, shallow: false });
    }
    places.extend(added.iter().map(|folder| Looked {
        name: PlaceName::Folder(folder_name(folder)),
        folders: vec![folder.clone()],
        shallow: false,
    }));
    places
}

/// Where ProPresenter's libraries are looked for: its own places on this computer, under the same
/// home folder as [`places`], and the folders added.
pub fn program_places(added: &[PathBuf]) -> Vec<which_library::Place> {
    let mut places = Vec::new();
    // The program runs on a Mac and on Windows only; a folder added may be a copy, anywhere.
    if cfg!(any(target_os = "macos", windows))
        && let Some(home) = search_home()
    {
        let support = if cfg!(windows) {
            let roaming = std::env::var_os("APPDATA").filter(|value| !value.is_empty() && !test_copy());
            roaming.map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from)
        } else {
            home.join("Library").join("Application Support")
        };
        let documents = usual_folders(Usual::Documents, &home);
        places = which_library::usual_places(&documents, Some(&support), cfg!(windows));
    }
    places.extend(
        added.iter().map(|folder| which_library::Place { folder: folder.clone(), holds: which_library::Holds::Chosen }),
    );
    places
}

/// A folder's name as the card says it: its last part (the whole path for a drive's top).
pub fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// True in a test copy: quiet, with a data folder of its own, or saving a picture.
fn test_copy() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    set("SOFTPRESENTER_QUIET")
        || set("SOFTPRESENTER_DATA")
        || std::env::vars_os().any(|(name, _)| name.to_string_lossy().starts_with("SOFTPRESENTER_CAPTURE"))
        || std::env::args().any(|word| word == "--capture-home")
}

/// The home folder the usual places are in: the person's own, or in a test copy only the one
/// `SOFTPRESENTER_FIND_SONGS_HOME` names (none without it).
fn search_home() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    // Testing aid: SOFTPRESENTER_FIND_SONGS_HOME=<folder> is the home folder a test copy's
    // search looks in (its Documents, Downloads and Desktop, and SoftProjector for
    // SoftProjector's folder). A test copy without it looks in no usual place, so it never reads
    // the owner's folders; folders added are still looked in.
    if test_copy() {
        return var("SOFTPRESENTER_FIND_SONGS_HOME");
    }
    var("HOME").or_else(|| var("USERPROFILE"))
}

/// A usual place's folders under a home folder, on this system.
fn usual_folders(usual: Usual, home: &Path) -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    // A test's home folder holds each place under its plain name.
    if test_copy() {
        return vec![match usual {
            Usual::Documents => home.join("Documents"),
            Usual::Downloads => home.join("Downloads"),
            Usual::Desktop => home.join("Desktop"),
            Usual::SoftProjector => home.join("SoftProjector"),
            Usual::OpenLp => home.join("OpenLP"),
        }];
    }
    let own = |name: &str, xdg: &str| -> Vec<PathBuf> {
        let mut folders = Vec::new();
        if cfg!(target_os = "linux")
            && let Some(folder) = xdg_folder(home, xdg)
        {
            folders.push(folder);
        }
        folders.push(home.join(name));
        // Programs every user of a Windows computer shares keep theirs in its Public Documents.
        if cfg!(windows)
            && name == "Documents"
            && let Some(public) = var("PUBLIC")
        {
            folders.push(public.join(name));
        }
        // On Windows, OneDrive may keep Documents and Desktop in a folder of its own.
        if cfg!(windows)
            && let Some(one_drive) = var("OneDrive")
        {
            folders.push(one_drive.join(name));
        }
        folders.dedup();
        folders
    };
    match usual {
        Usual::Documents => own("Documents", "XDG_DOCUMENTS_DIR"),
        Usual::Downloads => own("Downloads", "XDG_DOWNLOAD_DIR"),
        Usual::Desktop => own("Desktop", "XDG_DESKTOP_DIR"),
        Usual::SoftProjector => softprojector_folders(home),
        // Its folder of data is this one, or in it ("data" on Windows). Somebody who moved it adds it.
        Usual::OpenLp if cfg!(windows) => {
            let roaming = var("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
            vec![roaming.join("openlp")]
        }
        Usual::OpenLp if cfg!(target_os = "macos") => vec![home.join("Library/Application Support/openlp")],
        Usual::OpenLp => vec![home.join(".local/share/openlp")],
    }
}

/// A folder the Linux desktop names in `~/.config/user-dirs.dirs` (`XDG_DOCUMENTS_DIR="$HOME/Документы"`).
fn xdg_folder(home: &Path, name: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).ok()?;
    let line = text.lines().find(|line| line.trim_start().starts_with(&format!("{name}=")))?;
    let value = line.split_once('=')?.1.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path != home).then_some(path)
}

/// Where SoftProjector keeps its database on this system: beside its program (its Qt 5 builds
/// keep `spData.sqlite` in the program's own folder), which on Windows may have been moved to
/// the user's VirtualStore, or in ProgramData (older builds); its songbooks are often saved
/// there too.
fn softprojector_folders(home: &Path) -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    // The folders in `parent` whose names start with SoftProjector's, in any case.
    let named_in = |parent: &Path, ending: &str| -> Vec<PathBuf> {
        let Ok(entries) = std::fs::read_dir(parent) else { return Vec::new() };
        let mut found: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                name.starts_with("softprojector") && name.ends_with(ending)
            })
            .map(|entry| entry.path())
            .collect();
        found.sort();
        found
    };
    let mut folders = Vec::new();
    if cfg!(target_os = "macos") {
        for applications in [PathBuf::from("/Applications"), home.join("Applications")] {
            folders.extend(named_in(&applications, ".app").into_iter().map(|app| app.join("Contents/MacOS")));
        }
    } else if cfg!(windows) {
        folders.extend(var("ProgramData").map(|data| data.join("SoftProjector")));
        folders.extend(var("PUBLIC").map(|public| public.join("SoftProjector")));
        for programs in [var("ProgramFiles"), var("ProgramFiles(x86)")].into_iter().flatten() {
            folders.extend(named_in(&programs, ""));
        }
        if let Some(local) = var("LOCALAPPDATA") {
            for programs in ["Program Files", "Program Files (x86)"] {
                folders.extend(named_in(&local.join("VirtualStore").join(programs), ""));
            }
        }
    } else {
        for folder in
            ["/opt/softprojector", "/opt/SoftProjector", "/usr/share/softprojector", "/usr/local/share/softprojector"]
        {
            folders.push(PathBuf::from(folder));
        }
        folders.push(home.join("softprojector"));
        folders.push(home.join("SoftProjector"));
        folders.push(PathBuf::from("/usr/bin"));
        folders.push(PathBuf::from("/usr/local/bin"));
    }
    folders.retain(|folder| folder.is_dir());
    folders.dedup();
    folders
}

/// The folders a search never lists: the app's own library and data folder (wherever it is
/// kept now, and where a Mac kept it before), and any folder marked as SoftPresenter's library.
pub fn never_listed() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = crate::bible_store::data_dir().into_iter().collect();
    if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from) {
        folders.push(crate::library_folder::new_place(&home));
        folders.push(crate::library_folder::old_place(&home));
    }
    folders.into_iter().map(|folder| folder.canonicalize().unwrap_or(folder)).collect()
}

/// Starts a search of these places on a thread of its own, once the thread of the search before
/// (`after`, if it is still stopping) has ended. It says first which of ProPresenter's libraries
/// are in `programs`. `wake` is called after each thing it says, so the app looks at once.
pub fn start(
    id: u64,
    places: Vec<Looked>,
    programs: which_library::Asked,
    library: Library,
    skip: Vec<PathBuf>,
    after: Option<std::thread::JoinHandle<()>>,
    wake: impl Fn() + Send + 'static,
) -> Result<Search, String> {
    let search = Begin { id, places, programs, library, skip, limits: Limits::NORMAL, after, marks };
    start_with(Arc::new(AtomicBool::new(false)), search, wake)
}

/// What a search is to do.
struct Begin {
    id: u64,
    places: Vec<Looked>,
    programs: which_library::Asked,
    library: Library,
    skip: Vec<PathBuf>,
    limits: Limits,
    after: Option<std::thread::JoinHandle<()>>,
    /// What the system says of a file or folder ([`marks`]; tests give their own).
    marks: fn(&std::fs::DirEntry) -> Marks,
}

/// [`start`], with the stop given.
fn start_with(stop: Arc<AtomicBool>, begin: Begin, wake: impl Fn() + Send + 'static) -> Result<Search, String> {
    let (tx, rx) = channel();
    let stopped = stop.clone();
    let id = begin.id;
    let thread = std::thread::Builder::new()
        .name("find songs".to_owned())
        .spawn(move || {
            let Begin { id, places, programs, library, skip, limits, after, marks } = begin;
            // The search before has stopped looking, and its thread ends at once.
            if let Some(before) = after {
                let _ = before.join();
            }
            // A panic in reading a file (ours, or a library's) ends the search as failed, never
            // the app, and never as if it had looked everywhere.
            let began = Instant::now();
            let walked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let survey = which_library::look_apart(programs, marks, &stopped, which_library::WAIT);
                if !survey.is_empty() {
                    let _ = tx.send((id, Found::Libraries(survey.clone())));
                    wake();
                }
                let known = Known::of(&library);
                let mut walk = Walk::new(&stopped, &known, &skip, &tx, id, limits, &wake);
                walk.marks = marks;
                walk.survey = survey;
                for place in &places {
                    walk.place(place);
                }
                (walk.ended(), walk.entries)
            }));
            let (ended, entries) = walked.unwrap_or((Ended::Failed, 0));
            let _ = tx.send((id, Found::Done(ended)));
            wake();
            let took = began.elapsed().as_millis();
            let said = match ended {
                // How far it got went with the panic, which the log has above this.
                Ended::Failed => format!("went wrong after {took} ms (the panic above says where)"),
                Ended::Everywhere => format!("looked at {entries} files and folders in {took} ms"),
                ended => format!("looked at {entries} files and folders in {took} ms (ended: {})", ended.english()),
            };
            crate::applog::event("find", &said);
        })
        .map_err(|e| e.to_string())?;
    Ok(Search { id, stop, rx, thread: Some(thread) })
}

/// One search's walk through its places.
struct Walk<'a> {
    stop: &'a AtomicBool,
    known: &'a Known,
    skip: &'a [PathBuf],
    tx: &'a Sender<(u64, Found)>,
    id: u64,
    wake: &'a dyn Fn(),
    began: Instant,
    limits: Limits,
    /// The limit that kept it from looking at more; `Everywhere` when none did.
    held: std::cell::Cell<Ended>,
    entries: usize,
    /// The folders looked in already (a folder added inside Documents is looked in once).
    walked: HashSet<PathBuf>,
    /// What the libraries listed have, so nothing of them is listed again.
    libraries: load::library::Claimed,
    /// The room the playlists found so far take, over all the libraries.
    lists: RefCell<Room>,
    /// Each folder's look takes this much longer (`SOFTPRESENTER_FIND_SONGS_SLOW`).
    slow: Duration,
    marks: fn(&std::fs::DirEntry) -> Marks,
    /// The libraries of ProPresenter's found, so songs in one left behind say so.
    survey: which_library::Survey,
    /// How many sources it has listed, and after how many it goes wrong
    /// (`SOFTPRESENTER_FIND_SONGS_FAIL`).
    listed: std::cell::Cell<usize>,
    fail_after: Option<usize>,
}

/// Testing aid: SOFTPRESENTER_FIND_SONGS_SLOW=<ms> makes each folder a search looks in, and
/// each song an import of what it found reads, take that many milliseconds longer, so a picture
/// can catch the card while it looks and while it brings songs in. Only in a test copy.
pub fn slow() -> Duration {
    crate::testing_aids::var("SOFTPRESENTER_FIND_SONGS_SLOW")
        .and_then(|ms| ms.parse().ok())
        .map(Duration::from_millis)
        .unwrap_or_default()
}

impl<'a> Walk<'a> {
    fn new(
        stop: &'a AtomicBool,
        known: &'a Known,
        skip: &'a [PathBuf],
        tx: &'a Sender<(u64, Found)>,
        id: u64,
        limits: Limits,
        wake: &'a dyn Fn(),
    ) -> Walk<'a> {
        Walk {
            stop,
            known,
            skip,
            tx,
            id,
            wake,
            began: Instant::now(),
            limits,
            held: std::cell::Cell::default(),
            entries: 0,
            walked: HashSet::new(),
            libraries: load::library::Claimed::default(),
            lists: RefCell::new(Room::for_lists(limits.lists)),
            slow: slow(),
            marks,
            survey: which_library::Survey::default(),
            listed: std::cell::Cell::new(0),
            fail_after: fail_after(),
        }
    }

    /// Whether to look no further: stopped, or past a limit. Asked before each place and folder, and
    /// as a folder is listed. What a listed folder has is read to its end, however long that takes.
    fn cut(&self) -> bool {
        if self.entries >= self.limits.entries {
            self.held.set(Ended::TooMany);
        } else if self.began.elapsed() >= self.limits.time {
            self.held.set(Ended::TooLong);
        }
        self.ended() != Ended::Everywhere
    }

    /// Whether the person stopped it. Asked between files, and between the songs of a file being read.
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// How it has ended so far: `Everywhere` while it may go on.
    fn ended(&self) -> Ended {
        if self.stopped() { Ended::Stopped } else { self.held.get() }
    }

    fn say(&self, found: Found) {
        let source = matches!(found, Found::Source(_));
        let _ = self.tx.send((self.id, found));
        (self.wake)();
        if source {
            self.listed.set(self.listed.get() + 1);
            if self.fail_after.is_some_and(|after| self.listed.get() >= after) {
                panic!("SOFTPRESENTER_FIND_SONGS_FAIL: the search goes wrong, as a test asked");
            }
        }
    }

    fn place(&mut self, place: &Looked) {
        if self.cut() {
            return;
        }
        self.say(Found::Looking(place.name.clone()));
        for folder in &place.folders {
            let root = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            let at = Where { place: place.name.clone(), parts: Vec::new() };
            match self.folder(&root, &at, 0, place.shallow) {
                Ok(()) => {}
                // A place that isn't there is nothing found; one the system keeps closed is said.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => self.say(Found::Source(Box::new(Source {
                    name: String::new(),
                    kind: Kind::Place,
                    from: None,
                    place: at,
                    path: folder.clone(),
                    read: Read::Nothing,
                    songs: 0,
                    here: 0,
                    by_name: 0,
                    twice: 0,
                    why: Some(not_allowed(&e)),
                    caution: None,
                    said: Vec::new(),
                    cloud: false,
                    new: Vec::new(),
                    listed: Vec::new(),
                    playlists: Vec::new(),
                    left: Vec::new(),
                    libraries: Libraries::default(),
                }))),
            }
        }
    }

    /// Songs of a library with a newer one beside it say so first, as it matters most.
    fn say_older(&self, source: &mut Source, dir: &Path) {
        let Some(older) = self.survey.caution_for(dir) else { return };
        source.caution = Some(match source.caution.take() {
            Some(also) => format!("{older}. {also}"),
            None => older,
        });
    }

    /// The libraries that a place's folder, or one in it, is as a whole. A usual place is none, but
    /// for a program's own: what else is in Documents would never be listed.
    fn libraries_of(&self, dir: &Path, at: &Where, depth: usize, shallow: bool) -> Vec<load::library::Kind> {
        let may_be = matches!(at.place, PlaceName::Folder(_) | PlaceName::Usual(Usual::OpenLp));
        if !shallow && (depth > 0 || may_be) { load::library::kinds(dir) } else { Vec::new() }
    }

    /// Looks in a folder: whether it is one library as a whole, and nothing in it is listed by
    /// itself then; else its songbooks, the folder itself as a library or folder of song files,
    /// then the folders in it. `at` is where it is; `shallow` looks for songbooks only, in it
    /// alone. An error only for a folder that couldn't be read.
    fn folder(&mut self, dir: &Path, at: &Where, depth: usize, shallow: bool) -> std::io::Result<()> {
        if self.cut() || !self.walked.insert(dir.to_path_buf()) {
            return Ok(());
        }
        if self.skip.iter().any(|skip| skip == dir) || self.libraries.has(dir) {
            return Ok(());
        }
        if !self.slow.is_zero() {
            std::thread::sleep(self.slow);
        }
        // Each entry is counted as it is listed, and the listing stops at the most a search looks
        // at, so a folder of millions is never all held and sorted.
        let mut entries: Vec<std::fs::DirEntry> = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            self.entries += 1;
            if self.cut() {
                return Ok(());
            }
            if let Ok(entry) = entry {
                entries.push(entry);
            }
        }
        entries.sort_by_key(|entry| entry.file_name());
        // A cache (a build's, say) or SoftPresenter's own library: nothing in it is listed.
        let marked = |name: &str| name == "CACHEDIR.TAG" || name == crate::library_folder::MARKER;
        if entries.iter().any(|entry| marked(&entry.file_name().to_string_lossy())) {
            return Ok(());
        }
        let kinds = self.libraries.new_kinds(dir, self.libraries_of(dir, at, depth, shallow));
        if !kinds.is_empty() {
            // What its libraries have is listed by nobody else; what else is there is looked through as in
            // any folder.
            self.libraries.add(dir, &kinds);
            for kind in kinds {
                if let Ok(mut source) =
                    library_source(dir, at, (Kind::Folder, kind), self.known, &self.lists, &|| self.stopped())
                {
                    self.say_older(&mut source, dir);
                    self.say(Found::Source(Box::new(source)));
                }
            }
            if self.libraries.has(dir) {
                return Ok(());
            }
        }
        let (mut books, mut documents, mut lyrics, mut texts, mut inside) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // Files only in the cloud, never opened (opening one downloads it): songbooks, and how
        // many song files and whether a song document is among them.
        let (mut cloud_books, mut cloud_files, mut cloud_documents) = (Vec::new(), 0, false);
        for entry in &entries {
            if self.stopped() {
                return Ok(());
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            // Never through a link: it may lead anywhere. On Windows the system counts every
            // name surrogate (a symbolic link, a junction, a mounted drive) as one; a cloud
            // placeholder is no link, and a OneDrive folder is looked through.
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                // A folder Windows marks hidden is passed over, as one named with a dot is.
                if !shallow && !passed_over(&name) && !(self.marks)(entry).hidden {
                    inside.push((path, name));
                }
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            // Only by its name first: the system is asked about the files that may hold songs.
            let Some(ending) = ending_of(&path, shallow) else { continue };
            if self.libraries.has(&path) {
                continue;
            }
            let mut marks = (self.marks)(entry);
            if marks.hidden {
                continue;
            }
            // Of a library kept in two files, neither is read when the other is in the cloud.
            if load::song_pair::is_one(&path)
                && let Some(words) = load::song_pair::words_file(&path)
            {
                // By its name as the disk has it, which may be in other letters.
                let named = |name: &std::ffi::OsStr| name.to_string_lossy().to_lowercase();
                let words = words.file_name().map(named);
                let other = entries.iter().find(|other| Some(named(&other.file_name())) == words);
                if other.is_some_and(|other| other.file_type().is_ok_and(|kind| kind.is_symlink())) {
                    continue;
                }
                marks.cloud |= other.is_some_and(|other| (self.marks)(other).cloud);
            }
            if marks.cloud {
                match ending {
                    // A zip, or any program's database, may be no songbook: not said.
                    Ending::Songbook
                        if !has_ending(&path, "zip")
                            && (listed_unread(&path) || load::verse_library::is_named(&path)) =>
                    {
                        cloud_books.push(path);
                    }
                    Ending::Document => (cloud_files, cloud_documents) = (cloud_files + 1, true),
                    Ending::Lyrics => cloud_files += 1,
                    // Text is a song only when its words read as one: not said.
                    _ => {}
                }
                continue;
            }
            match ending {
                Ending::Songbook if is_songbook_file(&path) => books.push(path),
                Ending::Songbook => {}
                Ending::Document => documents.push(path),
                Ending::Lyrics => lyrics.push(path),
                Ending::Text => texts.push(path),
            }
        }
        for book in cloud_books {
            let name = book.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            self.say(Found::Source(Box::new(Source {
                name,
                kind: if load::library::named_from(&book).is_some() { Kind::Folder } else { Kind::Songbook },
                from: load::library::named_from(&book),
                place: at.clone(),
                path: book,
                read: Read::Nothing,
                songs: 0,
                here: 0,
                by_name: 0,
                twice: 0,
                why: None,
                caution: None,
                said: Vec::new(),
                cloud: true,
                new: Vec::new(),
                listed: Vec::new(),
                playlists: Vec::new(),
                left: Vec::new(),
                libraries: Libraries::default(),
            })));
        }
        // A file being read when the search is stopped is left part way, and nothing of it is listed.
        let until = || self.stopped();
        for book in books {
            let Ok(sources) = songbook_sources(&book, at, self.known, &self.lists, &until) else { return Ok(()) };
            for source in sources {
                self.say(Found::Source(Box::new(source)));
            }
        }
        let files = Files { documents, lyrics, texts, cloud: cloud_files, cloud_documents };
        let Ok(found) = folder_source(dir, at, files, self.known, &until) else { return Ok(()) };
        if let Some(mut source) = found {
            if source.kind == Kind::Library {
                self.say_older(&mut source, dir);
            }
            self.say(Found::Source(Box::new(source)));
        }
        if depth < MOST_DEPTH {
            for (folder, name) in inside {
                let mut deeper = at.clone();
                deeper.parts.push(name);
                // A folder inside that can't be read is passed over.
                let _ = self.folder(&folder, &deeper, depth + 1, false);
            }
        }
        Ok(())
    }
}

/// Why a place couldn't be looked in, in the card's words.
pub(crate) fn not_allowed(e: &std::io::Error) -> load::Why {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return load::Why::NotAllowed;
    }
    load::Why::System(e.to_string())
}

/// Whether a folder is passed over by its name: another program's store, a cache, or a bundle.
pub(crate) fn passed_over(name: &str) -> bool {
    if PASSED_OVER.iter().any(|over| over.eq_ignore_ascii_case(name)) {
        return true;
    }
    Path::new(name).extension().is_some_and(|ending| BUNDLES.iter().any(|bundle| ending.eq_ignore_ascii_case(bundle)))
}

/// What a file may hold, by its name alone.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ending {
    /// `.sps`, `.sqlite`, `.zip` or `.qsp`, or the `Songs.db` of a pair of databases.
    Songbook,
    /// A song document (`.pro`).
    Document,
    /// A ChordPro or lyric file, or SoftPresenter's own.
    Lyrics,
    /// Plain text, a song only when its words read as one.
    Text,
}

/// What a file may hold, by its name (`shallow`: songbooks only).
fn ending_of(path: &Path, shallow: bool) -> Option<Ending> {
    if ["sps", "sqlite", "zip", load::SONG_PACK_ENDING].iter().any(|ending| has_ending(path, ending))
        || load::song_pair::is_library(path)
    {
        return Some(Ending::Songbook);
    }
    if shallow {
        return None;
    }
    if load::is_song_document(path) {
        Some(Ending::Document)
    } else if load::is_lyrics_file(path) || load::is_song_file(path) {
        Some(Ending::Lyrics)
    } else if load::is_plain_text(path) {
        Some(Ending::Text)
    } else {
        None
    }
}

fn has_ending(path: &Path, ending: &str) -> bool {
    path.extension().is_some_and(|have| have.eq_ignore_ascii_case(ending))
}

/// What the system says of a file or folder, without opening it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Marks {
    /// Windows marks it hidden.
    pub hidden: bool,
    /// Its data is only in the cloud: iCloud Drive's "dataless" file on a Mac, a OneDrive
    /// placeholder on Windows. Reading it would download it.
    pub cloud: bool,
}

/// What the system says of an entry of a folder ([`system_marks`]); in a test copy with
/// `SOFTPRESENTER_FIND_SONGS_CLOUD`, a file whose name holds one of its words is only in the
/// cloud.
pub(crate) fn marks(entry: &std::fs::DirEntry) -> Marks {
    let marks = system_marks(entry);
    let name = entry.file_name().to_string_lossy().into_owned();
    if cloud_words().iter().any(|word| name.contains(word.as_str())) { Marks { cloud: true, ..marks } } else { marks }
}

/// Whether a file's data is only in the cloud, told without opening it (opening would fetch it).
pub(crate) fn only_in_cloud(path: &Path) -> bool {
    let named = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    if cloud_words().iter().any(|word| named.contains(word.as_str())) {
        return true;
    }
    std::fs::metadata(path).is_ok_and(|meta| marks_of(&meta).cloud)
}

/// Testing aid: SOFTPRESENTER_FIND_SONGS_CLOUD=<words, by commas> makes a test copy's search
/// take a file whose name holds one of the words as only in the cloud, as iCloud Drive or
/// OneDrive keeps one (nothing on this computer can make one), so a picture can show the card's
/// rows for such files. Only in a test copy.
fn cloud_words() -> &'static [String] {
    static WORDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| {
        let words = crate::testing_aids::var("SOFTPRESENTER_FIND_SONGS_CLOUD").unwrap_or_default();
        words.split(',').map(str::trim).filter(|word| !word.is_empty()).map(str::to_owned).collect()
    })
}

/// Testing aid: SOFTPRESENTER_FIND_SONGS_FAIL=<n> makes a test copy's search thread panic once it
/// has listed n sources, so a picture can show a search that went wrong. Only in a test copy.
fn fail_after() -> Option<usize> {
    crate::testing_aids::var("SOFTPRESENTER_FIND_SONGS_FAIL")?.parse().ok()
}

/// What the system says of an entry of a folder: on Windows, from the folder's own listing; on
/// a Mac, from the file's flags, asked without following a link or opening the file.
fn system_marks(entry: &std::fs::DirEntry) -> Marks {
    entry.metadata().map(|meta| marks_of(&meta)).unwrap_or_default()
}

/// What a file's own record says of it.
fn marks_of(meta: &std::fs::Metadata) -> Marks {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        windows_marks(meta.file_attributes())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        Marks { hidden: false, cloud: mac_dataless(meta.st_flags()) }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = meta;
        Marks::default()
    }
}

/// A file's Windows attributes (`FILE_ATTRIBUTE_*`, winnt.h): hidden; and a cloud placeholder
/// whose data isn't on the computer: offline, or fetched when it is opened or read. A file
/// OneDrive keeps on the computer is a reparse point too, with none of those, and is read.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_marks(attributes: u32) -> Marks {
    const HIDDEN: u32 = 0x2;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    Marks {
        hidden: attributes & HIDDEN != 0,
        cloud: attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0,
    }
}

/// Whether a Mac's file flags (`st_flags`) say its data is in the cloud: `SF_DATALESS`, as
/// sys/stat.h defines it.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn mac_dataless(flags: u32) -> bool {
    const SF_DATALESS: u32 = 0x4000_0000;
    flags & SF_DATALESS != 0
}

/// Whether a file may be a songbook: `.sps`, `.sqlite`, zips that list one, and song packs.
fn is_songbook_file(path: &Path) -> bool {
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        "sps" | "sqlite" => true,
        "db" => load::song_pair::is_library(path),
        // Only a zip's list of names is read, and only for a zip small enough to be one.
        "zip" => load::is_songbook(path),
        load::SONG_PACK_ENDING => !load::library::kinds(path).is_empty(),
        _ => false,
    }
}

/// Whether a songbook file that can't be read is listed: always, but for a `.sqlite` other than
/// SoftProjector's own database, which may be any program's.
fn listed_unread(path: &Path) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    !name.ends_with(".sqlite") || name == "spdata.sqlite"
}

/// The sources in a songbook file, read through the import's own reader: one for each songbook
/// in it (a database holds several), or one saying why it couldn't be read. `Cut` when `until`
/// said to stop part way.
fn songbook_sources(
    path: &Path,
    place: &Where,
    known: &Known,
    lists: &RefCell<Room>,
    until: &dyn Fn() -> bool,
) -> Result<Vec<Source>, Cut> {
    if load::song_pair::is_one(path) {
        let kind = (Kind::Database, load::library::Kind::PAIR);
        return library_source(path, place, kind, known, lists, until).map(|source| vec![source]);
    }
    if let Some(kind) = load::library::kinds(path).first() {
        return library_source(path, place, (Kind::Folder, *kind), known, lists, until).map(|source| vec![source]);
    }
    let file_name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    // Songs naming no songbook are named after the file: SoftProjector's own database's are its
    // songs, so they are SoftProjector's.
    let stem = if file_name.eq_ignore_ascii_case("spData.sqlite") {
        "SoftProjector".to_owned()
    } else {
        path.file_stem().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    };
    let base = |name: String, book: Option<String>| Source {
        name,
        kind: Kind::Songbook,
        from: None,
        place: place.clone(),
        path: path.to_owned(),
        read: Read::Songbook { file: path.to_owned(), book },
        songs: 0,
        here: 0,
        by_name: 0,
        twice: 0,
        why: None,
        caution: None,
        said: Vec::new(),
        cloud: false,
        new: Vec::new(),
        listed: Vec::new(),
        playlists: Vec::new(),
        left: Vec::new(),
        libraries: Libraries::default(),
    };
    // Each songbook in it, in the order its songs come (looked up by name: a database may name
    // thousands), each song counted as it is made and let go, so the file's songs are never all
    // held at once.
    let mut books: Vec<(Option<String>, Counted)> = Vec::new();
    let mut by_name: HashMap<Option<String>, usize> = HashMap::new();
    let read = load::read_songbook_file_each(path, until, &mut |song, name| {
        let at = *by_name.entry(name.clone()).or_insert_with(|| {
            books.push((name, Counted::default()));
            books.len() - 1
        });
        books[at].1.count((song, load::Files::Untold), path, &[], known, until);
    });
    if until() {
        return Err(Cut);
    }
    match read {
        Ok(cautions) => {
            let said = rows_cautions(cautions, books.len());
            Ok(books
                .into_iter()
                .zip(said)
                .map(|((name, mut counted), caution)| Source {
                    listed: counted.by_title(),
                    songs: counted.all,
                    here: counted.here,
                    by_name: counted.by_name,
                    twice: counted.twice,
                    new: counted.new,
                    caution,
                    ..base(name.clone().unwrap_or_else(|| stem.clone()), name)
                })
                .collect())
        }
        Err(refused) if listed_unread(path) => {
            crate::applog::event("find", &unread_line(path, &refused.why));
            Ok(vec![Source { why: Some(refused.why), read: Read::Nothing, ..base(file_name, None) }])
        }
        Err(_) => Ok(Vec::new()),
    }
}

/// Another program's library, the file or folder at `path`, by the reader of its kind (`by`), read
/// as [`songbook_sources`] reads a songbook, with the songs that can't come and why. Its playlists are
/// kept when `lists` has room for them all; when it hasn't, none is, and that is said.
fn library_source(
    path: &Path,
    place: &Where,
    (kind, by): (Kind, load::library::Kind),
    known: &Known,
    lists: &RefCell<Room>,
    until: &dyn Fn() -> bool,
) -> Result<Source, Cut> {
    let mut counted = Counted::default();
    let name = named_by_file(path, kind).unwrap_or_else(|| library_name(place, kind));
    // As its songs come in: one in no library by name goes into the source's own.
    let library_of = |library: Option<&str>| -> Option<Arc<str>> { Some(Arc::from(library.unwrap_or(&name))) };
    let (mut out, mut said) = (0, Vec::new());
    // Its songs by their keys there, for its playlists, which come after them.
    let mut keys: HashMap<String, (u64, Option<Arc<str>>)> = HashMap::new();
    let mut named = Vec::new();
    let (mut playlists, mut left): (Vec<playlists_in::Found>, Vec<LeftBehind>) = Default::default();
    let (before, mut full) = (lists.borrow().held(), false);
    let read = by.read_each(path, until, &mut |carried| match carried {
        Carried::Song(stored) => {
            stored.left.into_iter().for_each(|kind| load::add_left(&mut left, kind));
            match stored.song {
                Ok(song) => {
                    let files = load::Files::Carried(&stored.behind, &stored.boxes);
                    let hash = counted.count((song, files), path, &[], known, until);
                    let library = library_of(stored.library.as_deref());
                    if let Some(listed) = counted.listed.last_mut() {
                        listed.library.clone_from(&library);
                    }
                    keys.insert(stored.key, (hash, library));
                }
                Err(why) => {
                    out += 1;
                    counted.listed.push(Listed {
                        title: load::song_pair::title_words(&stored.title),
                        is: Is::Out(why),
                        library: library_of(stored.library.as_deref()),
                    });
                }
            }
        }
        Carried::Said(what) => said.push(what),
        Carried::Playlist(_) if full => {}
        Carried::Playlist(list) => {
            let (found, from) = found_playlist(list, &keys, &counted);
            let holds = playlists_in::held(&found) + from.len() * size_of::<(usize, u64, Arc<str>)>();
            if lists.borrow_mut().takes(holds) {
                named.extend(from.into_iter().map(|(song, library)| (playlists.len(), song, library)));
                playlists.push(found);
            } else {
                full = true;
                (playlists, named) = (Vec::new(), Vec::new());
            }
        }
        Carried::Left(behind) => load::add_left(&mut left, behind),
        // Not taken in yet: the report says how many there are.
        Carried::Media(file) => leave(&mut left, LeftKind::Media, file.name),
        Carried::Look(look) => leave(&mut left, LeftKind::Looks, look.name),
    });
    if until() {
        return Err(Cut);
    }
    if full {
        lists.borrow_mut().back_to(before);
        let why = NotRead::Reader(sp_model::Reason::PlaylistsTooLarge);
        said.push(Said::PlaylistsUnread { file: by.lists_file(path), why });
    }
    let why = match read {
        Err(refused) => Some(refused.why),
        Ok(()) if counted.all == 0 && out == 0 => Some(load::Why::NoSongs),
        Ok(()) => None,
    };
    if let Some(why) = &why {
        crate::applog::event("find", &unread_line(path, why));
    }
    let caution = (out > 0 && why.is_none()).then(|| {
        tn(
            "settings.find.caution.out",
            out,
            "{n} song there can\u{2019}t come in: Choose Songs\u{2026} says why",
            "{n} songs there can\u{2019}t come in: Choose Songs\u{2026} says why",
            &[],
        )
    });
    Ok(Source {
        name,
        kind,
        from: by.from(),
        place: place.clone(),
        path: path.to_owned(),
        read: if why.is_some() { Read::Nothing } else { Read::Library { at: path.to_owned(), kind: by } },
        songs: counted.all,
        here: counted.here,
        by_name: counted.by_name,
        twice: counted.twice,
        why,
        caution,
        said,
        cloud: false,
        listed: counted.by_title(),
        new: counted.new,
        playlists,
        left,
        libraries: Libraries { named, ..Libraries::default() },
    })
}

/// A playlist as the look before knows it: which of its songs are new, and how many aren't there.
/// With the new ones, each with the library the playlist takes it from.
fn found_playlist(
    list: sp_model::carried::CarriedPlaylist,
    keys: &HashMap<String, (u64, Option<Arc<str>>)>,
    counted: &Counted,
) -> (playlists_in::Found, Vec<(u64, Arc<str>)>) {
    let (mut new, mut missing, mut had) = (Vec::new(), 0, HashSet::new());
    let (mut from, mut taken) = (Vec::new(), HashSet::new());
    for item in &list.items {
        let sp_model::carried::CarriedItem::Song { key, .. } = item else { continue };
        match keys.get(key) {
            Some((song, library)) if counted.seen.contains(song) => {
                new.extend(had.insert(*song).then_some(*song));
                let one = library.clone().map(|library| (*song, library));
                from.extend(one.filter(|one| taken.insert(one.clone())));
            }
            Some(_) => {}
            None => missing += 1,
        }
    }
    (playlists_in::Found { list: Arc::new(list), new, missing }, from)
}

/// One more thing of this kind that stays behind, by name the first few.
fn leave(left: &mut Vec<LeftBehind>, kind: LeftKind, name: String) {
    const NAMED: usize = 10;
    match left.iter_mut().find(|behind| behind.kind == kind) {
        Some(behind) => {
            behind.count += 1;
            behind.names.extend((behind.names.len() < NAMED).then_some(name));
        }
        None => left.push(LeftBehind { kind, count: 1, names: vec![name] }),
    }
}

/// What another program's library is called: the folder it is in, or is, passing over those that
/// only say what is in them ("…\First Church\v6.1\Databases\Data" is First Church); Songs, as its
/// file, when no folder says more. One that is itself a folder somebody added has that one's name.
fn library_name(place: &Where, kind: Kind) -> String {
    let itself = match &place.place {
        PlaceName::Folder(name) if kind == Kind::Folder => Some(name.clone()),
        PlaceName::Usual(Usual::OpenLp) => Some("OpenLP".to_owned()),
        _ => None,
    };
    let named = place.parts.iter().rev().chain(&itself).find(|name| !says_nothing(name));
    named.cloned().unwrap_or_else(|| "Songs".to_owned())
}

/// Whether a folder's or file's name only says what is in it, not whose it is.
pub(crate) fn says_nothing(name: &str) -> bool {
    let lower = name.to_lowercase();
    let version = lower.strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    version || ["data", "databases", "default", "songs"].contains(&lower.as_str())
}

/// The name a library that is one file has from it, when that says whose it is.
fn named_by_file(path: &Path, kind: Kind) -> Option<String> {
    let is_one = kind == Kind::Folder && path.is_file();
    let name = path.file_stem().filter(|_| is_one)?.to_string_lossy().into_owned();
    (!says_nothing(&name)).then_some(name)
}

/// What the log says of a songbook found that couldn't be read: its ending, size and what it
/// looks like, never its name (the search comes across files nobody chose), and why, in English
/// whatever the window speaks.
fn unread_line(path: &Path, why: &load::Why) -> String {
    let ending = path.extension().map_or_else(String::new, |ending| format!(".{} ", ending.to_string_lossy()));
    let kind = crate::applog::file_kind::of(path).map_or_else(String::new, |kind| format!(" ({kind})"));
    format!("a {ending}file it found couldn't be read{kind}: {}", why.english())
}

/// What the rows of a file of `count` songbooks say of it, first to last: what is about the
/// whole file (copied while it was open) once, on the first row, worded for the file's
/// libraries when it has more than one; the rest on each row.
fn rows_cautions(cautions: Vec<load::Caution>, count: usize) -> Vec<Option<String>> {
    let (whole, each): (Vec<_>, Vec<_>) = cautions.into_iter().partition(|caution| caution.whole_file);
    let whole: Vec<String> = whole
        .into_iter()
        .map(|caution| {
            if count > 1 {
                tn(
                    "settings.find.caution.unsaved_file",
                    count as u64,
                    "Copied while it was open in SoftProjector: the latest changes to this file\u{2019}s {n} library may be missing",
                    "Copied while it was open in SoftProjector: the latest changes to this file\u{2019}s {n} libraries may be missing",
                    &[],
                )
            } else {
                caution.short
            }
        })
        .collect();
    let each: Vec<String> = each.into_iter().map(|caution| caution.short).collect();
    (0..count)
        .map(|at| {
            let said: Vec<&str> = whole.iter().filter(|_| at == 0).chain(&each).map(String::as_str).collect();
            (!said.is_empty()).then(|| said.join(" "))
        })
        .collect()
}

/// The files of a folder that may hold songs, by what they are, and how many song files (and
/// whether a song document among them) are only in the cloud.
struct Files {
    documents: Vec<PathBuf>,
    lyrics: Vec<PathBuf>,
    texts: Vec<PathBuf>,
    cloud: usize,
    cloud_documents: bool,
}

/// A folder as a source, when it holds songs: song documents make it a library; ChordPro and
/// lyric files, SoftPresenter's own song files and text that reads as a song make it a folder of
/// song files (two at least, unless one is of a kind only songs are kept in). Each file is read
/// as the import reads it; one that can't be read isn't counted, and the row says how many those
/// are. `Cut` when `until` said to stop part way.
fn folder_source(
    dir: &Path,
    at: &Where,
    files: Files,
    known: &Known,
    until: &dyn Fn() -> bool,
) -> Result<Option<Source>, Cut> {
    let Files { documents, lyrics, texts, cloud, cloud_documents } = files;
    let mut songs_in_texts = Vec::new();
    for text in texts {
        if until() {
            return Err(Cut);
        }
        if text_reads_as_song(&text) {
            songs_in_texts.push(text);
        }
    }
    let texts = songs_in_texts;
    let library = !documents.is_empty() || cloud_documents;
    let distinctive = documents.len() + lyrics.len() + cloud;
    if distinctive == 0 && texts.len() < 2 {
        return Ok(None);
    }
    let mut files: Vec<PathBuf> = documents.into_iter().chain(lyrics).chain(texts).collect();
    files.sort();
    // Every file is counted against the same songs seen, as one import takes them in, as it is
    // read.
    let mut counted = Counted::default();
    let mut readable = Vec::new();
    // Kept with the others, so the import reads them again and its report names them.
    let mut refused = Vec::new();
    // Whether one of them is a song document for certain, not another program's file of that ending.
    let mut certain = false;
    for file in files {
        if until() {
            return Err(Cut);
        }
        let read = if load::is_song_file(&file) {
            load::read_song_file(&file).map(load::ImportedFile::words)
        } else {
            load::import_document_with(&file, sp_model::SongTextMode::PairLanguages).map_err(|refused| {
                certain |= refused.empty;
                refused.said
            })
        };
        match read {
            Ok(read) => {
                let files = read.shown.as_ref().map_or(load::Files::Untold, load::Files::Document);
                counted.count((read.song, files), &file, &read.other_keys, known, until);
                readable.push(file);
            }
            Err(_) => refused.push(file),
        }
    }
    // Song files only in the cloud aren't read: a folder of nothing else says so, and one with
    // songs read says how many more there are.
    if readable.is_empty() && cloud == 0 && !certain {
        return Ok(None);
    }
    // Nothing here can be read, and nothing is in the cloud: that is the row's reason.
    let why = (readable.is_empty() && cloud == 0).then_some(load::Why::NoneRead(refused.len()));
    let unread = (!refused.is_empty() && why.is_none()).then(|| {
        tn(
            "settings.find.caution.unread",
            refused.len() as u64,
            "{n} more song file here couldn\u{2019}t be read, so it won\u{2019}t come in",
            "{n} more song files here couldn\u{2019}t be read, so they won\u{2019}t come in",
            &[],
        )
    });
    let away = (cloud > 0 && !readable.is_empty()).then(|| {
        tn(
            "settings.find.caution.cloud",
            cloud as u64,
            "{n} more song file here is only in the cloud, so it wasn\u{2019}t looked at",
            "{n} more song files here are only in the cloud, so they weren\u{2019}t looked at",
            &[],
        )
    });
    let caution = match (away, unread) {
        (Some(away), Some(unread)) => Some(format!("{away}. {unread}")),
        (away, unread) => away.or(unread),
    };
    let cloud = readable.is_empty() && why.is_none();
    readable.append(&mut refused);
    let listed = counted.by_title();
    let Counted { all: songs, here, twice, by_name, new, .. } = counted;
    // A folder inside a place is named by itself, and is in the place's folders above it; a
    // place's own folder is named by the place and is in it.
    let (name, place) = match at.parts.split_last() {
        Some((name, above)) => (name.clone(), Where { place: at.place.clone(), parts: above.to_vec() }),
        None => (at.place.words(), at.clone()),
    };
    Ok(Some(Source {
        name,
        kind: if library { Kind::Library } else { Kind::SongFiles },
        from: None,
        place,
        path: dir.to_owned(),
        read: Read::Files(readable),
        songs,
        here,
        by_name,
        twice,
        why,
        caution,
        said: Vec::new(),
        cloud,
        new,
        listed,
        playlists: Vec::new(),
        left: Vec::new(),
        libraries: Libraries::default(),
    }))
}

/// Whether a `.txt` holds a song: small, and its words read as one (`load::reads_as_song`).
fn text_reads_as_song(path: &Path) -> bool {
    let small = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= LARGEST_TEXT);
    small && std::fs::read(path).is_ok_and(|bytes| load::reads_as_song(&sp_model::decode_text(&bytes)))
}

/// A song read again to import: the song, the file it came from, and, for a song document of
/// pictures, what its slides show that comes in with it.
pub type ReadSong = (load::ImportedFile, PathBuf);

/// A song that couldn't come in: its title, and why.
pub type LeftOut = (String, NoWords);

/// Which of the songs read again an import brings in: those the library has already and those
/// unticked one by one are let go as they are read, and take none of its room. Where a song let go
/// is, is kept when a playlist names it.
#[derive(Default)]
pub(crate) struct Wanted {
    /// The library's songs, by what an import knows them by and by id, with their places.
    pub(crate) have: load::Lookup,
    pub(crate) ids: HashMap<Uuid, usize>,
    /// The songs unticked.
    pub(crate) without: HashSet<u64>,
    /// The songs the playlists of this source name, by their keys there: they come in whatever is
    /// ticked.
    pub(crate) named: HashSet<String>,
    /// Nothing else of this source comes.
    pub(crate) only_named: bool,
    /// The songs handed over so far, of every source.
    pub(crate) came: HashSet<u64>,
    /// How many were in the library already.
    pub(crate) here: usize,
    /// How many of those are taken for the library's by the names of their files alone.
    pub(crate) by_name: usize,
    /// Where the songs named are that weren't handed over, by their keys there.
    pub(crate) there: Vec<(String, There)>,
}

/// Where a song is that an import didn't hand over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum There {
    /// At this place among the app's songs.
    At(usize),
    /// Where the one of this hash comes in, which was handed over before it.
    With(u64),
}

impl Wanted {
    /// The hash a song read is known by ([`key_hash`]), if it is to come in.
    fn look(&mut self, read: &mut load::ImportedFile, path: &Path, until: &dyn Fn() -> bool) -> Option<u64> {
        let named = read.key.as_ref().is_some_and(|key| self.named.contains(key));
        if self.only_named && !named {
            return None;
        }
        let settled = self.have.settle_read(read, path, until);
        let by_key = settled.at.or_else(|| read.other_keys.iter().find_map(|key| self.have.keys.get(key)).copied());
        if let Some(at) = by_key.or_else(|| self.ids.get(&read.song.id).copied()) {
            self.here += 1;
            self.by_name += usize::from(settled.by_name);
            self.note(read.key.as_ref(), There::At(at));
            return None;
        }
        Some(key_hash(&settled.key)).filter(|song| named || !self.without.contains(song))
    }

    /// Keeps where a song that isn't handed over is, if a playlist names it.
    fn note(&mut self, key: Option<&String>, there: There) {
        if let Some(key) = key.filter(|key| self.named.contains(*key)) {
            self.there.push((key.clone(), there));
        }
    }
}

/// Where the songs of an import are among the app's, those here before too: its playlists are made
/// of them.
#[derive(Default)]
pub(crate) struct Landed {
    /// By their source's place in the import and their key there.
    keys: HashMap<(usize, String), There>,
    /// Those handed over, by their hashes.
    came: HashMap<u64, usize>,
}

impl Landed {
    /// A song handed over is at this place now. (One of a songbook or a file has no key.)
    pub(crate) fn came(&mut self, source: usize, key: Option<String>, hash: u64, at: usize) {
        if let Some(key) = key {
            self.keys.insert((source, key), There::At(at));
        }
        self.came.insert(hash, at);
    }

    /// Songs of this source that weren't handed over ([`Wanted::there`]).
    pub(crate) fn there(&mut self, source: usize, songs: Vec<(String, There)>) {
        self.keys.extend(songs.into_iter().map(|(key, there)| ((source, key), there)));
    }

    /// Where the song of this key in this source is.
    pub(crate) fn place(&self, source: usize, key: &str) -> Option<usize> {
        match self.keys.get(&(source, key.to_owned()))? {
            There::At(at) => Some(*at),
            There::With(hash) => self.came.get(hash).copied(),
        }
    }
}

/// Reads a source again to import it, through the import's own readers: its songs, each with
/// the file it came from, and anything the operator should be told of it. The songs of another
/// program's library that can't come go to `out`, and only those `wanted` are given. `until`: stop
/// part way. The sources of an import share `room`: a file it has no more room for is left out, a
/// songbook or library gives its songs as far as there is room, and once it is full the rest are
/// passed over, but for a library whose playlists come: which of their songs are here already is
/// still looked up. `Room::said` names them.
pub(crate) fn read_within(
    source: &Source,
    until: &dyn Fn() -> bool,
    out: &mut Vec<LeftOut>,
    wanted: &mut Wanted,
    room: &mut Room,
) -> (Vec<ReadSong>, Vec<String>) {
    if room.is_full() && wanted.named.is_empty() {
        room.leave_out(source.name.clone());
        return (Vec::new(), Vec::new());
    }
    if let Read::Files(files) = &source.read {
        return read_files(files, until, wanted, room);
    }
    let before = room.held();
    let mut songs = Vec::new();
    // Each song is counted as it is made: a small database can make gigabytes of them. Past the
    // first there is no room for, none is kept: only how many there are, each once.
    // (`new`: those of this source, with their places in `songs`.)
    let (mut new, mut missing) = (HashMap::new(), HashSet::new());
    // (Those alone that playlists name are read of a library of many files.)
    let only = wanted.only_named.then(|| wanted.named.clone());
    let mut take = |mut read: load::ImportedFile, file: &Path| {
        let Some(song) = wanted.look(&mut read, file, until) else { return };
        read.shrink_to_fit();
        read.hash = song;
        if missing.is_empty() && room.takes(held(&read)) {
            if wanted.came.insert(song) {
                new.insert(song, songs.len());
            }
            songs.push((read, file.to_owned()));
        } else if wanted.came.contains(&song) {
            let out = |read: &load::ImportedFile| source.is_out(read.library.as_deref());
            match new.get(&song).copied().and_then(|at: usize| songs.get_mut(at)) {
                // Its copy of a library left out gives way to the one of a library that comes.
                Some(have) if out(&have.0) && !out(&read) && room.swaps(held(&have.0), held(&read)) => {
                    wanted.note(have.0.key.as_ref(), There::With(song));
                    *have = (read, file.to_owned());
                }
                _ => wanted.note(read.key.as_ref(), There::With(song)),
            }
        } else {
            wanted.note(read.key.as_ref(), There::With(song));
            missing.insert(song);
        }
    };
    let mut not_shown = 0;
    let read = match &source.read {
        Read::Library { at, kind } if let Some(files) = kind.song_files(at, until) => files.map(|files| {
            let mut problems = Vec::new();
            for file in files {
                if until() {
                    break;
                }
                if source.passes(file.library.as_deref(), &file.key)
                    || only.as_ref().is_some_and(|named| !named.contains(&file.key))
                {
                    continue;
                }
                if file.cloud {
                    out.push((file.title, NoWords::InCloud));
                    continue;
                }
                match load::import_document_with(&file.path, sp_model::SongTextMode::PairLanguages) {
                    Ok(read) => {
                        take(load::ImportedFile { library: file.library, key: Some(file.key), ..read }, &file.path);
                    }
                    Err(refused) if refused.empty => out.push((file.title, NoWords::Empty)),
                    Err(refused) => problems.push(refused.said),
                }
            }
            problems
        }),
        Read::Library { at, kind } => kind
            .read_each(at, until, &mut |carried| match carried {
                Carried::Song(stored) if source.passes(stored.library.as_deref(), &stored.key) => {}
                Carried::Song(stored) => match stored.song {
                    Ok(song) => {
                        // (No reader in the list hands over a picture or video. One that does needs them
                        // here too, looked for as a song document's are: the song's key has them.)
                        not_shown += stored.behind.len() + stored.boxes.len();
                        let read = load::ImportedFile {
                            wordless: stored.wordless,
                            library: stored.library,
                            key: Some(stored.key),
                            ..load::ImportedFile::words(song)
                        };
                        take(read, at);
                    }
                    Err(why) => out.push((load::song_pair::title_words(&stored.title), why)),
                },
                // On its row already (`Source::said`), and never here: what is told here goes into
                // the log, and it names a song.
                Carried::Said(_) => {}
                // The look before has them (`Source::playlists`, `Source::left`).
                Carried::Playlist(_) | Carried::Media(_) | Carried::Look(_) | Carried::Left(_) => {}
            })
            .map(|()| {
                let not_shown = (not_shown > 0).then_some((LeftKind::Media.name(), not_shown));
                let said = crate::import_report::also_there(not_shown.into_iter());
                said.map(|said| format!("{}: {said}", source.name)).into_iter().collect()
            }),
        Read::Songbook { file, book } => load::read_songbook_file_each(file, until, &mut |song, name| {
            if name == *book {
                take(load::ImportedFile::words(song), file);
            }
        })
        .map(|cautions| cautions.into_iter().map(|caution| caution.said).collect()),
        Read::Files(_) | Read::Nothing => Ok(Vec::new()),
    };
    match read {
        Ok(cautions) => {
            if !missing.is_empty() {
                room.read_partly(source.name.clone(), missing.len(), before == 0);
            }
            (songs, cautions)
        }
        // None of its songs come in, so they take no room.
        Err(refused) => {
            room.back_to(before);
            for song in new.into_keys() {
                wanted.came.remove(&song);
            }
            (Vec::new(), vec![refused.said])
        }
    }
}

/// Reads song files again to import them, one after another, until `until`; `room` keeps the names
/// of those `wanted` it has no more room for.
fn read_files(
    files: &[PathBuf],
    until: &dyn Fn() -> bool,
    wanted: &mut Wanted,
    room: &mut Room,
) -> (Vec<ReadSong>, Vec<String>) {
    let mut songs = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        if until() {
            break;
        }
        let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let song = if load::is_song_file(file) {
            load::read_song_file(file).map(load::ImportedFile::words).map_err(|reason| format!("{name}: {reason}"))
        } else {
            load::import_document_with(file, sp_model::SongTextMode::PairLanguages).map_err(|refused| refused.said)
        };
        match song {
            Ok(mut read) => {
                let Some(song) = wanted.look(&mut read, file, until) else { continue };
                read.shrink_to_fit();
                read.hash = song;
                if room.takes(held(&read)) {
                    wanted.came.insert(song);
                    songs.push((read, file.clone()));
                } else if !wanted.came.contains(&song) {
                    room.leave_out(name);
                }
            }
            Err(problem) => problems.push(problem),
        }
    }
    (songs, problems)
}

/// Where a source is, with what its songs are from, unless the place says it.
fn from_words(source: &Source) -> String {
    use load::library::Origin;
    let place = source.place.words();
    let at = [("where", place.as_str())];
    match source.from {
        Some(Origin::OpenLp) if source.place.place != PlaceName::Usual(Usual::OpenLp) => {
            tf("settings.find.from_openlp_at", "from OpenLP \u{b7} {where}", &at)
        }
        Some(Origin::Quelea) => tf("settings.find.from_quelea_at", "from Quelea \u{b7} {where}", &at),
        Some(Origin::OpenLp | Origin::Marks) | None => place,
    }
}

/// A row's words, in the language set: its name, the line under it ("Library · from
/// SoftProjector · Downloads · 7 songs"), and what it says at its right ("7 new · 2 already here
/// · 1 found twice", "Everything here is already in your library", "Couldn't be read: …").
pub fn row_words(source: &Source) -> (String, String, String) {
    let place = match source.kind {
        Kind::Songbook if source.place.place == PlaceName::Usual(Usual::SoftProjector) => {
            t("settings.find.from_softprojector", "from SoftProjector").to_owned()
        }
        Kind::Songbook => tf(
            "settings.find.from_softprojector_at",
            "from SoftProjector \u{b7} {where}",
            &[("where", &source.place.words())],
        ),
        Kind::Database => tf(
            "settings.find.from_easyworship_at",
            "from EasyWorship \u{b7} {where}",
            &[("where", &source.place.words())],
        ),
        _ => from_words(source),
    };
    // (A folder of files with marks is that to a person: song files.)
    let of_marks = source.from == Some(load::library::Origin::Marks);
    let what = if of_marks { Kind::SongFiles } else { source.kind }.name();
    let (name, line) = match source.kind {
        // A place that couldn't be looked in: the place, and its folder.
        Kind::Place => (place, source.path.display().to_string()),
        _ if source.why.is_some() || source.cloud => (
            source.name.clone(),
            tf("settings.find.line_unread", "{kind} \u{b7} {where}", &[("kind", what), ("where", &place)]),
        ),
        _ => {
            // A count and its word are never parted at a line's end.
            let songs =
                tn("settings.find.songs", source.songs as u64, "{n} song", "{n} songs", &[]).replace(' ', "\u{a0}");
            (
                source.name.clone(),
                tf(
                    "settings.find.line",
                    "{kind} \u{b7} {where} \u{b7} {songs}",
                    &[("kind", what), ("where", &place), ("songs", &songs)],
                ),
            )
        }
    };
    let right = if let Some(why) = &source.why {
        tf("settings.find.unreadable", "Couldn\u{2019}t be read: {why}", &[("why", &why.words())])
    } else if source.cloud {
        t("settings.find.cloud", "In the cloud, not on this computer").to_owned()
    } else if !source.can_import() {
        t("settings.find.all_here", "Everything here is already in your library").to_owned()
    } else {
        let mut counts = tn("settings.find.new", source.fresh() as u64, "{n} new", "{n} new", &[]);
        if source.here > 0 {
            let here = tn("settings.find.here", source.here as u64, "{n} already here", "{n} already here", &[]);
            counts = tf("settings.find.new_and_here", "{new} \u{b7} {here}", &[("new", &counts), ("here", &here)]);
        }
        if source.twice > 0 {
            let twice = tn("settings.find.twice", source.twice as u64, "{n} found twice", "{n} found twice", &[]);
            counts = tf("settings.find.new_and_here", "{new} \u{b7} {here}", &[("new", &counts), ("here", &twice)]);
        }
        counts
    };
    (name, line, right)
}

/// How many songs an import left out, the library having them.
pub fn here_words(songs: usize) -> String {
    tn(
        "settings.find.left_out",
        songs as u64,
        "{n} already in your library was left out.",
        "{n} already in your library were left out.",
        &[],
    )
}

/// How many presentations are taken for the library's by the names of their files alone.
pub fn by_name_words(songs: usize) -> String {
    tn(
        "settings.import_report.by_name",
        songs as u64,
        "{n} presentation is taken for one you have, by the names of its pictures: their files can\u{2019}t be found.",
        "{n} presentations are taken for ones you have, by the names of their pictures: their files can\u{2019}t be found.",
        &[],
    )
}

/// How many songs were in two of the sources ticked, or twice in one, and came in once: they were
/// never in the library before.
pub fn twice_words(songs: usize) -> String {
    tn(
        "settings.find.came_once",
        songs as u64,
        "{n} found in more than one place came in once.",
        "{n} found in more than one place came in once.",
        &[],
    )
}

/// Said of an import that was stopped.
pub fn stopped_words() -> &'static str {
    t("settings.find.import_stopped", "It was stopped, so the others didn\u{2019}t come in.")
}

/// What came of an import, in the language set: the sentence in three pieces, the middle one
/// (how many songs came in) for the card to set in bold. "**7 songs came in**: Zpěvník pro
/// zkoušku (7). 2 already in your library were left out. 7 found in more than one place came
/// in once." A source none came in from isn't named.
pub fn brought_words(brought: &Brought) -> [String; 3] {
    let came = tn("settings.find.came", brought.came as u64, "{n} song came in", "{n} songs came in", &[]);
    let list: Vec<String> = brought
        .from
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(name, n)| tf("settings.find.came_from", "{name} ({n})", &[("name", name), ("n", &count(*n as u64))]))
        .collect();
    let sentence = if list.is_empty() {
        format!("{came}.")
    } else {
        tf("settings.find.done", "{came}: {list}.", &[("came", &came), ("list", &list.join(", "))])
    };
    let lists = (brought.lists > 0).then(|| playlists_in::came_words(brought.lists));
    let lists_out = (brought.lists_out > 0).then(|| playlists_in::out_words(brought.lists_out));
    let left = (brought.left_out > 0).then(|| here_words(brought.left_out));
    let twice = (brought.twice > 0).then(|| twice_words(brought.twice));
    let out = (!brought.out.is_empty()).then(|| {
        tn("settings.find.out", brought.out.len() as u64, "{n} could not come in.", "{n} could not come in.", &[])
    });
    let stopped = brought.stopped.then(|| stopped_words().to_owned());
    let failed = brought.failed.then(|| import_failed_words().to_owned());
    let wordless = load::song_pair::wordless_words(&brought.wordless);
    let left: String = [lists, left, twice, out, wordless, stopped, failed, lists_out]
        .into_iter()
        .flatten()
        .map(|words| format!(" {words}"))
        .collect();
    match sentence.find(&came) {
        Some(at) => [sentence[..at].to_owned(), came.clone(), format!("{}{left}", &sentence[at + came.len()..])],
        None => [format!("{sentence}{left}"), String::new(), String::new()],
    }
}

/// What is said of an import that stopped part way: something went wrong on its reading thread.
pub fn import_failed_words() -> &'static str {
    t(
        "settings.find.import_failed",
        "Something went wrong, so it stopped before every song had come in. Report or Request\u{2026} can send us what happened.",
    )
}

/// Puts what an import had no room for before its other problems: the notice says only the first
/// three ([`problems_words`]), and files that can't be read would hide it.
pub(crate) fn tell_first(problems: &mut Vec<String>, mut no_room: Vec<String>) {
    no_room.append(problems);
    *problems = no_room;
}

/// What the notice says of the songs and files an import couldn't read (or read with a caution):
/// the first three, as they were said, and how many more; the import's report names them all.
/// `None` when there were none.
pub fn problems_words(problems: &[String]) -> Option<String> {
    const NAMED: usize = 3;
    if problems.is_empty() {
        return None;
    }
    let more = problems.len().saturating_sub(NAMED);
    let mut named: Vec<String> = problems.iter().take(NAMED).cloned().collect();
    if more > 0 {
        named.push(tf("notices.import.and_more", "and {n} more", &[("n", &count(more as u64))]));
    }
    Some(named.join(" "))
}

/// How far the card has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Before a search: where it looks, and Find.
    #[default]
    Before,
    Searching,
    /// The sources found (none: Found nothing).
    Found,
    Importing,
    Done,
}

/// What the card asks the app for, carried out after the Settings window draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Find,
    Stop,
    /// Look in one more folder (Choose a Folder…, or Search Another Folder… once a search has
    /// found nothing): the system's folder window.
    AnotherFolder,
    Import,
    /// Take back the import of this report.
    TakeBack(sp_model::Uuid),
}

/// What came of an import, as the card and the notice say it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    /// The songs that came in.
    pub came: usize,
    /// Each source imported, with the songs that came in from it.
    pub from: Vec<(String, usize)>,
    /// The songs left out, the library having them already.
    pub left_out: usize,
    /// How many of those are taken for the library's by the names of their files alone.
    pub by_name: usize,
    /// The songs read again after one of them had come in (found in two of the sources, or
    /// twice in one): it came in once.
    pub twice: usize,
    /// Something went wrong on the reading thread, so not every song came in.
    pub failed: bool,
    /// Stop was pressed: the songs not yet in stayed out.
    pub stopped: bool,
    /// The songs that couldn't come in, each with why.
    pub out: Vec<LeftOut>,
    /// The songs that came in without a part that has a name and no words, and those names.
    pub wordless: Vec<(String, Vec<String>)>,
    /// The playlists that came in, and those chosen that didn't, as it ended before.
    pub lists: usize,
    pub lists_out: usize,
}

/// The songs of one source, to choose from (Choose Songs…).
#[derive(Clone, Debug, Default)]
pub struct Choosing {
    /// The source, by its place among those found.
    pub source: usize,
    /// Its playlists are chosen from, not its songs.
    pub lists: bool,
    /// What is looked for among the titles.
    pub query: String,
    /// The songs shown, by their places in the source's list, and the words they were found by.
    shown: Vec<usize>,
    shown_for: Option<String>,
    /// The rows made of them ([`Card::choosing_rows`]), and the words and ticks they were made for.
    rows: Vec<ChoosingRow>,
    rows_for: Option<(String, u64)>,
}

/// A row of the songs to choose from.
#[derive(Clone, Debug, PartialEq)]
pub enum ChoosingRow {
    /// Over the songs of one of the source's libraries: its name, how many of its songs are new
    /// and how many of those are ticked. One left out has none of its songs under it.
    Library { name: Arc<str>, new: usize, ticked: usize },
    /// A song, by its place in the source's list.
    Song(usize),
}

impl Choosing {
    pub fn of(source: usize) -> Choosing {
        Choosing { source, ..Choosing::default() }
    }

    pub fn lists_of(source: usize) -> Choosing {
        Choosing { source, lists: true, ..Choosing::default() }
    }

    /// The songs whose titles hold every word looked for (all with none), worked out again only
    /// when the words change.
    pub fn shown(&mut self, listed: &[Listed]) -> &[usize] {
        self.shown_of(listed.len(), |at| listed[at].title.to_lowercase())
    }

    /// The same of its playlists, by their names and their folders' names.
    pub fn lists_shown(&mut self, lists: &[playlists_in::Found]) -> &[usize] {
        self.shown_of(lists.len(), |at| playlists_in::full_name(&lists[at].list).to_lowercase())
    }

    /// The same of any `all` things with a `title` in small letters.
    pub fn shown_of(&mut self, all: usize, title: impl Fn(usize) -> String) -> &[usize] {
        if self.shown_for.as_ref() != Some(&self.query) {
            let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
            let has = |at: usize| {
                let title = title(at);
                words.iter().all(|word| title.contains(word.as_str()))
            };
            self.shown = (0..all).filter(|at| words.is_empty() || has(*at)).collect();
            self.shown_for = Some(self.query.clone());
        }
        &self.shown
    }
}

/// The card's state, kept with the window's (`HomeState::find_songs`); the search and the import
/// themselves are the app's (`find_songs_cli`).
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub phase: Phase,
    /// The folders added to where it looks.
    pub added: Vec<PathBuf>,
    /// The places the last search looked in.
    pub looked: Vec<PlaceName>,
    /// How the last search ended.
    pub ended: Ended,
    /// The place being looked in.
    pub looking: Option<PlaceName>,
    /// Which of ProPresenter's libraries the search found, for `sp songs find`.
    pub libraries: which_library::Survey,
    pub sources: Vec<Source>,
    /// Which sources are ticked, in the same order.
    pub ticked: Vec<bool>,
    /// The new songs unticked one by one, by their import keys' hashes: they stay out of every
    /// source they are in.
    pub without: HashSet<u64>,
    /// How often they or the playlists ticked changed, so what is counted of them is counted again.
    without_changed: u64,
    /// The playlists ticked, each by its source's place among those found and its own in it. Their
    /// songs come in with them, those of `without` too.
    pub lists: HashSet<(usize, usize)>,
    /// The source whose songs or playlists are being chosen, in place of the rows.
    pub choosing: Option<Choosing>,
    /// While importing: how many songs it brings in, and how far it has got (0 to 1).
    pub bringing: usize,
    pub progress: f32,
    pub brought: Option<Brought>,
    /// What went wrong bringing songs in, as the notices said it, until the next search or
    /// import: the setup's Ready says it, a first start's backdrop hiding the notices.
    pub problem: Option<String>,
    /// The last import's report, whenever it was.
    pub last: crate::import_report::Last,
    /// What was clicked, for the app.
    pub asks: Vec<Ask>,
    /// The rows' heights, so only those in view are laid out (see `find_card`).
    pub heights: RowHeights,
    /// How many new songs the sources ticked bring in, kept with what it was worked out for.
    new_ticked: std::cell::Cell<Option<(u64, usize)>>,
}

/// How tall each row of the card's list is, at the width it was last laid out at; rows not yet
/// laid out at that width are taken to be as tall as the last one that was.
#[derive(Clone, Debug, Default)]
pub struct RowHeights {
    pub width: f32,
    pub heights: Vec<Option<f32>>,
    pub typical: f32,
}

impl Card {
    /// Bringing songs in couldn't start: why, as the notice says it.
    pub fn import_refused(&mut self, why: &str) {
        self.problem = Some(why.to_owned());
    }

    /// Bringing songs in has ended: whether it stopped part way (`failed`) and what the notice
    /// said it couldn't read (`trouble`, from [`problems_words`]). What went wrong is kept, or
    /// nothing when nothing did.
    pub fn import_ended(&mut self, failed: bool, trouble: Option<&str>) {
        let said: Vec<&str> = [failed.then(import_failed_words), trouble].into_iter().flatten().collect();
        self.problem = (!said.is_empty()).then(|| said.join(" "));
    }

    /// A source found: listed, ticked when it has something new.
    pub fn add(&mut self, source: Source) {
        self.ticked.push(source.can_import());
        if playlists_in::TICKED {
            let at = self.sources.len();
            self.lists.extend((0..source.playlists.len()).map(|list| (at, list)));
        }
        self.sources.push(source);
    }

    /// The sources ticked that have something new, and those with a playlist ticked.
    pub fn chosen(&self) -> Vec<usize> {
        let with_lists: HashSet<usize> = self.lists.iter().map(|(source, _)| *source).collect();
        (0..self.sources.len()).filter(|at| with_lists.contains(at) || self.songs_chosen(*at)).collect()
    }

    /// Ticks a source, or unticks it.
    pub fn tick(&mut self, at: usize, ticked: bool) {
        if let Some(tick) = self.ticked.get_mut(at) {
            *tick = ticked;
        }
        self.count_with_lists();
    }

    /// Whether this source is ticked for its songs, and has something new.
    pub fn songs_chosen(&self, at: usize) -> bool {
        self.ticked.get(at).copied().unwrap_or(false)
            && self.sources[at].can_import()
            && self.sources[at].new.iter().any(|song| !self.without.contains(song))
    }

    /// The playlists ticked of this source, in its own order.
    fn lists_chosen(&self, at: usize) -> Vec<playlists_in::Found> {
        let lists = self.sources[at].playlists.iter().enumerate();
        lists.filter(|(list, _)| self.lists.contains(&(at, *list))).map(|(_, found)| found.clone()).collect()
    }

    /// What an import of everything ticked brings in, source by source.
    pub fn picks(&self) -> Vec<Pick> {
        let pick = |source| Pick { source, songs: self.songs_chosen(source), lists: self.lists_chosen(source) };
        self.chosen().into_iter().map(pick).collect()
    }

    /// Whether anything is ticked to come in.
    pub fn brings_any(&self) -> bool {
        !self.lists.is_empty() || self.new_ticked() > 0
    }

    /// Ticks these playlists of a source, or unticks them.
    pub fn tick_lists(&mut self, source: usize, lists: &[usize], ticked: bool) {
        for list in lists {
            if ticked {
                self.lists.insert((source, *list));
            } else {
                self.lists.remove(&(source, *list));
            }
        }
        self.count_with_lists();
        self.without_changed += 1;
    }

    /// Leaves a library of a source out, or takes it back in with every new song it has.
    pub fn leave_library(&mut self, at: usize, library: &str, out: bool) {
        let Some(source) = self.sources.get_mut(at) else { return };
        source.leave_out(library, out);
        if !out {
            for song in source.listed.iter().filter(|song| song.library.as_deref() == Some(library)) {
                if let Is::New(hash) = song.is {
                    self.without.remove(&hash);
                }
            }
        }
        self.count_with_lists();
        self.without_changed += 1;
    }

    /// Leaves out these libraries of a source, and no other.
    pub fn leave_only(&mut self, at: usize, out: &HashSet<Arc<str>>) {
        let Some(source) = self.sources.get(at) else { return };
        let changed: Vec<(Arc<str>, bool)> = source
            .library_counts()
            .into_iter()
            .map(|(name, _)| (out.contains(&name), name))
            .filter(|(out, name)| *out != source.is_out(Some(name)))
            .map(|(out, name)| (name, out))
            .collect();
        for (library, out) in changed {
            self.leave_library(at, &library, out);
        }
    }

    /// What is left out of a source, and the songs unticked, for [`Card::put_back`].
    pub fn ticks(&self, at: usize) -> Ticks {
        let out = self.sources.get(at).map(|source| source.libraries.out.clone()).unwrap_or_default();
        Ticks { out, without: self.without.clone() }
    }

    /// The ticks as they were: a library taken back in has all its songs ticked, those unticked by
    /// themselves before too.
    pub fn put_back(&mut self, at: usize, ticks: Ticks) {
        self.leave_only(at, &ticks.out);
        self.without = ticks.without;
        self.count_with_lists();
        self.without_changed += 1;
    }

    /// Takes back in every library of a source that is left out.
    pub fn take_libraries_back(&mut self, at: usize) {
        let out: Vec<Arc<str>> =
            self.sources.get(at).map(|source| source.libraries.out.iter().cloned().collect()).unwrap_or_default();
        for library in out {
            self.leave_library(at, &library, false);
        }
    }

    /// Counts, for each source's row, the songs of its libraries left out that come all the same, as
    /// playlists ticked name them there. Not one that a library that comes has too, unless it is
    /// unticked, or its source is: only the playlists bring it then.
    fn count_with_lists(&mut self) {
        for at in 0..self.sources.len() {
            if self.sources[at].libraries.out.is_empty() && self.sources[at].libraries.with_lists.is_empty() {
                continue;
            }
            let (songs, source) = (self.songs_chosen(at), &self.sources[at]);
            let mut comes: HashSet<u64> = HashSet::new();
            if songs {
                comes.extend(source.new.iter().filter(|song| !self.without.contains(song)));
            }
            let named = source.libraries.named.iter().filter(|(list, ..)| self.lists.contains(&(at, *list)));
            let (out, kept): (Vec<_>, Vec<_>) = named.partition(|(_, _, library)| source.is_out(Some(library)));
            comes.extend(kept.iter().map(|(_, song, _)| *song));
            let mut with_lists: BTreeMap<Arc<str>, usize> = BTreeMap::new();
            for (_, song, library) in out {
                if comes.insert(*song) {
                    *with_lists.entry(library.clone()).or_default() += 1;
                }
            }
            self.sources[at].libraries.with_lists = with_lists.into_iter().collect();
        }
    }

    /// The rows of the songs to choose from: those whose titles hold the words looked for, each
    /// library's under its name when the source has several. Made again only when the words or the
    /// ticks change.
    pub fn choosing_rows<'a>(&self, choosing: &'a mut Choosing) -> &'a [ChoosingRow] {
        let made = |(query, changed): &(String, u64)| *query == choosing.query && *changed == self.without_changed;
        if choosing.rows_for.as_ref().is_some_and(made) {
            return &choosing.rows;
        }
        let Some(source) = self.sources.get(choosing.source) else { return &[] };
        let libraries = source.library_counts();
        let mut ticked: HashMap<&str, usize> = HashMap::new();
        if !libraries.is_empty() {
            for song in &source.listed {
                if let (Some(library), Is::New(hash)) = (&song.library, song.is)
                    && !self.without.contains(&hash)
                {
                    *ticked.entry(library).or_default() += 1;
                }
            }
        }
        let mut rows = Vec::new();
        let mut last: Option<&str> = None;
        for at in choosing.shown(&source.listed) {
            let library = source.listed[*at].library.as_deref();
            if last != library
                && let Some((name, new)) = libraries.iter().find(|(name, _)| Some(&**name) == library)
            {
                let ticked = ticked.get(&**name).copied().unwrap_or(0);
                rows.push(ChoosingRow::Library { name: name.clone(), new: *new, ticked });
                last = library;
            }
            if !source.is_out(library) {
                rows.push(ChoosingRow::Song(*at));
            }
        }
        choosing.rows = rows;
        choosing.rows_for = Some((choosing.query.clone(), self.without_changed));
        &choosing.rows
    }

    /// How many of a source's new songs are ticked.
    pub fn songs_ticked(&self, source: &Source) -> usize {
        if self.without.is_empty() {
            return source.fresh();
        }
        source.new.iter().filter(|song| !self.without.contains(song)).count()
    }

    /// Ticks these new songs, or unticks them.
    pub fn tick_songs(&mut self, songs: &[u64], ticked: bool) {
        for song in songs {
            if ticked {
                self.without.remove(song);
            } else {
                self.without.insert(*song);
            }
        }
        self.count_with_lists();
        self.without_changed += 1;
    }

    /// Lists nothing, for a new search.
    pub fn clear(&mut self) {
        self.libraries = which_library::Survey::default();
        self.sources.clear();
        self.ticked.clear();
        self.without.clear();
        self.lists.clear();
        self.without_changed += 1;
        self.choosing = None;
        self.brought = None;
        self.problem = None;
    }

    /// How many new songs the sources and playlists ticked bring in, each counted once. Worked out again only
    /// when the sources or the ticks change, not each time the card is drawn (a search may find
    /// thousands of sources).
    pub fn new_ticked(&self) -> usize {
        let mut hasher = std::hash::DefaultHasher::new();
        for (source, ticked) in self.sources.iter().zip(&self.ticked) {
            (ticked, source.new.len(), source.new.first(), source.new.last()).hash(&mut hasher);
        }
        (self.sources.len(), self.without.len(), self.without_changed).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((have, new)) = self.new_ticked.get()
            && have == key
        {
            return new;
        }
        let chosen = (0..self.sources.len()).filter(|at| self.songs_chosen(*at));
        let songs = chosen.flat_map(|at| self.sources[at].new.iter()).filter(|song| !self.without.contains(song));
        let lists = self.lists.iter().filter_map(|(at, list)| self.sources.get(*at)?.playlists.get(*list));
        let new = songs.chain(lists.flat_map(|found| found.new.iter())).collect::<HashSet<_>>().len();
        self.new_ticked.set(Some((key, new)));
        new
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A folder of its own under the system's temporary folder, removed when dropped. (`name` only
    /// says whose it is: tests run at once, and two may give the same.)
    pub(crate) struct Tree(pub PathBuf);

    impl Tree {
        pub(crate) fn new(name: &str) -> Tree {
            static LAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("sp-find-{}-{n}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Tree(dir.canonicalize().unwrap())
        }

        pub(crate) fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A song written for these tests, as text a lyric file would hold.
    pub(crate) fn song_text(title: &str) -> String {
        format!(
            "{title}\n\nVerse 1\nA line written for {title}\nAnd another for the test\n\nChorus\nSing it again for {title}\n"
        )
    }

    /// The test tree: the fixture songbook, a second copy of it in another folder, a folder of
    /// text songs (and one note that is no song), a damaged songbook, a songbook in a hidden
    /// folder, a note on its own, and a library folder of SoftPresenter's own.
    pub(crate) fn tree(name: &str) -> Tree {
        use sp_model::songbook_examples::SONGBOOK;
        let tree = Tree::new(name);
        tree.write("Documents/Old laptop/Zkouška.sps", SONGBOOK);
        tree.write("Downloads/Zkouška.sps", SONGBOOK);
        for title in ["Morning Light", "River Song", "Evening Hymn"] {
            tree.write(&format!("Desktop/Hymns/{title}.txt"), song_text(title).as_bytes());
        }
        tree.write("Desktop/Hymns/Shopping list.txt", b"Milk\nBread\nEggs\n");
        tree.write("Desktop/Notes.txt", b"Call Sam on Tuesday.\n");
        let whole = SONGBOOK;
        tree.write("Downloads/Broken.sps", &whole[..5 * 1024]);
        tree.write("Documents/.hidden/Secret.sps", SONGBOOK);
        tree.write("Documents/SoftPresenter/.softpresenter-library", b"");
        tree.write("Documents/SoftPresenter/Songbooks/Kept.sps", SONGBOOK);
        tree
    }

    /// Runs a search through these places to its end and gives what it found.
    pub(crate) fn search(places: Vec<Looked>, library: Library, skip: Vec<PathBuf>) -> Vec<Source> {
        let search = start(1, places, which_library::Asked::default(), library, skip, None, || {}).unwrap();
        let (found, ended) = listen(&search);
        assert_eq!(ended, Ended::Everywhere);
        found
    }

    /// What a search finds in the folder of this name in the tree.
    pub(crate) fn search_folder(tree: &Tree, name: &str) -> Vec<Source> {
        search(at(tree, &[name]), Library::default(), Vec::new())
    }

    /// What a search says until it ends, and how it ended.
    fn listen(search: &Search) -> (Vec<Source>, Ended) {
        let mut found = Vec::new();
        let began = Instant::now();
        loop {
            for said in search.said() {
                match said {
                    Found::Source(source) => found.push(*source),
                    Found::Looking(_) | Found::Libraries(_) => {}
                    Found::Done(ended) => return (found, ended),
                }
            }
            assert!(began.elapsed() < Duration::from_secs(30), "the search ended");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A search of these places within these limits, with this stop.
    fn search_within(
        stop: Arc<AtomicBool>,
        places: Vec<Looked>,
        limits: Limits,
        wake: impl Fn() + Send + 'static,
    ) -> Search {
        let begin = Begin {
            id: 7,
            places,
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits,
            after: None,
            marks,
        };
        start_with(stop, begin, wake).unwrap()
    }

    /// The system's word, as these tests give it: a name with "(cloud)" is only in the cloud,
    /// and one with "(hidden)" is marked hidden.
    fn marked_by_name(entry: &std::fs::DirEntry) -> Marks {
        let name = entry.file_name().to_string_lossy().into_owned();
        Marks { hidden: name.contains("(hidden)"), cloud: name.contains("(cloud)") }
    }

    /// Searches these places, the system's word given by [`marked_by_name`].
    fn search_marked(places: Vec<Looked>) -> Vec<Source> {
        let begin = Begin {
            id: 9,
            places,
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits: Limits::NORMAL,
            after: None,
            marks: marked_by_name,
        };
        let (found, ended) = listen(&start_with(Arc::new(AtomicBool::new(false)), begin, || {}).unwrap());
        assert_eq!(ended, Ended::Everywhere);
        found
    }

    fn at(tree: &Tree, names: &[&str]) -> Vec<Looked> {
        names
            .iter()
            .map(|name| Looked {
                name: PlaceName::Folder((*name).to_owned()),
                folders: vec![tree.0.join(name)],
                shallow: false,
            })
            .collect()
    }

    #[test]
    fn a_dry_run_lists_each_source_with_its_counts_and_why_one_couldnt_be_read() {
        let tree = tree("dry");
        let found = search(at(&tree, &["Documents", "Downloads", "Desktop"]), Library::default(), Vec::new());
        let row = |name: &str, place: &str| {
            found
                .iter()
                .find(|source| source.name == name && source.place.words() == place)
                .unwrap_or_else(|| panic!("{name} in {place}: {found:#?}"))
        };
        let first = row("Zpěvník pro zkoušku", "Documents \u{203a} Old laptop");
        assert_eq!((first.kind, first.songs, first.here, first.fresh()), (Kind::Songbook, 7, 0, 7));
        let second = row("Zpěvník pro zkoušku", "Downloads");
        assert_eq!((second.songs, second.fresh()), (7, 7));
        assert_eq!(first.new, second.new, "the two copies have the same new songs");
        let hymns = row("Hymns", "Desktop");
        assert_eq!((hymns.kind, hymns.songs, hymns.here), (Kind::SongFiles, 3, 0), "the shopping list is no song");
        let broken = row("Broken.sps", "Downloads");
        assert_eq!(broken.kind, Kind::Songbook);
        assert_eq!(broken.why, Some(load::Why::Reader(sp_model::Reason::RowLongerThanFile)), "{broken:?}");
        assert!(!broken.can_import());
        // Nothing else: not the hidden folder, not a note alone, not SoftPresenter's library.
        assert_eq!(found.len(), 4, "{found:#?}");
        assert!(found.iter().all(|source| !source.path.starts_with(tree.0.join("Documents/.hidden"))));
        assert!(found.iter().all(|source| !source.path.starts_with(tree.0.join("Documents/SoftPresenter"))));
    }

    #[test]
    fn a_songbook_that_couldnt_be_read_is_said_in_the_language_set_and_in_english_for_sp_and_the_log() {
        use crate::i18n::{Language, with_language};
        let tree = tree("ru");
        let found = search(at(&tree, &["Downloads"]), Library::default(), Vec::new());
        let broken = found.iter().find(|source| source.name == "Broken.sps").expect("the damaged songbook");
        // Found on the search's own thread, said in the window's language when it is drawn.
        let (name, line, right) = with_language(Language::Russian, || row_words(broken));
        assert_eq!(name, "Broken.sps");
        assert_eq!(
            line, "Библиотека \u{b7} из SoftProjector \u{b7} Downloads",
            "Downloads is the folder's own name here"
        );
        assert_eq!(right, "Не удалось прочитать: файл обрезан или повреждён (одна из записей длиннее всего файла)");
        assert!(!right.chars().any(|c| c.is_ascii_alphabetic()), "{right}");
        // The log's line says it in English, whatever the window speaks.
        let logged = with_language(Language::Russian, || unread_line(&broken.path, broken.why.as_ref().unwrap()));
        assert_eq!(
            logged,
            "a .sps file it found couldn't be read (5 KB, SQLite): the file is cut short or damaged (a row is longer than the file)",
            "its kind and size, never its name"
        );
        // So does `sp`'s listing.
        let english = with_language(Language::English, || row_words(broken));
        assert_eq!(
            english.2,
            "Couldn\u{2019}t be read: the file is cut short or damaged (a row is longer than the file)"
        );
    }

    #[test]
    fn songs_the_library_has_are_counted_as_here_and_a_source_with_nothing_new_cant_be_ticked() {
        let tree = tree("here");
        let book = load::import_songbook(&tree.0.join("Downloads/Zkouška.sps")).unwrap();
        // The library has three of the songbook's songs, as an import would have taken them in,
        // and one of the hymns.
        let mut songs: Vec<Arc<Presentation>> = book
            .songs
            .iter()
            .take(3)
            .map(|(song, _)| Arc::new(load::as_imported(song.clone(), Path::new("Zkouška.sps"))))
            .collect();
        let hymn = load::import_file(&tree.0.join("Desktop/Hymns/River Song.txt")).unwrap();
        songs.push(Arc::new(load::as_imported(hymn, Path::new("River Song.txt"))));
        let library = Library { ids: songs.iter().map(|song| song.id).collect(), songs, ..Library::default() };
        let found = search(at(&tree, &["Downloads", "Desktop"]), library, Vec::new());
        let book = found.iter().find(|source| source.name == "Zpěvník pro zkoušku").unwrap();
        assert_eq!((book.songs, book.here, book.fresh()), (7, 3, 4));
        let hymns = found.iter().find(|source| source.name == "Hymns").unwrap();
        assert_eq!((hymns.songs, hymns.here, hymns.fresh()), (3, 1, 2));
        // A library with every song: nothing new, nothing to tick.
        let all = load::import_songbook(&tree.0.join("Downloads/Zkouška.sps")).unwrap();
        let songs: Vec<Arc<Presentation>> = all
            .songs
            .into_iter()
            .map(|(song, _)| Arc::new(load::as_imported(song, Path::new("Zkouška.sps"))))
            .collect();
        let found = search(at(&tree, &["Downloads"]), Library { songs, ..Library::default() }, Vec::new());
        let book = found.iter().find(|source| source.name == "Zpěvník pro zkoušku").unwrap();
        assert_eq!((book.here, book.fresh(), book.can_import()), (7, 0, false));
        let mut card = Card::default();
        card.add(book.clone());
        assert_eq!(card.ticked, [false], "a source with nothing new starts unticked");
    }

    #[test]
    fn find_counts_as_written_and_pre_pairing_songs_as_already_here() {
        let tree = Tree::new("different-readings");
        let verse = "A lamp in the house\nЛампа в доме\n\nThe gate is open\nВорота открыты\n\nA bird on the roof\nПтица на крыше";
        let written_file = tree.write("Songs/Test Lamps.txt", format!("Verse 1\n{verse}").as_bytes());
        let older_file = tree.write(
            "Songs/Test_Older_Song.txt",
            format!("Verse 1\n{verse}\nChorus\nDown the lane\nVerse 2\nHome again\nChorus\nDown the lane").as_bytes(),
        );
        let written = sp_model::parse_song_text("Test Lamps", &format!("[Verse 1]\n{verse}"));
        let older = sp_model::parse_song_text(
            "Test_Older_Song",
            &format!(
                "[Verse 1]\n{verse}\n\n[Chorus]\nDown the lane\n\n[Verse 2]\nHome again\n\n[Chorus]\nDown the lane"
            ),
        );
        let songs =
            [Arc::new(load::as_imported(written, &written_file)), Arc::new(load::as_imported(older, &older_file))];
        for (songs, expected) in [(vec![songs[0].clone()], 1), (vec![songs[1].clone()], 1), (songs.to_vec(), 2)] {
            let library = Library { songs, ..Library::default() };
            let found = search(at(&tree, &["Songs"]), library, Vec::new());
            let [source] = found.as_slice() else { panic!("one folder of songs: {found:?}") };
            assert_eq!((source.songs, source.here, source.fresh()), (2, expected, 2 - expected));
        }
    }

    /// A library kept in a pair of databases, in the folders such a program keeps it in.
    fn database(tree: &Tree, folder: &str) -> PathBuf {
        use sp_model::song_database_example::{Song, files, rich_text};
        let words = |line: &str| rich_text(&[("Verse 1", &[line]), ("Chorus", &["Sing for morning"])]);
        let (songs, words) = files(&[
            Song::new("river song", words("Down to the river")),
            Song::new("Zion Hill", words("Up on the hill")),
            Song::new("Harbour Song", words("Morning on the water")),
            Song::new("Harbour Song", words("Morning on the water")),
            Song::new("Without Words", None),
        ]);
        tree.write(&format!("{folder}/SongWords.db"), &words);
        tree.write(&format!("{folder}/Songs.db"), &songs)
    }

    #[test]
    fn a_library_in_two_databases_is_found_with_every_song_and_what_it_is_to_an_import() {
        let tree = Tree::new("database");
        let folder = "Documents/Worship Program/Default/v6.1/Databases/Data";
        let file = database(&tree, folder);
        // Any other program's file of that name is passed over.
        tree.write("Documents/Another/Songs.db", b"another program's");
        let mut here = load::as_imported(
            sp_model::parse_song_text("Zion Hill", "[Verse 1]\nUp on the hill\n\n[Chorus]\nSing for morning"),
            &file,
        );
        here.id = sp_model::Uuid::new_v4();
        let library = Library { songs: vec![Arc::new(here)], ..Library::default() };
        let found = search(at(&tree, &["Documents"]), library, Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        assert_eq!((source.name.as_str(), source.kind), ("Worship Program", Kind::Database));
        assert_eq!((source.songs, source.fresh(), source.here, source.twice), (4, 2, 1, 1), "{source:#?}");
        assert_eq!(
            row_words(source).1,
            "Library \u{b7} from EasyWorship \u{b7} Documents \u{203a} Worship Program \u{203a} Default \u{203a} v6.1 \u{203a} Databases \u{203a} Data \u{b7} 4\u{a0}songs"
        );
        assert_eq!(source.caution.as_deref(), Some("1 song there can\u{2019}t come in: Choose Songs\u{2026} says why"));
        let listed: Vec<(&str, Is)> = source.listed.iter().map(|song| (song.title.as_str(), song.is)).collect();
        assert_eq!(
            listed,
            [
                ("Without Words", Is::Out(NoWords::Missing)),
                ("Harbour Song", Is::New(source.new[1])),
                ("Harbour Song", Is::Twice(source.new[1])),
                ("river song", Is::New(source.new[0])),
                ("Zion Hill", Is::Here),
            ]
        );
        // Read again for the import: the same songs, and those that can't come.
        let mut out = Vec::new();
        let (songs, problems) = read_again(source, &|| false, &mut out);
        assert_eq!((songs.len(), problems, out), (4, Vec::new(), vec![("Without Words".to_owned(), NoWords::Missing)]));
        // Open in its program, it is a row that says so.
        tree.write(&format!("{folder}/Songs.db-wal"), b"changes");
        let found = search(at(&tree, &["Documents"]), Library::default(), Vec::new());
        assert_eq!((found.len(), found[0].why.clone()), (1, Some(load::Why::OpenElsewhere)));
        assert!(!found[0].can_import() && !found[0].can_choose());
    }

    #[test]
    fn a_library_in_one_file_and_its_programs_folder_of_data_are_found() {
        use sp_model::{song_pack_example, verse_database_example};
        let tree = Tree::new("file-libraries");
        let songs = verse_database_example::small();
        tree.write("OpenLP/data/songs/songs.sqlite", &songs);
        tree.write("OpenLP/data/bibles/Old Bible.sqlite", b"");
        tree.write("Copies/openlp/songs.sqlite", &songs);
        tree.write("Copies/openlp/Hill.cho", b"{title: Hill}\n{start_of_verse}\nUp the hill\n{end_of_verse}\n");
        tree.write("Packs/Sunday.qsp", &song_pack_example::small());
        tree.write("Packs/Empty.qsp", &song_pack_example::pack(&[("notes.txt", b"Buy lamps")]));
        tree.write("Packs/No pack.qsp", b"Buy lamps");
        tree.write("Packs/.hidden.qsp", &song_pack_example::small());
        tree.write("Packs/Away (cloud).qsp", &song_pack_example::small());
        tree.write("Packs/Copy (hidden).qsp", &song_pack_example::small());
        tree.write("Packs/database_new/database_new.script", b"CREATE SCHEMA PUBLIC\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink(tree.0.join("Packs/Sunday.qsp"), tree.0.join("Packs/Link.qsp")).unwrap();
        let its = Looked { name: PlaceName::Usual(Usual::OpenLp), ..at(&tree, &["OpenLP"]).remove(0) };
        let places = [vec![its], at(&tree, &["Copies", "Packs"])].concat();
        let found = search_marked(places);
        let rows: Vec<(&str, String, Kind, usize, bool)> = found
            .iter()
            .map(|source| (source.name.as_str(), source.place.words(), source.kind, source.songs, source.can_import()))
            .collect();
        let row = |name: &'static str, place: &str, kind: Kind, songs: usize| {
            (name, place.to_owned(), kind, songs, songs > 0)
        };
        assert_eq!(
            rows,
            [
                row("OpenLP", "OpenLP \u{203a} data", Kind::Folder, 3),
                row("openlp", "Copies \u{203a} openlp", Kind::Folder, 3),
                // A song beside the database is found too, in the folder openlp of Copies: a row of files
                // has its folder as its name, as everywhere.
                row("openlp", "Copies", Kind::SongFiles, 1),
                row("Away (cloud).qsp", "Packs", Kind::Folder, 0),
                row("Empty", "Packs", Kind::Folder, 0),
                row("Sunday", "Packs", Kind::Folder, 3),
                row("database_new", "Packs \u{203a} database_new", Kind::Folder, 0),
            ]
        );
        let lines: Vec<String> = [0, 1, 3, 5].iter().map(|at| row_words(&found[*at]).1).collect();
        assert_eq!(
            lines,
            [
                "Library \u{b7} OpenLP \u{203a} data \u{b7} 3\u{a0}songs",
                "Library \u{b7} from OpenLP \u{b7} Copies \u{203a} openlp \u{b7} 3\u{a0}songs",
                "Library \u{b7} from Quelea \u{b7} Packs",
                "Library \u{b7} from Quelea \u{b7} Packs \u{b7} 3\u{a0}songs",
            ]
        );
        let why: Vec<Option<load::Why>> = found.iter().map(|source| source.why.clone()).collect();
        let (empty, refused) = (Some(load::Why::NoSongs), Some(load::Why::NotSongPack));
        assert_eq!(why, [None, None, None, None, empty, None, refused]);
        assert!(found[3].cloud, "it isn't opened");
        assert!(found[0].left.iter().any(|left| left.kind == LeftKind::Bibles), "{:?}", found[0].left);
        for source in [&found[0], &found[1], &found[5]] {
            let (read, problems) = read_again(source, &|| false, &mut Vec::new());
            let titles: Vec<&str> = read.iter().map(|(read, _)| read.song.title.as_str()).collect();
            assert_eq!((titles, problems), (vec!["Harbour", "Lantern", "Meadow"], Vec::new()), "{}", source.name);
        }
    }

    /// OpenLP's song database only in the cloud, by itself in a folder, is said and not opened.
    #[test]
    fn a_song_database_only_in_the_cloud_is_said() {
        let tree = Tree::new("cloud-database");
        tree.write("Copies/openlp/songs.sqlite", b"");
        tree.write("Copies/openlp/other.sqlite", b"");
        let begin = Begin {
            id: 9,
            places: at(&tree, &["Copies"]),
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits: Limits::NORMAL,
            after: None,
            marks: |entry| Marks { hidden: false, cloud: entry.file_name().to_string_lossy().ends_with(".sqlite") },
        };
        let (found, _) = listen(&start_with(Arc::new(AtomicBool::new(false)), begin, || {}).unwrap());
        let [source] = found.as_slice() else { panic!("one: {found:#?}") };
        assert_eq!((source.name.as_str(), source.kind, source.cloud), ("songs.sqlite", Kind::Folder, true));
    }

    #[test]
    fn a_folder_of_songs_with_marks_is_found_with_its_sets_as_playlists() {
        let tree = Tree::new("marked-found");
        let song = b"<song><title>Harbour</title><lyrics>[V1]\n Boats at rest\n</lyrics></song>";
        tree.write("Documents/Worship/Songs/Harbour", song);
        let set = b"<set><slide_groups><slide_group name=\"Harbour\" type=\"song\"/></slide_groups></set>";
        tree.write("Documents/Worship/Sets/Sunday", set);
        // What is beside the two folders is found by itself.
        tree.write("Documents/Worship/Old/Hill.cho", b"{title: Hill}\n{start_of_verse}\nUp the hill\n");
        let found = search(at(&tree, &["Documents"]), Library::default(), Vec::new());
        let kinds: Vec<(&str, Kind)> = found.iter().map(|source| (source.name.as_str(), source.kind)).collect();
        assert_eq!(kinds, [("Worship", Kind::Folder), ("Old", Kind::SongFiles)]);
        assert_eq!(row_words(&found[0]).1, "Song files \u{b7} Documents \u{203a} Worship \u{b7} 1\u{a0}song");
        let [list] = found[0].playlists.as_slice() else { panic!("one playlist: {found:#?}") };
        assert_eq!((found[0].fresh(), list.new.len(), list.missing), (1, 1, 0));
        assert_eq!(read_again(&found[0], &|| false, &mut Vec::new()).0.len(), 1);
    }

    #[test]
    fn a_folder_that_is_one_library_is_one_source_and_the_files_in_it_are_none() {
        use load::library::made_up::{CLOUD, LIST};
        let tree = Tree::new("folder-library");
        let list = format!("River\nFast/Harbour\n{CLOUD}Lantern");
        tree.write(&format!("Documents/Our Church/{LIST}"), list.as_bytes());
        // One inside it, and song files: none is a source by itself.
        tree.write(&format!("Documents/Our Church/Old/{LIST}"), b"Morning");
        for name in ["One", "Two"] {
            tree.write(&format!("Documents/Our Church/Old/{name}.cho"), b"{title: Hill}\n{start_of_verse}\nUp\n");
        }
        // Whatever Documents looks like, what is in it is looked through.
        tree.write(&format!("Documents/{LIST}"), b"Valley");
        let documents = Looked { name: PlaceName::Usual(Usual::Documents), ..at(&tree, &["Documents"]).remove(0) };
        let found = search(vec![documents], Library::default(), Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        assert_eq!((source.name.as_str(), source.kind, source.fresh()), ("Our Church", Kind::Folder, 2));
        // Library by library, in each those that can't come first: whatever order the disk gives.
        let listed: Vec<(&str, &str, bool)> = source
            .listed
            .iter()
            .map(|song| {
                let away = song.is == Is::Out(NoWords::InCloud);
                (song.library.as_deref().unwrap_or_default(), song.title.as_str(), away)
            })
            .collect();
        let expected = [("Fast", "Harbour", false), ("Our Church", "Lantern", true), ("Our Church", "River", false)];
        assert_eq!(listed, expected);
        assert!(source.caution.is_some(), "a song that can't come is said on the row");
        // Read again for the import, each song with the library it names.
        let mut out = Vec::new();
        let (songs, problems) = read_again(source, &|| false, &mut out);
        let libraries: Vec<Option<&str>> = songs.iter().map(|(read, _)| read.library.as_deref()).collect();
        assert_eq!((libraries, problems), (vec![None, Some("Fast")], Vec::new()));
        assert_eq!(out, [("Lantern".to_owned(), NoWords::InCloud)]);
        // Stopped in the middle, no more of it comes.
        let asked = std::cell::Cell::new(0);
        let until = || asked.replace(asked.get() + 1) >= 1;
        assert_eq!(read_again(source, &until, &mut Vec::new()).0.len(), 1);
        // A folder somebody added may be one itself, and is called by its name.
        let place = PlaceName::Folder("Our Church".to_owned());
        let whole = Where { place: place.clone(), parts: Vec::new() };
        assert_eq!(library_name(&whole, Kind::Folder), "Our Church");
        let songs = Where { place, parts: vec!["Songs".to_owned()] };
        assert_eq!(library_name(&songs, Kind::Folder), "Our Church");
    }

    #[test]
    fn the_playlists_of_a_library_are_listed_and_none_is_ticked_and_bring_their_songs() {
        use load::library::made_up::{CLOUD, LIST, PLAYLIST};
        let tree = Tree::new("folder-playlists");
        let sunday = format!("{PLAYLIST}Sunday|River|Fast/Harbour|River|{CLOUD}Lantern|Gone");
        let list = format!("River\nFast/Harbour\nHill\n{CLOUD}Lantern\n{sunday}\n{PLAYLIST}Evening|Hill");
        tree.write(&format!("Our Church/{LIST}"), list.as_bytes());
        let river = Arc::new(sp_model::parse_song_text("River", "[Verse 1]\nThe words of River"));
        let have = Library { songs: vec![river], ..Library::default() };
        let found = search(at(&tree, &["Our Church"]), have, Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        let lists: Vec<(usize, usize)> = source.playlists.iter().map(|list| (list.new.len(), list.missing)).collect();
        assert_eq!((source.fresh(), lists), (2, vec![(1, 2), (1, 0)]), "River is here, two aren't there");
        // Each playlist left its timer: one kind of thing, and both are counted.
        assert_eq!(source.left, [LeftBehind { kind: LeftKind::Timers, count: 2, names: Vec::new() }]);
        let (songs, _) = read_again(source, &|| false, &mut Vec::new());
        let keys: Vec<Option<&str>> = songs.iter().map(|(read, _)| read.key.as_deref()).collect();
        assert_eq!(keys, [Some("River"), Some("Fast/Harbour"), Some("Hill")]);
        // Nothing of it is ticked but its songs.
        let mut card = Card::default();
        card.add(source.clone());
        assert_eq!((card.new_ticked(), card.lists.len()), (2, 0));
        // The songs of a playlist come with it, ticked or not.
        card.ticked[0] = false;
        assert!(!card.brings_any());
        card.tick_lists(0, &[0], true);
        assert_eq!((card.new_ticked(), card.chosen()), (1, vec![0]));
        let picks = card.picks();
        assert_eq!((picks.len(), picks[0].songs, picks[0].lists.len()), (1, false, 1));
        card.ticked[0] = true;
        card.tick_songs(&source.new, false);
        assert_eq!(card.new_ticked(), 1, "unticked by themselves, too");
        // The list to choose from is searched by name.
        let mut choosing = Choosing::lists_of(0);
        choosing.query = "even".to_owned();
        assert_eq!(choosing.lists_shown(&source.playlists), [1]);
    }

    /// From the folder on the disk to the playlist in the app, and back out with one Undo.
    #[test]
    fn a_library_of_documents_brings_its_playlist_with_its_songs_and_undo_takes_it_back() {
        use crate::service::{Item, Services};
        let tree = load::pro_library::tests::library("pro-library-whole");
        // What is beside its own folders is found by itself, as before.
        tree.write("Church/Old exports/Hill.cho", b"{title: Hill}\n{start_of_verse}\nUp the hill\n");
        let found = search(at(&tree, &["Church"]), Library::default(), Vec::new());
        let kinds: Vec<Kind> = found.iter().map(|source| source.kind).collect();
        assert_eq!(kinds, [Kind::Folder, Kind::SongFiles], "each once: {found:#?}");
        let source = &found[0];
        let [list] = source.playlists.as_slice() else { panic!("one playlist: {source:#?}") };
        assert_eq!((source.name.as_str(), source.fresh(), list.new.len(), list.missing), ("Church", 2, 2, 1));
        let from: Vec<&str> = source.libraries.named.iter().map(|(_, _, library)| &**library).collect();
        assert_eq!(from, ["Main", "Youth"], "where its playlist takes each song from");
        // The import has the songs by the same keys, each for the library it was in.
        let (songs, problems) = read_again(source, &|| false, &mut Vec::new());
        let songs: Vec<(String, String, String)> =
            songs.into_iter().map(|(read, _)| (read.key.unwrap(), read.library.unwrap(), read.song.title)).collect();
        let song = |key: &str, library: &str, title: &str| (key.to_owned(), library.to_owned(), title.to_owned());
        let expected = [
            song("Main/Lantern Song.pro", "Main", "Lantern Song"),
            song("Youth/Harbour Lights.pro", "Youth", "Harbour Lights"),
        ];
        assert_eq!((songs.as_slice(), problems), (&expected[..], Vec::new()));
        // Its playlist, made of the songs that are in.
        let mut services = Services::default();
        let report = Uuid::new_v4();
        let place =
            |key: &str| songs.iter().find(|(have, ..)| have == key).map(|(key, _, title)| Item::song(key, title));
        let (made, mut came) = playlists_in::made(&list.list, playlists_in::mark(report, 1, &list.list), place);
        playlists_in::put(&mut services, made, &mut came);
        let kept = |name: &str| Item::Placeholder { name: name.to_owned() };
        let items = [
            Item::Header { name: "Worship".to_owned() },
            Item::song("Main/Lantern Song.pro", "Lantern Song"),
            kept("Gone Song"),
            kept("Dawn"),
            Item::song("Youth/Harbour Lights.pro", "Harbour Lights"),
        ];
        assert_eq!((services.list[1].name.as_str(), services.list[1].items.as_slice()), ("Sunday", &items[..]));
        assert_eq!((came.missing, came.kept), (vec!["Gone Song".to_owned()], vec!["Dawn".to_owned()]));
        assert_eq!((came.by_name.len(), came.orders.len()), (1, 1));
        // Undo: nobody changed it.
        let went = playlists_in::that_go(&services, &playlists_in::of_import(&services, report));
        assert_eq!(went, [1]);
    }

    /// However many libraries lie about, their playlists together keep within the search's room.
    #[test]
    fn the_playlists_of_all_the_libraries_found_share_one_room() {
        let tree = Tree::new("lists-room");
        let names = ["First", "Other", "Third"];
        for name in names {
            let list = format!("{name}\n{}{}|{name}\n", load::library::made_up::PLAYLIST, "Sunday ".repeat(100));
            tree.write(&format!("{name}/{}", load::library::made_up::LIST), list.as_bytes());
        }
        let no_stop = || Arc::new(AtomicBool::new(false));
        let found = |lists: usize| {
            let limits = Limits { lists, ..Limits::NORMAL };
            listen(&search_within(no_stop(), at(&tree, &names), limits, || {})).0
        };
        let all = found(MOST_LISTS);
        let sizes: Vec<usize> = all.iter().map(|source| playlists_in::held(&source.playlists[0])).collect();
        assert!(sizes.len() == 3 && sizes[0] > 700, "the names count: {sizes:?}");
        // Each has room by itself, and two together.
        let few = found(sizes.iter().sum::<usize>() - 1);
        let kept: usize = few.iter().map(|source| source.playlists.len()).sum();
        assert_eq!(kept, 2);
        for source in &few {
            let unread = matches!(
                source.said.as_slice(),
                [Said::PlaylistsUnread { why: NotRead::Reader(sp_model::Reason::PlaylistsTooLarge), .. }]
            );
            assert_eq!((source.fresh(), unread), (1, source.playlists.is_empty()), "its song comes all the same");
        }
    }

    /// A folder library of two: Main, with a song of its own and one that is in the old copy too,
    /// and the old copy, with that one, one here already and one of its own that a playlist names.
    pub(crate) fn two_libraries() -> Card {
        let song =
            |title: &str, library: &str, is| Listed { title: title.to_owned(), is, library: Some(library.into()) };
        let list = sp_model::carried::CarriedPlaylist { name: "Sunday".to_owned(), ..Default::default() };
        let tree = Tree::new("two-libraries");
        let file = tree.write("Songs/One.cho", b"{title: One}\n{start_of_verse}\nA line\n");
        let mut found = search(at(&tree, &["Songs"]), Library::default(), Vec::new());
        let source = Source {
            name: "Church".to_owned(),
            read: Read::Files(vec![file]),
            songs: 5,
            here: 1,
            twice: 1,
            listed: vec![
                song("Harbour", "Main", Is::Twice(1)),
                song("River", "Main", Is::New(2)),
                song("Harbour", "Old copy", Is::New(1)),
                song("Lantern", "Old copy", Is::New(3)),
                song("Morning", "Old copy", Is::Here),
            ],
            new: vec![1, 3, 2],
            libraries: Libraries {
                named: vec![(0, 1, "Old copy".into()), (0, 3, "Old copy".into())],
                ..Libraries::default()
            },
            playlists: vec![playlists_in::Found { list: Arc::new(list), new: vec![1, 3], missing: 0 }],
            ..found.remove(0)
        };
        let mut card = Card::default();
        card.add(source);
        card
    }

    #[test]
    fn a_whole_library_is_left_out_and_what_another_has_too_comes_from_there() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut card = two_libraries();
            let counted = |name: &str, new: usize| (Arc::<str>::from(name), new);
            assert_eq!(card.sources[0].library_counts(), [counted("Main", 1), counted("Old copy", 2)]);
            card.leave_library(0, "Old copy", true);
            let source = &card.sources[0];
            assert_eq!((source.new.as_slice(), source.twice, source.passed_over()), (&[1, 2][..], 0, 3));
            assert_eq!(source.listed[0].is, Is::New(1), "from the one that comes");
            assert_eq!((card.new_ticked(), source.notes().as_deref()), (2, Some("Left out: Old copy")));
            // A playlist's songs come all the same, and the row says from where: only the one
            // that no library that comes has.
            card.tick_lists(0, &[0], true);
            assert_eq!(card.new_ticked(), 3);
            assert_eq!(
                card.sources[0].notes().unwrap(),
                "Left out: Old copy. 1 song from Old copy comes with your playlists"
            );
            card.tick_lists(0, &[0], false);
            // With both out nothing comes, and the row can still take them back.
            card.leave_library(0, "Main", true);
            assert_eq!((card.new_ticked(), card.songs_chosen(0), card.sources[0].can_import()), (0, false, true));
            card.take_libraries_back(0);
            assert_eq!((card.new_ticked(), card.sources[0].notes()), (3, None));
        });
    }

    #[test]
    fn a_song_unticked_where_it_would_come_from_is_said_to_come_with_the_playlist() {
        let mut card = two_libraries();
        card.leave_library(0, "Old copy", true);
        card.tick_lists(0, &[0], true);
        let from_old =
            |card: &Card| card.sources[0].libraries.with_lists.iter().map(|(_, songs)| *songs).sum::<usize>();
        assert_eq!(from_old(&card), 1, "Harbour comes from Main");
        card.tick_songs(&[1], false);
        assert_eq!(from_old(&card), 2, "unticked there, only the playlist brings it");
        card.tick_songs(&[1], true);
        assert_eq!(from_old(&card), 1);
        card.tick(0, false);
        assert_eq!((from_old(&card), card.new_ticked()), (2, 2), "nothing of Main comes");
        // The playlist names the song in Main as well: it comes from there.
        card.sources[0].libraries.named.push((0, 1, "Main".into()));
        card.tick(0, false);
        assert_eq!(from_old(&card), 1);
        // With the old copy back in there is nothing to say.
        card.leave_library(0, "Old copy", false);
        assert_eq!(from_old(&card), 0);
    }

    #[test]
    fn the_songs_to_choose_from_are_under_their_libraries_names() {
        let mut card = two_libraries();
        let mut choosing = Choosing::of(0);
        let library = |name: &str, new, ticked| ChoosingRow::Library { name: name.into(), new, ticked };
        let song = ChoosingRow::Song;
        assert_eq!(
            card.choosing_rows(&mut choosing),
            [library("Main", 1, 1), song(0), song(1), library("Old copy", 2, 2), song(2), song(3), song(4)]
        );
        // Unticked by itself, the count says so; left out, the library is one row.
        card.tick_songs(&[3], false);
        assert!(card.choosing_rows(&mut choosing).contains(&library("Old copy", 2, 1)));
        card.leave_library(0, "Old copy", true);
        let rows = card.choosing_rows(&mut choosing);
        assert_eq!(rows, [library("Main", 2, 2), song(0), song(1), library("Old copy", 2, 0)]);
        // Only the names over what the words looked for find.
        choosing.query = "river".to_owned();
        assert_eq!(card.choosing_rows(&mut choosing), [library("Main", 2, 2), song(1)]);
        // Back in, with every song it has.
        card.leave_library(0, "Old copy", false);
        assert!(card.without.is_empty());
        // One library has no name over it.
        let one = &mut card.sources[0];
        one.listed.iter_mut().for_each(|song| song.library = Some("Main".into()));
        assert!(one.library_counts().is_empty());
    }

    #[test]
    fn an_import_passes_over_a_library_left_out_but_for_the_songs_its_playlists_name() {
        let tree = load::pro_library::tests::library("pro-library-left-out");
        let mut found = search(at(&tree, &["Church"]), Library::default(), Vec::new());
        let source = &mut found[0];
        source.leave_out("Youth", true);
        let titles = |source: &Source| -> Vec<String> {
            read_again(source, &|| false, &mut Vec::new()).0.into_iter().map(|(read, _)| read.song.title).collect()
        };
        assert_eq!((source.fresh(), titles(source)), (1, vec!["Lantern Song".to_owned()]));
        source.libraries.but.insert("Youth/Harbour Lights.pro".to_owned());
        assert_eq!(titles(source), ["Lantern Song", "Harbour Lights"]);
    }

    #[test]
    fn a_library_whose_titles_may_be_wrong_shows_one_on_its_row_and_never_in_the_log() {
        use sp_model::older_song_database_example::{Song, files};
        let tree = Tree::new("database-letters");
        let title = b"\xd2\xe8\xf5\xe0\xff \xed\xee\xf7\xfc".to_vec();
        let (songs, words) = files(&[Song { title, words: b"Morning light".to_vec(), ..Song::default() }]);
        tree.write("Data/Songs.MB", &words);
        tree.write("Data/Songs.DB", &songs);
        let found = search(at(&tree, &["Data"]), Library::default(), Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        assert_eq!((source.songs, &source.caution, source.said.len()), (1, &None, 1));
        assert!(source.notes().unwrap().contains("Тихая ночь"), "{:?}", source.notes());
        // What the import is told of it goes into the log.
        let (songs, problems) = read_again(source, &|| false, &mut Vec::new());
        assert_eq!((songs.len(), problems), (1, Vec::new()));
    }

    #[test]
    fn a_library_with_no_song_that_can_come_says_why_and_brings_nothing() {
        use sp_model::song_database_example::{Song, files};
        let tree = Tree::new("database-empty");
        let (songs, words) = files(&[Song::new("One", None), Song::new("Two", None)]);
        tree.write("Data/SongWords.db", &words);
        tree.write("Data/Songs.db", &songs);
        let found = search(at(&tree, &["Data"]), Library::default(), Vec::new());
        assert_eq!((found.len(), found[0].why.clone()), (1, None), "{found:#?}");
        assert!(!found[0].can_import() && found[0].can_choose());
        assert_eq!(found[0].name, "Songs", "no folder says more");
        let (songs, words) = files(&[]);
        tree.write("Data/SongWords.db", &words);
        tree.write("Data/Songs.db", &songs);
        let found = search(at(&tree, &["Data"]), Library::default(), Vec::new());
        assert_eq!(found[0].why, Some(load::Why::NoSongs));
    }

    #[test]
    fn songs_unticked_one_by_one_stay_out_of_every_source_they_are_in() {
        let tree = Tree::new("choose");
        database(&tree, "Documents/One");
        database(&tree, "Documents/Two");
        let mut card = Card::default();
        for source in search(at(&tree, &["Documents"]), Library::default(), Vec::new()) {
            card.add(source);
        }
        assert_eq!((card.chosen(), card.new_ticked()), (vec![0, 1], 3));
        let new = card.sources[0].new.clone();
        card.tick_songs(&new[..1], false);
        assert_eq!((card.chosen(), card.new_ticked()), (vec![0, 1], 2));
        assert_eq!(card.songs_ticked(&card.sources[1]), 2);
        // Another in place of it: as many, counted anew all the same.
        card.tick_songs(&new[..1], true);
        card.tick_songs(&new[1..2], false);
        assert_eq!(card.new_ticked(), 2);
        card.tick_songs(&new, false);
        assert_eq!((card.chosen(), card.new_ticked()), (Vec::new(), 0));
        card.tick_songs(&new, true);
        assert_eq!((card.chosen(), card.new_ticked()), (vec![0, 1], 3));
        // Looked for by words of the title, in any order and case.
        let mut choosing = Choosing::of(0);
        let titles = |choosing: &mut Choosing, query: &str| -> Vec<String> {
            choosing.query = query.to_owned();
            let listed = &card.sources[0].listed;
            choosing.shown(listed).iter().map(|at| listed[*at].title.clone()).collect()
        };
        assert_eq!(titles(&mut choosing, "").len(), 5);
        assert_eq!(titles(&mut choosing, "SONG har"), ["Harbour Song", "Harbour Song"]);
        assert_eq!(titles(&mut choosing, "nothing of it"), Vec::<String>::new());
        assert_eq!(titles(&mut choosing, " river "), ["river song"]);
    }

    #[test]
    fn what_came_of_an_import_stopped_or_with_songs_left_out_is_said() {
        let out = vec![("One".to_owned(), NoWords::Empty), ("Two".to_owned(), NoWords::Missing)];
        let from = vec![("Songs".to_owned(), 812)];
        let brought = Brought { came: 812, from: from.clone(), out, ..Brought::default() };
        assert_eq!(brought_words(&brought).concat(), "812 songs came in: Songs (812). 2 could not come in.");
        let wordless = vec![("One".to_owned(), vec!["Interlude".to_owned()])];
        let brought = Brought { came: 812, from: from.clone(), wordless, ..Brought::default() };
        assert_eq!(
            brought_words(&brought).concat(),
            "812 songs came in: Songs (812). 1 song has a part with a name and no words, which was left out: One (Interlude)."
        );
        let brought = Brought { came: 812, from, stopped: true, ..Brought::default() };
        assert_eq!(
            brought_words(&brought).concat(),
            "812 songs came in: Songs (812). It was stopped, so the others didn\u{2019}t come in."
        );
    }

    #[test]
    fn two_copies_ticked_together_count_their_new_songs_once() {
        let tree = tree("twice");
        let mut card = Card::default();
        for source in search(at(&tree, &["Documents", "Downloads"]), Library::default(), Vec::new()) {
            card.add(source);
        }
        let copies = card.chosen();
        assert_eq!(copies.len(), 2, "both copies start ticked, the damaged songbook not: {:?}", card.ticked);
        assert_eq!(card.new_ticked(), 7, "the same seven songs");
        card.ticked[copies[0]] = false;
        assert_eq!(card.new_ticked(), 7);
        card.ticked[copies[1]] = false;
        assert_eq!(card.new_ticked(), 0);
        // A source that can't be read can't be ticked into the count.
        let broken = card.sources.iter().position(|source| source.why.is_some()).unwrap();
        card.ticked[broken] = true;
        assert_eq!((card.chosen().len(), card.new_ticked()), (0, 0));
    }

    #[test]
    fn the_library_and_data_folder_itself_is_never_listed() {
        let tree = tree("own");
        // The data folder named as one never to list, though it holds a songbook and no marker.
        tree.write("Documents/Data/Songbooks/Ours.sps", sp_model::songbook_examples::SONGBOOK);
        let skip = vec![tree.0.join("Documents/Data")];
        let found = search(at(&tree, &["Documents"]), Library::default(), skip.clone());
        assert!(found.iter().all(|source| !source.path.starts_with(&skip[0])), "{found:#?}");
        assert_eq!(found.len(), 1, "the old laptop's songbook alone: {found:#?}");
        // Looked for directly, as a folder added, it still isn't.
        let added = vec![Looked { name: PlaceName::Folder("Data".to_owned()), folders: skip.clone(), shallow: false }];
        assert!(search(added, Library::default(), skip).is_empty());
    }

    #[test]
    fn stop_ends_the_search_at_once_and_keeps_what_was_found() {
        let tree = tree("stop");
        // Stop is pressed as the first source found is told of (the second wake: the first says
        // where it is looking), on the search's own thread, so nothing races it.
        let stop = Arc::new(AtomicBool::new(false));
        let wakes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (pressed, seen) = (stop.clone(), wakes.clone());
        let wake = move || {
            if seen.fetch_add(1, Ordering::Relaxed) == 1 {
                pressed.store(true, Ordering::Relaxed);
            }
        };
        let search = search_within(stop, at(&tree, &["Downloads", "Documents"]), Limits::NORMAL, wake);
        let (found, ended) = listen(&search);
        assert_eq!(ended, Ended::Stopped, "it says it was stopped");
        // Downloads' first songbook (the damaged one, by name) is kept; nothing after it.
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].name, "Broken.sps");
        // A stopped search's late messages are never taken for another's.
        let (tx, rx) = channel();
        tx.send((6, Found::Done(Ended::Everywhere))).unwrap();
        tx.send((7, Found::Looking(PlaceName::Folder("Here".to_owned())))).unwrap();
        let other = Search { id: 7, stop: Arc::new(AtomicBool::new(false)), rx, thread: None };
        assert!(matches!(other.said().as_slice(), [Found::Looking(_)]));
        // A thread that ended without saying how went wrong: the search failed, never finished.
        drop(tx);
        assert!(matches!(other.said().as_slice(), [Found::Done(Ended::Failed)]));
    }

    #[test]
    fn a_songbook_copied_while_open_or_cut_short_says_so_in_its_row() {
        let tree = Tree::new("cautions");
        tree.write("Old laptop/spData.sqlite", sp_model::songbook_examples::DATABASE);
        tree.write("Old laptop/spData.sqlite-wal", b"changes not yet in the database");
        // A text songbook in SoftProjector's layout, cut part way through its third song.
        let lines: Vec<String> = (1..=3)
            .map(|n| format!("{n}#$#Song {n}#$#0#$##$##$##$#Verse 1@%Line {n} for the test#$##$#left#$#"))
            .collect();
        let whole = format!("##4\n##Cut book\n##\n{}", lines.join("\n"));
        tree.write("Downloads/Cut.sps", &whole.as_bytes()[..whole.len() - 12]);
        let found = search(at(&tree, &["Old laptop", "Downloads"]), Library::default(), Vec::new());
        // Copied while open is about the file: said once, on its first row, for all its libraries.
        let open: Vec<&Source> = found.iter().filter(|source| source.path.ends_with("spData.sqlite")).collect();
        assert!(open.len() > 1, "the database holds more than one songbook: {open:#?}");
        let said = format!(
            "Copied while it was open in SoftProjector: the latest changes to this file\u{2019}s {} libraries may be missing",
            open.len()
        );
        assert_eq!(open[0].caution.as_deref(), Some(said.as_str()), "{}", open[0].name);
        for source in &open[1..] {
            assert_eq!(source.caution, None, "{} says it again", source.name);
        }
        assert!(open.iter().all(|source| source.can_import()), "they can still be brought in");
        // A file of one songbook keeps the row's own words; what is about one songbook is said
        // on each row, after what is about the file.
        let open = load::Caution { said: String::new(), short: "Open.".to_owned(), whole_file: true };
        let cut = load::Caution { said: String::new(), short: "Cut.".to_owned(), whole_file: false };
        assert_eq!(rows_cautions(vec![open.clone()], 1), [Some("Open.".to_owned())]);
        assert_eq!(
            rows_cautions(vec![cut, open], 3),
            [
                Some(
                    "Copied while it was open in SoftProjector: the latest changes to this file\u{2019}s 3 libraries may be missing Cut."
                        .to_owned()
                ),
                Some("Cut.".to_owned()),
                Some("Cut.".to_owned()),
            ]
        );
        assert_eq!(rows_cautions(Vec::new(), 2), [None, None]);
        let cut = found.iter().find(|source| source.name == "Cut book").unwrap();
        assert_eq!(cut.songs, 2, "the song it ends in is left out");
        assert_eq!(
            cut.caution.as_deref(),
            Some("Cut short when it was copied or downloaded: its last songs are missing"),
            "{cut:#?}"
        );
        // A count and its word stay together under the row.
        assert_eq!(row_words(cut).1, "Library \u{b7} from SoftProjector \u{b7} Downloads \u{b7} 2\u{a0}songs");
    }

    #[test]
    fn a_song_twice_in_one_source_is_counted_once_and_said() {
        // Two files of one song (its title and words) and another: three songs, two new, one
        // found twice, and nothing "already here" (the library has neither).
        let tree = Tree::new("twice-in-one");
        tree.write("Songs/Morning Light.cho", song_text("Morning Light").as_bytes());
        tree.write("Songs/Morning Light copy.cho", song_text("Morning Light").as_bytes());
        tree.write("Songs/River Song.cho", song_text("River Song").as_bytes());
        let found = search(at(&tree, &["Songs"]), Library::default(), Vec::new());
        assert_eq!(found.len(), 1, "{found:#?}");
        let songs = &found[0];
        assert_eq!((songs.songs, songs.fresh(), songs.here, songs.twice), (3, 2, 0, 1), "{songs:#?}");
        assert_eq!(row_words(songs).2, "2 new \u{b7} 1 found twice");
        // A song here already and found twice is here, not twice.
        let river = load::import_file(&tree.0.join("Songs/River Song.cho")).unwrap();
        let library = Library {
            songs: vec![Arc::new(load::as_imported(river, Path::new("River Song.cho")))],
            ..Library::default()
        };
        tree.write("Songs/River Song copy.cho", song_text("River Song").as_bytes());
        let found = search(at(&tree, &["Songs"]), library, Vec::new());
        let songs = &found[0];
        assert_eq!((songs.songs, songs.fresh(), songs.here, songs.twice), (4, 1, 2, 1), "{songs:#?}");
        assert_eq!(row_words(songs).2, "1 new \u{b7} 2 already here \u{b7} 1 found twice");
        // What came of an import names only the sources songs came in from, and says the songs
        // found in more than one place came in once.
        let brought = Brought {
            came: 7,
            from: vec![("Zkouška".to_owned(), 7), ("Zkouška".to_owned(), 0)],
            left_out: 0,
            twice: 7,
            ..Brought::default()
        };
        assert_eq!(
            brought_words(&brought).concat(),
            "7 songs came in: Zkouška (7). 7 found in more than one place came in once."
        );
    }

    #[test]
    fn what_went_wrong_bringing_songs_in_is_kept_in_the_notices_words() {
        use crate::i18n::{Language, with_language};
        with_language(Language::English, || {
            let mut card = Card::default();
            card.import_ended(false, None);
            assert_eq!(card.problem, None, "nothing went wrong");
            // It couldn't start: why, as the notice said it.
            card.import_refused("Songs are being brought in already.");
            assert_eq!(card.problem.as_deref(), Some("Songs are being brought in already."));
            // It ended: stopped part way, then what it couldn't read, the first three named and
            // how many more, as the notice names them.
            assert_eq!(problems_words(&[]), None);
            let problems: Vec<String> = (1..=5).map(|n| format!("Song {n}.txt: not a song")).collect();
            let trouble = problems_words(&problems).expect("five couldn't be read");
            assert!(trouble.starts_with("Song 1.txt: not a song Song 2.txt: not a song Song 3.txt"), "{trouble}");
            assert!(!trouble.contains("Song 4") && trouble.ends_with(" and 2 more"), "{trouble}");
            card.import_ended(true, Some(&trouble));
            assert_eq!(card.problem, Some(format!("{} {trouble}", import_failed_words())));
            card.import_ended(false, Some("Hymns.sps: not a songbook"));
            assert_eq!(card.problem.as_deref(), Some("Hymns.sps: not a songbook"));
            // One that went well takes it back.
            card.import_ended(false, None);
            assert_eq!(card.problem, None);
        });
    }

    /// A song document that can't be read isn't left out without a word: its folder's row says how
    /// many, and the import names each. Another program's file of that ending alone is no library.
    #[test]
    fn documents_that_cant_be_read_are_said_and_named_by_the_import() {
        let tree = Tree::new("refused-documents");
        tree.write("Main/Lantern Song.pro", &sp_model::pro_example::document());
        tree.write("Main/Broken.pro", b"not a song document");
        tree.write("Main/Torn.pro", b"nor is this one");
        tree.write("Program/app.pro", b"TEMPLATE = app\nSOURCES += main.cpp\n");
        let found = search(at(&tree, &["Main", "Program"]), Library::default(), Vec::new());
        assert_eq!(found.len(), 1, "{found:#?}");
        let main = &found[0];
        assert_eq!((main.songs, main.why.as_ref()), (1, None));
        assert_eq!(
            main.caution.as_deref(),
            Some("2 more song files here couldn\u{2019}t be read, so they won\u{2019}t come in")
        );
        let (songs, problems) = read_again(main, &|| false, &mut Vec::new());
        assert_eq!((songs.len(), problems.len()), (1, 2), "{problems:?}");
        for name in ["Broken.pro", "Torn.pro"] {
            assert!(problems.iter().any(|said| said.contains(name)), "{name}: {problems:?}");
        }
    }

    /// A source read again by itself, with all the room this computer has.
    fn read_again(source: &Source, until: &dyn Fn() -> bool, out: &mut Vec<LeftOut>) -> (Vec<ReadSong>, Vec<String>) {
        let mut room = Room::here();
        let (songs, mut problems) = read_within(source, until, out, &mut Wanted::default(), &mut room);
        problems.extend(room.said());
        (songs, problems)
    }

    /// A small database or songbook can make more songs than there is room for: they are counted
    /// one by one, those there is room for come, and it is said how many didn't.
    #[test]
    fn a_library_is_read_as_far_as_there_is_room_and_says_how_many_songs_are_missing() {
        use sp_model::song_database_example::{Song, files, rich_text};
        let tree = Tree::new("room-library-part");
        let words = || rich_text(&[("Verse 1", &["A line made up for this test"])]);
        let titles = ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5"];
        let (songs, words) = files(&titles.map(|title| Song::new(title, words())));
        tree.write("Data/SongWords.db", &words);
        tree.write("Data/Songs.db", &songs);
        tree.write("Books/Hymns.sps", sp_model::songbook_examples::SONGBOOK);
        for folder in ["Data", "Books"] {
            let found = search(at(&tree, &[folder]), Library::default(), Vec::new());
            let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
            // With room for them all, all come.
            let (whole, told) = read_again(source, &|| false, &mut Vec::new());
            assert_eq!((whole.len(), told), (source.songs, Vec::new()));
            let two: usize = whole[..2].iter().map(|(read, _)| held(read)).sum();
            let missing = source.songs - 2;
            let said = format!(
                "{} was only partly read: {missing} songs were left out, as this import is too large.",
                source.name
            );
            let mut room = Room::of(two);
            let read = read_within(source, &|| false, &mut Vec::new(), &mut Wanted::default(), &mut room);
            assert_eq!((read.0.len(), read.1.len()), (2, 0));
            assert_eq!((room.held(), room.said()), (two, vec![said.clone()]));
            // After other files, it may fit by itself.
            let mut room = Room::of(two + 1);
            assert!(room.takes(1));
            assert_eq!(read_within(source, &|| false, &mut Vec::new(), &mut Wanted::default(), &mut room).0.len(), 2);
            assert_eq!(room.said(), [format!("{said} Import it by itself.")]);
        }
    }

    /// A library brought in only in part goes on where it ended when it is imported again: the
    /// songs here already, and those unticked, take no room and aren't said to be missing.
    #[test]
    fn a_library_imported_again_goes_on_where_there_was_no_more_room() {
        use sp_model::song_database_example::{Song, files, rich_text};
        let tree = Tree::new("room-library-again");
        let words = || rich_text(&[("Verse 1", &["A line made up for this test"])]);
        let titles = ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5", "Song 6"];
        let (songs, words) = files(&titles.map(|title| Song::new(title, words())));
        tree.write("Data/SongWords.db", &words);
        tree.write("Data/Songs.db", &songs);
        let found = search(at(&tree, &["Data"]), Library::default(), Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        let whole = read_again(source, &|| false, &mut Vec::new()).0;
        let two: usize = whole[..2].iter().map(|(read, _)| held(read)).sum();
        let key =
            |(read, path): &ReadSong| load::import_key(&load::as_imported(read.song.clone(), path), &read.files());
        let mut wanted = Wanted { without: HashSet::from([key_hash(&key(&whole[2]))]), ..Wanted::default() };
        let import = |wanted: &mut Wanted| {
            let mut room = Room::of(two);
            let read = read_within(source, &|| false, &mut Vec::new(), wanted, &mut room).0;
            wanted.have.keys.extend(read.iter().map(|song| (key(song), 0)));
            let titles: Vec<String> = read.into_iter().map(|(read, _)| read.song.title).collect();
            (titles, room.said())
        };
        let (first, said) = import(&mut wanted);
        assert_eq!((first, wanted.here), (vec!["Song 1".to_owned(), "Song 2".to_owned()], 0));
        assert!(said.len() == 1 && said[0].contains(": 3 songs were left out"), "{said:?}");
        let (second, said) = import(&mut wanted);
        assert_eq!((second, wanted.here), (vec!["Song 4".to_owned(), "Song 5".to_owned()], 2));
        assert!(said.len() == 1 && said[0].contains(": 1 song was left out"), "{said:?}");
        assert_eq!(import(&mut wanted), (vec!["Song 6".to_owned()], Vec::new()));
    }

    /// Of a library half here already, a playlist has both halves: the songs that come now, and those
    /// that don't, as they are here or came in before. Unticked songs come when it names them.
    #[test]
    fn a_playlist_finds_the_songs_here_already_and_those_that_came_from_another_copy() {
        use load::library::made_up::{LIST, PLAYLIST};
        let tree = Tree::new("half-here");
        let sunday = format!("{PLAYLIST}Sunday|River|New/Harbour|Hill|Old/Harbour|Gone");
        let list = format!("River\nNew/Harbour\nHill\nValley\nMorning\nOld/Harbour\n{sunday}");
        tree.write(&format!("Church/{LIST}"), list.as_bytes());
        let found = search(at(&tree, &["Church"]), Library::default(), Vec::new());
        let [source] = found.as_slice() else { panic!("one library: {found:#?}") };
        let whole = read_again(source, &|| false, &mut Vec::new()).0;
        let key = |at: usize| {
            load::import_key(&load::as_imported(whole[at].0.song.clone(), &whole[at].1), &load::Files::Untold)
        };
        assert_eq!((whole.len(), key(1) == key(5)), (6, true), "Harbour is in both");
        let all = || Wanted {
            have: HashMap::from([(key(0), 7), (key(2), 3), (key(4), 5)]).into(),
            without: HashSet::from([key_hash(&key(1)), key_hash(&key(3))]),
            named: playlists_in::songs_of(&source.playlists),
            ..Wanted::default()
        };
        // Room for one Harbour, not for both.
        let mut room = Room::of(held(&whole[1].0));
        let mut first = all();
        let (songs, told) = read_within(source, &|| false, &mut Vec::new(), &mut first, &mut room);
        let keys: Vec<Option<&str>> = songs.iter().map(|(read, _)| read.key.as_deref()).collect();
        assert_eq!((keys, first.here, told, room.said()), (vec![Some("New/Harbour")], 3, Vec::new(), Vec::new()));
        let mut landed = Landed::default();
        for (read, _) in songs {
            landed.came(0, read.key, read.hash, 10);
        }
        landed.there(0, std::mem::take(&mut first.there));
        // Another copy of it in the same import: all of it is here or came, and nothing is missing.
        assert!(room.is_full());
        assert!(read_within(source, &|| false, &mut Vec::new(), &mut first, &mut room).0.is_empty());
        assert!(room.said().is_empty(), "{:?}", room.said());
        landed.there(1, first.there);
        for copy in [0, 1] {
            let places = ["River", "New/Harbour", "Hill", "Old/Harbour", "Gone"].map(|key| landed.place(copy, key));
            assert_eq!(places, [Some(7), Some(10), Some(3), Some(10), None]);
        }
        // From a songbook, whose songs have no keys, it is found too.
        let mut landed = Landed::default();
        landed.came(0, None, key_hash(&key(1)), 10);
        landed.there(1, vec![("Old/Harbour".to_owned(), There::With(key_hash(&key(5))))]);
        assert_eq!((landed.place(1, "Old/Harbour"), landed.place(0, "Old/Harbour")), (Some(10), None));
        // Read first from a library left out, for the playlist, it still comes from the one that comes.
        let mut source = source.clone();
        source.leave_out("New", true);
        source.libraries.but = playlists_in::songs_of(&source.playlists);
        let mut wanted = Wanted { without: HashSet::new(), ..all() };
        wanted.have.keys.insert(key(3), 6);
        let mut room = Room::of(held(&whole[1].0));
        let songs = read_within(&source, &|| false, &mut Vec::new(), &mut wanted, &mut room).0;
        assert_eq!((songs.len(), songs[0].0.library.as_deref()), (1, Some("Old")));
        assert!(wanted.there.contains(&("New/Harbour".to_owned(), There::With(songs[0].0.hash))));
        source.leave_out("New", false);
        // With only its playlists ticked nothing else is looked at; a song without room is told of.
        let mut lists = Wanted { only_named: true, ..all() };
        let mut room = Room::of(0);
        assert!(read_within(&source, &|| false, &mut Vec::new(), &mut lists, &mut room).0.is_empty());
        assert_eq!((lists.here, lists.there.len()), (2, 4));
        assert!(room.said().len() == 1 && room.said()[0].contains(": 1 song was left out"), "{:?}", room.said());
    }

    /// The same for a library that keeps each song in a document, and for a song the library knows
    /// by its id alone, as its title was changed here.
    #[test]
    fn a_song_document_here_already_isnt_handed_over_and_its_playlist_finds_it() {
        let tree = load::pro_library::tests::library("pro-library-half-here");
        let found = search(at(&tree, &["Church"]), Library::default(), Vec::new());
        let source = &found[0];
        let whole = read_again(source, &|| false, &mut Vec::new()).0;
        let key = load::import_key(&load::as_imported(whole[0].0.song.clone(), &whole[0].1), &load::Files::Untold);
        let named = playlists_in::songs_of(&source.playlists);
        let mut wanted = Wanted { have: HashMap::from([(key, 4)]).into(), named, ..Wanted::default() };
        let (songs, _) = read_within(source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here());
        let keys: Vec<Option<&str>> = songs.iter().map(|(read, _)| read.key.as_deref()).collect();
        assert_eq!(keys, [Some("Youth/Harbour Lights.pro")]);
        assert_eq!(wanted.there, [("Main/Lantern Song.pro".to_owned(), There::At(4))]);
        let song = sp_model::parse_song_text("River", "[Verse 1]\nA line");
        let mut read = load::ImportedFile { key: Some("River".to_owned()), ..load::ImportedFile::words(song) };
        let ids = HashMap::from([(read.song.id, 2)]);
        let mut wanted = Wanted { ids, named: HashSet::from(["River".to_owned()]), ..Wanted::default() };
        assert_eq!(wanted.look(&mut read, Path::new("River.txt"), &|| false), None);
        assert_eq!((wanted.here, wanted.there), (1, vec![("River".to_owned(), There::At(2))]));
    }

    /// Two presentations of pictures with one title, in two libraries of one folder, their pictures
    /// of one name too; and a playlist that names the second.
    fn two_welcomes(name: &str) -> Tree {
        use sp_model::pro_example::{
            PICTURE, field, item, number, presentation_of, slide_of, typed_media_action, uuid,
        };
        let tree = Tree::new(name);
        for (library, picture) in [("Main", "the hall"), ("Youth", "the garden behind it")] {
            let shows = [typed_media_action(&item("Slide1.png", PICTURE, &[]))];
            let slides = [("a", slide_of("a", &[], [1920.0, 1080.0], &shows))];
            let folder = format!("Church/Libraries/{library}");
            tree.write(&format!("{folder}/Welcome.pro"), &presentation_of("Welcome", &slides));
            tree.write(&format!("{folder}/Slide1.png"), picture.as_bytes());
        }
        let place = field(4, &[number(1, 10), field(2, b"Libraries/Youth/Welcome.pro")].concat());
        let named = [field(1, &uuid("item")), field(2, b"Welcome"), field(4, &field(1, &place))].concat();
        let list = [field(1, &uuid("sunday")), field(2, b"Sunday"), number(3, 1), field(13, &field(1, &named))];
        let root = [field(1, &uuid("root")), number(3, 4), field(12, &field(1, &list.concat()))].concat();
        tree.write("Church/Playlists/Library", &[field(1, b""), number(2, 1), field(3, &root)].concat());
        tree
    }

    /// The first of them as version 1.0.1 saved it, its picture a copy of another name.
    fn welcome_saved_by_1_0_1(tree: &Tree) -> Library {
        let song = sp_model::from_json(
            r#"{"format":"softpresenter-presentation","version":2,
            "id":"00000000-0000-0000-0000-000000000001","title":"Welcome","groups":[{
            "id":"00000000-0000-0000-0000-000000000002","name":"","color":{"r":1,"g":2,"b":3,"a":255},"slides":[{
            "id":"00000000-0000-0000-0000-000000000003","objects":[],"enabled":true,
            "actions":[{"do":"media","id":"00000000-0000-0000-0000-000000000004"}]}]}]}"#,
        )
        .unwrap();
        let picture = crate::home::media_of(song.slide(0).unwrap().1).unwrap();
        let copy = tree.write("Library/Media/Sunday morning 2.png", b"the hall");
        Library {
            ids: HashSet::from([song.id]),
            songs: vec![Arc::new(song)],
            bin: load::Bin::from([(picture, (String::new(), copy))]),
        }
    }

    #[test]
    fn presentations_of_pictures_with_one_title_are_known_by_what_they_show() {
        let tree = two_welcomes("welcomes");
        let counts = |library: &Library| {
            let found = search(at(&tree, &["Church"]), library.clone(), Vec::new());
            assert_eq!(found.len(), 1, "{found:#?}");
            (found[0].songs, found[0].fresh(), found[0].here, found[0].twice)
        };
        assert_eq!(counts(&Library::default()), (2, 2, 0, 0), "they are two");
        // The library an earlier version saved has the first of them, and it alone.
        let library = welcome_saved_by_1_0_1(&tree);
        assert_eq!(counts(&library), (2, 1, 1, 0));
        let source = &search(at(&tree, &["Church"]), library.clone(), Vec::new())[0];
        let mut wanted = Wanted {
            have: load::Lookup::new([(7, library.songs[0].clone())], library.bin.clone()),
            named: playlists_in::songs_of(&source.playlists),
            ..Wanted::default()
        };
        let songs = read_within(source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here()).0;
        let keys: Vec<Option<&str>> = songs.iter().map(|(read, _)| read.key.as_deref()).collect();
        assert_eq!((keys, wanted.here, wanted.by_name), (vec![Some("Youth/Welcome.pro")], 1, 0));
        // Come in, both are found the next time, and the playlist's one is the second.
        let (read, path) = &songs[0];
        let second = load::import_key(&load::as_imported(read.song.clone(), path), &read.files());
        wanted.have.keys.insert(second, 8);
        assert!(read_within(source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here()).0.is_empty());
        assert_eq!(wanted.there, [("Youth/Welcome.pro".to_owned(), There::At(8))]);
        // The next month's, of as many slides, shows another picture.
        tree.write("Church/Libraries/Main/Slide1.png", b"the hall in winter");
        assert_eq!(counts(&library), (2, 2, 0, 0));
    }

    /// Their pictures moved away since: the two are here by the names their copies have, and in a
    /// library that has neither they are two all the same.
    #[test]
    fn presentations_whose_pictures_are_gone_are_here_by_their_names_and_two_when_they_are_not() {
        let tree = two_welcomes("welcomes-gone");
        for library in ["Main", "Youth"] {
            std::fs::remove_file(tree.0.join(format!("Church/Libraries/{library}/Slide1.png"))).unwrap();
        }
        let counts = |library: Library| {
            let found = search(at(&tree, &["Church"]), library, Vec::new());
            (found[0].songs, found[0].fresh(), found[0].here, found[0].twice)
        };
        assert_eq!(counts(Library::default()), (2, 2, 0, 0));
        let mut library = welcome_saved_by_1_0_1(&tree);
        assert_eq!(counts(library.clone()), (2, 2, 0, 0), "its picture has another name");
        library.bin.values_mut().for_each(|(name, _)| "Slide1.png".clone_into(name));
        assert_eq!(counts(library.clone()), (2, 0, 2, 0));
        // The row says so, and so does sp when nothing there is new.
        let source = &search(at(&tree, &["Church"]), library.clone(), Vec::new())[0];
        let known = "2 presentations are taken for ones you have, by the names of their pictures";
        assert!(source.notes().is_some_and(|notes| notes.contains(known)), "{:?}", source.notes());
        let said = crate::find_songs_cli::nothing_new("Church", source);
        assert!(said.starts_with("Church: everything here is already in your library. 2 pres"), "{said}");
        // The import counts them, to say so.
        let source = &search(at(&tree, &["Church"]), Library::default(), Vec::new())[0];
        let have = load::Lookup::new([(7, library.songs[0].clone())], library.bin.clone());
        let mut wanted = Wanted { have, ..Wanted::default() };
        assert!(read_within(source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here()).0.is_empty());
        assert_eq!((wanted.here, wanted.by_name), (2, 2));
    }

    /// Two with pictures as long as each other: the one unticked stays out and the other comes,
    /// though the import doesn't read the library that Find read first.
    #[test]
    fn a_tick_stays_with_its_song_when_an_import_reads_less_than_the_search_did() {
        let tree = two_welcomes("welcomes-ticked");
        for (library, picture) in [("Main", b"10 June"), ("Youth", b"10 July")] {
            tree.write(&format!("Church/Libraries/{library}/Slide1.png"), picture);
        }
        let mut source = search(at(&tree, &["Church"]), Library::default(), Vec::new()).remove(0);
        let hash = |library: &str| {
            let song = source.listed.iter().find(|song| song.library.as_deref() == Some(library)).unwrap();
            let Is::New(hash) = song.is else { panic!("new: {song:?}") };
            hash
        };
        let (main, youth) = (hash("Main"), hash("Youth"));
        source.libraries.out.insert(Arc::from("Main"));
        for (unticked, comes) in [(main, vec![Some("Youth/Welcome.pro")]), (youth, vec![])] {
            let mut wanted = Wanted { without: HashSet::from([unticked]), ..Wanted::default() };
            let songs = read_within(&source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here()).0;
            assert_eq!(songs.iter().map(|(read, _)| read.key.as_deref()).collect::<Vec<_>>(), comes);
        }
    }

    /// With only its playlists ticked, a document none of them names isn't opened.
    #[test]
    fn a_document_no_playlist_names_isnt_read_for_the_playlists_alone() {
        let tree = load::pro_library::tests::library("only-named");
        tree.write("Church/Libraries/Main/Torn.pro", b"no song document");
        let found = search(at(&tree, &["Church"]), Library::default(), Vec::new());
        let source = &found[0];
        let told = |only_named: bool| {
            let named = playlists_in::songs_of(&source.playlists);
            let mut wanted = Wanted { named, only_named, ..Wanted::default() };
            read_within(source, &|| false, &mut Vec::new(), &mut wanted, &mut Room::here()).1.len()
        };
        assert_eq!((told(false), told(true)), (1, 0));
    }

    /// Files that can't be read don't hide from the notice what there was no room for.
    #[test]
    fn what_there_was_no_room_for_is_told_before_files_that_cant_be_read() {
        let mut problems: Vec<String> = (1..=4).map(|n| format!("Broken {n}.")).collect();
        tell_first(&mut problems, vec!["Large 1.".to_owned(), "Large 2.".to_owned()]);
        assert_eq!(problems_words(&problems).unwrap(), "Large 1. Large 2. Broken 1. and 3 more");
    }

    /// The folders of one import have one room together: what it has no room for is named.
    #[test]
    fn the_files_of_an_import_from_songs_found_have_one_room_together() {
        let tree = Tree::new("room-found");
        for (file, title) in [("Main/A.pro", "One"), ("Main/B.pro", "Two"), ("Other/C.pro", "Three")] {
            tree.write(file, &sp_model::pro_example::titled_song_showing(title, &[]));
        }
        let found = search(at(&tree, &["Main", "Other"]), Library::default(), Vec::new());
        assert_eq!(found.iter().map(|source| source.songs).collect::<Vec<_>>(), [2, 1]);
        let whole = read_again(&found[0], &|| false, &mut Vec::new()).0;
        let mut room = Room::of(whole.iter().map(|(read, _)| held(read)).sum());
        let mut read =
            |source: &Source| read_within(source, &|| false, &mut Vec::new(), &mut Wanted::default(), &mut room);
        let (first, second) = (read(&found[0]), read(&found[1]));
        assert_eq!((first.0.len(), first.1.len()), (2, 0));
        assert!(second.0.is_empty() && second.1.is_empty());
        // Once it is full the next source isn't read, whatever its kind.
        tree.write("Books/Hymns.sps", sp_model::songbook_examples::SONGBOOK);
        let books = search(at(&tree, &["Books"]), Library::default(), Vec::new());
        assert!(read_within(&books[0], &|| false, &mut Vec::new(), &mut Wanted::default(), &mut room).0.is_empty());
        let named = [&found[1].name, &books[0].name].map(|name| crate::import_ahead::too_large_together(name, 2));
        assert_eq!(room.said(), named);
        // Stopped between two files, the next isn't read.
        let times = std::cell::Cell::new(0);
        let until = || times.replace(times.get() + 1) >= 1;
        assert_eq!(
            read_within(&found[0], &until, &mut Vec::new(), &mut Wanted::default(), &mut Room::here()).0.len(),
            1
        );
    }

    #[test]
    fn files_only_in_the_cloud_are_never_opened_and_are_said() {
        let tree = Tree::new("cloud");
        // None of them is a songbook or a song: read, each would be said to be unreadable.
        tree.write("Downloads/Hymns (cloud).sps", b"not read");
        tree.write("Downloads/Other (cloud).zip", b"not read");
        tree.write("Downloads/Mail (cloud).sqlite", b"not read");
        tree.write("Mixed/Morning Light.cho", song_text("Morning Light").as_bytes());
        tree.write("Mixed/River Song (cloud).cho", b"not read");
        tree.write("Mixed/Evening (cloud).cho", b"not read");
        tree.write("Away/Lantern (cloud).pro", b"not read");
        tree.write("Away/Notes (cloud).txt", b"not read");
        let found = search_marked(at(&tree, &["Downloads", "Mixed", "Away"]));
        // The songbook only in the cloud is a row saying so, never read; a zip or another
        // program's database there may be no songbook, and isn't one.
        let downloads: Vec<&Source> =
            found.iter().filter(|source| source.place.place == PlaceName::Folder("Downloads".to_owned())).collect();
        assert_eq!(downloads.len(), 1, "{found:#?}");
        let hymns = downloads[0];
        assert_eq!((hymns.name.as_str(), hymns.cloud, hymns.why.as_ref()), ("Hymns (cloud).sps", true, None));
        assert!(!hymns.can_import());
        let (_, line, right) = row_words(hymns);
        assert_eq!(
            (line.as_str(), right.as_str()),
            ("Library \u{b7} from SoftProjector \u{b7} Downloads", "In the cloud, not on this computer")
        );
        // A folder with a song read and two only in the cloud: the one, and a caution.
        let mixed = found.iter().find(|source| source.name == "Mixed").unwrap();
        assert_eq!((mixed.songs, mixed.cloud), (1, false));
        let caution = "2 more song files here are only in the cloud, so they weren\u{2019}t looked at";
        assert_eq!(mixed.caution.as_deref(), Some(caution));
        // A folder of song documents all in the cloud: a library in the cloud, not to tick.
        let away = found.iter().find(|source| source.name == "Away").unwrap();
        assert_eq!((away.kind, away.cloud, away.songs, away.can_import()), (Kind::Library, true, 0, false));
        assert_eq!(found.len(), 3, "{found:#?}");
    }

    #[test]
    fn folders_marked_hidden_and_safaris_downloads_under_way_are_passed_over() {
        use sp_model::songbook_examples::SONGBOOK;
        let tree = Tree::new("hidden");
        tree.write("Docs/Kept (hidden)/Zkouška.sps", SONGBOOK);
        tree.write("Docs/Zkouška.sps.download/Zkouška.sps", SONGBOOK);
        tree.write("Docs/Secret (hidden).sps", SONGBOOK);
        tree.write("Docs/Shown/Zkouška.sps", SONGBOOK);
        let found = search_marked(at(&tree, &["Docs"]));
        assert_eq!(found.len(), 1, "{found:#?}");
        assert_eq!(found[0].place.words(), "Docs \u{203a} Shown");
    }

    #[test]
    fn a_panic_on_the_searchs_thread_ends_it_as_failed() {
        let tree = tree("panic");
        let begin = Begin {
            id: 10,
            places: at(&tree, &["Downloads"]),
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits: Limits::NORMAL,
            after: None,
            marks: |_| panic!("a file the search couldn't take (a test)"),
        };
        let (found, ended) = listen(&start_with(Arc::new(AtomicBool::new(false)), begin, || {}).unwrap());
        assert_eq!(ended, Ended::Failed);
        assert!(found.is_empty());
        // And an import that went wrong says so.
        let brought = Brought {
            came: 3,
            from: vec![("Zkouška".to_owned(), 3)],
            left_out: 0,
            twice: 0,
            failed: true,
            ..Brought::default()
        };
        assert_eq!(
            brought_words(&brought).concat(),
            "3 songs came in: Zkouška (3). Something went wrong, so it stopped before every song had come in. Report or Request\u{2026} can send us what happened."
        );
    }

    #[test]
    fn the_systems_marks_are_read_as_they_are_defined() {
        // Windows' attributes (winnt.h): hidden; offline, recalled on open or on reading.
        assert_eq!(windows_marks(0), Marks::default());
        assert_eq!(windows_marks(0x2), Marks { hidden: true, cloud: false });
        for cloud in [0x1000, 0x4_0000, 0x40_0000, 0x40_0000 | 0x400 | 0x10_0000] {
            assert!(windows_marks(cloud).cloud, "{cloud:#x}");
        }
        // A file OneDrive keeps on the computer: a reparse point, archived, pinned. It is read.
        assert_eq!(windows_marks(0x400 | 0x20 | 0x8_0000), Marks::default());
        // A Mac's flags (sys/stat.h): SF_DATALESS is the cloud's; UF_HIDDEN is not.
        assert!(mac_dataless(0x4000_0000));
        assert!(!mac_dataless(0x8000));
        assert!(!mac_dataless(0));
    }

    #[test]
    fn a_search_cut_short_by_its_limits_says_which() {
        let tree = tree("limits");
        let places = || at(&tree, &["Downloads", "Documents", "Desktop"]);
        let no_stop = || Arc::new(AtomicBool::new(false));
        let (all, ended) = listen(&search_within(no_stop(), places(), Limits::NORMAL, || {}));
        assert_eq!(ended, Ended::Everywhere);
        let (few, ended) = listen(&search_within(no_stop(), places(), Limits { entries: 3, ..Limits::NORMAL }, || {}));
        assert_eq!(ended, Ended::TooMany, "it says it looked at as many files as it looks at");
        assert!(few.len() < all.len(), "{} of {}", few.len(), all.len());
        let (none, ended) =
            listen(&search_within(no_stop(), places(), Limits { time: Duration::ZERO, ..Limits::NORMAL }, || {}));
        assert_eq!(ended, Ended::TooLong, "it says it ran out of time");
        assert!(none.is_empty());
        // Each says so in words; one that looked everywhere says nothing more.
        assert_eq!(Ended::Everywhere.words(), None);
        assert_eq!(
            Ended::TooLong.words().unwrap(),
            "It stopped after 90 seconds, the longest it looks, before it had looked everywhere."
        );
        assert_eq!(
            Ended::TooMany.words().unwrap(),
            "It stopped after looking at 200,000 files and folders, the most it looks at, before it had looked everywhere."
        );
    }

    /// The time ends the looking for more, never the reading of what was found: a library on a slow
    /// share may take longer than that.
    #[test]
    fn what_was_found_is_read_to_its_end_when_the_time_is_over() {
        const TIME: Duration = Duration::from_secs(3);
        let tree = Tree::new("slow-library");
        for (folder, title) in [("First", "Hill"), ("Second", "Tide")] {
            tree.write(&format!("{folder}/{title}.cho"), song_text(title).as_bytes());
        }
        // (The system is asked about a file once its folder is listed.)
        let begin = |places: &[&str]| Begin {
            id: 9,
            places: at(&tree, places),
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits: Limits { time: TIME, ..Limits::NORMAL },
            after: None,
            marks: |_| {
                std::thread::sleep(TIME);
                Marks { hidden: false, cloud: false }
            },
        };
        let start = |places: &[&str]| start_with(Arc::new(AtomicBool::new(false)), begin(places), || {}).unwrap();
        let (two, one) = (start(&["First", "Second"]), start(&["First"]));
        for (search, ended) in [(two, Ended::TooLong), (one, Ended::Everywhere)] {
            let (found, how) = listen(&search);
            let rows: Vec<(&str, usize)> = found.iter().map(|source| (source.name.as_str(), source.songs)).collect();
            assert_eq!((rows, how), (vec![("First", 1)], ended));
        }
    }

    #[test]
    fn stop_reaches_into_the_file_being_read_and_lists_nothing_of_it() {
        // A songbook of 2,000 songs and a folder of 40 song files, each stopped part way: the
        // reading ends within a few songs or files, and no row is made of what was read.
        let tree = Tree::new("stop-inside");
        let mut text = String::from("##1\nBig\n##\n");
        for n in 1..=2000 {
            text.push_str(&format!("{n}#$#Song {n}#$#0#$##$##$##$#Verse 1@%Line {n} for the test\n"));
        }
        let book = tree.write("Big.sps", text.as_bytes());
        for n in 0..40 {
            tree.write(&format!("Folder/Song {n}.cho"), song_text(&format!("Song {n}")).as_bytes());
        }
        let place = Where { place: PlaceName::Folder("Here".to_owned()), parts: Vec::new() };
        let known = Known::of(&Library::default());
        let asked = std::cell::Cell::new(0);
        let until = || {
            asked.set(asked.get() + 1);
            asked.get() > 10
        };
        let lists = RefCell::new(Room::for_lists(MOST_LISTS));
        assert_eq!(songbook_sources(&book, &place, &known, &lists, &until), Err(Cut));
        assert!(asked.get() < 20, "it stopped within a few songs, not after {} of them", asked.get());
        asked.set(0);
        let files: Vec<PathBuf> = (0..40).map(|n| tree.0.join(format!("Folder/Song {n}.cho"))).collect();
        let lyrics = |files: Vec<PathBuf>| Files {
            documents: Vec::new(),
            lyrics: files,
            texts: Vec::new(),
            cloud: 0,
            cloud_documents: false,
        };
        let cut = folder_source(&tree.0.join("Folder"), &place, lyrics(files.clone()), &known, &until);
        assert_eq!(cut, Err(Cut));
        assert!(asked.get() < 20, "{}", asked.get());
        // Unstopped, both are read whole.
        let whole = songbook_sources(&book, &place, &known, &lists, &|| false).unwrap();
        assert_eq!(whole[0].songs, 2000);
        let whole = folder_source(&tree.0.join("Folder"), &place, lyrics(files), &known, &|| false);
        assert_eq!(whole.unwrap().unwrap().songs, 40);
    }

    #[test]
    fn find_again_waits_for_the_search_before_to_end() {
        // The search before is still stopping (its thread is held here): the next one doesn't
        // look anywhere until it has ended, so two searches never look at once.
        let tree = tree("one-at-a-time");
        let (hold, held) = channel::<()>();
        let before = std::thread::spawn(move || {
            let _ = held.recv();
        });
        let begin = Begin {
            id: 8,
            places: at(&tree, &["Downloads"]),
            programs: which_library::Asked::default(),
            library: Library::default(),
            skip: Vec::new(),
            limits: Limits::NORMAL,
            after: Some(before),
            marks,
        };
        let search = start_with(Arc::new(AtomicBool::new(false)), begin, || {}).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(search.said().is_empty(), "it waits for the search before");
        hold.send(()).unwrap();
        let (found, ended) = listen(&search);
        assert_eq!(ended, Ended::Everywhere);
        assert!(!found.is_empty());
    }

    #[test]
    fn a_database_gives_a_row_for_each_songbook_in_it_and_a_stray_database_none() {
        let tree = Tree::new("database");
        tree.write("SoftProjector/spData.sqlite", sp_model::songbook_examples::DATABASE);
        tree.write("SoftProjector/Mail.sqlite", b"SQLite format 3\0 but not a songbook at all");
        let places = vec![Looked {
            name: PlaceName::Usual(Usual::SoftProjector),
            folders: vec![tree.0.join("SoftProjector")],
            shallow: true,
        }];
        let found = search(places, Library::default(), Vec::new());
        assert!(found.len() >= 2, "{found:#?}");
        assert!(found.iter().all(|source| source.place.words() == "SoftProjector" && source.kind == Kind::Songbook));
        assert!(found.iter().all(|source| source.why.is_none()), "the stray database isn't listed");
        let all = load::import_songbook(&tree.0.join("SoftProjector/spData.sqlite")).unwrap().songs.len();
        assert_eq!(found.iter().map(|source| source.songs).sum::<usize>(), all, "every song in one row or another");
        // Read again, each row gives its own songbook's songs.
        for source in &found {
            assert_eq!(read_again(source, &|| false, &mut Vec::new()).0.len(), source.songs, "{}", source.name);
        }
    }

    #[test]
    fn a_folder_of_song_documents_is_a_library_and_bundles_and_caches_are_passed_over() {
        let tree = Tree::new("documents");
        tree.write("Documents/Libraries/Youth/Lantern Song.pro", &sp_model::pro_example::document());
        tree.write("Documents/Libraries/Youth/Notes.txt", b"Bring the capo.\n");
        tree.write("Documents/Photos.photoslibrary/Inside.sps", sp_model::songbook_examples::SONGBOOK);
        tree.write("Documents/Project/target/CACHEDIR.TAG", b"Signature: 8a477f597d28d172789f06886806bc55");
        tree.write("Documents/Project/target/Song.cho", b"{title: Built}\n{start_of_verse}\nNo\n{end_of_verse}\n");
        tree.write("Documents/node_modules/Song.cho", b"{title: Kept away}\n");
        tree.write(
            "Documents/Chords/One.cho",
            b"{title: One}\n{start_of_verse}\nA single ChordPro song\n{end_of_verse}\n",
        );
        let found = search(at(&tree, &["Documents"]), Library::default(), Vec::new());
        let names: Vec<(&str, Kind, String)> =
            found.iter().map(|source| (source.name.as_str(), source.kind, source.place.words())).collect();
        assert_eq!(
            names,
            [
                ("Chords", Kind::SongFiles, "Documents".to_owned()),
                ("Youth", Kind::Library, "Documents \u{203a} Libraries".to_owned())
            ]
        );
    }

    #[test]
    fn songs_in_a_library_left_behind_say_that_a_newer_one_is_there() {
        use crate::i18n::{Language, with_language};
        let tree = Tree::new("left-behind");
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        let song = tree.write("Documents/ProPresenter/Libraries/Main/Lantern.pro", &sp_model::pro_example::document());
        std::fs::File::options().write(true).open(song).unwrap().set_modified(old).unwrap();
        tree.write("Documents/Kept/Lantern.pro", &sp_model::pro_example::document());
        tree.write("Support/RenewedVision/ProPresenter/Workspaces/registry-v1.sqlite3", b"never opened");
        let places =
            which_library::usual_places(&[tree.0.join("Documents")], Some(&tree.0.join("Support")), cfg!(windows));
        let programs = which_library::Asked { places, ..which_library::Asked::default() };
        let search = start(1, at(&tree, &["Documents"]), programs, Library::default(), Vec::new(), None, || {});
        let (mut found, mut libraries, mut ended) = (Vec::new(), Vec::new(), None);
        let (search, began) = (search.unwrap(), Instant::now());
        while ended.is_none() {
            for said in search.said() {
                match said {
                    Found::Libraries(survey) => {
                        assert!(found.is_empty(), "said before the songs");
                        libraries = survey.libraries;
                    }
                    Found::Source(source) => found.push(*source),
                    Found::Looking(_) => {}
                    Found::Done(how) => ended = Some(how),
                }
            }
            assert!(began.elapsed() < Duration::from_secs(30), "the search ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        let kinds: Vec<which_library::Kind> = libraries.iter().map(|library| library.kind).collect();
        assert_eq!(kinds, [which_library::Kind::Database, which_library::Kind::Folder]);
        let caution = |name: &str| found.iter().find(|source| source.name == name).unwrap().caution.clone();
        let newer = |survey: which_library::Survey| {
            with_language(Language::English, || survey.caution_for(&survey.libraries[1].path))
        };
        let expected = newer(which_library::Survey { libraries, ..which_library::Survey::default() });
        assert!(expected.as_ref().is_some_and(|said| said.contains("version 22")), "{expected:?}");
        assert_eq!(caution("Main"), expected);
        assert_eq!(caution("Kept"), None, "songs kept elsewhere say nothing of it");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed_and_a_folder_that_cant_be_read_is_said() {
        use std::os::unix::fs::PermissionsExt;
        let tree = tree("links");
        let elsewhere = Tree::new("elsewhere");
        elsewhere.write("Far/Away.sps", sp_model::songbook_examples::SONGBOOK);
        std::os::unix::fs::symlink(&elsewhere.0, tree.0.join("Desktop/Link")).unwrap();
        let found = search(at(&tree, &["Desktop"]), Library::default(), Vec::new());
        assert!(found.iter().all(|source| !source.path.starts_with(&elsewhere.0)), "{found:#?}");
        // A place closed to the app is a row saying so.
        let closed = tree.0.join("Closed");
        std::fs::create_dir_all(&closed).unwrap();
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable = std::fs::read_dir(&closed).is_ok();
        let found = search(at(&tree, &["Closed"]), Library::default(), Vec::new());
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o755)).unwrap();
        if !readable {
            assert_eq!(found.len(), 1);
            assert_eq!((found[0].kind, found[0].can_import()), (Kind::Place, false));
            assert!(found[0].why.is_some());
        }
    }
}
