//! Outputs: SoftPresenter sending what is on screen to other programs as it changes. Three kinds:
//!
//! - **OSC** (`osc.rs`): messages over UDP to a lighting desk, a sound desk or show control, on
//!   the local network only;
//! - **files** (`files.rs`): a folder of small text files (`song.txt`, `words.txt`…) and
//!   `now.json`, for a streaming program's "text from file" and scoreboard programs;
//! - **webhooks** (`webhook.rs`): a signed JSON POST for each event, to Node-RED, Home Assistant
//!   or a church's own system: `https` anywhere, or `http` to the local network only.
//!
//! **What they are fed.** The show-state engine hands them the flat `now` set and each event,
//! as JSON, through [`Feed`]: the outputs never read the app's state themselves. Each output runs
//! on a thread of its own with a mailbox the feed only puts into (the latest `now` in place of the
//! one before, events in a bounded line), so nothing the app's thread does waits for a network, a
//! folder or a store of secrets.
//!
//! **Who sets them up** (`commands.rs`, the remote page's `policy` and the assistant's
//! `mcp::policy`): a files output names a folder on this computer, so it is set up at the computer
//! only; OSC and webhooks at the computer or from a page signed in with the password (the Control
//! role); never from a device paired only to run the show, a room phone or an AI assistant, which
//! may list them. Pages and assistants are shown each output's id, kind and state, never where it
//! sends.

mod commands;
pub(crate) mod config;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde_json::Value;

use crate::control::Reply;
use config::OutputConfig;
pub use config::{Kind, kind_of_id};

/// What the show-state engine hands the outputs, from whatever thread it publishes on. Each call
/// only puts into the outputs' mailboxes and returns.
///
/// - `now` is the whole flat set (`{"song": …, "slide": 3, "words": …, "timers": {ID: {"name",
///   "started_at", "counted_ms", "total_ms"}}, "values": {NAME: …}, …}`), after each change. The
///   outputs compare it with what they last sent and send only what changed; a timer's time is
///   worked out from it (`counted_ms`, plus the time since `started_at` while that is set, in
///   milliseconds since 1970; what is left is `total_ms` less that, when `total_ms` is set).
/// - `event` is one event, as `{"type": "event", "seq", "at", "event", "data", "by"}`.
/// - `listening` says whether any output wants them, for the engine's count of subscribers. When
///   it turns true, the engine sends the current `now` at once.
#[allow(dead_code, reason = "fed by the show-state engine's subscriber hook, wired when the engine lands")]
pub trait Feed: Send + Sync {
    fn now(&self, now: &Value);
    fn event(&self, event: &Value);
    fn listening(&self) -> bool;
}

/// Who asked for a command: the person at the computer (or a script), a remote page or a Stream
/// Deck key in a role the policy let it by in, or an AI assistant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Computer,
    Page,
    Assistant,
}

/// What the outputs' threads have to say to the app's thread: notices for the window.
#[derive(Default)]
struct Told {
    notices: Vec<String>,
}

/// What the feed, the app's thread and the outputs' threads share.
struct Hub {
    /// The last `now` the engine gave, for an output started or resumed since.
    latest: Mutex<Option<Arc<Value>>>,
    told: Mutex<Told>,
    /// Wakes the app's thread to take what was told (`App::take_outputs`).
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Hub {
    /// A notice for the window, from any thread; the log has it too.
    #[allow(dead_code, reason = "said by the outputs' threads")]
    fn say(&self, text: String) {
        crate::applog::event("outputs", &text);
        self.told.lock().unwrap_or_else(PoisonError::into_inner).notices.push(text);
        (self.wake)();
    }
}

impl Feed for Hub {
    fn now(&self, now: &Value) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(now.clone()));
    }

    fn event(&self, _event: &Value) {}

    fn listening(&self) -> bool {
        false
    }
}

/// The outputs set up, and their threads.
pub struct Outputs {
    configs: Vec<OutputConfig>,
    hub: Arc<Hub>,
    saver: Saver,
    /// Where webhooks' secrets are kept: the system's store, or a test copy's own.
    secrets: crate::secrets::Store,
    /// Stopped for the quit: nothing starts again.
    stopped: bool,
}

/// How an output is doing, as its list shows it.
pub struct State {
    /// `paused`, `waiting` (nothing sent yet), `sending`, or `trouble`.
    pub code: &'static str,
    /// The same in words, with the trouble's.
    pub words: String,
    /// The trouble's code, when there is one.
    pub trouble: Option<&'static str>,
    pub sent: u64,
    pub dropped: u64,
    /// When it last sent, in milliseconds since 1970.
    pub last_sent_at: Option<u64>,
}

impl Outputs {
    /// Starts the outputs saved in the data folder `folder` (each unless paused); what their
    /// threads have to tell the app's thread wakes it through `wake`.
    pub fn start(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Outputs {
        let loaded = config::load(&folder);
        let hub = Arc::new(Hub { latest: Mutex::new(None), told: Mutex::new(Told::default()), wake: Box::new(wake) });
        let outputs = Outputs {
            saver: Saver::new(folder),
            configs: loaded.outputs,
            hub,
            secrets: crate::secrets::Store::for_app(),
            stopped: false,
        };
        if loaded.left_out {
            outputs.save();
        }
        outputs
    }

    /// What the engine feeds (see [`Feed`]).
    #[allow(dead_code, reason = "handed to the show-state engine's subscriber hook when the engine lands")]
    pub fn feed(&self) -> Arc<dyn Feed> {
        self.hub.clone()
    }

    /// Stops every output (at quit), once its settings are saved.
    pub fn stop(&mut self) {
        self.stopped = true;
        self.saver.wait();
    }

    /// Carries out one `output` command: `words` are the words after `output`.
    pub fn command(&mut self, words: &[String], asked: Asked) -> Reply {
        commands::run(self, words, asked).unwrap_or_else(Reply::failed)
    }

    /// The notices the outputs' threads gave since the last look.
    pub fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.hub.told.lock().unwrap_or_else(PoisonError::into_inner).notices)
    }

    fn save(&self) {
        self.saver.save(config::to_bytes(&self.configs));
    }

    /// The outputs were changed by a command: saved.
    fn changed(&mut self) {
        self.save();
    }

    /// How `output` is doing.
    fn state(&self, output: &OutputConfig) -> State {
        let (code, words) = if output.paused {
            ("paused", crate::i18n::t("outputs.state.paused", "paused"))
        } else {
            ("waiting", crate::i18n::t("outputs.state.waiting", "waiting for something to send"))
        };
        State { code, words: words.to_owned(), trouble: None, sent: 0, dropped: 0, last_sent_at: None }
    }
}

impl crate::App {
    /// `outputs`, `output list|add|set|remove|pause|resume …` (`outputs::commands`). A files
    /// output is the computer's alone, and the outputs refuse it again here for a page, whatever
    /// the policy let by; an assistant only lists them.
    pub(crate) fn ctl_output(&mut self, args: &[String]) -> Result<Reply, String> {
        let words = args.get(1..).unwrap_or_default();
        if args[0].eq_ignore_ascii_case("outputs") && !words.is_empty() {
            return Err(crate::i18n::t(
                "outputs.list_usage",
                "outputs lists the outputs; output add, set and the rest change them.",
            )
            .to_owned());
        }
        let asked = if self.mcp_call {
            Asked::Assistant
        } else if self.remote_call {
            Asked::Page
        } else {
            Asked::Computer
        };
        let outputs = self.outputs.as_mut().ok_or("The app isn't ready.")?;
        Ok(outputs.command(words, asked))
    }

    /// Takes in what the outputs' threads said: each notice goes in the window's list.
    pub(crate) fn take_outputs(&mut self) {
        let Some(outputs) = self.outputs.as_mut() else { return };
        let notices = outputs.take_notices();
        if let Some(running) = self.running.as_mut() {
            for notice in notices {
                running.home_state.notices.trouble(notice);
            }
        }
    }
}

/// Writes the settings on a thread of its own, as the sources' are: the latest asked for, after
/// the one being written.
struct Saver {
    folder: PathBuf,
    shared: Arc<(Mutex<Pending>, Condvar)>,
}

#[derive(Default)]
struct Pending {
    bytes: Option<Vec<u8>>,
    writing: bool,
}

impl Saver {
    fn new(folder: PathBuf) -> Saver {
        Saver { folder, shared: Arc::new((Mutex::new(Pending::default()), Condvar::new())) }
    }

    fn save(&self, bytes: Vec<u8>) {
        let (lock, _) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
        pending.bytes = Some(bytes);
        if pending.writing {
            return;
        }
        pending.writing = true;
        let (shared, folder) = (self.shared.clone(), self.folder.clone());
        let started = std::thread::Builder::new().name("outputs save".to_owned()).spawn(move || {
            let (lock, done) = &*shared;
            loop {
                let bytes = {
                    let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
                    match pending.bytes.take() {
                        Some(bytes) => bytes,
                        None => {
                            pending.writing = false;
                            done.notify_all();
                            return;
                        }
                    }
                };
                if let Err(e) = config::write(&folder, &bytes) {
                    crate::applog::event("outputs", &format!("{} couldn't be saved: {}", config::FILE_NAME, e.kind()));
                }
            }
        });
        if let Err(e) = started {
            pending.writing = false;
            crate::applog::event("outputs", &format!("{} couldn't be saved: {}", config::FILE_NAME, e.kind()));
        }
    }

    fn wait(&self) {
        let (lock, done) = &*self.shared;
        let mut pending = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while pending.writing {
            pending = done.wait(pending).unwrap_or_else(PoisonError::into_inner);
        }
    }
}
