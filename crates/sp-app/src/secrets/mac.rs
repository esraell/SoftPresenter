use std::sync::OnceLock;

use core_foundation::data::CFData;
use security_framework::{
    base::Error,
    item::{ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, Limit, Location, Reference, SearchResult},
    os::macos::{
        code_signing::{Flags, SecCode, SecRequirement},
        keychain::{KeychainUserInteractionLock, SecKeychain},
        keychain_item::SecKeychainItem,
    },
};

use super::{
    Access, Unread, damaged,
    keychain::{Failure, Keychain, KeychainAccess},
    tf,
};

/// The interaction setting is process-wide, including operations that may ask.
static KEYCHAIN: KeychainAccess = KeychainAccess::new();

const NOT_FOUND: i32 = -25300;
const DUPLICATE: i32 = -25299;
const DECODE: i32 = -26275;
const STILL_PRESENT: i32 = -2070; // errSecInternalComponent, since deletion hides its status.

struct LoginKeychain<'a>(&'a str);

impl LoginKeychain<'_> {
    fn query(&self, account: &str) -> ItemSearchOptions {
        let mut query = ItemSearchOptions::new();
        query.class(ItemClass::generic_password()).service(self.0).account(account);
        query
    }

    fn item(&self, account: &str) -> Result<Option<SecKeychainItem>, i32> {
        match only(self.query(account).load_refs(true).limit(Limit::All))? {
            Some(SearchResult::Ref(Reference::KeychainItem(item))) => Ok(Some(item)),
            None => Ok(None),
            _ => Err(DECODE),
        }
    }
}

fn only(query: &ItemSearchOptions) -> Result<Option<SearchResult>, i32> {
    match query.search() {
        Ok(mut items) if items.len() <= 1 => Ok(items.pop()),
        Ok(_) => Err(DUPLICATE),
        Err(error) if error.code() == NOT_FOUND => Ok(None),
        Err(error) => Err(error.code()),
    }
}

impl Keychain for LoginKeychain<'_> {
    type Quiet<'a>
        = KeychainUserInteractionLock
    where
        Self: 'a;

    fn silence(&self) -> Result<Option<Self::Quiet<'_>>, i32> {
        // SecKeychainSetUserInteractionAllowed covers the legacy file keychain. The crate's
        // guard always restores true, so create it only when interaction was enabled.
        if SecKeychain::user_interaction_allowed().map_err(Error::code)? {
            SecKeychain::disable_user_interaction().map(Some).map_err(Error::code)
        } else {
            Ok(None)
        }
    }

    fn read(&self, account: &str) -> Result<Option<String>, i32> {
        if self.item(account)?.is_none() {
            return Ok(None);
        }
        match only(self.query(account).load_data(true).limit(Limit::Max(1)))? {
            Some(SearchResult::Data(bytes)) => String::from_utf8(bytes).map(Some).map_err(|_| DECODE),
            None => Ok(None),
            _ => Err(DECODE),
        }
    }

    fn write(&self, account: &str, secret: &str, create: bool) -> Result<(), i32> {
        if let Some(mut item) = self.item(account)? {
            return item.set_password(secret.as_bytes()).map_err(Error::code);
        }
        if !create {
            return Ok(());
        }
        let mut item = ItemAddOptions::new(ItemAddValue::Data {
            class: ItemClass::generic_password(),
            data: CFData::from_buffer(secret.as_bytes()),
        });
        // A new item gets the default ACL for the running app.
        item.set_service(self.0).set_account_name(account).set_location(Location::DefaultFileKeychain);
        item.add().map_err(Error::code)
    }

    fn remove(&self, account: &str) -> Result<(), i32> {
        if let Some(item) = self.item(account)? {
            // SecItemDelete can refuse another build's item when its filename differs.
            // Deletion by reference hides the status, so check that the item is gone.
            item.delete();
            if self.item(account)?.is_some() {
                return Err(STILL_PRESENT);
            }
        }
        Ok(())
    }
}

fn signed_by_us() -> bool {
    static SIGNED: OnceLock<bool> = OnceLock::new();
    *SIGNED.get_or_init(|| {
        use crate::updates::fetch::MAC_REQUIREMENT;

        // The updater also requires notarisation. The Keychain ACL follows the Developer ID
        // identity. Check the running process rather than a bundle found at a path.
        let identity = MAC_REQUIREMENT.strip_suffix(" and notarized").unwrap_or(MAC_REQUIREMENT);
        let Ok(requirement) = identity.parse::<SecRequirement>() else { return false };
        SecCode::for_self(Flags::NONE).and_then(|code| code.check_validity(Flags::NONE, &requirement)).is_ok()
    })
}

fn log_failure(error: Failure) {
    // Only a fixed operation name and an OSStatus ever enter the log.
    crate::applog::event("keychain", &format!("{} failed (status {:?})", error.step, error.code));
}

fn error_words(error: Failure) -> String {
    match error.code {
        None | Some(DECODE) => damaged(),
        Some(code) => Error::from_code(code).to_string(),
    }
}

pub(super) fn read(service: &str, account: &str, access: Access) -> Result<Option<String>, Unread> {
    KEYCHAIN.read(&LoginKeychain(service), account, access, signed_by_us(), log_failure).map_err(|error| {
        if error.step != "read saved item" {
            log_failure(error);
        }
        let words = tf(
            "integrations.kept.mac.unreadable",
            "The Keychain could not be read: {error}",
            &[("error", &error_words(error))],
        );
        if error.denied() { Unread::Denied(words) } else { Unread::Failed(words) }
    })
}

pub(super) fn set(service: &str, account: &str, secret: &str, access: Access) -> Result<(), String> {
    KEYCHAIN.save(&LoginKeychain(service), account, secret, access, signed_by_us(), log_failure).map_err(|error| {
        log_failure(error);
        tf(
            "integrations.kept.mac.not_kept",
            "It could not be kept in the Keychain: {error}",
            &[("error", &error_words(error))],
        )
    })
}

pub(super) fn delete(service: &str, account: &str, wait: bool) -> Result<(), String> {
    KEYCHAIN.delete(&LoginKeychain(service), account, signed_by_us(), wait).map_err(|error| {
        log_failure(error);
        tf(
            "integrations.kept.mac.not_removed",
            "It could not be removed from the Keychain: {error}",
            &[("error", &error_words(error))],
        )
    })
}
