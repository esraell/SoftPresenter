//! What the readers of a library kept as a folder share: its files, found within limits, and what in
//! it isn't read. A link isn't followed, a hidden file is passed over, and a file kept only in the
//! cloud is told apart, as opening it would fetch it.

use std::path::{Path, PathBuf};

use sp_model::NoWords;
use sp_model::carried::{CarriedSong, LeftBehind, LeftKind};

use super::marked_song::title_of;
use super::{Why, file_name};
use crate::find_songs::{Marks, marks};

/// How many folders deep a library is looked through, and the most files and folders looked at.
const DEEPEST: usize = 8;
const MOST_LOOKED_AT: usize = 100_000;

/// Whether a folder may be one library: not a drive's first folder, nor the person's own.
pub(super) fn may_be_library(path: &Path) -> bool {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    path.parent().is_some_and(|parent| !parent.as_os_str().is_empty()) && home.is_none_or(|home| home != path)
}

/// A folder that is no link to one.
pub(super) fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// What a folder holds, but for hidden files; nothing for one that can't be looked in.
pub(super) fn entries(folder: &Path) -> impl Iterator<Item = std::fs::DirEntry> + use<> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|entry| !entry.file_name().to_string_lossy().starts_with('.') && !marks(entry).hidden)
}

/// A folder, or a file; never a link.
pub(super) fn is_kind(entry: &std::fs::DirEntry, folder: bool) -> bool {
    entry.file_type().is_ok_and(|kind| if folder { kind.is_dir() } else { kind.is_file() })
}

/// The folder or file of this name in `path`, in any case; never a link. (On a disk that tells
/// capitals apart there may be several: then the one written just so.)
pub(super) fn child(path: &Path, name: &str, folder: bool) -> Option<std::fs::DirEntry> {
    let entries = std::fs::read_dir(path).ok()?.flatten();
    let named = entries.filter(|entry| entry.file_name().eq_ignore_ascii_case(name) && is_kind(entry, folder));
    named.max_by_key(|entry| entry.file_name() == name)
}

/// A file of the library.
pub(super) struct File {
    pub path: PathBuf,
    /// Its place in the folder looked through, with `/` between its parts on every system.
    pub key: String,
    /// The folders it is in there, the outermost first.
    pub folders: Vec<String>,
    /// It is only in the cloud.
    pub cloud: bool,
}

/// The files in a folder and the folders in it, each folder's by name, and at most `most` of
/// them; those past that, and folders too deep or not to be looked in, are counted in `left`.
/// None once `until` says to stop. An error when the folder itself can't be looked in, or is gone.
/// `marks`: what the system says of each (tests say of one that it is only in the cloud, which nothing on
/// this computer can make).
pub(super) fn files_in(
    root: &Path,
    most: usize,
    until: &dyn Fn() -> bool,
    left: &mut Vec<LeftBehind>,
    marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
) -> Result<Vec<File>, Why> {
    let mut files = Vec::new();
    let mut looked_at = 0;
    let mut cut = 0;
    let mut folders: Vec<(PathBuf, Vec<String>)> = vec![(root.to_owned(), Vec::new())];
    while let Some((folder, inside)) = folders.pop() {
        let mut found = Vec::new();
        // (A folder that can't be looked in is one entry that can't be read.)
        let (entries, unread) = match std::fs::read_dir(&folder) {
            Ok(entries) => (Some(entries), None),
            Err(error) => (None, Some(Err(error))),
        };
        for entry in entries.into_iter().flatten().chain(unread) {
            if until() {
                return Ok(Vec::new());
            }
            let Ok(entry) = entry else {
                still_there(root)?;
                add(left, unknown(&folder));
                break;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let marks = marks(&entry);
            if name.starts_with('.') || marks.hidden {
                continue;
            }
            if looked_at >= MOST_LOOKED_AT {
                cut += 1;
                break;
            }
            looked_at += 1;
            found.push((name, entry, marks));
        }
        found.sort_by(|(one, ..), (other, ..)| one.cmp(other));
        let mut deeper = Vec::new();
        for (name, entry, marks) in found {
            if is_kind(&entry, true) && marks.cloud {
                // Looking in it would fetch its list.
                add(left, unknown(&entry.path()));
            } else if is_kind(&entry, true) {
                if inside.len() >= DEEPEST {
                    cut += 1;
                } else {
                    deeper.push((entry.path(), [inside.as_slice(), &[name]].concat()));
                }
            } else if !is_kind(&entry, false) {
                add(left, unknown(&entry.path()));
            } else if files.len() >= most {
                cut += 1;
            } else {
                files.push(File {
                    path: entry.path(),
                    key: [inside.as_slice(), &[name]].concat().join("/"),
                    folders: inside.clone(),
                    cloud: marks.cloud,
                });
            }
        }
        folders.extend(deeper.into_iter().rev());
    }
    if cut > 0 {
        add(left, LeftBehind { kind: LeftKind::Cut, count: cut, names: Vec::new() });
    }
    Ok(files)
}

/// An error when a library's folder can't be looked in any more: its drive was taken out, say. What
/// it had is then not told file by file as missing.
pub(super) fn still_there(root: &Path) -> Result<(), Why> {
    std::fs::read_dir(root).map(|_| ()).map_err(|error| Why::System(error.to_string()))
}

/// A song whose file can't be read, by its file's name.
pub(super) fn no_words(file: &File, why: NoWords) -> CarriedSong {
    CarriedSong {
        key: file.key.clone(),
        library: None,
        title: title_of(&file.path),
        song: Err(why),
        behind: Vec::new(),
        boxes: Vec::new(),
        wordless: Vec::new(),
        left: Vec::new(),
    }
}

/// A file or folder that isn't read, by its name.
pub(super) fn unknown(path: &Path) -> LeftBehind {
    LeftBehind { kind: LeftKind::Unknown, count: 1, names: vec![file_name(path)] }
}

/// Adds to the count of a kind, with the first few names.
pub(crate) fn add(all: &mut Vec<LeftBehind>, more: LeftBehind) {
    const NAMES: usize = 5;
    let Some(kind) = all.iter_mut().find(|kind| kind.kind == more.kind) else {
        all.push(more);
        return;
    };
    kind.count += more.count;
    for name in more.names {
        if kind.names.len() < NAMES && !kind.names.contains(&name) {
            kind.names.push(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;

    #[test]
    fn a_drive_and_the_persons_own_folder_are_not_one_library() {
        let first = if cfg!(windows) { "C:\\" } else { "/" };
        assert!(!may_be_library(Path::new(first)) && !may_be_library(Path::new("")));
        let own = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        if let Some(own) = own {
            assert!(!may_be_library(&own) && may_be_library(&own.join("Songs")));
        }
    }

    fn found(
        root: &Path,
        until: &dyn Fn() -> bool,
        marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
    ) -> (Vec<String>, Vec<LeftBehind>) {
        let mut left = Vec::new();
        let files = files_in(root, 100, until, &mut left, marks).unwrap();
        (files.into_iter().map(|file| file.key).collect(), left)
    }

    #[test]
    fn a_folder_only_in_the_cloud_is_not_looked_in_and_one_too_deep_is_cut() {
        let tree = Tree::new("library-folder");
        tree.write("Here/One", b"1");
        tree.write("Cloud/Two", b"2");
        tree.write(&format!("{}Three", "Deep/".repeat(DEEPEST + 1)), b"3");
        let marks = |entry: &std::fs::DirEntry| Marks { hidden: false, cloud: entry.file_name() == "Cloud" };
        let (files, left) = found(&tree.0, &|| false, &marks);
        assert_eq!(files, ["Here/One"]);
        let kind = |kind, names: &[&str]| LeftBehind {
            kind,
            count: 1,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        };
        assert_eq!(left, [kind(LeftKind::Unknown, &["Cloud"]), kind(LeftKind::Cut, &[])]);
    }

    #[test]
    fn a_stop_is_asked_for_at_each_file_listed_and_a_folder_that_is_gone_says_so() {
        let tree = Tree::new("library-folder-stop");
        for at in 0..20 {
            tree.write(&format!("{at}"), b"1");
        }
        let looked = std::cell::Cell::new(0);
        let marks = |_: &std::fs::DirEntry| {
            looked.set(looked.get() + 1);
            Marks { hidden: false, cloud: false }
        };
        let (files, _) = found(&tree.0, &|| looked.get() == 3, &marks);
        assert!(files.is_empty());
        assert_eq!(looked.get(), 3);
        let gone = files_in(&tree.0.join("gone"), 100, &|| false, &mut Vec::new(), &marks);
        assert!(matches!(gone.err(), Some(Why::System(_))));
    }
}
