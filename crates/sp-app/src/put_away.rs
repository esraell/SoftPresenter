//! The one way a file of the library leaves it: to the Trash, else into the library's own [`FOLDER`].
//!
//! The Trash may refuse everything from a library (seen on a Mac whose Documents folder had been in
//! iCloud Drive; a library on a network share has no Recycle Bin on Windows). What stayed where it was
//! then came back: a song at the next start, a Bible on the shelf, a video before every day's tidy. So
//! the Trash's no is not the end:
//!
//! - **The Trash won't take it:** it goes in [`FOLDER`], among its own [`Kind`], under a name a person
//!   knows it by. It is out of the library's use as if it were in the Trash, and whoever asked says where
//!   it is. It takes the room it took before: it is only given another name on the same disk.
//! - **It can't be moved there either:** it stays, whole, and whoever asked says so ([`Stays`]).
//!
//! Nothing is ever erased, nothing goes over a file there, and nothing from outside the library is moved
//! into it (the app itself, a download: `move_app.rs` asks the Trash alone). Nothing in the folder is
//! read again, and nothing takes it away: it is the owner's to empty.

use std::io::{Error, ErrorKind};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// The library's folder for what the Trash wouldn't take.
pub(crate) const FOLDER: &str = "Removed";

/// A file's name may have this many bytes on the disks in use.
const LONGEST_NAME: usize = 255;

/// What is put away, for the folder it goes in.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Song,
    /// A removed songbook's songs, in a folder of theirs.
    Songbook,
    Bible,
    /// A picture or video nothing uses.
    Media,
    /// Half-written by a save cut short, or half opened.
    Leftover,
}

impl Kind {
    /// (Never "Songs", "Images" or "Media": a path is known by those, wherever it is.)
    fn folder(self) -> &'static str {
        match self {
            Kind::Song => "Deleted songs",
            Kind::Songbook => "Songbooks",
            Kind::Bible => "Bibles",
            Kind::Media => "Pictures and videos",
            Kind::Leftover => "Leftovers",
        }
    }
}

/// Where something put away went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Went {
    ToTrash,
    /// Into [`FOLDER`]; why the Trash didn't take it, for the log.
    Aside(String),
    /// It was gone already.
    Gone,
}

/// It is where it was.
#[derive(Debug)]
pub(crate) struct Stays {
    /// Why the Trash didn't take it, in the system's words.
    pub(crate) refused: String,
    /// That and why it couldn't be moved into [`FOLDER`], for the log.
    pub(crate) why: String,
}

/// Moves `item`, a file or folder of the `library`, to the Trash (`trash`), else into the library's
/// [`FOLDER`], named `name` there with its own ending (without one, or with one too long for a file, by its
/// own name).
pub(crate) fn put_away(
    item: &Path,
    kind: Kind,
    name: Option<&str>,
    library: &Path,
    trash: &mut dyn FnMut(&Path) -> Result<(), String>,
) -> Result<Went, Stays> {
    if is_gone(item) {
        return Ok(Went::Gone);
    }
    let Err(refused) = trash(item) else { return Ok(Went::ToTrash) };
    if is_gone(item) {
        crate::applog::event("trash", &format!("the Trash refused a file that is gone all the same: {refused}"));
        return Ok(Went::Gone);
    }
    let why = format!("{refused}; {}", rights(item));
    match set_aside(item, kind, name, library) {
        Ok(()) => Ok(Went::Aside(why)),
        Err(e) => Err(Stays { refused, why: format!("{why}; nor could it go into {FOLDER}: {e}") }),
    }
}

/// Whether a file is gone for good: its folder is there, and it isn't in it. With the folder away too (a
/// drive or share not there now) nobody can say, and the file comes back with it.
pub(crate) fn is_gone(file: &Path) -> bool {
    is_missing(file) && file.parent().is_some_and(Path::is_dir)
}

fn is_missing(file: &Path) -> bool {
    std::fs::symlink_metadata(file).is_err_and(|e| e.kind() == ErrorKind::NotFound)
}

/// Moves `item` into the library's [`FOLDER`], never over a file there.
fn set_aside(item: &Path, kind: Kind, name: Option<&str>, library: &Path) -> std::io::Result<()> {
    // Looking for a free name and taking it are one step: the writer, the tidy, a songbook's removal and
    // the window each come here on a thread of their own.
    static NAMING: Mutex<()> = Mutex::new(());
    let _naming = NAMING.lock().unwrap_or_else(PoisonError::into_inner);
    let from = item.parent().ok_or_else(|| Error::other("it is in no folder"))?.canonicalize()?;
    if !from.starts_with(library.canonicalize()?) {
        return Err(Error::other("it isn't in the library"));
    }
    let all = library.join(FOLDER);
    own_folder(&all)?;
    let folder = all.join(kind.folder());
    own_folder(&folder)?;
    let own = item.file_name().unwrap_or_default().to_string_lossy();
    let is_folder = std::fs::symlink_metadata(item)?.is_dir();
    let ending = match item.extension() {
        Some(ending) if !is_folder => format!(".{}", ending.to_string_lossy()),
        _ => String::new(),
    };
    // (A name that begins with a dot would be out of sight there.)
    let in_sight = |name: &str| name.trim_start_matches(['.', ' ']).to_owned();
    let fits = |name: &String| !name.is_empty() && name.len() + ending.len() + " 9999".len() <= LONGEST_NAME;
    let stem = name.map(|name| in_sight(&crate::pack::safe_file_name(name))).filter(fits);
    let own = in_sight(own.strip_suffix(ending.as_str()).unwrap_or(&own));
    move_under(item, &folder, stem.as_deref(), &own, &ending)
}

/// Moves `item` into `folder`, named `stem` there with `ending`, or by its `own` name: without a `stem`, or
/// where the disk doesn't take it (some take shorter names than others).
fn move_under(item: &Path, folder: &Path, stem: Option<&str>, own: &str, ending: &str) -> std::io::Result<()> {
    match stem.map(|stem| move_as(item, folder, stem, ending)) {
        None => move_as(item, folder, own, ending),
        Some(Err(e)) if e.kind() != ErrorKind::NotFound => move_as(item, folder, own, ending),
        Some(moved) => moved,
    }
}

/// Moves `item` into `folder` as `stem` with `ending`, and a number where that name is taken.
fn move_as(item: &Path, folder: &Path, stem: &str, ending: &str) -> std::io::Result<()> {
    for n in 1..10_000 {
        let number = if n == 1 { String::new() } else { format!(" {n}") };
        let to = folder.join(format!("{stem}{number}{ending}"));
        match std::fs::symlink_metadata(&to) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return std::fs::rename(item, to),
            Err(e) => return Err(e),
        }
    }
    Err(Error::other("no name is free there"))
}

/// Makes a folder where there is none, in one that is there (never the library's own, where its drive is
/// away). One that is a link leads elsewhere, and isn't used.
fn own_folder(folder: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(Error::other("something else has the folder's name")),
        Err(e) if e.kind() == ErrorKind::NotFound => std::fs::create_dir(folder),
        Err(e) => Err(e),
    }
}

/// Whose a file and its folder are and what may be done with them, for the log: what tells a file the
/// app may not move from a Trash it may not use.
#[cfg(unix)]
fn rights(file: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let of = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(target_os = "macos")]
            let flags = format!(" flags {:#x}", std::os::macos::fs::MetadataExt::st_flags(&meta));
            #[cfg(not(target_os = "macos"))]
            let flags = "";
            format!("user {} mode {:o}{flags}", meta.uid(), meta.mode() & 0o7777)
        }
        Err(e) => e.to_string(),
    };
    let folder = file.parent().map_or_else(String::new, of);
    format!("the file: {}, its folder: {folder}, the app: user {}", of(file), nix::unistd::getuid())
}

#[cfg(not(unix))]
fn rights(file: &Path) -> String {
    let read_only = std::fs::symlink_metadata(file).is_ok_and(|meta| meta.permissions().readonly());
    format!("read-only: {read_only}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn library() -> PathBuf {
        let library = crate::test_folder::folder().join("library");
        std::fs::create_dir_all(library.join("Bibles")).unwrap();
        library
    }

    fn refuses(_: &Path) -> Result<(), String> {
        Err("no Trash here".to_owned())
    }

    #[test]
    fn what_the_trash_takes_isnt_kept_and_what_is_gone_is_no_trouble() {
        let library = library();
        let file = library.join("Bibles/rst.spbible");
        std::fs::write(&file, "words").unwrap();
        let mut trash = |path: &Path| std::fs::remove_file(path).map_err(|e| e.to_string());
        assert_eq!(put_away(&file, Kind::Bible, None, &library, &mut trash).unwrap(), Went::ToTrash);
        assert_eq!(put_away(&file, Kind::Bible, None, &library, &mut refuses).unwrap(), Went::Gone);
        assert!(!library.join(FOLDER).exists(), "no folder is made for nothing");
    }

    /// The Trash says no though the file went: it is gone, and that is no trouble either.
    #[test]
    fn a_file_the_trash_took_and_refused_is_gone() {
        let library = library();
        let file = library.join("Bibles/rst.spbible");
        std::fs::write(&file, "words").unwrap();
        let mut trash = |path: &Path| {
            std::fs::remove_file(path).unwrap();
            Err("no permission".to_owned())
        };
        assert_eq!(put_away(&file, Kind::Bible, None, &library, &mut trash).unwrap(), Went::Gone);
        assert!(!library.join(FOLDER).exists(), "no folder is made for nothing");
    }

    /// Some disks take shorter names than others: a file whose title one doesn't take goes under its own.
    #[test]
    fn a_name_the_disk_doesnt_take_leaves_the_file_its_own() {
        let library = library();
        let (file, folder) = (library.join("Bibles/7.sppres"), library.join("Deleted songs"));
        std::fs::write(&file, "words").unwrap();
        std::fs::create_dir(&folder).unwrap();
        move_under(&file, &folder, Some(&"a".repeat(LONGEST_NAME + 45)), "7", ".sppres").unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("7.sppres")).unwrap(), "words");
        // What is gone is said to be, not looked for under another name.
        let gone = move_under(&file, &folder, Some("Harbour"), "7", ".sppres").unwrap_err();
        assert_eq!(gone.kind(), ErrorKind::NotFound);
    }

    /// A file from elsewhere stays where it is, and so does all where the folder leads elsewhere.
    #[test]
    fn nothing_goes_into_the_library_or_out_of_it() {
        let library = library();
        let elsewhere = library.with_file_name("Downloads");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let download = elsewhere.join("app.zip");
        std::fs::write(&download, "words").unwrap();
        let stays = put_away(&download, Kind::Leftover, None, &library, &mut refuses).unwrap_err();
        assert_eq!(stays.refused, "no Trash here");
        assert!(stays.why.contains("it isn't in the library"), "{}", stays.why);
        assert!(download.is_file() && !library.join(FOLDER).exists());
        #[cfg(unix)]
        {
            let file = library.join("Bibles/rst.spbible");
            std::fs::write(&file, "words").unwrap();
            std::os::unix::fs::symlink(&elsewhere, library.join(FOLDER)).unwrap();
            assert!(put_away(&file, Kind::Bible, None, &library, &mut refuses).is_err());
            assert!(file.is_file());
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 1, "nothing went through the link");
        }
    }

    /// A folder goes whole, under its own name though it has a dot in it, and none goes into another.
    #[test]
    fn a_folder_goes_whole_and_never_into_one_there() {
        let library = library();
        for words in ["first", "second"] {
            let folder = library.join(".removing/Hymns No. 2 (removed songbook)");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("a.sppres"), words).unwrap();
            let went = put_away(&folder, Kind::Songbook, None, &library, &mut refuses).unwrap();
            assert!(matches!(went, Went::Aside(why) if why.contains("no Trash here")));
        }
        let read = |name: &str| std::fs::read_to_string(library.join(FOLDER).join("Songbooks").join(name)).unwrap();
        assert_eq!(read("Hymns No. 2 (removed songbook)/a.sppres"), "first");
        assert_eq!(read("Hymns No. 2 (removed songbook) 2/a.sppres"), "second");
    }
}
