//! Moving a file or folder to the Recycle Bin through the Shell's transfer source
//! (`ITransferSource::RecycleItem`), which only ever recycles. Not `IFileOperation`'s delete,
//! nor `SHFileOperationW`'s: they erase an item the Bin can't take (one on a network share, which
//! has no Bin, without asking; one larger than the Bin may hold behind a dialog that blocks until
//! someone answers it, which nobody may see). `RecycleItem` leaves such an item where it is and
//! says why.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, Prefix};

use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    BHID_Transfer, COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_PATH_NOT_FOUND_SRC, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND,
    COPYENGINE_E_RECYCLE_FORCE_NUKE, COPYENGINE_E_RECYCLE_PATH_TOO_LONG, COPYENGINE_E_RECYCLE_SIZE_TOO_BIG,
    COPYENGINE_E_SHARING_VIOLATION_SRC, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_NORMAL,
};
use windows::core::PCWSTR;

/// Moves the item at `path` (whole, its folder resolved) to the Recycle Bin.
pub fn to_recycle_bin(path: &Path) -> Result<(), String> {
    let name = shell_name(path).ok_or_else(|| format!("{} can't be named to the Shell as it is", path.display()))?;
    // Said with the path as the Shell reads it, without the `\\?\` a whole path starts with.
    let shown = String::from_utf16_lossy(name.strip_suffix(&[0]).unwrap_or(&name));
    let _com = Com::here()?;
    let said = |e: windows::core::Error| reason(&shown, &e);
    // SAFETY: COM is set up on this thread (`_com`, alive to the end of this function, after
    // every interface below is let go of). The known folder's id is a valid GUID that lives
    // for the program, and no access token is passed (the current user's Bin).
    let bin: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }.map_err(said)?;
    // SAFETY: `name` is a NUL-ended UTF-16 string that outlives the call; no bind context.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }.map_err(said)?;
    // SAFETY: `item` is a valid Shell item made just above.
    let folder = unsafe { item.GetParent() }.map_err(said)?;
    // SAFETY: `folder` is a valid Shell item and BHID_Transfer a valid GUID that lives for the
    // program; no bind context.
    let source: ITransferSource = unsafe { folder.BindToHandler(None, &BHID_Transfer) }.map_err(said)?;
    // SAFETY: the item, the Bin and the transfer source are valid interfaces made above.
    unsafe { source.RecycleItem(&item, &bin, TSF_NORMAL.0 as u32) }.map(drop).map_err(said)
}

/// COM set up on the calling thread for as long as it is held, if it wasn't already.
pub(super) struct Com {
    /// Whether this set it up (or added to its count), so it is to be balanced.
    begun: bool,
    _here: std::marker::PhantomData<*const ()>,
}

impl Com {
    pub(super) fn here() -> Result<Com, String> {
        // SAFETY: the reserved argument is none, as it must be. It sets up COM for the calling
        // thread only; a thread whose COM is set up as the other kind of apartment says so
        // (RPC_E_CHANGED_MODE), and COM is usable there as it is.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if result.is_ok() {
            Ok(Com { begun: true, _here: std::marker::PhantomData })
        } else if result == RPC_E_CHANGED_MODE {
            Ok(Com { begun: false, _here: std::marker::PhantomData })
        } else {
            Err(format!("Windows couldn't start COM ({})", windows::core::Error::from(result).message()))
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.begun {
            // SAFETY: balances the successful CoInitializeEx above, on the same thread (the
            // value is neither Send nor Sync, so it is dropped where it was made).
            unsafe { CoUninitialize() };
        }
    }
}

/// Why the Shell refused, in words: its copy engine's codes have none of their own in Windows'
/// message table.
fn reason(path: &str, error: &windows::core::Error) -> String {
    let code = error.code();
    let why = match code {
        COPYENGINE_E_RECYCLE_FORCE_NUKE => "the Recycle Bin is not available on this drive".to_owned(),
        COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => "it is too large for the Recycle Bin".to_owned(),
        COPYENGINE_E_RECYCLE_PATH_TOO_LONG => "its path is too long for the Recycle Bin".to_owned(),
        COPYENGINE_E_RECYCLE_BIN_NOT_FOUND => "the Recycle Bin could not be found".to_owned(),
        COPYENGINE_E_ACCESS_DENIED_SRC => "access is denied".to_owned(),
        COPYENGINE_E_SHARING_VIOLATION_SRC => "another program is using it".to_owned(),
        COPYENGINE_E_PATH_NOT_FOUND_SRC => "it can't be found".to_owned(),
        _ => error.message(),
    };
    format!("{path}: {why} ({:#010x})", code.0 as u32)
}

/// `path` (made whole, so usually `\\?\C:\…` or `\\?\UNC\…`) in the ordinary form the Shell
/// parses, NUL-ended, or `None` when that form could name a different item: a name ending in
/// a dot or a space (which ordinary parsing trims), one holding `:` (a stream) or another
/// character Windows keeps out of names, or a device's name (CON, NUL, COM1…).
fn shell_name(path: &Path) -> Option<Vec<u16>> {
    let mut parts = path.components();
    let mut out = std::ffi::OsString::new();
    let Some(Component::Prefix(prefix)) = parts.next() else { return None };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            // `C:` without the root would mean the current folder on C:.
            if parts.next() != Some(Component::RootDir) {
                return None;
            }
            out.push(format!("{}:\\", char::from(letter)));
        }
        Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => {
            let share_name = share.as_encoded_bytes();
            if !ordinary(host)
                || !ordinary(share)
                || share_name.eq_ignore_ascii_case(b"pipe")
                || share_name.eq_ignore_ascii_case(b"mailslot")
            {
                return None;
            }
            out.push("\\\\");
            out.push(host);
            out.push("\\");
            out.push(share);
        }
        _ => return None,
    }
    let mut after_name = false;
    for part in parts {
        match part {
            Component::RootDir => out.push("\\"),
            Component::Normal(name) if ordinary(name) && !device(name) => {
                if after_name {
                    out.push("\\");
                }
                out.push(name);
                after_name = true;
            }
            _ => return None,
        }
    }
    Some(out.encode_wide().chain(std::iter::once(0)).collect())
}

fn ordinary(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    !name.is_empty()
        && !matches!(name.last(), Some(b'.' | b' '))
        && !name.iter().any(|&b| matches!(b, 0..=31 | b'<' | b'>' | b':' | b'"' | b'/' | b'\\' | b'|' | b'?' | b'*'))
}

/// A DOS device's name, which stays one with an extension or spaces before the first dot.
fn device(name: &OsStr) -> bool {
    let stem = name.as_encoded_bytes().split(|&b| b == b'.').next().unwrap_or_default().trim_ascii_end();
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].iter().any(|device| stem.eq_ignore_ascii_case(device.as_bytes()))
        || (stem.len() > 3
            && (stem[..3].eq_ignore_ascii_case(b"COM") || stem[..3].eq_ignore_ascii_case(b"LPT"))
            // Windows takes the superscript digits ¹ ² ³ for these too.
            && matches!(&stem[3..], [b'1'..=b'9'] | b"\xc2\xb9" | b"\xc2\xb2" | b"\xc2\xb3"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(path: &str) -> Option<String> {
        shell_name(Path::new(path)).map(|wide| String::from_utf16_lossy(&wide[..wide.len() - 1]))
    }

    #[test]
    fn whole_paths_become_the_shells_ordinary_ones() {
        assert_eq!(
            named(r"\\?\C:\Users\sp\Songs\Amazing Grace.pro").as_deref(),
            Some(r"C:\Users\sp\Songs\Amazing Grace.pro")
        );
        assert_eq!(named(r"\\?\UNC\host\share\dir\file.txt").as_deref(), Some(r"\\host\share\dir\file.txt"));
        assert_eq!(named(r"C:\dir\file.txt").as_deref(), Some(r"C:\dir\file.txt"));
    }

    #[test]
    fn names_the_shell_would_read_otherwise_are_refused() {
        for path in [
            r"\\?\C:",
            r"\\?\C:\dir\file.txt.",
            r"\\?\C:\dir\file.txt ",
            r"\\?\C:\dir\file.txt:stream",
            r"\\?\C:\dir\NUL.txt",
            r"\\?\C:\dir\com1",
            r"\\?\UNC\host\pipe\name",
            r"\\?\pictures\file.txt",
        ] {
            assert_eq!(named(path), None, "{path}");
        }
    }

    /// Run by hand on Windows (`cargo test -p sp-winapi recycle -- --ignored`): it puts a file
    /// and a folder in this user's real Recycle Bin.
    #[test]
    #[ignore = "puts a file in this user's real Recycle Bin"]
    fn a_file_and_a_folder_go_to_the_real_recycle_bin() {
        let base = crate::test_folder::folder().canonicalize().unwrap();
        let file = base.join(format!("softpresenter-recycle-test-{}.txt", std::process::id()));
        std::fs::write(&file, "test").unwrap();
        to_recycle_bin(&file).unwrap();
        assert!(!file.exists(), "moved out of its folder");
        let folder = base.join(format!("softpresenter-recycle-test-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("inner")).unwrap();
        std::fs::write(folder.join("inner").join("a.txt"), "a").unwrap();
        to_recycle_bin(&folder).unwrap();
        assert!(!folder.exists(), "the folder moved whole");
        let missing = base.join("softpresenter-recycle-test-missing.txt");
        let said = to_recycle_bin(&missing).expect_err("a missing file is refused");
        eprintln!("a missing file: {said}");
    }
}
