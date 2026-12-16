//! Whether a program or library carries an Authenticode signature Windows trusts, and whose it
//! is: the app's updater checks each program of a new version with it before putting it in.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};

/// `TRUST_E_NOSIGNATURE`: the file has no signature at all.
const NO_SIGNATURE: i32 = 0x800B_0100_u32 as i32;

/// The signer's name when `path` carries an Authenticode signature Windows checks and trusts,
/// read from the very state WinVerifyTrust checked; else why not. Revocation isn't asked of the
/// network (a church's computer may be offline), and nothing is shown to the user.
pub fn authenticode_signer(path: &Path) -> Result<String, String> {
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
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` and the `file` it points to are filled in as WinVerifyTrust documents for a
    // file, and with `wide` (NUL-ended) outlive the call; no window is given and none is shown.
    let status = unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    let signer = match status {
        0 => signer_of(data.hWVTStateData),
        NO_SIGNATURE => Err("it has no signature".to_owned()),
        other => Err(format!("its signature isn\u{2019}t one Windows trusts (0x{:08x})", other as u32)),
    };
    // The state WinVerifyTrust kept for the check is let go, whatever it found.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: the same `data`, now asking WinVerifyTrust to free the state it made above; `file`
    // and `wide` are still alive.
    unsafe { WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) };
    signer
}

/// The name on the certificate that made the first signature, from a state WinVerifyTrust has
/// just checked (and not yet freed).
fn signer_of(state: HANDLE) -> Result<String, String> {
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
    // it; only its count and the pointer to its chain are read.
    let (count, chain) = unsafe { ((*signer).csCertChain, (*signer).pasCertChain) };
    if count == 0 || chain.is_null() {
        return Err(unreadable());
    }
    // SAFETY: the chain has `count` (at least one) entries; the first is the signing certificate.
    let cert = unsafe { (*chain).pCert };
    if cert.is_null() {
        return Err(unreadable());
    }
    // SAFETY: `cert` is a certificate of the open state; asked with no buffer, the call says how
    // many wide characters the name needs, its NUL included.
    let room = unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), null_mut(), 0) };
    if room <= 1 {
        return Err(unreadable());
    }
    let mut name = vec![0u16; room as usize];
    // SAFETY: `name` has room for `room` wide characters, which the call is told and writes no
    // more than.
    let written =
        unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), name.as_mut_ptr(), room) };
    let end = (written as usize).saturating_sub(1).min(name.len());
    let name = String::from_utf16_lossy(&name[..end]);
    if name.trim().is_empty() { Err(unreadable()) } else { Ok(name) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_with_no_signature_is_refused_and_says_so() {
        let folder = std::env::temp_dir().join(format!("sp-trust-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = folder.join("unsigned.exe");
        std::fs::write(&file, b"MZ not a real program").expect("a file");
        let said = authenticode_signer(&file);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(said.is_err(), "{said:?}");
    }

    #[test]
    fn a_missing_file_is_an_error_not_a_signer() {
        assert!(authenticode_signer(Path::new("C:\\no\\such\\folder\\SoftPresenter.exe")).is_err());
    }
}
