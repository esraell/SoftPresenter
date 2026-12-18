//! What reaches the live values from other threads, taken in on the app's thread: values the
//! sources send (`sources`), the pictures values name as they come (`pictures::remote`), and
//! the replies of `source test`, which can take 10 seconds. Each wakes the app with one event
//! (`AppEvent::LiveData`), never more than one waiting at a time, however much comes.
//!
//! A source's values are set through `LiveValues::set_many`, all of a batch or none: one that
//! can't be set (a value not made with `value add`, a part of the wrong kind) is kept as the
//! source's trouble for `status`, and the values keep what they held.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};

use crate::control::Reply;
use crate::pictures::remote::RemotePictures;
use crate::sources::{SourceState, Sources, ValueSink};

/// Batches waiting for the app's thread at most; past that the newest is left out (and said
/// once in the log), as a source sends its whole state again soon.
const MOST_WAITING: usize = 256;

/// A source's name and the values its mapping picked.
type Batch = (String, Vec<(String, serde_json::Value)>);

/// A `source test`'s number and its reply.
type TestReply = (u64, Reply);

/// Wakes the app's thread, once until it has looked.
pub struct Wake {
    waiting: AtomicBool,
    pictures: AtomicBool,
    send: Box<dyn Fn() + Send + Sync>,
}

impl Wake {
    pub fn new(send: impl Fn() + Send + Sync + 'static) -> Wake {
        Wake { waiting: AtomicBool::new(false), pictures: AtomicBool::new(false), send: Box::new(send) }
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

/// Where the sources' values go: queued for the app's thread.
struct Sink {
    batches: SyncSender<Batch>,
    wake: Arc<Wake>,
    full_said: AtomicBool,
}

impl ValueSink for Sink {
    fn set_many(&self, source: &str, batch: Vec<(String, serde_json::Value)>) {
        match self.batches.try_send((source.to_owned(), batch)) {
            Ok(()) => self.full_said.store(false, Ordering::Relaxed),
            Err(TrySendError::Full(_)) => {
                if !self.full_said.swap(true, Ordering::Relaxed) {
                    crate::applog::event("sources", &format!("{source}: values come faster than they are taken in"));
                }
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
        self.wake.nudge();
    }

    /// Nothing to do here: the engine keeps each source's state for `status`, and logs a change
    /// of it (a name and a code, never an address).
    fn source_state(&self, _source: &str, _state: SourceState) {}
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
    batches: Receiver<Batch>,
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
        let (sender, batches) = std::sync::mpsc::sync_channel(MOST_WAITING);
        let sink = Sink { batches: sender, wake: wake.clone(), full_said: AtomicBool::new(false) };
        let pictures_wake = wake.clone();
        let pictures = Arc::new(RemotePictures::new(move || pictures_wake.picture_came()));
        LiveFeed {
            sources: Sources::start(folder, Arc::new(sink)),
            pictures,
            wake,
            batches,
            test_replies: std::sync::mpsc::channel(),
            held: Vec::new(),
            tests_made: 0,
            set_errors: HashMap::new(),
        }
    }

    /// What came since the last look; replies of tests that finished are sent.
    pub fn take(&mut self) -> Taken {
        self.wake.waiting.store(false, Ordering::Release);
        let pictures = self.wake.pictures.swap(false, Ordering::AcqRel);
        let batches = self.batches.try_iter().collect();
        while let Ok((number, reply)) = self.test_replies.1.try_recv() {
            if let Some(at) = self.held.iter().position(|held| held.number == number) {
                (self.held.remove(at).send)(reply);
            }
        }
        Taken { batches, pictures }
    }

    /// Notes how setting a source's values went, for `status`.
    pub fn set_result(&mut self, source: &str, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.set_errors.remove(source);
            }
            Err(why) => {
                if self.set_errors.get(source) != Some(&why) {
                    crate::applog::event("sources", &format!("{source}: its values couldn't be set"));
                }
                self.set_errors.insert(source.to_owned(), why);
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

    /// Each source for `status`: its name, kind, whether it is paused, how it is doing (its
    /// phase, when its values last changed and it was last heard from, its trouble as a code
    /// and in words) and why its last values couldn't be set. No address, header or token.
    pub fn status(&self) -> Vec<serde_json::Value> {
        self.sources
            .list()
            .into_iter()
            .map(|(config, state)| {
                let name = config.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
                let mut entry = serde_json::json!({
                    "name": name,
                    "kind": config.get("kind"),
                    "paused": config.get("paused").and_then(serde_json::Value::as_bool).unwrap_or(false),
                    "set_error": self.set_errors.get(&name),
                });
                if let (Some(entry), serde_json::Value::Object(state)) = (entry.as_object_mut(), state.to_json()) {
                    entry.extend(state);
                }
                entry
            })
            .collect()
    }
}
