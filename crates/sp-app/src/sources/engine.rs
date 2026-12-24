//! The sources running: one thread each, started and stopped as they are added, changed,
//! removed, paused and resumed, and their settings saved on a thread of their own. Every call
//! here returns at once (nothing waits on the network or the disk), so it can be made from the
//! window's thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use super::config::{self, MOST_SOURCES, SourceConfig};
use super::run::{self, Clock, Gate, Limits, RealClock};
use super::{Phase, SourceState, ValueSink};
use crate::gear::here::{self, Running, Saver};
use crate::i18n::tf;
use crate::whole_file::What;

pub struct Sources {
    sink: Arc<Tracker>,
    clock: Arc<dyn Clock>,
    limits: Limits,
    inner: Mutex<Inner>,
    saver: Saver,
    unread: Mutex<Option<crate::whole_file::Unread>>,
    /// Sources are set up with this library, and none was ever switched on or off at this
    /// computer: for the notices, once.
    elsewhere: AtomicBool,
}

struct Inner {
    configs: Vec<SourceConfig>,
    gates: HashMap<String, Arc<Gate>>,
}

impl Sources {
    /// The sources saved in the data folder `folder`, sending to `sink`. The folder may be synced
    /// to other computers, and a source runs only at one where it was added or resumed
    /// (`gear::here`); at any other it is paused.
    pub fn start(folder: PathBuf, sink: Arc<dyn ValueSink>) -> Sources {
        Sources::start_at(folder, sink, crate::mcp::this_computer())
    }

    /// [`Sources::start`], at the computer named.
    pub(super) fn start_at(folder: PathBuf, sink: Arc<dyn ValueSink>, computer: Option<String>) -> Sources {
        let clock: Arc<dyn Clock> = Arc::new(RealClock);
        let loaded = config::load(&folder);
        let settings = config::path_in(&folder);
        let here: Option<Running> = here::load(&settings, computer.as_deref());
        let elsewhere = here.is_none() && !loaded.sources.is_empty();
        let here = here.unwrap_or_default();
        let sources = Sources {
            sink: Arc::new(Tracker { out: sink, clock: clock.clone(), states: Mutex::new(HashMap::new()) }),
            clock,
            limits: Limits::USUAL,
            inner: Mutex::new(Inner { configs: Vec::new(), gates: HashMap::new() }),
            saver: Saver::new(settings, What::Sources, computer, config::write_at),
            unread: Mutex::new(loaded.unread),
            elsewhere: AtomicBool::new(elsewhere),
        };
        {
            let mut inner = sources.lock();
            for mut config in loaded.sources {
                config.paused = !here.has(&config.name);
                sources.launch(&mut inner, &config);
                inner.configs.push(config);
            }
            // What was left out is kept beside the file: the sources running take its place.
            if loaded.left_out {
                sources.save(&inner);
            } else if elsewhere {
                sources.save_running(&inner);
            }
        }
        sources
    }

    /// The settings file, if it was there and couldn't be read: for the notices, once.
    pub fn take_unread(&self) -> Option<crate::whole_file::Unread> {
        self.unread.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// Whether the library has sources that nobody switched on or off at this computer: true the
    /// first time only, as from then on it is kept that none runs here.
    pub fn take_elsewhere(&self) -> bool {
        self.elsewhere.swap(false, Ordering::AcqRel)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// A source's settings as saved, secrets included: never to be shown as they are.
    pub fn config(&self, name: &str) -> Option<SourceConfig> {
        self.lock().configs.iter().find(|config| config.name.eq_ignore_ascii_case(name)).cloned()
    }

    /// Each source's settings, secrets hidden, with its state.
    pub fn list(&self) -> Vec<(serde_json::Value, SourceState)> {
        let inner = self.lock();
        inner
            .configs
            .iter()
            .map(|config| {
                let state = self
                    .sink
                    .state(&config.name)
                    .unwrap_or_else(|| SourceState::new(if config.paused { Phase::Paused } else { Phase::Connecting }));
                (config.redacted(), state)
            })
            .collect()
    }

    /// Whether a source named `name` could be added, saying why not: the name is taken, or there
    /// are as many as there can be.
    pub fn has_room_for(&self, name: &str) -> Result<(), String> {
        has_room_for(&self.lock(), name)
    }

    pub fn add(&self, config: SourceConfig) -> Result<(), String> {
        config.check()?;
        let mut inner = self.lock();
        has_room_for(&inner, &config.name)?;
        self.launch(&mut inner, &config);
        inner.configs.push(config);
        self.save(&inner);
        Ok(())
    }

    /// Puts `config` in place of the source of its name, started again with it.
    pub fn replace(&self, config: SourceConfig) -> Result<(), String> {
        config.check()?;
        let mut inner = self.lock();
        let at = find(&inner, &config.name)?;
        let name = inner.configs[at].name.clone();
        halt(&mut inner, &name);
        self.launch(&mut inner, &config);
        inner.configs[at] = config;
        self.save(&inner);
        Ok(())
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        let mut inner = self.lock();
        let at = find(&inner, name)?;
        let config = inner.configs.remove(at);
        halt(&mut inner, &config.name);
        self.sink.forget(&config.name);
        self.save(&inner);
        Ok(())
    }

    /// Pauses or resumes a source at this computer. A paused source keeps its values and sends
    /// nothing.
    pub fn set_paused(&self, name: &str, paused: bool) -> Result<(), String> {
        let mut inner = self.lock();
        let at = find(&inner, name)?;
        if inner.configs[at].paused == paused {
            return Ok(());
        }
        inner.configs[at].paused = paused;
        let config = inner.configs[at].clone();
        halt(&mut inner, &config.name);
        self.launch(&mut inner, &config);
        self.save_running(&inner);
        Ok(())
    }

    /// Stops every source (when the app quits): nothing more is sent once this returns.
    pub fn stop(&self) {
        let mut inner = self.lock();
        for (_, gate) in inner.gates.drain() {
            gate.stop();
        }
    }

    /// The last save asked for, for the reply of the command that asked.
    pub fn saving(&self) -> here::Saving {
        self.saver.saving()
    }

    /// Waits until what was changed is on the disk.
    #[cfg(test)]
    pub fn wait_saved(&self) {
        self.saver.wait();
    }

    pub fn saver(&self) -> &Saver {
        &self.saver
    }

    /// Starts `config`'s thread, or says it's paused.
    fn launch(&self, inner: &mut Inner, config: &SourceConfig) {
        if config.paused {
            self.sink.paused(&config.name);
            return;
        }
        let sink: Arc<dyn ValueSink> = self.sink.clone();
        match run::spawn(config.clone(), sink, self.clock.clone(), self.limits) {
            Ok(gate) => {
                inner.gates.insert(config.name.clone(), gate);
            }
            Err(e) => {
                crate::applog::event("sources", &format!("{}: its thread couldn't start ({})", config.name, e.kind()))
            }
        }
    }

    fn save(&self, inner: &Inner) {
        self.saver.save(Some(config::to_bytes(&inner.configs)), &running(inner));
    }

    /// Only which run here: the settings, which other computers may share, aren't written again.
    fn save_running(&self, inner: &Inner) {
        self.saver.save(None, &running(inner));
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The sources that run at this computer.
fn running(inner: &Inner) -> Running {
    Running { on: inner.configs.iter().filter(|config| !config.paused).map(|config| config.name.clone()).collect() }
}

fn has_room_for(inner: &Inner, name: &str) -> Result<(), String> {
    if inner.configs.iter().any(|other| other.name.eq_ignore_ascii_case(name)) {
        return Err(tf("sources.name_taken", "There is already a source named {name}.", &[("name", name)]));
    }
    if inner.configs.len() >= MOST_SOURCES {
        return Err(tf(
            "sources.too_many",
            "There can be at most {n} sources: remove one first.",
            &[("n", &MOST_SOURCES.to_string())],
        ));
    }
    Ok(())
}

fn find(inner: &Inner, name: &str) -> Result<usize, String> {
    inner
        .configs
        .iter()
        .position(|config| config.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| tf("sources.no_such", "There is no source named {name}.", &[("name", name)]))
}

fn halt(inner: &mut Inner, name: &str) {
    if let Some(gate) = inner.gates.remove(name) {
        gate.stop();
    }
}

/// Keeps each source's last state (for lists), and passes everything on.
struct Tracker {
    out: Arc<dyn ValueSink>,
    clock: Arc<dyn Clock>,
    states: Mutex<HashMap<String, SourceState>>,
}

impl Tracker {
    fn states(&self) -> std::sync::MutexGuard<'_, HashMap<String, SourceState>> {
        self.states.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self, name: &str) -> Option<SourceState> {
        self.states().get(name).cloned()
    }

    fn forget(&self, name: &str) {
        self.states().remove(name);
    }

    fn paused(&self, name: &str) {
        let state = {
            let mut states = self.states();
            let state = states.entry(name.to_owned()).or_insert_with(|| SourceState::new(Phase::Paused));
            state.phase = Phase::Paused;
            state.error = None;
            state.clone()
        };
        self.out.source_state(name, state);
    }
}

impl ValueSink for Tracker {
    fn set_many(&self, source: &str, batch: Vec<(String, serde_json::Value)>) {
        {
            let now = self.clock.wall();
            let mut states = self.states();
            let state = states.entry(source.to_owned()).or_insert_with(|| SourceState::new(Phase::Live));
            state.last_update = Some(now);
            state.last_contact = Some(now);
        }
        self.out.set_many(source, batch);
    }

    fn source_state(&self, source: &str, state: SourceState) {
        {
            let mut states = self.states();
            let mut kept = state.clone();
            if let Some(before) = states.get(source) {
                kept.last_update = kept.last_update.or(before.last_update);
                kept.last_contact = kept.last_contact.or(before.last_contact);
            }
            states.insert(source.to_owned(), kept);
        }
        self.out.source_state(source, state);
    }

    fn still_good(&self, source: &str, paths: &super::Paths, at: std::time::SystemTime) {
        self.out.still_good(source, paths, at);
    }
}
