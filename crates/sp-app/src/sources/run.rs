//! What every source's thread shares: the gate that stops it (and keeps a stopped source from
//! setting anything after), the clock it waits on (one a test can stand in for), the backoff
//! after trouble, the limits, and its context, which sends values and states to the sink.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::config::{Kind, SourceConfig};
use super::mapping::Picked;
use super::net;
use super::{Paths, Phase, SourceState, Trouble, ValueSink};
use crate::pictures::remote::LocalCheck;

/// The sizes and times every source keeps to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connecting, and a whole fetch or the answer's headers.
    pub timeout: Duration,
    /// The biggest document a fetch or a file may be.
    pub document: usize,
    /// The biggest event (SSE) or message (WebSocket).
    pub message: usize,
    /// Nothing heard on a stream for this long: it is opened again.
    pub idle: Duration,
    /// A WebSocket quiet for this long is pinged.
    pub ping: Duration,
    /// How often a stream looks whether it was stopped, and says that its values still hold; and
    /// how often a file is looked at.
    pub poll: Duration,
    /// A stream that lasted this long, or brought something, starts its backoff afresh.
    pub settled: Duration,
    /// What is this computer or its network, which an address outside never reaches
    /// ([`net::LOCAL`]; tests give their own).
    pub local: LocalCheck,
}

impl Limits {
    pub const USUAL: Limits = Limits {
        timeout: Duration::from_secs(10),
        document: 1024 * 1024,
        message: 256 * 1024,
        idle: Duration::from_secs(45),
        ping: Duration::from_secs(20),
        poll: Duration::from_millis(500),
        settled: Duration::from_secs(10),
        local: net::LOCAL,
    };
}

/// How often a source at most says that its values still hold. A value goes stale
/// after whole seconds, so more often would tell nothing.
const SAY_GOOD_EVERY: Duration = Duration::from_millis(900);

/// Stops a source's thread, and keeps it from setting anything once stopped: what it sends goes
/// through [`Gate::emit`], which holds the gate, so once [`Gate::stop`] returns nothing more is
/// sent.
#[derive(Default)]
pub struct Gate {
    stopped: Mutex<bool>,
    wake: Condvar,
}

impl Gate {
    pub fn running(&self) -> bool {
        !*self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.wake.notify_all();
    }

    /// Waits `time`, or until stopped. True when still running.
    pub fn wait(&self, time: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (stopped, _) = self
            .wake
            .wait_timeout_while(stopped, time, |stopped| !*stopped)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !*stopped
    }

    /// Runs `send` only while running, holding the gate meanwhile.
    pub fn emit(&self, send: impl FnOnce()) {
        let stopped = self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !*stopped {
            send();
        }
    }
}

/// The time, and waiting: the real clock, or a test's.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn wall(&self) -> SystemTime;
    /// Waits `time` or until `gate` stops. True when still running.
    fn wait(&self, time: Duration, gate: &Gate) -> bool;
}

pub struct RealClock;

impl Clock for RealClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
    fn wait(&self, time: Duration, gate: &Gate) -> bool {
        gate.wait(time)
    }
}

/// The wait after trouble: 1 s, then twice as long each time, up to 60 s; afresh after success.
pub struct Backoff {
    next: Duration,
}

impl Backoff {
    pub const FIRST: Duration = Duration::from_secs(1);
    pub const LONGEST: Duration = Duration::from_secs(60);

    pub fn new() -> Backoff {
        Backoff { next: Backoff::FIRST }
    }

    /// The wait after one more failure.
    pub fn failed(&mut self) -> Duration {
        let wait = self.next;
        self.next = (self.next * 2).min(Backoff::LONGEST);
        wait
    }

    pub fn reset(&mut self) {
        self.next = Backoff::FIRST;
    }
}

/// Why the values a source sent before still hold: every reason there is ([`Ctx::vouch`]). A
/// stream only opened is none: a server may take each connection and close it at once, its own
/// source gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// A document came, a new one or the same as the last.
    Document,
    /// A stream said something it could use: an event, a message.
    Message,
    /// Heard from it without values: a stream's comment, a ping answered.
    Heard,
    /// A stream open and quiet, and heard since it opened.
    Quiet,
}

/// A source's thread's own: its settings, where it sends, and what it last sent.
pub struct Ctx {
    pub config: SourceConfig,
    pub sink: Arc<dyn ValueSink>,
    pub gate: Arc<Gate>,
    pub clock: Arc<dyn Clock>,
    pub limits: Limits,
    state: SourceState,
    sent_state: Option<SourceState>,
    last_batch: Option<Vec<(String, serde_json::Value)>>,
    /// Where the values that still hold went: the last document's, or for a stream, whose events
    /// may each set a part, every one's.
    holding: Paths,
    /// How many fields the last document didn't have.
    missing: usize,
    /// When they were last said to hold.
    said_good: Option<Instant>,
    /// Whether anything was heard on the stream open now: one only opened says nothing of the
    /// values sent before it.
    spoke: bool,
}

impl Ctx {
    pub fn new(
        config: SourceConfig,
        sink: Arc<dyn ValueSink>,
        gate: Arc<Gate>,
        clock: Arc<dyn Clock>,
        limits: Limits,
    ) -> Ctx {
        Ctx {
            config,
            sink,
            gate,
            clock,
            limits,
            state: SourceState::new(Phase::Connecting),
            sent_state: None,
            last_batch: None,
            holding: Paths::default(),
            missing: 0,
            said_good: None,
            spoke: false,
        }
    }

    pub fn running(&self) -> bool {
        self.gate.running()
    }

    /// Waits `time`, or until stopped. True when still running.
    pub fn wait(&self, time: Duration) -> bool {
        self.clock.wait(time, &self.gate)
    }

    /// Values picked: sent unless they are the same as the last sent.
    fn values(&mut self, batch: Vec<(String, serde_json::Value)>) {
        let now = self.clock.wall();
        self.state.last_contact = Some(now);
        let stream = matches!(self.config.kind, Kind::Sse | Kind::Websocket);
        let new = |path: &String| !stream || !self.holding.contains(path);
        let paths: Vec<String> = batch.iter().map(|(path, _)| path.clone()).filter(new).collect();
        if !stream {
            self.holding = Arc::new(paths);
        } else if !paths.is_empty() {
            Arc::make_mut(&mut self.holding).extend(paths);
        }
        if batch.is_empty() || self.last_batch.as_ref() == Some(&batch) {
            return;
        }
        self.state.last_update = Some(now);
        self.last_batch = Some(batch.clone());
        let (sink, name) = (&self.sink, self.config.name.as_str());
        self.gate.emit(|| sink.set_many(name, batch));
    }

    /// Heard from it without new values: a stream's comment, a ping answered.
    pub fn heard(&mut self) {
        self.state.last_contact = Some(self.clock.wall());
        self.vouch(Why::Heard);
    }

    /// A stream opened. Nothing is said of the values sent before.
    pub fn opened(&mut self) {
        self.state.last_contact = Some(self.clock.wall());
        self.spoke = false;
        self.live(None);
    }

    /// A stream open and quiet, not yet for so long that it is opened again ([`Limits::idle`]).
    pub fn quiet(&mut self) {
        self.vouch(Why::Quiet);
    }

    /// Whether it sent any values since it started.
    pub fn has_sent(&self) -> bool {
        !self.holding.is_empty()
    }

    /// Says that the values it sent still hold, so that they don't go stale for not changing. The
    /// one place that does, and only while all is well with the source: a document it couldn't
    /// read, or a wait to try again, says nothing of them.
    fn vouch(&mut self, why: Why) {
        match why {
            // A server sends when something changes: a quiet stream is as good as what was last
            // heard on this very connection.
            Why::Quiet if !self.spoke => return,
            Why::Quiet => {}
            Why::Document | Why::Message | Why::Heard => self.spoke = true,
        }
        let well = self.state.phase == Phase::Live && matches!(self.state.error, None | Some(Trouble::Missing(_)));
        let now = self.clock.now();
        let said = self.said_good.is_some_and(|at| now.duration_since(at) < SAY_GOOD_EVERY);
        if !well || said || self.holding.is_empty() {
            return;
        }
        self.said_good = Some(now);
        let (sink, name, at) = (&self.sink, self.config.name.as_str(), self.clock.wall());
        self.gate.emit(|| sink.still_good(name, &self.holding, at));
    }

    /// A whole document, mapped: its values, and trouble if fields weren't in it.
    pub fn document(&mut self, picked: Picked) {
        self.missing = picked.missing.len();
        self.values(picked.batch);
        self.answers();
    }

    /// The same document as the last read: any fields missing still are.
    pub fn same_document(&mut self) {
        self.state.last_contact = Some(self.clock.wall());
        self.answers();
    }

    fn answers(&mut self) {
        self.live((self.missing > 0).then_some(Trouble::Missing(self.missing)));
        self.vouch(Why::Document);
    }

    /// A stream's event or message, mapped. Each may carry a part, so a field missing is no
    /// trouble there.
    pub fn message(&mut self, picked: Picked) {
        self.values(picked.batch);
        self.live(None);
        self.vouch(Why::Message);
    }

    /// The connection is fine, but what came on it couldn't be read.
    pub fn unreadable(&mut self, trouble: Trouble) {
        self.live(Some(trouble));
    }

    pub fn connecting(&mut self) {
        self.state.phase = Phase::Connecting;
        self.send_state();
    }

    /// Answering, with `trouble` if what it sent last couldn't be used (its values are kept).
    fn live(&mut self, trouble: Option<Trouble>) {
        self.state.phase = Phase::Live;
        self.state.error = trouble;
        if matches!(trouble, None | Some(Trouble::Missing(_))) {
            self.state.failures = 0;
        }
        self.send_state();
    }

    /// Trouble: it waits `retry_in` before trying again.
    pub fn trouble(&mut self, trouble: Trouble, retry_in: Duration) {
        self.state.phase = Phase::Backoff { retry_in };
        self.state.error = Some(trouble);
        self.state.failures = self.state.failures.saturating_add(1);
        self.send_state();
    }

    /// Sends the state when what it is doing, or its trouble, changed (not for its times alone:
    /// the sink sees values arrive).
    fn send_state(&mut self) {
        let same = self
            .sent_state
            .as_ref()
            .is_some_and(|sent| sent.phase == self.state.phase && sent.error == self.state.error);
        if same {
            return;
        }
        let state = self.state.clone();
        self.sent_state = Some(state.clone());
        let (sink, name) = (&self.sink, self.config.name.as_str());
        if !matches!(self.state.phase, Phase::Live | Phase::Paused) || self.state.error.is_some() {
            crate::applog::event(
                "sources",
                &format!(
                    "{name}: {:?}{}",
                    state.phase,
                    state.error.map(|error| format!(", {}", error.code())).unwrap_or_default()
                ),
            );
        }
        self.gate.emit(|| sink.source_state(name, state));
    }
}

/// Starts `config`'s thread. Its gate stops it.
pub fn spawn(
    config: SourceConfig,
    sink: Arc<dyn ValueSink>,
    clock: Arc<dyn Clock>,
    limits: Limits,
) -> std::io::Result<Arc<Gate>> {
    let gate = Arc::new(Gate::default());
    let ctx = Ctx::new(config, sink, gate.clone(), clock, limits);
    std::thread::Builder::new().name(format!("source {}", ctx.config.name)).spawn(move || match ctx.config.kind {
        Kind::Fetch => super::fetch::run(ctx),
        Kind::Sse => super::sse::run(ctx),
        Kind::Websocket => super::ws::run(ctx),
        Kind::File => super::file::run(ctx),
    })?;
    Ok(gate)
}

/// What one try of a source gives: for `source test`.
#[derive(Debug, Default)]
pub struct Tried {
    pub batch: Vec<(String, serde_json::Value)>,
    pub missing: Vec<String>,
    /// The stream event it came in, for a stream.
    pub event: Option<String>,
}

/// Fetches, or waits for the first event or message, once: nothing is changed.
pub fn try_once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    match config.kind {
        Kind::Fetch => super::fetch::once(config, limits),
        Kind::Sse => super::sse::once(config, limits),
        Kind::Websocket => super::ws::once(config, limits),
        Kind::File => super::file::once(config, limits),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backoff_doubles_from_one_second_to_a_minute_and_starts_again_after_success() {
        let mut backoff = Backoff::new();
        let waits: Vec<u64> = (0..9).map(|_| backoff.failed().as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        backoff.reset();
        assert_eq!(backoff.failed(), Duration::from_secs(1));
    }

    #[test]
    fn a_stopped_gate_sends_nothing_and_wakes_a_wait() {
        let gate = Arc::new(Gate::default());
        let waiting = {
            let gate = gate.clone();
            std::thread::spawn(move || gate.wait(Duration::from_secs(60)))
        };
        gate.stop();
        assert!(!waiting.join().expect("woke"), "a stopped wait says so");
        let mut sent = false;
        gate.emit(|| sent = true);
        assert!(!sent);
    }
}
