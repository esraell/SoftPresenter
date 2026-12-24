//! A whole folder of the songs [`marked_song`] reads: `Songs`, a file for each song, in folders of
//! its own if the person made some, and beside it `Sets`, a file for each set
//! (`sp_model::read_marked_set`). It is one library: a song's key is its place in `Songs`, and a
//! folder in there gives its songs' library its name. Files are only read; a link isn't followed,
//! a hidden file is passed over, and a file kept only in the cloud isn't opened, as that would
//! fetch it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sp_model::carried::{
    Carried, CarriedPlaylist, CarriedSong, LeftBehind, MOST_CARRIED_PLAYLISTS, MOST_CARRIED_SONGS,
};
use sp_model::{NoWords, Reason};

use super::library::Own;
use super::library_folder::{
    add, child, entries, files_in, is_folder, is_kind, may_be_library, no_words, still_there, unknown,
};
use super::marked_song::{self, LARGEST, read_whole, song_at, title_of};
use super::{Refused, Why, file_name, is_importable_by_ending, is_song_file, is_taken_by_itself, unreadable};
use crate::find_songs::{Marks, marks};

const SONGS: &str = "Songs";
const SETS: &str = "Sets";
/// How many files, and folders in `Songs`, are looked into to tell what a folder is.
const FIRST: usize = 20;
/// How many files are gone through for those: songs of other kinds may come before them, told by their
/// names.
const MOST_PASSED: usize = 2_000;

/// True for a `Songs` folder that has such a song among its first files, or those of the folders in
/// it; and for the folder that has it, when `Sets` is there too. (Without it, a folder of all kinds
/// of things that has one named `Songs` would count as one library.)
pub fn is_one(path: &Path) -> bool {
    if !may_be_library(path) {
        return false;
    }
    let Some(songs) = songs_of(path) else { return false };
    if songs != path && named(path, SETS).is_none() {
        return false;
    }
    let mut folders = vec![songs];
    let inside = entries(&folders[0]).filter(|entry| is_kind(entry, true)).take(FIRST);
    folders.extend(inside.filter(|entry| !marks(entry).cloud).map(|entry| entry.path()));
    let files = folders.iter().flat_map(|folder| entries(folder)).filter(|entry| is_kind(entry, false));
    let of_others = |path: &Path| is_importable_by_ending(path) || is_song_file(path);
    let mut files = files.take(MOST_PASSED).filter(|entry| !of_others(&entry.path())).take(FIRST);
    files.any(|entry| !marks(&entry).cloud && marked_song::is_one(&entry.path()))
}

/// The folders of its songs and sets, which are looked all through. No file there is the library's
/// alone: its own have names that no other reader takes, and what others take is left to them.
pub(super) fn own(folder: &Path) -> Own {
    Own { through: songs_of(folder).into_iter().chain(named(folder, SETS)).collect(), ..Own::default() }
}

/// Every song of the library, handed to `each` as it is read, then its sets as playlists, then
/// what stays behind, until `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    read_marked(path, until, each, &marks)
}

/// [`read_each`], with what the system says of each file from `marks`.
fn read_marked(
    path: &Path,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
    marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
) -> Result<(), Refused> {
    let refused = |why: Why| Refused { said: unreadable(&file_name(path), &why.words()), why };
    let songs = songs_of(path).ok_or_else(|| refused(Why::Reader(Reason::DocumentDamaged)))?;
    let mut left: Vec<LeftBehind> = Vec::new();
    // Each song by the name of its file, which is how a set names it; `None` for a name that
    // songs in two folders have.
    let mut by_name: HashMap<String, Option<(String, String)>> = HashMap::new();
    for file in files_in(&songs, MOST_CARRIED_SONGS, until, &mut left, marks).map_err(refused)? {
        if until() {
            return Ok(());
        }
        if is_taken_by_itself(&file.path, file.cloud) {
            continue;
        }
        let song = if file.cloud {
            no_words(&file, NoWords::InCloud)
        } else if std::fs::metadata(&file.path).is_err() {
            still_there(&songs).map_err(refused)?;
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
                Err(_) => {
                    still_there(&songs).map_err(refused)?;
                    no_words(&file, NoWords::Missing)
                }
            }
        };
        by_name
            .entry(title_of(&file.path).to_lowercase())
            .and_modify(|song| *song = None)
            .or_insert_with(|| Some((song.key.clone(), song.title.clone())));
        each(Carried::Song(Box::new(CarriedSong { library: file.folders.last().cloned(), ..song })));
    }

    let song_named = |name: &str| by_name.get(&name.to_lowercase()).cloned().flatten();
    let sets = match named(path, SETS) {
        Some(sets) => files_in(&sets, MOST_CARRIED_PLAYLISTS, until, &mut left, marks).map_err(refused)?,
        None => {
            // (There, and only in the cloud.)
            if child(path, SETS, true).is_some() {
                add(&mut left, unknown(&path.join(SETS)));
            }
            Vec::new()
        }
    };
    for file in sets {
        if until() {
            return Ok(());
        }
        let bytes = if file.cloud { None } else { read_whole(&file.path, LARGEST, until).ok().flatten() };
        let read = bytes.and_then(|bytes| {
            // (With letters that can't be read, its songs wouldn't be found by their names.)
            let text = Some(sp_model::decode_xml(&bytes)).filter(|text| !text.contains(char::REPLACEMENT_CHARACTER))?;
            sp_model::read_marked_set(&text, &title_of(&file.path), &song_named).ok()
        });
        match read {
            Some((set, stays)) => {
                each(Carried::Playlist(CarriedPlaylist { id: file.key, folders: file.folders, ..set }));
                stays.into_iter().for_each(|kind| add(&mut left, kind));
            }
            None if is_taken_by_itself(&file.path, file.cloud) => {}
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
    if let Some(inside) = named(path, SONGS) {
        return Some(inside);
    }
    let is_it = path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(SONGS)) && is_folder(path);
    is_it.then(|| path.to_owned())
}

/// The folder of that name in `path`, in any case; none for a link, or for one only in the cloud:
/// looking in it would fetch its list.
fn named(path: &Path, name: &str) -> Option<PathBuf> {
    child(path, name, true).filter(|found| !marks(found).cloud).map(|found| found.path())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::find_songs::tests::Tree;
    use sp_model::carried::{CarriedItem, LeftKind};

    fn song(title: &str) -> Vec<u8> {
        format!("<song><title>{title}</title><lyrics>[V1]\n Words of {title}\n</lyrics></song>").into_bytes()
    }

    fn library(name: &str) -> Tree {
        let tree = Tree::new(name);
        for (place, title) in
            [("Songs/Harbour", "Quiet Harbour"), ("Songs/Tide", "Tide"), ("Songs/Hymns/Old/Tide", "Old Tide")]
        {
            tree.write(place, &song(title));
        }
        tree.write("Songs/Broken", b"<song><lyrics> One</lyrics>");
        tree.write("Songs/readme.pdf", b"Buy lamps");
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
                ("Tide", None, "Tide", None),
                ("Hymns/Old/Tide", Some("Old"), "Old Tide", None),
            ]
        );
        let [.., Carried::Playlist(set), Carried::Left(left)] = all.as_slice() else { panic!("{all:?}") };
        assert_eq!(set.id, "2026/Sunday");
        assert_eq!((set.name.as_str(), set.folders.as_slice()), ("Sunday", ["2026".to_owned()].as_slice()));
        let item = |key: &str, title: &str| CarriedItem::Song {
            key: key.to_owned(),
            title: title.to_owned(),
            arrangement: None,
        };
        // Two songs have the second name, and none the third: neither is guessed at.
        assert_eq!(set.items, [item("Harbour", "Quiet Harbour"), item("/Tide", "Tide"), item("/Gone", "Gone")]);
        let names = vec!["readme.pdf".to_owned(), "Cut".to_owned()];
        assert_eq!(left, &LeftBehind { kind: LeftKind::Unknown, count: 2, names });
    }

    #[test]
    fn a_drive_taken_out_midway_and_a_set_with_broken_letters_say_so() {
        let tree = library("marked-library-gone");
        tree.write(
            "Sets/Broken",
            b"<set><slide_groups><slide_group name=\"\xcc\xe8\" type=\"song\"/></slide_groups></set>",
        );
        let all = read(&tree.0);
        assert_eq!(all.iter().filter(|thing| matches!(thing, Carried::Playlist(_))).count(), 1);
        let Some(Carried::Left(left)) = all.last() else { panic!("{all:?}") };
        assert!(left.names.contains(&"Broken".to_owned()), "{left:?}");
        let mut given = 0;
        let gone = read_each(&tree.0, &|| false, &mut |_| {
            given += 1;
            std::fs::remove_dir_all(tree.0.join("Songs")).unwrap();
        });
        assert_eq!(given, 1);
        assert!(matches!(gone.unwrap_err().why, Why::System(_)));
    }

    #[test]
    fn a_song_or_a_set_only_in_the_cloud_is_said_and_not_opened() {
        let tree = library("marked-library-cloud");
        let cloud = |entry: &std::fs::DirEntry| Marks {
            hidden: false,
            cloud: entry.file_name() == "Harbour" || entry.file_name() == "Sunday",
        };
        let mut all = Vec::new();
        read_marked(&tree.0, &|| false, &mut |thing| all.push(thing), &cloud).unwrap();
        let why = all.iter().find_map(|thing| match thing {
            Carried::Song(song) if song.key == "Harbour" => Some(song.song.as_ref().err().copied()),
            _ => None,
        });
        assert_eq!(why, Some(Some(NoWords::InCloud)));
        let Some(Carried::Left(left)) = all.last() else { panic!("{all:?}") };
        assert!(left.names.contains(&"Sunday".to_owned()), "{left:?}");
    }

    #[test]
    fn a_stop_ends_it_and_the_limits_are_counted() {
        let tree = library("marked-library-stop");
        let songs = Cell::new(0);
        read_each(&tree.0, &|| songs.get() == 3, &mut |_| songs.set(songs.get() + 1)).unwrap();
        assert_eq!(songs.get(), 3);
        let mut left = Vec::new();
        assert_eq!(files_in(&tree.0.join("Songs"), 2, &|| false, &mut left, &marks).unwrap().len(), 2);
        assert_eq!(left, [LeftBehind { kind: LeftKind::Cut, count: 3, names: Vec::new() }]);
    }

    /// Which file a folder gives first is the disk's to say.
    #[test]
    fn songs_of_other_kinds_before_them_dont_hide_its_songs() {
        let tree = Tree::new("marked-library-among");
        for n in 0..300 {
            tree.write(&format!("Songs/Bay {n}.txt"), b"Buy lamps");
        }
        assert!(!is_one(&tree.0.join("Songs")));
        tree.write("Songs/Tide", &song("Tide"));
        assert!(is_one(&tree.0.join("Songs")));
    }

    #[test]
    fn other_folders_are_not_libraries() {
        let tree = Tree::new("marked-library-other");
        tree.write("Songs/Notes", b"Buy lamps");
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone")));
        let refused = read_each(&tree.0.join("gone"), &|| false, &mut |_| {}).unwrap_err();
        assert_eq!(refused.why, Why::Reader(Reason::DocumentDamaged));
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
