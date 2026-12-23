//! Listing a folder with the time each file last changed in any way, which std's listing leaves
//! out, and asking the same of an open file.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO, FILE_LIST_DIRECTORY, FILE_STANDARD_INFO,
    FileBasicInfo, FileIdBothDirectoryInfo, FileStandardInfo, GetFileInformationByHandleEx,
    GetVolumeInformationByHandleW,
};

use crate::listing::{FileLook, FolderFile, entries_of, parts as dir_info};

const _: () = {
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset) == 0);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, LastWriteTime) == dir_info::MODIFIED);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, ChangeTime) == dir_info::CHANGED);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, EndOfFile) == dir_info::SIZE);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes) == dir_info::ATTRIBUTES);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength) == dir_info::NAME_BYTES);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, FileId) == dir_info::NUMBER);
    assert!(offset_of!(FILE_ID_BOTH_DIR_INFO, FileName) == dir_info::NAME);
};

/// Room for one answer, aligned as its entries are.
#[repr(C, align(8))]
struct Answer([u8; 64 * 1024]);

/// The name of the file system an open file or folder is on: `NTFS`, `exFAT`…
fn file_system_of(file: &File) -> io::Result<String> {
    let mut name = [0u16; 32];
    // SAFETY: `file` is an open handle for the whole call. The one answer asked for, the file
    // system's name, is written with its ending NUL into `name`, of the length given and borrowed
    // by nothing else; the others may be null.
    let asked = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if asked == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(name.split(|unit| *unit == 0).next().unwrap_or_default()))
}

/// Whether a listing of the folder `path` (its whole path, links followed) can be gone by: it is
/// on a disk of this computer whose file system keeps the time of every change. Over a network the
/// listing may be one kept from a moment ago, and FAT and exFAT keep no such time.
fn can_be_gone_by(path: &Path, file_system: &str) -> bool {
    let over_a_network = matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    );
    !over_a_network && matches!(file_system, "NTFS" | "ReFS")
}

/// Every file and folder in the folder at `path`, or why not all of them could be listed, or not
/// so that the listing can be gone by.
pub fn list_folder(path: &Path) -> io::Result<Vec<FolderFile>> {
    let folder =
        File::options().access_mode(FILE_LIST_DIRECTORY).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)?;
    if !can_be_gone_by(&std::fs::canonicalize(path)?, &file_system_of(&folder)?) {
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    let mut answer = Box::new(Answer([0; 64 * 1024]));
    let mut files = Vec::new();
    loop {
        // Nothing of the answer before can be read as part of this one.
        answer.0.fill(0);
        // SAFETY: `folder` is an open handle to a folder for the whole call. The answer is
        // written into `answer`, which is that many bytes, aligned to 8 as the entries must be,
        // borrowed by nothing else, and plain bytes, for which any value written is valid.
        let more = unsafe {
            GetFileInformationByHandleEx(
                folder.as_raw_handle(),
                FileIdBothDirectoryInfo,
                answer.0.as_mut_ptr().cast(),
                size_of::<Answer>() as u32,
            )
        };
        if more == 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) { Ok(files) } else { Err(error) };
        }
        let entries =
            entries_of(&answer.0).ok_or_else(|| io::Error::other("Windows' answer to a listing isn't whole"))?;
        files.extend(entries.into_iter().map(|(name, look, number)| FolderFile {
            name: OsString::from_wide(&name),
            look,
            number,
        }));
    }
}

/// How an open file is, as the file itself says it (its folder's listing may lag behind), and
/// how many names (hard links) it has.
pub fn look_at(file: &File) -> io::Result<(FileLook, u32)> {
    let (mut basic, mut standard) = (FILE_BASIC_INFO::default(), FILE_STANDARD_INFO::default());
    // SAFETY: `file` is an open handle for the whole call, and `basic` the structure this
    // question is answered with, of the size given, borrowed by nothing else.
    let asked = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&raw mut basic).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if asked == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above, with `standard`; Windows writes 0 or 1 into its two `bool`s.
    let asked = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&raw mut standard).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    if asked == 0 {
        return Err(io::Error::last_os_error());
    }
    let positive = |n: i64| u64::try_from(n).map_err(|_| io::Error::other("a time or size below 0"));
    let look = FileLook {
        size: positive(standard.EndOfFile)?,
        modified: positive(basic.LastWriteTime)?,
        changed: positive(basic.ChangeTime)?,
        attributes: basic.FileAttributes,
    };
    Ok((look, standard.NumberOfLinks))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look_in(folder: &Path, name: &str) -> FileLook {
        list_folder(folder).unwrap().into_iter().find(|file| file.name == name).unwrap().look
    }

    /// The listing names what std's does, through more than one answer, and says of each file what
    /// the file itself says; and a file written again at its old length with its old written
    /// time is told by its change time.
    #[test]
    fn a_folder_is_listed_with_the_time_each_file_last_changed() {
        let folder = std::env::temp_dir().join(format!("sp-winapi-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("a folder")).unwrap();
        for n in 0..1500 {
            std::fs::write(folder.join(format!("Песня {n:05} with a name of some length.txt")), vec![b'x'; n]).unwrap();
        }
        let mut names: Vec<OsString> = list_folder(&folder).unwrap().into_iter().map(|file| file.name).collect();
        names.retain(|name| name != "." && name != "..");
        let mut std_names: Vec<OsString> =
            std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        names.sort();
        std_names.sort();
        assert_eq!(names, std_names);
        assert!(!look_in(&folder, "a folder").is_plain());

        let name = "Песня 00042 with a name of some length.txt";
        let before = look_in(&folder, name);
        assert!(before.is_plain());
        assert_eq!((before.size, before.changed > 0), (42, true));
        assert_eq!(look_at(&File::open(folder.join(name)).unwrap()).unwrap(), (before, 1));
        let meta = std::fs::metadata(folder.join(name)).unwrap();
        assert_eq!(crate::system_time_of(before.modified), meta.modified().ok());

        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(folder.join(name), vec![b'y'; 42]).unwrap();
        File::options().write(true).open(folder.join(name)).unwrap().set_modified(meta.modified().unwrap()).unwrap();
        let after = look_in(&folder, name);
        assert_eq!((after.size, after.modified), (before.size, before.modified));
        assert_ne!(after.changed, before.changed);
        assert!(list_folder(&folder.join("gone")).is_err());
        assert_eq!(file_system_of(&File::open(folder.join(name)).unwrap()).unwrap(), "NTFS");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_a_listing_of_a_disk_here_that_keeps_change_times_is_gone_by() {
        let here = Path::new(r"\\?\C:\Users\a\Songs");
        assert!(can_be_gone_by(here, "NTFS") && can_be_gone_by(here, "ReFS"));
        for other in ["exFAT", "FAT32", "FAT", "", "ntfs-3g"] {
            assert!(!can_be_gone_by(here, other), "{other}");
        }
        for share in [r"\\?\UNC\server\share\Songs", r"\\server\share\Songs"] {
            assert!(!can_be_gone_by(Path::new(share), "NTFS"), "{share}");
        }
    }

    /// Says when the folder's listing tells of a change made in the ways it may lag behind: through
    /// a handle still open, and through a file's other name. Run by hand on a disk (the folder
    /// SP_LISTING_FOLDER names, on a network share or an exFAT disk, or the temporary folder's):
    /// `… --ignored --nocapture what_a_listing_tells`.
    #[test]
    #[ignore = "a look at the system, run by hand"]
    fn what_a_listing_tells_of_a_file_still_open_and_of_another_name() {
        use std::io::Write;
        let base = std::env::var_os("SP_LISTING_FOLDER").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
        let folder = base.join(format!("sp-listing-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, other) = (folder.join("song.txt"), folder.join("other name.txt"));
        let pause = || std::thread::sleep(std::time::Duration::from_millis(100));
        let write = |handle: &mut File, byte: u8| handle.write_all(&[byte; 42]).unwrap();
        std::fs::write(&file, [b'a'; 42]).unwrap();
        pause();
        let first = look_in(&folder, "song.txt");
        println!("{}: at first {first:?}", base.display());
        let mut before = first;
        let mut say = |what: &str| {
            let listed = look_in(&folder, "song.txt");
            let itself = File::open(&file).and_then(|file| look_at(&file));
            let after_opening = look_in(&folder, "song.txt");
            println!(
                "{what}: the listing {}; the file itself {}, {} names; the listing once the file was opened {}",
                if listed == before { "SAYS NOTHING" } else { "tells" },
                if itself.as_ref().is_ok_and(|(look, _)| *look == before) { "SAYS NOTHING" } else { "tells" },
                itself.as_ref().map_or(0, |(_, names)| *names),
                if after_opening == before { "SAYS NOTHING" } else { "tells" },
            );
            before = itself.map_or(after_opening, |(look, _)| look);
            pause();
        };
        let mut open = File::options().write(true).open(&file).unwrap();
        write(&mut open, b'b');
        say("written, its handle still open");
        open.sync_all().unwrap();
        say("then flushed (nothing new to tell)");
        drop(open);
        say("then closed (nothing new to tell)");
        match std::fs::hard_link(&file, &other) {
            Err(error) => println!("no second name here: {error}"),
            Ok(()) => {
                say("given a second name");
                std::fs::write(&other, [b'c'; 42]).unwrap();
                say("written through the second name");
                std::fs::remove_file(&other).unwrap();
                say("the second name deleted");
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
