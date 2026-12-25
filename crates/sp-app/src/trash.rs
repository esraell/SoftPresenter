//! Moving a file or folder to the Trash (the Recycle Bin on Windows) with each system's own
//! means: Foundation's file manager on a Mac, the Shell's transfer source on Windows, and the
//! freedesktop.org Trash specification written here on Linux, so a box without a desktop (the
//! Pi's Lite image has no GIO) has a Trash too.
//!
//! Nothing is ever erased instead: an item that can't go to the Trash stays where it is and the
//! caller is told why. What is in the library has another way out then (`put_away.rs`).

use std::path::{Component, Path, PathBuf};

/// Moves the file or folder at `path` to the Trash. A Mac's file manager does it without the
/// Finder, so it doesn't ask the operator anything, play the Trash sound or wait on the Finder;
/// what it costs is that the Finder offers no "Put Back" for an item moved so. On Windows an
/// item the Recycle Bin can't take (on a network share, or larger than the Bin may hold) stays
/// where it is: the Shell's delete would erase it, without asking or behind a dialog nobody sees.
pub fn to_trash(path: &Path) -> Result<(), String> {
    let path = full_path(path)?;
    // Testing aid: SOFTPRESENTER_TRASH_REFUSES=1 has the Trash take nothing, saying so as a Mac does.
    if crate::testing_aids::var_os("SOFTPRESENTER_TRASH_REFUSES").is_some() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!(
            "\u{201c}{name}\u{201d} couldn\u{2019}t be moved to the trash because you don\u{2019}t have permission to access it."
        ));
    }
    #[cfg(target_os = "macos")]
    {
        mac::to_trash(&path)
    }
    #[cfg(windows)]
    {
        sp_winapi::to_recycle_bin(&path)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        freedesktop::to_trash(&path)
    }
}

/// `path` made whole: its folder is resolved (links and all) and its own name kept, so a link is
/// moved itself rather than what it points to. A path ending in `..` is refused, as it would
/// name a different item once resolved.
fn full_path(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() || matches!(path.components().next_back(), Some(Component::ParentDir)) {
        return Err(format!("{} is not a file or folder's name", path.display()));
    }
    let whole = if path.is_relative() {
        std::env::current_dir().map_err(|e| format!("the current folder can't be read ({e})"))?.join(path)
    } else {
        path.to_owned()
    };
    let (Some(folder), Some(name)) = (whole.parent(), whole.file_name()) else {
        return Err(format!("{} is not a file or folder's name", path.display()));
    };
    let folder = folder.canonicalize().map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder.join(name))
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_foundation::{NSFileManager, NSURL};
    use std::path::Path;

    pub(super) fn to_trash(path: &Path) -> Result<(), String> {
        // Foundation's objects are let go of here, on threads that run no loop of their own.
        objc2::rc::autoreleasepool(|_| {
            let folder = path.symlink_metadata().is_ok_and(|meta| meta.is_dir());
            let url = if folder { NSURL::from_directory_path(path) } else { NSURL::from_file_path(path) };
            // A URL that names something else (bytes the file system keeps but a URL can't)
            // is refused rather than followed.
            let url = url
                .filter(|url| url.to_file_path().is_some_and(|named| named == path))
                .ok_or_else(|| format!("{} can't be named to the system", path.display()))?;
            NSFileManager::defaultManager()
                .trashItemAtURL_resultingItemURL_error(&url, None)
                .map_err(|error| {
                    // Its number is for the log: the words are the same for a file and for a Trash the
                    // app may not use.
                    let refused = format!("the Trash refused a file: {} {}", error.domain(), error.code());
                    crate::applog::event("trash", &refused);
                    error.localizedDescription().to_string()
                })
        })
    }
}

/// The freedesktop.org Trash specification, version 1.0: an item on the same file system as the
/// user's own Trash goes there; one elsewhere goes to that file system's own Trash, or the
/// user's when that can't be written.
#[cfg(all(unix, not(target_os = "macos")))]
mod freedesktop {
    use std::fs::{DirBuilder, OpenOptions};
    use std::io::{ErrorKind, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    use std::path::{Component, Path, PathBuf};

    /// What went wrong, and with which file.
    pub(super) struct Failed(PathBuf, std::io::Error);

    impl Failed {
        fn said(&self) -> String {
            format!("{}: {}", self.0.display(), self.1)
        }
    }

    pub(super) fn to_trash(path: &Path) -> Result<(), String> {
        let home = home_trash().ok_or("neither XDG_DATA_HOME nor HOME says where the Trash is")?;
        let uid = nix::unistd::getuid().as_raw();
        let when = crate::when::now().strftime("%Y-%m-%dT%H:%M:%S").to_string();
        trash_in(path, &home, uid, &when).map_err(|failed| failed.said())
    }

    /// `$XDG_DATA_HOME/Trash`, or `~/.local/share/Trash`.
    fn home_trash() -> Option<PathBuf> {
        let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        set("XDG_DATA_HOME")
            .map(|data| data.join("Trash"))
            .or_else(|| set("HOME").map(|home| home.join(".local/share/Trash")))
    }

    /// Moves `path` (whole) to a Trash: `home` (the user's own) when it is on the same file
    /// system, else that file system's own, `when` being the local time it goes.
    pub(super) fn trash_in(path: &Path, home: &Path, uid: u32, when: &str) -> Result<(), Failed> {
        let device = path.symlink_metadata().map_err(|e| Failed(path.to_owned(), e))?.dev();
        if device == device_of(home).map_err(|e| Failed(home.to_owned(), e))? {
            return move_into(path, home, None, when);
        }
        let top = top_of(path, device);
        match into_volume_trash(path, &top, uid, when) {
            // A file system whose top can't be written: the user's own Trash, as the
            // specification allows (copied there, as it can't be renamed across).
            Err(Failed(_, e)) if e.kind() == ErrorKind::PermissionDenied => move_into(path, home, None, when),
            done => done,
        }
    }

    /// The device of `path`, or of the nearest folder above it that exists (the user's Trash
    /// may not be made yet).
    fn device_of(path: &Path) -> std::io::Result<u64> {
        let mut at = path;
        loop {
            match at.metadata() {
                Ok(meta) => return Ok(meta.dev()),
                Err(e) if e.kind() == ErrorKind::NotFound => match at.parent() {
                    Some(up) => at = up,
                    None => return Err(e),
                },
                Err(e) => return Err(e),
            }
        }
    }

    /// The top folder of the file system `path` is on (whose device is `device`): the highest
    /// folder above it on the same device.
    fn top_of(path: &Path, device: u64) -> PathBuf {
        let mut top = path.parent().unwrap_or(Path::new("/"));
        while let Some(up) = top.parent() {
            if up.metadata().map(|meta| meta.dev()).ok() != Some(device) {
                break;
            }
            top = up;
        }
        top.to_owned()
    }

    /// `$top/.Trash/$uid` when the administrator made `$top/.Trash` (a real folder, sticky) and
    /// it holds one for this user; else `$top/.Trash-$uid`, made if need be.
    fn into_volume_trash(path: &Path, top: &Path, uid: u32, when: &str) -> Result<(), Failed> {
        let shared = top.join(".Trash");
        let shared_ok =
            shared.symlink_metadata().is_ok_and(|meta| meta.is_dir() && meta.permissions().mode() & 0o1000 != 0);
        if shared_ok {
            let own = shared.join(uid.to_string());
            if own.is_dir() {
                return move_into(path, &own, Some(top), when);
            }
        }
        let own = top.join(format!(".Trash-{uid}"));
        if !own.is_dir() {
            DirBuilder::new().mode(0o700).create(&own).map_err(|e| Failed(own.clone(), e))?;
        }
        move_into(path, &own, Some(top), when)
    }

    /// Moves `path` into the Trash folder `trash`: first a note of where it was and when, in
    /// `info/`, under a name no other item there has, then the item itself into `files/` under
    /// that name. `top`, for a file system's own Trash, is what the note's path is written from.
    fn move_into(path: &Path, trash: &Path, top: Option<&Path>, when: &str) -> Result<(), Failed> {
        let written = match top {
            Some(top) => path.strip_prefix(top).ok().filter(|rest| !rest.as_os_str().is_empty()).ok_or_else(|| {
                Failed(path.to_owned(), std::io::Error::new(ErrorKind::InvalidInput, "not below its file system's top"))
            })?,
            None => path,
        };
        let note = format!("[Trash Info]\nPath={}\nDeletionDate={when}\n", encoded(written));
        let files = trash.join("files");
        let info = trash.join("info");
        for folder in [&files, &info] {
            DirBuilder::new().recursive(true).mode(0o700).create(folder).map_err(|e| Failed(folder.clone(), e))?;
        }
        let name = path.file_name().ok_or_else(|| {
            Failed(path.to_owned(), std::io::Error::new(ErrorKind::InvalidInput, "has no name of its own"))
        })?;
        let mut count = 0usize;
        loop {
            count += 1;
            let mut in_trash = name.to_owned();
            if count > 1 {
                in_trash.push(format!(".{count}"));
            }
            let mut note_name = in_trash.clone();
            note_name.push(".trashinfo");
            let note_path = info.join(note_name);
            // Made only if no note has the name, so two items of one name never share it.
            match OpenOptions::new().write(true).create_new(true).open(&note_path) {
                Ok(mut file) => file.write_all(note.as_bytes()).map_err(|e| Failed(note_path.clone(), e))?,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(Failed(note_path, e)),
            }
            match move_item(path, &files.join(&in_trash)) {
                Ok(()) => return Ok(()),
                Err(failed) => {
                    let _ = std::fs::remove_file(&note_path);
                    if failed.1.kind() != ErrorKind::AlreadyExists {
                        return Err(failed);
                    }
                }
            }
        }
    }

    /// Moves `from` to `to`, where nothing may be yet: a place is held there first (an empty
    /// file or folder, which the rename then takes the place of), so nothing is ever written
    /// over. Across file systems the item is copied, then removed.
    fn move_item(from: &Path, to: &Path) -> Result<(), Failed> {
        let kind = from.symlink_metadata().map_err(|e| Failed(from.to_owned(), e))?.file_type();
        let held = if kind.is_dir() {
            std::fs::create_dir(to)
        } else {
            OpenOptions::new().write(true).create_new(true).open(to).map(drop)
        };
        held.map_err(|e| Failed(to.to_owned(), e))?;
        let Err(e) = std::fs::rename(from, to) else { return Ok(()) };
        if e.kind() != ErrorKind::CrossesDevices || kind.is_symlink() {
            let _ = if kind.is_dir() { std::fs::remove_dir(to) } else { std::fs::remove_file(to) };
            return Err(Failed(from.to_owned(), e));
        }
        if kind.is_dir() {
            copy_folder(from, to)?;
            std::fs::remove_dir_all(from).map_err(|e| Failed(from.to_owned(), e))
        } else {
            std::fs::copy(from, to).map_err(|e| Failed(from.to_owned(), e))?;
            std::fs::remove_file(from).map_err(|e| Failed(from.to_owned(), e))
        }
    }

    /// Copies the folder `from` into `to` (made already), links as links.
    fn copy_folder(from: &Path, to: &Path) -> Result<(), Failed> {
        for entry in std::fs::read_dir(from).map_err(|e| Failed(from.to_owned(), e))? {
            let entry = entry.map_err(|e| Failed(from.to_owned(), e))?;
            let (source, target) = (entry.path(), to.join(entry.file_name()));
            let kind = entry.file_type().map_err(|e| Failed(source.clone(), e))?;
            if kind.is_dir() {
                std::fs::create_dir(&target).map_err(|e| Failed(target.clone(), e))?;
                copy_folder(&source, &target)?;
            } else if kind.is_symlink() {
                let link = std::fs::read_link(&source).map_err(|e| Failed(source.clone(), e))?;
                std::os::unix::fs::symlink(link, &target).map_err(|e| Failed(target.clone(), e))?;
            } else {
                std::fs::copy(&source, &target).map_err(|e| Failed(source.clone(), e))?;
            }
        }
        Ok(())
    }

    /// `path` as the note writes it: each name percent-encoded, all but letters, digits and
    /// `-_.~`, byte by byte (so a name that isn't UTF-8 is kept exactly), joined by `/`.
    pub(super) fn encoded(path: &Path) -> String {
        let mut out = String::new();
        for (index, part) in path.components().enumerate() {
            match part {
                Component::RootDir => out.push('/'),
                Component::Normal(name) => {
                    if index > 0 && !out.ends_with('/') {
                        out.push('/');
                    }
                    for &byte in name.as_bytes() {
                        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                            out.push(char::from(byte));
                        } else {
                            out.push_str(&format!("%{byte:02X}"));
                        }
                    }
                }
                Component::CurDir | Component::ParentDir | Component::Prefix(_) => {}
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn folder(name: &str) -> PathBuf {
            let at = crate::test_folder::folder().join(format!("sp-trash-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).unwrap();
            at.canonicalize().unwrap()
        }

        const WHEN: &str = "2026-12-16T15:04:05";

        #[test]
        fn names_are_written_percent_encoded_byte_by_byte() {
            assert_eq!(encoded(Path::new("/home/sp/Songs/Amazing Grace.pro")), "/home/sp/Songs/Amazing%20Grace.pro");
            assert_eq!(encoded(Path::new("/a b/ü%.txt")), "/a%20b/%C3%BC%25.txt");
            assert_eq!(encoded(Path::new("Songs/x")), "Songs/x");
            let odd = std::ffi::OsStr::from_bytes(b"/tmp/\xff.pro");
            assert_eq!(encoded(Path::new(odd)), "/tmp/%FF.pro");
        }

        #[test]
        fn a_file_goes_to_the_users_trash_with_a_note_of_where_it_was() {
            let at = folder("file");
            let home = at.join("Trash");
            let file = at.join("Amazing Grace.pro");
            std::fs::write(&file, "words").unwrap();
            trash_in(&file, &home, 1000, WHEN).map_err(|f| f.said()).unwrap();
            assert!(!file.exists(), "moved");
            assert_eq!(std::fs::read_to_string(home.join("files/Amazing Grace.pro")).unwrap(), "words");
            let note = std::fs::read_to_string(home.join("info/Amazing Grace.pro.trashinfo")).unwrap();
            assert_eq!(
                note,
                format!("[Trash Info]\nPath={}\nDeletionDate={WHEN}\n", encoded(&file)),
                "the note the specification asks for"
            );
            let mode = std::fs::metadata(home.join("files")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "the Trash is the user's alone");
            let _ = std::fs::remove_dir_all(&at);
        }

        #[test]
        fn a_second_item_of_one_name_gets_a_name_of_its_own() {
            let at = folder("twice");
            let home = at.join("Trash");
            for words in ["first", "second"] {
                let file = at.join("song.pro");
                std::fs::write(&file, words).unwrap();
                trash_in(&file, &home, 1000, WHEN).map_err(|f| f.said()).unwrap();
            }
            assert_eq!(std::fs::read_to_string(home.join("files/song.pro")).unwrap(), "first");
            assert_eq!(std::fs::read_to_string(home.join("files/song.pro.2")).unwrap(), "second");
            assert!(home.join("info/song.pro.2.trashinfo").is_file());
            let _ = std::fs::remove_dir_all(&at);
        }

        #[test]
        fn a_folder_goes_whole_and_a_link_goes_as_a_link() {
            let at = folder("folder");
            let home = at.join("Trash");
            let book = at.join("Songbook");
            std::fs::create_dir_all(book.join("inner")).unwrap();
            std::fs::write(book.join("inner/a.pro"), "a").unwrap();
            trash_in(&book, &home, 1000, WHEN).map_err(|f| f.said()).unwrap();
            assert!(!book.exists());
            assert_eq!(std::fs::read_to_string(home.join("files/Songbook/inner/a.pro")).unwrap(), "a");

            let target = at.join("kept.pro");
            std::fs::write(&target, "kept").unwrap();
            let link = at.join("link.pro");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            trash_in(&link, &home, 1000, WHEN).map_err(|f| f.said()).unwrap();
            assert!(target.is_file(), "what the link points to stays");
            assert!(home.join("files/link.pro").symlink_metadata().unwrap().file_type().is_symlink());
            let _ = std::fs::remove_dir_all(&at);
        }

        #[test]
        fn a_missing_item_is_said_and_nothing_is_left_behind() {
            let at = folder("missing");
            let home = at.join("Trash");
            let gone = at.join("gone.pro");
            let failed = trash_in(&gone, &home, 1000, WHEN).expect_err("refused");
            assert!(failed.said().contains("gone.pro"), "{}", failed.said());
            assert!(!home.join("info/gone.pro.trashinfo").exists());
            let _ = std::fs::remove_dir_all(&at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_ending_in_parent_or_with_a_missing_folder_is_refused() {
        assert!(full_path(Path::new("")).is_err());
        assert!(full_path(Path::new("/tmp/..")).is_err());
        assert!(full_path(Path::new("/no such folder here/x.pro")).is_err());
        let whole = full_path(Path::new("x.pro")).unwrap();
        assert!(whole.is_absolute() && whole.ends_with("x.pro"));
    }

    /// Run by hand on each system (`cargo test -p sp-app trash -- --ignored`): it puts a file in
    /// this user's real Trash, then takes it out of the Trash again where it can find it.
    #[test]
    #[ignore = "puts a file in this user's real Trash"]
    fn a_file_goes_to_the_real_trash() {
        // In the home folder where there is one, so it goes to the user's own Trash.
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let base = home.clone().unwrap_or_else(crate::test_folder::folder);
        let name = format!("softpresenter-trash-test-{}.txt", std::process::id());
        let file = base.join(&name);
        std::fs::write(&file, "test").unwrap();
        to_trash(&file).unwrap();
        assert!(!file.exists(), "moved out of its folder");
        let folder = base.join(format!("softpresenter-trash-test-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("inner")).unwrap();
        std::fs::write(folder.join("inner/a.txt"), "a").unwrap();
        to_trash(&folder).unwrap();
        assert!(!folder.exists(), "the folder moved whole");
        let Some(home) = home else { return };
        for trash in [home.join(".Trash"), home.join(".local/share/Trash/files")] {
            for gone in [name.clone(), format!("softpresenter-trash-test-{}", std::process::id())] {
                let in_trash = trash.join(&gone);
                if in_trash.exists() {
                    eprintln!("found in the Trash: {}", in_trash.display());
                    let _ = std::fs::remove_file(&in_trash).or_else(|_| std::fs::remove_dir_all(&in_trash));
                    let _ = std::fs::remove_file(home.join(format!(".local/share/Trash/info/{gone}.trashinfo")));
                }
            }
        }
    }
}
