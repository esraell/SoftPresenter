//! What of the studio's gear is this computer's: the address of its desk or switcher, whether that
//! is connected as the app starts, and whether the mixer's rules act.
//!
//! The gear's settings (names, camera rows) lie in the library's folder, which may be
//! synced to other computers. Nothing touches the gear by itself, so this is kept apart from them,
//! in a file of this computer's own beside them (`mixer-on-HASH.json`, with the hash
//! `mcp::this_computer` gives). On a computer where nobody switched it on it is off; and as no
//! computer writes another's file, one saving its settings late never switches off the gear of the
//! computer that runs the service.
//!
//! Two rooms with one library each have a desk of their own, so the address is this computer's too,
//! from the first time the gear was switched on here. The library's settings keep one as well, the
//! last saved at any computer: it is what a computer with none of its own is offered
//! ([`standing`]), and connects nothing by itself.
//!
//! The outputs ([`crate::outputs`]) and the sources of live values ([`crate::sources`]) are kept
//! the same way: `outputs-on-HASH.json` and `sources-on-HASH.json` name the ones that run at this
//! computer ([`Running`]), and one [`Saver`] writes both that and their settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::whole_file::{self, What};

/// What is on at this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Here {
    /// Connects as the app starts.
    pub connect: bool,
    /// The mixer's rules, and the steps of macros and slides, may act (the switcher has none).
    pub automations: bool,
    /// This computer's own address for it; empty until it was switched on here.
    pub address: String,
}

/// What is on at this computer, of what was `kept` here, and at which address: its own, or else the
/// library's (`shared`; empty: none is set up). And whether the library has gear set up that nobody
/// has switched on or off here, which is to be said.
pub fn standing(kept: Option<Here>, shared: &str) -> (Here, bool) {
    let offered = |here: Here| Here { address: shared.to_owned(), ..here };
    match kept {
        Some(here) if !here.address.is_empty() => (here, false),
        // Switched on before any computer had given an address, or off here: the library's is no
        // more than offered.
        Some(here) if shared.is_empty() || !(here.connect || here.automations) => (offered(here), false),
        _ => (offered(Here::default()), !shared.is_empty()),
    }
}

/// What to keep for this computer: `now`, its address only once the gear was switched on here. One
/// merely offered by the library may change with it.
pub fn own(now: Here, settings: &Path, computer: Option<&str>) -> Here {
    let has_own = || load::<Here>(settings, computer).is_some_and(|kept| !kept.address.is_empty());
    if now.connect || now.automations || has_own() { now } else { Here { address: String::new(), ..now } }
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
        if let Some(bytes) = settings
            && let Err(error) = (self.write)(self.settings.parent().unwrap_or(Path::new("")), &bytes)
        {
            self.failed(&error);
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

    /// Whose address a computer goes by: its own once it has one, whatever the library has by then
    /// (another, another port, none); the library's until then, and that connects nothing by itself.
    #[test]
    fn a_computers_own_address_wins_and_the_librarys_is_only_offered() {
        let here = |connect, automations, address: &str| Here { connect, automations, address: address.to_owned() };
        let own = here(true, true, "10.0.0.5:51325");
        for shared in ["10.0.0.5:51325", "10.0.0.5:51326", "10.0.0.9:51325", ""] {
            assert_eq!(standing(Some(own.clone()), shared), (own.clone(), false), "{shared}");
        }
        let shared = "10.0.0.9:51325";
        assert_eq!(standing(None, shared), (here(false, false, shared), true));
        assert_eq!(standing(None, ""), (here(false, false, ""), false));
        assert_eq!(standing(Some(here(false, false, "")), shared), (here(false, false, shared), false), "told already");
        for on in [here(true, false, ""), here(false, true, "")] {
            assert_eq!(standing(Some(on), shared), (here(false, false, shared), true), "on for no address known");
        }
        assert_eq!(standing(Some(here(false, true, "")), ""), (here(false, true, ""), false), "before any address");

        // An address merely offered isn't kept as this computer's; one it has stays, off too.
        let dir = std::env::temp_dir().join(format!("sp-here-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let settings = dir.join("mixer.json");
        let off = here(false, false, shared);
        assert_eq!(super::own(off.clone(), &settings, Some("office")), here(false, false, ""));
        let on = here(true, false, shared);
        assert_eq!(super::own(on.clone(), &settings, Some("office")), on);
        keep(&settings, What::Mixer, Some("office"), &on).expect("kept");
        assert_eq!(super::own(off.clone(), &settings, Some("office")), off);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
