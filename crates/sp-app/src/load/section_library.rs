//! A library of songs kept as sections, of Quelea: a song pack (`.qsp`, a zip with a file for each
//! song, `sp_model::read_song_pack`), or the program's own database
//! (`sp_model::read_section_script`), a `.script` of every row with a `.log` of what was changed
//! since beside it. Telling them from any other file or folder, and reading them, for reading only.
//!
//! The database's two files are read as they are at one moment. The program doesn't say in them
//! whether it is open: only when they keep changing is the library refused. Words in other
//! languages are in a third file, which doesn't say whose they are: they are counted, and a song
//! pack has them with their songs.

use std::io::Read;
use std::path::{Path, PathBuf};

use sp_model::bounded_zip::ZipRefusal;
use sp_model::carried::Carried;

use super::library_folder::{is_folder, may_be_library};
use super::marked_song::read_whole;
use super::song_pair::read_at_one_moment;
use super::verse_library::{is_file, is_in_cloud};
use super::{Refused, Why, file_name, has_extension, openlyrics, unreadable};

/// The database's folder in the person's own, and its files' name.
const DATABASE: &str = "database_new";
/// How much of a script is read to tell what it is: the tables are made at its beginning.
const FIRST_READ: u64 = 1024 * 1024;
const LARGEST_PACK: u64 = 256 * 1024 * 1024;

/// True for a song pack, for the database's script, and for the folder of the database. It opens the
/// file: it is asked of one that isn't only in the cloud. A folder whose script is is taken by its
/// names, and nothing in it is opened.
pub fn is_one(path: &Path) -> bool {
    if is_folder(path) {
        return script_in(path).is_some_and(|script| is_in_cloud(&script) || is_script(&script));
    }
    is_pack(path) || is_script(path)
}

fn is_pack(path: &Path) -> bool {
    has_extension(path, "qsp") && bytes_at_start(path, 4).is_some_and(|head| sp_model::bounded_zip::is_zip(&head))
}

fn is_script(path: &Path) -> bool {
    has_extension(path, "script")
        && bytes_at_start(path, FIRST_READ).is_some_and(|head| sp_model::begins_as_section_script(&head))
}

fn bytes_at_start(path: &Path, length: u64) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    std::fs::File::open(path).ok()?.take(length).read_to_end(&mut head).ok()?;
    Some(head)
}

/// The script in the database's folder, or in the folder that one is in; no link on the way.
fn script_in(folder: &Path) -> Option<PathBuf> {
    if !may_be_library(folder) {
        return None;
    }
    let inside = folder.join(DATABASE);
    let folder = if is_folder(&inside) { inside } else { folder.to_owned() };
    Some(folder.join(format!("{DATABASE}.script"))).filter(|script| is_file(script))
}

/// Every song of the library, handed to `each` as it is read, then what stays behind, until
/// `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let read = if is_folder(path) {
        script_in(path).ok_or(Why::NoSongs).and_then(|script| read_database(&script, until, each))
    } else if has_extension(path, "script") {
        read_database(path, until, each)
    } else {
        read_pack(path, until, each)
    };
    read.map_err(|why| Refused { said: unreadable(&file_name(path), &why.words()), why })
}

fn read_pack(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Why> {
    let Some(pack) = read_whole(path, LARGEST_PACK, until)? else { return Ok(()) };
    sp_model::read_song_pack(&pack, &openlyrics::part_name, until, each).map_err(|refusal| match refusal {
        ZipRefusal::TooMany | ZipRefusal::UnpacksTooMuch => Why::ZipTooMuch,
        ZipRefusal::Damaged | ZipRefusal::Overlap => Why::ZipDamaged,
    })
}

fn read_database(script: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Why> {
    // Beside it, by its name.
    let (log, large) = (script.with_extension("log"), script.with_extension("lobs"));
    let has_log = is_file(&log);
    if !has_log && std::fs::symlink_metadata(&log).is_ok() {
        // A link, which could lead out of the folder: without what was changed since, the songs
        // aren't those the program has.
        return Err(Why::Reader(sp_model::Reason::OlderDamaged));
    }
    if is_in_cloud(script) || (has_log && is_in_cloud(&log)) {
        return Err(Why::InCloud);
    }
    let files: Vec<&Path> = if has_log { vec![script, &log] } else { vec![script] };
    // (A log that comes or goes is a change as well.)
    let waiting = || is_file(&log) != has_log;
    let Some(read) = read_at_one_moment(&files, &waiting, until, &|| {})? else { return Ok(()) };
    let mut read = read.into_iter();
    let (rows, changes) = (read.next().unwrap_or_default(), read.next().unwrap_or_default());
    // (Without that file, each song that names such words is counted.)
    let large = Some(large).filter(|large| is_file(large) && !is_in_cloud(large));
    let translated = large
        .and_then(|large| std::fs::File::open(large).ok())
        .and_then(|large| sp_model::count_translated(large, until).ok());
    sp_model::read_section_script(&rows, &changes, translated, &openlyrics::part_name, until, each).map_err(Why::Reader)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};
    use sp_model::Reason;
    use sp_model::carried::{LeftBehind, LeftKind};
    use sp_model::section_script_example::{map, row, script, small};
    use sp_model::song_pack_example;

    fn read(path: &Path) -> Result<Vec<Carried>, Refused> {
        let mut all = Vec::new();
        with_language(Language::English, || read_each(path, &|| false, &mut |thing| all.push(thing)))?;
        Ok(all)
    }

    /// The songs' titles, each with its groups' names.
    fn songs(all: &[Carried]) -> Vec<(&str, Vec<&str>)> {
        all.iter()
            .filter_map(|thing| match thing {
                Carried::Song(song) => {
                    let groups = song.song.as_ref().unwrap().groups.iter().map(|group| group.name.as_str());
                    Some((song.title.as_str(), groups.collect()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_pack_and_a_database_give_the_same_songs() {
        let tree = Tree::new("section-library");
        let pack = tree.write("Songs.qsp", &song_pack_example::small());
        let script = tree.write("Home/database_new/database_new.script", small().as_bytes());
        let folder = tree.0.join("Home/database_new");
        let expected = ["Harbour", "Lantern", "Meadow"].map(|title| (title, vec!["Verse 1"]));
        for path in [&pack, &script, &folder, &tree.0.join("Home")] {
            assert!(is_one(path), "{path:?}");
            assert_eq!(songs(&read(path).unwrap()), expected, "{path:?}");
        }
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone.qsp")));
        assert!(!is_one(&tree.write("notes.qsp", b"Buy lamps")) && !is_one(&tree.write("run.script", b"echo hello\n")));
        assert!(!is_one(&tree.write("Songs.zip", &song_pack_example::small())));
    }

    #[test]
    fn a_database_is_read_with_what_was_changed_since_and_with_the_words_it_keeps_apart() {
        let tree = Tree::new("section-library-log");
        let translated = row(3, "Tide", "Boats").replace("'Tide',NULL", "'Tide',1");
        let path = tree.write("database_new.script", script(&[row(1, "Harbour", "Boats"), translated]).as_bytes());
        tree.write("database_new.log", b"/*C2*/DELETE FROM SONGS WHERE ID=1\r\nCOMMIT\r\n");
        let all = read(&path).unwrap();
        assert_eq!(songs(&all), [("Tide", vec![""])]);
        assert_eq!(all[1..], [Carried::Left(LeftBehind { kind: LeftKind::Languages, count: 1, names: Vec::new() })]);
        // The file with those words says that this song has none.
        tree.write("database_new.lobs", &map(0));
        assert_eq!(read(&path).unwrap().len(), 1);
        tree.write("database_new.log", b"/*C2*/UPDATE SONGS SET TITLE='a'\r\n");
        assert_eq!(read(&path).unwrap_err().why, Why::Reader(Reason::UnclearTable));
    }

    #[test]
    fn a_pack_cut_short_is_refused_with_its_name() {
        let tree = Tree::new("section-library-cut");
        let pack = song_pack_example::small();
        let refused = read(&tree.write("Cut.qsp", &pack[..pack.len() / 2])).unwrap_err();
        assert_eq!((refused.why, refused.said.starts_with("Cut.qsp could not be read (")), (Why::ZipDamaged, true));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_folder_is_not_followed() {
        let tree = Tree::new("section-library-link");
        tree.write("Elsewhere/database_new.script", small().as_bytes());
        tree.write("Elsewhere/changes", b"");
        std::fs::create_dir_all(tree.0.join("Home")).unwrap();
        std::os::unix::fs::symlink(tree.0.join("Elsewhere"), tree.0.join("Home/database_new")).unwrap();
        assert!(!is_one(&tree.0.join("Home")));
        let own = tree.write("Own/database_new.script", small().as_bytes());
        std::os::unix::fs::symlink(tree.0.join("Elsewhere/changes"), tree.0.join("Own/database_new.log")).unwrap();
        assert_eq!(read(&own).unwrap_err().why, Why::Reader(Reason::OlderDamaged));
    }

    #[test]
    fn a_stop_ends_it() {
        let tree = Tree::new("section-library-stop");
        let script = tree.write("database_new.script", small().as_bytes());
        for path in [script, tree.write("Songs.qsp", &song_pack_example::small())] {
            let given = std::cell::Cell::new(0);
            read_each(&path, &|| given.get() == 2, &mut |_| given.set(given.get() + 1)).unwrap();
            assert_eq!(given.get(), 2);
        }
    }
}
