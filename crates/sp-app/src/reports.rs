//! Anonymous reports: how SoftPresenter runs on the computers it is used on, and what goes
//! wrong, sent to the SoftPresenter project so problems are found and fixed.
//! `docs/anonymous-reports.md` lists every field, and `PRIVACY.md` says it in plain words.
//!
//! **What is sent:** the app's version, the computer (system, processor, memory, graphics, the
//! displays' sizes), how many screens are set up and on, a row for each minute of how the app
//! ran (processor and memory, how long the operator's window and the screens took to draw, what
//! kinds of thing were on screen), events as codes, how many times each view and tool was used,
//! problem lines that can't hold a name, and any crash. **Never sent:** the words or titles of
//! songs, Bible text, the names of files, folders, displays, screens or people, the computer's
//! name, addresses, passwords, the log, anything typed. The report is built from the closed
//! types of `format` and checked by `check` before it is kept for sending.
//!
//! **When:** reports are on unless the person turns them off (in the European Union, the rest
//! of the European Economic Area and the United Kingdom they are off unless the person turns
//! them on: `region`), but nothing is counted, written or sent until they have been told: the setup's step has been passed, or the one-time notice
//! shown (`should_tell`). Then one report every fifteen minutes, one as the app quits and one
//! for a crash, none sooner than a minute after being told (in a later run, a crash that waits
//! and the report at quit go at once). A freeze brings the next report forward. Turning them off
//! stops at once and deletes what was waiting. A test copy never sends (`environment`).
//!
//! **A run that ends without quitting** loses at most its last minute: the next report is kept on
//! disk as it grows, and the next start sends it, with how the run ended (`this_run`). The report of a
//! panic that ended it goes within seconds (`watcher`).
//!
//! **Off holds:** the choice is followed in memory at once, and kept on disk by a thread of its own
//! (`keeper`), which waits for no network and tries again until it is kept. A choice that is on disk
//! and can't be read counts as off, everywhere (`read_saved`).
//!
//! All of it is done on a thread of its own. The threads that draw only add to a few numbers
//! (`stats`); the reporter reads them every five seconds. Nothing waits on the network except
//! that thread; at quit the app gives it two seconds at the most, from its event loop.

mod app_facts;
pub mod check;
pub mod drawing;
pub mod facts;
pub mod format;
pub mod info;
pub mod region;
pub mod sample;
pub mod scrub;
pub mod stats;
pub mod this_run;
pub mod ui;
pub mod watcher;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::log_scrub::Scrubber;
pub use facts::{Facts, GpuFacts};

/// Where the reports of a public build go: the SoftPresenter project's own server. Not a
/// secret: the route takes a report from anyone, and checks it strictly. Reports of a problem and
/// requests go there too (`report_request`).
pub(crate) const SERVER: &str = "https://reports.softpresenter.com";
const ROUTE: &str = "/v1/public/report";

/// How much waits on disk for the network to come back, at the most; the oldest go.
pub const QUEUE_LIMIT: u64 = 256 * 1024;
const TICK: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(15 * 60);
/// Nothing is sent sooner than this after the person was told (or after the app started), so
/// that turning reports off in the first minute means nothing ever left.
const NOT_BEFORE: Duration = Duration::from_secs(60);
/// How often the next report is written to disk as it stands, in case the run ends without
/// quitting, and how soon after that a freeze may have it written again.
const KEEP_EVERY: Duration = Duration::from_secs(60);
const KEEP_FROZEN: Duration = Duration::from_secs(15);
/// A freeze brings the next report forward, but never to sooner than this after the last one: a
/// computer that freezes time after time sends one in five minutes.
const EARLY: Duration = Duration::from_secs(5 * 60);
const QUIT_BUDGET: Duration = Duration::from_secs(2);
/// How long of those two seconds the last report waits for what is asked of the computer
/// (`Reporter::computer_known`), once it is on disk; without the answer the next start sends it.
const QUIT_ASK: Duration = Duration::from_secs(1);
/// A computer that hasn't said what it is by then is reported without.
const ASKED_ENOUGH: Duration = Duration::from_secs(60);
/// How long a choice waits for its save, at the most, so that it is most often on disk before
/// anything else can happen. A slow disk holds the window no longer than this.
const KEEP_WAIT: Duration = Duration::from_millis(50);
/// How long how reporting stands is waited for while another thread looks at it or changes it.
const STANDING_WAIT: Duration = Duration::from_millis(10);
/// How soon a save that failed is tried again; and while the app quits.
const KEEP_AGAIN: Duration = Duration::from_secs(5);
const KEEP_AGAIN_QUITTING: Duration = Duration::from_millis(200);
/// How many reports one round sends at the most (the server takes six a minute from an install).
const A_ROUND: usize = 4;

// ---------------------------------------------------------------------------------------------
// Where to send, and whether to

/// Where reports go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub url: String,
    /// A test copy pointed at a server on this computer, which may use plain http.
    pub local: bool,
}

/// Where this copy of the app sends its reports, or nowhere. A test copy never sends: one run
/// with `SOFTPRESENTER_QUIET`, with a data folder of its own (`SOFTPRESENTER_DATA`), or only to
/// save a picture (`quiet_run`). The one exception is the testing aid below.
fn environment(quiet_run: bool, var: impl Fn(&str) -> Option<String>) -> Option<Target> {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    // Testing aid: SOFTPRESENTER_REPORTS_TEST_URL=http://127.0.0.1:<port> sends a test copy's
    // reports to a server on this computer, for the end-to-end test. Honoured only together
    // with SOFTPRESENTER_DATA, and only for 127.0.0.1 or localhost (`is_local_test_address`).
    if let Some(address) = var("SOFTPRESENTER_REPORTS_TEST_URL").filter(|address| !address.is_empty()) {
        let address = address.trim().trim_end_matches('/').to_owned();
        return (set("SOFTPRESENTER_DATA") && is_local_test_address(&address))
            .then(|| Target { url: format!("{address}{ROUTE}"), local: true });
    }
    if quiet_run || set("SOFTPRESENTER_QUIET") || set("SOFTPRESENTER_DATA") {
        return None;
    }
    Some(Target { url: format!("{SERVER}{ROUTE}"), local: false })
}

/// Whether a testing aid's address is a server on this computer and nothing else: `http://`,
/// then exactly 127.0.0.1 or localhost, with a port at most and no path (a last / already taken
/// off). The whole of what follows `http://` is looked at, so `127.0.0.1:1@elsewhere`, whose
/// host is elsewhere, is not taken for this computer. Integration requests' testing aid uses it
/// too.
pub(crate) fn is_local_test_address(address: &str) -> bool {
    address.strip_prefix("http://").is_some_and(|authority| {
        let (host, port) = authority.split_once(':').unwrap_or((authority, "1"));
        matches!(host, "127.0.0.1" | "localhost")
            && (1..=5).contains(&port.len())
            && port.bytes().all(|b| b.is_ascii_digit())
    })
}

// ---------------------------------------------------------------------------------------------
// What the window and the thread share

#[derive(Default)]
struct State {
    /// Whether reports are on: the person's choice, or where they have made none, how reports
    /// start where the computer is (off until that is known).
    enabled: bool,
    /// The choice the person made, if they have made one. It always wins.
    chosen: Option<bool>,
    /// How reports start where the computer is (`region`), once the reporter's thread has asked.
    starts_on: Option<bool>,
    /// The person has been told that reports are on (the setup's step, or the notice).
    seen: bool,
    config_changed: bool,
    install_id: String,
    /// Changes to what is kept between runs: how many were made, and how many of them are on disk.
    asked: u64,
    kept: u64,
    /// The person made one of those changes, and the last try to keep it failed.
    unsaved: bool,
    by_person: bool,
    /// What waits to be sent is to be deleted, and hasn't been yet.
    clear: bool,
    /// The last try to delete it failed.
    undeleted: bool,
    /// Goes up when reports are turned off and when the number is reset: what was gathered before
    /// is never kept or sent after, even when reports are on again by the reporter's next round.
    epoch: u64,
    /// When that was: times in reports count from it, so that the moment the app started doesn't tie
    /// a new number to the old one.
    epoch_began: Option<Instant>,
    /// The app is quitting: a save that failed is tried again sooner.
    leaving: bool,
    facts: Option<Facts>,
    gpu: Option<GpuFacts>,
    /// See what's sent: asked for, and the report as JSON once the thread has made it.
    preview_asked: bool,
    preview: Option<String>,
    quit: bool,
    quit_done: bool,
    /// The reporter's first round is over: whether reports are on, and may be counted and sent,
    /// is known (a start that fails waits for it, `start_failed`).
    first_round_done: bool,
    /// How many reports have gone this run, and why the last try failed, if it did.
    sent: u64,
    last_error: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    /// Where reports go; nowhere in a test copy.
    target: Option<Target>,
    folder: PathBuf,
    /// Held while a file that waits is written, and while those that wait are deleted. Taken
    /// before `state`, never while holding it, and never by the window.
    files: Mutex<()>,
}

impl Shared {
    fn new(state: State, target: Option<Target>, folder: PathBuf) -> Shared {
        Shared { state: Mutex::new(state), wake: Condvar::new(), target, folder, files: Mutex::new(()) }
    }

    fn files(&self) -> MutexGuard<'_, ()> {
        self.files.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Waits, at most `most`, until every change is on disk, or a try to keep it has failed. How
    /// reporting stands then.
    fn wait_kept(&self, most: Duration) -> Standing {
        let kept = self.wake.wait_timeout_while(lock(self), most, |state| state.asked != state.kept && !state.unsaved);
        self.stands(&kept.unwrap_or_else(std::sync::PoisonError::into_inner).0)
    }

    fn stands(&self, state: &State) -> Standing {
        Standing {
            enabled: state.enabled,
            starts_on: state.starts_on.unwrap_or(true),
            seen: state.seen,
            may_send: self.target.is_some(),
            install_id: state.install_id.clone(),
            sent: state.sent,
            last_error: state.last_error.clone(),
            unsaved: state.unsaved,
            undeleted: state.undeleted,
        }
    }

    /// How reporting stands, for one who must not be held up: `None` if the lock isn't free within
    /// `STANDING_WAIT`.
    fn standing(&self) -> Option<Standing> {
        let began = Instant::now();
        loop {
            match self.state.try_lock() {
                Ok(state) => return Some(self.stands(&state)),
                Err(std::sync::TryLockError::Poisoned(state)) => return Some(self.stands(&state.into_inner())),
                Err(std::sync::TryLockError::WouldBlock) if began.elapsed() >= STANDING_WAIT => return None,
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_micros(200)),
            }
        }
    }
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
/// True while reports are on, the person has been told, and this copy may send: the panic hook
/// reads it, and writes nothing down otherwise.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Reports were switched on or off (in Settings, the setup or `sp reports`): the one-time
/// notice's question, if it still waits, has been answered there.
static CHOSEN: AtomicBool = AtomicBool::new(false);
/// A change couldn't be kept, and the person hasn't been told yet (`unsaved_since`).
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// The window has told the reporter how things stand, which it does only once it is up.
static OPENED: AtomicBool = AtomicBool::new(false);
/// The watchdog noted a freeze the reporter hasn't looked at yet.
static FROZE: AtomicBool = AtomicBool::new(false);
/// When the last panic was, in the counters' milliseconds; nought when there was none lately.
static PANICKED_AT: AtomicU64 = AtomicU64::new(0);

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where the reporter keeps its files: its settings (on or off, told or not, the install's
/// random number), the reports waiting for the network, a crash waiting to be sent. Beside the
/// log, which is this computer's own place, and not in the library: a library copied or synced
/// to another computer must not bring "already told" and the same number with it.
fn reports_folder() -> Option<PathBuf> {
    crate::applog::folder().map(|dir| dir.join("anonymous-reports"))
}

/// What is kept between runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// The person's choice, on or off; nothing while they have made none, and then reports
    /// start as they do where the computer is (`region::starts_on`).
    pub enabled: Option<bool>,
    pub seen: bool,
    pub install_id: String,
}

impl Default for Saved {
    /// No choice made, and nobody has been told yet.
    fn default() -> Saved {
        Saved { enabled: None, seen: false, install_id: String::new() }
    }
}

/// The settings as they were left. No file means no choice made and not yet told, so the person
/// is told before anything is sent. A file that is there and can't be read, or was only half
/// written, may have held Off: it counts as Off wherever the computer is, until the person turns
/// reports on.
pub fn read_saved(folder: &Path) -> Saved {
    let mut saved = match std::fs::read(folder.join("settings.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Saved::default()),
        Err(_) => None,
    }
    .unwrap_or_else(|| {
        crate::applog::event("reports", "the settings of the anonymous reports can't be read: they count as off");
        Saved { enabled: Some(false), seen: true, install_id: String::new() }
    });
    if !check::is_hex32(&saved.install_id) {
        saved.install_id = random_hex();
    }
    saved
}

/// Keeps the settings, whole or not at all. Off is kept even on a disk with no room for the new
/// file: it is written over the old one (`off_in_place`), or that is emptied. A file left half
/// written, or empty, counts as off (`read_saved`).
/// When neither can be done (a disk that can't be written to at all) and the app then ends, the
/// next start reads the old file, and if that says on, reports are on again: nothing is left to
/// tell it otherwise. The person has been told that by then (`unsaved_since`).
pub fn write_saved(folder: &Path, saved: &Saved) -> std::io::Result<()> {
    use std::io::Write;
    let (path, part) = (folder.join("settings.json"), folder.join("settings.json.part"));
    let whole = || {
        std::fs::create_dir_all(folder)?;
        let mut file = std::fs::File::create(&part)?;
        file.write_all(serde_json::to_string_pretty(saved)?.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, &path)
    };
    let Err(error) = whole() else { return Ok(()) };
    let _ = std::fs::remove_file(&part);
    if saved.enabled == Some(false) && (off_in_place(&path, saved).is_ok() || std::fs::File::create(&path).is_ok()) {
        return Ok(());
    }
    Err(error)
}

/// Off written over the old settings, in the room they have: without its line breaks it is shorter,
/// and spaces make up the rest, which every version reads. (A version before this one reads an
/// empty file as no choice made.) It begins as the old ones do, so that wherever the writing stops, what
/// is there says off or can't be read, and never that no choice was made.
fn off_in_place(path: &Path, saved: &Saved) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
    let room = usize::try_from(file.metadata()?.len()).unwrap_or(usize::MAX);
    let mut text = serde_json::to_string(saved)?.replacen('{', "{\n  ", 1);
    if text.len() > room || room > 4096 {
        return Err(std::io::Error::other("the old settings are of another length"));
    }
    text.extend(std::iter::repeat_n(' ', room - text.len()));
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// A random number as 32 hex digits: made from nothing about the computer or the person.
pub fn random_hex() -> String {
    sp_model::Uuid::new_v4().simple().to_string()
}

// ---------------------------------------------------------------------------------------------
// The calls the app makes (each cheap, and none waiting)

/// Reads the settings and starts the reporter's thread, which sleeps until there is something
/// to do. `quiet_run` is a run that only saves a picture. `alone`: this copy is known to be the only
/// one on its data folder (`one_copy`); one that isn't leaves alone what another may be keeping of
/// its run, and keeps nothing of its own.
pub fn start(quiet_run: bool, alone: bool) {
    let Some(folder) = reports_folder() else { return };
    let target = environment(quiet_run, |name| std::env::var(name).ok());
    let saved = read_saved(&folder);
    let shared = Arc::new(Shared::new(
        State {
            // With no choice made, off until the reporter's thread has asked where the computer is.
            enabled: saved.enabled.unwrap_or(false),
            chosen: saved.enabled,
            seen: saved.seen,
            install_id: saved.install_id.clone(),
            ..State::default()
        },
        target,
        folder,
    ));
    if SHARED.set(shared.clone()).is_err() {
        return;
    }
    let keeping = shared.clone();
    let _ = std::thread::Builder::new().name("reports keeper".to_owned()).spawn(move || keeper(&keeping));
    let reporter = Reporter { alone, ..Reporter::new(shared, saved) };
    let _ = std::thread::Builder::new().name("reports".to_owned()).spawn(move || reporter.run());
    let _ = std::thread::Builder::new().name("reports watchdog".to_owned()).spawn(watchdog);
}

/// Whether this build has the anonymous reports at all: their reporter was started. Where it
/// wasn't, the setup's Ready step has no Reports line and nothing here is drawn or counted.
pub fn offered() -> bool {
    SHARED.get().is_some()
}

/// The graphics the app chose, once it has.
pub fn gpu_chosen(chosen: &sp_render::wgpu::AdapterInfo) {
    if let Some(shared) = SHARED.get() {
        lock(shared).gpu = Some(GpuFacts {
            name: chosen.name.clone(),
            backend: format!("{:?}", chosen.backend),
            driver: format!("{} {}", chosen.driver, chosen.driver_info).trim().to_owned(),
            device_type: format!("{:?}", chosen.device_type),
        });
    }
}

/// The graphics the app chose, for Report a Problem's details, asked from the window's thread:
/// `Some(None)` before it has chosen, or where the reporter wasn't started; `None` while the
/// reporter's thread holds the lock this moment, so the caller asks again at its next turn rather
/// than wait (as `set_facts` never waits).
pub fn gpu_facts() -> Option<Option<GpuFacts>> {
    let Some(shared) = SHARED.get() else { return Some(None) };
    gpu_in(&shared.state)
}

/// The graphics in the reporter's state without waiting: `None` only while another thread holds
/// the lock. A lock left poisoned by a thread that panicked holding it is read all the same (as
/// `lock` does), or the caller would ask again for ever and never begin.
fn gpu_in(state: &Mutex<State>) -> Option<Option<GpuFacts>> {
    match state.try_lock() {
        Ok(state) => Some(state.gpu.clone()),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner().gpu.clone()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// The window's latest facts. Never waits: if the reporter holds the lock this time, the next
/// call brings the same.
pub fn set_facts(facts: Facts) {
    OPENED.store(true, Ordering::Relaxed);
    if let Some(shared) = SHARED.get()
        && let Ok(mut state) = shared.state.try_lock()
    {
        state.facts = Some(facts);
    }
}

/// How reporting stands, for Settings, the setup and `sp reports`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub enabled: bool,
    /// How reports start where the computer is: on, or (the EU, the EEA and the UK) off.
    pub starts_on: bool,
    pub seen: bool,
    /// False in a test copy, which never sends whatever the switch says.
    pub may_send: bool,
    pub install_id: String,
    pub sent: u64,
    pub last_error: Option<String>,
    /// The last change (on, off, a new number) couldn't be kept on disk yet: it is tried again.
    pub unsaved: bool,
    /// What waited before an Off or a new number couldn't be deleted yet: nothing is sent until it is.
    pub undeleted: bool,
}

/// How reporting stands; nothing where there is no reporter (or its lock isn't free for longer
/// than `STANDING_WAIT`, which holds nobody up: it is held for a look at the state or a change of it,
/// never while a file is written or a report is sent).
pub fn standing() -> Option<Standing> {
    SHARED.get()?.standing()
}

/// Turns reports on or off, as the person chose (which also means they have been told). Off stops
/// at once, here: nothing more is counted, written down or sent, and a report on its way is given
/// up unless it has been handed to the system. The `keeper` then keeps the choice and deletes what waited,
/// and is waited for a moment (`KEEP_WAIT`).
///
/// Three limits, known and left: ending the app by force during a save slower than that moment loses
/// the choice. A new number that can't be saved is used in this run, and the old one is back at the
/// next start (the person is told). And where the lock that keeps the app to one copy can't be had and two run on one
/// folder, Off in one doesn't stop the other, whose next change is saved over it.
///
/// How reporting stands with the choice made; nothing where there is no reporter.
pub fn set_enabled(enabled: bool) -> Option<Standing> {
    let shared = SHARED.get()?;
    CHOSEN.store(true, Ordering::Relaxed);
    Some(choose(shared, enabled))
}

fn choose(shared: &Shared, enabled: bool) -> Standing {
    let mut state = lock(shared);
    if state.enabled == enabled && state.seen && state.chosen == Some(enabled) {
        return shared.stands(&state);
    }
    state.enabled = enabled;
    state.chosen = Some(enabled);
    state.seen = true;
    if !enabled {
        ACTIVE.store(false, Ordering::Relaxed);
        stats::switch_off();
        watcher::stop_soon();
        state.start_anew();
    }
    state.by_person = true;
    state.changed();
    drop(state);
    shared.wake.notify_all();
    shared.wait_kept(KEEP_WAIT)
}

/// The person has been told that reports are on: the setup's step was passed, or the notice
/// shown. From now (and no sooner than a minute from now) reports may go.
pub fn mark_seen() {
    if let Some(shared) = SHARED.get() {
        let mut state = lock(shared);
        if !state.seen {
            state.seen = true;
            state.changed();
            shared.wake.notify_all();
        }
    }
}

/// The setup was finished on its Ready step, where the Reports line is: the person has seen how reports stand
/// (on, or off where they start off) and left them so. That is kept as their choice, so a
/// computer taken to another region later doesn't change it unasked.
pub fn confirm_shown() {
    if let Some(shared) = SHARED.get()
        && lock(shared).confirm()
    {
        shared.wake.notify_all();
    }
}

impl State {
    /// How reports stand is kept as the person's choice, and they have been told. Nothing
    /// while where the computer is has not been asked yet. True when anything changed.
    fn confirm(&mut self) -> bool {
        if self.starts_on.is_none() || (self.seen && self.chosen.is_some()) {
            return false;
        }
        self.chosen = Some(self.enabled);
        self.seen = true;
        self.changed();
        true
    }

    /// What is kept between runs changed: the keeper and the reporter have something to do.
    fn changed(&mut self) {
        self.config_changed = true;
        self.asked += 1;
    }

    /// Nothing gathered until now may be kept or sent any more.
    fn start_anew(&mut self) {
        self.epoch += 1;
        self.epoch_began = Some(Instant::now());
        self.clear = true;
        stats::restart_reported();
    }
}

/// Keeps the changes on disk and deletes what waited, for as long as the app runs. On a thread of
/// its own, so that neither waits for a report that is being sent.
fn keeper(shared: &Shared) {
    loop {
        drop(shared.wake.wait_while(lock(shared), |state| state.asked == state.kept));
        let tried = keep(shared);
        let state = lock(shared);
        if state.asked != state.kept && state.asked == tried {
            let leaving = state.leaving;
            let again = if leaving { KEEP_AGAIN_QUITTING } else { KEEP_AGAIN };
            let waiting = |state: &mut State| state.asked == tried && state.leaving == leaving;
            drop(shared.wake.wait_timeout_while(state, again, waiting));
        }
    }
}

/// One try to keep what changed, and to delete what is to go. Returns which change it was.
fn keep(shared: &Shared) -> u64 {
    let _files = shared.files();
    let (saved, clear, epoch, asked) = {
        let state = lock(shared);
        let saved = Saved { enabled: state.chosen, seen: state.seen, install_id: state.install_id.clone() };
        (saved, state.clear, state.epoch, state.asked)
    };
    let delete = || !clear || clear_waiting(&shared.folder);
    // Ended between the two: Off is on disk already, and the next start deletes the rest. A new
    // number, or On, is kept only once nothing old is left: until then the old settings stay on disk
    // with what was made under them, or the next start would send that under the new ones. If the app
    // ends before then, the next start has the old number and its own reports, and may send them
    // under it; the person was told that the change isn't saved.
    let (written, deleted) = if saved.enabled == Some(false) {
        let written = write_saved(&shared.folder, &saved);
        (written, delete())
    } else {
        let deleted = delete();
        let written = if deleted {
            write_saved(&shared.folder, &saved)
        } else {
            Err(std::io::Error::other("what waited to be sent couldn't be deleted"))
        };
        (written, deleted)
    };
    let mut state = lock(shared);
    // Until it is all gone nothing is sent (`Reporter::still`), so nothing old can be.
    if deleted && state.epoch == epoch {
        state.clear = false;
    }
    let stuck = !deleted && !state.undeleted;
    state.undeleted = !deleted;
    let unsaved = written.is_err() && state.by_person;
    let first = unsaved && !state.unsaved;
    state.unsaved = unsaved;
    if written.is_ok() && deleted {
        state.kept = asked;
        state.by_person = state.asked != asked;
    }
    drop(state);
    shared.wake.notify_all();
    if first {
        UNSAVED.store(true, Ordering::Relaxed);
    }
    if stuck {
        let line = "what waited to be sent couldn't be deleted, and is tried again: nothing is sent until it is";
        crate::applog::event("reports", line);
    }
    if let (true, Err(error)) = (first, written) {
        crate::applog::event("reports", &format!("the choice couldn't be saved, and is tried again: {error}"));
    }
    asked
}

/// True once after a change couldn't be kept: the person is told.
pub fn unsaved_since() -> bool {
    UNSAVED.swap(false, Ordering::Relaxed)
}

/// True once after reports were switched on or off: the notice's question, if it waits, goes.
pub fn chosen_since() -> bool {
    CHOSEN.swap(false, Ordering::Relaxed)
}

/// Whether the one-time notice is owed: reports are on, this copy may send, and the person has
/// not been told. (A test copy never sends, so it says nothing; where reports start off,
/// nothing is on, so there is nothing to announce.)
pub fn should_tell() -> bool {
    SHARED.get().is_some_and(|shared| {
        shared.target.is_some()
            && shared.state.try_lock().is_ok_and(|state| state.starts_on.is_some() && state.enabled && !state.seen)
    })
}

/// Asks for a new random install number. What was waiting to be sent under the old one goes.
pub fn new_install_id() {
    if let Some(shared) = SHARED.get() {
        reset_id(shared);
    }
}

fn reset_id(shared: &Shared) {
    let mut state = lock(shared);
    state.install_id = random_hex();
    state.start_anew();
    state.by_person = true;
    state.changed();
    drop(state);
    shared.wake.notify_all();
    shared.wait_kept(KEEP_WAIT);
}

/// The same, as `sp reports reset-id` says it: never the id itself.
pub(crate) fn new_id_asked() -> Result<crate::control::Reply, String> {
    new_install_id();
    let (clear, unsaved) = {
        let state = lock(SHARED.get().ok_or("The reports aren't ready; try again.")?);
        (state.clear, state.unsaved)
    };
    let mut text = "The anonymous id is a new random number. ".to_owned();
    text.push_str(if clear {
        "What waited under the old one isn't deleted yet; nothing is sent until it is."
    } else {
        "What waited under the old one was deleted."
    });
    if unsaved {
        text.push(' ');
        text.push_str(ui::unsaved_words());
    }
    Ok(crate::control::Reply::done(text))
}

/// See what's sent: asks the reporter's thread for the next report as it stands now.
pub fn ask_preview() {
    if let Some(shared) = SHARED.get() {
        let mut state = lock(shared);
        state.preview_asked = true;
        state.preview = None;
        shared.wake.notify_all();
    }
}

/// The report asked for with `ask_preview`, as JSON, once it has been made.
pub fn preview() -> Option<String> {
    SHARED.get()?.state.try_lock().ok()?.preview.clone()
}

/// The same, waited for (the command line's `sp reports show`): two seconds at the most.
pub fn preview_now() -> Option<String> {
    let shared = SHARED.get()?;
    ask_preview();
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut state = lock(shared);
    while state.preview.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        state = shared.wake.wait_timeout(state, left).map_or_else(|e| e.into_inner().0, |(state, _)| state);
    }
    state.preview.clone()
}

/// `sp reports`, `reports show`, `reports on`, `reports off`, `reports reset-id`: what Settings ›
/// About does, from the command line.
pub fn ctl(args: &[String]) -> Result<crate::control::Reply, String> {
    use crate::control::Reply;
    let usage = "reports | reports show | reports on | reports off | reports reset-id";
    let said = |standing: &Standing| {
        let mut text =
            if standing.enabled { "Anonymous reports are on." } else { "Anonymous reports are off." }.to_owned();
        if !standing.may_send {
            text.push_str(" This is a test copy: it never sends them.");
        } else if standing.enabled && !standing.seen {
            text.push_str(" Nothing is sent until the notice that says so has been shown.");
        }
        if standing.sent > 0 {
            text.push_str(&format!(" Sent since the app started: {}.", standing.sent));
        }
        if let Some(why) = &standing.last_error {
            text.push_str(&format!(" The last try did not go: {why}."));
        }
        if standing.unsaved {
            text.push(' ');
            text.push_str(ui::unsaved_words());
        }
        if standing.undeleted {
            text.push_str(" What waited to be sent couldn't be deleted yet: nothing is sent until it is.");
        }
        let data = serde_json::json!({
            "on": standing.enabled,
            "starts_on": standing.starts_on,
            "told": standing.seen,
            "may_send": standing.may_send,
            "anonymous_id": standing.install_id,
            "sent": standing.sent,
            "saved": !standing.unsaved,
            "deleted": !standing.undeleted,
        });
        Reply::with(text, data)
    };
    let standing = || standing().ok_or_else(|| "The reports aren't ready; try again.".to_owned());
    match args.get(1).map(|word| word.to_lowercase()).as_deref() {
        None => Ok(said(&standing()?)),
        Some("show") if args.len() == 2 => {
            let report = preview_now().ok_or("The report could not be made in time; try again.")?;
            let data = serde_json::from_str(&report).unwrap_or_default();
            Ok(Reply::with(report, data))
        }
        Some(word @ ("on" | "off")) if args.len() == 2 => {
            // The answer comes with the choice: the threads it wakes may hold the state just after.
            Ok(said(&set_enabled(word == "on").ok_or("The reports aren't ready; try again.")?))
        }
        Some("reset-id") if args.len() == 2 => new_id_asked(),
        _ => Err(format!("Usage: {usage}")),
    }
}

/// When the app began to quit, if reports were on then or a change wasn't on disk yet.
static QUIT_BEGAN: OnceLock<Instant> = OnceLock::new();

/// The app begins to quit (its screens have closed): the reporter sends its last report now, on
/// its own thread, while the app does the rest of its leaving (the library's writer writes what
/// it holds). Never waits.
pub fn quit_begin() {
    let Some(shared) = SHARED.get() else { return };
    let mut state = lock(shared);
    let active = ACTIVE.load(Ordering::Relaxed);
    if !(active || state.asked != state.kept) || QUIT_BEGAN.set(Instant::now()).is_err() {
        return;
    }
    state.quit = active;
    state.leaving = true;
    drop(state);
    shared.wake.notify_all();
}

/// Whether the app may go: the last report has gone (or been kept on disk for the next start,
/// or reports are not on) and the person's choice is on disk, or two seconds have passed since the
/// app began to quit. A report on its way when reports were turned off is not waited for. Never
/// waits: the event loop asks again while it is not so, so the window still answers.
pub fn quit_done() -> bool {
    let (Some(shared), Some(began)) = (SHARED.get(), QUIT_BEGAN.get()) else { return true };
    began.elapsed() >= QUIT_BUDGET
        || shared.state.try_lock().is_ok_and(|state| {
            let reported = !state.quit || state.quit_done || !ACTIVE.load(Ordering::Relaxed);
            reported && state.asked == state.kept
        })
}

/// The system is ending the app, with no more turns of its event loop: a choice made just before
/// gets its save, waited for here for what is left of the two seconds.
pub fn wait_saved() {
    let (Some(shared), Some(began)) = (SHARED.get(), QUIT_BEGAN.get()) else { return };
    let left = QUIT_BUDGET.saturating_sub(began.elapsed());
    drop(shared.wake.wait_timeout_while(lock(shared), left, |state| state.asked != state.kept));
}

/// How long a start that failed waits for the reporter to know whether reports are on: it asks
/// where the computer is first, which on a Mac runs a small program.
const DECIDING_WAIT: Duration = Duration::from_secs(3);

/// The start failed: what happened goes into the report (an event, `kind`, and for some the log's
/// line under an area, which the report's cleaner keeps only if it can hold no name), and that report
/// goes now, as at a quit ([`quit_begin`]), when reports are on and the person was told in an
/// earlier run; in this run nobody has been, as no window ever opened. It waits, at most a few
/// seconds, for the reporter to know whether reports are on; nothing is on screen then. Call
/// [`wait_sent`] before the program ends.
pub fn start_failed(kind: &'static str, line: Option<(&str, &str)>) {
    let Some(shared) = SHARED.get() else { return };
    let state = lock(shared);
    let waited = shared.wake.wait_timeout_while(state, DECIDING_WAIT, |state| !state.first_round_done);
    drop(waited);
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    stats::event(kind);
    if let Some((area, line)) = line {
        stats::problem_in(area, line);
    }
    quit_begin();
}

/// The app has quit, whichever way (`applog::last_run::ended`): the next start won't say that this
/// run ended without quitting. Where the last report had no time to be queued, the kept one stays for
/// the next start, unless reports are off or the number was reset, and it only waits to be deleted.
pub fn ended() {
    watcher::quit();
    if let Some(shared) = SHARED.get() {
        let state = lock(shared);
        let stays = state.enabled && !state.clear;
        drop(state);
        this_run::quit(&shared.folder, stays);
    }
}

/// Waits, at most `most`, for the report a failed start began sending ([`start_failed`]) to have
/// gone (or to be kept on disk for the next start). Nothing waits when none was begun. That report
/// says how this run ended, so nothing is left for the next start to say it again.
pub fn wait_sent(most: Duration) {
    let began = Instant::now();
    while !quit_done() && began.elapsed() < most {
        std::thread::sleep(Duration::from_millis(20));
    }
    ended();
}

/// A panic: writes what a crash report needs to a file in the app's own folder, which the
/// reporter sends (at once if the app lives on, else at the next start). Only while reports are
/// on and the person has been told; otherwise nothing is written. Called from the panic hook,
/// so it takes care to need nothing that may be locked and to ignore every failure.
pub fn on_panic(info: &std::panic::PanicHookInfo<'_>) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(folder) = SHARED.get().map(|shared| shared.folder.clone()) else { return };
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_default();
    let record = format::CrashRecord {
        message,
        location: info.location().map(|at| format!("{}:{}:{}", at.file(), at.line(), at.column())).unwrap_or_default(),
        thread: std::thread::current().name().unwrap_or("unnamed").to_owned(),
        backtrace: std::backtrace::Backtrace::force_capture().to_string(),
        uptime_s: stats::reported_ms() / 1000,
    };
    let _ = std::fs::create_dir_all(&folder);
    let name = format!("crash-{}.json", jiff::Timestamp::now().as_millisecond());
    let part = folder.join(format!("{name}.part"));
    if write_private(&part, serde_json::to_string(&record).unwrap_or_default().as_bytes()).is_ok() {
        let _ = std::fs::rename(part, folder.join(&name));
        // Turned off while it was being written: it goes again.
        if !ACTIVE.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(folder.join(name));
        }
    }
    this_run::mark_now(&folder, this_run::Mark::Panicked);
    PANICKED_AT.store(stats::since_start_ms().max(1), Ordering::Relaxed);
}

/// Writes a file only this user can read: a crash's own words, before they are looked at, may
/// quote what was on screen (as the log may, which is kept the same way).
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

/// Watches the operator's window and the screens' thread: a thread that stays in one stretch of
/// work for three seconds is frozen, and this notes it (which thread, and the number of the step
/// it last finished), and notes again when it recovers, with how long it was. It looks once a
/// second while reports are on, keeps the marks of this run (`this_run`), and does nothing else.
/// It takes no lock that a frozen thread could be holding, and never waits for the reporter.
fn watchdog() {
    let mut watch = Watch::default();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let Some(shared) = SHARED.get() else { continue };
        if !stats::is_on() {
            watch = Watch::default();
            continue;
        }
        let seen = [stats::Who::Ui, stats::Who::Screens].map(|who| (who, stats::watch(who)));
        if watch.look(&shared.folder, seen) {
            FROZE.store(true, Ordering::Relaxed);
            shared.wake.notify_all();
        }
    }
}

/// What the watchdog remembers from one look to the next.
#[derive(Default)]
struct Watch {
    frozen: [bool; 2],
    opened: bool,
}

/// A thread, and what [`stats::watch`] says of it.
type Seen = (stats::Who, (Option<Duration>, u32, Option<Duration>));

impl Watch {
    /// One look. True when a freeze has just been noted.
    fn look(&mut self, folder: &Path, seen: [Seen; 2]) -> bool {
        let before = self.frozen.contains(&true);
        let mut froze = false;
        for (at, (who, (busy_for, phase, ended))) in seen.into_iter().enumerate() {
            let (freeze, over) = who.freeze_codes();
            if let Some(took) = ended
                && self.frozen[at]
            {
                self.frozen[at] = false;
                stats::event_surely(over, None, Some(took.as_secs_f64() * 1000.0));
            }
            if busy_for.is_some_and(|busy_for| busy_for >= stats::FREEZE_AFTER) && !self.frozen[at] {
                self.frozen[at] = true;
                froze = true;
                stats::event_surely(freeze, Some(f64::from(phase)), None);
            }
        }
        match (before, self.frozen.contains(&true)) {
            // At each look, as what is kept of the run may have been begun anew (a new number).
            (_, true) => this_run::mark(folder, this_run::Mark::Frozen),
            (true, false) => this_run::unmark(folder, this_run::Mark::Frozen),
            _ => {}
        }
        if !self.opened && OPENED.load(Ordering::Relaxed) {
            self.opened = true;
            this_run::unmark(folder, this_run::Mark::Starting);
        }
        // The app went on after a panic (one that was caught): it isn't what will end this run.
        let panicked = PANICKED_AT.load(Ordering::Relaxed);
        if panicked > 0 && stats::since_start_ms().saturating_sub(panicked) >= 60_000 {
            PANICKED_AT.store(0, Ordering::Relaxed);
            this_run::unmark(folder, this_run::Mark::Panicked);
        }
        froze
    }
}

// ---------------------------------------------------------------------------------------------
// The reporter

struct Reporter {
    shared: Arc<Shared>,
    /// The number the reports carry, and the epoch (`State::epoch`) it and the rows are of.
    install_id: String,
    epoch: u64,
    session: String,
    scrubber: Scrubber,
    hardware: Option<info::Hardware>,
    /// The answer to that, while it is being asked on a thread of its own, and since when.
    asking: Option<(std::sync::mpsc::Receiver<info::Hardware>, Instant)>,
    /// Whether FFmpeg is on this computer, looked for once.
    ffmpeg: Option<bool>,
    sampler: sample::Sampler,
    collector: format::Collector,
    began: Instant,
    /// Whether reports were on, told of and allowed at the last round.
    active: bool,
    /// What an earlier run left waiting has been looked at.
    looked: bool,
    /// No report of how the app runs goes before then: `grace` after the person was told, or
    /// after the app started.
    not_before: Instant,
    grace: Duration,
    /// The person was told in an earlier run. Then a crash that waits, and the report at quit,
    /// go without the wait: an app that stops in its first minute at every start would
    /// otherwise never say so. (Told in this run, nothing at all goes in the first minute.)
    told_before: bool,
    /// This copy is the only one on its data folder, so it may take what the last run left and
    /// keep its own (`this_run`).
    alone: bool,
    /// What is kept of this run has been begun, under the number the reports carry now.
    begun: bool,
    /// When reports became active, and when the next report was last written to disk.
    active_since: Instant,
    last_kept: Option<Instant>,
    /// A freeze was noted that is not on disk yet, and one that no report has taken yet.
    freeze_unkept: bool,
    freeze_waits: bool,
    /// Reports of an earlier run wait, and go without waiting for the next report.
    left_waits: bool,
    /// Some that wait may say little of the computer: made before it had answered.
    unfilled: bool,
    /// See what's sent was asked for, and waits for that answer.
    preview_waits: bool,
    last_report: Option<Instant>,
    last_tick: Option<Instant>,
    last_footprint: Option<Instant>,
    /// After a failure: not before then, and the wait to use next time.
    backoff: Option<(Instant, Duration)>,
    video_sizes: std::collections::HashMap<PathBuf, Option<(u32, u32, f64)>>,
}

impl Reporter {
    fn new(shared: Arc<Shared>, saved: Saved) -> Reporter {
        Reporter {
            shared,
            told_before: saved.seen,
            install_id: saved.install_id,
            epoch: 0,
            session: random_hex(),
            scrubber: Scrubber::from_env(),
            hardware: None,
            asking: None,
            ffmpeg: None,
            sampler: sample::Sampler::new(),
            collector: format::Collector::default(),
            began: Instant::now(),
            active: false,
            looked: false,
            not_before: Instant::now() + NOT_BEFORE,
            grace: NOT_BEFORE,
            alone: true,
            begun: false,
            active_since: Instant::now(),
            last_kept: None,
            freeze_unkept: false,
            freeze_waits: false,
            left_waits: false,
            unfilled: false,
            preview_waits: false,
            last_report: None,
            last_tick: None,
            last_footprint: None,
            backoff: None,
            video_sizes: std::collections::HashMap::new(),
        }
    }

    /// The thread's whole life. While reports are on: every five seconds a reading and, when it
    /// is time, a report. While they are off: asleep until the window asks for something.
    fn run(mut self) {
        // Where the computer is decides how reports start for someone who has made no choice.
        // Asking may run a small program, so it is done here, once.
        {
            let known = lock(&self.shared).starts_on;
            let starts_on = known.unwrap_or_else(|| region::starts_on(region::read().as_deref()));
            let mut state = lock(&self.shared);
            state.starts_on = Some(starts_on);
            if state.chosen.is_none() {
                state.enabled = starts_on;
            }
        }
        // The first round is taken at once: an install that was told in an earlier run starts
        // counting now, with nothing having to ask.
        let mut first = true;
        loop {
            let quit = {
                let mut state = lock(&self.shared);
                let asked = |state: &State| state.quit || state.config_changed || state.preview_asked;
                if !std::mem::take(&mut first) && !asked(&state) {
                    state = if self.active {
                        self.shared.wake.wait_timeout(state, TICK).map_or_else(|e| e.into_inner().0, |(state, _)| state)
                    } else {
                        self.shared.wake.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner)
                    };
                }
                state.quit
            };
            self.round(quit);
            if !lock(&self.shared).first_round_done {
                lock(&self.shared).first_round_done = true;
                self.shared.wake.notify_all();
            }
            if quit {
                let mut state = lock(&self.shared);
                state.quit_done = true;
                self.shared.wake.notify_all();
                return;
            }
        }
    }

    /// One round: what the window asked for, the readings, and a report if one is due.
    fn round(&mut self, quit: bool) {
        let (facts, preview, active, anew, may, began) = {
            let mut state = lock(&self.shared);
            state.config_changed = false;
            let may = state.enabled && state.seen;
            let active = may && self.shared.target.is_some();
            // Off and on again since the last round, or a new number: all that was gathered goes.
            let anew = std::mem::replace(&mut self.epoch, state.epoch) != state.epoch;
            if anew || active != self.active {
                // Under the lock, as `choose` does it: Off can't come between the look and this.
                if anew || !active {
                    stats::switch_off();
                }
                if active {
                    stats::switch_on();
                }
                ACTIVE.store(active, Ordering::Relaxed);
            }
            self.install_id.clone_from(&state.install_id);
            (state.facts.clone(), std::mem::take(&mut state.preview_asked), active, anew, may, state.epoch_began)
        };
        let was = std::mem::replace(&mut self.active, active);
        if anew || (was && !active) {
            self.collector = format::Collector::default();
            self.last_tick = None;
            self.began = began.unwrap_or(self.began);
            // New ones, so that neither ties later reports to those under an earlier number.
            self.session = random_hex();
        }
        if active && (anew || !was) {
            self.not_before = Instant::now() + self.grace;
            self.active_since = Instant::now();
            self.last_kept = None;
            self.begun = false;
            FROZE.store(false, Ordering::Relaxed);
            (self.freeze_unkept, self.freeze_waits) = (false, false);
        }
        // Also where they are on again already: that Off ended the watcher, and `keep` starts another.
        if was && (anew || !active) {
            watcher::stop();
        }
        // Off, or the person not told: whatever an earlier run left waiting is never sent.
        let first = !std::mem::replace(&mut self.looked, true);
        if !may && (first || was) {
            let files = self.shared.files();
            let deleted = clear_waiting(&self.shared.folder);
            // The keeper tries again, and nothing is sent until it is gone, should they go on. Set
            // with the files still held, or a try that began in between would think it done.
            if !deleted {
                let mut state = lock(&self.shared);
                state.clear = true;
                state.asked += 1;
                drop(state);
                self.shared.wake.notify_all();
            }
            drop(files);
        }
        if active && first && self.told_before && !queue_files(&queue_folder(&self.shared.folder)).is_empty() {
            (self.left_waits, self.unfilled) = (true, true);
        }
        if active && self.alone && !self.begun {
            self.begin_run();
        }
        let mut facts = facts.unwrap_or_default();
        if active {
            let froze = FROZE.swap(false, Ordering::Relaxed);
            self.freeze_unkept |= froze;
            self.freeze_waits |= froze;
            self.gather(&mut facts, quit);
            if !quit && self.keep_due() {
                self.keep(&facts);
            }
        }
        self.preview_waits |= preview;
        if self.preview_waits && self.computer_known() {
            self.preview_waits = false;
            let report = self.running_report(&facts, false);
            let text = serde_json::to_string_pretty(&report).unwrap_or_default();
            let mut state = lock(&self.shared);
            state.preview = Some(text);
            self.shared.wake.notify_all();
        }
        let waited = Instant::now() >= self.not_before;
        // Nothing is made or sent while what is to go is still there, a crash's file included.
        if !active || !(waited || self.told_before) || !self.still() {
            return;
        }
        // From here reports may go: also a crash's that ends this run. (Not in this file's tests, where
        // the program is the tests' own.)
        if !cfg!(test) && self.alone && !quit {
            watcher::keep();
        }
        let crashed = crash_files(&self.shared.folder);
        let due = waited && self.last_report.is_none_or(|at| at.elapsed() >= self.next_after());
        if !(quit || due || !crashed.is_empty() || self.left_waits) {
            return;
        }
        // Asking the computer what it is takes seconds on Windows. No report waits for it in the
        // memory of a run that may end: at quit it is on disk first, and until then `keep` has it.
        // The answer wakes the next round.
        let mut known = self.computer_known();
        if !known && !quit {
            return;
        }
        self.left_waits = false;
        let started = Instant::now();
        let queue = queue_folder(&self.shared.folder);
        let earlier = queue_files(&queue);
        if known {
            self.queue_crashes(&crashed, &facts);
        }
        if quit || due {
            self.last_report = Some(Instant::now());
            let up = self.began.elapsed().as_secs_f64();
            self.collector.close_minute(up, crate::when::unix_now());
            let report = self.running_report(&facts, true);
            // First, so that a run that ends between the two loses this report, not sends it twice.
            let files = self.shared.files();
            this_run::let_go(&self.shared.folder);
            drop(files);
            self.unfilled |= !known;
            self.enqueue(report);
            (self.freeze_unkept, self.freeze_waits) = (false, false);
            if !quit {
                self.keep(&facts);
            }
        }
        if !known {
            known = self.computer_answers(QUIT_ASK);
            if known {
                self.queue_crashes(&crashed, &facts);
            }
        }
        // Without an answer this run's own report, and a crash's file, wait for the next start, which
        // has the time to ask. What an earlier run left goes as it is: it has waited once already.
        let files = if known {
            self.fill();
            queue_files(&queue)
        } else {
            earlier
        };
        let budget = if quit { QUIT_BUDGET } else { Duration::from_secs(20) };
        let result = self.drain(files, budget.saturating_sub(started.elapsed()));
        let mut state = lock(&self.shared);
        match result {
            Ok(sent) => {
                state.sent += sent as u64;
                state.last_error = None;
            }
            Err(why) => state.last_error = Some(why),
        }
    }

    /// How long after the last report the next one goes: sooner after a freeze, unless reports
    /// already wait for the network, when one more would only push the oldest out.
    fn next_after(&self) -> Duration {
        if self.freeze_waits && queue_files(&queue_folder(&self.shared.folder)).is_empty() { EARLY } else { EVERY }
    }

    /// Whether the next report should be written to disk now.
    fn keep_due(&self) -> bool {
        self.last_kept.unwrap_or(self.active_since).elapsed() >= KEEP_EVERY
            || (self.freeze_unkept && self.last_kept.is_none_or(|at| at.elapsed() >= KEEP_FROZEN))
    }

    /// Writes the next report to disk as it stands, for the next start to send if this run ends
    /// without quitting (`this_run`).
    fn keep(&mut self, facts: &Facts) {
        self.last_kept = Some(Instant::now());
        self.freeze_unkept = false;
        if !self.begun {
            return;
        }
        let Some(body) = format::fit(self.running_report(facts, false)) else { return };
        // As for the queue: dropped if reports were turned off, or reset, since it was made.
        let _files = self.shared.files();
        if self.still() {
            this_run::keep(&self.shared.folder, &body);
        }
    }

    /// Takes what the last run left, and begins to keep this one: with the first round where the
    /// person was told earlier, so that a start that ends here is known of. After an Off or a reset it
    /// waits until what was to go is gone, or the `keeper` would delete the new with the old.
    fn begin_run(&mut self) {
        let files = self.shared.files();
        if !self.still() {
            return;
        }
        let left = this_run::take(&self.shared.folder);
        this_run::begin(&self.shared.folder, !OPENED.load(Ordering::Relaxed));
        // The window came up in between: the watchdog's look at that may be over already.
        if OPENED.load(Ordering::Relaxed) {
            this_run::unmark(&self.shared.folder, this_run::Mark::Starting);
        }
        drop(files);
        self.begun = true;
        if let Some(left) = left {
            self.queue_left(left);
        }
    }

    /// Queues what the last run left: the report it had not sent, with how it ended among its
    /// events. A run that ended before it had kept one gets a report with only that, made at once
    /// from what needs no asking, as this run may be about to end the same way.
    fn queue_left(&mut self, left: this_run::Left) {
        let kept = left.report.and_then(|body| format::left_behind(&body, left.ended));
        let body = kept.or_else(|| {
            let hardware = self.hardware();
            let nothing = Facts::default();
            let about = format::About { facts: None, ..self.about(&hardware, None, &nothing) };
            format::fit(format::only_ended(&about, left.ended?))
        });
        if let Some(body) = body {
            self.queue(&body);
            (self.left_waits, self.unfilled) = (true, true);
        }
    }

    /// The readings of this round, into the rows that wait for the next report.
    fn gather(&mut self, facts: &mut Facts, quit: bool) {
        // A round woken between two readings (the window asked for something) takes none.
        let tick = self.last_tick.is_none_or(|at| at.elapsed() >= TICK - Duration::from_millis(500));
        // Five seconds became half a minute or more: the computer slept, or the app was stopped.
        if let Some(at) = self.last_tick.filter(|at| at.elapsed() > Duration::from_secs(30)) {
            stats::event_n("sleep", at.elapsed().as_secs_f64().round());
        }
        if let Some(file) = facts.video_file.clone() {
            // Not asked just after a freeze: what froze the window may be this very file (on a
            // network folder that went away), and the freeze is to be on disk first. Nor at quit.
            facts.video_size = if self.freeze_unkept || quit {
                self.video_sizes.get(&file).copied().flatten()
            } else {
                *self.video_sizes.entry(file.clone()).or_insert_with(|| sp_video::video_summary(&file))
            };
        }
        if tick {
            self.last_tick = Some(Instant::now());
            let taken = stats::take();
            let sample = self.sampler.sample();
            let up = self.began.elapsed().as_secs_f64();
            self.collector.tick(up, crate::when::unix_now(), sample, &taken, facts);
            if self.last_footprint.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
                self.sampler.ask_footprint();
                self.last_footprint = Some(Instant::now());
            }
        }
        self.collector.take_events(stats::take_events());
        self.collector.take_features(stats::take_features());
        let scrubber = &self.scrubber;
        let lines = stats::take_problems().iter().filter_map(|line| scrub::problem_line(line, scrubber)).collect();
        self.collector.take_problems(lines);
    }

    fn about<'a>(
        &'a self,
        hardware: &'a info::Hardware,
        gpu: Option<&'a GpuFacts>,
        facts: &'a Facts,
    ) -> format::About<'a> {
        format::About {
            install_id: &self.install_id,
            session: &self.session,
            hardware,
            gpu,
            facts: Some(facts),
            ffmpeg: self.ffmpeg.unwrap_or(false),
            uptime_s: self.began.elapsed().as_secs(),
            now_unix: crate::when::unix_now(),
        }
    }

    /// The computer, as far as it is known yet. Asks nothing.
    fn hardware(&mut self) -> info::Hardware {
        self.ffmpeg.get_or_insert_with(sp_video::ffmpeg_found);
        self.hardware.clone().unwrap_or_else(info::Hardware::of_the_build)
    }

    /// Whether the computer has said what it is (`info::Hardware::read`). The first call asks, on a
    /// thread of its own, as the answer may take seconds; it wakes the reporter.
    fn computer_known(&mut self) -> bool {
        if self.hardware.is_none() && self.asking.is_none() {
            let (answer, asking) = std::sync::mpsc::channel();
            let shared = self.shared.clone();
            let ask = move || {
                let _ = answer.send(info::Hardware::read());
                // For a round to be taken.
                lock(&shared).config_changed = true;
                shared.wake.notify_all();
            };
            let _ = std::thread::Builder::new().name("reports computer".to_owned()).spawn(ask);
            self.asking = Some((asking, Instant::now()));
        }
        self.computer_answers(Duration::ZERO)
    }

    /// The same, with at most `most` waited for the answer.
    fn computer_answers(&mut self, most: Duration) -> bool {
        if let Some((asking, since)) = &self.asking {
            match asking.recv_timeout(most) {
                Ok(hardware) => self.hardware = Some(hardware),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if since.elapsed() < ASKED_ENOUGH => return false,
                Err(_) => self.hardware = Some(info::Hardware::of_the_build()),
            }
            self.asking = None;
        }
        self.hardware.is_some()
    }

    /// Reports that wait and were made before the computer had said what it is get that now.
    fn fill(&mut self) {
        let Some(hardware) = self.hardware.clone().filter(|_| std::mem::take(&mut self.unfilled)) else { return };
        for file in queue_files(&queue_folder(&self.shared.folder)) {
            let filled = this_run::read_report(&file).and_then(|body| format::with_computer(&body, &hardware));
            let Some(filled) = filled else { continue };
            let _files = self.shared.files();
            if !self.still() {
                return;
            }
            let part = file.with_extension("part");
            if std::fs::write(&part, filled).is_ok() {
                let _ = std::fs::rename(part, file);
            }
        }
    }

    fn queue_crashes(&mut self, files: &[PathBuf], facts: &Facts) {
        for file in files {
            self.queue_crash(file, facts);
        }
    }

    /// The report of how the app has been running. `taking` empties the rows (it is being
    /// sent); without it they are only looked at (See what's sent).
    fn running_report(&mut self, facts: &Facts, taking: bool) -> format::Report {
        let hardware = self.hardware();
        let gpu = lock(&self.shared).gpu.clone();
        let mut collector = std::mem::take(&mut self.collector);
        let mut report = format::running(&self.about(&hardware, gpu.as_ref(), facts), &mut collector, taking);
        report.drawing = drawing::now();
        self.collector = collector;
        report
    }

    fn queue_crash(&mut self, file: &Path, facts: &Facts) {
        let text = std::fs::read_to_string(file).ok();
        // The watcher of the run before may be sending it.
        if !watcher::claim(file) {
            return;
        }
        let Some(record) = text.and_then(|text| serde_json::from_str::<format::CrashRecord>(&text).ok()) else {
            return;
        };
        let hardware = self.hardware();
        let gpu = lock(&self.shared).gpu.clone();
        let report = format::crash(&self.about(&hardware, gpu.as_ref(), facts), &record, &self.scrubber);
        self.enqueue(report);
    }

    /// Keeps a report for sending, if it passes the format's check and fits.
    fn enqueue(&mut self, report: format::Report) {
        let Some(body) = format::fit(report) else {
            crate::applog::event("reports", "a report did not pass its own check and was not kept");
            return;
        };
        self.queue(&body);
    }

    /// Puts a report that passed the check among those that wait to be sent.
    fn queue(&self, body: &[u8]) {
        // Turned off, or a new number, since it was made: it is dropped. Looked at with the files
        // held, so what is written before that change is there for the keeper to delete.
        let _files = self.shared.files();
        if !self.still() {
            return;
        }
        put_in_queue(&self.shared.folder, body);
    }

    /// Whether reports are on, nothing was turned off or reset since this round began, and what was
    /// to go for an earlier Off or reset is gone.
    fn still(&self) -> bool {
        let state = lock(&self.shared);
        state.enabled && state.epoch == self.epoch && !state.clear
    }

    /// Sends what waits, oldest first, within the time given. How many went; an error says why
    /// the first that did not.
    fn drain(&mut self, files: Vec<PathBuf>, budget: Duration) -> Result<usize, String> {
        let Some(target) = self.shared.target.clone() else { return Ok(0) };
        let started = Instant::now();
        let mut sent = 0;
        let mut refused = None;
        for file in files.into_iter().take(A_ROUND) {
            if self.backoff.is_some_and(|(until, _)| Instant::now() < until) {
                return if sent > 0 { Ok(sent) } else { Err("waiting to try again".to_owned()) };
            }
            let left = budget.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            // Turned off (or a new number) since the round began: nothing more goes. Asked after the
            // file is read, so one read before that change isn't sent.
            let body = std::fs::read(&file);
            if !self.still() {
                break;
            }
            let Ok(body) = body else { continue };
            match post(&target, &body, left.min(Duration::from_secs(20)), &|| self.still()) {
                Outcome::Sent => {
                    let _ = std::fs::remove_file(&file);
                    self.backoff = None;
                    sent += 1;
                }
                // The server won't take this one (too big, badly made): trying it again would
                // never end, so it is dropped.
                Outcome::Rejected(why) => {
                    let _ = std::fs::remove_file(&file);
                    crate::applog::event("reports", &format!("a report was refused and dropped: {why}"));
                    refused = Some(why);
                }
                // Given up because reports were turned off, or failed after that: never tried again.
                Outcome::Failed(_) if !self.still() => {
                    let _ = std::fs::remove_file(&file);
                    break;
                }
                Outcome::Failed(why) => {
                    let step = self
                        .backoff
                        .map_or(Duration::from_secs(60), |(_, step)| (step * 2).min(Duration::from_secs(60 * 60)));
                    self.backoff = Some((Instant::now() + step, step));
                    return if sent > 0 { Ok(sent) } else { Err(why) };
                }
            }
        }
        if sent > 0 {
            crate::applog::event("reports", &format!("sent {sent} anonymous report(s)"));
        }
        match refused {
            Some(why) if sent == 0 => Err(why),
            _ => Ok(sent),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The files that wait

pub fn queue_folder(folder: &Path) -> PathBuf {
    folder.join("queue")
}

/// Writes a report into the queue, which is kept to its limit. Its file, if it could be written.
fn put_in_queue(folder: &Path, body: &[u8]) -> Option<PathBuf> {
    let folder = queue_folder(folder);
    std::fs::create_dir_all(&folder).ok()?;
    let name = format!("{:016}-{}.json.gz", jiff::Timestamp::now().as_microsecond(), &random_hex()[..6]);
    let (part, file) = (folder.join(format!("{name}.part")), folder.join(name));
    let written = std::fs::write(&part, body).and_then(|()| std::fs::rename(part, &file));
    trim_queue(&folder, QUEUE_LIMIT);
    written.ok().map(|()| file)
}

/// Crash records waiting in the folder, oldest first; more than a few are old news.
pub fn crash_files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy().starts_with("crash-") && name.to_string_lossy().ends_with(".json")
            })
        })
        .collect();
    files.sort();
    while files.len() > 3 {
        let _ = std::fs::remove_file(files.remove(0));
    }
    files
}

/// Deletes everything that waits to be sent: the queue, any crash written down, and what is kept of
/// this run or left by the last. Whether nothing is left.
pub fn clear_waiting(folder: &Path) -> bool {
    let queue = queue_folder(folder);
    let mut all = this_run::clear(folder);
    all &= !queue.exists() || std::fs::remove_dir_all(queue).is_ok();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("crash-") {
            all &= std::fs::remove_file(entry.path()).is_ok();
        }
    }
    all
}

/// The files of the queue, oldest first.
pub fn queue_files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "gz"))
        .collect();
    files.sort();
    files
}

/// Keeps the queue to `limit` bytes: the oldest go.
pub fn trim_queue(folder: &Path, limit: u64) {
    let mut files: Vec<(PathBuf, u64)> = queue_files(folder)
        .into_iter()
        .map(|path| {
            let size = std::fs::metadata(&path).map_or(0, |meta| meta.len());
            (path, size)
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size)| size).sum();
    while total > limit && !files.is_empty() {
        let (path, size) = files.remove(0);
        let _ = std::fs::remove_file(path);
        total -= size;
    }
}

// ---------------------------------------------------------------------------------------------
// Sending

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    /// The server answered, and will not take it (400, 413 and the like).
    Rejected(String),
    /// Not delivered; worth trying again later.
    Failed(String),
}

/// What the server's answer means for the report that was sent.
pub fn outcome_of(status: u16) -> Outcome {
    match status {
        200..=299 => Outcome::Sent,
        408 | 429 => Outcome::Failed("the server asked to wait".to_owned()),
        code @ 400..=499 => Outcome::Rejected(format!("the server refused the report ({code})")),
        code => Outcome::Failed(format!("the server answered {code}")),
    }
}

/// A report as it leaves: it stops where it is once `still` says no.
struct Leaving<'a> {
    left: &'a [u8],
    still: &'a dyn Fn() -> bool,
}

impl std::io::Read for Leaving<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if !(self.still)() {
            return Err(std::io::Error::other("reports were turned off"));
        }
        self.left.read(into)
    }
}

/// Sends one report: the compressed JSON and two headers saying so, and nothing else (no key,
/// no cookie, no install header). Connecting may take five seconds and the whole exchange
/// `total`, at the most. The report itself leaves only if `still` says so then, after connecting.
pub fn post(target: &Target, body: &[u8], total: Duration, still: &dyn Fn() -> bool) -> Outcome {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5).min(total)))
        .timeout_global(Some(total.min(Duration::from_secs(20))))
        .https_only(!target.local)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("SoftPresenter")
        .build()
        .into();
    let response = agent
        .post(&target.url)
        .header("Content-Type", "application/json")
        .header("Content-Encoding", "gzip")
        .header("Content-Length", body.len().to_string())
        .send(ureq::SendBody::from_reader(&mut Leaving { left: body, still }));
    match response {
        Ok(response) => outcome_of(response.status().as_u16()),
        Err(_) => Outcome::Failed("no network".to_owned()),
    }
}

#[cfg(test)]
pub mod tests;
