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
use std::time::Duration;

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

/// Wakes the app's thread, for what a [`Saver`] has to tell the operator.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// How the savers wake the app's thread once there is something to take ([`Saver::take_said`]).
pub fn wake_with(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// Writes a settings file the library's writer doesn't save, and this computer's own beside it, on a
/// thread of its own: the latest asked for, after what is being written. What can't be written is
/// tried again as the library's writer's is (`writer::retry_after`), until it is or the app quits.
/// The operator is told once that it can't, and once that it is saved ([`Saver::take_said`]). What
/// still can't be as the app quits is kept in the library's "Not saved" folder.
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
    /// Told when something is asked for, and when there is nothing left to write.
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
    /// Something was asked for since the thread last looked: a failed save doesn't wait out its time.
    asked: bool,
    /// The app quits: what can't be written now is kept aside.
    leaving: bool,
    /// How many tries in a row have failed.
    tries: u32,
    said: Vec<Result<String, String>>,
}

impl To {
    /// Their name, for the log.
    fn name(&self) -> String {
        self.settings.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Writes the two; what couldn't be is given back, with why.
    fn save(&self, files: Files) -> Result<(), (Files, std::io::Error)> {
        let mut left = Files::default();
        let mut why = None;
        if let (Some(bytes), Some(computer)) = (files.here, &self.computer) {
            let path = file(&self.settings, computer);
            let as_it_is = std::fs::read(&path).is_ok_and(|kept| kept == bytes);
            if !as_it_is
                && !whole_file::save_refused(&path, self.what)
                && let Err(error) = whole_file::replace_in_folder(&path, &bytes)
            {
                (left.here, why) = (Some(bytes), Some(error));
            }
        }
        if let Some(bytes) = files.settings
            && let Err(error) = (self.write)(&self.settings, &bytes)
        {
            (left.settings, why) = (Some(bytes), Some(error));
        }
        why.map_or(Ok(()), |why| Err((left, why)))
    }

    /// Keeps what couldn't be written in the library's "Not saved" folder, for its user only: a
    /// webhook's address or a source's header may be secret.
    fn keep_aside(&self, files: Files) {
        let own = self.computer.as_ref().map(|computer| file(&self.settings, computer));
        for (path, bytes) in [(Some(self.settings.clone()), files.settings), (own, files.here)] {
            let (Some(path), Some(bytes)) = (path, bytes) else { continue };
            let name = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = path.with_file_name("Not saved");
            let said = match crate::keep_aside_in(&folder, &name, "json", &bytes, whole_file::write_new_private) {
                Ok(kept) => format!(
                    "{name}: could not be saved; SoftPresenter's version is kept in Not saved/{}",
                    kept.file_name().unwrap_or_default().to_string_lossy()
                ),
                Err(error) => format!("{name}: changes not saved ({error})"),
            };
            crate::applog::problem("saving", &said);
        }
    }

    /// The thread: writes what is asked for until there is nothing left.
    fn work(&self, shared: &Shared) {
        loop {
            let (files, leaving) = {
                let mut pending = shared.lock();
                if pending.tries > 0 {
                    let wait: Duration = crate::writer::retry_after(pending.tries);
                    let still = |pending: &mut Pending| !pending.asked && !pending.leaving;
                    pending = shared
                        .changed
                        .wait_timeout_while(pending, wait, still)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                pending.asked = false;
                let files = std::mem::take(&mut pending.files);
                if matches!(files, Files { settings: None, here: None }) {
                    (pending.writing, pending.leaving) = (false, false);
                    shared.changed.notify_all();
                    return;
                }
                (files, pending.leaving)
            };
            let saved = self.save(files);
            let mut pending = shared.lock();
            let news = match saved {
                Ok(()) => {
                    let tries = std::mem::take(&mut pending.tries);
                    (tries > 0).then(|| {
                        let file = self.settings.file_name().unwrap_or_default().to_string_lossy();
                        crate::applog::event("saving", &format!("wrote {file} after {tries} failed saves"));
                        Ok(whole_file::saved_now(&crate::i18n::quoted(&file)))
                    })
                }
                Err((left, error)) => {
                    let problem = self.what.not_saved(&error);
                    crate::applog::problem("saving", &format!("could not write {}: {error}", self.name()));
                    let first = pending.tries == 0;
                    if leaving {
                        pending.tries = 0;
                        self.keep_aside(left);
                        first.then_some(Err(problem))
                    } else {
                        pending.tries += 1;
                        // Never over what was asked for meanwhile.
                        let newer = &mut pending.files;
                        newer.settings = newer.settings.take().or(left.settings);
                        newer.here = newer.here.take().or(left.here);
                        first.then(|| Err(whole_file::trying_again(&problem)))
                    }
                }
            };
            if let Some(news) = news {
                pending.said.push(news);
                drop(pending);
                if let Some(wake) = WAKE.get() {
                    wake();
                }
            }
        }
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
        let settings = settings.filter(|_| !whole_file::save_refused(&self.to.settings, self.to.what));
        let mut pending = self.shared.lock();
        pending.files.settings = settings.or(pending.files.settings.take());
        pending.files.here = here.or(pending.files.here.take());
        pending.asked = true;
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
            self.shared.lock().leaving = true;
            self.to.work(&self.shared);
        }
    }

    /// What to tell the operator since this was last asked: that it can't be saved, or that it is
    /// now.
    pub fn take_said(&self) -> Vec<Result<String, String>> {
        std::mem::take(&mut self.shared.lock().said)
    }

    /// Whether something asked for isn't on the disk yet.
    pub fn unsaved(&self) -> bool {
        self.shared.lock().writing
    }

    /// Waits until what was asked for is on the disk, as the app quits: what can't be written is
    /// tried once more, then kept in the library's "Not saved" folder.
    pub fn wait(&self) {
        let mut pending = self.shared.lock();
        if pending.writing {
            pending.leaving = true;
            self.shared.changed.notify_all();
        }
        while pending.writing {
            pending = self.shared.changed.wait(pending).unwrap_or_else(PoisonError::into_inner);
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

    /// What belongs to a room's desk is its computer's: taken from the library once, as something is
    /// first saved there, and its own from then on, whatever the library has by then. Until then the
    /// library's is only offered, with everything off and nothing allowed.
    #[test]
    fn a_computer_takes_the_librarys_settings_once_and_keeps_its_own() {
        use crate::mixer::store::{Settings, load as mixer, saver};
        use crate::mixer::{Strip, follow::Row};
        let dir = std::env::temp_dir().join(format!("sp-here-own-{}", std::process::id()));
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

    /// Outputs that can't be saved (a full disk; here a folder stands where the file is) are said
    /// once, however many tries fail, and tried again until they are written, as they are by then;
    /// that is said too. What still can't be as the app quits is kept in "Not saved".
    #[test]
    fn a_save_that_fails_is_said_once_tried_again_and_kept_aside_at_quit() {
        let dir = std::env::temp_dir().join(format!("sp-here-failed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("outputs.json");
        std::fs::create_dir_all(&path).expect("a folder where the file is");
        let saver = Saver::new(path.clone(), What::Outputs, Some("here".to_owned()), whole_file::replace_in_folder);
        let until = |what: &str, ready: &dyn Fn() -> bool| {
            let began = std::time::Instant::now();
            while !ready() {
                assert!(began.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let tries = || saver.shared.lock().tries;
        let running = Running { on: vec!["osc-1".to_owned()] };

        saver.save(Some(b"one".to_vec()), &running);
        until("the failure", &|| tries() == 1);
        let said = saver.take_said();
        let [Err(problem)] = said.as_slice() else { panic!("{said:?}") };
        assert!(problem.starts_with("Could not save the outputs: "), "{problem}");
        assert!(problem.contains("SoftPresenter tries again in a moment"), "{problem}");
        assert!(saver.unsaved());
        assert_eq!(load::<Running>(&path, Some("here")), Some(running.clone()), "the other file is written");

        saver.save(Some(b"two".to_vec()), &running);
        until("a change is tried at once", &|| tries() == 2);
        assert!(saver.take_said().is_empty(), "said once");

        std::fs::remove_dir(&path).expect("out of the way");
        until("written at a later try", &|| !saver.unsaved());
        assert_eq!(std::fs::read(&path).expect("the file"), b"two");
        let said = saver.take_said();
        let [Ok(saved)] = said.as_slice() else { panic!("{said:?}") };
        assert_eq!(saved, "\u{201c}outputs.json\u{201d} is saved now.");

        std::fs::remove_file(&path).expect("removed");
        std::fs::create_dir(&path).expect("a folder in its place again");
        saver.save(Some(b"three".to_vec()), &running);
        until("the second failure", &|| tries() > 0);
        saver.wait();
        assert!(!saver.unsaved());
        let kept: Vec<PathBuf> =
            std::fs::read_dir(dir.join("Not saved")).expect("kept").flatten().map(|entry| entry.path()).collect();
        let [kept] = kept.as_slice() else { panic!("{kept:?}") };
        assert!(kept.file_name().is_some_and(|name| name.to_string_lossy().starts_with("outputs ")), "{kept:?}");
        assert_eq!(std::fs::read(kept).expect("read"), b"three");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
