//! A whole folder of the songs [`marked_song`] reads: `Songs`, a file for each song, in folders of
//! its own if the person made some, and beside it `Sets`, a file for each set
//! (`sp_model::read_marked_set`). It is one library: a song's key is its place in `Songs`, and a
//! folder in there gives its songs' library its name. Files are only read; a link isn't followed,
//! a hidden file is passed over, and a file kept only in the cloud isn't opened, as that would
//! fetch it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sp_model::carried::{
    Carried, CarriedPlaylist, CarriedSong, LeftBehind, LeftKind, MOST_CARRIED_PLAYLISTS, MOST_CARRIED_SONGS,
};
use sp_model::{NoWords, Reason};

use super::marked_song::{self, LARGEST, read_whole, song_at, title_of};
use super::{Refused, Why, file_name, unreadable};
use crate::find_songs::marks;

const SONGS: &str = "Songs";
const SETS: &str = "Sets";
/// How many folders deep songs and sets are looked for, and the most files and folders looked at.
const DEEPEST: usize = 8;
const MOST_LOOKED_AT: usize = 100_000;
/// How many files, and folders in `Songs`, are looked into to tell what a folder is.
const FIRST: usize = 20;

/// True for a folder with a `Songs` folder that has such a song among its first files, or those
/// of the folders in it; and for such a `Songs` folder by itself.
pub fn is_one(path: &Path) -> bool {
    let Some(songs) = songs_of(path) else { return false };
    let mut folders = vec![songs];
    folders.extend(entries(&folders[0]).filter(|entry| is_kind(entry, true)).take(FIRST).map(|entry| entry.path()));
    let mut files = folders.iter().flat_map(|folder| entries(folder)).filter(|entry| is_kind(entry, false)).take(FIRST);
    files.any(|entry| !marks(&entry).cloud && marked_song::is_one(&entry.path()))
}

/// Every song of the library, handed to `each` as it is read, then its sets as playlists, then
/// what stays behind, until `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let refused = |why: Why| Refused { said: unreadable(&file_name(path), &why.words()), why };
    let songs = songs_of(path).ok_or_else(|| refused(Why::Reader(Reason::UnknownForm)))?;
    std::fs::read_dir(&songs).map_err(|error| refused(Why::System(error.to_string())))?;
    let mut left: Vec<LeftBehind> = Vec::new();
    // Each song by the name of its file, which is how a set names it; `None` for a name that
    // songs in two folders have.
    let mut by_name: HashMap<String, Option<(String, String)>> = HashMap::new();
    for file in files_in(&songs, MOST_CARRIED_SONGS, until, &mut left) {
        if until() {
            return Ok(());
        }
        let song = if file.cloud {
            no_words(&file, NoWords::Missing)
        } else if !marked_song::is_one(&file.path) {
            add(&mut left, unknown(&file.path));
            continue;
        } else {
            match song_at(&file.path, &file.key, until) {
                Ok(Some(song)) => song,
                Ok(None) => return Ok(()),
                Err(Why::Reader(Reason::DocumentTooLarge)) => no_words(&file, NoWords::TooLong),
                Err(Why::Reader(_)) => no_words(&file, NoWords::Damaged),
                Err(_) => no_words(&file, NoWords::Missing),
            }
        };
        by_name
            .entry(title_of(&file.path).to_lowercase())
            .and_modify(|song| *song = None)
            .or_insert_with(|| Some((song.key.clone(), song.title.clone())));
        each(Carried::Song(Box::new(CarriedSong { library: file.folders.last().cloned(), ..song })));
    }

    let song_named = |name: &str| by_name.get(&name.to_lowercase()).cloned().flatten();
    let sets = path.join(SETS);
    let sets = if is_folder(&sets) { files_in(&sets, MOST_CARRIED_PLAYLISTS, until, &mut left) } else { Vec::new() };
    for file in sets {
        if until() {
            return Ok(());
        }
        let bytes = if file.cloud { None } else { read_whole(&file.path, LARGEST, until).ok().flatten() };
        let read = bytes.and_then(|bytes| {
            sp_model::read_marked_set(&sp_model::decode_text(&bytes), &title_of(&file.path), &song_named).ok()
        });
        match read {
            Some((set, stays)) => {
                each(Carried::Playlist(CarriedPlaylist { folders: file.folders, ..set }));
                stays.into_iter().for_each(|kind| add(&mut left, kind));
            }
            None => add(&mut left, unknown(&file.path)),
        }
    }
    if !until() {
        left.sort_by_key(|kind| kind.kind);
        left.into_iter().for_each(|kind| each(Carried::Left(kind)));
    }
    Ok(())
}

/// The folder of songs: the one named so in `path`, else `path` when it has that name.
fn songs_of(path: &Path) -> Option<PathBuf> {
    let inside = path.join(SONGS);
    if is_folder(&inside) {
        return Some(inside);
    }
    let is_it = path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(SONGS)) && is_folder(path);
    is_it.then(|| path.to_owned())
}

/// A folder that is no link to one.
fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// What a folder holds, but for hidden files; nothing for one that can't be looked in.
fn entries(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> + use<> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|entry| !entry.file_name().to_string_lossy().starts_with('.') && !marks(entry).hidden)
}

/// A folder, or a file; never a link.
fn is_kind(entry: &std::fs::DirEntry, folder: bool) -> bool {
    entry.file_type().is_ok_and(|kind| if folder { kind.is_dir() } else { kind.is_file() })
}

/// A file of the library.
struct File {
    path: PathBuf,
    /// Its place in the folder looked through, with `/` between its parts on every system.
    key: String,
    /// The folders it is in there, the outermost first.
    folders: Vec<String>,
    /// It is only in the cloud.
    cloud: bool,
}

/// The files in a folder and the folders in it, each folder's by name, and at most `most` of
/// them; those past that, and folders too deep or not to be looked in, are counted in `left`.
fn files_in(root: &Path, most: usize, until: &dyn Fn() -> bool, left: &mut Vec<LeftBehind>) -> Vec<File> {
    let mut files = Vec::new();
    let mut looked_at = 0;
    let mut cut = 0;
    let mut folders: Vec<(PathBuf, Vec<String>)> = vec![(root.to_owned(), Vec::new())];
    while let Some((folder, inside)) = folders.pop() {
        if until() {
            break;
        }
        if std::fs::read_dir(&folder).is_err() {
            add(left, unknown(&folder));
            continue;
        }
        let mut found: Vec<std::fs::DirEntry> = entries(&folder).take(MOST_LOOKED_AT - looked_at + 1).collect();
        if found.len() > MOST_LOOKED_AT - looked_at {
            found.pop();
            cut += 1;
        }
        looked_at += found.len();
        found.sort_by_key(std::fs::DirEntry::file_name);
        let mut deeper = Vec::new();
        for entry in found {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_kind(&entry, true) {
                if inside.len() >= DEEPEST {
                    cut += 1;
                } else {
                    deeper.push((entry.path(), [inside.as_slice(), &[name]].concat()));
                }
            } else if !is_kind(&entry, false) {
                add(left, unknown(&entry.path()));
            } else if files.len() >= most {
                cut += 1;
            } else {
                files.push(File {
                    path: entry.path(),
                    key: [inside.as_slice(), &[name]].concat().join("/"),
                    folders: inside.clone(),
                    cloud: marks(&entry).cloud,
                });
            }
        }
        folders.extend(deeper.into_iter().rev());
    }
    if cut > 0 {
        add(left, LeftBehind { kind: LeftKind::Cut, count: cut, names: Vec::new() });
    }
    files
}

/// A song whose file can't be read, by its file's name.
fn no_words(file: &File, why: NoWords) -> CarriedSong {
    CarriedSong {
        key: file.key.clone(),
        library: None,
        title: title_of(&file.path),
        song: Err(why),
        behind: Vec::new(),
        boxes: Vec::new(),
        wordless: Vec::new(),
        left: Vec::new(),
    }
}

/// A file or folder that isn't read, by its name.
fn unknown(path: &Path) -> LeftBehind {
    LeftBehind { kind: LeftKind::Unknown, count: 1, names: vec![file_name(path)] }
}

/// Adds to the count of a kind, with the first few names.
fn add(all: &mut Vec<LeftBehind>, more: LeftBehind) {
    const NAMES: usize = 5;
    let Some(kind) = all.iter_mut().find(|kind| kind.kind == more.kind) else {
        all.push(more);
        return;
    };
    kind.count += more.count;
    for name in more.names {
        if kind.names.len() < NAMES && !kind.names.contains(&name) {
            kind.names.push(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::find_songs::tests::Tree;
    use sp_model::carried::CarriedItem;

    fn song(title: &str) -> Vec<u8> {
        format!("<song><title>{title}</title><lyrics>[V1]\n Words of {title}\n</lyrics></song>").into_bytes()
    }

    fn library(name: &str) -> Tree {
        let tree = Tree::new(name);
        for (place, title) in
            [("Songs/Harbour", "Quiet Harbour"), ("Songs/Hymns/Tide", "Tide"), ("Songs/Hymns/Old/Tide", "Old Tide")]
        {
            tree.write(place, &song(title));
        }
        tree.write("Songs/Broken", b"<song><lyrics> One</lyrics>");
        tree.write("Songs/readme.txt", b"Buy lamps");
        tree.write("Songs/.hidden", &song("Hidden"));
        let item = |name: &str| format!("<slide_group name=\"{name}\" type=\"song\"/>");
        let items = [item("harbour"), item("Tide"), item("Gone")].concat();
        tree.write("Sets/2026/Sunday", format!("<set><slide_groups>{items}</slide_groups></set>").as_bytes());
        tree.write("Sets/Cut", b"<set><slide_groups>");
        tree
    }

    fn read(path: &Path) -> Vec<Carried> {
        let mut all = Vec::new();
        read_each(path, &|| false, &mut |thing| all.push(thing)).unwrap();
        all
    }

    #[test]
    fn a_folder_is_one_library_with_its_folders_and_sets() {
        let tree = library("marked-library");
        assert!(is_one(&tree.0) && is_one(&tree.0.join("Songs")));
        assert!(!is_one(&tree.0.join("Sets")) && !is_one(&tree.0.join("Songs/Hymns")));
        let all = read(&tree.0);
        let songs: Vec<(&str, Option<&str>, &str, Option<NoWords>)> = all
            .iter()
            .filter_map(|thing| match thing {
                Carried::Song(song) => Some((
                    song.key.as_str(),
                    song.library.as_deref(),
                    song.title.as_str(),
                    song.song.as_ref().err().copied(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            songs,
            [
                ("Broken", None, "Broken", Some(NoWords::Damaged)),
                ("Harbour", None, "Quiet Harbour", None),
                ("Hymns/Tide", Some("Hymns"), "Tide", None),
                ("Hymns/Old/Tide", Some("Old"), "Old Tide", None),
            ]
        );
        let [.., Carried::Playlist(set), Carried::Left(left)] = all.as_slice() else { panic!("{all:?}") };
        assert_eq!((set.name.as_str(), set.folders.as_slice()), ("Sunday", ["2026".to_owned()].as_slice()));
        let item = |key: &str, title: &str| CarriedItem::Song {
            key: key.to_owned(),
            title: title.to_owned(),
            arrangement: None,
        };
        // Two songs have the second name, and none the third: neither is guessed at.
        assert_eq!(set.items, [item("Harbour", "Quiet Harbour"), item("Tide", "Tide"), item("Gone", "Gone")]);
        let names = vec!["readme.txt".to_owned(), "Cut".to_owned()];
        assert_eq!(left, &LeftBehind { kind: LeftKind::Unknown, count: 2, names });
    }

    #[test]
    fn a_stop_ends_it_and_the_limits_are_counted() {
        let tree = library("marked-library-stop");
        let songs = Cell::new(0);
        read_each(&tree.0, &|| songs.get() == 3, &mut |_| songs.set(songs.get() + 1)).unwrap();
        assert_eq!(songs.get(), 3);
        let mut left = Vec::new();
        assert_eq!(files_in(&tree.0.join("Songs"), 2, &|| false, &mut left).len(), 2);
        assert_eq!(left, [LeftBehind { kind: LeftKind::Cut, count: 3, names: Vec::new() }]);
    }

    #[test]
    fn other_folders_are_not_libraries() {
        let tree = Tree::new("marked-library-other");
        tree.write("Songs/Notes", b"Buy lamps");
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone")));
        let refused = read_each(&tree.0.join("gone"), &|| false, &mut |_| {}).unwrap_err();
        assert_eq!(refused.why, Why::Reader(Reason::UnknownForm));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let tree = library("marked-library-link");
        std::os::unix::fs::symlink(&tree.0, tree.0.join("Songs/Round")).unwrap();
        let all = read(&tree.0);
        assert_eq!(all.iter().filter(|thing| matches!(thing, Carried::Song(_))).count(), 4);
    }
}
