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

/// Why the token couldn't be read: in a sentence, and whether the person turned the system's
/// question down (`secrets::Unread`).
pub use crate::secrets::Unread;

/// One keeping or forgetting at a time, each with the check that says it is still wanted: so a
/// pairing ended after Disconnect can never keep its token, whichever thread comes first.
static KEEPING: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn keeping() -> std::sync::MutexGuard<'static, ()> {
    KEEPING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The token kept for this address, if there is one; `Ok(None)` only when the store answered
/// that it has none. The error (the store couldn't be read: a locked keyring, the Keychain's
/// question answered Deny) is never taken for "no token".
#[cfg(test)]
pub fn load(address: &str) -> Result<Option<String>, Unread> {
    load_with_access(address, crate::secrets::Access::Silent)
}

pub fn load_with_access(address: &str, access: crate::secrets::Access) -> Result<Option<String>, Unread> {
    let kept = store::read(SERVICE, &account(address), access).map_err(|unread| {
        let denied = unread.denied();
        let words = not_read_words(&unread.words());
        if denied { Unread::Denied(words) } else { Unread::Failed(words) }
    })?;
    Ok(kept.filter(|token| !token.is_empty()))
}

/// That the kept connection couldn't be read, with the store's own sentence for why.
pub fn not_read_words(error: &str) -> String {
    crate::i18n::tf(
        "integrations.timelychurch.not_read",
        "The connection kept on this computer couldn't be read: {error}",
        &[("error", error)],
    )
}

/// Whether a token could be kept for this address now: something is written to the store
/// beside it, and taken away again. Asked before a pairing code is sent, as a code works once:
/// spent on a token that can't then be kept, the church would need a new one. The error is a
/// sentence.
pub fn can_keep(address: &str) -> Result<(), String> {
    let beside = format!("{} (check)", account(address).chars().take(90).collect::<String>());
    let kept = store::set(SERVICE, &beside, "check").and_then(|()| store::delete(SERVICE, &beside));
    kept.map_err(|error| not_kept(&error))
}

fn not_kept(error: &str) -> String {
    crate::i18n::tf(
        "integrations.timelychurch.not_kept",
        "The connection could not be kept on this computer: {error}",
        &[("error", error)],
    )
}

/// Keeps the token for this address, if `wanted` still says so when its turn comes (the pairing
/// it came from wasn't let go meanwhile): true when kept. The error is a sentence.
pub fn keep_if(address: &str, token: &str, wanted: impl Fn() -> bool) -> Result<bool, String> {
    let _turn = keeping();
    if !wanted() {
        return Ok(false);
    }
    store::set(SERVICE, &account(address), token).map_err(|error| not_kept(&error))?;
    Ok(true)
}

/// Keeps the token for this address. The error is a sentence.
#[cfg(test)]
pub fn save(address: &str, token: &str) -> Result<(), String> {
    keep_if(address, token, || true).map(|_| ())
}

/// Forgets the token for this address, if `wanted` still says so when its turn comes (no newer
/// pairing has begun meanwhile; here only: TimelyChurch lists the computer until it is
/// disconnected there).
pub fn forget_if(address: &str, wanted: impl Fn() -> bool) {
    let _turn = keeping();
    if wanted() {
        let _ = store::delete_waiting(SERVICE, &account(address));
    }
}

/// Forgets the token for this address, whatever else is under way.
pub fn forget(address: &str) {
    forget_if(address, || true);
}

#[cfg(not(test))]
use crate::secrets as store;

/// Tests keep tokens in memory: they never touch the computer's own store. A test can make the
/// store fail for one address, as a locked keyring does ([`failing`]).
#[cfg(test)]
pub(super) mod store {
    pub use self::delete as delete_waiting;

    static KEPT: std::sync::Mutex<Vec<(String, String, String)>> = std::sync::Mutex::new(Vec::new());
    /// The accounts (addresses) whose reads and writes fail, as a locked store's do, and whether
    /// the person turned the question down; and how many reads each account had.
    static FAILING: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    static READS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    /// How the store answers for this address and what is kept beside it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Answers {
        Works,
        /// Locked: every read and write fails.
        Locked,
        /// The person turned the system's question down (the Keychain's Deny).
        Denied,
    }

    pub fn answers(address: &str, answers: Answers) {
        let account = super::account(address);
        let mut failing = FAILING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        failing.retain(|(have, _)| *have != account);
        if answers != Answers::Works {
            failing.push((account, answers == Answers::Denied));
        }
    }

    /// How many times the token for this address was read.
    pub fn reads(address: &str) -> usize {
        let account = super::account(address);
        READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().filter(|a| **a == account).count()
    }

    fn fails(account: &str) -> Result<(), crate::secrets::Unread> {
        let failing = FAILING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match failing.iter().find(|(have, _)| account.starts_with(have.as_str())) {
            Some((_, true)) => Err(crate::secrets::Unread::Denied("the person said no to the question".to_owned())),
            Some((_, false)) => Err(crate::secrets::Unread::Failed("the keyring is locked".to_owned())),
            None => Ok(()),
        }
    }

    pub fn read(
        service: &str,
        account: &str,
        _access: crate::secrets::Access,
    ) -> Result<Option<String>, crate::secrets::Unread> {
        READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(account.to_owned());
        fails(account)?;
        let kept = KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(kept.iter().find(|(s, a, _)| s == service && a == account).map(|(_, _, secret)| secret.clone()))
    }

    pub fn set(service: &str, account: &str, secret: &str) -> Result<(), String> {
        fails(account).map_err(crate::secrets::Unread::words)?;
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
