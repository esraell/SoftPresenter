//! A song library kept in one SQLite database (`sp_model::read_verse_database` reads it), and the
//! data folder of the program it belongs to, OpenLP: telling them from any other file or folder, and
//! reading them. In the folder the songs are in `songs/songs.sqlite`; what else is there (Bibles,
//! pictures, looks) stays behind and is counted. Everything is opened for reading only.
//!
//! A database with changes not yet in it, or one that changes while it is read, is refused: what
//! is read then could be a mix of old and new.

use std::io::Read;
use std::path::{Path, PathBuf};

use sp_model::SongbookProblem;
use sp_model::carried::{Carried, LeftBehind, LeftKind};

use super::library::Own;
use super::library_folder::{add, child, entries, is_folder, is_kind, may_be_library, unknown};
use super::song_pair::{has_changes_waiting, read_at_one_moment};
use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};
use crate::find_songs::{Marks, marks, only_in_cloud};

/// The songs' file, and the folder it is in within the program's data folder.
const SONGS: &str = "songs.sqlite";
const SONGS_IN: &str = "songs";
/// The largest database of something else whose rows are counted.
const LARGEST: u64 = 256 * 1024 * 1024;

/// The databases of its lists of other things, each in a folder of its name: its table and column that
/// name them, and what they are. Slides of the person's own, pictures, videos and presentations.
const LISTS: [(&str, &str, &str, LeftKind); 4] = [
    ("custom", "custom_slide", "title", LeftKind::Unknown),
    ("images", "item", "name", LeftKind::Media),
    ("media", "item", "name", LeftKind::Media),
    ("presentations", "item", "name", LeftKind::Media),
];
/// Databases that are only said by their names: its messages, which songs were sung, its projectors.
const OTHERS: [&str; 3] = ["alerts", "songusage", "projector"];

/// True for a database that is such a library, and for the program's data folder, which has one in
/// its folder of songs. (Of any other folder with one the file is the library, whatever else is
/// there.) A damaged one is told by its name, so that its reader says what is wrong with it. It opens
/// the database, unless that is only in the cloud: then its name alone says whether it is one, and
/// nothing is opened.
pub fn is_one(path: &Path) -> bool {
    if is_folder(path) { whole(path).is_some() } else { is_songs(path) }
}

/// The same for a file that a person chose: any of that name that is no songbook of SoftProjector's, for
/// the reader to say why it can't be read.
pub(super) fn is_chosen(file: &Path) -> bool {
    is_songs(file) || (is_named(file) && must_be_file(file).is_ok() && !is_other_songbook(file))
}

/// The songs' file of a folder that is the program's data folder.
pub(super) fn whole(folder: &Path) -> Option<PathBuf> {
    songs_in(folder).filter(|songs| songs.parent() != Some(folder) && is_songs(songs))
}

/// The songs' file that lies in this folder itself.
pub(super) fn in_folder(folder: &Path) -> Option<PathBuf> {
    child(folder, SONGS, false).map(|songs| songs.path()).filter(|songs| is_songs(songs))
}

/// The files of the program's data folder that are read or said ([`beside`]). What a person put beside
/// them is found by itself.
pub fn own(folder: &Path) -> Own {
    let lists = LISTS.map(|(name, ..)| name).into_iter().chain(OTHERS).map(|name| list_file(folder, name));
    let bibles = within(folder, "bibles").into_iter().flat_map(|inside| entries(&inside)).filter(is_bible);
    Own::these(whole(folder).into_iter().chain(lists).chain(bibles.map(|bible| bible.path())).collect())
}

fn list_file(folder: &Path, name: &str) -> PathBuf {
    folder.join(name).join(name).with_extension("sqlite")
}

fn within(folder: &Path, name: &str) -> Option<PathBuf> {
    Some(folder.join(name)).filter(|inside| is_folder(inside))
}

/// A database in the folder of Bibles. (One there is a list of the books' names.)
fn is_bible(entry: &std::fs::DirEntry) -> bool {
    is_kind(entry, false) && has_extension(&entry.path(), "sqlite")
}

/// Whether a file has the name of the songs' own. The disk isn't looked at.
pub(crate) fn is_named(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.eq_ignore_ascii_case(SONGS))
}

fn is_songs(path: &Path) -> bool {
    if !has_extension(path, "sqlite") {
        return false;
    }
    if only_in_cloud(path) {
        return is_named(path);
    }
    is_library(path) || (is_named(path) && must_be_file(path).is_ok() && is_damaged(path))
}

/// Whether a file is no database, or one that can't be read: not one that is sound and has other
/// tables (a music player's, say), nor a songbook of SoftProjector's.
fn is_damaged(path: &Path) -> bool {
    match std::fs::File::open(path).map(sp_model::read_songbook_whole) {
        Err(_) | Ok(Err(SongbookProblem::Unreadable(_))) => true,
        Ok(Err(SongbookProblem::NotSongbook)) => !is_database(path),
        Ok(Ok(_) | Err(SongbookProblem::NoSongs)) => false,
    }
}

/// Whether SoftProjector's reader takes it.
fn is_other_songbook(path: &Path) -> bool {
    let read = std::fs::File::open(path).map(sp_model::read_songbook_whole);
    matches!(read, Ok(Ok(_) | Err(SongbookProblem::NoSongs)))
}

fn is_database(path: &Path) -> bool {
    let mut head = Vec::new();
    std::fs::File::open(path).is_ok_and(|file| file.take(16).read_to_end(&mut head).is_ok())
        && sp_model::sqlite_read::is_database(&head)
}

fn is_library(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
        && is_database(path)
        && std::fs::File::open(path).is_ok_and(sp_model::is_verse_database)
}

/// The songs' file in a folder; no link on the way to it.
fn songs_in(folder: &Path) -> Option<PathBuf> {
    if !may_be_library(folder) {
        return None;
    }
    let inside = child(folder, SONGS_IN, true).and_then(|songs| child(&songs.path(), SONGS, false));
    inside.or_else(|| child(folder, SONGS, false)).map(|songs| songs.path())
}

/// A file that is no link to one.
pub(super) fn is_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

/// An error for what is no file: opening a pipe would wait for ever.
pub(super) fn must_be_file(path: &Path) -> Result<(), Why> {
    let meta = std::fs::metadata(path).map_err(|error| Why::System(error.to_string()))?;
    if meta.is_file() { Ok(()) } else { Err(Why::NoSongs) }
}

/// Whether a file is only in the cloud, as its folder's list says: reading it would fetch it.
fn is_in_cloud(path: &Path) -> bool {
    in_cloud_by(path, &marks)
}

/// [`is_in_cloud`], with what the system says of each file from `marks`. For a link, the file it
/// leads to is asked about too.
pub(super) fn in_cloud_by(path: &Path, marks: &dyn Fn(&std::fs::DirEntry) -> Marks) -> bool {
    let listed_so = |path: &Path| {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return false };
        // (By its name in any case: the disk may have it in other letters.)
        let is_it = |entry: &std::fs::DirEntry| entry.file_name().eq_ignore_ascii_case(name);
        entries(folder).any(|entry| is_it(&entry) && marks(&entry).cloud)
    };
    listed_so(path) || std::fs::canonicalize(path).is_ok_and(|real| real != path && listed_so(&real))
}

/// Every song of the library, handed to `each` as it is read, then what stays behind, until
/// `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    read_marked(path, until, each, &marks, &|| {})
}

/// [`read_each`], with what the system says of the songs' file from `marks`. `between`: called when
/// it is read (tests change it there).
fn read_marked(
    path: &Path,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
    marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
    between: &dyn Fn(),
) -> Result<(), Refused> {
    let refused = |why: Why| Refused { said: unreadable(&file_name(path), &why.words()), why };
    let (songs, is_whole) = if is_folder(path) {
        let songs = songs_in(path).ok_or_else(|| refused(Why::NoSongs))?;
        let is_whole = songs.parent() != Some(path);
        (songs, is_whole)
    } else {
        (path.to_owned(), false)
    };
    must_be_file(&songs).map_err(refused)?;
    if in_cloud_by(&songs, marks) {
        return Err(refused(Why::InCloud));
    }
    let waiting = || has_changes_waiting(&songs);
    let Some(files) = read_at_one_moment(&[&songs], &waiting, until, between).map_err(refused)? else {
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
    for (name, table, column, kind) in LISTS {
        if until() {
            return left;
        }
        let file = within(folder, name).map(|_| list_file(folder, name)).filter(|file| is_file(file));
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
    for file in OTHERS.map(|name| list_file(folder, name)) {
        if is_file(&file) {
            add(&mut left, unknown(&file));
        }
    }
    for entry in within(folder, "bibles").iter().flat_map(|inside| entries(inside)) {
        if until() {
            return left;
        }
        let path = entry.path();
        // (One file there is a list of the books' names, no Bible.)
        let is_list = file_name(&path) == "alternative_book_names.sqlite";
        if is_bible(&entry) && !is_list {
            add(&mut left, named(LeftKind::Bibles, title_from_name(&path)));
        }
    }
    for entry in within(folder, "themes").iter().flat_map(|inside| entries(inside)) {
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
    use sp_model::verse_database_example::{library, lyrics, small, song, text};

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
        // The songs' own folder, and their file, have only the songs. The file is the library then.
        assert!(is_one(&songs) && !is_one(&folder.join("songs")));
        for path in [folder.join("songs"), songs] {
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
        #[cfg(unix)]
        {
            let link = tree.0.join("link.sqlite");
            std::os::unix::fs::symlink(&away, &link).unwrap();
            assert!(in_cloud_by(&link, &marks), "it is asked of what a link leads to");
        }
    }

    #[test]
    fn songs_only_in_the_cloud_are_refused_and_not_opened() {
        let tree = Tree::new("verse-library-away");
        let songs = tree.write("Data/songs/songs.sqlite", &small());
        let cloud = |entry: &std::fs::DirEntry| Marks { hidden: false, cloud: entry.file_name() == SONGS };
        for path in [songs, tree.0.join("Data")] {
            let refused = read_marked(&path, &|| false, &mut |_| panic!("nothing is read"), &cloud, &|| {});
            assert_eq!(refused.unwrap_err().why, Why::InCloud, "{path:?}");
        }
    }

    #[test]
    fn a_library_that_changes_while_it_is_read_is_read_again_and_then_given_up() {
        let tree = Tree::new("verse-library-changing");
        let songs = tree.write("songs.sqlite", &small());
        let tide = |id| song(id, &[("title", text("Tide")), ("lyrics", lyrics(&[("v", "1", "", "Boats")]))]);
        let newer = library((1..=60).map(tide).collect(), Vec::new());
        assert_ne!(newer.len(), small().len(), "a change that can be seen, however coarse the clock");
        let changed = std::cell::Cell::new(false);
        let once = || {
            if !changed.replace(true) {
                std::fs::write(&songs, &newer).unwrap();
            }
        };
        let mut all = Vec::new();
        read_marked(&songs, &|| false, &mut |thing| all.push(thing), &marks, &once).unwrap();
        assert_eq!(titles(&all), ["Tide"; 60], "as it is now");
        let always = || {
            let mut bytes = std::fs::read(&songs).unwrap();
            bytes.extend([0; 4096]);
            std::fs::write(&songs, bytes).unwrap();
        };
        let given = read_marked(&songs, &|| false, &mut |_| panic!("a mix of two"), &marks, &always);
        assert_eq!(given.unwrap_err().why, Why::OpenElsewhere);
        // Its program opens it meanwhile.
        let opens = || {
            tree.write("songs.sqlite-wal", b"changes");
        };
        let given = read_marked(&songs, &|| false, &mut |_| panic!("a mix of two"), &marks, &opens);
        assert_eq!(given.unwrap_err().why, Why::OpenElsewhere);
    }

    #[test]
    fn a_library_chosen_by_a_link_is_open_when_the_real_one_is() {
        let tree = Tree::new("verse-library-by-link");
        let songs = tree.write("Real/songs.sqlite", &small());
        // A link to the folder: on Windows a junction, which any user can make. (The command reads no
        // path that begins with `\\?\`.)
        let folder = tree.0.join("Folder");
        #[cfg(unix)]
        std::os::unix::fs::symlink(tree.0.join("Real"), &folder).unwrap();
        #[cfg(windows)]
        {
            let plain = |path: &Path| path.to_string_lossy().trim_start_matches(r"\\?\").to_owned();
            let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe");
            let (link, real) = (plain(&folder), plain(&tree.0.join("Real")));
            let made = std::process::Command::new(shell).args(["/C", "mklink", "/J", &link, &real]).output();
            assert!(made.as_ref().is_ok_and(|made| made.status.success()), "{made:?}");
        }
        let mut chosen = vec![folder.join("songs.sqlite")];
        // A link to the file, which only some users of Windows can make.
        let link = tree.0.join("Link.sqlite");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&songs, &link);
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&songs, &link);
        assert!(cfg!(windows) || made.is_ok(), "{made:?}");
        chosen.extend(made.is_ok().then_some(link));
        for path in &chosen {
            assert_eq!(read(path).unwrap().len(), 3, "a link a person chose is read: {path:?}");
        }
        tree.write("Real/songs.sqlite-wal", b"changes");
        for path in &chosen {
            assert_eq!(read(path).unwrap_err().why, Why::OpenElsewhere, "{path:?}");
        }
    }

    #[test]
    fn what_is_no_file_is_not_opened() {
        // (A device that never ends, as a pipe nobody writes to never begins.)
        #[cfg(unix)]
        assert_eq!(read(Path::new("/dev/zero")).unwrap_err().why, Why::NoSongs);
        let tree = Tree::new("verse-library-none");
        assert_eq!(read(&tree.0).unwrap_err().why, Why::NoSongs);
        assert!(matches!(read(&tree.0.join("gone.sqlite")).unwrap_err().why, Why::System(_)));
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
