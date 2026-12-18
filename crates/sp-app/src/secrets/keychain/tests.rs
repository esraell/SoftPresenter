use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    sync::mpsc::{Receiver, Sender, channel},
};

use super::*;

const OLD_ACCOUNT: &str = "test account";
const OWN_ACCOUNT: &str = "app: test account";
const OLD: &str = "test sign-in before update";
const OLDER: &str = "test sign-in from two saves ago";
const NEW: &str = "test sign-in after update";
const FAILED: i32 = -1;
const DUPLICATE: i32 = -25299;

struct Item {
    secret: String,
    asks: bool,
}

#[derive(Default)]
struct State {
    items: HashMap<String, Vec<Item>>,
    calls: Vec<&'static str>,
    fail_at: Option<usize>,
    stop_at: Option<usize>,
    refuse_write: Option<&'static str>,
    calls_that_may_ask: Vec<(&'static str, bool)>,
    refuse_delete: bool,
    prompts: usize,
}

impl State {
    fn step(&mut self, operation: &'static str) -> Result<(), i32> {
        self.calls.push(operation);
        assert_ne!(self.stop_at, Some(self.calls.len()), "simulated stop before {operation}");
        if self.fail_at == Some(self.calls.len()) { Err(FAILED) } else { Ok(()) }
    }

    fn item(&self, account: &str) -> Result<Option<&Item>, i32> {
        match self.items.get(account).map(Vec::as_slice) {
            None => Ok(None),
            Some([item]) => Ok(Some(item)),
            Some(_) => Err(DUPLICATE),
        }
    }
}

struct Prompt {
    shown: Sender<()>,
    answer: Mutex<Receiver<()>>,
}

struct Fake {
    allowed: AtomicBool,
    locked: AtomicBool,
    state: Mutex<State>,
    prompt: Option<Prompt>,
}

impl Fake {
    fn new() -> Self {
        Self { allowed: AtomicBool::new(true), locked: AtomicBool::new(false), state: Mutex::default(), prompt: None }
    }

    fn put(&self, account: &str, secret: &str, asks: bool) {
        lock(&self.state).items.entry(account.to_owned()).or_default().push(Item { secret: secret.to_owned(), asks });
    }
}

struct Quiet<'a>(&'a AtomicBool);

impl Drop for Quiet<'_> {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}

impl Keychain for Fake {
    type Quiet<'a> = Quiet<'a>;

    fn silence(&self) -> Result<Option<Self::Quiet<'_>>, i32> {
        let mut state = lock(&self.state);
        state.step("check interaction")?;
        if !self.allowed.load(SeqCst) {
            return Ok(None);
        }
        state.step("disable interaction")?;
        self.allowed.store(false, SeqCst);
        Ok(Some(Quiet(&self.allowed)))
    }

    fn read(&self, account: &str) -> Result<Option<String>, i32> {
        let mut state = lock(&self.state);
        state.calls_that_may_ask.push(("read", self.allowed.load(SeqCst)));
        state.step("read")?;
        let Some(item) = state.item(account)? else { return Ok(None) };
        let asks = item.asks || self.locked.load(SeqCst);
        let secret = item.secret.clone();
        if asks {
            if !self.allowed.load(SeqCst) {
                return Err(INTERACTION_NOT_ALLOWED);
            }
            state.prompts += 1;
            self.locked.store(false, SeqCst);
            drop(state);
            if let Some(prompt) = &self.prompt {
                prompt.shown.send(()).unwrap();
                lock(&prompt.answer).recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }
        Ok(Some(secret))
    }

    fn write(&self, account: &str, secret: &str, create: bool) -> Result<(), i32> {
        let mut state = lock(&self.state);
        state.calls_that_may_ask.push(("write", self.allowed.load(SeqCst)));
        state.step("find for write")?;
        let existing = state.item(account)?;
        if existing.is_none() && !create {
            return Ok(());
        }
        let asks = existing.is_some_and(|item| item.asks);
        let action = if existing.is_some() { "update" } else { "add" };
        state.step(action)?;
        if state.refuse_write == Some(account) {
            return Err(-128);
        }
        if self.locked.load(SeqCst) || (asks && !self.allowed.load(SeqCst)) {
            if !self.allowed.load(SeqCst) {
                return Err(INTERACTION_NOT_ALLOWED);
            }
            state.prompts += 1;
            self.locked.store(false, SeqCst);
        }
        state.items.insert(account.to_owned(), vec![Item { secret: secret.to_owned(), asks }]);
        Ok(())
    }

    fn remove(&self, account: &str) -> Result<(), i32> {
        let mut state = lock(&self.state);
        state.calls_that_may_ask.push(("remove", self.allowed.load(SeqCst)));
        state.step("find for delete")?;
        if state.item(account)?.is_none() {
            return Ok(());
        }
        let can_delete = account != OLD_ACCOUNT || !state.refuse_delete;
        if state.step("delete by reference").is_ok() && can_delete {
            state.items.remove(account);
        }
        state.step("check deletion")?;
        if state.item(account)?.is_some() { Err(FAILED) } else { Ok(()) }
    }
}

fn start(store: &Fake, access: Access, signed: bool) -> Result<Option<String>, Failure> {
    KeychainAccess::new().read(store, OLD_ACCOUNT, access, signed, |_| {})
}

fn expect(store: &Fake, secret: &str) {
    for _ in 0..2 {
        assert_eq!(start(store, Access::Silent, true), Ok(Some(secret.to_owned())));
    }
}

fn disconnect(store: &Fake) {
    KeychainAccess::new().delete(store, OLD_ACCOUNT, true, false).unwrap();
    assert!(lock(&store.state).items.is_empty());
    assert_eq!(start(store, Access::Silent, true), Ok(None));
}

#[test]
fn only_requested_reads_prompt() {
    for locked in [false, true] {
        let store = Fake::new();
        store.put(OLD_ACCOUNT, OLD, !locked);
        store.locked.store(locked, SeqCst);
        assert!(start(&store, Access::Silent, true).unwrap_err().denied());
        assert_eq!(lock(&store.state).prompts, 0);
        assert_eq!(start(&store, Access::UserRequested, true), Ok(Some(OLD.to_owned())));
        expect(&store, OLD);
        assert_eq!(lock(&store.state).prompts, 1);
        assert!(lock(&store.state).item(OLD_ACCOUNT).unwrap().is_none());
        disconnect(&store);
    }
}

#[test]
fn requested_reads_keep_migration_and_existing_items_quiet() {
    for own in [false, true] {
        let store = Fake::new();
        if own {
            store.put(OWN_ACCOUNT, NEW, false);
            store.locked.store(true, SeqCst);
        }
        store.put(OLD_ACCOUNT, OLD, true);
        let expected = if own { NEW } else { OLD };
        assert_eq!(start(&store, Access::UserRequested, true), Ok(Some(expected.to_owned())));
        let state = lock(&store.state);
        assert_eq!(state.prompts, 1);
        if own {
            assert_eq!(state.calls_that_may_ask, [("read", true), ("read", false)]);
        } else {
            assert_eq!(
                state.calls_that_may_ask,
                [("read", true), ("read", true), ("write", false), ("read", false), ("remove", false)]
            );
        }
        drop(state);
        disconnect(&store);
        assert!(
            lock(&store.state)
                .calls_that_may_ask
                .iter()
                .filter(|(op, _)| *op == "remove")
                .all(|(_, allowed)| !*allowed)
        );
    }
}

#[test]
fn signed_reads_migrate_only_a_readable_legacy_item() {
    for (own, old, asks, expected) in [(OLD, OLD, false, OLD), (OLD, NEW, false, NEW), (NEW, OLD, true, NEW)] {
        let store = Fake::new();
        store.put(OWN_ACCOUNT, own, false);
        store.put(OLD_ACCOUNT, old, asks);
        assert_eq!(start(&store, Access::UserRequested, true), Ok(Some(expected.to_owned())));
        expect(&store, expected);
        let state = lock(&store.state);
        assert_eq!(state.prompts, 0);
        assert_eq!(state.items.contains_key(OLD_ACCOUNT), asks);
        assert_eq!(state.calls.iter().filter(|&&op| op == "update").count(), (own != expected) as usize);
        drop(state);
        disconnect(&store);
    }
}

#[test]
fn earlier_and_unsigned_builds_use_the_legacy_account() {
    let access = KeychainAccess::new();
    let store = Fake::new();
    store.put(OLD_ACCOUNT, OLD, true);
    assert_eq!(start(&store, Access::UserRequested, false), Ok(Some(OLD.to_owned())));
    assert!(lock(&store.state).item(OWN_ACCOUNT).unwrap().is_none());
    access.delete(&store, OLD_ACCOUNT, false, false).unwrap();
    assert_eq!(start(&store, Access::Silent, true), Ok(None));

    // An earlier version can still save a newer sign-in that the signed app can read.
    store.put(OWN_ACCOUNT, OLD, false);
    access.save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, false, |_| {}).unwrap();
    expect(&store, NEW);
    // The old version can only disconnect its own entry.
    access.delete(&store, OLD_ACCOUNT, false, false).unwrap();
    expect(&store, NEW);
    // An unsigned build can save an item that needs its creator's permission to read.
    store.put(OLD_ACCOUNT, OLD, true);
    access.save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, false, |_| {}).unwrap();
    expect(&store, NEW);
    assert!(lock(&store.state).item(OLD_ACCOUNT).unwrap().is_some());
    disconnect(&store);
}

#[test]
fn nothing_requires_two_missing_items() {
    let store = Fake::new();
    assert_eq!(start(&store, Access::Silent, true), Ok(None));
    for step in [3, 4] {
        let store = Fake::new();
        lock(&store.state).fail_at = Some(step);
        assert_eq!(start(&store, Access::Silent, true).unwrap_err().code, Some(FAILED));
    }

    let store = Fake::new();
    store.put(OWN_ACCOUNT, OLD, true);
    assert!(start(&store, Access::Silent, true).unwrap_err().denied());
    store.put(OLD_ACCOUNT, NEW, false);
    assert_eq!(start(&store, Access::Silent, true), Ok(Some(NEW.to_owned())));
    disconnect(&store);
}

#[test]
fn read_failures_keep_the_newest_sign_in_across_two_starts() {
    for own in [None, Some(OLD), Some(NEW)] {
        for access in [Access::Silent, Access::UserRequested] {
            let setup = || {
                let store = Fake::new();
                if let Some(own) = own {
                    store.put(OWN_ACCOUNT, own, false);
                }
                store.put(OLD_ACCOUNT, NEW, false);
                store
            };
            let baseline = setup();
            assert_eq!(start(&baseline, access, true), Ok(Some(NEW.to_owned())));
            let calls = lock(&baseline.state).calls.clone();
            for (index, operation) in calls.into_iter().enumerate() {
                let step = index + 1;
                let store = setup();
                lock(&store.state).fail_at = Some(step);
                let result = start(&store, access, true);
                assert_ne!(result, Ok(None), "step {step}");
                if matches!(
                    operation,
                    "find for write" | "add" | "update" | "find for delete" | "delete by reference" | "check deletion"
                ) {
                    assert_eq!(result, Ok(Some(NEW.to_owned())), "step {step}");
                }
                expect(&store, NEW);
                disconnect(&store);
            }
        }
    }
}

#[test]
fn stops_between_keychain_calls_preserve_the_latest_sign_in() {
    for own in [None, Some(OLDER)] {
        for access in [Access::Silent, Access::UserRequested] {
            for saving in [false, true] {
                let setup = || {
                    let store = Fake::new();
                    if let Some(own) = own {
                        store.put(OWN_ACCOUNT, own, false);
                    }
                    store.put(OLD_ACCOUNT, OLD, false);
                    store
                };
                let run = |store: &Fake| {
                    if saving {
                        KeychainAccess::new().save(store, OLD_ACCOUNT, NEW, access, true, |_| {}).unwrap();
                    } else {
                        assert_eq!(start(store, access, true), Ok(Some(OLD.to_owned())));
                    }
                };
                let baseline = setup();
                run(&baseline);
                let count = lock(&baseline.state).calls.len();
                for step in 1..=count {
                    let store = setup();
                    lock(&store.state).stop_at = Some(step);
                    assert!(std::panic::catch_unwind(|| run(&store)).is_err());
                    let expected = {
                        let mut state = lock(&store.state);
                        state.stop_at = None;
                        if saving && state.item(OLD_ACCOUNT).unwrap().is_none_or(|item| item.secret == NEW) {
                            NEW
                        } else {
                            OLD
                        }
                    };
                    expect(&store, expected);
                    disconnect(&store);
                }
                expect(&baseline, if saving { NEW } else { OLD });
            }
        }
    }
}

#[test]
fn a_transient_write_failure_is_retried_silently() {
    let store = Fake::new();
    let baseline = Fake::new();
    KeychainAccess::new().save(&baseline, OLD_ACCOUNT, NEW, Access::UserRequested, true, |_| {}).unwrap();
    let adding = lock(&baseline.state).calls.iter().position(|&call| call == "add").unwrap();
    lock(&store.state).fail_at = Some(adding + 1);
    KeychainAccess::new().save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, true, |_| {}).unwrap();
    assert_eq!(
        lock(&store.state).calls_that_may_ask,
        [("write", false), ("write", true), ("write", false), ("read", false), ("remove", false)]
    );
    expect(&store, NEW);
}

#[test]
fn save_reports_a_readable_stale_item_that_could_not_be_removed() {
    let store = Fake::new();
    store.put(OLD_ACCOUNT, OLD, false);
    let mut state = lock(&store.state);
    state.refuse_write = Some(OLD_ACCOUNT);
    state.refuse_delete = true;
    drop(state);
    let error = KeychainAccess::new().save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, true, |_| {}).unwrap_err();
    assert_eq!(error.step, "remove old item after save");
}

#[test]
fn only_the_first_requested_write_can_prompt_and_a_refusal_is_final() {
    for access in [Access::UserRequested, Access::Silent] {
        let store = Fake::new();
        store.locked.store(access == Access::UserRequested, SeqCst);
        KeychainAccess::new().save(&store, OLD_ACCOUNT, NEW, access, true, |_| {}).unwrap();
        let state = lock(&store.state);
        let interactive = access == Access::UserRequested;
        assert_eq!(state.prompts, usize::from(interactive));
        assert_eq!(
            state.calls_that_may_ask,
            [("write", false), ("write", interactive), ("read", false), ("remove", false)]
        );
    }

    let store = Fake::new();
    lock(&store.state).refuse_write = Some(OWN_ACCOUNT);
    assert!(
        KeychainAccess::new().save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, true, |_| {}).unwrap_err().denied()
    );
    assert_eq!(lock(&store.state).calls_that_may_ask, [("write", false), ("write", true)]);
}

#[test]
fn save_keeps_the_new_value_when_an_unreadable_legacy_item_cannot_be_deleted() {
    let store = Fake::new();
    store.put(OLD_ACCOUNT, OLD, true);
    lock(&store.state).refuse_delete = true;
    let logs = Mutex::new(Vec::new());
    KeychainAccess::new()
        .save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, true, |error| lock(&logs).push(error))
        .unwrap();
    assert_eq!(
        lock(&logs).as_slice(),
        &[
            Failure::status("update old item", INTERACTION_NOT_ALLOWED),
            Failure::status("remove old item after save", FAILED),
        ]
    );
    expect(&store, NEW);
    let mut state = lock(&store.state);
    assert_eq!(state.prompts, 0);
    assert_eq!(state.item(OLD_ACCOUNT).unwrap().unwrap().secret, OLD);
    state.refuse_delete = false;
    drop(state);
    disconnect(&store);
}

#[test]
fn disconnect_checks_both_accounts_and_leaves_duplicates_alone() {
    let store = Fake::new();
    store.put(OLD_ACCOUNT, OLD, false);
    store.put(OLD_ACCOUNT, NEW, true);
    store.put(OWN_ACCOUNT, NEW, false);
    let access = KeychainAccess::new();
    assert_eq!(access.delete(&store, OLD_ACCOUNT, true, false).unwrap_err().code, Some(DUPLICATE));
    let mut state = lock(&store.state);
    assert_eq!(state.items[OLD_ACCOUNT].len(), 2);
    assert!(!state.items.contains_key(OWN_ACCOUNT));
    assert!(state.items.get_mut(OLD_ACCOUNT).unwrap().pop().is_some());
    drop(state);
    disconnect(&store);

    for step in 1..=8 {
        let store = Fake::new();
        store.put(OWN_ACCOUNT, NEW, false);
        store.put(OLD_ACCOUNT, OLD, true);
        lock(&store.state).fail_at = Some(step);
        assert_eq!(access.delete(&store, OLD_ACCOUNT, true, false).unwrap_err().code, Some(FAILED));
        disconnect(&store);
    }
}

#[test]
fn saves_and_disconnects_take_turns_with_reads() {
    let access = KeychainAccess::new();
    let (shown, asking) = channel();
    let (answer, answered) = channel();
    let store = Fake { prompt: Some(Prompt { shown, answer: Mutex::new(answered) }), ..Fake::new() };
    // An older build saved a new legacy sign-in just before the read got its turn.
    store.put(OLD_ACCOUNT, OLDER, true);
    access.save(&store, OLD_ACCOUNT, NEW, Access::UserRequested, false, |_| {}).unwrap();
    std::thread::scope(|scope| {
        let prompted = scope.spawn(|| access.read(&store, OLD_ACCOUNT, Access::UserRequested, true, |_| {}));
        asking.recv_timeout(Duration::from_secs(5)).unwrap();
        let count = lock(&store.state).calls.len();
        let began = Instant::now();
        let silent = scope.spawn(|| access.read(&store, OLD_ACCOUNT, Access::Silent, true, |_| {}).unwrap_err());
        let save =
            scope.spawn(|| access.save(&store, OLD_ACCOUNT, OLD, Access::UserRequested, true, |_| {}).unwrap_err());
        let delete = scope.spawn(|| access.delete(&store, OLD_ACCOUNT, true, false).unwrap_err());
        for failure in [silent.join().unwrap(), save.join().unwrap(), delete.join().unwrap()] {
            assert_eq!(failure, Failure::status("wait for interaction", INTERACTION_TIMED_OUT));
            assert!(!failure.denied());
        }
        assert!(began.elapsed() >= Duration::from_secs(1));
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(lock(&store.state).calls.len(), count);
        answer.send(()).unwrap();
        assert_eq!(prompted.join().unwrap(), Ok(Some(NEW.to_owned())));
    });
    assert_eq!(lock(&store.state).prompts, 1);
    assert!(store.allowed.load(SeqCst));
    assert!(lock(&store.state).item(OLD_ACCOUNT).unwrap().is_none());
    expect(&store, NEW);
    access.save(&store, OLD_ACCOUNT, OLD, Access::UserRequested, true, |_| {}).unwrap();
    expect(&store, OLD);
    access.delete(&store, OLD_ACCOUNT, true, false).unwrap();
    assert_eq!(start(&store, Access::Silent, true), Ok(None));
}

#[test]
fn timelychurch_forgetting_waits_for_an_open_question() {
    let access = KeychainAccess::new();
    let (shown, asking) = channel();
    let (answer, answered) = channel();
    let (done, finished) = channel();
    let store = Fake { prompt: Some(Prompt { shown, answer: Mutex::new(answered) }), ..Fake::new() };
    store.put(OLD_ACCOUNT, OLD, true);
    std::thread::scope(|scope| {
        let prompted = scope.spawn(|| access.read(&store, OLD_ACCOUNT, Access::UserRequested, true, |_| {}));
        asking.recv_timeout(Duration::from_secs(5)).unwrap();
        scope.spawn(|| done.send(access.delete(&store, OLD_ACCOUNT, true, true)).unwrap());
        assert_eq!(finished.recv_timeout(Duration::from_millis(1100)), Err(std::sync::mpsc::RecvTimeoutError::Timeout));
        answer.send(()).unwrap();
        assert_eq!(prompted.join().unwrap(), Ok(Some(OLD.to_owned())));
        assert_eq!(finished.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
    });
    assert_eq!(start(&store, Access::Silent, true), Ok(None));
}

#[test]
fn interaction_is_restored_on_unwind_and_preserves_a_disabled_setting() {
    let access = KeychainAccess::new();
    let store = Fake::new();
    store.put(OLD_ACCOUNT, OLD, true);
    let result = std::panic::catch_unwind(|| {
        let _turn = access.turn(false).unwrap();
        let _quiet = quiet(&store).unwrap();
        assert!(!store.allowed.load(SeqCst));
        panic!("simulated panic");
    });
    assert!(result.is_err());
    assert_eq!(access.read(&store, OLD_ACCOUNT, Access::UserRequested, false, |_| {}), Ok(Some(OLD.to_owned())));
    store.allowed.store(false, SeqCst);
    assert!(access.read(&store, OLD_ACCOUNT, Access::Silent, false, |_| {}).unwrap_err().denied());
    assert!(!store.allowed.load(SeqCst));
}
