//! What of the studio's gear is this computer's: all that is set of its desk and its switcher. The
//! address, whether it is connected as the app starts and whether the mixer's rules act; the
//! channels' names, the stereo links, the camera rows, what may be sent and the highest level; the
//! switcher's keyer and what it may be told.
//!
//! **What belongs to the desk in this room lives with this computer.** The library's folder may be
//! synced to other computers, and two rooms with one library each have a desk of their own: a camera
//! row of the chapel's would open another microphone in the church. So each computer keeps its own
//! settings, in a file beside the library's (`mixer-on-HASH.json`, with the hash
//! `mcp::this_computer` gives), and goes by nothing else. As no computer writes another's file, one
//! saving late never changes the gear of the computer that runs the service.
//!
//! The library's file (`mixer.json`) has the last saved at any computer. It is what a computer with
//! none of its own is offered ([`settings`]), and connects nothing by itself: that computer takes it
//! once, as something is first switched on or changed there, and keeps its own from then on. What may
//! be sent is never offered ([`Gear::offered`]): it is allowed at each computer by somebody there.
//!
//! The outputs ([`crate::outputs`]) and the sources of live values ([`crate::sources`]) are kept
//! the same way: `outputs-on-HASH.json` and `sources-on-HASH.json` name the ones that run at this
//! computer ([`Running`]). One [`Saver`] for each of them, and for the mixer, writes both files on a
//! thread of its own, tries again what couldn't be written, and tells the operator.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::whole_file::{self, Unread, What};

/// This computer's own file for its desk or its switcher.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Here<S> {
    /// Connects as the app starts.
    #[serde(default)]
    connect: bool,
    /// The mixer's rules, and the steps of macros and slides, may act (the switcher has none).
    #[serde(default)]
    automations: bool,
    /// The settings here; none while nobody has switched on or changed anything here.
    settings: Option<S>,
}

/// The settings of a desk or a switcher, as [`settings`] and [`save`] keep them.
pub trait Gear: Clone + Default + PartialEq + Serialize + serde::de::DeserializeOwned {
    /// Whether there is a desk or a switcher in them at all.
    fn set_up(&self) -> bool;
    /// As another computer is offered them: with nothing allowed.
    fn offered(self) -> Self;
}

/// Whether a desk's or a switcher's settings are on the disk as they are now: why not, since a save
/// of them failed.
#[derive(Default)]
pub struct Unsaved(Option<String>);

impl Unsaved {
    /// Takes in how a save of the settings at `path` went. One that failed is in the log each time,
    /// and in the notices the first time in a row (a file never to be saved over this run is said
    /// by `whole_file::save_refused`).
    pub fn note(&mut self, area: &str, path: Option<&Path>, saved: Result<(), String>) {
        if let Err(problem) = &saved {
            crate::applog::problem(area, problem);
            if self.0.is_none() && !path.is_some_and(whole_file::refuses) {
                whole_file::say(problem.clone());
            }
        }
        self.0 = saved.err();
    }

    /// Why they aren't saved, while they aren't.
    pub fn why(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

type JsonObject = serde_json::Map<String, serde_json::Value>;

/// The settings a computer goes by, as the app starts.
pub struct Loaded<S> {
    pub settings: S,
    pub connect: bool,
    pub automations: bool,
    /// The library has gear set up, and nobody has switched it on or off here: to be said.
    pub never_here: bool,
    /// A file that was there and couldn't be read, this computer's or the library's: to be said.
    pub unread: Option<Unread>,
}

/// The settings `computer` goes by: its own, or else the library's (at `path`), with everything off.
/// Whatever its own doesn't say yet (a setting made since) it takes from the library's, once; what
/// may be sent never comes from there.
pub fn settings<S: Gear>(path: &Path, what: What, computer: Option<&str>) -> Loaded<S> {
    let (library, library_unread) = whole_file::read_or_default(path, what, |text| {
        serde_json::from_str::<S>(text).map_err(|error| error.to_string())
    });
    let library = library.offered();
    let own = match computer {
        Some(computer) => whole_file::read(&file(path, computer), what, |text| own(text, &library)),
        None => Ok(None),
    };
    let mut loaded = Loaded {
        never_here: library.set_up(),
        settings: library,
        connect: false,
        automations: false,
        unread: library_unread,
    };
    match own {
        Ok(None) => {}
        Ok(Some(Own { here, settings: Some(settings), took })) => {
            (loaded.settings, loaded.never_here) = (settings, false);
            (loaded.connect, loaded.automations) = (here.connect, here.automations);
            if took && let Err(problem) = keep(path, what, computer, &here) {
                crate::applog::problem("settings", &problem);
            }
        }
        // Left on before a computer kept its own settings: off, and said again.
        Ok(Some(Own { here, settings: None, .. })) => loaded.never_here &= here.connect || here.automations,
        // Its own can't be read: never another room's gear in its place.
        Err(unread) => (loaded.never_here, loaded.unread) = (false, Some(unread)),
    }
    loaded
}

/// This computer's file as it was read.
struct Own<S> {
    here: Here<JsonObject>,
    settings: Option<S>,
    /// Something was missing in it and is the library's now.
    took: bool,
}

fn own<S: Gear>(text: &str, library: &S) -> Result<Own<S>, String> {
    let said = |error: serde_json::Error| error.to_string();
    let mut here: Here<JsonObject> = serde_json::from_str(text).map_err(said)?;
    let mut took = false;
    let Some(kept) = &mut here.settings else { return Ok(Own { here, settings: None, took }) };
    if let serde_json::Value::Object(library) = serde_json::to_value(library).map_err(said)? {
        for (setting, value) in library {
            kept.entry(setting).or_insert_with(|| {
                took = true;
                value
            });
        }
    }
    let settings = serde_json::from_value(serde_json::Value::Object(kept.clone())).map_err(said)?;
    Ok(Own { here, settings: Some(settings), took })
}

/// Keeps the settings as `computer`'s own, and as the last saved for a computer that has none yet:
/// those as they are offered, so that no file another computer reads says what is allowed here.
/// On a computer that can't be told from others, only the latter. The error is a sentence.
pub fn save<S: Gear>(
    path: &Path,
    what: What,
    computer: Option<&str>,
    settings: &S,
    switched: (bool, bool),
) -> Result<(), String> {
    let (offered, here) = files(settings, switched);
    let own = keep(path, what, computer, &here);
    whole_file::save_now(path, what, &offered).and(own)
}

/// What the library's file and the computer's own are to hold.
fn files<S: Gear>(settings: &S, (connect, automations): (bool, bool)) -> (Vec<u8>, Here<S>) {
    let offered = serde_json::to_vec_pretty(&settings.clone().offered()).unwrap_or_default();
    (offered, Here { connect, automations, settings: Some(settings.clone()) })
}

/// Keeps that it was said at `computer` that the library's gear is left alone there, unless it has
/// settings of its own by now.
pub fn told(path: &Path, what: What, computer: Option<&str>) -> Result<(), String> {
    if load::<Here<JsonObject>>(path, computer).is_some_and(|here| here.settings.is_some()) {
        return Ok(());
    }
    keep(path, what, computer, &Here::<JsonObject>::default())
}

/// Which of the outputs, or of the sources, run at this computer: their ids, or names. One not
/// named is paused here, whatever other computers with the library do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Running {
    pub on: Vec<String>,
}

impl Running {
    pub fn has(&self, name: &str) -> bool {
        self.on.iter().any(|on| on.eq_ignore_ascii_case(name))
    }
}

/// This computer's file, beside the gear's `settings`.
fn file(settings: &Path, computer: &str) -> PathBuf {
    let stem = settings.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    settings.with_file_name(format!("{stem}-on-{computer}.json"))
}

/// What was switched on at `computer`; `None` when nobody has switched it on or off there, or
/// the system has no name for the computer to tell it by.
pub fn load<T: serde::de::DeserializeOwned>(settings: &Path, computer: Option<&str>) -> Option<T> {
    let text = std::fs::read_to_string(file(settings, computer?)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keeps it, if it changed. On a computer that can't be told from others it holds until the app
/// quits. The error is a sentence.
pub fn keep<T>(settings: &Path, what: What, computer: Option<&str>, here: &T) -> Result<(), String>
where
    T: Serialize + serde::de::DeserializeOwned + PartialEq,
{
    let Some(name) = computer else { return Ok(()) };
    if load::<T>(settings, computer).as_ref() == Some(here) {
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(here).unwrap_or_default();
    whole_file::save_now(&file(settings, name), what, &bytes)
}

/// Wakes the app's thread, for a [`Saver`].
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How the savers wake the app's thread at each try, for the reply that waits for it
/// ([`Saver::saving`]) and for the notices (`whole_file::take_unsaid`).
pub fn wake_with(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// How long an end the system makes waits for the [`Saver`]s, all of them together, and after how long
/// the app's own Quit, which waits until they are done, says in the log that it still does. A save takes
/// milliseconds, one that fails says so: only a disk or a network folder that doesn't answer takes longer.
pub(crate) const LEAVE_WITHIN: Duration = Duration::from_secs(10);

/// Testing aid: SOFTPRESENTER_STANDS_STILL=<name>,<name>… has the saves of the settings files of those
/// names (`outputs`, `mixer`…) stand still, the library's writer at a song (`songs`), the try of a quit
/// to write in the library (`room`), the songs a pack goes over as they are copied again (`copies`), and the
/// clearing away of old backdrops (`backdrops`), as in a network folder that doesn't answer, until there is
/// a file named `answers` in the data folder. Only for a copy with its own data folder.
pub(crate) fn stand_still(name: &str) {
    let names = crate::testing_aids::var("SOFTPRESENTER_STANDS_STILL").unwrap_or_default();
    if !names.split(',').any(|still| still.trim() == name) {
        return;
    }
    crate::applog::event("saving", &format!("Testing aid: {name} stands still"));
    while crate::bible_store::data_dir().is_some_and(|dir| !dir.join("answers").exists()) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Writes a settings file the library's writer doesn't save, and this computer's own beside it, on a
/// thread of its own: the latest asked for, after what is being written. What can't be written is
/// tried again as the library's writer's is (`writer::retry_after`), until it is or the app quits.
/// The operator is told once that it can't, and once that it is saved (`whole_file::say`), and the
/// command that asked is told how the first try went ([`Saver::saving`]). What still can't be as the
/// app quits is kept in the library's "Not saved" folder. A person's quit waits for as long as that
/// takes, also where the folder doesn't answer: the change would be lost. An end for which the system
/// gives only so long can't ([`Saver::wait`]).
pub struct Saver {
    to: To,
    shared: Arc<Shared>,
}

/// Where a [`Saver`] writes.
#[derive(Clone)]
struct To {
    /// The settings file, shared with the library.
    settings: PathBuf,
    what: What,
    computer: Option<String>,
    /// Writes the settings whole.
    write: fn(&Path, &[u8]) -> std::io::Result<()>,
}

#[derive(Default)]
struct Shared {
    pending: Mutex<Pending>,
    /// Told when something is asked for, at each try, and when there is nothing left to write.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The bytes the two files are to hold; `None` for one with nothing to write.
#[derive(Default)]
struct Files {
    settings: Option<Vec<u8>>,
    here: Option<Vec<u8>>,
}

#[derive(Default)]
struct Pending {
    files: Files,
    /// The thread is there.
    writing: bool,
    /// Since when the app quits: what can't be written now is kept aside.
    leaving: Option<Instant>,
    /// The log said that the quit still waits for it.
    said_slow: bool,
    /// An end the system made goes without it.
    given_up: bool,
    /// How many saves were asked for, how many of those the thread has taken up, and how many it
    /// has tried once, written or not. One that failed is tried again without counting.
    asked: u64,
    taken: u64,
    done: u64,
    /// How many tries in a row have failed.
    tries: u32,
    /// Why what was last tried isn't on the disk; none when it is.
    problem: Option<String>,
    /// Why nothing is saved over a file this run (`whole_file::save_refused`).
    refused: Option<String>,
    /// What the operator was told of the saves failing now.
    said: Option<String>,
}

impl Pending {
    /// Whether everything asked for is on the disk, once it was tried; the error is a sentence.
    fn went(&self) -> Result<(), String> {
        self.refused.clone().or_else(|| self.problem.clone()).map_or(Ok(()), Err)
    }
}

/// A save asked for ([`Saver::saving`]), for the reply of the command that asked, which says
/// whether it is on the disk.
pub struct Saving {
    number: u64,
    shared: Arc<Shared>,
}

impl Saving {
    /// How it went: `None` until it was tried once, else an error (a sentence) if what was changed
    /// isn't on the disk.
    pub fn done(&self) -> Option<Result<(), String>> {
        let pending = self.shared.lock();
        (pending.done >= self.number).then(|| pending.went())
    }
}

/// How a try to write went.
#[derive(Default)]
struct Tried {
    /// What couldn't be written, to try again, and why.
    left: Files,
    error: Option<std::io::Error>,
    /// Why this computer's own file is never to be saved over this run.
    refused: Option<String>,
}

impl To {
    /// Their name, for the log.
    fn name(&self) -> String {
        self.settings.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Whether the library's file is only what a computer without settings of its own is offered: a
    /// desk's. Every computer saves over it, and has all that is its own in its own file.
    fn only_offered(&self) -> bool {
        self.what == What::Mixer && self.computer.is_some()
    }

    /// Writes the two.
    fn save(&self, files: Files) -> Tried {
        stand_still(&self.name());
        let mut tried = Tried::default();
        if let (Some(bytes), Some(computer)) = (files.here, &self.computer) {
            let path = file(&self.settings, computer);
            let as_it_is = std::fs::read(&path).is_ok_and(|kept| kept == bytes);
            if !as_it_is {
                tried.refused = whole_file::save_refused(&path, self.what);
                if tried.refused.is_none()
                    && let Err(error) = whole_file::replace_in_folder(&path, &bytes)
                {
                    (tried.left.here, tried.error) = (Some(bytes), Some(error));
                }
            }
        }
        if let Some(bytes) = files.settings {
            // Another computer with the library may have changed them since, also between two tries.
            if !self.only_offered() {
                whole_file::keep_changed_elsewhere(&self.settings, self.what, &bytes);
            }
            match (self.write)(&self.settings, &bytes) {
                Ok(()) => {
                    whole_file::note_written(&self.settings, crate::outside::stamp(&self.settings), &bytes);
                }
                Err(error) => (tried.left.settings, tried.error) = (Some(bytes), Some(error)),
            }
        }
        tried
    }

    /// Keeps what couldn't be written in the library's "Not saved" folder, for its user only: a
    /// webhook's address or a source's header may be secret. Whether all of it is; what can be kept
    /// nowhere is said at the next start (`last_run::not_saved`), as a song is.
    fn keep_aside(&self, files: Files) -> bool {
        let own = self.computer.as_ref().map(|computer| file(&self.settings, computer));
        let mut all = true;
        for (path, bytes) in [(Some(self.settings.clone()), files.settings), (own, files.here)] {
            let (Some(path), Some(bytes)) = (path, bytes) else { continue };
            let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = path.with_file_name("Not saved");
            let said = match crate::keep_aside_in(&folder, &name, "json", &bytes, whole_file::write_new_private) {
                Ok(kept) => format!(
                    "{name}: could not be saved; SoftPresenter's version is kept in Not saved/{}",
                    kept.file_name().unwrap_or_default().to_string_lossy()
                ),
                Err(error) => {
                    all = false;
                    crate::applog::last_run::not_saved_always(&self.name());
                    format!("{name}: changes not saved ({error})")
                }
            };
            crate::applog::problem("saving", &said);
        }
        all
    }

    /// The thread: writes what is asked for until there is nothing left.
    fn work(&self, shared: &Shared) {
        let mut lost = false;
        // Named as not saved while a quit waited for it: it is by the end.
        let done = |lost: bool| {
            if !lost {
                crate::applog::last_run::saved(&self.name());
            }
        };
        while let Some((files, leaving)) = next(shared, || done(lost)) {
            let mut tried = self.save(files);
            // (Not under the lock, which the window's thread takes: the disk may not answer.)
            let aside = (leaving && tried.error.is_some()).then(|| self.keep_aside(std::mem::take(&mut tried.left)));
            lost |= aside == Some(false);
            self.take_in(&mut shared.lock(), tried, aside);
            shared.changed.notify_all();
            wake();
        }
        wake();
    }

    /// Notes how a try went, and says it. `aside`: it failed as the app quits, and whether it is all
    /// kept in "Not saved".
    fn take_in(&self, pending: &mut Pending, tried: Tried, aside: Option<bool>) {
        pending.done = pending.taken;
        if tried.refused.is_some() {
            pending.refused = tried.refused;
        }
        let Some(error) = tried.error else {
            pending.problem = None;
            let tries = std::mem::take(&mut pending.tries);
            if tries > 0 {
                let file = self.settings.file_name().unwrap_or_default().to_string_lossy();
                crate::applog::event("saving", &format!("wrote {file} after {tries} failed saves"));
                // Not when nobody has heard yet that it couldn't be.
                if !pending.said.take().is_some_and(|said| whole_file::unsay(&said)) {
                    whole_file::say_saved(whole_file::saved_now(&crate::i18n::quoted(&file)));
                }
            }
            return;
        };
        let problem = self.what.not_saved(&error);
        crate::applog::problem("saving", &format!("could not write {}: {error}", self.name()));
        pending.problem = Some(problem.clone());
        if let Some(all) = aside {
            pending.tries = 0;
            match (all, pending.said.take()) {
                (true, None) => whole_file::say(problem),
                // The next start says it: not in other words too.
                (false, Some(said)) => _ = whole_file::unsay(&said),
                (true, Some(_)) | (false, None) => {}
            }
            return;
        }
        pending.tries += 1;
        // Never over what was asked for meanwhile.
        let newer = &mut pending.files;
        newer.settings = newer.settings.take().or(tried.left.settings);
        newer.here = newer.here.take().or(tried.left.here);
        if pending.said.is_none() {
            let said = whole_file::trying_again(&problem);
            pending.said = Some(said.clone());
            whole_file::say(said);
        }
    }
}

/// What to write next, and whether the app quits, once a failed save's wait is over; `None`, and the
/// thread is over, when there is nothing (`done`, before anyone hears of it). A change asked for
/// meanwhile doesn't wait, nor a quit.
fn next(shared: &Shared, done: impl FnOnce()) -> Option<(Files, bool)> {
    let mut pending = shared.lock();
    if pending.tries > 0 {
        let wait = crate::writer::retry_after(pending.tries);
        let still = |pending: &mut Pending| pending.asked == pending.taken && pending.leaving.is_none();
        pending = shared.changed.wait_timeout_while(pending, wait, still).unwrap_or_else(PoisonError::into_inner).0;
    }
    pending.taken = pending.asked;
    let files = std::mem::take(&mut pending.files);
    if matches!(files, Files { settings: None, here: None }) {
        // (Asked for only what is refused, it is done.)
        pending.done = pending.taken;
        done();
        (pending.writing, pending.leaving) = (false, None);
        (pending.said_slow, pending.given_up) = (false, false);
        shared.changed.notify_all();
        return None;
    }
    Some((files, pending.leaving.is_some()))
}

fn wake() {
    if let Some(wake) = WAKE.get() {
        wake();
    }
}

impl Saver {
    pub fn new(
        settings: PathBuf,
        what: What,
        computer: Option<String>,
        write: fn(&Path, &[u8]) -> std::io::Result<()>,
    ) -> Saver {
        Saver { to: To { settings, what, computer, write }, shared: Arc::default() }
    }

    /// Saves which run here, and the settings every computer with the library shares if those
    /// changed.
    pub fn save(&self, settings: Option<Vec<u8>>, running: &Running) {
        self.ask(settings, Some(serde_json::to_vec_pretty(running).unwrap_or_default()));
    }

    /// Saves a desk's settings, as [`save`] does.
    pub fn save_gear<S: Gear>(&self, settings: &S, switched: (bool, bool)) {
        let (offered, here) = files(settings, switched);
        self.ask(Some(offered), Some(serde_json::to_vec_pretty(&here).unwrap_or_default()));
    }

    /// Saves a file every computer with the library has alike.
    pub fn save_shared(&self, settings: Vec<u8>) {
        self.ask(Some(settings), None);
    }

    fn ask(&self, settings: Option<Vec<u8>>, here: Option<Vec<u8>>) {
        let refused = settings.as_ref().and_then(|_| whole_file::save_refused(&self.to.settings, self.to.what));
        let mut pending = self.shared.lock();
        if refused.is_some() {
            pending.refused = refused;
        } else if settings.is_some() {
            pending.files.settings = settings;
        }
        if here.is_some() {
            pending.files.here = here;
        }
        pending.asked += 1;
        if pending.writing {
            self.shared.changed.notify_all();
            return;
        }
        pending.writing = true;
        drop(pending);
        let (shared, to) = (self.shared.clone(), self.to.clone());
        let started =
            std::thread::Builder::new().name(format!("{} save", self.to.name())).spawn(move || to.work(&shared));
        if let Err(error) = started {
            crate::applog::problem("saving", &format!("could not start saving {}: {error}", self.to.name()));
            // Written here, and what can't be is kept aside: nobody is there to try again.
            self.leave();
            self.to.work(&self.shared);
        }
    }

    /// The last save asked for, to look at once it was tried.
    pub fn saving(&self) -> Saving {
        Saving { number: self.shared.lock().asked, shared: self.shared.clone() }
    }

    /// Whether something asked for isn't on the disk yet, and an end the system makes hasn't given it up.
    pub fn unsaved(&self) -> bool {
        let pending = self.shared.lock();
        pending.writing && !pending.given_up
    }

    /// Waits until the last save asked for was tried once, `until` then at most. Whether everything asked
    /// for is on the disk.
    pub fn saved_by(&self, until: Instant) -> bool {
        let pending = self.shared.lock();
        let number = pending.asked;
        let left = until.saturating_duration_since(Instant::now());
        let waited = self.shared.changed.wait_timeout_while(pending, left, |pending| pending.done < number);
        let pending = waited.unwrap_or_else(PoisonError::into_inner).0;
        pending.done >= number && pending.went().is_ok()
    }

    /// Waits until the last save asked for was tried once. The error is a sentence.
    #[cfg(test)]
    pub fn wait_tried(&self) -> Result<(), String> {
        let mut pending = self.shared.lock();
        let number = pending.asked;
        while pending.done < number {
            pending = self.shared.changed.wait(pending).unwrap_or_else(PoisonError::into_inner);
        }
        pending.went()
    }

    /// The app quits: what can't be written is tried once more now, then kept in the library's "Not
    /// saved" folder. Nothing is waited for here ([`Saver::holds_quit`]).
    pub fn leave(&self) {
        let mut pending = self.shared.lock();
        if pending.writing && pending.leaving.is_none() {
            pending.leaving = Some(Instant::now());
            self.shared.changed.notify_all();
        }
    }

    /// Whether a quit still waits for it: something asked for is still being written. After
    /// [`LEAVE_WITHIN`] the log says so, once, and the next start names it, should the app be ended
    /// before it is saved (`last_run::not_saved`).
    pub fn holds_quit(&self) -> bool {
        let mut pending = self.shared.lock();
        let slow = pending.leaving.is_some_and(|since| since.elapsed() >= LEAVE_WITHIN);
        if pending.writing && slow && !std::mem::replace(&mut pending.said_slow, true) {
            let name = self.to.name();
            // (Under the lock: the thread takes the name back as it is done.)
            crate::applog::last_run::not_saved_always(&name);
            crate::applog::problem("saving", &format!("quitting still waits for {name}: the disk doesn't answer"));
        }
        pending.writing
    }

    /// The file a quit has waited for longer than [`LEAVE_WITHIN`], for the notices.
    pub fn slow(&self) -> Option<String> {
        let pending = self.shared.lock();
        let slow = pending.writing && pending.said_slow;
        slow.then(|| self.to.settings.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }

    /// [`Saver::leave`] of each, and waits until all are done, however long it takes: for a quit a person
    /// asked for.
    pub fn wait_until_done(savers: &[&Saver]) {
        savers.iter().for_each(|saver| saver.leave());
        loop {
            // Each is asked every time: all that are slow are named, not only the first.
            let held: Vec<_> = savers.iter().filter(|saver| saver.holds_quit()).collect();
            let Some(Saver { shared, .. }) = held.first() else { return };
            let done = shared.changed.wait_timeout_while(shared.lock(), Duration::from_secs(1), |now| now.writing);
            drop(done.unwrap_or_else(PoisonError::into_inner));
        }
    }

    /// [`Saver::leave`], and waits until that is done, [`LEAVE_WITHIN`] at most from when it was first
    /// asked: for an end for which the system gives the app no longer. What isn't saved by then is
    /// said at the next start: it can't be kept in "Not saved", in the same folder.
    pub fn wait(&self) {
        self.leave();
        let pending = self.shared.lock();
        let left = pending.leaving.map_or(Duration::ZERO, |since| LEAVE_WITHIN.saturating_sub(since.elapsed()));
        let waited = self.shared.changed.wait_timeout_while(pending, left, |pending| pending.writing);
        let mut pending = waited.unwrap_or_else(PoisonError::into_inner).0;
        if pending.writing && !std::mem::replace(&mut pending.given_up, true) {
            // The next start says it: not in other words too.
            _ = pending.said.as_deref().is_some_and(whole_file::unsay);
            let name = self.to.name();
            // (Under the lock, as in `holds_quit`.)
            crate::applog::last_run::not_saved_always(&name);
            drop(pending);
            crate::applog::problem("saving", &format!("{name}: changes not saved (the disk doesn't answer)"));
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Waits until it is `ready`.
    fn until(what: &str, ready: impl Fn() -> bool) {
        let began = std::time::Instant::now();
        while !ready() {
            assert!(began.elapsed() < std::time::Duration::from_secs(20), "{what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// How the last save went, once it was tried.
    fn tried(saver: &Saver) -> Result<(), String> {
        let saving = saver.saving();
        until("the first try answers", || saving.done().is_some());
        saving.done().expect("tried")
    }

    /// A disk that is full while there is a file named `full` on it.
    fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if path.with_file_name("full").exists() {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        std::fs::write(path, bytes)
    }

    /// What is kept for the notices that has these words, taken.
    fn said(words: &str) -> Vec<String> {
        whole_file::tests::take_unsaid_of(|said| said.contains(words))
    }

    /// The files of the "Not saved" folder of `dir`.
    fn aside(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir.join("Not saved")).into_iter().flatten().flatten().map(|entry| entry.path()).collect()
    }

    /// A save that fails is told to the command that asked as its first try ends, not when a later one
    /// works; it is said once in the notices however many tries fail, and tried again, as it is by
    /// then, until it is written; that is said too.
    #[test]
    fn a_save_that_fails_is_told_to_its_command_said_once_and_tried_again() {
        let dir = whole_file::tests::TestDir::new("saver");
        let path = dir.0.join("saver-again.json");
        // (AirPlay's words: no other test here has a save of them fail.)
        let saver = Saver::new(path.clone(), What::Settings, Some("here".to_owned()), write);
        assert_eq!(saver.saving().done(), Some(Ok(())), "nothing asked for yet");
        let full = "Could not save the settings: the disk is full";
        let running = Running { on: vec!["osc-1".to_owned()] };
        std::fs::write(dir.0.join("full"), "").unwrap();
        saver.save(Some(b"one".to_vec()), &running);
        assert_eq!(tried(&saver), Err(full.to_owned()));
        assert!(saver.unsaved(), "still tried again");
        assert_eq!(load::<Running>(&path, Some("here")), Some(running.clone()), "the other file is written");
        saver.save(None, &Running::default());
        assert_eq!(tried(&saver), Err(full.to_owned()), "the settings aren't there yet");
        saver.save(Some(b"two".to_vec()), &running);
        assert_eq!(tried(&saver), Err(full.to_owned()));
        let told = said(full);
        assert_eq!(told.len(), 1, "the first time in a row: {told:?}");
        assert!(told[0].contains("SoftPresenter tries again in a moment"), "{told:?}");
        std::fs::remove_file(dir.0.join("full")).unwrap();
        until("written at a later try", || !saver.unsaved());
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(saver.saving().done(), Some(Ok(())));
        assert_eq!(said("saver-again.json"), ["\u{201c}saver-again.json\u{201d} is saved now."]);
        assert!(said(full).is_empty());
    }

    /// What another computer with the library saved while a save here was failing is kept beside the
    /// file before the next try goes over it.
    #[test]
    fn a_later_try_keeps_what_another_computer_saved_meanwhile() {
        let dir = whole_file::tests::TestDir::new("saver-elsewhere");
        let path = dir.0.join("outputs.json");
        std::fs::write(&path, "before").unwrap();
        let read = whole_file::read(&path, What::Outputs, |text| Ok(text.to_owned()));
        assert_eq!(read.unwrap().as_deref(), Some("before"));
        let saver = Saver::new(path.clone(), What::Outputs, None, write);
        std::fs::write(dir.0.join("full"), "").unwrap();
        saver.save(Some(b"ours".to_vec()), &Running::default());
        assert!(tried(&saver).is_err());
        std::fs::write(&path, "the other computer's").unwrap();
        std::fs::remove_file(dir.0.join("full")).unwrap();
        until("written at a later try", || !saver.unsaved());
        assert_eq!(std::fs::read(&path).unwrap(), b"ours");
        let kept: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(whole_file::CHANGED_ELSEWHERE))
            .map(|entry| std::fs::read(entry.path()).unwrap())
            .collect();
        assert_eq!(kept, [b"the other computer's".to_vec()]);
    }

    /// What still can't be saved as the app quits is kept in "Not saved". One nobody was told of yet is
    /// left for the next start, once: as what couldn't be saved, or, when it can't be kept either, as a
    /// song that couldn't, and not in both ways.
    #[test]
    fn what_cant_be_saved_at_quit_is_kept_aside_and_told_once() {
        let dir = whole_file::tests::TestDir::new("saver-quit");
        let saver = |name: &str| {
            let saver = Saver::new(dir.0.join(format!("{name}.json")), What::StageLayouts, None, write);
            saver.save(Some(b"ours".to_vec()), &Running::default());
            saver
        };
        let problem = "Could not save the stage layouts: the disk is full";
        let lost = |name: &str| crate::applog::last_run::lost().iter().any(|lost| lost == name);
        std::fs::write(dir.0.join("full"), "").unwrap();
        let kept = saver("saver-kept");
        assert!(tried(&kept).is_err());
        kept.wait();
        assert!(!kept.unsaved());
        assert_eq!(kept.saving().done(), Some(Err(problem.to_owned())));
        let files = aside(&dir.0);
        let [file] = files.as_slice() else { panic!("{files:?}") };
        assert!(file.file_name().unwrap().to_string_lossy().starts_with("saver-kept "), "{file:?}");
        assert_eq!(std::fs::read(file).unwrap(), b"ours");
        assert_eq!(said(problem).len(), 1);
        assert!(!lost("saver-kept"));
        // A file where the folder goes: nothing can be kept there.
        std::fs::remove_dir_all(dir.0.join("Not saved")).unwrap();
        std::fs::write(dir.0.join("Not saved"), "").unwrap();
        let gone = saver("saver-gone");
        assert!(tried(&gone).is_err());
        gone.wait();
        assert!(lost("saver-gone"), "the next start says it");
        assert!(said(problem).is_empty(), "and only so");
    }

    /// Saves that stand still, as in a network folder that doesn't answer, hold up nothing as a quit asks
    /// them to end (the screens close next). It can see that they aren't done, and once the folder
    /// answers all of them are saved, with nothing left for the next start to name.
    #[test]
    fn saves_that_stand_still_hold_up_no_quit_that_asks_them_to_end_and_lose_nothing() {
        /// Comes back once the folder has a file named `answers`.
        fn still(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            while !path.with_file_name("answers").exists() {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::fs::write(path, bytes)
        }
        let dir = whole_file::tests::TestDir::new("saver-still");
        let names = ["still-1", "still-2", "still-3", "still-4"];
        let file = |name: &str| dir.0.join(format!("{name}.json"));
        let savers = names.map(|name| {
            let saver = Saver::new(file(name), What::StageLayouts, None, still);
            saver.save(Some(b"ours".to_vec()), &Running::default());
            saver
        });
        let began = Instant::now();
        savers.iter().for_each(Saver::leave);
        assert!(savers.iter().all(Saver::holds_quit));
        let took = began.elapsed();
        std::thread::sleep(Duration::from_millis(200));
        let held = savers.iter().all(Saver::holds_quit);
        // (Before anything is asserted: a saver dropped waits for its save.)
        std::fs::write(dir.0.join("answers"), "").unwrap();
        savers.iter().for_each(Saver::wait);
        assert!(took < Duration::from_secs(5) && held, "{took:?}, still held: {held}");
        for (saver, name) in savers.iter().zip(names) {
            assert!(!saver.holds_quit());
            assert_eq!(saver.saving().done(), Some(Ok(())));
            assert_eq!(std::fs::read(file(name)).unwrap(), b"ours");
        }
        let lost = crate::applog::last_run::lost();
        assert!(!names.iter().any(|name| lost.iter().any(|lost| lost == name)), "{lost:?}");
    }

    /// An end the system makes waits for one limit for all of them together, not one each; what they were
    /// to save is named at the next start.
    #[test]
    fn an_end_the_system_makes_waits_for_saves_that_stand_still_together() {
        static ANSWERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        fn still(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            while !ANSWERS.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::fs::write(path, bytes)
        }
        let dir = whole_file::tests::TestDir::new("saver-ended");
        let names = ["ended-1", "ended-2", "ended-3", "ended-4"];
        let savers = names.map(|name| {
            let saver = Saver::new(dir.0.join(format!("{name}.json")), What::StageLayouts, None, still);
            saver.save(Some(b"ours".to_vec()), &Running::default());
            saver
        });
        let began = Instant::now();
        savers.iter().for_each(Saver::leave);
        savers.iter().for_each(Saver::wait);
        let took = began.elapsed();
        let named = || {
            let lost = crate::applog::last_run::lost();
            names.iter().filter(|name| lost.iter().any(|lost| lost == *name)).count()
        };
        let lost = named();
        let told_unsaved = savers.iter().filter(|saver| saver.unsaved()).count();
        ANSWERS.store(true, std::sync::atomic::Ordering::Release);
        assert!(took >= LEAVE_WITHIN && took < LEAVE_WITHIN + Duration::from_secs(5), "{took:?}");
        assert_eq!((lost, told_unsaved), (4, 0));
        until("the disk answers again", || !savers.iter().any(Saver::holds_quit));
        until("saved after all: named no longer", || named() == 0);
    }

    /// A person's quit waits past that limit, and all it waits for is named meanwhile, should the app be
    /// ended; not once it is saved.
    #[test]
    fn a_persons_quit_waits_until_a_save_that_stands_still_is_done() {
        static ANSWERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        fn still(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            while !ANSWERS.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::fs::write(path, bytes)
        }
        let dir = whole_file::tests::TestDir::new("saver-person");
        let names = ["person-1", "person-2", "person-3"];
        let file = |name: &str| format!("{name}.json");
        let savers = names.map(|name| {
            let saver = Saver::new(dir.0.join(file(name)), What::StageLayouts, None, still);
            saver.save(Some(b"ours".to_vec()), &Running::default());
            saver
        });
        let named = || {
            let lost = crate::applog::last_run::lost();
            names.map(|name| lost.iter().any(|lost| lost == name))
        };
        let began = Instant::now();
        let seen = std::thread::scope(|scope| {
            let seen = scope.spawn(|| {
                std::thread::sleep(LEAVE_WITHIN + Duration::from_secs(2));
                let seen = (named(), savers.each_ref().map(Saver::slow));
                ANSWERS.store(true, std::sync::atomic::Ordering::Release);
                seen
            });
            Saver::wait_until_done(&savers.each_ref());
            seen.join()
        });
        assert!(began.elapsed() >= LEAVE_WITHIN + Duration::from_secs(2), "it went after {:?}", began.elapsed());
        assert_eq!(seen.expect("looked at"), ([true; 3], names.map(|name| Some(file(name)))));
        for (saver, name) in savers.iter().zip(names) {
            assert_eq!(std::fs::read(dir.0.join(file(name))).unwrap(), b"ours");
            assert_eq!(saver.slow(), None);
        }
        until("named no longer", || named() == [false; 3]);
    }

    /// Windows asks for everything to be saved while the app stays open: waited for until each was tried,
    /// for so long at most, and only what is on the disk counts as saved. Nothing is given up.
    #[test]
    fn a_save_waited_for_while_the_app_stays_open_says_whether_it_is_saved() {
        let dir = whole_file::tests::TestDir::new("saver-by");
        let saver = Saver::new(dir.0.join("by-1.json"), What::BiblePage, None, write);
        let soon = || Instant::now() + Duration::from_secs(20);
        assert!(saver.saved_by(soon()), "nothing to save");
        saver.save(Some(b"one".to_vec()), &Running::default());
        assert!(saver.saved_by(soon()));
        std::fs::write(dir.0.join("full"), "").unwrap();
        saver.save(Some(b"two".to_vec()), &Running::default());
        assert!(!saver.saved_by(soon()));
        assert!(saver.unsaved() && aside(&dir.0).is_empty(), "tried again, not kept aside");
        std::fs::remove_file(dir.0.join("full")).unwrap();
        until("written at a later try", || !saver.unsaved());
        assert_eq!(std::fs::read(dir.0.join("by-1.json")).unwrap(), b"two");
    }

    /// What belongs to a room's desk is its computer's: taken from the library once, as something is
    /// first saved there, and its own from then on, whatever the library has by then. Until then the
    /// library's is only offered, with everything off and nothing allowed.
    #[test]
    fn a_computer_takes_the_librarys_settings_once_and_keeps_its_own() {
        use crate::mixer::store::{Settings, load as mixer, saver};
        use crate::mixer::{Strip, follow::Row};
        let dir = crate::test_folder::folder().join(format!("sp-here-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mixer.json");
        let at = |computer: &str| mixer(Some(&path), Some(computer)).0;
        let store = |settings: &Settings, computer: &str| {
            // Written once it is dropped.
            saver(&path, Some(computer)).save_gear(settings, (settings.connect, settings.automations));
        };
        let mic = |n: u8| crate::mixer::Channel::new(Strip::Input(n)).expect("a channel");
        // Every setting another than the usual, and another at each computer.
        let room = |n: u8| Settings {
            address: format!("10.0.0.{n}"),
            port: 4000 + u16::from(n),
            connect: true,
            automations: true,
            allow: crate::mixer::store::Allow { mutes: true, levels: n == 1, ..Default::default() },
            ceiling_db: -f32::from(n),
            desk_wins_seconds: u64::from(n),
            names: [(Strip::Input(n), "Pastor".to_owned())].into(),
            links: vec![Strip::Input(n * 2 + 1)],
            follow: vec![Row::program(1, &[mic(n)], &[])],
            ..Settings::default()
        };
        let offered = |n: u8, never_here: bool| Settings {
            connect: false,
            automations: false,
            never_here,
            allow: Default::default(),
            ceiling_db: 0.0,
            ..room(n)
        };
        assert_eq!(at("office"), Settings::default(), "nothing set up anywhere");
        store(&room(1), "church");
        assert_eq!(at("office"), offered(1, true));
        store(&room(2), "chapel");
        let library: Settings = serde_json::from_slice(&std::fs::read(&path).expect("its file")).expect("json");
        assert_eq!(library, offered(2, false), "no other computer reads what is allowed");
        assert_eq!((at("church"), at("chapel")), (room(1), room(2)));
        assert_eq!(at("office"), offered(2, true), "the last saved anywhere, as long as it has none");
        told(&path, What::Mixer, Some("office")).expect("kept");
        assert_eq!(at("office"), offered(2, false));
        store(&at("office"), "office");
        told(&path, What::Mixer, Some("office")).expect("nothing to keep");
        store(&room(1), "church");
        assert_eq!(at("office"), offered(2, false), "taken once");
        store(&Settings { address: String::new(), connect: false, ..room(1) }, "church");
        assert_eq!(at("chapel"), room(2), "forgotten in the church");

        // A setting its file doesn't have yet is the library's, once; what may be sent never is.
        let chapel = file(&path, "chapel");
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&chapel).expect("its file")).expect("json");
        for missing in ["links", "allow", "ceiling_db"] {
            json["settings"].as_object_mut().expect("settings").remove(missing).expect("there");
        }
        std::fs::write(&chapel, json.to_string()).expect("written");
        let took = Settings { links: room(1).links, allow: Default::default(), ceiling_db: 0.0, ..room(2) };
        assert_eq!(at("chapel"), took);
        store(&room(3), "church");
        assert_eq!(at("chapel"), took, "and its own from then on");

        // On, but with no settings of its own: off, and said again.
        std::fs::write(&chapel, r#"{ "connect": true, "automations": true }"#).expect("written");
        assert_eq!(at("chapel"), offered(3, true));
        // Its own can't be read: kept aside and said, and not on with another room's.
        std::fs::write(&chapel, r#"{ "connect": true, "settings": { "follow": 7 } }"#).expect("written");
        let (settings, unread) = mixer(Some(&path), Some("chapel"));
        assert_eq!(settings, offered(3, false));
        assert!(unread.is_some() && !chapel.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
