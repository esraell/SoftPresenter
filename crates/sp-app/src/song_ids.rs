//! Songs in the library are found by their id: playlists, libraries, macros, the song that
//! starts with the app and slides' "go to song" actions all name a library song by the id in
//! its file, so they keep working when the library folder moves or goes to another computer.
//! A song opened from a file elsewhere is still named by that file's path, and one with no file
//! by its title.
//!
//! Files saved before songs were found by id named them by their file's full path or by title.
//! `settle` changes those to ids, once, in whichever library folder is in use: it is set off
//! by each file's version, keeps a copy of every file it rewrites, keeps a name it can't match
//! as it was (the song then shows as missing), and on a second run changes nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sp_model::Uuid;

use crate::load::NotRead;
use crate::outside::{self, Stamp};
use crate::song_pack::SongFiles;

/// The folder, inside the library, where `settle` keeps a copy of each file it changes.
pub const BACKUP_FOLDER: &str = "Backup before song ids";

const INDEX_FILE: &str = "song-ids-index.json";
// Bump when an existing entry can no longer stand in for a song read by settle.
const INDEX_VERSION: u32 = 2;
const MAX_JSON_BYTES: u64 = crate::whole_file::LARGEST_SONG;

/// The key a song is known by: its id for a song in the library's Songs folder, its file's
/// path (without the ending) for one opened from elsewhere, its title for one with no file.
pub fn key_for(source: Option<&Path>, id: Uuid, title: &str) -> String {
    let library = crate::bible_store::data_dir().map(|dir| dir.join("Songs"));
    match source {
        Some(path) if library.is_some_and(|songs| path.parent() == Some(songs.as_path())) => id.to_string(),
        Some(path) => path.with_extension("").to_string_lossy().into_owned(),
        None => format!("title:{title}"),
    }
}

/// Where a song new to the library is kept: in the Songs folder, in a file named by its id, so
/// two songs with one title never collide.
pub fn library_path(id: Uuid) -> Option<PathBuf> {
    let songs = crate::bible_store::data_dir()?.join("Songs");
    Some(songs.join(format!("{id}.{}", crate::load::SONG_EXTENSION)))
}

/// The key a song new to the library is known by once it is kept at [`library_path`]: its id
/// (its title where there is no data folder). The window knows it before the song is filed (a
/// song of the song catalog put in a playlist joins the library right after; see
/// `catalog_songs`), and the app files it under the same key.
pub fn library_key(id: Uuid, title: &str) -> String {
    key_for(library_path(id).as_deref(), id, title)
}

/// The library's songs, as `settle` matches old names against them.
struct Songs {
    /// By the name of their file, without the ending.
    by_file: HashMap<String, String>,
    /// By title: every song's id with that title.
    by_title: HashMap<String, Vec<String>>,
}

impl Songs {
    /// The id an old name stands for, or `None` to keep the name as it is: already an id, a
    /// file outside the library, or a song that can't be found (which then shows as missing).
    fn resolve(&self, key: &str) -> Option<String> {
        if Uuid::parse_str(key).is_ok() {
            return None;
        }
        if let Some(title) = key.strip_prefix("title:") {
            return match self.by_title.get(title).map(Vec::as_slice) {
                Some([one]) => Some(one.clone()),
                _ => None,
            };
        }
        // A file in a Songs folder is matched by its name inside this library, wherever the
        // path said the library was.
        let path = Path::new(key);
        let in_songs = path.parent().and_then(Path::file_name).is_some_and(|name| name == "Songs");
        if !in_songs {
            return None;
        }
        let name = path.file_name()?.to_string_lossy();
        let stem = [crate::load::SONG_EXTENSION, crate::load::OLD_SONG_EXTENSION]
            .iter()
            .find_map(|ending| name.strip_suffix(&format!(".{ending}")))
            .unwrap_or(&name);
        self.by_file.get(stem).cloned()
    }
}

/// What `settle` did, a line each, for the log.
type Done = Vec<String>;

/// Changes the old song names in `folder`'s files to ids, and gives a song file whose id another
/// file already has (a copy made in the Finder) an id of its own. With `backup`, a copy of each
/// file is kept in `BACKUP_FOLDER` before it is first changed. Returns what was done.
/// The songs are those `texts` lists, and the ones the index doesn't know are read through it: it
/// keeps them for the library's own reading.
pub fn settle(folder: &Path, backup: bool, texts: &mut SongFiles) -> Done {
    let mut done = Done::new();
    let mut keeper = Keeper { folder: folder.to_path_buf(), backup, done: Vec::new() };
    let mut files: Vec<SongFile> =
        texts.listed().enumerate().map(|(at, (path, stamp))| SongFile::new(at, path, stamp)).collect();
    let listed = texts.whole();
    let index_path = folder.join(INDEX_FILE);
    let mut index = if !backup {
        Err("settling a library copy")
    } else if !listed {
        Err("the Songs folder could not be fully listed")
    } else {
        SongIndex::read(&index_path)
    };
    let cached = index.as_ref().map_err(|&why| why).and_then(|index| {
        let indexed = index.fill(&mut files, texts);
        let copies = duplicates(&files);
        // A new file can win an id under the usual rules. Start from disk in that case,
        // before changing the id of an indexed file.
        if copies.iter().any(|&(copy, _)| !files[copy].read) {
            return Err("an indexed song needs a new id");
        }
        Ok((copies, indexed))
    });
    let (copies, indexed) = cached.unwrap_or_else(|why| {
        if backup {
            crate::applog::event("start", &format!("song index not used: {why}"));
        }
        index = Err(why);
        read_files(files.iter_mut().filter(|file| !file.read), texts);
        (duplicates(&files), 0)
    });
    if backup {
        let read = files.len() - indexed;
        crate::applog::event("start", &format!("song ids: {read} files read, {indexed} taken from the index"));
    }
    let songs = settle_song_ids(&mut files, copies, texts, &mut keeper, &mut done);
    // Whether this start converts files from before songs were found by id. The preferences and
    // macros say no version, so a name there that can't be matched is said only on such a start,
    // not on every start after.
    let services = folder.join("services.json");
    let old_services = read_json(&services).is_some_and(|v| v.get("version").and_then(Value::as_u64).unwrap_or(1) < 2);
    let old_libraries = read_json(&folder.join("libraries.json")).is_some_and(|v| v.is_array());
    let old_songs = files.iter().any(|file| file.old_actions.is_some());
    let converting = old_services || old_libraries || old_songs;

    // Playlists.
    if let Some(mut value) = read_json(&services)
        && value.get("version").and_then(Value::as_u64).unwrap_or(1) < 2
    {
        for service in value.get_mut("list").and_then(Value::as_array_mut).into_iter().flatten() {
            for item in service.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
                if item.get("kind").and_then(Value::as_str) != Some("song") {
                    continue;
                }
                let old = item.get("key").and_then(Value::as_str).unwrap_or_default().to_owned();
                if let Some(id) = note(&mut done, &songs, "playlist item", &old, true) {
                    item["key"] = Value::String(id);
                }
            }
        }
        value["version"] = Value::from(2);
        let _ = keeper.write(&services, &value, &mut done);
    }

    // Libraries: a list of keys each, in a file that said no version before.
    let libraries = folder.join("libraries.json");
    if let Some(Value::Array(mut list)) = read_json(&libraries) {
        for library in &mut list {
            for key in library.get_mut("songs").and_then(Value::as_array_mut).into_iter().flatten() {
                let old = key.as_str().unwrap_or_default().to_owned();
                if let Some(id) = note(&mut done, &songs, "library entry", &old, true) {
                    *key = Value::String(id);
                }
            }
        }
        let wrapped = serde_json::json!({
            "format": crate::libraries::FORMAT,
            "version": crate::libraries::VERSION,
            "libraries": list,
        });
        let _ = keeper.write(&libraries, &wrapped, &mut done);
    }

    // The song that starts on the Announcements layer with the app. Its file has no version,
    // so it is looked at each time; a name that can't be matched is left quietly.
    let prefs = folder.join("preferences.json");
    if let Some(mut value) = read_json(&prefs)
        && let Some(start) = value.get_mut("start_with")
        && start.get("play").and_then(Value::as_str) == Some("announcements")
    {
        let old = start.get("song").and_then(Value::as_str).unwrap_or_default().to_owned();
        if let Some(id) = note(&mut done, &songs, "song started with the app", &old, converting) {
            start["song"] = Value::String(id);
            let _ = keeper.write(&prefs, &value, &mut done);
        }
    }

    // Macros' "go to song" steps; the same.
    let macros = folder.join("macros.json");
    if let Some(mut value) = read_json(&macros)
        && song_actions(&mut value, &songs, "macro step", converting, &mut done)
    {
        let _ = keeper.write(&macros, &value, &mut done);
    }

    // Slides' "go to song" actions, in song files saved before songs were found by id. A song
    // with such an action is written as version 2, which an older build refuses rather than
    // misreads.
    for file in &mut files {
        if let Some(mut value) = file.old_actions.take() {
            song_actions(&mut value, &songs, "slide action", true, &mut done);
            value["version"] = Value::from(2);
            file.rewrite(value, texts, &mut keeper, &mut done);
        }
    }
    if backup && listed {
        SongIndex::save(&index_path, &files, index.as_ref().ok(), &mut done);
    }
    done.extend(keeper.done);
    done
}

fn song_version(value: &Value) -> u64 {
    value.get("version").and_then(Value::as_u64).unwrap_or(1)
}

fn needs_song_actions(value: &Value) -> bool {
    song_version(value) < 2 && has_song_action(value)
}

/// Says what became of an old name, and passes on the id it now is, if any. Not finding a song
/// (or finding several with the title) is said only with `say_missing`.
fn note(done: &mut Done, songs: &Songs, name: &str, old: &str, say_missing: bool) -> Option<String> {
    let new = songs.resolve(old);
    match &new {
        Some(id) => done.push(format!("{name}: {} is now the song {id}", shown(old))),
        None if say_missing && looks_like_library_song(old) => {
            let several = old.strip_prefix("title:").and_then(|title| songs.by_title.get(title)).map_or(0, Vec::len);
            let why = if several > 1 {
                format!("{several} songs have {}", shown(old))
            } else {
                format!("no song found for {}", shown(old))
            };
            done.push(format!("{name}: {why}; kept, and shown as missing"));
        }
        None => {}
    }
    new
}

/// Whether an old name pointed at a song in a library (by title, or a file in a Songs folder),
/// so that not finding it is worth saying.
fn looks_like_library_song(key: &str) -> bool {
    key.starts_with("title:") || Path::new(key).parent().and_then(Path::file_name).is_some_and(|name| name == "Songs")
}

/// A name as the log shows it: a path by its last two parts, so no home folder is written.
fn shown(key: &str) -> String {
    match key.strip_prefix("title:") {
        Some(title) => format!("the title \u{201c}{title}\u{201d}"),
        None => {
            let parts: Vec<&str> = key.rsplit(['/', '\\']).take(2).collect();
            format!("the file \u{2026}/{}", parts.into_iter().rev().collect::<Vec<_>>().join("/"))
        }
    }
}

/// Whether there is a `{"do": "song", …}` anywhere inside `value`.
fn has_song_action(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("do").and_then(Value::as_str) == Some("song") || map.values().any(has_song_action)
        }
        Value::Array(list) => list.iter().any(has_song_action),
        _ => false,
    }
}

/// Changes the old names in every `{"do": "song", "key": …}` inside `value` to ids. Returns
/// whether any changed.
fn song_actions(value: &mut Value, songs: &Songs, name: &str, say_missing: bool, done: &mut Done) -> bool {
    match value {
        Value::Object(map) => {
            let mut any = false;
            if map.get("do").and_then(Value::as_str) == Some("song")
                && let Some(old) = map.get("key").and_then(Value::as_str).map(str::to_owned)
                && let Some(id) = note(done, songs, name, &old, say_missing)
            {
                map.insert("key".to_owned(), Value::String(id));
                any = true;
            }
            for inner in map.values_mut() {
                any |= song_actions(inner, songs, name, say_missing, done);
            }
            any
        }
        Value::Array(list) => {
            let mut any = false;
            for inner in list {
                any |= song_actions(inner, songs, name, say_missing, done);
            }
            any
        }
        _ => false,
    }
}

/// How a song file was, for the index to tell whether it changed.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileStamp {
    size: u64,
    modified: Duration,
}

impl FileStamp {
    pub(crate) fn new(meta: &Metadata) -> Option<Self> {
        let modified = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        meta.is_file().then(|| Self::of(meta.len(), modified))?
    }

    /// Of a file of this size, written this long after 1970.
    pub(crate) fn of(size: u64, modified: Duration) -> Option<Self> {
        (size <= MAX_JSON_BYTES).then_some(Self { size, modified })
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SongSummary {
    id: String,
    version: u64,
    title: String,
}

impl SongSummary {
    fn new(value: &Value) -> Option<Self> {
        Some(Self {
            id: value.get("id")?.as_str()?.to_owned(),
            version: song_version(value),
            title: value.get("title").and_then(Value::as_str).unwrap_or_default().to_owned(),
        })
    }

    fn identity(&self) -> Result<Uuid, &str> {
        Uuid::parse_str(&self.id).map_err(|_| self.id.as_str())
    }
}

#[derive(Serialize, Deserialize)]
struct IndexedSong {
    stamp: FileStamp,
    song: SongSummary,
}

#[derive(Serialize, Deserialize)]
struct SongIndex {
    version: u32,
    // Older indexes had no folder key. Accept the field's absence so we can report their version.
    #[serde(default)]
    folder: String,
    songs: BTreeMap<String, IndexedSong>,
    checksum: String,
}

impl SongIndex {
    fn folder_key(path: &Path) -> String {
        let folder = path.parent().unwrap_or_else(|| Path::new("."));
        let folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        Sha256::digest(folder.as_os_str().as_encoded_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    // A valid JSON file can still have damaged ids or missing entries. The checksum covers the
    // entire listing, in file name order.
    fn checksum(songs: &BTreeMap<String, IndexedSong>) -> Option<String> {
        let bytes = serde_json::to_vec(songs).ok()?;
        Some(Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect())
    }

    fn read(path: &Path) -> Result<Self, &'static str> {
        let text = small_json_text(path).ok_or("the index file is missing or unreadable")?;
        let index: Self = serde_json::from_str(&text).map_err(|_| "the index could not be parsed")?;
        if index.version != INDEX_VERSION {
            return Err("the index was written in a different version");
        }
        if index.folder != Self::folder_key(path) {
            return Err("the index was written for a different folder");
        }
        if Self::checksum(&index.songs).as_ref() != Some(&index.checksum) {
            return Err("the index checksum did not match");
        }
        let mut ids = HashSet::new();
        if index.songs.values().any(|entry| !entry.song.identity().is_ok_and(|id| ids.insert(id))) {
            return Err("the index contains invalid or duplicate song ids");
        }
        Ok(index)
    }

    fn fill(&self, files: &mut [SongFile], texts: &mut SongFiles) -> usize {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok();
        let mut indexed = 0;
        for file in &mut *files {
            if let Some(entry) = file.name().and_then(|name| self.songs.get(name))
                && Some(entry.stamp) == file.index_stamp(now)
            {
                file.song = Some(entry.song.clone());
                indexed += 1;
            }
        }
        read_files(files.iter_mut().filter(|file| file.song.is_none()), texts);
        indexed
    }

    fn save(path: &Path, files: &[SongFile], previous: Option<&Self>, done: &mut Done) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok();
        let entries = files.iter().filter_map(|file| {
            let stamp = file.index_stamp(now)?;
            let song = file.song.as_ref()?;
            song.identity().ok()?;
            Some((file.name()?, stamp, song))
        });
        if previous.is_some_and(|index| {
            let mut count = 0;
            entries.clone().all(|(name, stamp, song)| {
                count += 1;
                index.songs.get(name).is_some_and(|entry| entry.stamp == stamp && &entry.song == song)
            }) && count == index.songs.len()
        }) {
            return;
        }
        let songs: BTreeMap<_, _> =
            entries.map(|(name, stamp, song)| (name.to_owned(), IndexedSong { stamp, song: song.clone() })).collect();
        if let Some(checksum) = Self::checksum(&songs) {
            let index = Self { version: INDEX_VERSION, folder: Self::folder_key(path), songs, checksum };
            let result =
                serde_json::to_vec(&index).map_err(io::Error::other).and_then(|bytes| write_safely(path, bytes, false));
            if let Err(error) = result {
                done.push(format!("could not write {INDEX_FILE}: {error}"));
            }
        }
    }
}

struct SongFile {
    /// Its place in [`SongFiles::listed`].
    at: usize,
    path: PathBuf,
    /// For the index: how it was as it was listed, then when it held what is known of its song.
    /// `None` for one that may have changed since.
    stamp: Option<FileStamp>,
    /// How it was when it held the text this start read of it, or wrote.
    was: Option<Stamp>,
    song: Option<SongSummary>,
    /// Whether it was read at this start, not taken from the index.
    read: bool,
    /// All it holds, when its "go to song" actions are from before songs were found by id.
    old_actions: Option<Value>,
}

impl SongFile {
    fn new(at: usize, path: &Path, stamp: Option<FileStamp>) -> SongFile {
        SongFile { at, path: path.to_path_buf(), stamp, was: None, song: None, read: false, old_actions: None }
    }

    fn name(&self) -> Option<&str> {
        self.path.file_name()?.to_str()
    }

    fn index_stamp(&self, now: Option<Duration>) -> Option<FileStamp> {
        let now = now?;
        self.stamp.filter(|stamp| stamp.modified <= now)
    }

    fn rewrite(&mut self, value: Value, texts: &mut SongFiles, keeper: &mut Keeper, done: &mut Done) -> bool {
        // Unless it is surely as it was read, `value` may not be what it holds any more: it is left
        // for the next start.
        let as_read = self.was.is_some_and(|was| {
            outside::same(outside::stamp(&self.path), Some(was)) && was.still_holds(&self.path).unwrap_or(false)
        });
        if !as_read {
            done.push(format!("{} may have changed since it was read; left as it was", file_name(&self.path)));
            self.stamp = None;
            return false;
        }
        if let Some(written) = keeper.write(&self.path, &value, done) {
            texts.written(self.at);
            self.was = written.was;
            self.song = SongSummary::new(&value);
            self.stamp = written.stamp;
            self.old_actions = needs_song_actions(&value).then_some(value);
            true
        } else {
            // Try again from disk next time, including any migration that could not be saved.
            self.stamp = None;
            false
        }
    }
}

/// Reads `files`, by several threads when they are many: each start of a library whose index is
/// missing or old waits for this, and on Windows it is each file's first opening that takes long.
fn read_files<'a>(files: impl Iterator<Item = &'a mut SongFile>, texts: &mut SongFiles) {
    let mut files: Vec<&mut SongFile> = files.collect();
    let at: Vec<usize> = files.iter().map(|file| file.at).collect();
    let read = texts.read_each(&at, |path, text| {
        let (value, was, too_large): (Option<Value>, _, _) = match text {
            Ok((text, was)) => (serde_json::from_str(text).ok(), was, false),
            // Too large to be read as a song, it still says its id here.
            Err(NotRead::TooLarge) => (read_json(path), None, true),
            Err(_) => (None, None, false),
        };
        let song = value.as_ref().and_then(SongSummary::new);
        // For the index, only if the file is still as it was then (and is no link to another).
        let now = fs::symlink_metadata(path).ok();
        let still = was.is_some() && outside::same(now.as_ref().and_then(outside::stamp_of), was);
        let stamp = now.filter(|_| still).and_then(|meta| FileStamp::new(&meta));
        (song, value.filter(|value| !too_large && needs_song_actions(value)), was, stamp)
    });
    for (file, (song, old_actions, was, stamp)) in files.iter_mut().zip(read) {
        file.read = true;
        file.song = song;
        file.old_actions = old_actions;
        file.was = was;
        file.stamp = stamp;
    }
}

/// For each duplicate, its position and the position of the file that keeps the id. The file
/// named after that id wins, else the oldest, else the first by name.
fn duplicates(files: &[SongFile]) -> Vec<(usize, usize)> {
    let born = |path: &Path| fs::metadata(path).and_then(|meta| meta.created().or_else(|_| meta.modified())).ok();
    let mut keeps = HashMap::new();
    let identified: Vec<_> =
        files.iter().enumerate().filter_map(|(i, file)| Some((i, file.song.as_ref()?.identity()))).collect();
    for &(i, id) in &identified {
        keeps
            .entry(id)
            .and_modify(|kept: &mut usize| {
                let named_for_it = |index: usize| {
                    let file = &files[index];
                    file.path.file_stem().is_some_and(|stem| {
                        file.song.as_ref().is_some_and(|song| stem.to_string_lossy() == song.id.as_str())
                    })
                };
                let better = match (named_for_it(i), named_for_it(*kept)) {
                    (true, false) => true,
                    (false, true) => false,
                    // Files come in name order, so the first by name wins a tie.
                    _ => born(&files[i].path).zip(born(&files[*kept].path)).is_some_and(|(new, old)| new < old),
                };
                if better {
                    *kept = i;
                }
            })
            .or_insert(i);
    }
    identified
        .into_iter()
        .filter_map(|(i, id)| {
            let kept = keeps[&id];
            (i != kept).then_some((i, kept))
        })
        .collect()
}

/// The id a copy of a song gets, from the song's and the name of the copy's file: two computers with
/// one synced library give a copy the same, so neither changes what the other wrote.
pub(crate) fn copys_id(song: Uuid, copy: &Path) -> Uuid {
    id_from(&[song.as_bytes(), file_name(copy).as_bytes()])
}

/// An id made from these, one after the other: the same each time.
pub(crate) fn id_from(parts: &[&[u8]]) -> Uuid {
    let sum = parts.iter().fold(Sha256::new(), |sum, part| sum.chain_update(part)).finalize();
    let mut id = [0; 16];
    id.copy_from_slice(&sum[..16]);
    // Marked as an id made in a way of the program's own (version 8).
    id[6] = (id[6] & 0x0f) | 0x80;
    id[8] = (id[8] & 0x3f) | 0x80;
    Uuid::from_bytes(id)
}

fn settle_song_ids(
    files: &mut [SongFile],
    copies: Vec<(usize, usize)>,
    texts: &mut SongFiles,
    keeper: &mut Keeper,
    done: &mut Done,
) -> Songs {
    if !copies.is_empty() {
        let mut ids: HashSet<Uuid> = files.iter().filter_map(|file| file.song.as_ref()?.identity().ok()).collect();
        let at: Vec<usize> = copies.iter().map(|&(copy, _)| files[copy].at).collect();
        let values: Vec<Option<Value>> = texts.read_each(&at, |_, text| serde_json::from_str(text.ok()?.0).ok());
        for ((copy, kept), value) in copies.into_iter().zip(values) {
            let Some(mut value) = value else { continue };
            let song = files[kept].song.as_ref().and_then(|song| song.identity().ok());
            let mut fresh = song.map_or_else(Uuid::new_v4, |song| copys_id(song, &files[copy].path));
            while !ids.insert(fresh) {
                fresh = Uuid::new_v4();
            }
            value["id"] = Value::String(fresh.to_string());
            if files[copy].rewrite(value, texts, keeper, done) {
                done.push(format!(
                    "{} had the same id as {}; it now has an id of its own",
                    file_name(&files[copy].path),
                    file_name(&files[kept].path)
                ));
            }
        }
    }
    let mut songs = Songs { by_file: HashMap::new(), by_title: HashMap::new() };
    for file in files {
        let Some(song) = &file.song else { continue };
        if let Some(stem) = file.path.file_stem() {
            songs.by_file.insert(stem.to_string_lossy().into_owned(), song.id.clone());
        }
        songs.by_title.entry(song.title.clone()).or_default().push(song.id.clone());
    }
    songs
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&small_json_text(path)?).ok()
}

fn small_json_text(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    // Settings and songs are small; anything far bigger is not one of them.
    if !meta.is_file() || meta.len() > MAX_JSON_BYTES {
        return None;
    }
    crate::whole_file::read_text_most(path, MAX_JSON_BYTES).ok()
}

struct Written {
    stamp: Option<FileStamp>,
    was: Option<Stamp>,
}

fn write_safely(path: &Path, text: impl AsRef<[u8]>, keep_stamp: bool) -> io::Result<Written> {
    let partial = path.with_extension("ids-part");
    let result = fs::write(&partial, text).and_then(|()| {
        // Stamp the file we wrote, in case something replaces it after the rename.
        let meta = keep_stamp.then(|| fs::symlink_metadata(&partial).ok()).flatten();
        fs::rename(&partial, path)?;
        let (stamp, was) = (meta.as_ref().and_then(FileStamp::new), meta.as_ref().and_then(outside::stamp_of));
        Ok(Written { stamp, was })
    });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Writes changed files, each beside itself and then moved into place, after keeping a copy
/// of the file as it was (once) when asked to.
struct Keeper {
    folder: PathBuf,
    backup: bool,
    done: Done,
}

impl Keeper {
    fn write(&mut self, path: &Path, value: &Value, done: &mut Done) -> Option<Written> {
        if self.backup
            && let Ok(inside) = path.strip_prefix(&self.folder)
        {
            let copy = self.folder.join(BACKUP_FOLDER).join(inside);
            if !copy.exists() {
                let kept = copy.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                    && std::fs::copy(path, &copy).is_ok();
                if !kept {
                    done.push(format!("could not keep a copy of {}; left it as it was", file_name(path)));
                    return None;
                }
            }
        }
        let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
        text.push('\n');
        match write_safely(path, text, crate::load::is_song_file(path)) {
            Ok(written) => {
                self.done.push(format!("rewrote {}", file_name(path)));
                Some(written)
            }
            Err(e) => {
                done.push(format!("could not rewrite {}: {e}", file_name(path)));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::opened;

    /// A start's, by itself.
    fn settle(folder: &Path, backup: bool) -> Done {
        super::settle(folder, backup, &mut SongFiles::at(&folder.join("Songs"), None))
    }

    fn temp(name: &str) -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("sp-song-ids-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Songs")).unwrap();
        dir
    }

    fn song(folder: &Path, file: &str, id: &str, title: &str, extra: &str) {
        let text = format!(
            r#"{{"format":"softpresenter-presentation","version":1,"id":"{id}","title":"{title}","groups":[]{extra}}}"#
        );
        std::fs::write(folder.join("Songs").join(file), text).unwrap();
    }

    const RIVER: &str = "11111111-1111-4111-8111-111111111111";
    const HILLS: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn a_copy_gets_the_same_id_on_every_computer() {
        let song = Uuid::from_u128(0x1234);
        let id = |song: Uuid, file: &str| copys_id(song, Path::new(file));
        let here = id(song, "/Users/one/Songs/River (conflicted copy).sppres");
        assert_eq!(here, id(song, "/Volumes/two/Songs/River (conflicted copy).sppres"));
        assert_ne!(here, id(song, "/Users/one/Songs/River (conflicted copy 2).sppres"));
        assert_ne!(here, id(Uuid::from_u128(0x1235), "/Users/one/Songs/River (conflicted copy).sppres"));
        assert_ne!(here, song);
        assert_eq!(here.get_version_num(), 8);
    }

    /// A copy found at the start, made while the app was closed, gets the id it gets while it runs.
    #[test]
    fn a_copy_found_at_the_start_gets_the_id_every_computer_gives_it() {
        let folder = temp("steady");
        song(&folder, &format!("{RIVER}.sppres"), RIVER, "River Song", "");
        let copy = folder.join("Songs").join("River (conflicted copy).sppres");
        song(&folder, "River (conflicted copy).sppres", RIVER, "River Song", "");
        settle(&folder, false);
        let id = read(copy.clone())["id"].clone();
        assert_eq!(id, copys_id(Uuid::parse_str(RIVER).unwrap(), &copy).to_string());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A library as an older build left it, its paths naming another computer's folder.
    fn old_library(name: &str) -> PathBuf {
        let folder = temp(name);
        let action =
            format!(r#","slides_extra":[{{"do":"song","key":"/elsewhere/Library/SoftPresenter/Songs/{HILLS}"}}]"#);
        song(&folder, &format!("{RIVER}.sppres"), RIVER, "River Song", &action);
        song(&folder, &format!("{HILLS}.sppres"), HILLS, "Quiet Hills", "");
        let old = |id: &str| format!("/elsewhere/Library/SoftPresenter/Songs/{id}");
        let services = serde_json::json!({
            "format": "softpresenter-services", "version": 1, "current": 0,
            "list": [{"name": "Sunday", "items": [
                {"kind": "song", "key": old(RIVER), "title": "River Song"},
                {"kind": "song", "key": "title:Quiet Hills", "title": "Quiet Hills"},
                {"kind": "song", "key": "title:New Song", "title": "New Song"},
                {"kind": "song", "key": "/Users/someone/Desktop/notes", "title": "notes"},
                {"kind": "header", "name": "Sermon"},
            ]}],
        });
        std::fs::write(folder.join("services.json"), services.to_string()).unwrap();
        let libraries =
            serde_json::json!([{"id": Uuid::new_v4(), "name": "Youth", "songs": [old(HILLS), old("gone")]}]);
        std::fs::write(folder.join("libraries.json"), libraries.to_string()).unwrap();
        let prefs = serde_json::json!({"dissolve": true, "start_with": {"play": "announcements", "song": old(RIVER)}});
        std::fs::write(folder.join("preferences.json"), prefs.to_string()).unwrap();
        let macros = serde_json::json!([{"id": Uuid::new_v4(), "name": "Open", "actions": [{"do": "song", "key": "title:River Song"}]}]);
        std::fs::write(folder.join("macros.json"), macros.to_string()).unwrap();
        folder
    }

    fn read(path: PathBuf) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn settle_reads(folder: &Path) -> usize {
        let songs = folder.join("Songs");
        opened::take(&songs);
        settle(folder, true);
        opened::take(&songs)
    }

    /// A start without an index opens each song file once, for its id and for its song (a copy it
    /// gives an id of its own is read again as written).
    #[test]
    fn a_first_start_opens_each_song_file_once() {
        const SONGS: usize = 300;
        let folder = temp("once");
        let songs = folder.join("Songs");
        let id = |n: usize| Uuid::from_u128(n as u128 + 1);
        for n in 0..SONGS {
            song(&folder, &format!("{}.sppres", id(n)), &id(n).to_string(), &format!("Song {n}"), "");
        }
        song(&folder, "copy.sppres", &id(7).to_string(), "Song 7", "");
        for place in [None, Some(folder.join("songs-at-start.cache"))] {
            opened::take(&songs);
            let _ = fs::remove_file(folder.join(INDEX_FILE));
            let mut texts = SongFiles::at(&songs, place.as_deref());
            super::settle(&folder, true, &mut texts);
            assert_eq!(opened::take(&songs), SONGS + 1);
            let start = texts.songs();
            // Only the first start rewrote the copy.
            assert_eq!(opened::take(&songs), usize::from(place.is_none()));
            let ids: HashMap<Uuid, &str> =
                start.songs.iter().map(|loaded| (loaded.song.id, loaded.song.title.as_str())).collect();
            assert_eq!((start.songs.len(), ids.len(), start.unreadable.len()), (SONGS + 1, SONGS + 1, 0));
            assert_eq!(ids.get(&copys_id(id(7), Path::new("copy.sppres"))), Some(&"Song 7"));
            for n in 0..SONGS {
                assert_eq!(ids.get(&id(n)), Some(&format!("Song {n}").as_str()));
            }
            assert_eq!(start.next.is_some(), place.is_some(), "the texts are kept for the packed copy");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    fn two_songs(name: &str) -> PathBuf {
        let folder = temp(name);
        song(&folder, "river.sppres", RIVER, "River Song", "");
        song(&folder, "hills.sppres", HILLS, "Quiet Hills", "");
        folder
    }

    fn set_modified(path: &Path, modified: SystemTime) {
        fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
    }

    #[test]
    fn unchanged_songs_are_not_opened_again() {
        let folder = old_library("index-unchanged");
        assert_eq!(settle_reads(&folder), 2);
        let index = SongIndex::read(&folder.join(INDEX_FILE)).unwrap();
        assert_eq!(index.songs[&format!("{RIVER}.sppres")].song.version, 2);
        assert_eq!(index.songs[&format!("{HILLS}.sppres")].song.version, 1);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn external_size_and_time_changes_are_read_again() {
        let folder = two_songs("index-edited");
        assert_eq!(settle_reads(&folder), 2);
        let path = folder.join("Songs/river.sppres");
        let earlier = fs::metadata(&path).unwrap().modified().unwrap();

        song(&folder, "river.sppres", RIVER, "A longer title", "");
        set_modified(&path, earlier);
        assert_eq!(settle_reads(&folder), 1);
        song(&folder, "river.sppres", RIVER, "A longer River", "");
        set_modified(&path, earlier - Duration::from_secs(60));
        assert_eq!(settle_reads(&folder), 1);
        let index = SongIndex::read(&folder.join(INDEX_FILE)).unwrap();
        assert_eq!(index.songs["river.sppres"].song.id, RIVER);
        assert_eq!(index.songs["river.sppres"].song.title, "A longer River");
        assert_eq!(read(path)["id"], RIVER);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_copy_is_rekeyed_against_the_indexed_original() {
        let folder = temp("index-copy");
        let original = format!("{RIVER}.sppres");
        song(&folder, &original, RIVER, "River Song", "");
        assert_eq!(settle_reads(&folder), 1);
        let original = folder.join("Songs").join(original);
        let copy = folder.join("Songs/copy.sppres");
        fs::copy(&original, &copy).unwrap();
        set_modified(&copy, fs::metadata(&original).unwrap().modified().unwrap());
        assert_eq!(settle_reads(&folder), 1);
        assert_eq!(read(original)["id"], RIVER);
        let copy_id = read(copy)["id"].as_str().unwrap().to_owned();
        assert_ne!(copy_id, RIVER);
        assert!(Uuid::parse_str(&copy_id).is_ok());
        assert_eq!(read(folder.join(BACKUP_FOLDER).join("Songs/copy.sppres"))["id"], RIVER);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_new_file_named_for_the_id_can_win_against_an_indexed_song() {
        let folder = two_songs("index-new-winner");
        assert_eq!(settle_reads(&folder), 2);
        let name = format!("{RIVER}.sppres");
        let former = folder.join("Songs/river.sppres");
        let winner = folder.join("Songs").join(name);
        fs::copy(&former, &winner).unwrap();
        assert!(settle_reads(&folder) >= 3);
        assert_eq!(read(winner)["id"], RIVER);
        assert_ne!(read(former)["id"], RIVER);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_failed_rewrite_does_not_cache_an_id_that_was_never_saved() {
        let folder = temp("index-rewrite-error");
        let name = format!("{RIVER}.sppres");
        song(&folder, &name, RIVER, "River Song", "");
        assert_eq!(settle_reads(&folder), 1);
        let copy = folder.join("Songs/copy.sppres");
        fs::copy(folder.join("Songs").join(&name), &copy).unwrap();
        let partial = copy.with_extension("ids-part");
        fs::create_dir(&partial).unwrap();
        settle(&folder, true);
        assert_eq!(read(copy.clone())["id"], RIVER);
        let index = SongIndex::read(&folder.join(INDEX_FILE)).unwrap();
        assert!(!index.songs.contains_key("copy.sppres"));
        assert_eq!(index.songs[&name].song.id, RIVER);
        fs::remove_dir(partial).unwrap();
        assert_eq!(settle_reads(&folder), 1);
        assert_ne!(read(copy)["id"], RIVER);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_deleted_song_leaves_the_index() {
        let folder = two_songs("index-deleted");
        assert_eq!(settle_reads(&folder), 2);
        fs::remove_file(folder.join("Songs/hills.sppres")).unwrap();
        assert_eq!(settle_reads(&folder), 0);
        let index = SongIndex::read(&folder.join(INDEX_FILE)).unwrap();
        assert_eq!(index.songs.len(), 1);
        assert_eq!(index.songs["river.sppres"].song.id, RIVER);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_missing_corrupt_or_old_index_is_rebuilt() {
        let folder = two_songs("index-rebuilt");
        let path = folder.join(INDEX_FILE);
        assert_eq!(settle_reads(&folder), 2);
        let good = fs::read_to_string(&path).unwrap();
        let mut old = read(path.clone());
        old["version"] = Value::from(INDEX_VERSION + 1);
        let mut damaged = read(path.clone());
        damaged["songs"]["river.sppres"]["song"]["id"] = Value::String(Uuid::new_v4().to_string());
        for bad in ["{broken".to_owned(), old.to_string(), damaged.to_string()] {
            fs::write(&path, bad).unwrap();
            assert_eq!(settle_reads(&folder), 2);
            assert_eq!(fs::read_to_string(&path).unwrap(), good);
            assert_eq!(settle_reads(&folder), 0);
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(settle_reads(&folder), 2);
        assert_eq!(fs::read_to_string(path).unwrap(), good);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn duplicate_ids_in_the_index_are_checked_against_disk() {
        let folder = two_songs("index-duplicate-ids");
        assert_eq!(settle_reads(&folder), 2);
        let path = folder.join(INDEX_FILE);
        let mut index = SongIndex::read(&path).unwrap();
        index.songs.get_mut("river.sppres").unwrap().song.id = HILLS.to_owned();
        index.checksum = SongIndex::checksum(&index.songs).unwrap();
        fs::write(&path, serde_json::to_vec(&index).unwrap()).unwrap();
        assert_eq!(settle_reads(&folder), 2);
        assert_eq!(read(folder.join("Songs/river.sppres"))["id"], RIVER);
        assert_eq!(read(folder.join("Songs/hills.sppres"))["id"], HILLS);
        assert_eq!(SongIndex::read(&path).unwrap().songs["river.sppres"].song.id, RIVER);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_corrupt_song_is_read_on_its_own() {
        let folder = two_songs("index-corrupt-song");
        fs::write(folder.join("Songs/broken.sppres"), "{broken").unwrap();
        assert_eq!(settle_reads(&folder), 3);
        assert_eq!(settle_reads(&folder), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_appledouble_file_is_read_on_its_own() {
        let folder = two_songs("index-appledouble");
        fs::write(folder.join("Songs/._river.sppres"), [0x00, 0x05, 0x16, 0x07]).unwrap();
        assert_eq!(settle_reads(&folder), 3);
        assert_eq!(settle_reads(&folder), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_future_modified_time_keeps_only_that_song_out_of_the_index() {
        let folder = two_songs("index-future");
        assert_eq!(settle_reads(&folder), 2);
        let path = folder.join("Songs/river.sppres");
        let original = fs::metadata(&path).unwrap().modified().unwrap();
        set_modified(&path, SystemTime::now() + Duration::from_secs(3600));
        for _ in 0..2 {
            assert_eq!(settle_reads(&folder), 1);
            let index = SongIndex::read(&folder.join(INDEX_FILE)).unwrap();
            assert_eq!(index.songs.len(), 1);
            assert_eq!(index.songs["hills.sppres"].song.id, HILLS);
            assert!(!index.songs.contains_key("river.sppres"));
        }
        set_modified(&path, original);
        assert_eq!(settle_reads(&folder), 1);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn legacy_references_resolve_to_indexed_songs() {
        let folder = two_songs("index-legacy-references");
        assert_eq!(settle_reads(&folder), 2);
        let action = r#","slides_extra":[{"do":"song","key":"title:Quiet Hills"}]"#;
        song(&folder, "new.sppres", "33333333-3333-4333-8333-333333333333", "New Song", action);
        let services = serde_json::json!({
            "version": 1,
            "list": [{"items": [{"kind": "song", "key": "/elsewhere/Songs/river"}]}],
        });
        fs::write(folder.join("services.json"), services.to_string()).unwrap();
        assert_eq!(settle_reads(&folder), 1);
        assert_eq!(read(folder.join("services.json"))["list"][0]["items"][0]["key"], RIVER);
        assert_eq!(read(folder.join("Songs/new.sppres"))["slides_extra"][0]["key"], HILLS);
        assert_eq!(settle_reads(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn old_names_become_ids_and_what_cant_be_found_is_kept() {
        let folder = old_library("settle");
        let done = settle(&folder, true);
        let services = read(folder.join("services.json"));
        assert_eq!(services["version"], 2);
        let keys: Vec<&str> = services["list"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item.get("key").and_then(Value::as_str))
            .collect();
        assert_eq!(keys, [RIVER, HILLS, "title:New Song", "/Users/someone/Desktop/notes"]);
        let libraries = read(folder.join("libraries.json"));
        assert_eq!(libraries["version"], 2);
        assert_eq!(
            libraries["libraries"][0]["songs"],
            serde_json::json!([HILLS, "/elsewhere/Library/SoftPresenter/Songs/gone"])
        );
        assert_eq!(read(folder.join("preferences.json"))["start_with"]["song"], RIVER);
        assert_eq!(read(folder.join("preferences.json"))["dissolve"], true, "the other choices stay");
        assert_eq!(read(folder.join("macros.json"))[0]["actions"][0]["key"], RIVER);
        let river = read(folder.join("Songs").join(format!("{RIVER}.sppres")));
        assert_eq!(river["version"], 2);
        assert_eq!(river["slides_extra"][0]["key"], HILLS);
        let hills = read(folder.join("Songs").join(format!("{HILLS}.sppres")));
        assert_eq!(hills["version"], 1, "a song without a song action is left alone");
        // The log names what changed and what was kept, without anyone's home folder.
        assert!(
            done.iter().any(|line| line.contains("no song found for the title \u{201c}New Song\u{201d}")),
            "{done:?}"
        );
        assert!(done.iter().all(|line| !line.contains("/elsewhere/Library")), "{done:?}");
        // A copy of each file as it was is kept.
        let kept = folder.join(BACKUP_FOLDER);
        assert_eq!(read(kept.join("services.json"))["version"], 1);
        assert!(read(kept.join("libraries.json")).is_array());
        assert!(kept.join("Songs").join(format!("{RIVER}.sppres")).is_file());
        assert!(!kept.join("Songs").join(format!("{HILLS}.sppres")).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Its date can't be in the index, and it is changed to ids as any other.
    #[test]
    fn a_song_dated_before_1970_has_its_actions_changed_to_ids() {
        let folder = old_library("before-1970");
        let path = folder.join("Songs").join(format!("{RIVER}.sppres"));
        set_modified(&path, SystemTime::UNIX_EPOCH - Duration::from_secs(86_400));
        let done = settle(&folder, true);
        let river = read(path);
        assert_eq!((&river["version"], &river["slides_extra"][0]["key"]), (&Value::from(2), &Value::from(HILLS)));
        assert!(done.iter().any(|line| line == &format!("rewrote {RIVER}.sppres")), "{done:?}");
        fs::remove_dir_all(folder).unwrap();
    }

    /// A file is written only when it is known to be as it was read, and what is left is said.
    #[test]
    fn a_song_file_with_no_stamp_to_go_by_is_not_written() {
        let folder = two_songs("no-stamp");
        let path = folder.join("Songs/river.sppres");
        let held = read(path.clone());
        let mut texts = SongFiles::at(&folder.join("Songs"), None);
        let (mut keeper, mut done) = (Keeper { folder: folder.clone(), backup: true, done: Vec::new() }, Vec::new());
        let mut file = SongFile::new(1, &path, None);
        assert!(!file.rewrite(serde_json::json!({"id": HILLS}), &mut texts, &mut keeper, &mut done));
        assert_eq!(read(path.clone()), held);
        assert_eq!(done, ["river.sppres may have changed since it was read; left as it was"]);
        file.was = outside::stamp(&path);
        assert!(file.rewrite(serde_json::json!({"id": HILLS}), &mut texts, &mut keeper, &mut done));
        assert_eq!(read(path)["id"], HILLS);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_second_run_changes_nothing() {
        let folder = old_library("twice");
        settle(&folder, true);
        let snapshot = |folder: &Path| -> Vec<(PathBuf, String)> {
            let mut all = Vec::new();
            let mut stack = vec![folder.to_path_buf()];
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(dir).unwrap().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else {
                        all.push((path.clone(), std::fs::read_to_string(&path).unwrap()));
                    }
                }
            }
            all.sort();
            all
        };
        let before = snapshot(&folder);
        let done = settle(&folder, true);
        assert!(done.is_empty(), "{done:?}");
        assert_eq!(snapshot(&folder), before);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_song_file_copied_in_the_finder_gets_an_id_of_its_own() {
        let folder = temp("copies");
        // "<id> copy" sorts before "<id>" (a space before a dot): the file named after the id
        // keeps it all the same.
        song(&folder, &format!("{RIVER} copy.sppres"), RIVER, "River Song", "");
        song(&folder, &format!("{RIVER}.sppres"), RIVER, "River Song", "");
        let done = settle(&folder, false);
        let original = read(folder.join(format!("Songs/{RIVER}.sppres")));
        let copy = read(folder.join(format!("Songs/{RIVER} copy.sppres")));
        assert_eq!(original["id"], RIVER, "the file named after the id keeps it");
        assert_ne!(copy["id"], RIVER);
        assert!(Uuid::parse_str(copy["id"].as_str().unwrap()).is_ok());
        assert!(
            done.iter().any(|line| line.contains(&format!("{RIVER} copy.sppres had the same id as {RIVER}.sppres"))),
            "{done:?}"
        );
        assert!(!folder.join(BACKUP_FOLDER).exists(), "no copies kept when not asked");
        assert!(settle(&folder, false).is_empty());
        // Neither named after the id: the oldest keeps it.
        let other = temp("copies-oldest");
        song(&other, "b.sppres", HILLS, "Quiet Hills", "");
        std::thread::sleep(std::time::Duration::from_millis(20));
        song(&other, "a.sppres", HILLS, "Quiet Hills", "");
        settle(&other, false);
        assert_eq!(read(other.join("Songs/b.sppres"))["id"], HILLS, "the older file keeps the id");
        assert_ne!(read(other.join("Songs/a.sppres"))["id"], HILLS);
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_copied_song_with_an_old_slide_action_keeps_both_changes() {
        // The copy needs an id of its own and its old "go to song" action changed: the second
        // change is written over the first, so it must start from the file as the first left it.
        let folder = temp("copy-and-action");
        let action = r#","slides_extra":[{"do":"song","key":"title:Quiet Hills"}]"#;
        song(&folder, &format!("{RIVER} copy.sppres"), RIVER, "River Song", action);
        song(&folder, &format!("{RIVER}.sppres"), RIVER, "River Song", "");
        song(&folder, &format!("{HILLS}.sppres"), HILLS, "Quiet Hills", "");
        settle(&folder, false);
        let copy = read(folder.join(format!("Songs/{RIVER} copy.sppres")));
        assert_ne!(copy["id"], RIVER, "the copy kept its id of its own");
        assert_eq!(copy["version"], 2);
        assert_eq!(copy["slides_extra"][0]["key"], HILLS, "and its action points at the song by id");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn names_are_matched_inside_this_library_only() {
        let songs = Songs {
            by_file: HashMap::from([(RIVER.to_owned(), RIVER.to_owned())]),
            by_title: HashMap::from([
                ("River Song".to_owned(), vec![RIVER.to_owned()]),
                ("Twice".to_owned(), vec![RIVER.to_owned(), HILLS.to_owned()]),
            ]),
        };
        assert_eq!(songs.resolve(&format!("/a/b/Songs/{RIVER}")).as_deref(), Some(RIVER));
        assert_eq!(songs.resolve(&format!("/a/b/Songs/{RIVER}.sppres")).as_deref(), Some(RIVER));
        assert_eq!(songs.resolve(&format!("/a/b/Other/{RIVER}")), None, "not a Songs folder");
        assert_eq!(songs.resolve("title:River Song").as_deref(), Some(RIVER));
        assert_eq!(songs.resolve("title:Twice"), None, "two songs with that title: kept as missing");
        assert_eq!(songs.resolve(RIVER), None, "already an id");
    }
}
