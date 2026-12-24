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
    /// What of the folder is the library ([`Own`]).
    own: fn(&Path) -> Own,
    /// Whether a file in a folder it looks all through ([`Own::through`]) is the library's, by its name:
    /// one that a search or an import would take too, and read twice.
    its: fn(&Path) -> bool,
    /// The file its playlists are in, as it is said; empty when that is the library itself.
    lists: &'static str,
    /// What its songs are from, when its row says it.
    from: Option<Origin>,
}

fn all_of_it(_: &Path) -> Own {
    Own { all: true, ..Own::default() }
}

fn none(_: &Path) -> bool {
    false
}

/// (The pair is the first: [`Kind::PAIR`].)
const READERS: &[Reader] = &[
    Reader {
        folder: false,
        is_one: song_pair::is_library,
        read_each: song_pair::read_each,
        own: all_of_it,
        its: none,
        lists: "",
        from: None,
    },
    Reader {
        folder: true,
        is_one: pro_library::is_one,
        read_each: pro_library::read_each,
        own: pro_library::own,
        its: super::is_song_document,
        lists: pro_library::LISTS_FILE,
        from: None,
    },
    Reader {
        folder: true,
        is_one: verse_library::is_one,
        read_each: verse_library::read_each,
        own: verse_library::own,
        its: none,
        lists: "",
        from: Some(Origin::OpenLp),
    },
    Reader {
        folder: false,
        is_one: verse_library::is_one,
        read_each: verse_library::read_each,
        own: all_of_it,
        its: none,
        lists: "",
        from: Some(Origin::OpenLp),
    },
    Reader {
        folder: true,
        is_one: section_library::is_one,
        read_each: section_library::read_each,
        own: section_library::own,
        its: none,
        lists: "",
        from: Some(Origin::Quelea),
    },
    Reader {
        folder: false,
        is_one: section_library::is_one,
        read_each: section_library::read_each,
        own: all_of_it,
        its: none,
        lists: "",
        from: Some(Origin::Quelea),
    },
    Reader {
        folder: true,
        is_one: marked_library::is_one,
        read_each: marked_library::read_each,
        own: marked_library::own,
        its: none,
        lists: "",
        from: Some(Origin::Marks),
    },
    #[cfg(test)]
    Reader {
        folder: true,
        is_one: made_up::is_one,
        read_each: made_up::read_each,
        own: all_of_it,
        its: none,
        lists: "",
        from: None,
    },
];

/// One kind of library that a file or folder is ([`kinds`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind(usize);

impl Kind {
    /// The library kept in a pair of databases, whose first file is given.
    pub const PAIR: Kind = Kind(0);

    fn reader(self) -> &'static Reader {
        &READERS[self.0]
    }

    /// What its songs are from, when its row says it.
    pub fn from(self) -> Option<Origin> {
        self.reader().from
    }

    /// The file its playlists are in, for what is said of them.
    pub fn lists_file(self, path: &Path) -> String {
        match self.reader().lists {
            "" => file_name(path),
            file => file.to_owned(),
        }
    }

    /// The song documents of a library that keeps each song in one, so the import reads them with
    /// what their slides show; `None` for any other.
    pub fn song_files(
        self,
        path: &Path,
        until: &dyn Fn() -> bool,
    ) -> Option<Result<Vec<pro_library::SongFile>, Refused>> {
        let has_them = !is_link(path) && self.reader().lists == pro_library::LISTS_FILE && pro_library::is_one(path);
        has_them.then(|| pro_library::song_files(path, until))
    }

    /// Everything in the library this file or folder is, handed to `each` as it is read. A link is
    /// refused: a search lists none, so it was put there since.
    pub fn read_each(
        self,
        path: &Path,
        until: &dyn Fn() -> bool,
        each: &mut dyn FnMut(Carried),
    ) -> Result<(), Refused> {
        let reader = self.reader();
        // (One of the pair may be gone, or can't be reached: its reader says which.)
        let still = || (reader.is_one)(path) || (self == Kind::PAIR && song_pair::is_one(path));
        if !is_link(path) && reader.folder == path.is_dir() && still() {
            return (reader.read_each)(path, until, each);
        }
        Err(Refused {
            said: tf("notices.import.no_songs", "{name} has no songs in it.", &[("name", &file_name(path))]),
            why: Why::NoSongs,
        })
    }
}

/// Every kind of library that this file or folder is: two programs may keep theirs in one folder,
/// and each is read by its own reader. None for a link, a whole drive, a home folder or what holds
/// it, whatever is in it.
pub fn kinds(path: &Path) -> Vec<Kind> {
    if is_link(path) {
        return Vec::new();
    }
    let folder = path.is_dir();
    let its = READERS.iter().enumerate().filter(|(_, reader)| reader.folder == folder && (reader.is_one)(path));
    let its: Vec<Kind> = its.map(|(at, _)| Kind(at)).collect();
    if folder && !its.is_empty() && holds_too_much(path, home().as_deref()) { Vec::new() } else { its }
}

/// The kinds of a folder read as a whole when somebody chooses it. (Song documents come one by one,
/// each with the pictures it shows.)
pub fn whole_kinds(path: &Path) -> Vec<Kind> {
    if !path.is_dir() {
        return Vec::new();
    }
    kinds(path).into_iter().filter(|kind| kind.reader().lists != pro_library::LISTS_FILE).collect()
}

/// True for a folder that is a library read as a whole ([`whole_kinds`]).
pub fn is_whole(path: &Path) -> bool {
    !whole_kinds(path).is_empty()
}

/// What of a folder a library in it has ([`Reader::own`]): only what its reader reads, or says that it
/// leaves. Anything else there would be lost without a word, as nobody else looks at it.
#[derive(Default)]
pub(super) struct Own {
    /// All of it.
    pub all: bool,
    /// These files.
    pub these: Vec<PathBuf>,
    /// Folders its reader looks all through. In them only the files are the library's that
    /// [`Reader::its`] tells.
    pub through: Vec<PathBuf>,
}

impl Own {
    pub(super) fn these(these: Vec<PathBuf>) -> Own {
        Own { these, ..Own::default() }
    }
}

/// What the libraries that a search or an import came to have, so that it is read once: by their
/// readers. All else in their folders is looked through as in any folder.
#[derive(Default)]
pub struct Claimed {
    whole: Vec<PathBuf>,
    files: Vec<PathBuf>,
    through: Vec<(Kind, PathBuf)>,
}

impl Claimed {
    /// Adds what the libraries of a folder, of these kinds, have.
    pub fn add(&mut self, folder: &Path, kinds: &[Kind]) {
        for kind in kinds {
            let own = (kind.reader().own)(folder);
            self.whole.extend(own.all.then(|| folder.to_owned()));
            self.files.extend(own.these);
            self.through.extend(own.through.into_iter().map(|inside| (*kind, inside)));
        }
    }

    /// The kinds of a folder but for those whose reader looked through it already, from a folder above.
    pub fn new_kinds(&self, folder: &Path, mut kinds: Vec<Kind>) -> Vec<Kind> {
        kinds.retain(|kind| !self.through.iter().any(|(by, inside)| by == kind && folder.starts_with(inside)));
        kinds
    }

    /// Whether a file or folder is one of the libraries', or in one.
    pub fn has(&self, path: &Path) -> bool {
        self.whole.iter().any(|folder| path.starts_with(folder))
            || self.through.iter().any(|(by, inside)| path.starts_with(inside) && (by.reader().its)(path))
            || is_one_of(&self.files, path)
    }
}

/// What a library's songs are from, for its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    OpenLp,
    Quelea,
    /// Files whose lyrics are lines with marks.
    Marks,
}

/// What a file is from by its name alone, for one that isn't opened.
pub fn named_from(path: &Path) -> Option<Origin> {
    if super::has_extension(path, super::SONG_PACK_ENDING) {
        return Some(Origin::Quelea);
    }
    verse_library::is_named(path).then_some(Origin::OpenLp)
}

/// Whether a file is one of these, which may be named in other letters: on some disks those
/// are one then, on others two.
fn is_one_of(own: &[PathBuf], path: &Path) -> bool {
    let named_so = |own: &PathBuf| match (own.file_name(), path.file_name()) {
        (Some(own), Some(name)) => own.eq_ignore_ascii_case(name),
        _ => false,
    };
    own.iter().any(|own| {
        own == path
            || (named_so(own) && own.canonicalize().is_ok_and(|own| path.canonicalize().is_ok_and(|it| it == own)))
    })
}

/// The folder a person chose, or for a link to a library's folder that folder itself: its reader
/// follows no link.
pub fn real(folder: &Path) -> PathBuf {
    let led_to = || folder.canonicalize().ok().filter(|real| is_whole(real));
    is_link(folder).then(led_to).flatten().unwrap_or_else(|| folder.to_owned())
}

/// What reads this file or folder that somebody chose, when it is a library, or several: a link to a
/// file too, and one whose name says what it is, however it looks inside, so that its reader says
/// what is wrong with it. None for one of SoftProjector's songbooks, or no library.
pub(super) fn by_hand(path: &Path) -> Vec<ReadEach> {
    if song_pair::is_one(path) {
        return vec![song_pair::read_each];
    }
    let whole = whole_kinds(path);
    if !whole.is_empty() {
        whole.into_iter().map(|kind| kind.reader().read_each).collect()
    } else if section_library::is_named(path) {
        vec![section_library::read_each]
    } else if !path.is_dir() && verse_library::is_chosen(path) {
        vec![verse_library::read_each]
    } else {
        Vec::new()
    }
}

/// Whether it is a link to another file or folder, which may be anywhere.
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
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
            if !crate::load::is_songbook(&file) {
                let read = crate::load::import_document_with(&file, sp_model::SongTextMode::AsWritten).unwrap();
                songs.push((read.song.title, folder));
                continue;
            }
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
        for folder in ["openlp", "openlp/data"] {
            let folder = tree.0.join(folder);
            assert_eq!(kind_of(&folder), Kind::Song);
            let said = "data: Also there, and not brought in: Bibles (1).".to_owned();
            assert_eq!(chosen(&[folder]), (three(Some("openlp")), vec![said]));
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
        assert_eq!(chosen(&[tree.0.join("Worship")]), (came.clone(), vec![said.to_owned()]));
        // Its songs' own folder is called by the one it is in.
        assert_eq!(chosen(&[tree.0.join("Worship/Songs")]), (came, Vec::new()));
        // What lies beside the two folders comes too, by itself.
        let tide = tree.write("Worship/Tide.cho", b"{title: Tide}\n{start_of_verse}\nOut it goes\n");
        let hill = tree.write("Worship/Old/Hill.cho", b"{title: Hill}\n{start_of_verse}\nUp the hill\n");
        let name = |name: &str| Some(name.to_owned());
        let files = [(tree.0.join("Worship"), name("Worship")), (tide, name("Worship")), (hill, name("Old"))];
        assert_eq!(crate::load::files_to_import(&[tree.0.join("Worship")]), files);
        // The same through a link that a person made to the folder.
        #[cfg(unix)]
        {
            let link = tree.0.join("Sunday");
            std::os::unix::fs::symlink(tree.0.join("Worship"), &link).unwrap();
            let files = crate::load::files_to_import(&[link]);
            assert_eq!(files.len(), 3);
            assert_eq!(files[0], (tree.0.join("Worship"), name("Sunday")));
        }
    }

    /// The libraries of two programs in one folder, the one's songs' file among the other's songs.
    fn two_in_one(name: &str) -> crate::find_songs::tests::Tree {
        let tree = crate::find_songs::tests::Tree::new(name);
        tree.write("Worship/songs/songs.sqlite", &sp_model::verse_database_example::small());
        let tide = b"<song><title>Tide</title><lyrics>[V1]\n Out it goes\n</lyrics></song>";
        tree.write("Worship/songs/Tide", tide);
        std::fs::create_dir_all(tree.0.join("Worship/Sets")).unwrap();
        tree
    }

    #[test]
    fn two_libraries_in_one_folder_that_is_chosen_are_both_read() {
        let tree = two_in_one("chosen-two");
        let worship = tree.0.join("Worship");
        let titles = |songs: Vec<(String, Option<String>)>| -> Vec<String> {
            assert!(songs.iter().all(|(_, library)| library.as_deref() == Some("Worship")), "{songs:?}");
            songs.into_iter().map(|(title, _)| title).collect()
        };
        let (songs, said) = chosen(std::slice::from_ref(&worship));
        assert_eq!(
            (titles(songs), said),
            (["Harbour", "Lantern", "Meadow", "Tide"].map(str::to_owned).to_vec(), vec![])
        );
        // Stopped after two songs, no more of either comes.
        let came = std::cell::Cell::new(0);
        let until = || came.get() >= 2;
        let read = crate::load::read_songbook_file_each(&worship, &until, &mut |_, _| came.set(came.get() + 1));
        assert!(read.is_ok());
        assert_eq!(came.get(), 2);
        // The one is open in its program: the other comes, and that is said.
        tree.write("Worship/songs/songs.sqlite-wal", b"changes");
        let (songs, said) = chosen(&[worship]);
        assert_eq!(titles(songs), ["Tide"]);
        assert!(said.iter().any(|said| said.contains("it is open in the program")), "{said:?}");
    }

    #[test]
    fn two_libraries_in_one_folder_are_both_found() {
        let tree = two_in_one("found-two");
        let rows = || {
            let found = crate::find_songs::tests::search_folder(&tree, "Worship");
            let row = |source: &crate::find_songs::Source| (source.name.clone(), source.fresh(), source.why.clone());
            found.iter().map(row).collect::<Vec<_>>()
        };
        let row = |songs: usize, why: Option<Why>| ("Worship".to_owned(), songs, why);
        assert_eq!(rows(), [row(3, None), row(1, None)]);
        tree.write("Worship/songs/songs.sqlite-wal", b"changes");
        assert_eq!(rows(), [row(0, Some(Why::OpenElsewhere)), row(1, None)]);
    }

    fn found(tree: &crate::find_songs::tests::Tree, folder: &str) -> Vec<String> {
        let sources = crate::find_songs::tests::search_folder(tree, folder);
        assert!(sources.iter().all(|source| source.why.is_none()), "{sources:#?}");
        let mut titles: Vec<String> =
            sources.iter().flat_map(|source| source.listed.iter().map(|song| song.title.clone())).collect();
        titles.sort();
        titles
    }

    /// What lies in a folder of songs beside those its libraries' readers read comes too, each song once,
    /// and none of it is said to be unknown: by hand and through Find, of the folder above and by itself.
    #[test]
    fn what_is_beside_a_librarys_songs_in_their_folder_comes_too() {
        let tide = b"<song><title>Tide</title><lyrics>[V1]\n Out it goes\n</lyrics></song>";
        let set = b"<set><slide_groups><slide_group name=\"Tide\" type=\"song\"/></slide_groups></set>";
        for (songs, database, sets) in [
            ("Songs", false, false),
            ("Songs", false, true),
            ("Songs", true, false),
            ("Songs", true, true),
            ("songs", true, false),
        ] {
            let case = format!("{songs}, {database}, {sets}");
            let tree = crate::find_songs::tests::Tree::new("beside-songs");
            let write = |file: &str, bytes: &[u8]| tree.write(&format!("Worship/{songs}/{file}"), bytes);
            write("Tide", tide);
            write("Hill.cho", b"{title: Hill}\n{start_of_verse}\nUp the hill\n{end_of_verse}\n");
            write("Bay.txt", crate::find_songs::tests::song_text("Bay").as_bytes());
            let mut all = vec!["Bay", "Hill", "Tide"];
            if database {
                write("songs.sqlite", &sp_model::verse_database_example::small());
                all = vec!["Bay", "Harbour", "Hill", "Lantern", "Meadow", "Tide"];
            }
            if sets {
                tree.write("Worship/Sets/Sunday", set);
            }
            for folder in ["Worship".to_owned(), format!("Worship/{songs}")] {
                let (came, said) = chosen(&[tree.0.join(&folder)]);
                let mut titles: Vec<String> = came.into_iter().map(|(title, _)| title).collect();
                titles.sort();
                assert_eq!(titles, all, "{folder}, {case}");
                assert!(!said.iter().any(|said| said.contains("not brought in")), "{said:?}, {case}");
                assert_eq!(found(&tree, &folder), all, "{folder}, {case}");
                let sources = crate::find_songs::tests::search_folder(&tree, &folder);
                assert!(sources.iter().all(|source| source.left.is_empty()), "{sources:#?}, {case}");
                // The set finds its song.
                let lists: Vec<(usize, usize)> = sources
                    .iter()
                    .flat_map(|source| source.playlists.iter().map(|list| (list.new.len(), list.missing)))
                    .collect();
                let is_above = folder == "Worship";
                assert_eq!(lists, if sets && is_above { vec![(1, 0)] } else { Vec::new() }, "{case}");
            }
        }
    }

    /// The rule for every reader of a folder: a library has only what its reader reads or names. A song
    /// that an import takes, put anywhere in it, is left to that import and to the search, and isn't
    /// said to be unknown.
    #[test]
    fn a_library_has_only_what_its_reader_reads_or_names() {
        let tree = two_in_one("only-its-own");
        let files: [(&str, &[u8]); 7] = [
            ("Worship/bibles/Old Bible.sqlite", b""),
            ("Worship/themes/Blue/Blue.json", b"{}"),
            ("Worship/custom/custom.sqlite", b""),
            ("Worship/alerts/alerts.sqlite", b""),
            ("Worship/Sets/2026/Sunday", b"<set></set>"),
            ("Home/database_new.script", b"CREATE SCHEMA PUBLIC\n"),
            ("Home/Old/notes.txt", b"Buy lamps"),
        ];
        for (file, bytes) in files {
            tree.write(file, bytes);
        }
        let church = pro_library::tests::library("only-its-own");
        let folders =
            [tree.0.join("Worship"), tree.0.join("Worship/songs"), tree.0.join("Home"), church.0.join("Church")];
        let mut seen = std::collections::HashSet::new();
        for folder in folders {
            // In each folder of it a song, and a file that nobody reads.
            let (mut songs, mut others, mut waiting) = (Vec::new(), Vec::new(), vec![folder.clone()]);
            while let Some(inside) = waiting.pop() {
                let entries = std::fs::read_dir(&inside).unwrap().map(|entry| entry.unwrap().path());
                waiting.extend(entries.filter(|path| path.is_dir()));
                let song = inside.join(format!("Planted {}.cho", songs.len()));
                std::fs::write(&song, b"{title: Hill}\n{start_of_verse}\nUp the hill\n").unwrap();
                let other = inside.join(format!("Planted {}.bin", others.len()));
                std::fs::write(&other, b"Buy lamps").unwrap();
                songs.push(song);
                others.push(other);
            }
            for (at, reader) in READERS.iter().enumerate() {
                if !reader.folder || !(reader.is_one)(&folder) {
                    continue;
                }
                seen.insert(at);
                let mut named = Vec::new();
                let _ = (reader.read_each)(&folder, &|| false, &mut |carried| {
                    if let Carried::Left(left) = carried {
                        named.extend(left.names);
                    }
                });
                let mut claimed = Claimed::default();
                claimed.add(&folder, &[Kind(at)]);
                for song in &songs {
                    assert!(crate::load::is_importable(song));
                    assert!(!claimed.has(song), "reader {at} keeps {} from the others", song.display());
                    assert!(!named.contains(&file_name(song)), "reader {at} says {} is unknown", song.display());
                }
                for other in &others {
                    let said = named.contains(&file_name(other));
                    let through = claimed.through.iter().any(|(_, inside)| other.starts_with(inside));
                    assert!(
                        !(through || claimed.has(other)) || said,
                        "reader {at} has {} and says nothing",
                        other.display()
                    );
                }
            }
            for file in songs.into_iter().chain(others) {
                std::fs::remove_file(file).unwrap();
            }
        }
        // A reader added to the list needs a folder of its kind above. (The one made up for tests has
        // none.)
        let made_up = tree.write(&format!("Made up/{}", made_up::LIST), b"");
        let made_up = made_up.parent().unwrap();
        for (at, reader) in READERS.iter().enumerate() {
            assert!(!reader.folder || (reader.is_one)(made_up) || seen.contains(&at), "reader {at} isn't tried");
        }
    }

    /// A sound database of some other program's that has the name is no library, and closes no folder;
    /// chosen by a person, it says why it can't be read.
    #[test]
    fn a_sound_database_of_that_name_is_listed_by_nobody() {
        use sp_model::sqlite_read::make::{Table, database};
        let tree = crate::find_songs::tests::Tree::new("music-player");
        let sql = "CREATE TABLE tracks (id INTEGER PRIMARY KEY, name TEXT)";
        let tracks = database(&[Table { name: "tracks", sql, rows: Vec::new() }]);
        let songs = tree.write("Music/songs/songs.sqlite", &tracks);
        for folder in ["songs", "bibles", "themes"] {
            let hill = format!("{{title: Hill {folder}}}\n{{start_of_verse}}\nUp the hill\n{{end_of_verse}}\n");
            tree.write(&format!("Music/{folder}/Hill.cho"), hill.as_bytes());
        }
        assert!(kinds(&tree.0.join("Music")).is_empty() && kinds(&songs).is_empty());
        assert_eq!(found(&tree, "Music"), ["Hill bibles", "Hill songs", "Hill themes"]);
        let (none, said) = chosen(&[songs]);
        assert!(none.is_empty() && said.len() == 1, "{said:?}");
    }

    /// OpenLP's song database is told by its name when it is damaged; SoftProjector's own of that name
    /// is still read as its.
    #[test]
    fn a_damaged_song_database_says_so_and_is_not_taken_for_a_songbook() {
        let tree = crate::find_songs::tests::Tree::new("chosen-damaged");
        let whole = sp_model::verse_database_example::small();
        let damaged = tree.write("Copy/songs.sqlite", b"no database at all");
        let cut = tree.write("Cut/songs.sqlite", &whole[..whole.len() / 2]);
        for file in [damaged, cut] {
            let (songs, said) = chosen(std::slice::from_ref(&file));
            assert!(songs.is_empty());
            let [said] = said.as_slice() else { panic!("once: {said:?}") };
            assert!(said.starts_with("songs.sqlite could not be read (") && !said.contains("SoftProjector"), "{said}");
        }
        for folder in ["Copy", "Cut"] {
            let found = crate::find_songs::tests::search_folder(&tree, folder);
            let [source] = found.as_slice() else { panic!("a row that says why: {found:#?}") };
            assert!(source.why.is_some() && !source.can_import());
        }
        let other = tree.write("Other/songs.sqlite", sp_model::songbook_examples::DATABASE);
        assert_eq!(chosen(&[other]).0.len(), 224);
    }

    /// Beside a program's own database, which can't be read, a pack saved there comes all the same.
    #[test]
    fn a_pack_beside_a_database_that_cant_be_read_is_taken() {
        let tree = crate::find_songs::tests::Tree::new("pack-beside");
        tree.write("database_new/database_new.script", b"CREATE SCHEMA PUBLIC\n");
        tree.write("database_new/database_new.log", b"");
        tree.write("database_new/Sunday.qsp", &sp_model::song_pack_example::small());
        let (songs, said) = chosen(&[tree.0.join("database_new")]);
        assert_eq!((songs.len(), said.len()), (3, 1), "{said:?}");
        let found = crate::find_songs::tests::search_folder(&tree, "database_new");
        let rows: Vec<(&str, usize)> = found.iter().map(|source| (source.name.as_str(), source.fresh())).collect();
        assert_eq!(rows, [("database_new", 0), ("Sunday", 3)]);
    }

    #[test]
    fn a_home_folder_and_a_drives_top_are_never_one_library() {
        let folder = crate::test_folder::folder().join(format!("sp-library-{}", sp_model::Uuid::new_v4()));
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
            let its = kinds(&songs);
            assert_eq!((its.len(), kinds(&link).len()), (1, 0));
            let mut read = 0;
            assert!(its[0].read_each(&link, &|| false, &mut |_| read += 1).is_err());
            assert_eq!(read, 0);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
