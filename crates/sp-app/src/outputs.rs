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
mod files;
mod osc;
mod reach;
mod run;
mod webhook;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use serde_json::Value;

use crate::control::Reply;
use config::OutputConfig;
pub use config::{Kind, kind_of_id};
use run::{Counts, Ctx, Inbox, Status};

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
    /// The mailboxes of the outputs running.
    inboxes: Mutex<Vec<Arc<Inbox>>>,
    told: Mutex<Told>,
    /// Wakes the app's thread to take what was told (`App::take_outputs`).
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Hub {
    fn new(wake: Box<dyn Fn() + Send + Sync>) -> Hub {
        Hub { latest: Mutex::new(None), inboxes: Mutex::new(Vec::new()), told: Mutex::new(Told::default()), wake }
    }

    #[cfg(test)]
    fn for_tests() -> Arc<Hub> {
        Arc::new(Hub::new(Box::new(|| {})))
    }

    /// A notice for the window, from any thread; the log has it too.
    fn say(&self, text: String) {
        crate::applog::event("outputs", &text);
        self.told.lock().unwrap_or_else(PoisonError::into_inner).notices.push(text);
        (self.wake)();
    }

    fn inboxes(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Inbox>>> {
        self.inboxes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Feed for Hub {
    fn now(&self, now: &Value) {
        let now = Arc::new(now.clone());
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(now.clone());
        for inbox in self.inboxes().iter() {
            inbox.put_now(now.clone());
        }
    }

    fn event(&self, event: &Value) {
        let name = event.get("event").and_then(Value::as_str).unwrap_or_default();
        let inboxes = self.inboxes();
        let mut shared = None;
        for inbox in inboxes.iter().filter(|inbox| inbox.takes_event(name)) {
            inbox.put_event(shared.get_or_insert_with(|| Arc::new(event.clone())).clone());
        }
    }

    fn listening(&self) -> bool {
        !self.inboxes().is_empty()
    }
}

/// One output's thread, as the app's thread holds it.
struct Runner {
    /// The settings it was started with: changed settings start it again.
    config: OutputConfig,
    inbox: Arc<Inbox>,
    status: Arc<Status>,
}

impl Runner {
    /// Starts `config`'s thread, with the latest `now` in its mailbox; `None` for a kind that
    /// doesn't send yet.
    fn start(config: &OutputConfig, hub: &Arc<Hub>, secrets: &crate::secrets::Store) -> Option<Runner> {
        let run: fn(Ctx) = match config.kind {
            Kind::Osc => osc::run,
            Kind::Files => files::run,
            Kind::Webhook => webhook::run,
        };
        let inbox = Arc::new(Inbox::new(config));
        if let Some(now) = hub.latest.lock().unwrap_or_else(PoisonError::into_inner).clone() {
            inbox.put_now(now);
        }
        let status = Arc::new(Status::default());
        let ctx = Ctx {
            config: config.clone(),
            inbox: inbox.clone(),
            status: status.clone(),
            hub: hub.clone(),
            secrets: secrets.clone(),
        };
        let started = std::thread::Builder::new().name(format!("output {}", config.id)).spawn(move || run(ctx));
        if let Err(e) = started {
            hub.say(crate::i18n::tf(
                "outputs.no_thread",
                "The output {id} couldn't start: {why}.",
                &[("id", &config.id), ("why", &e.to_string())],
            ));
            return None;
        }
        hub.inboxes().push(inbox.clone());
        Some(Runner { config: config.clone(), inbox, status })
    }

    fn stop(&self, hub: &Hub) {
        self.inbox.stop();
        hub.inboxes().retain(|inbox| !Arc::ptr_eq(inbox, &self.inbox));
    }
}

/// The outputs set up, and their threads.
pub struct Outputs {
    configs: Vec<OutputConfig>,
    runners: Vec<Runner>,
    hub: Arc<Hub>,
    saver: Saver,
    /// Where webhooks' secrets are kept: the system's store, or a test copy's own.
    secrets: crate::secrets::Store,
    /// Stopped for the quit: nothing starts again.
    stopped: bool,
    /// Set by `output test ID` (the id, and who asked), for the app to hold its reply.
    test_due: Option<(String, Asked)>,
    /// The tests running, at most one for each output.
    held: Vec<HeldTest>,
    tests_made: u64,
    test_replies: (Sender<TestReply>, Receiver<TestReply>),
}

/// A test's number, and its reply.
type TestReply = (u64, Reply);

/// A test running: its number, the output's id, and what sends its reply on the app's thread.
struct HeldTest {
    number: u64,
    id: String,
    send: Box<dyn FnOnce(Reply)>,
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
        let hub = Arc::new(Hub::new(Box::new(wake)));
        let mut outputs = Outputs {
            saver: Saver::new(folder),
            configs: loaded.outputs,
            runners: Vec::new(),
            hub,
            secrets: crate::secrets::Store::for_app(),
            stopped: false,
            test_due: None,
            held: Vec::new(),
            tests_made: 0,
            test_replies: std::sync::mpsc::channel(),
        };
        if loaded.left_out {
            outputs.save();
        }
        outputs.sync();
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
        self.sync();
        self.saver.wait();
        for held in std::mem::take(&mut self.held) {
            (held.send)(Reply::failed(crate::i18n::t(
                "outputs.test_quit",
                "The test was stopped: SoftPresenter is quitting.",
            )));
        }
    }

    /// The test `output test` asked for, if the last command was one.
    pub fn take_test_due(&mut self) -> Option<(String, Asked)> {
        self.test_due.take()
    }

    /// `output test ID` on a thread of its own: `send` gets its reply on the app's thread once it
    /// is done (`take_test_replies`). A running files output also writes all its files again.
    pub fn hold_test(&mut self, (id, asked): (String, Asked), send: impl FnOnce(Reply) + 'static) {
        let Some(config) = self.configs.iter().find(|config| config.id == id).cloned() else {
            send(Reply::failed(crate::i18n::tf(
                "outputs.not_found",
                "There's no output {id}. See: sp output list",
                &[("id", &id)],
            )));
            return;
        };
        if self.held.iter().any(|held| held.id == id) {
            send(Reply::failed(crate::i18n::tf(
                "outputs.test_running",
                "{id} is being tested already; its reply comes when that test is done.",
                &[("id", &id)],
            )));
            return;
        }
        if let Some(runner) = self.runners.iter().find(|runner| runner.config.id == id) {
            runner.inbox.again();
        }
        self.tests_made += 1;
        let number = self.tests_made;
        self.held.push(HeldTest { number, id: id.clone(), send: Box::new(send) });
        let (replies, hub, secrets) = (self.test_replies.0.clone(), self.hub.clone(), self.secrets.clone());
        let by = if asked == Asked::Computer { "computer" } else { "page" };
        let started = std::thread::Builder::new().name(format!("output test {id}")).spawn(move || {
            let reply = test(&config, &secrets, by);
            crate::applog::event(
                "outputs",
                &format!("{}: tested, {}", config.id, if reply.ok { "ok" } else { "not ok" }),
            );
            let _ = replies.send((number, reply));
            (hub.wake)();
        });
        if started.is_err() {
            let _ = self.test_replies.0.send((number, Reply::failed("The test couldn't be started.")));
            (self.hub.wake)();
        }
    }

    /// Sends the replies of the tests that finished.
    pub fn take_test_replies(&mut self) {
        while let Ok((number, reply)) = self.test_replies.1.try_recv() {
            if let Some(at) = self.held.iter().position(|held| held.number == number) {
                (self.held.remove(at).send)(reply);
            }
        }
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

    /// The outputs were changed by a command: saved, and their threads started, stopped or
    /// started again to match.
    fn changed(&mut self) {
        self.save();
        self.sync();
    }

    /// Stops `id`'s thread, for [`sync`](Self::sync) to start it again: for what changed outside
    /// its settings (a webhook's new secret).
    fn restart(&mut self, id: &str) {
        let hub = &self.hub;
        self.runners.retain(|runner| {
            let keep = runner.config.id != id;
            if !keep {
                runner.stop(hub);
            }
            keep
        });
    }

    /// Each output not paused has a thread started with its settings as they are now, and nothing
    /// else has one (none at all once stopped).
    fn sync(&mut self) {
        let (configs, hub, stopped) = (&self.configs, &self.hub, self.stopped);
        self.runners.retain(|runner| {
            let keep = !stopped && configs.iter().any(|config| *config == runner.config && !config.paused);
            if !keep {
                runner.stop(hub);
            }
            keep
        });
        if stopped {
            return;
        }
        for config in self.configs.iter().filter(|config| !config.paused) {
            if !self.runners.iter().any(|runner| runner.config.id == config.id)
                && let Some(runner) = Runner::start(config, &self.hub, &self.secrets)
            {
                self.runners.push(runner);
            }
        }
    }

    /// How `output` is doing.
    fn state(&self, output: &OutputConfig) -> State {
        use crate::i18n::t;
        let counts = self
            .runners
            .iter()
            .find(|runner| runner.config.id == output.id)
            .map(|runner| runner.status.counts())
            .unwrap_or_default();
        let Counts { trouble, sent, dropped, last_sent_at } = counts;
        let (code, words) = if output.paused {
            ("paused", t("outputs.state.paused", "paused").to_owned())
        } else if let Some(trouble) = trouble {
            ("trouble", crate::i18n::tf("outputs.state.trouble", "can't send: {why}", &[("why", &trouble.words())]))
        } else if sent > 0 {
            ("sending", t("outputs.state.sending", "sending").to_owned())
        } else {
            ("waiting", t("outputs.state.waiting", "waiting for something to send").to_owned())
        };
        State { code, words, trouble: trouble.map(run::Trouble::code), sent, dropped, last_sent_at }
    }
}

/// One test of `config`, as its reply.
fn test(config: &OutputConfig, secrets: &crate::secrets::Store, by: &str) -> Reply {
    let id = config.id.as_str();
    let result = match config.kind {
        Kind::Osc => osc::test(config),
        Kind::Files => files::test(std::path::Path::new(&config.target)).map(|()| {
            crate::i18n::tf(
                "outputs.test.files_done",
                "{id} can write in its folder; if it is running, its files are written again now.",
                &[("id", id)],
            )
        }),
        Kind::Webhook => webhook::test(config, secrets, by),
    };
    match result {
        Ok(text) => Reply::with(text, serde_json::json!({"id": id, "ok": true})),
        Err(trouble) => Reply {
            data: serde_json::json!({"id": id, "ok": false, "trouble": trouble.code()}),
            ..Reply::failed(crate::i18n::tf(
                "outputs.test.failed",
                "The test of {id} didn't go through: {why}.",
                &[("id", id), ("why", &trouble.words())],
            ))
        },
    }
}

impl Drop for Outputs {
    /// The threads end with the outputs (a test's, say); at quit, [`Outputs::stop`] has stopped
    /// them already.
    fn drop(&mut self) {
        for runner in &self.runners {
            runner.inbox.stop();
        }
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
        let reply = outputs.command(words, asked);
        self.output_test_due = outputs.take_test_due();
        Ok(reply)
    }

    /// Takes in what the outputs' threads said: each notice goes in the window's list.
    pub(crate) fn take_outputs(&mut self) {
        let Some(outputs) = self.outputs.as_mut() else { return };
        outputs.take_test_replies();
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
