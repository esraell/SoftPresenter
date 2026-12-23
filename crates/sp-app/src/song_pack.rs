//! One packed copy of the library's song files, so the start of a large library opens one file
//! instead of thousands: on a Windows PC with 9,890 songs, opening each took 1.8 to 5.8 s, while
//! listing their folder took a tenth of a second.
//!
//! The song files stay the truth. The Songs folder's listing says which songs there are; the copy
//! is only looked up for the text of one, and that text is read as a song by the same reader as
//! the file's. The text is taken from the copy only when all of this holds, else the song's own
//! file is opened, as without the copy:
//! - the file has the name, the size, the written time, the **change time** and the file number it
//!   had when it was copied. The change time is the system's own, set at any change and by no
//!   ordinary program, so a file edited or restored with its old size and date is told apart;
//! - it is an ordinary file with one name (hard link), whose words are on this computer;
//! - its text in the copy still has its checksum. The copy is refused whole when its own list is
//!   damaged, it is cut short, or it is from another version or for another folder.
//!
//! There is no copy where the listing can't be gone by: on a network folder, or a disk that keeps
//! no change times (FAT, exFAT). What it can't notice: on Windows the listing doesn't tell of a
//! file another program has written and still holds open, neither closed nor flushed. That song is
//! as it was copied until it is opened, when the app looks at the file's own time and size
//! (`outside`), or until the next start after the other program let go of it.
//!
//! The copy is written a few seconds after the start, on a thread of its own, from the texts just
//! read, and only when something differs. A file joins it only if its look is the same before its
//! text was read and as the copy is written, and it hadn't changed just before that. Saving a song
//! never touches the copy. It can be deleted at any time.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::load::{self, Loaded, NotRead, Unreadable};

/// A smaller library has no copy: opening this many files costs little anywhere.
const FEWEST: usize = 256;
/// A library whose files are larger than this together has none: it is held in memory as it is
/// read and written.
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
    fn stamp(&self) -> Option<crate::outside::Stamp> {
        Some((SystemTime::UNIX_EPOCH.checked_add(self.modified)?, self.size))
    }

    /// The look of an open file, as the file itself says it. `None` for one that is always
    /// opened (see the top). `listed` is what the folder's listing said.
    #[cfg(unix)]
    fn of_open(file: &File, _listed: Option<Look>) -> Option<Look> {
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
    fn of_open(file: &File, listed: Option<Look>) -> Option<Look> {
        let (look, names) = sp_winapi::look_at(file).ok()?;
        if names != 1 { None } else { Look::of(&look, listed?.number) }
    }

    #[cfg(windows)]
    fn of(look: &sp_winapi::FileLook, number: u64) -> Option<Look> {
        let since = |at: u64| sp_winapi::system_time_of(at)?.duration_since(SystemTime::UNIX_EPOCH).ok();
        // A change time of 0 (none is kept) is before 1970, so no look.
        look.is_plain().then_some(())?;
        Some(Look { size: look.size, modified: since(look.modified)?, changed: since(look.changed)?, number })
    }
}

/// A song file in the Songs folder.
struct Listed {
    path: PathBuf,
    look: Option<Look>,
}

impl Listed {
    fn name(&self) -> Option<&str> {
        self.path.file_name()?.to_str()
    }
}

/// The song files in `songs`, in the order the system lists them.
#[cfg(unix)]
fn listing(songs: &Path) -> io::Result<Vec<Listed>> {
    Ok(std::fs::read_dir(songs)?
        .flatten()
        .filter(|entry| load::is_song_file(&entry.path()))
        .map(|entry| Listed { path: entry.path(), look: entry.metadata().ok().and_then(|meta| Look::of(&meta)) })
        .collect())
}

#[cfg(windows)]
fn listing(songs: &Path) -> io::Result<Vec<Listed>> {
    Ok(sp_winapi::list_folder(songs)?
        .into_iter()
        .map(|file| Listed { path: songs.join(&file.name), look: Look::of(&file.look, file.number) })
        .filter(|file| load::is_song_file(&file.path))
        .collect())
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

/// Whether a copy is kept: only on Windows, where opening a file the system hasn't looked into
/// before took 3 ms (22 Dec 2026, its virus protection on): 28 s for 10,000 songs, 0.2 s with the
/// copy. On a Mac they took 0.1 s, and the copy saved nothing.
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

/// Reads the library's own song files (`load::load_library`), the texts of those that are as they
/// were from the copy at `place`.
pub fn load(songs: &Path, place: Option<&Path>) -> Start {
    let began = Instant::now();
    let files = place.and_then(|place| Some((place, listing(songs).ok()?)));
    let Some((place, files)) = files.filter(|(_, files)| files.len() >= FEWEST) else {
        // A library grown small leaves no copy of its songs behind.
        if let Some(place) = place {
            let _ = std::fs::remove_file(place);
        }
        let entries = std::fs::read_dir(songs).into_iter().flatten().flatten();
        let paths: Vec<PathBuf> = entries.map(|entry| entry.path()).filter(|path| load::is_song_file(path)).collect();
        let (songs, unreadable) = load::load_library(&paths);
        let took = began.elapsed().as_millis();
        crate::applog::event("start", &format!("songs: all {} files opened, in {took} ms", paths.len()));
        return Start { songs, unreadable, next: None };
    };
    let listed = began.elapsed();
    let folder = folder_key(songs);
    let (pack, unused) = match Pack::read(place, &folder) {
        Ok(pack) => (Some(pack), None),
        Err(why) => (None, Some(why)),
    };
    let pack_read = began.elapsed();
    let (read, unreadable) = load::read_files(&files, |file| &file.path, |file| read_one(file, pack.as_ref()));
    let packed = read.iter().filter(|read| read.packed).count();
    crate::applog::event(
        "start",
        &format!(
            "songs: {packed} of {} files taken from the packed copy{}, the others opened; listed in {} ms, copy read in {} ms, songs read in {} ms",
            files.len(),
            unused.map(|why| format!(" (not used: {why})")).unwrap_or_default(),
            listed.as_millis(),
            (pack_read - listed).as_millis(),
            (began.elapsed() - pack_read).as_millis(),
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
    if !as_it_was {
        start.next = Some(Next { songs: songs.to_path_buf(), place: place.to_path_buf(), folder, files, texts, pack });
    }
    start
}

fn read_one(file: &Listed, pack: Option<&Pack>) -> Result<Read, NotRead> {
    if let (Some(pack), Some(name), Some(look)) = (pack, file.name(), file.look)
        && let Some((text, _)) = pack.text(name, look)
        && let Ok(song) = load::song_of(&file.path, text, look.stamp(), true)
    {
        return Ok(Read { song, text: None, packed: true });
    }
    let ((text, stamp), look) = load::read_text(&file.path, |open| Look::of_open(open, file.look))?;
    let song = load::song_of(&file.path, &text, stamp, true)?;
    // Its folder's listing and the file itself must say the same of it, or the listing can't be
    // gone by.
    let may_join = look.is_some() && look == file.look && look.is_some_and(|look| look.size == text.len() as u64);
    Ok(Read { song, text: may_join.then_some(text), packed: false })
}

/// The next start's copy, still to be written.
pub struct Next {
    songs: PathBuf,
    place: PathBuf,
    folder: String,
    files: Vec<Listed>,
    /// The texts read from the files, by name.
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
        let still: HashSet<(PathBuf, Look)> =
            listing(&self.songs)?.into_iter().filter_map(|file| Some((file.path, file.look?))).collect();
        let settled = now.checked_sub(SETTLED).and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        let (mut songs, mut texts, mut size) = (Vec::new(), Vec::new(), 0);
        for file in &self.files {
            let (Some(name), Some(look)) = (file.name(), file.look) else { continue };
            // Not a file changed since its text was read, nor just before now.
            if !still.contains(&(file.path.clone(), look)) || settled.is_none_or(|settled| look.changed > settled) {
                continue;
            }
            let (text, sum) = match self.texts.get(name) {
                Some(text) => (text.as_str(), sum(text.as_bytes())),
                None => match self.pack.as_ref().and_then(|pack| pack.text(name, look)) {
                    Some((text, song)) => (text, song.sum.clone()),
                    None => continue,
                },
            };
            size += look.size;
            songs.push(Entry { name: name.to_owned(), look, sum });
            texts.push(text);
        }
        if self.pack.as_ref().is_some_and(|pack| pack.songs == songs) {
            return Ok(None);
        }
        if songs.is_empty() || size > LARGEST {
            return match std::fs::remove_file(&self.place) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(None),
            };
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
