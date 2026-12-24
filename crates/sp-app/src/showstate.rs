//! The show's state for everything that reads it from outside the window: remote pages over the
//! WebSocket, and, as they come, programs over plain HTTP and Server-Sent Events, and the outputs
//! that send it on (OSC, files, webhooks). One engine, many readers.
//!
//! **Parts.** The app's main thread publishes the state into the engine as named parts (what is
//! on screen, the playlists, the timers, the live values…), each a piece of JSON, kept in the
//! [`hub::Hub`] with a version that goes up by one whenever any part changes. The versions count
//! from 1 under an `epoch` (a random word) made once for each run of the app: a reader that comes
//! back with a version of this epoch is sent exactly the parts that changed since; one from
//! another run is sent everything again.
//!
//! **Events.** What happens, as it happens (a slide going on screen, a timer reaching zero, a
//! command carried out), is said once as an event where the app does it ([`emit`]), never guessed
//! afterwards from what the parts look like. Each event is one JSON object:
//!
//! ```text
//! {"type":"event","seq":12,"at":1766140800000,"event":"slide.changed","data":{…},"by":{"kind":"page","device":"…"}}
//! ```
//!
//! `seq` counts from 1 in the epoch; `at` is milliseconds since 1970, from the same clock as the
//! parts' `now`; `by` says who did it ([`Who`]). The last [`KEPT_EVENTS`] are kept, so a reader
//! that comes back saying the last `seq` it had is sent those it missed, or told it missed some.
//! Events are kept whether anything reads them or not: emitting one costs a lock and a push.
//!
//! **Publishing runs only while something reads.** Every reader holds a [`Subscription`] while it
//! is there (a page connected, an output switched on); while none is held, the app publishes no
//! parts and the engine costs nothing. A reader says which parts it reads
//! ([`Subscription::read_only`]): those that grow with the library are made only while something
//! reads them ([`Engine::reads`]). A reader that asks once (a page saying hello) asks the
//! app for a fresh publish first. The pace is the app's `remote::state::Cadence`: a change at most
//! every 50 ms, the seldom-changing parts each second, a command's change at once.
//!
//! # For an output
//!
//! An output runs on a thread of its own and takes the state with a [`Listener`]:
//!
//! ```ignore
//! let engine = showstate::for_run();
//! let mut listener = engine.listen(&["now"], &["slide.*", "timer.*"]); // a subscriber while it lives
//! loop {
//!     let heard = listener.wait(Duration::from_secs(1));
//!     for (name, json) in &heard.parts { /* a part as published, e.g. "now" */ }
//!     for json in &heard.events { /* each event, in order, as above */ }
//!     if heard.missed { /* more than KEPT_EVENTS came since the last look: some were let go */ }
//! }
//! ```
//!
//! [`Listener::wait`] blocks the output's own thread until something new is published or emitted
//! (or the time runs out), then gives what changed since the listener last looked: never a queue
//! that grows, only a cursor into what the engine keeps. Nothing an output does can hold up the
//! main thread. The JSON is exactly what pages are sent: the `now` part's keys are listed in
//! `remote::state`, the events' names in `docs/remote-api.md`.

mod edges;
pub mod hub;

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use hub::{Expect, Expectation, Hub};
use serde_json::{Value, json};
use sp_model::Uuid;
use tokio::sync::watch;

/// The version of the contract every reader is told (`"api": 1`). Within a version, parts,
/// fields and events are only added.
pub const API: u32 = 1;

/// How many events are kept for readers coming back.
pub const KEPT_EVENTS: usize = 1024;

/// Who reads the state now.
#[derive(Default)]
struct Readers {
    /// Each by its number, with the parts it reads (`None`: all of them).
    there: Vec<(u64, Option<Vec<String>>)>,
    /// The app has published since there began to be readers ([`Engine::kept_current`]).
    published: bool,
    /// The seldom-changing parts gone through for a publish since something began to read them:
    /// what is published of one of these is no older than its next time ([`Engine::kept_up`]).
    kept_up: HashSet<&'static str>,
}

impl Readers {
    fn read(&self, part: &str) -> bool {
        self.there.iter().any(|(_, parts)| parts.as_ref().is_none_or(|parts| parts.iter().any(|name| name == part)))
    }

    /// After a reader has gone or reads other parts: those nothing reads now aren't kept up, and with
    /// no reader left nothing is.
    fn changed(&mut self) {
        self.published &= !self.there.is_empty();
        let unread: Vec<&'static str> = self.kept_up.iter().copied().filter(|part| !self.read(part)).collect();
        for part in unread {
            self.kept_up.remove(part);
        }
    }
}

/// The show's state as published, the events as said, and who reads them.
pub struct Engine {
    hub: Mutex<Hub>,
    /// The hub's version after each publish, for readers on the server's runtime.
    versions: watch::Sender<u64>,
    events: Mutex<Events>,
    /// The last event's `seq`, for readers on the server's runtime.
    seqs: watch::Sender<u64>,
    /// A count that goes up with every publish and event, for outputs waiting on a thread of
    /// their own.
    stirred: Mutex<u64>,
    stir: Condvar,
    /// The readers there are now, of every kind.
    readers: Mutex<Readers>,
    next_reader: AtomicU64,
}

#[derive(Default)]
struct Events {
    kept: VecDeque<Event>,
    last: u64,
}

/// One event as kept: its `seq`, its name and the whole of it as readers are sent it.
#[derive(Clone, Debug)]
pub struct Event {
    pub seq: u64,
    pub name: Arc<str>,
    pub json: Arc<str>,
}

static RUN: OnceLock<Arc<Engine>> = OnceLock::new();

/// The engine of this run of the app, made the first time it is asked for.
pub fn for_run() -> Arc<Engine> {
    RUN.get_or_init(Engine::new).clone()
}

/// Says an event, as whoever is acting now ([`act_as`]) did it. Nothing happens before the run's
/// engine is made (in the unit tests, which make their own).
pub fn emit(event: &str, data: Value) {
    if let Some(engine) = RUN.get() {
        engine.emit(event, data, &acting());
    }
}

/// Says an event done by `by` (the clock, say), whoever is acting now.
pub fn emit_by(event: &str, data: Value, by: &Who) {
    if let Some(engine) = RUN.get() {
        engine.emit(event, data, by);
    }
}

/// A message or a prop (`kind`) put on the screens or taken off, by whoever is acting.
pub fn overlay(kind: &str, shown: bool, id: Uuid, name: &str) {
    overlay_by(kind, shown, id, name, &acting());
}

/// The same, done by `by` (the clock, for one that leaves by itself).
pub fn overlay_by(kind: &str, shown: bool, id: Uuid, name: &str, by: &Who) {
    let event = format!("{kind}.{}", if shown { "shown" } else { "hidden" });
    emit_by(&event, json!({"id": id.to_string(), "name": name}), by);
}

/// A command that may change something (from `sp`, a page, an assistant) carried out: its first
/// word, whether it was done, and its reply's code (`commands::codes`; null when done).
pub fn command_done(args: &[String], ok: bool, code: Option<&str>) {
    let word = args.first().map(|word| word.to_lowercase());
    emit("command.done", json!({"args_word": word, "ok": ok, "code": code}));
}

/// The stage screens' message put up (its words) or taken off (`None`).
pub fn stage_message(words: Option<&str>) {
    emit("stage.message", json!({"shown": words.is_some(), "text": words}));
}

impl Engine {
    /// An engine under a new epoch (the run's own is [`for_run`]).
    pub fn new() -> Arc<Engine> {
        // The epoch only has to differ from the last run's: the clock does if the system's
        // random source doesn't answer.
        let epoch =
            crate::remote::auth::random_word(9).unwrap_or_else(|_| format!("t{}", crate::remote::server::now_ms()));
        Engine::with_epoch(epoch)
    }

    pub fn with_epoch(epoch: String) -> Arc<Engine> {
        Arc::new(Engine {
            hub: Mutex::new(Hub::new(epoch)),
            versions: watch::channel(0).0,
            events: Mutex::new(Events::default()),
            seqs: watch::channel(0).0,
            stirred: Mutex::new(0),
            stir: Condvar::new(),
            readers: Mutex::default(),
            next_reader: AtomicU64::new(0),
        })
    }

    /// The parts as published now (held only as long as the guard lives: never across an await).
    pub fn hub(&self) -> MutexGuard<'_, Hub> {
        self.hub.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes the parts as they are now (from the app's main thread). Readers are told when any
    /// changed. The new version, when any did.
    pub fn publish<'a>(&self, parts: impl IntoIterator<Item = (&'a str, String)>) -> Option<u64> {
        let version = {
            let mut hub = self.hub();
            if !hub.publish(parts) {
                return None;
            }
            hub.version()
        };
        self.versions.send_replace(version);
        self.wake();
        Some(version)
    }

    /// The version of the state published last.
    pub fn version(&self) -> u64 {
        self.hub().version()
    }

    /// Checks a command's `expect` against the state published.
    pub fn check(&self, expect: &Expect) -> Expectation {
        self.hub().check(expect)
    }

    /// The hub's version after each publish, for a reader on the server's runtime.
    pub fn versions(&self) -> watch::Receiver<u64> {
        self.versions.subscribe()
    }

    /// Says an event: kept, and every reader told. The folders of this computer are taken out of
    /// its data, as they are out of the parts. Returns its `seq`.
    pub fn emit(&self, event: &str, mut data: Value, by: &Who) -> u64 {
        crate::remote::json_without_paths(&mut data);
        let at = crate::remote::server::now_ms();
        let name = serde_json::to_string(event).unwrap_or_else(|_| "\"\"".to_owned());
        let seq = {
            let mut events = self.events();
            events.last += 1;
            let seq = events.last;
            let json = format!(
                "{{\"type\":\"event\",\"seq\":{seq},\"at\":{at},\"event\":{name},\"data\":{data},\"by\":{}}}",
                by.json()
            );
            events.kept.push_back(Event { seq, name: event.into(), json: json.into() });
            while events.kept.len() > KEPT_EVENTS {
                events.kept.pop_front();
            }
            seq
        };
        self.seqs.send_replace(seq);
        self.wake();
        seq
    }

    /// The last event's `seq` (0 before the first).
    pub fn seq(&self) -> u64 {
        self.events().last
    }

    /// The events after `seq`, in order; `None` when some of them are no longer kept (or `seq`
    /// is from another epoch, after this one's last).
    pub fn events_since(&self, seq: u64) -> Option<Vec<Event>> {
        let events = self.events();
        if seq > events.last {
            return None;
        }
        let first = events.kept.front().map_or(events.last + 1, |event| event.seq);
        if seq + 1 < first {
            return None;
        }
        Some(events.kept.iter().filter(|event| event.seq > seq).cloned().collect())
    }

    /// Every event still kept, in order.
    pub fn kept_events(&self) -> Vec<Event> {
        self.events().kept.iter().cloned().collect()
    }

    /// The last event's `seq` after each event, for a reader on the server's runtime.
    pub fn seqs(&self) -> watch::Receiver<u64> {
        self.seqs.subscribe()
    }

    /// Counts a reader in for as long as the subscription lives. It reads every part, until it
    /// says which ([`Subscription::read_only`]).
    pub fn subscribe(self: &Arc<Self>) -> Subscription {
        let reader = self.next_reader.fetch_add(1, Ordering::Relaxed);
        self.readers().there.push((reader, None));
        Subscription { engine: self.clone(), reader }
    }

    /// How many readers there are now: the app publishes only while there is one.
    pub fn subscribers(&self) -> usize {
        self.readers().there.len()
    }

    /// Whether a reader there is now reads this part.
    pub fn reads(&self, part: &str) -> bool {
        self.readers().read(part)
    }

    /// The app has just published, and gone through these seldom-changing parts for it: each that
    /// something reads is kept up from now on, until nothing does; and so is all the rest, while there
    /// is any reader.
    pub fn went_through(&self, parts: &[&'static str]) {
        let mut readers = self.readers();
        readers.published = !readers.there.is_empty();
        for part in parts.iter().copied() {
            if readers.read(part) {
                readers.kept_up.insert(part);
            }
        }
    }

    /// Whether what is published is as it is now, but for the seldom-changing parts, each of which has
    /// its own answer ([`Engine::kept_up`]). That there is a reader isn't enough, as there.
    pub fn kept_current(&self) -> bool {
        self.readers().published
    }

    /// Whether what is published of a seldom-changing part is as it is now, give or take its time.
    /// That something reads it isn't enough: a reader is there before the app has published for it,
    /// and what there is may be hours old then, or nothing.
    pub fn kept_up(&self, part: &str) -> bool {
        self.readers().kept_up.contains(part)
    }

    fn readers(&self) -> MutexGuard<'_, Readers> {
        self.readers.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A reader for an output's own thread: the parts named (all of them with none) and the
    /// events matching `events` (none with none; see [`Patterns`]), from now on. It counts as a
    /// subscriber while it lives.
    pub fn listen(self: &Arc<Self>, parts: &[&str], events: &[&str]) -> Listener {
        let subscription = self.subscribe();
        let parts: Vec<String> = parts.iter().map(|name| (*name).to_owned()).collect();
        subscription.read_only((!parts.is_empty()).then_some(parts.as_slice()));
        Listener {
            subscription,
            parts,
            events: Patterns(events.iter().map(|pattern| (*pattern).to_owned()).collect()),
            epoch: String::new(),
            version: 0,
            seq: self.seq(),
            seen: 0,
        }
    }

    fn events(&self) -> MutexGuard<'_, Events> {
        self.events.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Wakes every [`Listener`] waiting, though nothing new came: for an output's reader that is
    /// to stop, so its subscription ends at once rather than when its wait runs out.
    pub fn wake_listeners(&self) {
        self.wake();
    }

    fn wake(&self) {
        let mut stirred = self.stirred.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *stirred = stirred.wrapping_add(1);
        self.stir.notify_all();
    }

    fn stirred(&self) -> u64 {
        *self.stirred.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A reader counted in: the app publishes while any is held. Dropped, it counts out.
pub struct Subscription {
    engine: Arc<Engine>,
    reader: u64,
}

impl Subscription {
    /// Says which parts it reads from now on (`None`: all of them). One that isn't kept up
    /// ([`Engine::kept_up`]) may be from long ago: the app is asked for a fresh publish before it
    /// is taken.
    pub fn read_only(&self, parts: Option<&[String]>) {
        let mut readers = self.engine.readers();
        if let Some((_, reads)) = readers.there.iter_mut().find(|(reader, _)| *reader == self.reader) {
            *reads = parts.map(<[String]>::to_vec);
        }
        readers.changed();
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut readers = self.engine.readers();
        readers.there.retain(|(reader, _)| *reader != self.reader);
        readers.changed();
    }
}

/// Who did what an event says: its `by`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Who {
    /// The operator, in the window.
    #[default]
    Computer,
    /// A remote page or a paired program (its device's id), or a Stream Deck (none).
    Page { device: Option<String> },
    /// `sp` on this computer (its control socket).
    Program,
    /// An AI assistant (`sp mcp`).
    Assistant,
    /// The app on its own, when a time came: a timer reaching zero, media ending.
    Clock,
}

impl Who {
    /// Who a history step's `by` is: a page with the device that sent the command, if known.
    pub fn of(by: &crate::By, device: Option<&str>) -> Who {
        match by {
            crate::By::Computer => Who::Computer,
            crate::By::CommandLine => Who::Program,
            crate::By::Assistant { .. } => Who::Assistant,
            crate::By::Page(_) | crate::By::RoomPhone(_) => Who::Page { device: device.map(str::to_owned) },
        }
    }

    fn json(&self) -> Value {
        match self {
            Who::Computer => json!({"kind": "computer"}),
            Who::Page { device: Some(device) } => json!({"kind": "page", "device": device}),
            Who::Page { device: None } => json!({"kind": "page"}),
            Who::Program => json!({"kind": "program"}),
            Who::Assistant => json!({"kind": "assistant"}),
            Who::Clock => json!({"kind": "clock"}),
        }
    }
}

thread_local! {
    static ACTING: RefCell<Who> = const { RefCell::new(Who::Computer) };
}

/// Who is acting on this thread now: the operator, unless a command from elsewhere is being
/// carried out ([`act_as`]).
pub fn acting() -> Who {
    ACTING.with(|acting| acting.borrow().clone())
}

/// Events said on this thread are `who`'s until the guard is dropped.
pub fn act_as(who: Who) -> Acting {
    Acting(Some(ACTING.with(|acting| acting.replace(who))))
}

/// Puts back who was acting before, when dropped.
pub struct Acting(Option<Who>);

impl Drop for Acting {
    fn drop(&mut self) {
        if let Some(before) = self.0.take() {
            ACTING.with(|acting| *acting.borrow_mut() = before);
        }
    }
}

/// The events a reader asked for: each pattern an event's whole name (`slide.changed`), a name
/// up to a dot then `*` (`slide.*`, every slide event), or `*` alone (every event). None: no
/// events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Patterns(Vec<String>);

/// At most this many patterns, each at most [`LONGEST_PATTERN`] bytes.
pub const MOST_PATTERNS: usize = 32;
pub const LONGEST_PATTERN: usize = 64;

impl Patterns {
    /// Reads the patterns asked for: `None` when one isn't a pattern or there are too many.
    pub fn read(value: &Value) -> Option<Patterns> {
        let list = value.as_array()?;
        if list.len() > MOST_PATTERNS {
            return None;
        }
        let words = list.iter().map(|word| word.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>()?;
        words.iter().all(|word| is_pattern(word)).then_some(Patterns(words))
    }

    /// The same, from a list of words separated by commas (as a URL's query gives them).
    pub fn from_words(words: &str) -> Option<Patterns> {
        let list: Vec<String> = words.split(',').filter(|word| !word.is_empty()).map(str::to_owned).collect();
        (list.len() <= MOST_PATTERNS && list.iter().all(|word| is_pattern(word))).then_some(Patterns(list))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, event: &str) -> bool {
        self.0.iter().any(|pattern| match pattern.strip_suffix('*') {
            Some("") => true,
            Some(start) => event.starts_with(start),
            None => pattern == event,
        })
    }
}

fn is_pattern(word: &str) -> bool {
    let start = word.strip_suffix(".*").unwrap_or(word);
    !word.is_empty()
        && word.len() <= LONGEST_PATTERN
        && (word == "*"
            || (!start.is_empty()
                && start.bytes().all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_')
                && !start.starts_with('.')
                && !start.ends_with('.')))
}

/// The part names a reader asked for: `None` when the list isn't one (at most 32 names, each at
/// most 32 bytes).
pub fn read_parts(value: &Value) -> Option<Vec<String>> {
    let list = value.as_array()?;
    if list.len() > 32 {
        return None;
    }
    list.iter()
        .map(|name| name.as_str().filter(|name| !name.is_empty() && name.len() <= 32).map(str::to_owned))
        .collect()
}

/// What a [`Listener`] heard since it last looked.
#[derive(Debug, Default)]
pub struct Heard {
    /// The parts asked for that changed, by name, each as published (the first look gives every
    /// one there is; a new epoch gives them all again).
    pub parts: Vec<(String, Arc<str>)>,
    /// The events asked for, in order, each as readers are sent it.
    pub events: Vec<Arc<str>>,
    /// More events came than are kept since the last look: some were let go.
    pub missed: bool,
}

impl Heard {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.events.is_empty() && !self.missed
    }
}

/// An output's reader, on a thread of its own: a cursor into what the engine keeps, never a
/// queue, so a slow output only ever gets the latest parts (and the events still kept).
pub struct Listener {
    subscription: Subscription,
    parts: Vec<String>,
    events: Patterns,
    epoch: String,
    version: u64,
    seq: u64,
    seen: u64,
}

impl Listener {
    /// What changed since the last look, at once (empty when nothing did).
    pub fn take(&mut self) -> Heard {
        let engine = self.subscription.engine.clone();
        self.seen = engine.stirred();
        let parts = {
            let hub = engine.hub();
            let changed = hub.since(&self.epoch, self.version).unwrap_or_else(|| hub.all());
            self.epoch = hub.epoch().to_owned();
            self.version = hub.version();
            changed
                .into_iter()
                .filter(|(name, _)| self.parts.is_empty() || self.parts.iter().any(|wanted| wanted == name))
                .collect()
        };
        let (events, missed) = match engine.events_since(self.seq) {
            Some(events) => (events, false),
            None => (engine.kept_events(), true),
        };
        if let Some(last) = events.last() {
            self.seq = last.seq;
        }
        let events =
            events.into_iter().filter(|event| self.events.matches(&event.name)).map(|event| event.json).collect();
        Heard { parts, events, missed }
    }

    /// Waits on this thread, at most `within`, until something is published or said, then says
    /// what changed (empty when the time ran out first).
    pub fn wait(&mut self, within: Duration) -> Heard {
        let engine = self.subscription.engine.clone();
        let until = Instant::now() + within;
        let mut stirred = engine.stirred.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while *stirred == self.seen {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Heard::default();
            }
            stirred = engine.stir.wait_timeout(stirred, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        }
        drop(stirred);
        self.take()
    }
}

/// Watches the timers for the moments the clock makes: a countdown reaching zero (or a count up
/// its end), and one that may run over going past it. Each is said once, until the timer is
/// back before it. A countdown to a time of day started after that time reached nothing: it is
/// said the next time the time comes; so is one given a time just past, or days
/// of the week whose time that day is past, while it runs.
#[derive(Default)]
pub struct TimerWatch {
    zero: HashSet<Uuid>,
    over: HashSet<Uuid>,
    /// The countdowns to a time of day seen running with time left since they were started, each
    /// with the time it counted down to and its days (with days it counts within its day only).
    counting: HashSet<(Uuid, crate::timers::Kind, crate::timers::Days)>,
}

impl TimerWatch {
    /// Says what the timers reached since the last look; when to look again for the next.
    pub fn look(&mut self, timers: &[crate::timers::Timer], now: Instant, into_day: u32) -> Option<Instant> {
        self.look_and_say(timers, now, into_day, &mut |event, timer| {
            emit_by(event, json!({"id": timer.id.to_string(), "name": timer.name}), &Who::Clock);
        })
    }

    fn look_and_say(
        &mut self,
        timers: &[crate::timers::Timer],
        now: Instant,
        into_day: u32,
        say: &mut dyn FnMut(&str, &crate::timers::Timer),
    ) -> Option<Instant> {
        use crate::timers::Kind;
        let mut next: Option<Instant> = None;
        let mut soon = |at: Option<Instant>| {
            if let Some(at) = at {
                next = Some(next.map_or(at, |next| next.min(at)));
            }
        };
        self.zero.retain(|id| timers.iter().any(|timer| timer.id == *id));
        self.over.retain(|id| timers.iter().any(|timer| timer.id == *id));
        let counts = |timer: &crate::timers::Timer| (timer.id, timer.kind, timer.days);
        self.counting.retain(|counted| timers.iter().any(|timer| counts(timer) == *counted && timer.running()));
        for timer in timers {
            let value = timer.value(now, into_day);
            let (at_zero, past) = match timer.kind {
                Kind::Countdown { .. } | Kind::CountdownTo { .. } => (value <= 0, value < 0),
                Kind::Elapsed { end: Some(end), .. } => (value >= i64::from(end), value > i64::from(end)),
                Kind::Elapsed { end: None, .. } => (false, false),
            };
            let to_a_time = matches!(timer.kind, Kind::CountdownTo { .. });
            if to_a_time && timer.running() && !at_zero {
                self.counting.insert(counts(timer));
            }
            let reached = !to_a_time || self.counting.contains(&counts(timer));
            if !at_zero {
                self.zero.remove(&timer.id);
                self.over.remove(&timer.id);
            } else if timer.running() && self.zero.insert(timer.id) && reached {
                say("timer.zero", timer);
            }
            if !past {
                self.over.remove(&timer.id);
            } else if timer.running() && timer.allow_overrun && self.over.insert(timer.id) && reached {
                say("timer.overrun", timer);
            }
            // Looked at again when the next of these moments comes: at zero, then a second past
            // it for one that may run over, and when one to a time of day counts to the next day's.
            if timer.running() {
                let day = Duration::from_secs(u64::from(into_day));
                let left = timer.countdown_remaining(now, day);
                if !self.zero.contains(&timer.id) {
                    soon(match timer.kind {
                        Kind::Elapsed { end: Some(end), .. } if value + 1 < i64::from(end) => {
                            Some(now + Duration::from_secs((i64::from(end) - value - 1).unsigned_abs()))
                        }
                        Kind::Elapsed { .. } => timer.next_tick(now, day),
                        _ => left.map(|left| now + left),
                    });
                } else if timer.allow_overrun && !self.over.contains(&timer.id) {
                    soon(Some(timer.next_tick(now, day).unwrap_or(now + Duration::from_secs(1))));
                } else {
                    soon(timer.counts_again(now, day));
                }
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publish(engine: &Engine, parts: &[(&str, &str)]) -> bool {
        engine.publish(parts.iter().map(|(name, json)| (*name, (*json).to_owned()))).is_some()
    }

    /// A countdown to midnight reaches zero once: at midnight, not as it starts, nor again on any
    /// look after it; and the next time at the next midnight, for which the loop is woken.
    #[test]
    fn a_countdown_over_midnight_reaches_zero_once_and_not_as_it_starts() {
        use crate::timers::{Kind, Timer};
        const DAY: u64 = 24 * 3600;
        let to = |hour| Timer { kind: Kind::CountdownTo { hour, minute: 0, second: 0 }, ..Timer::new("To".into()) };
        let began = Instant::now();
        // What is said from `from` (seconds into a day) on, with a look at each of these seconds
        // after it; and when the last look asks for the next.
        let said = |mut timer: Timer, from: u64, looks: &[u64]| {
            let mut watch = TimerWatch::default();
            timer.start(began);
            let (mut heard, mut next) = (Vec::new(), None);
            for after in looks {
                let now = began + Duration::from_secs(*after);
                let day = u32::try_from((from + after) % DAY).unwrap();
                next = watch.look_and_say(std::slice::from_ref(&timer), now, day, &mut |event, _| {
                    heard.push((event.to_owned(), *after));
                });
            }
            (heard, next.map(|at| (at - began).as_secs()))
        };
        let zero = |after| ("timer.zero".to_owned(), after);
        let over = |after| ("timer.overrun".to_owned(), after);
        let hour = 3600;
        let eleven_pm = 23 * hour;
        assert_eq!(said(to(0), eleven_pm, &[0]), (vec![], Some(hour)), "at Start nothing, and looked at at midnight");
        let night = [0, 1, hour - 1, hour, hour + 1, 2 * hour, 6 * hour];
        assert_eq!(said(to(0), eleven_pm, &night), (vec![zero(hour)], Some(7 * hour)), "once, at midnight");
        // It counts to the next midnight from six on, and says that one too.
        let next = [0, hour, 7 * hour, 24 * hour, 25 * hour, 25 * hour + 1];
        assert_eq!(said(to(0), eleven_pm, &next).0, [zero(hour), zero(25 * hour)]);
        let runs_over = Timer { allow_overrun: true, ..to(0) };
        assert_eq!(said(runs_over, eleven_pm, &night).0, [zero(hour), over(hour + 1)]);
        // Started after its time, it reached nothing; it does the next day.
        let late = [0, 1, 12 * hour, 24 * hour - 1200];
        assert_eq!(said(to(11), 11 * hour + 1200, &late).0, [zero(24 * hour - 1200)]);
        // One with days reaches zero at its time and stands there: next looked at at midnight.
        let sundays = crate::timers::Days::read(&["sunday".to_owned()]).unwrap();
        let weekly = Timer { days: sundays, ..to(10) };
        assert_eq!(said(weekly, 9 * hour, &[0, hour, 13 * hour]), (vec![zero(hour)], Some(15 * hour)));
    }

    /// A countdown given another time while it runs reaches that one, if it is still to come; one
    /// just past was never counted down to.
    #[test]
    fn a_running_countdown_set_to_a_time_just_past_reaches_nothing() {
        use crate::timers::{Kind, Timer};
        let eleven = 11 * 3600;
        let to = |hour, minute| Kind::CountdownTo { hour, minute, second: 0 };
        // What is said when the time is changed at 11:00 from 11:30 to `kind`, looked at then and a
        // second after `kind`'s time.
        let said = |kind: Kind, allow_overrun: bool, later: u32| {
            let began = Instant::now();
            let mut timer = Timer { kind: to(11, 30), allow_overrun, ..Timer::new("To".into()) };
            timer.start(began);
            let mut watch = TimerWatch::default();
            let mut heard = Vec::new();
            let mut look = |timer: &Timer, after: u32| {
                let now = began + Duration::from_secs(u64::from(after));
                watch.look_and_say(std::slice::from_ref(timer), now, eleven + after, &mut |event, _| {
                    heard.push(event.to_owned());
                });
            };
            look(&timer, 0);
            assert!(!timer.set_kind(kind, eleven), "it goes on running");
            for after in [0, 1, later] {
                look(&timer, after);
            }
            heard
        };
        for allow_overrun in [false, true] {
            assert!(said(to(10, 58), allow_overrun, 60).is_empty(), "two minutes past already");
        }
        assert_eq!(said(to(11, 5), false, 300), ["timer.zero"], "still to come");
    }

    /// At 10:30 PM a countdown to 10:00 AM counts to tomorrow's. Given days it stands at zero, its
    /// time that day being past: it reached nothing.
    #[test]
    fn a_running_countdown_given_days_after_its_time_that_day_reaches_nothing() {
        use crate::timers::{Days, Kind, Timer};
        let (began, late) = (Instant::now(), 22 * 3600 + 1800);
        let mut timer = Timer { kind: Kind::CountdownTo { hour: 10, minute: 0, second: 0 }, ..Timer::new("To".into()) };
        timer.start(began);
        let mut watch = TimerWatch::default();
        let mut heard = Vec::new();
        for days in [Days::default(), Days::read(&["sunday".to_owned()]).unwrap()] {
            timer.set_days(days, late);
            assert_eq!(timer.value(began, late) > 0, days.is_empty() && timer.running());
            watch.look_and_say(std::slice::from_ref(&timer), began, late, &mut |event, _| heard.push(event.to_owned()));
        }
        assert!(timer.running() && heard.is_empty(), "{heard:?}");
    }

    #[test]
    fn readers_are_counted_while_they_are_there() {
        let engine = Engine::with_epoch("e".to_owned());
        assert_eq!(engine.subscribers(), 0);
        let page = engine.subscribe();
        let output = engine.listen(&["now"], &[]);
        assert_eq!(engine.subscribers(), 2);
        drop(page);
        assert_eq!(engine.subscribers(), 1);
        drop(output);
        assert_eq!(engine.subscribers(), 0);
    }

    #[test]
    fn a_part_is_kept_up_once_published_for_a_reader_until_nothing_reads_it() {
        let engine = Engine::with_epoch("e".to_owned());
        engine.went_through(&["bin"]);
        assert!(!engine.kept_up("bin"), "published once for nobody: it ages from now on");
        let first = engine.subscribe();
        assert!(engine.reads("bin") && !engine.kept_up("bin"), "read, and not published for it yet");
        engine.went_through(&["bin"]);
        assert!(engine.kept_up("bin") && !engine.kept_up("library"));
        // It stays so while any reader of it is there.
        let second = engine.subscribe();
        drop(first);
        assert!(engine.kept_up("bin"));
        second.read_only(Some(&["now".to_owned()]));
        second.read_only(None);
        assert!(!engine.kept_up("bin"), "for a moment nothing read it");
    }

    #[test]
    fn the_state_is_current_once_published_for_a_reader_until_none_is_left() {
        let engine = Engine::with_epoch("e".to_owned());
        engine.went_through(&[]);
        assert!(!engine.kept_current(), "published once for nobody: it ages from now on");
        let first = engine.listen(&["now"], &[]);
        assert!(!engine.kept_current(), "a reader, and nothing published for it yet");
        engine.went_through(&[]);
        assert!(engine.kept_current());
        let second = engine.subscribe();
        drop(first);
        assert!(engine.kept_current(), "one is left");
        drop(second);
        let _third = engine.subscribe();
        assert!(!engine.kept_current(), "for a moment there was none");
    }

    #[test]
    fn a_part_is_read_only_while_a_reader_that_reads_it_is_there() {
        let engine = Engine::with_epoch("e".to_owned());
        assert!(!engine.reads("bin") && !engine.reads("now"), "nobody reads");
        // An output, as `App` has it: `now` alone, however long it stays.
        let output = engine.listen(&["now"], &["*"]);
        assert!(engine.reads("now") && !engine.reads("bin"));
        // A page that names no parts reads them all; one that names some, those.
        let page = engine.subscribe();
        assert!(engine.reads("bin") && engine.reads("library"));
        page.read_only(Some(&["bin".to_owned()]));
        assert!(engine.reads("bin") && !engine.reads("library"));
        page.read_only(None);
        assert!(engine.reads("library"));
        drop(page);
        assert!(engine.reads("now") && !engine.reads("bin"));
        // A listener that names none reads them all.
        let all = engine.listen(&[], &[]);
        assert!(engine.reads("bin"));
        drop((output, all));
        assert_eq!(engine.subscribers(), 0);
    }

    #[test]
    fn a_listener_gets_the_parts_it_asked_for_once_each_time_they_change() {
        let engine = Engine::with_epoch("e".to_owned());
        publish(&engine, &[("live", "1"), ("now", "{\"song\":null}")]);
        let mut listener = engine.listen(&["now"], &[]);
        let first = listener.take();
        assert_eq!(first.parts.len(), 1, "every part asked for, the first time");
        assert_eq!((first.parts[0].0.as_str(), &*first.parts[0].1), ("now", "{\"song\":null}"));
        assert!(listener.take().is_empty(), "nothing new");
        publish(&engine, &[("live", "2"), ("now", "{\"song\":null}")]);
        assert!(listener.take().is_empty(), "a part it didn't ask for");
        publish(&engine, &[("live", "2"), ("now", "{\"song\":\"Grace\"}")]);
        let heard = listener.take();
        assert_eq!(heard.parts.len(), 1);
        assert_eq!(&*heard.parts[0].1, "{\"song\":\"Grace\"}");
    }

    #[test]
    fn a_listener_waits_on_its_own_thread_until_something_is_published_or_said() {
        let engine = Engine::with_epoch("e".to_owned());
        let mut listener = engine.listen(&[], &["timer.*"]);
        assert!(listener.take().is_empty(), "nothing published yet");
        assert!(listener.wait(Duration::from_millis(20)).is_empty(), "nothing new: the time runs out");
        let publisher = engine.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            publish(&publisher, &[("timers", "[]")]);
        });
        let heard = listener.wait(Duration::from_secs(5));
        thread.join().unwrap();
        assert_eq!(heard.parts.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["timers"]);
        let teller = engine.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            teller.emit("slide.changed", json!({}), &Who::Computer);
            teller.emit("timer.zero", json!({"name": "Sermon"}), &Who::Clock);
        });
        let mut heard = listener.wait(Duration::from_secs(5));
        thread.join().unwrap();
        if heard.events.is_empty() {
            heard = listener.take();
        }
        assert_eq!(heard.events.len(), 1, "only the events asked for: {heard:?}");
        let event: Value = serde_json::from_str(&heard.events[0]).unwrap();
        assert_eq!(event["event"], "timer.zero");
        assert_eq!(event["by"], json!({"kind": "clock"}));
        assert!(!heard.missed);
    }

    #[test]
    fn an_event_has_its_shape_and_its_seq_counts_from_one() {
        let engine = Engine::with_epoch("e".to_owned());
        assert_eq!(engine.seq(), 0);
        let seq = engine.emit(
            "slide.changed",
            json!({"slide": 2, "media": "/Users/someone/Videos/a.mp4"}),
            &Who::Page { device: Some("abc".to_owned()) },
        );
        assert_eq!(seq, 1);
        let kept = engine.events_since(0).unwrap();
        let event: Value = serde_json::from_str(&kept[0].json).unwrap();
        assert_eq!(event["type"], "event");
        assert_eq!(event["seq"], 1);
        assert!(event["at"].as_u64().unwrap() > 1_700_000_000_000);
        assert_eq!(event["event"], "slide.changed");
        assert_eq!(event["data"]["slide"], 2);
        assert!(!event["data"]["media"].as_str().unwrap().contains("someone"), "no folders: {event}");
        assert_eq!(event["by"], json!({"kind": "page", "device": "abc"}));
        // The keys in the order the contract gives them.
        let keys = ["\"type\":", "\"seq\":", "\"at\":", "\"event\":", "\"data\":", "\"by\":"];
        let at: Vec<usize> = keys.iter().map(|key| kept[0].json.find(key).unwrap()).collect();
        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{}", kept[0].json);
    }

    #[test]
    fn events_are_resumed_by_seq_while_kept_and_missed_after() {
        let engine = Engine::with_epoch("e".to_owned());
        for n in 0..10 {
            engine.emit("timer.started", json!({"n": n}), &Who::Computer);
        }
        assert_eq!(engine.events_since(7).unwrap().iter().map(|event| event.seq).collect::<Vec<_>>(), [8, 9, 10]);
        assert!(engine.events_since(10).unwrap().is_empty(), "up to date");
        assert!(engine.events_since(11).is_none(), "a seq after the last is from another epoch");
        for n in 0..KEPT_EVENTS {
            engine.emit("value.changed", json!({"n": n}), &Who::Computer);
        }
        let last = engine.seq();
        assert_eq!(last, 10 + KEPT_EVENTS as u64);
        assert!(engine.events_since(9).is_none(), "the tenth is let go");
        assert_eq!(engine.events_since(10).unwrap().len(), KEPT_EVENTS, "every one after it is kept");
        let mut listener = engine.listen(&[], &["*"]);
        listener.seq = 3;
        let heard = listener.take();
        assert!(heard.missed);
        assert_eq!(heard.events.len(), KEPT_EVENTS);
        assert!(listener.take().events.is_empty(), "caught up");
    }

    #[test]
    fn patterns_match_whole_names_a_family_or_everything() {
        let read = |list: Value| Patterns::read(&list);
        let slides = read(json!(["slide.*", "timer.zero"])).unwrap();
        assert!(slides.matches("slide.changed"));
        assert!(slides.matches("timer.zero"));
        assert!(!slides.matches("timer.overrun"));
        assert!(!slides.matches("slides"), "a family is up to its dot");
        assert!(read(json!(["*"])).unwrap().matches("anything.at_all"));
        assert!(read(json!([])).unwrap().is_empty());
        for bad in [
            json!(["Slide.*"]),
            json!(["slide*"]),
            json!(["*.changed"]),
            json!([".x"]),
            json!([""]),
            json!([1]),
            json!("slide.*"),
        ] {
            assert!(read(bad.clone()).is_none(), "{bad}");
        }
        assert!(read(json!(vec!["a"; MOST_PATTERNS + 1])).is_none(), "too many");
        assert!(read(json!(["a".repeat(LONGEST_PATTERN + 1)])).is_none(), "too long");
        assert_eq!(Patterns::from_words("slide.*,timer.zero"), Some(slides));
        assert!(Patterns::from_words("slide.*,<x>").is_none());
    }

    #[test]
    fn who_acts_is_set_for_a_command_and_put_back_after() {
        assert_eq!(acting(), Who::Computer);
        {
            let _page = act_as(Who::of(&crate::By::Page("Safari on an iPad".to_owned()), Some("dev1")));
            assert_eq!(acting(), Who::Page { device: Some("dev1".to_owned()) });
            {
                let _sp = act_as(Who::of(&crate::By::CommandLine, None));
                assert_eq!(acting(), Who::Program);
            }
            assert_eq!(acting(), Who::Page { device: Some("dev1".to_owned()) });
        }
        assert_eq!(acting(), Who::Computer);
        let assistant = crate::By::Assistant { session: "0a1b2c3d4e5f6071".to_owned(), name: "Claude Code".to_owned() };
        assert_eq!(Who::of(&assistant, None).json(), json!({"kind": "assistant"}));
    }

    #[test]
    fn the_epoch_is_one_for_the_run_and_differs_between_runs() {
        let (one, two) = (Engine::new(), Engine::new());
        let epoch = |engine: &Engine| engine.hub().epoch().to_owned();
        assert_eq!(epoch(&one), epoch(&one));
        assert_ne!(epoch(&one), epoch(&two));
        assert!(publish(&one, &[("live", "1")]));
        assert!(!publish(&one, &[("live", "1")]), "nothing changed");
        assert_eq!(*one.versions().borrow(), 1);
    }
}
