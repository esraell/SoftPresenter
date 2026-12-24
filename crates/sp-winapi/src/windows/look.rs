//! Asking a file itself how it is, with the time it last changed in any way, which std leaves out.
//! Not its folder's listing: that doesn't tell of a file a program has written and still holds
//! open.

use std::fs::File;
use std::io;
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, Prefix};
use std::ptr::null_mut;

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FileBasicInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    GetVolumeInformationByHandleW,
};

use crate::look::FileLook;

/// The file or folder at `path`, a link itself, opened only to be asked about: none of its words
/// can be read, and none are fetched from the cloud. Virus protection didn't look into it for
/// this: 10,000 files never opened before took 60 ms, where opening each to read it took 3 ms.
fn to_ask(path: &Path) -> io::Result<File> {
    File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// How the file at `path` is, as the file itself says it, its words not opened.
pub fn look_of(path: &Path) -> io::Result<FileLook> {
    look_at(&to_ask(path)?)
}

/// How an open file is, as the file itself says it.
pub fn look_at(file: &File) -> io::Result<FileLook> {
    let (mut basic, mut whole) = (FILE_BASIC_INFO::default(), BY_HANDLE_FILE_INFORMATION::default());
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
    // SAFETY: as above, with `whole`, the structure this call fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut whole) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let positive = |n: i64| u64::try_from(n).map_err(|_| io::Error::other("a time below 0"));
    let both = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
    Ok(FileLook {
        size: both(whole.nFileSizeHigh, whole.nFileSizeLow),
        modified: positive(basic.LastWriteTime)?,
        changed: positive(basic.ChangeTime)?,
        attributes: basic.FileAttributes,
        names: whole.nNumberOfLinks,
        number: both(whole.nFileIndexHigh, whole.nFileIndexLow),
    })
}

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

/// Whether the looks of the files in the folder at `path` tell of every change: it is on a disk of
/// this computer whose file system keeps change times. Over a network what a file says of itself
/// may be from a moment ago, and FAT and exFAT keep no such time.
pub fn tells_of_changes(path: &Path) -> io::Result<bool> {
    let whole = std::fs::canonicalize(path)?;
    Ok(can_tell(&whole, &file_system_of(&to_ask(&whole)?)?))
}

/// [`tells_of_changes`] of a whole path, links and mapped drives followed.
fn can_tell(path: &Path, file_system: &str) -> bool {
    let over_a_network = matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    );
    !over_a_network && matches!(file_system, "NTFS" | "ReFS")
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};

    use super::*;

    /// Every change is told, at once: written, time after time, through a handle still open, written again at the old
    /// length with the old written time put back, given a second name, written through that.
    #[test]
    fn a_file_asked_itself_tells_of_every_change_at_once() {
        let folder = crate::test_folder::folder().join(format!("sp-winapi-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        assert!(tells_of_changes(&folder).unwrap());
        assert!(tells_of_changes(&folder.join("gone")).is_err() && look_of(&folder.join("gone")).is_err());
        assert!(!look_of(&folder).unwrap().is_plain());
        let (file, other) = (folder.join("Песня.txt"), folder.join("other name.txt"));
        let pause = || std::thread::sleep(std::time::Duration::from_millis(50));

        std::fs::write(&file, [b'a'; 42]).unwrap();
        let first = look_of(&file).unwrap();
        assert!(first.is_plain() && first.size == 42 && first.changed > 0);
        assert_eq!(look_at(&File::open(&file).unwrap()).unwrap(), first, "read or only asked about");
        let written = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(crate::system_time_of(first.modified), Some(written));

        pause();
        let mut held = File::options().write(true).open(&file).unwrap();
        let mut open = first;
        for byte in *b"bcd" {
            held.seek(SeekFrom::Start(0)).unwrap();
            held.write_all(&[byte; 42]).unwrap();
            let now = look_of(&file).unwrap();
            assert!(now.changed > open.changed && now.size == 42, "still open: {open:?}, {now:?}");
            open = now;
            pause();
        }
        held.set_modified(written).unwrap();
        drop(held);
        let put_back = look_of(&file).unwrap();
        assert_eq!((put_back.size, put_back.modified, put_back.number), (42, first.modified, first.number));
        assert!(put_back.changed > open.changed, "{open:?}, {put_back:?}");

        pause();
        std::fs::hard_link(&file, &other).unwrap();
        let named = look_of(&file).unwrap();
        assert!(!named.is_plain() && named.names == 2);
        pause();
        std::fs::write(&other, [b'c'; 42]).unwrap();
        assert!(look_of(&file).unwrap().changed > named.changed);
        std::fs::remove_file(&other).unwrap();
        // Another file has another number.
        std::fs::write(&other, [b'a'; 42]).unwrap();
        assert_ne!(look_of(&other).unwrap().number, first.number);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_a_disk_here_that_keeps_change_times_tells_of_every_change() {
        let here = Path::new(r"\\?\C:\Users\a\Songs");
        assert!(can_tell(here, "NTFS") && can_tell(here, "ReFS"));
        for other in ["exFAT", "FAT32", "FAT", ""] {
            assert!(!can_tell(here, other), "{other}");
        }
        for share in [r"\\?\UNC\server\share\Songs", r"\\server\share\Songs"] {
            assert!(!can_tell(Path::new(share), "NTFS"), "{share}");
        }
    }
}
