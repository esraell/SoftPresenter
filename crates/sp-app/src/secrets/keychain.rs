//! The two accounts used by the macOS file Keychain.
use std::{
    sync::{Mutex, MutexGuard, PoisonError, TryLockError},
    time::{Duration, Instant},
};

use super::Access;

const INTERACTION_NOT_ALLOWED: i32 = -25308;
const INTERACTION_TIMED_OUT: i32 = -1712;
const DENIED: [i32; 4] = [-128, -25293, INTERACTION_NOT_ALLOWED, -25315];

pub(super) trait Keychain {
    type Quiet<'a>
    where
        Self: 'a;

    fn silence(&self) -> Result<Option<Self::Quiet<'_>>, i32>;
    fn read(&self, account: &str) -> Result<Option<String>, i32>;
    fn write(&self, account: &str, secret: &str, create: bool) -> Result<(), i32>;
    fn remove(&self, account: &str) -> Result<(), i32>;
}

pub(super) struct KeychainAccess(Mutex<()>);

impl KeychainAccess {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(()))
    }

    fn turn(&self, wait: bool) -> Result<MutexGuard<'_, ()>, Failure> {
        if wait {
            return Ok(lock(&self.0));
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match self.0.try_lock() {
                Ok(turn) => return Ok(turn),
                Err(TryLockError::Poisoned(error)) => return Ok(error.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(10)));
            if Instant::now() >= deadline {
                return Err(Failure::status("wait for interaction", INTERACTION_TIMED_OUT));
            }
        }
    }

    pub(super) fn read(
        &self,
        store: &impl Keychain,
        account: &str,
        access: Access,
        signed: bool,
        log: impl Fn(Failure),
    ) -> Result<Option<String>, Failure> {
        let _turn = self.turn(access == Access::UserRequested)?;
        let _quiet = if access == Access::Silent { quiet(store)? } else { None };
        if !signed {
            return store.read(account).at("read saved item");
        }

        let own = format!("app: {account}");
        let kept = store.read(&own).at("read app item");
        let may_ask = access == Access::UserRequested && matches!(kept, Ok(None));
        let quiet_legacy = if access == Access::UserRequested && !may_ask { quiet(store) } else { Ok(None) };
        let legacy = match &quiet_legacy {
            Ok(_) => store.read(account).at("read saved item"),
            Err(error) => Err(*error),
        };

        match (kept, legacy) {
            (kept, Ok(Some(secret))) => {
                let migrate = || {
                    let _quiet = if may_ask { quiet(store)? } else { None };
                    if !matches!(&kept, Ok(Some(value)) if value == &secret) {
                        store.write(&own, &secret, true).at("migrate item")?;
                        verify(store.read(&own), &secret)?;
                    }
                    store.remove(account).at("remove migrated item")
                };
                if let Err(error) = migrate() {
                    log(error);
                }
                Ok(Some(secret))
            }
            (Ok(Some(secret)), _) => Ok(Some(secret)),
            (Ok(None), legacy) => legacy,
            (Err(_), Err(legacy)) if legacy.denied() => Err(legacy),
            (Err(error), _) => Err(error),
        }
    }

    pub(super) fn save(
        &self,
        store: &impl Keychain,
        account: &str,
        secret: &str,
        access: Access,
        signed: bool,
        log: impl Fn(Failure),
    ) -> Result<(), Failure> {
        let _turn = self.turn(false)?;
        let own = if signed { format!("app: {account}") } else { account.to_owned() };
        let write = || store.write(&own, secret, true).at(if signed { "save app item" } else { "save item" });
        if signed {
            let _quiet = quiet(store)?;
            // Any legacy value we can update should advance before the app item.
            if let Err(error) = store.write(account, secret, false).at("update old item") {
                log(error);
            }
        }
        let first = (access == Access::UserRequested).then(write);
        if let Some(Err(error)) = first {
            if error.denied() {
                return Err(error);
            }
            log(error);
        }
        let _quiet = quiet(store)?;
        match first {
            None => retry(write, &log)?,
            Some(Err(_)) => write()?,
            Some(Ok(())) => {}
        }
        if signed {
            retry(|| verify(store.read(&own), secret), &log)?;
            if let Err(error) = store.remove(account).at("remove old item after save") {
                if matches!(store.read(account), Ok(Some(old)) if old != secret) {
                    return Err(error);
                }
                log(error);
            }
        }
        Ok(())
    }

    pub(super) fn delete(&self, store: &impl Keychain, account: &str, signed: bool, wait: bool) -> Result<(), Failure> {
        let _turn = self.turn(wait)?;
        let _quiet = quiet(store)?;
        let old = store.remove(account).at("forget saved item");
        if !signed {
            return old;
        }
        old.and(store.remove(&format!("app: {account}")).at("forget app item"))
    }
}

fn retry<T>(work: impl Fn() -> Result<T, Failure>, log: impl Fn(Failure)) -> Result<T, Failure> {
    work().or_else(|error| {
        if error.denied() {
            return Err(error);
        }
        log(error);
        work()
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn quiet<K: Keychain>(store: &K) -> Result<Option<K::Quiet<'_>>, Failure> {
    store.silence().at("disable interaction")
}

fn verify(read: Result<Option<String>, i32>, expected: &str) -> Result<(), Failure> {
    let step = "verify app item";
    if read.at(step)?.as_deref() == Some(expected) { Ok(()) } else { Err(Failure { step, code: None }) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Failure {
    pub step: &'static str,
    pub code: Option<i32>,
}

impl Failure {
    fn status(step: &'static str, code: i32) -> Self {
        Self { step, code: Some(code) }
    }

    pub(super) fn denied(self) -> bool {
        self.code.is_some_and(|code| DENIED.contains(&code))
    }
}

trait AtStep<T> {
    fn at(self, step: &'static str) -> Result<T, Failure>;
}

impl<T> AtStep<T> for Result<T, i32> {
    fn at(self, step: &'static str) -> Result<T, Failure> {
        self.map_err(|code| Failure::status(step, code))
    }
}

#[cfg(test)]
mod tests;
