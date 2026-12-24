//! What the readers of a library kept as a folder share: its files, found within limits, and what in
//! it isn't read. A link isn't followed, a hidden file is passed over, and a file kept only in the
//! cloud is told apart, as opening it would fetch it.

use std::path::{Path, PathBuf};

use sp_model::NoWords;
use sp_model::carried::{CarriedSong, LeftBehind, LeftKind};

use super::file_name;
use super::marked_song::title_of;
use crate::find_songs::marks;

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
pub(super) fn files_in(root: &Path, most: usize, until: &dyn Fn() -> bool, left: &mut Vec<LeftBehind>) -> Vec<File> {
    let mut files = Vec::new();
    let mut looked_at = 0;
    let mut cut = 0;
    let mut folders: Vec<(PathBuf, Vec<String>)> = vec![(root.to_owned(), Vec::new())];
    while let Some((folder, inside)) = folders.pop() {
        if until() {
            break;
        }
        if std::fs::read_dir(&folder).is_err() {
            add(left, unknown(&folder));
            continue;
        }
        let mut found: Vec<std::fs::DirEntry> = entries(&folder).take(MOST_LOOKED_AT - looked_at + 1).collect();
        if found.len() > MOST_LOOKED_AT - looked_at {
            found.pop();
            cut += 1;
        }
        looked_at += found.len();
        found.sort_by_key(std::fs::DirEntry::file_name);
        let mut deeper = Vec::new();
        for entry in found {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_kind(&entry, true) {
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
                    cloud: marks(&entry).cloud,
                });
            }
        }
        folders.extend(deeper.into_iter().rev());
    }
    if cut > 0 {
        add(left, LeftBehind { kind: LeftKind::Cut, count: cut, names: Vec::new() });
    }
    files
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
pub(super) fn add(all: &mut Vec<LeftBehind>, more: LeftBehind) {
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

    #[test]
    fn a_drive_and_the_persons_own_folder_are_not_one_library() {
        let first = if cfg!(windows) { "C:\\" } else { "/" };
        assert!(!may_be_library(Path::new(first)) && !may_be_library(Path::new("")));
        let own = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        if let Some(own) = own {
            assert!(!may_be_library(&own) && may_be_library(&own.join("Songs")));
        }
    }
}
