//! A song pack of Quelea (`.qsp`, a zip with a file for each song; `sp_model::read_song_pack` reads
//! it): telling one from any other file, and reading it, for reading only.
//!
//! The program's own database isn't read. It is told by its names, so that a person who chooses it
//! hears what to do: save the songs as a pack there, and choose that.

use std::io::Read;
use std::path::Path;

use sp_model::bounded_zip::ZipRefusal;
use sp_model::carried::Carried;

use super::library::Own;
use super::library_folder::is_folder;
use super::song_pair::read_at_one_moment;
use super::verse_library::{in_cloud_by, is_file, must_be_file};
use super::{Refused, Why, file_name, has_extension, openlyrics, unreadable};
use crate::find_songs::{Marks, marks, only_in_cloud};

/// The name of the database's files, and what they end in.
const DATABASE: &str = "database_new";
const ITS_FILES: [&str; 5] = ["script", "log", "lobs", "data", "properties"];

/// The database's files in its folder: a pack saved beside them is found by itself.
pub(super) fn own(folder: &Path) -> Own {
    Own::these(ITS_FILES.iter().map(|ending| folder.join(format!("{DATABASE}.{ending}"))).collect())
}

/// True for a song pack, and for the program's own database, which [`read_each`] refuses with what to
/// do. It opens the file that may be a pack, unless it is only in the cloud. The database is told by
/// its names, and nothing in it is opened.
pub fn is_one(path: &Path) -> bool {
    is_pack(path) || is_database(path)
}

fn is_pack(path: &Path) -> bool {
    let mut head = Vec::new();
    has_extension(path, super::SONG_PACK_ENDING)
        && must_be_file(path).is_ok()
        && !only_in_cloud(path)
        && std::fs::File::open(path).is_ok_and(|file| file.take(4).read_to_end(&mut head).is_ok())
        && sp_model::bounded_zip::is_zip(&head)
}

/// True for the name of a pack, or of one of the database's files. The disk isn't looked at.
pub fn is_named(path: &Path) -> bool {
    has_extension(path, super::SONG_PACK_ENDING) || is_database_file(path)
}

fn is_database_file(path: &Path) -> bool {
    path.file_stem().is_some_and(|name| name.eq_ignore_ascii_case(DATABASE))
        && ITS_FILES.iter().any(|ending| has_extension(path, ending))
}

/// One of the database's files, or the folder they are in. (Not the folder that one is in: there may
/// be a pack beside it.)
fn is_database(path: &Path) -> bool {
    if is_folder(path) {
        return is_file(&path.join(format!("{DATABASE}.script")));
    }
    is_database_file(path) && is_file(path)
}

/// Every song of the pack, handed to `each` as it is read, then what stays behind, until `until`
/// says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    read_pack(path, until, each, &marks, &|| {})
        .map_err(|why| Refused { said: unreadable(&file_name(path), &why.words()), why })
}

/// [`read_each`], with what the system says of the file from `marks`. `between`: called when it is
/// read (tests change it there).
fn read_pack(
    path: &Path,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
    marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
    between: &dyn Fn(),
) -> Result<(), Why> {
    if is_database(path) {
        return Err(Why::NotSongPack);
    }
    must_be_file(path)?;
    if in_cloud_by(path, marks) {
        return Err(Why::InCloud);
    }
    let Some(files) = read_at_one_moment(&[path], &|| false, until, between)? else { return Ok(()) };
    let pack = files.into_iter().next().unwrap_or_default();
    sp_model::read_song_pack(&pack, &openlyrics::part_name, until, each).map_err(|refusal| match refusal {
        ZipRefusal::TooMany | ZipRefusal::UnpacksTooMuch => Why::ZipTooMuch,
        ZipRefusal::Damaged | ZipRefusal::Overlap => Why::ZipDamaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};
    use sp_model::song_pack_example::{pack, small, song};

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

    #[test]
    fn a_pack_gives_its_songs_and_is_told_by_its_ending_and_what_it_is() {
        let tree = Tree::new("section-library");
        let path = tree.write("Songs.qsp", &small());
        assert!(is_one(&path));
        assert_eq!(titles(&read(&path).unwrap()), ["Harbour", "Lantern", "Meadow"]);
        assert_eq!(std::fs::read(&path).unwrap(), small());
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone.qsp")));
        assert!(!is_one(&tree.write("notes.qsp", b"Buy lamps")) && !is_one(&tree.write("run.script", b"echo hello\n")));
        assert!(!is_one(&tree.write("Songs.zip", &small())));
    }

    #[test]
    fn the_programs_own_database_is_refused_with_what_to_do() {
        let tree = Tree::new("section-library-database");
        tree.write("Home/Songs.qsp", &small());
        let script = tree.write("Home/database_new/database_new.script", b"CREATE SCHEMA PUBLIC\n");
        let log = tree.write("Home/database_new/database_new.log", b"");
        for path in [&script, &log, &tree.0.join("Home/database_new")] {
            assert!(is_one(path), "{path:?}");
            let refused = read(path).unwrap_err();
            assert_eq!(refused.why, Why::NotSongPack);
            assert!(refused.said.contains("as a song pack (.qsp), then choose that file"), "{refused:?}");
        }
        assert!(!is_one(&tree.0.join("Home")), "a pack beside the database is still found");
    }

    #[test]
    fn a_pack_cut_short_is_refused_with_its_name() {
        let tree = Tree::new("section-library-cut");
        let refused = read(&tree.write("Cut.qsp", &small()[..small().len() / 2])).unwrap_err();
        assert_eq!((refused.why, refused.said.starts_with("Cut.qsp could not be read (")), (Why::ZipDamaged, true));
    }

    #[test]
    fn what_is_no_file_and_what_is_only_in_the_cloud_is_not_opened() {
        let tree = Tree::new("section-library-cloud");
        std::fs::create_dir_all(tree.0.join("Folder.qsp")).unwrap();
        assert_eq!(read(&tree.0.join("Folder.qsp")).unwrap_err().why, Why::NoSongs);
        // (A device that never ends, as a pipe nobody writes to never begins.)
        #[cfg(unix)]
        assert_eq!(read(Path::new("/dev/zero")).unwrap_err().why, Why::NoSongs);
        let away = tree.write("Songs.qsp", &small());
        let cloud = |entry: &std::fs::DirEntry| Marks { hidden: false, cloud: entry.file_name() == "Songs.qsp" };
        let refused = read_pack(&away, &|| false, &mut |_| panic!("nothing is read"), &cloud, &|| {});
        assert_eq!(refused.unwrap_err(), Why::InCloud);
    }

    #[test]
    fn a_pack_that_changes_while_it_is_read_is_read_again_and_then_given_up() {
        let tree = Tree::new("section-library-changing");
        let path = tree.write("Songs.qsp", &small());
        let tide = song("Tide", "", &[("Verse 1", "Boats")], "");
        let newer = pack(&[("Tide.xml", tide.as_bytes())]);
        let mut all = Vec::new();
        let changed = std::cell::Cell::new(false);
        let between = || {
            if !changed.replace(true) {
                std::fs::write(&path, &newer).unwrap();
            }
        };
        read_pack(&path, &|| false, &mut |thing| all.push(thing), &marks, &between).unwrap();
        assert_eq!(titles(&all), ["Tide"], "as it is now");
        let longer = || {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes.push(0);
            std::fs::write(&path, bytes).unwrap();
        };
        let given = read_pack(&path, &|| false, &mut |_| panic!("half a pack"), &marks, &longer);
        assert_eq!(given.unwrap_err(), Why::OpenElsewhere);
    }

    #[test]
    fn a_stop_ends_it() {
        let tree = Tree::new("section-library-stop");
        let path = tree.write("Songs.qsp", &small());
        let given = std::cell::Cell::new(0);
        read_each(&path, &|| given.get() == 2, &mut |_| given.set(given.get() + 1)).unwrap();
        assert_eq!(given.get(), 2);
    }
}
