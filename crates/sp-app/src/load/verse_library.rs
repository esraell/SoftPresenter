//! A song library kept in one SQLite database (`sp_model::read_verse_database` reads it), and the
//! data folder of the program it belongs to, OpenLP: telling them from any other file or folder, and
//! reading them. In the folder the songs are in `songs/songs.sqlite`; what else is there (Bibles,
//! pictures, looks) stays behind and is counted. Everything is opened for reading only.
//!
//! A database with changes not yet in it, or one that changes while it is read, is refused: what
//! is read then could be a mix of old and new.

use std::io::Read;
use std::path::{Path, PathBuf};

use sp_model::carried::{Carried, LeftBehind, LeftKind};

use super::library_folder::{add, entries, is_folder, is_kind, may_be_library, unknown};
use super::song_pair::{has_changes_waiting, read_at_one_moment};
use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};
use crate::find_songs::{Marks, marks};

/// The songs' file, and the folder it is in within the program's data folder.
const SONGS: &str = "songs.sqlite";
const SONGS_IN: &str = "songs";
/// The largest database of something else whose rows are counted.
const LARGEST: u64 = 256 * 1024 * 1024;

/// True for a database that is such a library, and for a folder with one: the program's data
/// folder, or the one of its songs. It opens the file: it is asked of one that isn't only in the
/// cloud. The program's data folder whose songs are is taken by its names, and nothing in it is
/// opened; a folder with nothing but such a file's name in it isn't.
pub fn is_one(path: &Path) -> bool {
    if is_folder(path) {
        let Some(songs) = songs_in(path) else { return false };
        return if is_in_cloud(&songs) { songs.parent() != Some(path) } else { is_library(&songs) };
    }
    is_library(path)
}

fn is_library(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
        && std::fs::File::open(path).is_ok_and(|file| file.take(16).read_to_end(&mut head).is_ok())
        && sp_model::sqlite_read::is_database(&head)
        && std::fs::File::open(path).is_ok_and(sp_model::is_verse_database)
}

/// The songs' file in a folder; no link on the way to it.
fn songs_in(folder: &Path) -> Option<PathBuf> {
    if !may_be_library(folder) {
        return None;
    }
    let inside = folder.join(SONGS_IN);
    let within = is_folder(&inside).then(|| inside.join(SONGS));
    within.into_iter().chain([folder.join(SONGS)]).find(|file| is_file(file))
}

/// A file that is no link to one.
pub(super) fn is_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

/// Whether a file is only in the cloud, as its folder's list says: reading it would fetch it.
pub(super) fn is_in_cloud(path: &Path) -> bool {
    in_cloud_by(path, &marks)
}

/// [`is_in_cloud`], with what the system says of each file from `marks`.
fn in_cloud_by(path: &Path, marks: &dyn Fn(&std::fs::DirEntry) -> Marks) -> bool {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return false };
    // (By its name in any case: the disk may have it in other letters.)
    let is_it = |entry: &std::fs::DirEntry| entry.file_name().eq_ignore_ascii_case(name);
    entries(folder).any(|entry| is_it(&entry) && marks(&entry).cloud)
}

/// Every song of the library, handed to `each` as it is read, then what stays behind, until
/// `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let refused = |why: Why| Refused { said: unreadable(&file_name(path), &why.words()), why };
    let (songs, is_whole) = if is_folder(path) {
        let songs = songs_in(path).ok_or_else(|| refused(Why::NoSongs))?;
        let is_whole = songs.parent() != Some(path);
        (songs, is_whole)
    } else {
        (path.to_owned(), false)
    };
    if is_in_cloud(&songs) {
        return Err(refused(Why::InCloud));
    }
    let waiting = || has_changes_waiting(&songs);
    let Some(files) = read_at_one_moment(&[&songs], &waiting, until, &|| {}).map_err(refused)? else {
        return Ok(());
    };
    let bytes = files.into_iter().next().unwrap_or_default();
    sp_model::read_verse_database(&bytes, &openlyrics::part_name, until, each)
        .map_err(|reason| refused(Why::Reader(reason)))?;
    drop(bytes);
    if is_whole {
        for kind in beside(path, until) {
            if until() {
                return Ok(());
            }
            each(Carried::Left(kind));
        }
    }
    Ok(())
}

/// What the program's data folder has beside the songs.
fn beside(folder: &Path, until: &dyn Fn() -> bool) -> Vec<LeftBehind> {
    let mut left = Vec::new();
    let named = |kind, name: String| LeftBehind { kind, count: 1, names: vec![name] };
    let within = |name: &str| Some(folder.join(name)).filter(|inside| is_folder(inside));
    // Slides of the person's own, and the lists of pictures, videos and presentations.
    for (name, table, column, kind) in [
        ("custom", "custom_slide", "title", LeftKind::Unknown),
        ("images", "item", "name", LeftKind::Media),
        ("media", "item", "name", LeftKind::Media),
        ("presentations", "item", "name", LeftKind::Media),
    ] {
        if until() {
            return left;
        }
        let file = within(name).map(|inside| inside.join(format!("{name}.sqlite"))).filter(|file| is_file(file));
        let Some(file) = file else { continue };
        let small = std::fs::metadata(&file).is_ok_and(|meta| meta.len() <= LARGEST);
        let source = if small && !is_in_cloud(&file) { std::fs::File::open(&file).ok() } else { None };
        let rows = source.and_then(|source| sp_model::rows_left_behind(source, table, column, kind).ok());
        match rows {
            Some(rows) => rows.into_iter().for_each(|rows| add(&mut left, rows)),
            // It can't be looked into: the file itself is said.
            None => add(&mut left, unknown(&file)),
        }
    }
    for entry in within("bibles").iter().flat_map(|inside| entries(inside)) {
        if until() {
            return left;
        }
        let path = entry.path();
        // (One file there is a list of the books' names, no Bible.)
        let is_list = file_name(&path) == "alternative_book_names.sqlite";
        if is_kind(&entry, false) && has_extension(&path, "sqlite") && !is_list {
            add(&mut left, named(LeftKind::Bibles, title_from_name(&path)));
        }
    }
    for entry in within("themes").iter().flat_map(|inside| entries(inside)) {
        if until() {
            return left;
        }
        // (Its small pictures of them are in a folder of their own.)
        if is_kind(&entry, true) && entry.file_name() != "thumbnails" {
            add(&mut left, named(LeftKind::Looks, file_name(&entry.path())));
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};
    use sp_model::sqlite_read::Value;
    use sp_model::sqlite_read::make::{Table, database};
    use sp_model::verse_database_example::small;

    fn read(path: &Path) -> Result<Vec<Carried>, Refused> {
        let mut all = Vec::new();
        with_language(Language::English, || read_each(path, &|| false, &mut |thing| all.push(thing)))?;
        Ok(all)
    }

    fn titles(all: &[Carried]) -> Vec<&str> {
        all.iter()
            .filter_map(|thing| match thing {
                Carried::Song(song) => Some(song.title.as_str()),
                _ => None,
            })
            .collect()
    }

    fn list(table: &str, column: &str, names: &[&str]) -> Vec<u8> {
        let sql = format!("CREATE TABLE {table} (id INTEGER PRIMARY KEY, {column} TEXT)");
        let rows = names.iter().enumerate();
        let rows = rows.map(|(at, name)| (at as i64 + 1, vec![Value::Null, Value::Text((*name).to_owned())]));
        database(&[Table { name: table, sql: &sql, rows: rows.collect() }])
    }

    #[test]
    fn a_data_folder_gives_its_songs_and_says_what_else_it_has() {
        let tree = Tree::new("verse-library");
        let songs = tree.write("Data/songs/songs.sqlite", &small());
        tree.write("Data/custom/custom.sqlite", &list("custom_slide", "title", &["Welcome", "Coffee"]));
        tree.write("Data/images/images.sqlite", &list("item", "name", &["bay.jpg"]));
        tree.write("Data/media/media.sqlite", b"not a database");
        tree.write("Data/presentations/presentations.sqlite", &list("item", "name", &[]));
        tree.write("Data/bibles/Old Bible.sqlite", b"");
        tree.write("Data/bibles/alternative_book_names.sqlite", b"");
        tree.write("Data/themes/Blue/Blue.json", b"{}");
        tree.write("Data/themes/thumbnails/Blue.png", b"");
        let folder = tree.0.join("Data");
        assert!(is_one(&folder));
        let all = read(&folder).unwrap();
        assert_eq!(titles(&all), ["Harbour", "Lantern", "Meadow"]);
        let left = |kind, count, names: &[&str]| {
            Carried::Left(LeftBehind { kind, count, names: names.iter().map(|name| (*name).to_owned()).collect() })
        };
        assert_eq!(
            all[3..],
            [
                left(LeftKind::Unknown, 3, &["Welcome", "Coffee", "media.sqlite"]),
                left(LeftKind::Media, 1, &["bay.jpg"]),
                left(LeftKind::Bibles, 1, &["Old Bible"]),
                left(LeftKind::Looks, 1, &["Blue"]),
            ]
        );
        // The songs' own folder, and their file, have only the songs.
        for path in [folder.join("songs"), songs] {
            assert!(is_one(&path));
            assert_eq!(read(&path).unwrap().len(), 3, "{path:?}");
        }
        assert!(!is_one(&tree.0) && !is_one(&folder.join("custom")));
        assert!(!is_one(&folder.join("custom/custom.sqlite")) && !is_one(&tree.0.join("gone")));
        assert!(!is_one(&tree.write("songbook.sqlite", sp_model::songbook_examples::DATABASE)));
    }

    #[test]
    fn a_library_open_in_its_program_is_never_read_in_part() {
        let tree = Tree::new("verse-library-open");
        let songs = tree.write("songs.sqlite", &small());
        tree.write("songs.sqlite-wal", b"changes");
        let refused = read(&songs).unwrap_err();
        assert_eq!(refused.why, Why::OpenElsewhere);
        assert!(refused.said.starts_with("songs.sqlite could not be read (it is open in the program"), "{refused:?}");
        let cut = tree.write("cut.sqlite", &small()[..9000]);
        assert!(matches!(read(&cut).unwrap_err().why, Why::Reader(_)));
    }

    #[test]
    fn a_file_only_in_the_cloud_is_told_by_its_folders_list() {
        let tree = Tree::new("verse-library-cloud");
        let away = tree.write("Songs.sqlite", b"");
        let here = tree.write("other.sqlite", b"");
        let marks = |entry: &std::fs::DirEntry| Marks { hidden: false, cloud: entry.file_name() == "Songs.sqlite" };
        assert!(in_cloud_by(&away, &marks) && in_cloud_by(&tree.0.join(SONGS), &marks), "in other letters too");
        assert!(!in_cloud_by(&here, &marks) && !in_cloud_by(&tree.0.join("gone.sqlite"), &marks));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_not_followed() {
        let tree = Tree::new("verse-library-link");
        tree.write("Elsewhere/songs.sqlite", &small());
        std::fs::create_dir_all(tree.0.join("Data")).unwrap();
        std::os::unix::fs::symlink(tree.0.join("Elsewhere"), tree.0.join("Data/songs")).unwrap();
        std::os::unix::fs::symlink(tree.0.join("Elsewhere/songs.sqlite"), tree.0.join("Data/songs.sqlite")).unwrap();
        assert!(!is_one(&tree.0.join("Data")));
        assert_eq!(read(&tree.0.join("Data")).unwrap_err().why, Why::NoSongs);
    }

    #[test]
    fn a_stop_ends_it() {
        let tree = Tree::new("verse-library-stop");
        tree.write("Data/songs/songs.sqlite", &small());
        tree.write("Data/themes/Blue/Blue.json", b"{}");
        let given = std::cell::Cell::new(0);
        read_each(&tree.0.join("Data"), &|| given.get() == 2, &mut |_| given.set(given.get() + 1)).unwrap();
        assert_eq!(given.get(), 2);
        read_each(&tree.0.join("Data"), &|| true, &mut |_| panic!("nothing is read")).unwrap();
    }
}
