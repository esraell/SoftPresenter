//! Testing aid: `SOFTPRESENTER_TIMELYCHURCH_SHOW=<state>` shows Settings › Integrations ›
//! TimelyChurch in that state, in a test copy (one with `SOFTPRESENTER_DATA`) only, for pictures
//! of states a capture run can't reach by itself (it can't type a code or press a key, and a
//! test copy's own store is never locked and never asks):
//!
//! - `connected`: the demo church's services, each row in one of its states;
//! - `held`, `held-two`: one playlist, or two, waiting until its song is off screen;
//! - `unreachable`: connected, and TimelyChurch out of reach;
//! - `unread`: the kept connection couldn't be read (a locked store), and is read again later;
//! - `unread-denied`: the system's question about it was turned down (a Mac's Deny);
//! - `paused-401`: TimelyChurch didn't recognise the connection just now;
//! - `paused-403`: the church's subscription isn't active;
//! - `pairing`: a pairing code is being exchanged;
//! - `pair-wait`: TimelyChurch asked to wait before another code is tried;
//! - `code-length`: a code too short to be one is in the field;
//! - `code-refused`: TimelyChurch didn't take the code;
//! - `disconnected`: the computer was disconnected in TimelyChurch.
//!
//! Every sentence is made where the app makes it. Nothing is asked of the network or of any
//! store for it; the card's keys ask the real connection, which isn't connected.

use std::time::{Duration, Instant};

use super::sync::Status;
use super::view::{RowState, ServiceRow, View};

/// The card's state the testing aid asks for, if it asks for one.
pub(super) fn staged() -> Option<View> {
    stage(&crate::testing_aids::var("SOFTPRESENTER_TIMELYCHURCH_SHOW")?)
}

/// True the first time it is asked: a code the state comes with is put in the field then, and
/// what is typed after is left alone.
pub(super) fn first_time() -> bool {
    static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !SEEN.swap(true, std::sync::atomic::Ordering::Relaxed)
}

/// The demo church, connected and checked at seven minutes past two today.
fn connected() -> View {
    let today = chrono::Local::now().date_naive();
    let checked = today
        .and_hms_opt(14, 7, 0)
        .and_then(|at| at.and_local_timezone(chrono::Local).single())
        .map(|at| at.timestamp());
    let row = |name: &str, after: i64, songs, state| ServiceRow {
        name: name.to_owned(),
        date: Some((today + chrono::Duration::days(after)).format("%Y-%m-%d").to_string()),
        songs,
        state,
    };
    View {
        status: Status::Connected,
        church: "Demo Church".to_owned(),
        last_checked: checked,
        services: vec![
            row("Sunday Morning", 0, 5, RowState::InStep),
            row("Prayer Meeting", 3, 3, RowState::ChangedHere),
            row("Youth Night", 5, 2, RowState::Removed),
            row("Sunday Evening", 7, 6, RowState::NewerWaiting),
        ],
        ..View::default()
    }
}

/// The card's state a testing aid's word names.
fn stage(word: &str) -> Option<View> {
    let not_connected = View::default;
    let refused = |code: &str| View {
        status: Status::Refused,
        trouble: Some(super::client::refused_words(Some(code), None)),
        ..connected()
    };
    let unread = |why: String, by_itself: bool, denied: bool| View {
        status: Status::Reading,
        trouble: Some(super::sync::unread_words(&why, by_itself)),
        unread: Some(super::view::Unread { why, by_itself, denied }),
        ..View::default()
    };
    // What a Mac's Keychain answers when it is locked with nobody to ask.
    let locked = super::token::not_read_words(&crate::i18n::tf(
        "integrations.kept.mac.unreadable",
        "The Keychain could not be read: {error}",
        &[("error", "User interaction is not allowed.")],
    ));
    let wait = super::sync::pair_wait_words(Instant::now() + Duration::from_secs(25 * 60));
    Some(match word {
        "connected" => connected(),
        "held" => View { held: vec!["Sunday Morning".to_owned()], ..connected() },
        "held-two" => View { held: vec!["Sunday Morning".to_owned(), "Sunday Evening".to_owned()], ..connected() },
        "unreachable" => View { trouble: Some(crate::notices::unreachable(super::SOURCE_NAME)), ..connected() },
        "unread" => unread(locked, true, false),
        "unread-denied" => unread(super::sync::turned_down_words(), false, true),
        "paused-401" => refused("unauthenticated"),
        "paused-403" => refused("subscription_inactive"),
        "pairing" => View { status: Status::Pairing, ..not_connected() },
        "pair-wait" => View { trouble: Some(wait.clone()), pair_wait: Some(wait), ..not_connected() },
        "code-length" => View { typed_code: "DEMO-20".to_owned(), ..not_connected() },
        "code-refused" => {
            View { trouble: Some(super::sync::problem_words(&super::client::code_refused())), ..not_connected() }
        }
        "disconnected" => {
            View { status: Status::Disconnected, trouble: Some(super::sync::disconnected_words()), ..not_connected() }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_named_is_staged_and_an_unknown_one_is_not() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            for word in [
                "connected",
                "held",
                "held-two",
                "unreachable",
                "unread",
                "unread-denied",
                "paused-401",
                "paused-403",
                "pairing",
                "pair-wait",
                "code-length",
                "code-refused",
                "disconnected",
            ] {
                assert!(stage(word).is_some(), "{word}");
            }
            assert_eq!(stage("no-such-state"), None);
            assert_eq!(stage("held").map(|view| view.held), Some(vec!["Sunday Morning".to_owned()]));
            let denied = stage("unread-denied").and_then(|view| view.trouble).unwrap_or_default();
            assert!(denied.starts_with("macOS asked whether SoftPresenter may use"), "{denied}");
            assert!(denied.ends_with("when you press Check Now, or at the next start."), "{denied}");
            assert_eq!(stage("code-length").map(|view| view.typed_code), Some("DEMO-20".to_owned()));
            let wait = stage("pair-wait").and_then(|view| view.trouble).unwrap_or_default();
            assert!(wait.contains("Try again after "), "{wait}");
        });
    }
}
