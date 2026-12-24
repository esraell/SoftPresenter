//! The folder ProPresenter keeps everything in, up to its version 21, or a copy of it, as one
//! library: the song documents under `Libraries`, each folder there a library of its own, and the
//! playlists in the one file `Playlists/Library`. Only ever read.
//!
//! Its songs are the same files a folder of song documents has, and come in the same way, with
//! their pictures and videos (`find_songs::read_within`, by [`song_files`]). What makes it one
//! library is that the playlists name songs in all its folders.

use std::io::Read;
use std::path::{Path, PathBuf};

use sp_model::carried::{
    Carried, CarriedFile, CarriedItem, CarriedPlaylist, CarriedSong, LeftBehind, LeftKind, MOST_CARRIED_SONGS, NotRead,
    Said,
};
use sp_model::{
    LARGEST_PRO_FILE, NoWords, ProSongKnown, Reason, SongTextMode, Uuid, match_pro_songs, read_pro_playlists,
};

use super::library::Own;
use super::library_folder::child;
use super::{
    NotImported, Refused, file_name, import_document_with, is_song_document, is_taken_by_itself, title_from_name,
    unreadable,
};
use crate::find_songs;
use crate::pro_media::{Found, Shown};

const SONGS: &str = "Libraries";
const LISTS: &str = "Playlists";

/// The files of its lists, and its songs' folder, of which the song documents are the library's: the
/// rest (its pictures, what somebody put beside them) is looked through as any folder is.
pub(super) fn own(folder: &Path) -> Own {
    let lists = std::iter::once(PLAYLISTS).chain(OTHER_LISTS.map(|(file, _)| file));
    let these = lists.map(|file| folder.join(LISTS).join(file)).collect();
    let songs = child(folder, SONGS, true).map(|songs| songs.path());
    Own { these, through: songs.into_iter().collect(), ..Own::default() }
}

/// The file of its playlists, as it is said.
pub const LISTS_FILE: &str = "Playlists/Library";
/// The files in `Playlists`: of the playlists, and of its lists of pictures and videos and of
/// sounds, which are only counted.
const PLAYLISTS: &str = "Library";
const OTHER_LISTS: [(&str, LeftKind); 2] = [("Media", LeftKind::Media), ("Audio", LeftKind::Sounds)];

/// How many folders deep, and at how many files and folders, it looks at most.
const MOST_DEEP: usize = 8;
const MOST_LOOKED_AT: usize = 100_000;
/// How many names are given of what stays behind.
const NAMED: usize = 10;

/// Told by its two folders, neither of them a link: a folder named Libraries alone may be anyone's.
pub fn is_one(folder: &Path) -> bool {
    [SONGS, LISTS].iter().all(|own| std::fs::symlink_metadata(folder.join(own)).is_ok_and(|meta| meta.is_dir()))
}

/// A song document of such a library.
pub struct SongFile {
    /// Its place under `Libraries` with `/` between the parts ("Main/River.pro"), as the playlists
    /// name it. One in no folder there begins with `/`, so it is never taken for a file's name alone.
    pub key: String,
    /// The folder it is in there.
    pub library: Option<String>,
    pub title: String,
    pub path: PathBuf,
    /// It is only in the cloud, and never opened.
    pub cloud: bool,
}

#[derive(Default)]
struct Looked {
    songs: Vec<SongFile>,
    /// Files there that no import takes, and folders that can't be looked in, by name.
    others: Vec<String>,
    /// How many files and folders were past the most looked at.
    cut: usize,
}

/// Its song documents, in the order of their folders and names; some of them once `until` says to
/// stop.
pub fn song_files(folder: &Path, until: &dyn Fn() -> bool) -> Result<Vec<SongFile>, Refused> {
    look(folder, until).map(|looked| looked.songs)
}

fn look(folder: &Path, until: &dyn Fn() -> bool) -> Result<Looked, Refused> {
    let mut looked = Looked::default();
    let mut left = MOST_LOOKED_AT;
    // Each folder with its place, the next one last.
    let mut waiting: Vec<(PathBuf, Vec<String>)> = vec![(folder.join(SONGS), Vec::new())];
    while let Some((dir, parts)) = waiting.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => match parts.last() {
                Some(name) => {
                    looked.others.push(name.clone());
                    continue;
                }
                None => {
                    let said = unreadable(&file_name(folder), &e.to_string());
                    return Err(Refused { said, why: find_songs::not_allowed(&e) });
                }
            },
        };
        let mut entries: Vec<std::fs::DirEntry> =
            entries.take_while(|_| !until()).filter_map(Result::ok).take(left + 1).collect();
        if entries.len() > left {
            looked.cut += 1;
            entries.truncate(left);
        }
        left -= entries.len();
        entries.sort_by_key(|entry| entry.file_name());
        let mut inside = Vec::new();
        for entry in entries {
            if until() {
                return Ok(looked);
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else { continue };
            // Never through a link.
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let marks = find_songs::marks(&entry);
            if marks.hidden {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                if parts.len() < MOST_DEEP {
                    inside.push((path, parts.iter().cloned().chain([name]).collect()));
                } else {
                    looked.cut += 1;
                }
            } else if !is_song_document(&path) {
                if !is_taken_by_itself(&path, marks.cloud) {
                    looked.others.push(name);
                }
            } else if looked.songs.len() >= MOST_CARRIED_SONGS {
                looked.cut += 1;
            } else {
                looked.songs.push(SongFile {
                    key: format!("{}/{name}", parts.join("/")),
                    library: parts.first().cloned(),
                    title: title_from_name(&path),
                    path,
                    cloud: marks.cloud,
                });
            }
        }
        waiting.extend(inside.into_iter().rev());
    }
    Ok(looked)
}

/// Its songs, then its playlists, and what else is in them. The playlists that can't be read are
/// said, and never keep the songs from coming.
pub fn read_each(folder: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let looked = look(folder, until)?;
    let mut known = Vec::new();
    for file in looked.songs {
        if until() {
            return Ok(());
        }
        let read = if file.cloud {
            Err(NoWords::InCloud)
        } else {
            import_document_with(&file.path, SongTextMode::PairLanguages).map_err(|refused| no_words(&refused))
        };
        let (song, shown) = match read {
            Ok(read) => (Ok(read.song), read.shown.unwrap_or_default()),
            Err(why) => (Err(why), Shown::default()),
        };
        if let Ok(song) = &song {
            known.push(ProSongKnown::of(file.key.as_str(), song));
        }
        each(Carried::Song(Box::new(CarriedSong {
            title: song.as_ref().map_or_else(|_| file.title.clone(), |song| song.title.clone()),
            key: file.key,
            library: file.library,
            song,
            // One without words is known by these. The import reads the document itself again.
            behind: files(shown.behind),
            boxes: files(shown.boxes),
            wordless: Vec::new(),
            left: Vec::new(),
        })));
    }
    if until() {
        return Ok(());
    }
    let others = (LeftKind::Unknown, looked.others.len(), looked.others);
    for (kind, count, mut names) in [others, (LeftKind::Cut, looked.cut, Vec::new())] {
        names.truncate(NAMED);
        if count > 0 {
            each(Carried::Left(LeftBehind { kind, count, names }));
        }
    }
    playlists(folder, until, &known, each);
    Ok(())
}

/// The files a document shows, where the import looks for them.
fn files(shown: Vec<(Uuid, Found)>) -> Vec<(Uuid, CarriedFile)> {
    let file = |found: Found| CarriedFile { path: found.path, other: None, name: found.name, looping: found.looping };
    shown.into_iter().map(|(at, found)| (at, file(found))).collect()
}

/// Why a document has no song to bring.
fn no_words(refused: &NotImported) -> NoWords {
    if refused.empty { NoWords::Empty } else { NoWords::Damaged }
}

fn playlists(folder: &Path, until: &dyn Fn() -> bool, songs: &[ProSongKnown], each: &mut dyn FnMut(Carried)) {
    // (Stopped, it may be only part of the file, and nobody hears of it any more.)
    let read = |file: &str| {
        let bytes = list_file(folder, file, until)?;
        read_pro_playlists(&bytes).map_err(NotRead::Reader)
    };
    match read(PLAYLISTS) {
        Ok(mut lists) => {
            matched(&mut lists.playlists, songs);
            lists.playlists.into_iter().for_each(|list| each(Carried::Playlist(list)));
            lists.left.into_iter().for_each(|left| each(Carried::Left(left)));
        }
        Err(why) => each(Carried::Said(Said::PlaylistsUnread { file: LISTS_FILE.to_owned(), why })),
    }
    for (file, kind) in OTHER_LISTS {
        let behind = match read(file) {
            Ok(lists) => LeftBehind {
                kind,
                count: lists.playlists.len(),
                names: lists.playlists.into_iter().take(NAMED).map(|list| list.name).collect(),
            },
            Err(NotRead::Missing) => continue,
            Err(_) => LeftBehind { kind: LeftKind::Unknown, count: 1, names: vec![format!("{LISTS}/{file}")] },
        };
        if behind.count > 0 {
            each(Carried::Left(behind));
        }
    }
}

/// Gives the playlists' songs the keys of the songs read. An order asked for that its song hasn't
/// got stays asked for: the report says the song has its usual one.
fn matched(playlists: &mut [CarriedPlaylist], songs: &[ProSongKnown]) {
    let mut asked = Vec::new();
    for (list, playlist) in playlists.iter().enumerate() {
        for (item, carried) in playlist.items.iter().enumerate() {
            if let CarriedItem::Song { arrangement: Some(order), .. } = carried {
                asked.push((list, item, order.clone()));
            }
        }
    }
    let unknown: std::collections::HashSet<String> = match_pro_songs(playlists, songs).orders.into_iter().collect();
    for (list, item, order) in asked {
        if let CarriedItem::Song { title, arrangement, .. } = &mut playlists[list].items[item]
            && arrangement.is_none()
            && unknown.contains(title)
        {
            *arrangement = Some(order);
        }
    }
}

/// The bytes of a file in its folder of playlists: some of them only, once `until` says to stop.
fn list_file(folder: &Path, name: &str, until: &dyn Fn() -> bool) -> Result<Vec<u8>, NotRead> {
    const PIECE: u64 = 1024 * 1024;
    let system = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => NotRead::Missing,
        _ => NotRead::Reader(Reason::NotRead(e.to_string())),
    };
    let entries = std::fs::read_dir(folder.join(LISTS)).map_err(system)?;
    let entry = entries
        .take(MOST_LOOKED_AT)
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().eq_ignore_ascii_case(name))
        .ok_or(NotRead::Missing)?;
    // (A link, or a folder of that name, is none.)
    if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
        return Err(NotRead::Missing);
    }
    if find_songs::marks(&entry).cloud {
        return Err(NotRead::InCloud);
    }
    let mut file = std::fs::File::open(entry.path()).map_err(system)?;
    let mut bytes = Vec::new();
    while !until() && file.by_ref().take(PIECE).read_to_end(&mut bytes).map_err(system)? > 0 {
        if bytes.len() > LARGEST_PRO_FILE {
            return Err(NotRead::Reader(Reason::PlaylistsTooLarge));
        }
    }
    Ok(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use sp_model::pro_example::{document, field, media_action, number, titled_song_showing, uuid};

    fn item(name: &str, kind: u64, holds: &[u8]) -> Vec<u8> {
        [field(1, &uuid("item")), field(2, name.as_bytes()), field(kind, holds)].concat()
    }

    fn song(name: &str, place: &str) -> Vec<u8> {
        let url = field(4, &[number(1, 10), field(2, place.as_bytes())].concat());
        item(name, 4, &field(1, &url))
    }

    /// A file of one playlist, Sunday: a heading, Lantern Song, one that isn't there, a video, and
    /// Harbour Lights at another place, in an order it hasn't got.
    fn sunday() -> Vec<u8> {
        let elsewhere = field(1, &field(1, b"file:///Users/anna/Desktop/Harbour%20Lights.pro"));
        let items = [
            item("Worship", 3, &[]),
            song("Lantern Song", "Libraries/Main/Lantern Song.pro"),
            song("Gone Song", "Libraries/Main/Gone Song.pro"),
            item("Dawn", 5, &field(10, &media_action("file:///Users/anna/Movies/Dawn.mp4", "", Some(true)))),
            item("Harbour Lights", 4, &[elsewhere, field(5, b"Unheard")].concat()),
        ];
        let items: Vec<u8> = items.iter().flat_map(|item| field(1, item)).collect();
        let list = [field(1, &uuid("sunday")), field(2, b"Sunday"), number(3, 1), field(13, &items)].concat();
        let root = [field(1, &uuid("root")), number(3, 4), field(12, &field(1, &list))].concat();
        [field(1, b""), number(2, 1), field(3, &root)].concat()
    }

    /// A library of two songs in two folders, and that playlist.
    pub(crate) fn library(name: &str) -> Tree {
        let tree = Tree::new(name);
        tree.write("Church/Libraries/Main/Lantern Song.pro", &document());
        tree.write("Church/Libraries/Youth/Harbour Lights.pro", &titled_song_showing("Harbour Lights", &[]));
        tree.write("Church/Playlists/Library", &sunday());
        tree
    }

    /// Testing aid: `SP_WRITE_SAMPLE_LIBRARY=<folder>` writes a library of three folders of songs
    /// (one an old copy of another) and that playlist into its `Documents/Church`, to try the app
    /// with: `SOFTPRESENTER_FIND_SONGS_HOME=<folder>`.
    #[test]
    #[ignore = "writes a sample library to try the app with; needs SP_WRITE_SAMPLE_LIBRARY"]
    fn write_the_sample_library() {
        let Some(folder) = std::env::var_os("SP_WRITE_SAMPLE_LIBRARY") else { return };
        let church = PathBuf::from(folder).join("Documents/Church");
        assert!(!church.exists(), "{} is there already", church.display());
        let titled = |title: &str| titled_song_showing(title, &[]);
        let files = [
            ("Libraries/Main/Lantern Song.pro", document()),
            ("Libraries/Main/River Song.pro", titled("River Song")),
            ("Libraries/Main old copy/River Song.pro", titled("River Song")),
            ("Libraries/Main old copy/Winter Song.pro", titled("Winter Song")),
            ("Libraries/Youth/Harbour Lights.pro", titled("Harbour Lights")),
            ("Libraries/Youth/Morning Light.pro", titled("Morning Light")),
            ("Playlists/Library", sunday()),
        ];
        for (file, bytes) in files {
            let file = church.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
    }

    fn read(tree: &Tree) -> Vec<Carried> {
        let mut all = Vec::new();
        super::read_each(&tree.0.join("Church"), &|| false, &mut |carried| all.push(carried))
            .unwrap_or_else(|refused| panic!("{}", refused.said));
        all
    }

    fn keys(all: &[Carried]) -> Vec<&str> {
        fn key(carried: &Carried) -> Option<&str> {
            match carried {
                Carried::Song(song) => Some(&song.key),
                _ => None,
            }
        }
        all.iter().filter_map(key).collect()
    }

    #[test]
    fn songs_come_first_and_a_playlist_names_them_by_their_keys() {
        let tree = library("pro-library");
        let all = read(&tree);
        assert_eq!(keys(&all), ["Main/Lantern Song.pro", "Youth/Harbour Lights.pro"]);
        let [Carried::Song(_), Carried::Song(_), Carried::Playlist(list), ..] = all.as_slice() else {
            panic!("{all:?}")
        };
        let mut songs = Vec::new();
        for item in &list.items {
            if let CarriedItem::Song { key, arrangement, .. } = item {
                songs.push((key.as_str(), arrangement.as_deref()));
            }
        }
        let expected = [
            ("Main/Lantern Song.pro", None),
            ("Main/Gone Song.pro", None),
            ("Youth/Harbour Lights.pro", Some("Unheard")),
        ];
        assert_eq!(songs, expected, "an order it hasn't got is still said");
        assert_eq!((list.items.len(), list.by_name.len()), (5, 1));
        // Stopped, no more is handed over.
        let mut handed = 0;
        assert!(read_each(&tree.0.join("Church"), &|| true, &mut |_| handed += 1).is_ok());
        assert_eq!(handed, 0);
    }

    #[test]
    fn playlists_that_cant_be_read_are_said_and_the_songs_come_all_the_same() {
        let tree = library("pro-library-unread");
        let file = tree.0.join("Church/Playlists/Library");
        let check = |expected: NotRead| {
            let all = read(&tree);
            assert_eq!(keys(&all).len(), 2);
            let said = Said::PlaylistsUnread { file: "Playlists/Library".to_owned(), why: expected };
            assert_eq!(all.last(), Some(&Carried::Said(said)));
        };
        std::fs::write(&file, b"not a list of any kind").unwrap();
        check(NotRead::Reader(Reason::DocumentDamaged));
        std::fs::File::create(&file).unwrap().set_len(LARGEST_PRO_FILE as u64 + 1).unwrap();
        check(NotRead::Reader(Reason::PlaylistsTooLarge));
        std::fs::remove_file(&file).unwrap();
        check(NotRead::Missing);
    }

    #[test]
    fn what_is_no_song_document_is_counted_and_a_damaged_one_is_a_song_that_cant_come() {
        let tree = library("pro-library-others");
        tree.write("Church/Libraries/Main/Old.pro6", b"an older kind");
        tree.write("Church/Libraries/Torn.pro", b"no song document");
        let all = read(&tree);
        assert_eq!(keys(&all), ["/Torn.pro", "Main/Lantern Song.pro", "Youth/Harbour Lights.pro"]);
        let Carried::Song(torn) = &all[0] else { panic!("{:?}", all[0]) };
        assert_eq!((torn.title.as_str(), torn.song.as_ref().err()), ("Torn", Some(&NoWords::Damaged)));
        let left = LeftBehind { kind: LeftKind::Unknown, count: 1, names: vec!["Old.pro6".to_owned()] };
        assert!(all.contains(&Carried::Left(left)), "{all:?}");
    }

    #[test]
    fn a_folder_is_one_only_with_both_its_folders() {
        let tree = Tree::new("pro-library-told");
        tree.write("Anyone/Libraries/Main/Song.pro", &document());
        assert!(!is_one(&tree.0.join("Anyone")));
        std::fs::create_dir(tree.0.join("Anyone/Playlists")).unwrap();
        assert!(is_one(&tree.0.join("Anyone")));
    }
}
