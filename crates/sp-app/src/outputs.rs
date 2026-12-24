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
//! **Where they run.** `outputs.json` lies in the library's folder, which may be synced to other
//! computers, and a laptop where the slides are prepared mustn't send them to the church's desks
//! and webhooks. So an output runs only at a computer where it was added or resumed
//! (`gear::here`), and is paused at any other.
//!
//! **Who sets them up** (`commands.rs`, the remote page's `policy` and the assistant's
//! `mcp::policy`): a files output names a folder on this computer, so it is set up at the computer
//! only; OSC and webhooks at the computer or from a page signed in with the password (the admin:
//! `policy::admin_refusal`); never from a device paired, whatever its role (a program paired with
//! editing allowed is Control too), a Stream Deck's key, a room phone or an AI assistant, which
//! may list them. Pages, devices and assistants are shown each output's id, kind and state, never
//! where it sends.

mod commands;
pub(crate) mod config;
mod files;
mod osc;
mod reach;
mod run;
mod webhook;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;

use crate::control::Reply;
use crate::gear::here::{self, Running, Saver};
use crate::whole_file::What;
pub use commands::{Planned, page_targets, refuse_page_target_here_within};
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
///   it turns true, the engine sends the current `now` at once ([`Feeding`]).
pub trait Feed: Send + Sync {
    fn now(&self, now: &Value);
    fn event(&self, event: &Value);
    fn listening(&self) -> bool;
}

/// What feeds the outputs: a reader of the show-state engine ([`crate::showstate::Listener`], a
/// subscriber while it lives, so the app publishes the state) on a thread of its own, handing the
/// outputs' [`Feed`] each `now` the app publishes and each event it says. The app runs one only
/// while an output runs (`App::sync_outputs_feed`).
pub struct Feeding {
    stop: Arc<AtomicBool>,
    engine: Arc<crate::showstate::Engine>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Feeding {
    /// Feeds `feed` from `listener` on a thread of its own. The listener is made on the caller's
    /// thread, so it counts as a subscriber before the caller publishes the state as it is now
    /// (which its first look then takes). `None` when no thread could be started.
    pub fn start(
        engine: &Arc<crate::showstate::Engine>,
        listener: crate::showstate::Listener,
        feed: Arc<dyn Feed>,
    ) -> Option<Feeding> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("outputs feed".to_owned())
            .spawn(move || feed_from(listener, &*feed, &stopping));
        match thread {
            Ok(thread) => Some(Feeding { stop, engine: engine.clone(), thread: Some(thread) }),
            Err(e) => {
                crate::applog::problem("outputs", &format!("the outputs' feed couldn't start: {e}"));
                None
            }
        }
    }

    /// Stops it and waits for its thread to end (at quit).
    pub fn stop_and_wait(mut self) {
        self.signal();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn signal(&self) {
        self.stop.store(true, Ordering::Release);
        // Its thread waits on the engine: woken, it sees the stop and lets its subscription go.
        self.engine.wake_listeners();
    }
}

impl Drop for Feeding {
    /// Stops it without waiting: its thread ends at once, its subscription with it.
    fn drop(&mut self) {
        self.signal();
    }
}

/// The feed's thread: each `now` and each event the listener hears goes to the outputs, until
/// stopped.
fn feed_from(mut listener: crate::showstate::Listener, feed: &dyn Feed, stop: &AtomicBool) {
    let mut told_missed = false;
    let mut heard = listener.take();
    while !stop.load(Ordering::Acquire) {
        if !heard.is_empty() {
            for (name, json) in &heard.parts {
                if name == "now"
                    && let Ok(now) = serde_json::from_str::<Value>(json)
                {
                    feed.now(&now);
                }
            }
            for json in &heard.events {
                if let Ok(event) = serde_json::from_str::<Value>(json) {
                    feed.event(&event);
                }
            }
            if heard.missed && !std::mem::replace(&mut told_missed, true) {
                crate::applog::event(
                    "outputs",
                    "events came faster than the outputs' feed took them: some were left out",
                );
            }
        }
        heard = listener.wait(std::time::Duration::from_secs(5));
    }
}

/// Who asked for a command: the person at the computer (or a script), a page signed in with the
/// password (the admin), a device paired or a Stream Deck's key (which only list, whatever role
/// the policy let them by in), or an AI assistant (which only lists too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Computer,
    Page,
    Device,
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
        let mut inboxes = hub.inboxes();
        inboxes.retain(|inbox| !Arc::ptr_eq(inbox, &self.inbox));
        // The last one gone, nothing is fed until one starts again: the `now` kept would be
        // old by then, and the first an output started later sent.
        if inboxes.is_empty() {
            drop(inboxes);
            *hub.latest.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }
}

/// The outputs set up, and their threads.
pub struct Outputs {
    configs: Vec<OutputConfig>,
    runners: Vec<Runner>,
    hub: Arc<Hub>,
    saver: Saver,
    /// The settings file, if it was there and couldn't be read: for the notices, once.
    pub unread: Option<crate::whole_file::Unread>,
    /// Outputs are set up with this library, and none was ever switched on or off at this
    /// computer: for the notices, once.
    pub elsewhere: bool,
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
    /// Starts the outputs saved in the data folder `folder` that run at this computer; what their
    /// threads have to tell the app's thread wakes it through `wake`.
    pub fn start(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Outputs {
        Outputs::start_at(folder, wake, crate::mcp::this_computer())
    }

    /// [`Outputs::start`], at the computer named.
    fn start_at(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static, computer: Option<String>) -> Outputs {
        let mut loaded = config::load(&folder);
        let settings = config::path_in(&folder);
        let here: Option<Running> = here::load(&settings, computer.as_deref());
        let elsewhere = here.is_none() && !loaded.outputs.is_empty();
        let here = here.unwrap_or_default();
        for output in &mut loaded.outputs {
            output.paused = !here.has(&output.id);
        }
        let hub = Arc::new(Hub::new(Box::new(wake)));
        let mut outputs = Outputs {
            saver: Saver::new(settings, What::Outputs, computer, config::write_at),
            unread: loaded.unread,
            elsewhere,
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
        } else if elsewhere {
            outputs.save_running();
        }
        outputs.sync();
        outputs
    }

    /// What the engine feeds (see [`Feed`]).
    pub fn feed(&self) -> Arc<dyn Feed> {
        self.hub.clone()
    }

    /// Stops every output (at quit). Its settings may still be on their way to the disk ([`Saver`]).
    pub fn stop(&mut self) {
        self.stopped = true;
        self.sync();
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
            send(commands::Refused::no_output(&id).reply());
            return;
        };
        if self.held.iter().any(|held| held.id == id) {
            send(Reply::refused(
                crate::commands::codes::Code::Busy,
                crate::i18n::tf(
                    "outputs.test_running",
                    "{id} is being tested already; its reply comes when that test is done.",
                    &[("id", &id)],
                ),
            ));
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

    /// Carries out one `output` command: `words` are the words after `output`. A refusal carries
    /// its code (`commands::Refused`).
    pub fn command(&mut self, words: &[String], asked: Asked) -> Reply {
        commands::run(self, words, asked).unwrap_or_else(commands::Refused::reply)
    }

    /// What an `output` command that changes the outputs would change, or its refusal
    /// (`commands::plan`): nothing is sent, opened, made or kept.
    pub fn plan(&self, words: &[String], asked: Asked) -> Result<Planned, Reply> {
        commands::plan(self, words, asked).map_err(commands::Refused::reply)
    }

    /// Makes the change planned (`commands::carry_out`).
    pub fn carry_out(&mut self, planned: Planned) -> Reply {
        commands::carry_out(self, planned).unwrap_or_else(commands::Refused::reply)
    }

    /// The last save asked for, for the reply of the command that asked.
    pub fn saving(&self) -> here::Saving {
        self.saver.saving()
    }

    /// The notices the outputs' threads gave since the last look.
    pub fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.hub.told.lock().unwrap_or_else(PoisonError::into_inner).notices)
    }

    pub fn saver(&self) -> &Saver {
        &self.saver
    }

    fn save(&self) {
        self.saver.save(Some(config::to_bytes(&self.configs)), &self.running());
    }

    /// Only which run here: the settings, which other computers may share, aren't written again.
    fn save_running(&self) {
        self.saver.save(None, &self.running());
    }

    /// The outputs that run at this computer.
    fn running(&self) -> Running {
        Running { on: self.configs.iter().filter(|output| !output.paused).map(|output| output.id.clone()).collect() }
    }

    /// The outputs were changed by a command: saved, and their threads started, stopped or
    /// started again to match.
    fn changed(&mut self) {
        self.save();
        self.sync();
    }

    /// One was paused or resumed: kept for this computer, and its thread stopped or started to
    /// match.
    fn switched(&mut self) {
        self.save_running();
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
    /// `outputs`, `output list|test …` (`outputs::commands`; `output add|set|remove|pause|
    /// resume …` are carried out by plan and apply: `commands::values`). A files output is the
    /// computer's alone, and the outputs refuse it again here for a page, whatever the policy let
    /// by; an assistant only lists them.
    pub(crate) fn ctl_output(&mut self, args: &[String]) -> Result<Reply, String> {
        let words = args.get(1..).unwrap_or_default();
        if args[0].eq_ignore_ascii_case("outputs") && !words.is_empty() {
            return Err(crate::i18n::t(
                "outputs.list_usage",
                "outputs lists the outputs; output add, set and the rest change them.",
            )
            .to_owned());
        }
        let asked = self.asked_by();
        let outputs = self.outputs.as_mut().ok_or("The app isn't ready.")?;
        let reply = outputs.command(words, asked);
        self.output_test_due = outputs.take_test_due();
        // An output started or stopped: fed from now, or no longer.
        self.sync_outputs_feed();
        Ok(reply)
    }

    /// Who sent the command being carried out, as the outputs take it.
    pub(crate) fn asked_by(&self) -> Asked {
        if self.mcp_call {
            Asked::Assistant
        } else if self.remote_call && matches!(self.remote_from, Some((_, crate::remote::policy::Via::Password))) {
            Asked::Page
        } else if self.remote_call {
            Asked::Device
        } else {
            Asked::Computer
        }
    }

    /// The outputs are fed the show's state while any of them runs, and only then: the engine
    /// counts their feed as a subscriber, so the app publishes for it. When the first starts,
    /// the state is published as it is now, before the feed's first look, so the outputs begin
    /// with what is on screen (nothing may have been reading it for a while). Called after each
    /// `output` command, at quit, and each time round the event loop (for the outputs saved,
    /// which start with the app).
    pub(crate) fn sync_outputs_feed(&mut self) {
        let wanted = self.outputs.as_ref().map(Outputs::feed).filter(|feed| feed.listening());
        match (wanted, self.outputs_feeding.is_some()) {
            (Some(feed), false) => {
                let listener = self.show_state.listen(&["now"], &["*"]);
                self.tick_remote_state(true);
                self.outputs_feeding = Feeding::start(&self.show_state, listener, feed);
                crate::applog::event("outputs", "an output runs: the show's state feeds the outputs");
            }
            (None, true) => {
                self.outputs_feeding = None;
                crate::applog::event("outputs", "no output runs: the outputs are fed nothing");
            }
            _ => {}
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::showstate::{Engine, Who};
    use serde_json::json;
    use std::time::{Duration, Instant};

    /// A feed that keeps what it is handed.
    #[derive(Default)]
    struct Kept {
        nows: Mutex<Vec<Value>>,
        events: Mutex<Vec<Value>>,
    }

    impl Feed for Kept {
        fn now(&self, now: &Value) {
            self.nows.lock().unwrap().push(now.clone());
        }
        fn event(&self, event: &Value) {
            self.events.lock().unwrap().push(event.clone());
        }
        fn listening(&self) -> bool {
            true
        }
    }

    fn until(what: &str, ready: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ready() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_feed_hands_on_each_now_and_event_and_counts_as_a_subscriber_while_it_runs() {
        let engine = Engine::with_epoch("e".to_owned());
        engine.publish([("now", json!({"song": "Old"}).to_string())]);
        let kept = Arc::new(Kept::default());
        let listener = engine.listen(&["now"], &["*"]);
        assert_eq!(engine.subscribers(), 1, "counted from the moment it is made");
        // As the app does: the state published as it is now, before the feed's first look.
        engine.publish([("now", json!({"song": "Grace"}).to_string())]);
        let feeding = Feeding::start(&engine, listener, kept.clone()).expect("started");
        until("the now as it is", || kept.nows.lock().unwrap().len() == 1);
        assert_eq!(kept.nows.lock().unwrap()[0], json!({"song": "Grace"}), "never the one before");
        engine.publish([("live", "1".to_owned())]);
        engine.emit("slide.changed", json!({"slide": 2}), &Who::Computer);
        engine.publish([("now", json!({"song": "Grace", "slide": 2}).to_string())]);
        until("the event and the next now", || {
            kept.events.lock().unwrap().len() == 1 && kept.nows.lock().unwrap().len() == 2
        });
        assert_eq!(kept.events.lock().unwrap()[0]["event"], "slide.changed");
        assert_eq!(kept.nows.lock().unwrap()[1]["slide"], 2, "only the now part, not the others");
        drop(feeding);
        until("its subscription let go at once", || engine.subscribers() == 0);
        engine.emit("slide.changed", json!({"slide": 3}), &Who::Computer);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(kept.events.lock().unwrap().len(), 1, "nothing after it stopped");
        // Stopped at quit: its thread is waited for.
        let feeding = Feeding::start(&engine, engine.listen(&["now"], &[]), kept).expect("started");
        feeding.stop_and_wait();
        assert_eq!(engine.subscribers(), 0);
    }

    /// The feed is wanted while any output runs, and only then; the `now` it kept goes with the
    /// last, so an output started later doesn't begin with an old one.
    #[test]
    fn outputs_listen_while_any_runs_and_forget_the_old_now_when_none_does() {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-feed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let mut outputs = Outputs::start(folder.clone(), || {});
        let feed = outputs.feed();
        assert!(!feed.listening(), "none set up");
        let run = |outputs: &mut Outputs, line: &str| {
            let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
            let reply = outputs.command(&words, Asked::Computer);
            assert!(reply.ok, "{line}: {}", reply.text);
        };
        let out = folder.join("out");
        run(&mut outputs, &format!("add files {}", out.display()));
        run(&mut outputs, "add osc 192.168.1.20:8000 --paused");
        assert!(feed.listening());
        feed.now(&json!({"song": "Grace"}));
        assert!(outputs.hub.latest.lock().unwrap().is_some());
        run(&mut outputs, "pause files-1");
        assert!(!feed.listening(), "both paused");
        assert!(outputs.hub.latest.lock().unwrap().is_none(), "the old now forgotten");
        run(&mut outputs, "resume osc-1");
        assert!(feed.listening());
        run(&mut outputs, "remove osc-1");
        assert!(!feed.listening());
        run(&mut outputs, "resume files-1");
        assert!(feed.listening());
        outputs.stop();
        assert!(!feed.listening(), "stopped at quit");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The library synced to another computer: its outputs send nothing there until one is
    /// resumed there, and what is switched there changes nothing at the first.
    #[test]
    fn an_output_runs_only_at_a_computer_it_was_switched_on_at() {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-per-computer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let at = |computer: Option<&str>| Outputs::start_at(folder.clone(), || {}, computer.map(str::to_owned));
        let run = |outputs: &mut Outputs, line: &str| {
            let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
            let reply = outputs.command(&words, Asked::Computer);
            assert!(reply.ok, "{line}: {}", reply.text);
        };
        // As a computer that quits: stopped, and saved.
        let stopped = |outputs: &mut Outputs| {
            outputs.stop();
            outputs.saver().wait();
        };
        let mut church = at(Some("church"));
        run(&mut church, "add osc 127.0.0.1:9 --rate 5");
        assert!(church.feed().listening());
        stopped(&mut church);
        for told in [true, false] {
            let mut office = at(Some("office"));
            assert!(!office.feed().listening(), "never switched on there");
            assert_eq!(office.elsewhere, told, "said once");
            stopped(&mut office);
        }
        let mut office = at(Some("office"));
        run(&mut office, "set osc-1 rate=9");
        assert!(!office.feed().listening(), "a change made there doesn't switch it on");
        run(&mut office, "resume osc-1");
        assert!(office.feed().listening());
        run(&mut office, "pause osc-1");
        stopped(&mut office);
        let shared = std::fs::read_to_string(config::path_in(&folder)).expect("saved");
        assert!(!shared.contains("paused"), "not for every computer: {shared}");
        let mut church = at(Some("church"));
        assert!(church.feed().listening() && !church.elsewhere, "still on at the first");
        assert_eq!(church.configs[0].rate, Some(9), "with the change");
        stopped(&mut church);
        // A computer that can't be told from others: on until it quits.
        let mut unknown = at(None);
        run(&mut unknown, "resume osc-1");
        assert!(unknown.feed().listening());
        stopped(&mut unknown);
        assert!(!at(None).feed().listening());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
