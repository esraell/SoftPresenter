//! Where the device token is kept: the app's store for secrets (`crate::secrets`: the Keychain
//! on a Mac, Credential Manager on Windows, the Secret Service on Linux; a test copy started with
//! `SOFTPRESENTER_DATA` keeps its own in its own folder), under the address TimelyChurch is asked
//! at: one connection for that address, whichever church it is with, so pairing with another
//! church takes the last one's place. It is never written to a settings file, the log, a
//! command's reply or a song pack.
//!
//! Each call may wait for the system (macOS may first ask whether the app may have the token),
//! so they are made only on threads of their own.

/// The store's entry the token is kept under: the app's, for TimelyChurch.
const SERVICE: &str = "SoftPresenter TimelyChurch";

/// The account a token is kept under: the address TimelyChurch is asked at, lower case, without
/// `https://` (`app.timelychurch.com/api/v1/worship`).
fn account(address: &str) -> String {
    let address = address.trim();
    let address = address.split_once("://").map_or(address, |(_, rest)| rest);
    address.trim_end_matches('/').to_lowercase().chars().take(100).collect()
}

/// The token kept for this address, if there is one; `Ok(None)` only when the store answered
/// that it has none. The error (the store couldn't be read: a locked keyring, the Keychain's
/// question answered Deny) is a sentence, and is never taken for "no token".
pub fn load(address: &str) -> Result<Option<String>, String> {
    let kept = store::get(SERVICE, &account(address)).map_err(|error| {
        crate::i18n::tf(
            "integrations.timelychurch.not_read",
            "The connection kept on this computer couldn't be read: {error}",
            &[("error", &error)],
        )
    })?;
    Ok(kept.filter(|token| !token.is_empty()))
}

/// Whether a token could be kept for this address now: something is written to the store
/// beside it, and taken away again. Asked before a pairing code is sent, as a code works once:
/// spent on a token that can't then be kept, the church would need a new one. The error is a
/// sentence.
pub fn can_keep(address: &str) -> Result<(), String> {
    let beside = format!("{} (check)", account(address).chars().take(90).collect::<String>());
    let kept = store::set(SERVICE, &beside, "check").and_then(|()| store::delete(SERVICE, &beside));
    kept.map_err(|error| {
        crate::i18n::tf(
            "integrations.timelychurch.not_kept",
            "The connection could not be kept on this computer: {error}",
            &[("error", &error)],
        )
    })
}

/// Keeps the token for this address. The error is a sentence.
pub fn save(address: &str, token: &str) -> Result<(), String> {
    store::set(SERVICE, &account(address), token).map_err(|error| {
        crate::i18n::tf(
            "integrations.timelychurch.not_kept",
            "The connection could not be kept on this computer: {error}",
            &[("error", &error)],
        )
    })
}

/// Forgets the token for this address (here only: TimelyChurch lists the computer until it is
/// disconnected there).
pub fn forget(address: &str) {
    let _ = store::delete(SERVICE, &account(address));
}

#[cfg(not(test))]
use crate::secrets as store;

/// Tests keep tokens in memory: they never touch the computer's own store. A test can make the
/// store fail for one address, as a locked keyring does ([`failing`]).
#[cfg(test)]
pub(super) mod store {
    static KEPT: std::sync::Mutex<Vec<(String, String, String)>> = std::sync::Mutex::new(Vec::new());
    /// The accounts (addresses) whose reads and writes fail, as a locked store's do.
    static FAILING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    /// The store fails (`true`) or works again for this address and what is kept beside it.
    pub fn failing(address: &str, fails: bool) {
        let account = super::account(address);
        let mut failing = FAILING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        failing.retain(|have| *have != account);
        if fails {
            failing.push(account);
        }
    }

    fn fails(account: &str) -> Result<(), String> {
        let failing = FAILING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match failing.iter().any(|have| account.starts_with(have.as_str())) {
            true => Err("the keyring is locked".to_owned()),
            false => Ok(()),
        }
    }

    pub fn get(service: &str, account: &str) -> Result<Option<String>, String> {
        fails(account)?;
        let kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(kept.iter().find(|(s, a, _)| s == service && a == account).map(|(_, _, secret)| secret.clone()))
    }

    pub fn set(service: &str, account: &str, secret: &str) -> Result<(), String> {
        fails(account)?;
        delete(service, account)?;
        let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.push((service.to_owned(), account.to_owned(), secret.to_owned()));
        Ok(())
    }

    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        let mut kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        kept.retain(|(s, a, _)| !(s == service && a == account));
        Ok(())
    }
}
