//! One packed copy of the library's song files, so the start of a large library on Windows opens
//! one file instead of thousands. Opening a file the system hasn't looked into lately is slow
//! there with virus protection on: on a PC with 9,890 songs it took 1.8 to 5.8 s in all.
//!
//! The song files stay the truth. The Songs folder says which songs there are; the copy is only
//! looked up for the text of one, and that text is read as a song by the same reader as the
//! file's. The text is taken from the copy only when all of this holds, else the song's own file
//! is opened, as without the copy:
//! - the file, asked itself at this start, has the name, the size, the written time, the **change
//!   time** and the file number it had when it was copied. The change time is the system's own, set
//!   at any change and by no ordinary program, so a file edited or restored with its old size and
//!   date is told apart. Asking opens none of its words, and is quick. (The folder's listing says
//!   the same, but on Windows not of a file another program has written and still holds open.)
//! - it is an ordinary file with one name (hard link), whose words are on this computer;
//! - its text in the copy still has its checksum. The copy is refused whole when its own list is
//!   damaged, it is cut short, or it is from another version or for another folder.
//!
//! There is no copy for a network folder, or on a disk that keeps no change times (FAT, exFAT).
//! What it can't notice: a program that changes a file and then sets its change time back too, or
//! one that has written it through a memory map and not yet let go of it.
//!
//! The copy is written a few seconds after the start, on a thread of its own, from the texts just
//! read, and only when something differs. A file joins it only if its look is the same before its
//! text was read and as the copy is written, and it hadn't changed just before that. Saving a song
//! never touches the copy. It can be deleted at any time.
//!
//! [`SongFiles`] is the one place a start gets the song files from: it lists the folder once, and
//! opens each file once, or again only if it couldn't be read. The step that settles the songs' ids
//! (`song_ids::settle`) reads those its index doesn't know through it, and the songs are then made
//! from the same texts. A file changed or added after the listing is found by the look at the
//! library's folders (`outside::look`), as at any other time.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::load::{self, Loaded, NotRead, Unreadable};
use crate::outside::Stamp;
use crate::song_ids::FileStamp;

/// A smaller library has no copy: opening this many files costs little anywhere.
const FEWEST: usize = 256;
/// A library whose files are larger than this together has none.
const LARGEST: u64 = 256 * 1024 * 1024;
/// How long after the songs are read the copy is written, so it holds up nothing of the start.
const WAIT: Duration = Duration::from_secs(5);
/// A file changed this short a time ago isn't copied: another change in the same tick of a disk's
/// clock would look the same.
const SETTLED: Duration = Duration::from_secs(2);
/// The first bytes of the copy; the number goes up when its layout changes.
const MAGIC: &[u8; 24] = b"SoftPresenter songs 1\r\n\0";
const SUM: usize = 32;

/// How a file is, without its words being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
struct Look {
    size: u64,
    /// Since 1970, as `changed`.
    modified: Duration,
    changed: Duration,
    number: u64,
}

impl Look {
    fn stamp(&self) -> Option<Stamp> {
        Some(Stamp::new(SystemTime::UNIX_EPOCH.checked_add(self.modified)?, self.size))
    }

    /// The look of the file at `path`, asked of the file itself, its words not opened. `None` for
    /// one that is always opened (see the top).
    #[cfg(unix)]
    fn of_path(path: &Path) -> Option<Look> {
        Look::of(&std::fs::symlink_metadata(path).ok()?)
    }

    /// The same of an open file.
    #[cfg(unix)]
    fn of_open(file: &File) -> Option<Look> {
        Look::of(&file.metadata().ok()?)
    }

    #[cfg(unix)]
    fn of(meta: &std::fs::Metadata) -> Option<Look> {
        use std::os::unix::fs::MetadataExt;
        #[cfg(target_os = "macos")]
        {
            /// The file's words are in iCloud only, and are fetched when it is opened.
            const SF_DATALESS: u32 = 0x4000_0000;
            if std::os::macos::fs::MetadataExt::st_flags(meta) & SF_DATALESS != 0 {
                return None;
            }
        }
        if !meta.is_file() || meta.nlink() != 1 {
            return None;
        }
        let since = |seconds: i64, nanos: i64| {
            Some(Duration::new(u64::try_from(seconds).ok()?, u32::try_from(nanos).ok().filter(|n| *n < 1_000_000_000)?))
        };
        Some(Look {
            size: meta.len(),
            modified: since(meta.mtime(), meta.mtime_nsec())?,
            changed: since(meta.ctime(), meta.ctime_nsec())?,
            number: meta.ino(),
        })
    }

    #[cfg(windows)]
    fn of_path(path: &Path) -> Option<Look> {
        Look::of(&sp_winapi::look_of(path).ok()?)
    }

    #[cfg(windows)]
    fn of_open(file: &File) -> Option<Look> {
        Look::of(&sp_winapi::look_at(file).ok()?)
    }

    #[cfg(windows)]
    fn of(look: &sp_winapi::FileLook) -> Option<Look> {
        let since = |at: u64| sp_winapi::system_time_of(at)?.duration_since(SystemTime::UNIX_EPOCH).ok();
        // A change time of 0 (none is kept) is before 1970, so no look.
        look.is_plain().then_some(())?;
        let (modified, changed) = (since(look.modified)?, since(look.changed)?);
        Some(Look { size: look.size, modified, changed, number: look.number })
    }
}

/// A song file in the Songs folder.
struct Listed {
    path: PathBuf,
    /// How it was as it was listed: what `look` says, where there is one.
    stamp: Option<FileStamp>,
    look: Option<Look>,
    /// What was read of it before the songs are ([`SongFiles::read_each`]).
    taken: Option<Taken>,
}

/// A file's text, with the stamp and the look the file had just before it was read.
struct Taken {
    text: String,
    stamp: Option<Stamp>,
    look: Option<Look>,
}

impl Listed {
    fn name(&self) -> Option<&str> {
        self.path.file_name()?.to_str()
    }

    /// Whether the text read with this `look` may join the copy. Not of a file changed since it was
    /// asked: its text may be from before or after.
    fn may_join(&self, look: Option<Look>, text: &str) -> bool {
        look.is_some() && look == self.look && look.is_some_and(|look| look.size == text.len() as u64)
    }
}

/// The song files in `songs`, in the order of their names, none asked for its look; and why the
/// folder couldn't be listed in full, if it couldn't. (A folder that isn't there has none.)
fn song_files(songs: &Path) -> (Vec<Listed>, Option<io::Error>) {
    let entries = match std::fs::read_dir(songs) {
        Ok(entries) => entries,
        Err(error) => return (Vec::new(), Some(error).filter(|error| error.kind() != io::ErrorKind::NotFound)),
    };
    let (mut files, mut failed) = (Vec::new(), None);
    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                if load::is_song_file(&path) {
                    let stamp = entry.metadata().ok().and_then(|meta| FileStamp::new(&meta));
                    files.push(Listed { path, stamp, look: None, taken: None });
                }
            }
            Err(error) => failed = Some(error),
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    (files, failed)
}

/// Asks each of the `files` of the folder `songs` for its look. An error for a folder there can be
/// no copy of (see the top).
fn ask_looks(songs: &Path, files: &mut [Listed]) -> io::Result<()> {
    #[cfg(windows)]
    if !sp_winapi::tells_of_changes(songs)? {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(not(windows))]
    let _ = songs;
    let looks = load::by_readers(files, |file| Look::of_path(&file.path));
    for (file, look) in files.iter_mut().zip(looks) {
        file.look = look;
        // The look is of a moment later than the listing: the two must not be of different files.
        if let Some(look) = look {
            file.stamp = FileStamp::of(look.size, look.modified);
        }
    }
    Ok(())
}

/// Takes away the copy at `place`, and one half-written when the app ended.
fn remove(place: &Path) -> io::Result<()> {
    for file in [place, &place.with_extension("part")] {
        if let Err(error) = std::fs::remove_file(file)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Where the copy is kept: on this computer, not in the library, which may be shared between
/// computers; in a test copy's own data folder. `None` where there is no place, or none is kept.
pub fn place() -> Option<PathBuf> {
    // Testing aid: SOFTPRESENTER_SONG_PACK=off has every song file opened, and no copy read or
    // written; `on` has one kept on a Mac or Linux too.
    if !kept(crate::testing_aids::any_copy_var("SOFTPRESENTER_SONG_PACK").as_deref(), cfg!(windows)) {
        return None;
    }
    place_on(cfg!(windows), |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from))
}

/// Where another copy that makes the start quicker is kept, beside the songs'.
pub(crate) fn beside(name: &str) -> Option<PathBuf> {
    place().map(|songs| songs.with_file_name(name))
}

/// Whether a copy is kept: only on Windows. There, on a PC with virus protection on, a start with
/// 10,000 songs whose files hadn't been opened since they were written took 29 s without the copy
/// and 0.6 to 0.7 s with it; one straight after another took under 0.7 s either way (22 Dec 2026).
/// On a Mac opening them all took 0.1 s, and the copy saved nothing.
fn kept(switch: Option<&str>, windows: bool) -> bool {
    match switch {
        Some("off") => false,
        Some("on") => true,
        _ => windows,
    }
}

fn place_on(windows: bool, var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let folder = match var("SOFTPRESENTER_DATA") {
        Some(data) => data,
        None if windows => var("LOCALAPPDATA")?.join("SoftPresenter"),
        None => return None,
    };
    Some(folder.join("songs-at-start.cache"))
}

/// A song in the copy: its text follows the list, in the list's order.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    name: String,
    look: Look,
    /// The text's SHA-256.
    sum: String,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    /// The Songs folder it is a copy of ([`folder_key`]).
    folder: String,
    songs: Vec<Entry>,
}

/// The copy as read: all of it, and where each song's text is.
struct Pack {
    bytes: Vec<u8>,
    songs: Vec<Entry>,
    places: HashMap<String, (usize, usize)>,
}

fn sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The folder, for a copy to say which it is of without its path.
fn folder_key(songs: &Path) -> String {
    let songs = std::fs::canonicalize(songs).unwrap_or_else(|_| songs.to_path_buf());
    sum(songs.as_os_str().as_encoded_bytes())
}

impl Pack {
    /// The copy at `place`, or why there is none to use.
    fn read(place: &Path, folder: &str) -> Result<Pack, &'static str> {
        let meta = std::fs::metadata(place).map_err(|_| "there is none")?;
        if !meta.is_file() || meta.len() > LARGEST * 2 {
            return Err("it isn't a file of its size");
        }
        Pack::of(std::fs::read(place).map_err(|_| "it couldn't be read")?, folder)
    }

    /// The layout: [`MAGIC`], the length of the list (8 bytes), its SHA-256, the list (JSON of
    /// [`Contents`]), then each song's text.
    fn of(bytes: Vec<u8>, folder: &str) -> Result<Pack, &'static str> {
        const CUT: &str = "it is cut short";
        let rest = bytes.strip_prefix(MAGIC).ok_or("it is from another version, or not one")?;
        let (length, rest) = rest.split_first_chunk::<8>().ok_or(CUT)?;
        let (sha, rest) = rest.split_first_chunk::<SUM>().ok_or(CUT)?;
        let list =
            usize::try_from(u64::from_le_bytes(*length)).ok().and_then(|length| rest.get(..length)).ok_or(CUT)?;
        if Sha256::digest(list)[..] != sha[..] {
            return Err("its list is damaged");
        }
        let contents: Contents = serde_json::from_slice(list).map_err(|_| "its list can't be read")?;
        if contents.folder != folder {
            return Err("it is of another folder");
        }
        let mut at = MAGIC.len() + 8 + SUM + list.len();
        let mut places = HashMap::with_capacity(contents.songs.len());
        for song in &contents.songs {
            let end = usize::try_from(song.look.size).ok().and_then(|size| at.checked_add(size)).ok_or(CUT)?;
            if places.insert(song.name.clone(), (places.len(), at)).is_some() {
                return Err("its list names a song twice");
            }
            at = end;
        }
        if at != bytes.len() {
            return Err(CUT);
        }
        Ok(Pack { bytes, songs: contents.songs, places })
    }

    /// The text of the file `name` if it is still as it was copied, and the text as well.
    fn text(&self, name: &str, look: Look) -> Option<(&str, &Entry)> {
        let &(nth, at) = self.places.get(name)?;
        let song = self.songs.get(nth).filter(|song| song.look == look)?;
        let text = self.bytes.get(at..at + usize::try_from(look.size).ok()?)?;
        if sum(text) != song.sum {
            return None;
        }
        Some((std::str::from_utf8(text).ok()?, song))
    }
}

/// The library's songs as the start needs them, and what is left to do for the next.
#[derive(Default)]
pub struct Start {
    pub songs: Vec<Loaded>,
    pub unreadable: Vec<Unreadable>,
    pub next: Option<Next>,
}

/// A song read, with what the next copy needs of it.
struct Read {
    song: Loaded,
    /// Its text, when it came from its file and may join the copy.
    text: Option<String>,
    packed: bool,
}

/// Whether a library of these files has a copy: enough of them, and not larger than `largest`
/// together, as the copy is held in memory while it is read and written.
fn is_worth_a_copy(files: &[Listed], largest: u64) -> bool {
    let size = files.iter().filter_map(|file| file.look).fold(0, |size: u64, look| size.saturating_add(look.size));
    files.len() >= FEWEST && size <= largest
}

/// The library's song files at one start, listed once, each opened once whoever asks for its text
/// (one that couldn't be read is tried again).
pub struct SongFiles {
    files: Vec<Listed>,
    /// Whether the folder could be listed in full.
    whole: bool,
    copy: Option<Copy>,
    /// How many were opened before the songs are read.
    opened: usize,
}

/// What the start does with the packed copy, for a library that has one.
struct Copy {
    songs: PathBuf,
    place: PathBuf,
    folder: String,
    pack: Result<Pack, &'static str>,
    listed: Duration,
    read: Duration,
}

impl SongFiles {
    /// Those in the folder `songs`; the texts of those that are as they were come from the copy at
    /// `place`.
    pub fn at(songs: &Path, place: Option<&Path>) -> SongFiles {
        let began = Instant::now();
        let (mut files, failed) = song_files(songs);
        // A network folder that stops answering, say. What it gave is read; the others come in as
        // songs added outside, once the look at the folder can list it.
        if let Some(error) = &failed {
            let said =
                format!("the Songs folder could not be fully listed ({error}); {} song files found", files.len());
            crate::applog::problem("start", &said);
        }
        let whole = failed.is_none();
        let place_used = place.filter(|_| ask_looks(songs, &mut files).is_ok() && is_worth_a_copy(&files, LARGEST));
        let Some(place) = place_used else {
            // A library that has none now leaves no copy of its songs behind.
            if let Some(place) = place.filter(|_| whole) {
                let _ = remove(place);
            }
            return SongFiles { files, whole, copy: None, opened: 0 };
        };
        let listed = began.elapsed();
        let folder = folder_key(songs);
        let pack = Pack::read(place, &folder);
        let read = began.elapsed() - listed;
        let copy = Copy { songs: songs.to_path_buf(), place: place.to_path_buf(), folder, pack, listed, read };
        SongFiles { files, whole, copy: Some(copy), opened: 0 }
    }

    fn pack(&self) -> Option<&Pack> {
        self.copy.as_ref()?.pack.as_ref().ok()
    }

    /// Each file in the order of their names, and how it was as it was listed.
    pub fn listed(&self) -> impl Iterator<Item = (&Path, Option<FileStamp>)> {
        self.files.iter().map(|file| (file.path.as_path(), file.stamp))
    }

    /// Whether the folder could be listed in full.
    pub fn whole(&self) -> bool {
        self.whole
    }

    /// `see` of the text of each of the files `at` these places in [`Self::listed`], in that order,
    /// with how the file was when it held that text, or of why it can't be read, by as many threads as read a library of that size. A text that
    /// took opening its file is kept for [`Self::songs`].
    pub fn read_each<T: Send>(
        &mut self,
        at: &[usize],
        see: impl Fn(&Path, Result<(&str, Option<Stamp>), &NotRead>) -> T + Sync,
    ) -> Vec<T> {
        let pack = self.pack();
        let read = load::by_readers(at, |&at| {
            let file = &self.files[at];
            let had = match &file.taken {
                Some(taken) => Some((taken.text.as_str(), taken.stamp)),
                None => file.look.and_then(|look| Some((pack?.text(file.name()?, look)?.0, look.stamp()))),
            };
            if let Some(text) = had {
                return (see(&file.path, Ok(text)), None);
            }
            match load::read_library_text(&file.path, Look::of_open) {
                Ok(((text, stamp), look)) => {
                    (see(&file.path, Ok((&text, stamp))), Some((at, Taken { text, stamp, look })))
                }
                Err(why) => (see(&file.path, Err(&why)), None),
            }
        });
        let mut seen = Vec::with_capacity(read.len());
        for (saw, taken) in read {
            seen.push(saw);
            if let Some((at, taken)) = taken {
                self.files[at].taken = Some(taken);
                self.opened += 1;
            }
        }
        seen
    }

    /// The file `at` this place in [`Self::listed`] was written since it was read.
    pub fn written(&mut self, at: usize) {
        let asked = self.copy.is_some();
        let file = &mut self.files[at];
        file.taken = None;
        file.look = Look::of_path(&file.path).filter(|_| asked);
    }

    /// The songs they hold (`load::read_files`).
    pub fn songs(self) -> Start {
        let began = Instant::now();
        let (read, mut unreadable) =
            load::read_files(&self.files, |file| &file.path, |file| read_one(file, self.pack()));
        // One deleted or renamed since the listing isn't there to be read; under its new name it
        // comes in as a song added outside. (With the folder itself away, every song stays listed.)
        let gone = |file: &Path| {
            std::fs::symlink_metadata(file).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                && file.parent().is_some_and(Path::is_dir)
        };
        let told = unreadable.len();
        unreadable.retain(|file| !gone(&file.path));
        if unreadable.len() < told {
            let count = told - unreadable.len();
            crate::applog::event("start", &format!("songs: {count} files listed had gone when they were to be read"));
        }
        let took = began.elapsed().as_millis();
        let SongFiles { files, whole, copy, opened } = self;
        let early = if opened > 0 { format!(" ({opened} of them as the ids were settled)") } else { String::new() };
        let Some(Copy { songs, place, folder, pack, listed, read: copy_read }) = copy else {
            crate::applog::event("start", &format!("songs: all {} files opened{early}, in {took} ms", files.len()));
            return Start { songs: read.into_iter().map(|read| read.song).collect(), unreadable, next: None };
        };
        let packed = read.iter().filter(|read| read.packed).count();
        let (pack, unused) = match pack {
            Ok(pack) => (Some(pack), String::new()),
            Err(why) => (None, format!(" (not used: {why})")),
        };
        crate::applog::event(
            "start",
            &format!(
                "songs: {packed} of {} files taken from the packed copy{unused}, the others opened{early}; listed in {} ms, copy read in {} ms, songs read in {took} ms",
                files.len(),
                listed.as_millis(),
                copy_read.as_millis(),
            ),
        );
        let mut start = Start { unreadable, ..Start::default() };
        let mut texts = HashMap::new();
        for Read { song, text, .. } in read {
            if let Some(text) = text
                && let Some(name) = song.path.file_name().and_then(|name| name.to_str())
            {
                texts.insert(name.to_owned(), text);
            }
            start.songs.push(song);
        }
        let as_it_was = packed == files.len() && pack.as_ref().is_some_and(|pack| pack.songs.len() == packed);
        // A folder listed in part says nothing of the others, which the copy may have.
        if !as_it_was && whole {
            start.next = Some(Next { songs, place, folder, files, texts, pack });
        }
        start
    }
}

fn read_one(file: &Listed, pack: Option<&Pack>) -> Result<Read, NotRead> {
    // (Its text joins the copy from where it is.)
    if let Some(taken) = &file.taken {
        let song = load::song_of(&file.path, &taken.text, taken.stamp, true)?;
        return Ok(Read { song, text: None, packed: false });
    }
    if let (Some(pack), Some(name), Some(look)) = (pack, file.name(), file.look)
        && let Some((text, _)) = pack.text(name, look)
        && let Ok(song) =
            load::song_of(&file.path, text, look.stamp().map(|stamp| stamp.just_read(text.as_bytes())), true)
    {
        return Ok(Read { song, text: None, packed: true });
    }
    let ((text, stamp), look) = load::read_library_text(&file.path, Look::of_open)?;
    let song = load::song_of(&file.path, &text, stamp, true)?;
    let may_join = file.may_join(look, &text);
    Ok(Read { song, text: may_join.then_some(text), packed: false })
}

/// The next start's copy, still to be written.
pub struct Next {
    songs: PathBuf,
    place: PathBuf,
    folder: String,
    files: Vec<Listed>,
    /// The texts of the files opened as the songs were read, by name.
    texts: HashMap<String, String>,
    /// The copy this start used.
    pack: Option<Pack>,
}

impl Next {
    /// Writes the copy a few seconds from now, on a thread of its own. A quit meanwhile leaves the
    /// copy as it is.
    pub fn write_soon(self) {
        let write = move || {
            std::thread::sleep(WAIT);
            let began = Instant::now();
            let said = match self.write(SystemTime::now()) {
                Ok(None) => return,
                Ok(Some(songs)) => {
                    format!("the packed copy of {songs} song files was written in {} ms", began.elapsed().as_millis())
                }
                Err(error) => format!("the packed copy of the song files couldn't be written: {error}"),
            };
            crate::applog::event("start", &said);
        };
        let _ = std::thread::Builder::new().name("song pack".to_owned()).spawn(write);
    }

    /// Writes the copy, if it would differ from the one there: how many songs are in it.
    fn write(mut self, now: SystemTime) -> io::Result<Option<usize>> {
        let (mut still, failed) = song_files(&self.songs);
        failed.map_or(Ok(()), Err)?;
        ask_looks(&self.songs, &mut still)?;
        let still: HashSet<(PathBuf, Look)> =
            still.into_iter().filter_map(|file| Some((file.path, file.look?))).collect();
        let settled = now.checked_sub(SETTLED).and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        let (mut songs, mut texts) = (Vec::new(), Vec::new());
        for file in &self.files {
            let (Some(name), Some(look)) = (file.name(), file.look) else { continue };
            // Not a file changed since its text was read, nor just before now.
            if !still.contains(&(file.path.clone(), look)) || settled.is_none_or(|settled| look.changed > settled) {
                continue;
            }
            let taken = file.taken.as_ref().filter(|taken| file.may_join(taken.look, &taken.text));
            let (text, sum) = match taken.map(|taken| &taken.text).or_else(|| self.texts.get(name)) {
                Some(text) => (text.as_str(), sum(text.as_bytes())),
                None => match self.pack.as_ref().and_then(|pack| pack.text(name, look)) {
                    Some((text, song)) => (text, song.sum.clone()),
                    None => continue,
                },
            };
            songs.push(Entry { name: name.to_owned(), look, sum });
            texts.push(text);
        }
        if self.pack.as_ref().is_some_and(|pack| pack.songs == songs) {
            return Ok(None);
        }
        if songs.is_empty() {
            return remove(&self.place).map(|()| None);
        }
        let count = songs.len();
        let list = serde_json::to_vec(&Contents { folder: self.folder, songs })?;
        let partial = self.place.with_extension("part");
        let written = write_private(&partial, |file| {
            file.write_all(MAGIC)?;
            file.write_all(&(list.len() as u64).to_le_bytes())?;
            file.write_all(&Sha256::digest(&list))?;
            file.write_all(&list)?;
            texts.iter().try_for_each(|text| file.write_all(text.as_bytes()))
        })
        .and_then(|()| std::fs::rename(&partial, &self.place));
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        // Not flushed to the disk: a copy a power cut damages is told by its checksums.
        written.map(|()| Some(count))
    }
}

/// Writes a new file only this user may read (on Windows its folder, the user's own, sees to
/// that).
fn write_private(path: &Path, write: impl FnOnce(&mut io::BufWriter<File>) -> io::Result<()>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if let Err(error) = std::fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = io::BufWriter::new(options.open(path)?);
    write(&mut file)?;
    file.flush()
}

#[cfg(test)]
mod tests;
