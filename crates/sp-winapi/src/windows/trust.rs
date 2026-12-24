//! Whether a program or library carries an Authenticode signature Windows trusts, and whose it
//! is: the app's updater checks each program and library of a new version with it before
//! putting it in. Also a program's own version, as its version resource gives it.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CERT_E_REVOCATION_FAILURE, CERT_E_REVOKED, CRYPT_E_NO_REVOCATION_CHECK, CRYPT_E_REVOCATION_OFFLINE, HANDLE,
    TRUST_E_NOSIGNATURE,
};
use windows_sys::Win32::Security::Cryptography::{
    CERT_CONTEXT, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, CERT_NAME_SIMPLE_DISPLAY_TYPE, CTL_USAGE,
    CertGetEnhancedKeyUsage, CertGetNameStringW,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
    WTD_DISABLE_MD2_MD4, WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

/// The signature on `path` when Windows checks and trusts it (WinVerifyTrust), with whose it is,
/// read from the very state WinVerifyTrust checked; else why not. Every certificate of the chain
/// but the root is checked for revocation: Windows uses what it has cached and asks Microsoft's
/// revocation lists only when that is out of date, and a file whose revocation can't be checked
/// (the lists can't be reached) is refused, with a reason that says so, apart from one that was
/// revoked. Nothing is shown to the user.
pub fn authenticode(path: &Path) -> Result<crate::Signer, String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: null_mut(),
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` and the `file` it points to are filled in as WinVerifyTrust documents for a
    // file, and with `wide` (NUL-ended) outlive the call; no window is given and none is shown.
    let status = unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    let signer = match status {
        0 => signer_of(data.hWVTStateData),
        TRUST_E_NOSIGNATURE => Err("it has no signature".to_owned()),
        CERT_E_REVOKED => Err("its signing certificate was revoked".to_owned()),
        CRYPT_E_REVOCATION_OFFLINE | CERT_E_REVOCATION_FAILURE | CRYPT_E_NO_REVOCATION_CHECK => Err(format!(
            "whether its signing certificate was revoked couldn\u{2019}t be checked: Microsoft\u{2019}s revocation \
             list couldn\u{2019}t be reached (0x{:08x})",
            status as u32
        )),
        other => Err(format!("its signature isn\u{2019}t one Windows trusts (0x{:08x})", other as u32)),
    };
    // The state WinVerifyTrust kept for the check is let go, whatever it found.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: the same `data`, now asking WinVerifyTrust to free the state it made above; `file`
    // and `wide` are still alive.
    unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    signer
}

/// The first signer's name, key usages and chain, from a state WinVerifyTrust has just checked
/// (and not yet freed).
fn signer_of(state: HANDLE) -> Result<crate::Signer, String> {
    let unreadable = || "its signer couldn\u{2019}t be read".to_owned();
    // SAFETY: `state` is the state WinVerifyTrust kept for a check that succeeded, still open.
    let provider = unsafe { WTHelperProvDataFromStateData(state) };
    if provider.is_null() {
        return Err(unreadable());
    }
    // SAFETY: `provider` came from the open state above; the first signer, not a countersigner.
    let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
    if signer.is_null() {
        return Err(unreadable());
    }
    // SAFETY: a non-null signer belongs to the open state, which outlives this function's use of
    // it; only its count is read.
    let count = unsafe { (*signer).csCertChain };
    let mut chain = Vec::new();
    let mut leaf: *const CERT_CONTEXT = null();
    for at in 0..count {
        // SAFETY: `at` is below the chain's count; the helper returns the entry, or null.
        let entry = unsafe { WTHelperGetProvCertFromChain(signer, at) };
        if entry.is_null() {
            return Err(unreadable());
        }
        // SAFETY: a non-null entry of the open state; only its certificate pointer is read.
        let cert = unsafe { (*entry).pCert };
        if cert.is_null() {
            return Err(unreadable());
        }
        // SAFETY: `cert` is a certificate of the open state, whose encoding is `cbCertEncoded`
        // bytes at `pbCertEncoded`; they are copied out before the state is freed.
        let der = unsafe {
            let cert = &*cert;
            if cert.pbCertEncoded.is_null() {
                return Err(unreadable());
            }
            std::slice::from_raw_parts(cert.pbCertEncoded, cert.cbCertEncoded as usize).to_vec()
        };
        if at == 0 {
            leaf = cert;
        }
        chain.push(der);
    }
    if leaf.is_null() {
        return Err(unreadable());
    }
    let name = name_of(leaf).ok_or_else(unreadable)?;
    let usages = usages_of(leaf).ok_or_else(unreadable)?;
    Ok(crate::Signer { name, usages, chain })
}

/// A certificate's name as Windows shows it (its common name).
fn name_of(cert: *const CERT_CONTEXT) -> Option<String> {
    // SAFETY: `cert` is a certificate of an open state; asked with no buffer, the call says how
    // many wide characters the name needs, its NUL included.
    let room = unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), null_mut(), 0) };
    if room <= 1 {
        return None;
    }
    let mut name = vec![0u16; room as usize];
    // SAFETY: `name` has room for `room` wide characters, which the call is told and writes no
    // more than.
    let written =
        unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), name.as_mut_ptr(), room) };
    let end = (written as usize).saturating_sub(1).min(name.len());
    let name = String::from_utf16_lossy(&name[..end]);
    (!name.trim().is_empty()).then_some(name)
}

/// The key usages (extended key usage OIDs, "1.3.6.1.5.5.7.3.3") a certificate's own extension
/// names; empty when it names none.
fn usages_of(cert: *const CERT_CONTEXT) -> Option<Vec<String>> {
    let mut size = 0u32;
    // SAFETY: asked with no buffer, the call says how many bytes the usages need. A certificate
    // with no such extension fails here, which is an empty list.
    let asked = unsafe { CertGetEnhancedKeyUsage(cert, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, null_mut(), &mut size) };
    if asked == 0 || size == 0 {
        return Some(Vec::new());
    }
    // u64s, so the CTL_USAGE at the buffer's start is aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let usage = buffer.as_mut_ptr().cast::<CTL_USAGE>();
    // SAFETY: `buffer` holds `size` bytes (at least), aligned for CTL_USAGE, as the call asked.
    if unsafe { CertGetEnhancedKeyUsage(cert, CERT_FIND_EXT_ONLY_ENHKEY_USAGE_FLAG, usage, &mut size) } == 0 {
        return None;
    }
    // SAFETY: the call filled `usage` with a count and that many pointers to NUL-ended strings,
    // all within `buffer`, which is still alive.
    let usages = unsafe {
        let usage = &*usage;
        (0..usage.cUsageIdentifier as usize)
            .filter_map(|at| {
                let text = *usage.rgpszUsageIdentifier.add(at);
                (!text.is_null()).then(|| std::ffi::CStr::from_ptr(text.cast()).to_string_lossy().into_owned())
            })
            .collect()
    };
    Some(usages)
}

/// A program's version as its version resource gives it (ProductVersion, "0.9.1"), in the
/// language the resource lists first; `None` when it has none.
pub fn product_version(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut ignored = 0u32;
    // SAFETY: `wide` is a NUL-ended path; the call says how many bytes the resource needs.
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut ignored) };
    if size == 0 {
        return None;
    }
    let mut block = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: `block` holds at least `size` bytes, which the call is told and writes no more than.
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    let query = |what: &str| -> Option<(*const u8, usize)> {
        let what: Vec<u16> = what.encode_utf16().chain(Some(0)).collect();
        let mut found: *mut core::ffi::c_void = null_mut();
        let mut length = 0u32;
        // SAFETY: `block` is the resource the call above filled; `found` is pointed into it.
        let ok = unsafe { VerQueryValueW(block.as_ptr().cast(), what.as_ptr(), &mut found, &mut length) };
        (ok != 0 && !found.is_null() && length > 0).then_some((found.cast_const().cast(), length as usize))
    };
    // The first language and code page the resource lists.
    let (at, length) = query("\\VarFileInfo\\Translation")?;
    if length < 4 {
        return None;
    }
    // SAFETY: the translation entry is at least 4 bytes (checked) inside `block`.
    let (language, page) = unsafe {
        let pair = std::slice::from_raw_parts(at, 4);
        (u16::from_le_bytes([pair[0], pair[1]]), u16::from_le_bytes([pair[2], pair[3]]))
    };
    let (text, characters) = query(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\ProductVersion"))?;
    // SAFETY: a string value: `characters` wide characters (its NUL included) inside `block`.
    let text = unsafe { std::slice::from_raw_parts(text.cast::<u16>(), characters) };
    let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    let version = String::from_utf16_lossy(&text[..end]);
    (!version.trim().is_empty()).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_no_signature_is_refused_and_says_so() {
        let folder = crate::test_folder::folder().join(format!("sp-trust-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("unsigned.exe");
        std::fs::write(&file, b"MZ not a real program").expect("a file");
        let said = authenticode(&file);
        let version = product_version(&file);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(said.is_err(), "{:?}", said.map(|signer| signer.name));
        assert_eq!(version, None);
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_signer() {
        assert!(authenticode(Path::new("C:\\no\\such\\folder\\SoftPresenter.exe")).is_err());
    }

    /// A system program, signed by Microsoft through a catalog or embedded: whichever, this
    /// says what Windows answers; the test is that reading it doesn't fail or crash.
    #[test]
    fn a_system_programs_version_can_be_read() {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let notepad = Path::new(&root).join("System32").join("notepad.exe");
        if notepad.is_file() {
            assert!(product_version(&notepad).is_some());
        }
    }
}
