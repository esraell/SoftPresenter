//! The readers of other programs' whole libraries: one list, so a search finds every kind the same
//! way and an import reads each the same way. A library is a file, or a folder.

use std::path::{Path, PathBuf};

use sp_model::carried::Carried;

use super::{Refused, Why, file_name, marked_library, pro_library, section_library, song_pair, verse_library};
use crate::i18n::tf;

pub(super) type ReadEach = fn(&Path, &dyn Fn() -> bool, &mut dyn FnMut(Carried)) -> Result<(), Refused>;

/// One kind of library.
struct Reader {
    /// It is a folder, not a file.
    folder: bool,
    /// Tells it, by names where they are enough. One that has to look into a file opens none that is
    /// only in the cloud, and nothing that isn't a file. False when it isn't sure.
    is_one: fn(&Path) -> bool,
    /// Hands over what is in it, until it is told to stop. A folder's looks as deep and at as many
    /// files as a search does at most, follows no link, and opens no file kept in the cloud.
    read_each: ReadEach,
    /// The folders in it that are the library, when the rest of it isn't; none when all of it is.
    own: &'static [&'static str],
    /// The file its playlists are in, as it is said; empty when that is the library itself.
    lists: &'static str,
}

const READERS: &[Reader] = &[
    Reader { folder: false, is_one: song_pair::is_library, read_each: song_pair::read_each, own: &[], lists: "" },
    Reader {
        folder: true,
        is_one: pro_library::is_one,
        read_each: pro_library::read_each,
        own: pro_library::OWN,
        lists: pro_library::LISTS_FILE,
    },
    Reader {
        folder: true,
        is_one: verse_library::is_one,
        read_each: verse_library::read_each,
        own: verse_library::OWN,
        lists: "",
    },
    Reader { folder: false, is_one: verse_library::is_one, read_each: verse_library::read_each, own: &[], lists: "" },
    Reader {
        folder: true,
        is_one: section_library::is_one,
        read_each: section_library::read_each,
        own: &[],
        lists: "",
    },
    Reader {
        folder: false,
        is_one: section_library::is_one,
        read_each: section_library::read_each,
        own: &[],
        lists: "",
    },
    Reader {
        folder: true,
        is_one: marked_library::is_one,
        read_each: marked_library::read_each,
        own: marked_library::OWN,
        lists: "",
    },
    #[cfg(test)]
    Reader { folder: true, is_one: made_up::is_one, read_each: made_up::read_each, own: &[], lists: "" },
];

/// True for a folder that is one library as a whole, so the files in it aren't songs by
/// themselves. Never a whole drive, nor a home folder or what holds it, whatever is in it.
pub fn is_folder(folder: &Path) -> bool {
    let is_one = |reader: &Reader| reader.folder && (reader.is_one)(folder);
    !is_link(folder) && READERS.iter().any(is_one) && !holds_too_much(folder, home().as_deref())
}

/// True for a file that is one library by itself. It is asked of one that is no link.
pub fn is_file(path: &Path) -> bool {
    READERS.iter().any(|reader| !reader.folder && (reader.is_one)(path))
}

/// True for a folder that is one library and is read as a whole when somebody chooses it. (Song
/// documents come one by one, each with the pictures it shows.)
pub fn is_whole(path: &Path) -> bool {
    path.is_dir() && is_folder(path) && !pro_library::is_one(path)
}

/// What reads this file or folder that somebody chose, when it is a library: a link to a file too,
/// and one whose name says what it is, however it looks inside, so that its reader says what is
/// wrong with it. `None` for one of SoftProjector's songbooks, or no library.
pub(super) fn by_hand(path: &Path) -> Option<ReadEach> {
    if song_pair::is_one(path) {
        Some(song_pair::read_each)
    } else if is_whole(path) {
        Some(read_each)
    } else if section_library::is_named(path) {
        Some(section_library::read_each)
    } else if !path.is_dir() && verse_library::is_one(path) {
        Some(verse_library::read_each)
    } else {
        None
    }
}

/// The folders in this one ([`is_folder`]) that are the library, by name; none when all of it is.
pub fn own_folders(folder: &Path) -> &'static [&'static str] {
    READERS.iter().find(|reader| reader.folder && (reader.is_one)(folder)).map_or(&[], |reader| reader.own)
}

/// The file a library's playlists are in, for what is said of them.
pub fn lists_file(path: &Path) -> String {
    match READERS.iter().find(|reader| (reader.is_one)(path)).map(|reader| reader.lists) {
        Some(file) if !file.is_empty() => file.to_owned(),
        _ => file_name(path),
    }
}

/// The song documents of a library that keeps each song in one, so the import reads them with what
/// their slides show; `None` for any other.
pub fn song_files(path: &Path, until: &dyn Fn() -> bool) -> Option<Result<Vec<pro_library::SongFile>, Refused>> {
    (!is_link(path) && pro_library::is_one(path)).then(|| pro_library::song_files(path, until))
}

/// Whether it is a link to another file or folder, which may be anywhere.
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Everything in the library this file or folder is, handed to `each` as it is read. A link is
/// refused: a search lists none, so it was put there since.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let (folder, link) = (path.is_dir(), is_link(path));
    match READERS.iter().find(|reader| !link && reader.folder == folder && (reader.is_one)(path)) {
        Some(reader) => (reader.read_each)(path, until, each),
        // One of the pair is gone, or can't be reached: its reader says which.
        None if !link && song_pair::is_one(path) => song_pair::read_each(path, until, each),
        None => Err(Refused {
            said: tf("notices.import.no_songs", "{name} has no songs in it.", &[("name", &file_name(path))]),
            why: Why::NoSongs,
        }),
    }
}

fn home() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let home = home.filter(|home| !home.is_empty()).map(PathBuf::from)?;
    Some(home.canonicalize().unwrap_or(home))
}

/// A drive's top folder, or `home` or a folder it is in.
fn holds_too_much(folder: &Path, home: Option<&Path>) -> bool {
    let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
    folder.parent().is_none_or(|above| other_drive(&folder, above))
        || home.is_some_and(|home| home.starts_with(&folder))
}

/// Whether a drive begins at `folder`.
#[cfg(unix)]
fn other_drive(folder: &Path, above: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let drive = |path: &Path| std::fs::metadata(path).ok().map(|meta| meta.dev());
    drive(folder) != drive(above)
}

/// (A drive here begins at its letter, which nothing is above.)
#[cfg(not(unix))]
fn other_drive(_: &Path, _: &Path) -> bool {
    false
}

/// A kind of library made up for tests: a folder with a file [`LIST`](made_up::LIST) in it, each
/// line of which is a song's title, or its folder and its title.
#[cfg(test)]
pub(crate) mod made_up {
    use std::path::Path;

    use sp_model::NoWords;
    use sp_model::carried::{Carried, CarriedItem, CarriedPlaylist, CarriedSong, LeftBehind, LeftKind};

    use super::Refused;

    pub const LIST: &str = "library.made-up";
    /// In front of the title of a song that is only in the cloud.
    pub const CLOUD: &str = "cloud:";
    /// In front of a playlist: its name, then the keys of its songs, with `|` between. Each comes
    /// with a timer that is left behind.
    pub const PLAYLIST: &str = "playlist:";

    pub fn is_one(folder: &Path) -> bool {
        folder.join(LIST).is_file()
    }

    pub fn read_each(folder: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
        for line in std::fs::read_to_string(folder.join(LIST)).unwrap().lines() {
            if until() {
                return Ok(());
            }
            if let Some(list) = line.strip_prefix(PLAYLIST) {
                let mut words = list.split('|');
                let name = words.next().unwrap_or_default().to_owned();
                let song = |key: &str| CarriedItem::Song { key: key.into(), title: key.into(), arrangement: None };
                let items = words.map(song).collect();
                each(Carried::Playlist(CarriedPlaylist { id: name.clone(), name, items, ..Default::default() }));
                each(Carried::Left(LeftBehind { kind: LeftKind::Timers, count: 1, names: Vec::new() }));
                continue;
            }
            let (library, title) =
                line.split_once('/').map_or((None, line), |(at, title)| (Some(at.to_owned()), title));
            let (title, away) = title.strip_prefix(CLOUD).map_or((title, false), |title| (title, true));
            let song = sp_model::parse_song_text(title, &format!("[Verse 1]\nThe words of {title}"));
            each(Carried::Song(Box::new(CarriedSong {
                key: line.to_owned(),
                library,
                title: title.to_owned(),
                song: if away { Err(NoWords::InCloud) } else { Ok(song) },
                behind: Vec::new(),
                boxes: Vec::new(),
                wordless: Vec::new(),
                left: Vec::new(),
            })));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The songs an import by hand of these paths gives, with their libraries, and what it says.
    fn chosen(paths: &[PathBuf]) -> (Vec<(String, Option<String>)>, Vec<String>) {
        let (mut songs, mut said) = (Vec::new(), Vec::new());
        for (file, folder) in crate::load::files_to_import(paths) {
            assert_eq!(crate::file_drop::kind_of(&file), crate::file_drop::Kind::Song, "{}", file.display());
            assert!(crate::load::is_songbook(&file), "{}", file.display());
            let read = crate::load::read_songbook_file_each(&file, &|| false, &mut |song, book| {
                songs.push((song.title, book.or_else(|| folder.clone())));
            });
            match read {
                Ok(cautions) => said.extend(cautions.into_iter().map(|caution| caution.said)),
                Err(refused) => said.push(refused.said),
            }
        }
        (songs, said)
    }

    #[test]
    fn a_library_somebody_chooses_or_drops_is_read_by_its_own_reader() {
        use crate::file_drop::{Kind, kind_by_name, kind_of};
        use sp_model::{song_pack_example, songbook_examples, verse_database_example};
        let tree = crate::find_songs::tests::Tree::new("chosen-library");
        let songs = tree.write("openlp/data/songs/songs.sqlite", &verse_database_example::small());
        tree.write("openlp/data/bibles/Old Bible.sqlite", b"");
        let pack = tree.write("Packs/Sunday.qsp", &song_pack_example::small());
        let three = |library: Option<&str>| {
            ["Harbour", "Lantern", "Meadow"].map(|title| (title.to_owned(), library.map(str::to_owned))).to_vec()
        };
        assert_eq!(chosen(std::slice::from_ref(&songs)), (three(None), Vec::new()));
        assert_eq!(chosen(std::slice::from_ref(&pack)), (three(None), Vec::new()));
        assert_eq!(chosen(&[tree.0.join("Packs")]), (three(Some("Packs")), Vec::new()));
        // The program's folder, and the one of its data in it, are one library, and it says what stays.
        for (folder, name) in [("openlp", "openlp"), ("openlp/data", "data")] {
            let folder = tree.0.join(folder);
            assert_eq!(kind_of(&folder), Kind::Song);
            let said = "data: Also there, and not brought in: Bibles (1).".to_owned();
            assert_eq!(chosen(&[folder]), (three(Some(name)), vec![said]));
        }
        // By their names, as they are held over the window.
        assert_eq!((kind_by_name(&pack), kind_by_name(&songs)), (Kind::Song, Kind::Song));
        #[cfg(unix)]
        {
            let link = tree.0.join("Link.qsp");
            std::os::unix::fs::symlink(&pack, &link).unwrap();
            assert_eq!(chosen(&[link]).0.len(), 3, "a link a person chose is read");
        }
        // SoftProjector's own database ends the same way, and is read as before.
        let other = tree.write("spData.sqlite", songbook_examples::DATABASE);
        assert_eq!(chosen(&[other]).0.len(), 224);
    }

    #[test]
    fn a_library_chosen_that_gives_no_songs_says_why() {
        use sp_model::song_pack_example;
        let tree = crate::find_songs::tests::Tree::new("chosen-none");
        let empty = tree.write("Empty.qsp", &song_pack_example::pack(&[("notes.txt", b"Buy lamps")]));
        assert_eq!(chosen(&[empty]), (Vec::new(), vec!["Empty.qsp has no songs in it.".to_owned()]));
        let damaged = tree.write("Notes.qsp", b"Buy lamps");
        let said = chosen(&[damaged]).1;
        assert!(said[0].starts_with("Notes.qsp could not be read (") && said[0].contains("zip"), "{said:?}");
        // A program's own database that can't be read, by one of its files and by its folder.
        let script = tree.write("Home/database_new/database_new.script", b"CREATE SCHEMA PUBLIC\n");
        tree.write("Home/database_new/database_new.log", b"");
        assert_eq!(crate::file_drop::kind_by_name(&script), crate::file_drop::Kind::Song);
        for path in [script, tree.0.join("Home/database_new"), tree.0.join("Home")] {
            let (songs, said) = chosen(&[path]);
            assert!(songs.is_empty());
            let [said] = said.as_slice() else { panic!("once: {said:?}") };
            assert!(said.contains("as a song pack (.qsp), then choose that file"), "{said}");
        }
    }

    #[test]
    fn a_folder_of_songs_with_marks_that_is_chosen_says_who_brings_its_playlists() {
        let tree = crate::find_songs::tests::Tree::new("chosen-marked");
        let song = b"<song><title>Harbour</title><lyrics>[V1]\n Boats at rest\n</lyrics></song>";
        tree.write("Worship/Songs/Harbour", song);
        let set = b"<set><slide_groups><slide_group name=\"Harbour\" type=\"song\"/></slide_groups></set>";
        tree.write("Worship/Sets/Sunday", set);
        let said = "Worship has 1 playlist too: Settings \u{203a} Song files \u{203a} Find brings it in.";
        let came = vec![("Harbour".to_owned(), Some("Worship".to_owned()))];
        assert_eq!(chosen(&[tree.0.join("Worship")]), (came, vec![said.to_owned()]));
    }

    #[test]
    fn a_home_folder_and_a_drives_top_are_never_one_library() {
        let folder = std::env::temp_dir().join(format!("sp-library-{}", sp_model::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("Users").join("someone").join("Songs")).unwrap();
        let home = folder.join("Users").join("someone").canonicalize().unwrap();
        for (at, too_much) in [
            (home.clone(), true),
            (home.parent().unwrap().to_owned(), true),
            (home.join("Songs"), false),
            (home.ancestors().last().unwrap().to_owned(), true),
        ] {
            assert_eq!(holds_too_much(&at, Some(&home)), too_much, "{}", at.display());
        }
        // A link to a library is none: not found, and refused when it was put there since.
        #[cfg(unix)]
        {
            let (songs, link) = (home.join("Songs"), home.join("Link"));
            std::fs::write(songs.join(made_up::LIST), "River").unwrap();
            std::os::unix::fs::symlink(&songs, &link).unwrap();
            assert_eq!((is_folder(&songs), is_folder(&link)), (true, false));
            let mut read = 0;
            assert!(read_each(&link, &|| false, &mut |_| read += 1).is_err());
            assert_eq!(read, 0);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
