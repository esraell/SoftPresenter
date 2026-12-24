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
//! computer ([`Running`]), and one [`Saver`] writes both that and their settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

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
    (connect, automations): (bool, bool),
) -> Result<(), String> {
    let here = Here { connect, automations, settings: Some(settings.clone()) };
    let own = keep(path, what, computer, &here);
    let json = serde_json::to_string_pretty(&settings.clone().offered()).unwrap_or_default();
    whole_file::save_now(path, what, json.as_bytes()).and(own)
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

/// Writes the settings of the outputs, or of the sources, on a thread of its own, and which of
/// them run at this computer: the latest asked for, after what is being written.
pub struct Saver {
    to: To,
    shared: Arc<(Mutex<Pending>, Condvar)>,
}

/// Where a [`Saver`] writes.
#[derive(Clone)]
struct To {
    /// The settings file, shared with the library.
    settings: PathBuf,
    what: What,
    computer: Option<String>,
    /// Writes the settings whole in their folder, for their user only.
    write: fn(&Path, &[u8]) -> std::io::Result<()>,
}

#[derive(Default)]
struct Pending {
    settings: Option<Vec<u8>>,
    running: Option<Running>,
    writing: bool,
}

impl To {
    /// Their name, for the log.
    fn name(&self) -> String {
        self.settings.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn failed(&self, error: &std::io::Error) {
        let file = self.settings.file_name().unwrap_or_default().to_string_lossy();
        crate::applog::event(&self.name(), &format!("{file} couldn't be saved: {}", error.kind()));
    }

    fn save(&self, settings: Option<Vec<u8>>, running: Option<Running>) {
        if let Some(running) = running
            && let Err(problem) = keep(&self.settings, self.what, self.computer.as_deref(), &running)
        {
            crate::applog::problem(&self.name(), &problem);
        }
        if let Some(bytes) = settings {
            // Another computer with the library may have changed them since.
            whole_file::keep_changed_elsewhere(&self.settings, &bytes);
            match (self.write)(self.settings.parent().unwrap_or(Path::new("")), &bytes) {
                Ok(()) => whole_file::note_written(&self.settings, crate::outside::stamp(&self.settings), &bytes),
                Err(error) => self.failed(&error),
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
    pub fn save(&self, settings: Option<Vec<u8>>, running: Running) {
        let settings = settings.filter(|_| !whole_file::save_refused(&self.to.settings, self.to.what));
        let (lock, _) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if settings.is_some() {
            pending.settings = settings;
        }
        pending.running = Some(running);
        if pending.writing {
            return;
        }
        pending.writing = true;
        let (shared, to) = (self.shared.clone(), self.to.clone());
        let started = std::thread::Builder::new().name(format!("{} save", self.to.name())).spawn(move || {
            let (lock, done) = &*shared;
            loop {
                let (settings, running) = {
                    let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
                    let due = (pending.settings.take(), pending.running.take());
                    if matches!(due, (None, None)) {
                        pending.writing = false;
                        done.notify_all();
                        return;
                    }
                    due
                };
                to.save(settings, running);
            }
        });
        if let Err(error) = started {
            pending.writing = false;
            self.to.failed(&error);
        }
    }

    /// Waits until what was asked for is on the disk.
    pub fn wait(&self) {
        let (lock, done) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while pending.writing {
            pending = done.wait(pending).unwrap_or_else(PoisonError::into_inner);
        }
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
        use crate::mixer::store::{Settings, load as mixer, save};
        use crate::mixer::{Strip, follow::Row};
        let dir = std::env::temp_dir().join(format!("sp-here-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("mixer.json");
        let at = |computer: &str| mixer(Some(&path), Some(computer)).0;
        let store = |settings: &Settings, computer: &str| save(Some(&path), settings, Some(computer)).expect("saved");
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
