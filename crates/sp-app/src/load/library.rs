//! The readers of other programs' whole libraries: one list, so a search finds every kind the same
//! way and an import reads each the same way. A library is a file, or a folder.

use std::path::{Path, PathBuf};

use sp_model::carried::Carried;

use super::{Refused, Why, file_name, song_pair};
use crate::i18n::tf;

type ReadEach = fn(&Path, &dyn Fn() -> bool, &mut dyn FnMut(Carried)) -> Result<(), Refused>;

/// One kind of library.
struct Reader {
    /// It is a folder, not a file.
    folder: bool,
    /// Tells it by names and a few first bytes; false when it isn't sure.
    is_one: fn(&Path) -> bool,
    /// Hands over what is in it, until it is told to stop. A folder's looks as deep and at as many
    /// files as a search does at most, follows no link, and opens no file kept in the cloud.
    read_each: ReadEach,
}

const READERS: &[Reader] = &[
    Reader { folder: false, is_one: song_pair::is_library, read_each: song_pair::read_each },
    #[cfg(test)]
    Reader { folder: true, is_one: made_up::is_one, read_each: made_up::read_each },
];

/// True for a folder that is one library as a whole, so the files in it aren't songs by
/// themselves. Never a whole drive, nor a home folder or what holds it, whatever is in it.
pub fn is_folder(folder: &Path) -> bool {
    let is_one = |reader: &Reader| reader.folder && (reader.is_one)(folder);
    READERS.iter().any(is_one) && !holds_too_much(folder, home().as_deref())
}

/// Everything in the library this file or folder is, handed to `each` as it is read.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let folder = path.is_dir();
    match READERS.iter().find(|reader| reader.folder == folder && (reader.is_one)(path)) {
        Some(reader) => (reader.read_each)(path, until, each),
        // One of the pair is gone, or can't be reached: its reader says which.
        None if song_pair::is_one(path) => song_pair::read_each(path, until, each),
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
    use sp_model::carried::{Carried, CarriedSong};

    use super::Refused;

    pub const LIST: &str = "library.made-up";
    /// In front of the title of a song that is only in the cloud.
    pub const CLOUD: &str = "cloud:";

    pub fn is_one(folder: &Path) -> bool {
        folder.join(LIST).is_file()
    }

    pub fn read_each(folder: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
        for line in std::fs::read_to_string(folder.join(LIST)).unwrap().lines() {
            if until() {
                return Ok(());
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
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
