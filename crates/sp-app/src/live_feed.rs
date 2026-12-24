//! What reaches the live values from other threads, taken in on the app's thread: values the
//! sources send (`sources`), the pictures values name as they come (`pictures::remote`), and
//! the replies of `source test`, which can take 10 seconds. Each wakes the app with one event
//! (`AppEvent::LiveData`), never more than one waiting at a time, however much comes.
//!
//! A source's values are set through `LiveValues::set_many`, all of a batch or none: one that
//! can't be set (a value not made with `value add`, a part of the wrong kind) is kept as the
//! source's trouble for `status`, and the values keep what they held. It is tried again with
//! each look and each time a value is made or changed, as a source sends nothing new until its
//! data changes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::control::Reply;
use crate::pictures::remote::RemotePictures;
use crate::sources::{Paths, SourceState, Sources, ValueSink};

/// Batches waiting for the app's thread at most, by count...
const MOST_WAITING: usize = 256;
/// ...and by about how many bytes they hold ([`weight_of`]). Past either, each source's older
/// batches give way to its newest (said once in the log), as a whole document's values are all
/// its newest batch needs.
const MOST_WAITING_BYTES: usize = 32 * 1024 * 1024;

/// The values a source's mapping picked, by path.
type Values = Vec<(String, serde_json::Value)>;

/// A source's name and the values its mapping picked.
type Batch = (String, Values);

/// A `source test`'s number and its reply.
type TestReply = (u64, Reply);

/// Wakes the app's thread, once until it has looked.
pub struct Wake {
    waiting: AtomicBool,
    pictures: AtomicBool,
    /// A value is stale, so a source's word that its values still hold wakes the app: it may
    /// bring one back. Otherwise the word waits until the app looks, as it does before it takes
    /// a value for stale.
    stale: AtomicBool,
    send: Box<dyn Fn() + Send + Sync>,
}

impl Wake {
    pub fn new(send: impl Fn() + Send + Sync + 'static) -> Wake {
        Wake {
            waiting: AtomicBool::new(false),
            pictures: AtomicBool::new(false),
            stale: AtomicBool::new(false),
            send: Box::new(send),
        }
    }

    fn nudge(&self) {
        if !self.waiting.swap(true, Ordering::AcqRel) {
            (self.send)();
        }
    }

    /// A picture came or failed.
    fn picture_came(&self) {
        self.pictures.store(true, Ordering::Release);
        self.nudge();
    }
}

/// The sources' batches waiting for the app's thread, in the order they came, all in one line
/// under one lock: taken whole, so a batch is never set after a newer one from its source.
/// Held to [`MOST_WAITING`] batches and [`MOST_WAITING_BYTES`]: past either, only each source's
/// newest batch stays. A source's newest is never let go, as a source doesn't send the same
/// values twice; so past the bytes, at most one batch for each source waits.
#[derive(Default)]
struct Waiting {
    batches: VecDeque<(Batch, usize)>,
    /// What the batches waiting hold, by [`weight_of`].
    bytes: usize,
    /// It went past a bound since it was last taken.
    full: bool,
}

impl Waiting {
    /// Puts a batch at the end of the line. True the first time since the line was last taken
    /// that it went past a bound, to say so once.
    fn push(&mut self, batch: Batch) -> bool {
        let weight = weight_of(&batch);
        self.bytes += weight;
        self.batches.push_back((batch, weight));
        if self.batches.len() <= MOST_WAITING && self.bytes <= MOST_WAITING_BYTES {
            return false;
        }
        let mut seen = HashSet::new();
        let mut newest: Vec<(Batch, usize)> = Vec::new();
        for waiting in self.batches.drain(..).rev() {
            if seen.insert(waiting.0.0.clone()) {
                newest.push(waiting);
            }
        }
        newest.reverse();
        self.bytes = newest.iter().map(|(_, weight)| weight).sum();
        self.batches = newest.into();
        !std::mem::replace(&mut self.full, true)
    }

    /// Every batch waiting, in the order they came.
    fn take(&mut self) -> Vec<Batch> {
        self.bytes = 0;
        self.full = false;
        self.batches.drain(..).map(|(batch, _)| batch).collect()
    }
}

/// About how many bytes a batch holds: its source's name, and each value's path, texts and the
/// room each part of it takes.
fn weight_of((source, values): &Batch) -> usize {
    use serde_json::Value;
    fn weight(value: &Value) -> usize {
        std::mem::size_of::<Value>()
            + match value {
                Value::String(text) => text.len(),
                Value::Array(items) => items.iter().map(weight).sum(),
                Value::Object(fields) => fields.iter().map(|(name, value)| name.len() + weight(value)).sum(),
                _ => 0,
            }
    }
    source.len() + values.iter().map(|(path, value)| path.len() + weight(value)).sum::<usize>()
}

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Each source's values that still hold, and when it was last heard from (milliseconds since
/// 1970), until the app looks.
type Holding = Arc<Mutex<HashMap<String, (Paths, u64)>>>;

/// Where the sources' values go: in line for the app's thread.
struct Sink {
    waiting: Arc<Mutex<Waiting>>,
    holding: Holding,
    wake: Arc<Wake>,
}

impl ValueSink for Sink {
    fn set_many(&self, source: &str, batch: Values) {
        if lock(&self.waiting).push((source.to_owned(), batch)) {
            crate::applog::event("sources", &format!("{source}: values come faster than they are taken in"));
        }
        self.wake.nudge();
    }

    /// The engine keeps each source's state for `status` and logs a change of it (a name and a
    /// code, never an address); the app is woken so what it publishes of `status` follows.
    fn source_state(&self, _source: &str, _state: SourceState) {
        self.wake.nudge();
    }

    fn still_good(&self, source: &str, paths: &Paths, at: std::time::SystemTime) {
        let at = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let mut holding = self.holding.lock().unwrap_or_else(PoisonError::into_inner);
        holding.insert(source.to_owned(), (paths.clone(), at));
        drop(holding);
        if self.wake.stale.load(Ordering::Acquire) {
            self.wake.nudge();
        }
    }
}

/// A `source test` waiting for its thread.
struct HeldTest {
    number: u64,
    send: Box<dyn FnOnce(Reply)>,
}

/// The sources running, the pictures values name, and what they send the app's thread.
pub struct LiveFeed {
    pub sources: Sources,
    pub pictures: Arc<RemotePictures>,
    wake: Arc<Wake>,
    waiting: Arc<Mutex<Waiting>>,
    holding: Holding,
    /// Each source's last batch that couldn't be set, tried again until it can be or a newer
    /// one comes.
    unset: HashMap<String, Values>,
    test_replies: (std::sync::mpsc::Sender<TestReply>, Receiver<TestReply>),
    held: Vec<HeldTest>,
    tests_made: u64,
    /// Why a source's last values couldn't be set, by its name, until some can be.
    set_errors: HashMap<String, String>,
}

/// What `LiveFeed::take` found.
pub struct Taken {
    /// The sources' batches, to set in order.
    pub batches: Vec<Batch>,
    /// A picture came or failed since the last look.
    pub pictures: bool,
}

impl LiveFeed {
    /// Starts the sources saved in the data folder `folder`, and the pictures' fetching, each
    /// waking the app through `wake`.
    pub fn start(folder: std::path::PathBuf, wake: Wake) -> LiveFeed {
        let wake = Arc::new(wake);
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        let holding = Holding::default();
        let sink = Sink { waiting: waiting.clone(), holding: holding.clone(), wake: wake.clone() };
        let pictures_wake = wake.clone();
        let pictures = Arc::new(RemotePictures::new(move || pictures_wake.picture_came()));
        LiveFeed {
            sources: Sources::start(folder, Arc::new(sink)),
            pictures,
            wake,
            waiting,
            holding,
            unset: HashMap::new(),
            test_replies: std::sync::mpsc::channel(),
            held: Vec::new(),
            tests_made: 0,
            set_errors: HashMap::new(),
        }
    }

    /// The sources' settings file, if it was there and couldn't be read: for the notices, once.
    pub fn take_unread(&self) -> Option<crate::whole_file::Unread> {
        self.sources.take_unread()
    }

    /// What saves the sources.
    pub fn saver(&self) -> &crate::gear::here::Saver {
        self.sources.saver()
    }

    /// Whether the library has sources that nobody switched on or off at this computer
    /// (`Sources::take_elsewhere`).
    pub fn take_elsewhere(&self) -> bool {
        self.sources.take_elsewhere()
    }

    /// What came since the last look, after the batches that couldn't be set yet (to try
    /// again); replies of tests that finished are sent.
    pub fn take(&mut self) -> Taken {
        self.wake.waiting.store(false, Ordering::Release);
        let pictures = self.wake.pictures.swap(false, Ordering::AcqRel);
        let mut batches: Vec<Batch> = self.unset.drain().collect();
        batches.extend(lock(&self.waiting).take());
        // Nothing of a source removed since.
        batches.retain(|(source, _)| self.sources.config(source).is_some());
        self.set_errors.retain(|source, _| self.sources.config(source).is_some());
        while let Ok((number, reply)) = self.test_replies.1.try_recv() {
            if let Some(at) = self.held.iter().position(|held| held.number == number) {
                (self.held.remove(at).send)(reply);
            }
        }
        Taken { batches, pictures }
    }

    /// The values the sources say still hold, each with when it was heard. Not those of a source
    /// whose last values couldn't be set: what the screens show isn't what it sent.
    pub fn take_holding(&mut self) -> Vec<(Paths, u64)> {
        let mut holding = self.holding.lock().unwrap_or_else(PoisonError::into_inner);
        holding.drain().filter(|(source, _)| !self.unset.contains_key(source)).map(|(_, held)| held).collect()
    }

    /// Whether a value is stale now ([`Wake::stale`]).
    pub fn note_stale(&self, stale: bool) {
        self.wake.stale.store(stale, Ordering::Release);
    }

    /// Notes how setting a source's values went, for `status`.
    /// A batch that couldn't be set is kept to try again (a newer one from the same source
    /// takes its place).
    pub fn set_result(&mut self, source: String, batch: Values, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.set_errors.remove(&source);
                self.unset.remove(&source);
            }
            Err(why) => {
                if self.set_errors.get(&source) != Some(&why) {
                    crate::applog::event("sources", &format!("{source}: its values couldn't be set"));
                }
                self.set_errors.insert(source.clone(), why);
                self.unset.insert(source, batch);
            }
        }
    }

    /// `source test …` (the words after `test`) on a thread of its own: `send` gets its reply on
    /// the app's thread once it is done.
    pub fn hold_test(&mut self, words: &[String], send: impl FnOnce(Reply) + 'static) {
        self.tests_made += 1;
        let number = self.tests_made;
        self.held.push(HeldTest { number, send: Box::new(send) });
        let (tests, wake) = (self.test_replies.0.clone(), self.wake.clone());
        crate::sources::test_in_background(&self.sources, words, move |reply| {
            let _ = tests.send((number, reply));
            wake.nudge();
        });
    }

    /// Stops the sources (at quit) and answers every test still running: nothing more comes.
    pub fn stop(&mut self) {
        self.sources.stop();
        self.sources.wait_saved();
        for held in std::mem::take(&mut self.held) {
            (held.send)(Reply::failed(crate::i18n::t(
                "sources.test_quit",
                "The test was stopped: SoftPresenter is quitting.",
            )));
        }
    }

    /// `sources` as a remote page or an assistant sees it.
    pub fn list_without_addresses(&self) -> Reply {
        list_without_addresses(&self.sources.list(), &self.set_errors)
    }

    /// Each source for `status`.
    pub fn status(&self) -> Vec<serde_json::Value> {
        status_of(&self.sources.list(), &self.set_errors)
    }
}

type Listed = [(serde_json::Value, SourceState)];

/// `sources` as a remote page or an assistant sees it: each source's name, kind and how it is
/// doing, as `status` gives them, never its address, file, headers or rules.
fn list_without_addresses(listed: &Listed, set_errors: &HashMap<String, String>) -> Reply {
    if listed.is_empty() {
        return Reply::with(
            crate::i18n::t("sources.none", "There are no sources."),
            serde_json::json!({"sources": []}),
        );
    }
    let lines: Vec<String> = listed
        .iter()
        .map(|(config, state)| {
            let text = |key: &str| config.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            crate::i18n::tf(
                "sources.list.line_short",
                "{name}: {kind}, {state}",
                &[("name", &text("name")), ("kind", &text("kind")), ("state", &state.words())],
            )
        })
        .collect();
    Reply::with(lines.join("\n"), serde_json::json!({"sources": status_of(listed, set_errors)}))
}

/// Each source for `status`: its name, kind, whether it is paused, how it is doing (its phase,
/// when its values last changed and it was last heard from, its trouble as a code and in
/// words) and why its last values couldn't be set. No address, header or token.
fn status_of(listed: &Listed, set_errors: &HashMap<String, String>) -> Vec<serde_json::Value> {
    listed
        .iter()
        .map(|(config, state)| {
            let name = config.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            let mut entry = serde_json::json!({
                "name": name,
                "kind": config.get("kind"),
                "paused": config.get("paused").and_then(serde_json::Value::as_bool).unwrap_or(false),
                "set_error": set_errors.get(&name),
            });
            if let (Some(entry), serde_json::Value::Object(state)) = (entry.as_object_mut(), state.to_json()) {
                entry.extend(state);
            }
            entry
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Phase;

    /// What a page or an assistant is told of the sources has their names and how they are
    /// doing, and nothing of where they read from: no address, token, header or file.
    #[test]
    fn pages_and_assistants_never_see_where_a_source_reads_from() {
        let web = serde_json::json!({
            "name": "giving", "kind": "poll", "url": "https://feed.example/s3cret-path?key=s3cret",
            "headers": {"Authorization": "Bearer s3cret"}, "subscribe": "{\"token\": \"s3cret\"}",
            "map": {"fundraiser": "/fundraiser"},
        });
        let file = serde_json::json!({"name": "feed", "kind": "file", "url": "/Users/someone/private/feed.json"});
        let listed = vec![(web, SourceState::new(Phase::Live)), (file, SourceState::new(Phase::Connecting))];
        let errors = HashMap::from([("feed".to_owned(), "fundraiser isn't a value".to_owned())]);
        let reply = list_without_addresses(&listed, &errors);
        let said = format!("{} {}", reply.text, reply.data);
        for secret in ["s3cret", "feed.example", "private", "feed.json", "/fundraiser"] {
            assert!(!said.contains(secret), "{secret} in {said}");
        }
        assert!(reply.text.contains("giving") && reply.text.contains("feed"), "{}", reply.text);
        assert_eq!(reply.data["sources"][1]["set_error"], "fundraiser isn't a value");
        assert_eq!(reply.data["sources"], serde_json::Value::Array(status_of(&listed, &errors)));
    }

    fn numbered(source: &str, n: u64) -> Batch {
        (source.to_owned(), vec![("n".to_owned(), serde_json::json!(n))])
    }

    fn numbers_of<'a>(batches: &'a [Batch], source: &'a str) -> impl Iterator<Item = u64> + 'a {
        batches.iter().filter(move |(from, _)| from == source).map(|(_, values)| values[0].1.as_u64().unwrap())
    }

    /// Past its bound the line keeps each source's newest batch, in the order they came: one
    /// source's flood never makes another's newest wait behind it or go.
    #[test]
    fn a_full_line_keeps_each_sources_newest_batch_in_order() {
        let mut waiting = Waiting::default();
        assert!(!waiting.push(numbered("quiet", 1)));
        let said: Vec<bool> = (0..2 * MOST_WAITING as u64).map(|n| waiting.push(numbered("busy", n))).collect();
        assert_eq!(said.iter().filter(|said| **said).count(), 1, "said once, not at each batch");
        waiting.push(numbered("quiet", 2));
        assert!(waiting.batches.len() <= MOST_WAITING);
        let taken = waiting.take();
        assert_eq!(numbers_of(&taken, "quiet").collect::<Vec<_>>(), [1, 2]);
        let busy: Vec<u64> = numbers_of(&taken, "busy").collect();
        assert!(busy.windows(2).all(|pair| pair[0] < pair[1]), "{busy:?}");
        assert_eq!(busy.last(), Some(&(2 * MOST_WAITING as u64 - 1)));
        assert!(waiting.take().is_empty());
    }

    /// Big batches are held by what they hold, not only by how many there are: past the bytes
    /// allowed, only each source's newest waits.
    #[test]
    fn the_line_is_held_to_the_bytes_its_batches_hold() {
        let mut waiting = Waiting::default();
        let big = |source: &str, n: usize| {
            let text = format!("{n}{}", "x".repeat(1024 * 1024));
            (source.to_owned(), vec![("doc".to_owned(), serde_json::json!(text))])
        };
        for n in 0..3 * MOST_WAITING_BYTES / (1024 * 1024) {
            for source in ["a", "b", "c"] {
                waiting.push(big(source, n));
                assert!(waiting.bytes <= MOST_WAITING_BYTES, "{}", waiting.bytes);
            }
        }
        let taken = waiting.take();
        let last = format!("{}", 3 * MOST_WAITING_BYTES / (1024 * 1024) - 1);
        for source in ["a", "b", "c"] {
            let newest = taken.iter().rev().find(|(from, _)| from == source).expect("its newest waits");
            assert!(newest.1[0].1.as_str().unwrap().starts_with(&last), "{source}");
        }
    }

    /// A source's word that its values still hold waits for the app without waking it, unless a
    /// value is stale and may come back by it.
    #[test]
    fn word_that_values_still_hold_wakes_the_app_only_while_one_is_stale() {
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let wake = Arc::new(Wake::new({
            let woken = woken.clone();
            move || {
                woken.fetch_add(1, Ordering::SeqCst);
            }
        }));
        let sink = Sink { waiting: Arc::default(), holding: Holding::default(), wake: wake.clone() };
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1500);
        sink.still_good("giving", &Arc::new(vec!["fund.raised".to_owned()]), at);
        assert_eq!(woken.load(Ordering::SeqCst), 0);
        let held = sink.holding.lock().unwrap()["giving"].clone();
        assert_eq!((held.0.as_slice(), held.1), (&["fund.raised".to_owned()][..], 1500));
        wake.stale.store(true, Ordering::SeqCst);
        sink.still_good("giving", &held.0, at);
        assert_eq!(woken.load(Ordering::SeqCst), 1);
    }

    /// One source sending as fast as it can while the app's thread takes what came: no batch is
    /// ever taken after a newer one from its source, and its newest is taken last. (With a queue
    /// for the line and another for what found it full, a newer batch could slip into the
    /// first while an older one waited in the second.)
    #[test]
    fn a_batch_is_never_taken_after_a_newer_one_from_its_source() {
        const SENT: u64 = 100_000;
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        let sink = Sink { waiting: waiting.clone(), holding: Holding::default(), wake: Arc::new(Wake::new(|| {})) };
        let sending = std::thread::spawn(move || {
            for n in 0..SENT {
                sink.set_many("fast", numbered("fast", n).1);
            }
        });
        let mut taken = Vec::new();
        while !sending.is_finished() {
            taken.extend(numbers_of(&lock(&waiting).take(), "fast").collect::<Vec<_>>());
        }
        sending.join().unwrap();
        taken.extend(numbers_of(&lock(&waiting).take(), "fast").collect::<Vec<_>>());
        assert!(taken.windows(2).all(|pair| pair[0] < pair[1]), "a batch came after a newer one");
        assert_eq!(taken.last(), Some(&(SENT - 1)));
    }
}
