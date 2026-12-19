//! The show's state for everything that reads it from outside the window: remote pages over the
//! WebSocket, and, as they come, programs over plain HTTP and Server-Sent Events, and the outputs
//! that send it on (OSC, files, webhooks). One engine, many readers.
//!
//! The app's main thread publishes the state into the engine as named parts (what is on screen,
//! the playlists, the timers, the live values…), each a piece of JSON, kept in the [`hub::Hub`]
//! with a version that goes up by one whenever any part changes. The versions count from 1 under
//! an `epoch` (a random word) made once for each run of the app: a reader that comes back with a
//! version of this epoch is sent exactly the parts that changed since; one from another run is
//! sent everything again.
//!
//! **Publishing runs only while something reads.** Every reader holds a [`Subscription`] while it
//! is there (a page connected, an output switched on); while none is held, the app publishes
//! nothing and the engine costs nothing. A reader that asks once (a page saying hello) asks the
//! app for a fresh publish first. The pace is the app's `remote::state::Cadence`: a change at most
//! every 50 ms, the seldom-changing parts each second, a command's change at once.
//!
//! # For an output
//!
//! An output runs on a thread of its own and takes the state with a [`Listener`]:
//!
//! ```ignore
//! let mut listener = engine.listen(&["now"]);   // counts as a subscriber while it lives
//! loop {
//!     let heard = listener.wait(Duration::from_secs(1));
//!     for (name, json) in &heard.parts { /* the part as published, e.g. "now" */ }
//! }
//! ```
//!
//! [`Listener::wait`] blocks the output's own thread until something new is published (or the time
//! runs out), then gives what changed since the listener last looked: never a queue that grows,
//! only a cursor into what the engine keeps. Nothing an output does can hold up the main thread.

pub mod hub;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hub::{Expect, Expectation, Hub};
use tokio::sync::watch;

/// The show's state as published, and who reads it.
pub struct Engine {
    hub: Mutex<Hub>,
    /// The hub's version after each publish, for readers on the server's runtime.
    versions: watch::Sender<u64>,
    /// A count that goes up with every publish, for outputs waiting on a thread of their own.
    stirred: Mutex<u64>,
    stir: Condvar,
    /// The readers there are now, of every kind.
    subscribers: AtomicUsize,
}

impl Engine {
    /// The engine for one run of the app, under a new epoch.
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
            stirred: Mutex::new(0),
            stir: Condvar::new(),
            subscribers: AtomicUsize::new(0),
        })
    }

    /// The parts as published now (held only as long as the guard lives: never across an await).
    pub fn hub(&self) -> MutexGuard<'_, Hub> {
        self.hub.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Takes the parts as they are now (from the app's main thread). Readers are told when any
    /// changed; true when any did.
    pub fn publish<'a>(&self, parts: impl IntoIterator<Item = (&'a str, String)>) -> bool {
        let version = {
            let mut hub = self.hub();
            if !hub.publish(parts) {
                return false;
            }
            hub.version()
        };
        self.versions.send_replace(version);
        self.wake();
        true
    }

    /// Checks a command's `expect` against the state published.
    pub fn check(&self, expect: &Expect) -> Expectation {
        self.hub().check(expect)
    }

    /// The hub's version after each publish, for a reader on the server's runtime.
    pub fn versions(&self) -> watch::Receiver<u64> {
        self.versions.subscribe()
    }

    /// Counts a reader in for as long as the subscription lives.
    pub fn subscribe(self: &Arc<Self>) -> Subscription {
        self.subscribers.fetch_add(1, Ordering::AcqRel);
        Subscription { engine: self.clone() }
    }

    /// How many readers there are now: the app publishes only while there is one.
    pub fn subscribers(&self) -> usize {
        self.subscribers.load(Ordering::Acquire)
    }

    /// A reader for an output's own thread, given the parts named (all of them with none), from
    /// what is published now on. It counts as a subscriber while it lives.
    #[cfg_attr(not(test), allow(dead_code))] // For the outputs (OSC, files, webhooks), as they come.
    pub fn listen(self: &Arc<Self>, parts: &[&str]) -> Listener {
        Listener {
            subscription: self.subscribe(),
            parts: parts.iter().map(|name| (*name).to_owned()).collect(),
            epoch: String::new(),
            version: 0,
            seen: 0,
        }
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
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.engine.subscribers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// What a [`Listener`] heard since it last looked.
#[cfg_attr(not(test), allow(dead_code))] // For the outputs (OSC, files, webhooks), as they come.
#[derive(Debug, Default)]
pub struct Heard {
    /// The parts asked for that changed, by name, each as published (the first look gives every
    /// one there is; a new epoch gives them all again).
    pub parts: Vec<(String, Arc<str>)>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Heard {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
}

/// An output's reader, on a thread of its own: a cursor into what the engine keeps, never a
/// queue, so a slow output only ever gets the latest.
#[cfg_attr(not(test), allow(dead_code))] // For the outputs (OSC, files, webhooks), as they come.
pub struct Listener {
    subscription: Subscription,
    parts: Vec<String>,
    epoch: String,
    version: u64,
    seen: u64,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Listener {
    /// What changed since the last look, at once (empty when nothing did).
    pub fn take(&mut self) -> Heard {
        let engine = self.subscription.engine.clone();
        self.seen = engine.stirred();
        let hub = engine.hub();
        let changed = hub.since(&self.epoch, self.version).unwrap_or_else(|| hub.all());
        self.epoch = hub.epoch().to_owned();
        self.version = hub.version();
        let parts = changed
            .into_iter()
            .filter(|(name, _)| self.parts.is_empty() || self.parts.iter().any(|wanted| wanted == name))
            .collect();
        Heard { parts }
    }

    /// Waits on this thread, at most `within`, until something is published, then says what
    /// changed (empty when the time ran out first).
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

#[cfg(test)]
mod tests {
    use super::*;

    fn publish(engine: &Engine, parts: &[(&str, &str)]) -> bool {
        engine.publish(parts.iter().map(|(name, json)| (*name, (*json).to_owned())))
    }

    #[test]
    fn readers_are_counted_while_they_are_there() {
        let engine = Engine::with_epoch("e".to_owned());
        assert_eq!(engine.subscribers(), 0);
        let page = engine.subscribe();
        let output = engine.listen(&["now"]);
        assert_eq!(engine.subscribers(), 2);
        drop(page);
        assert_eq!(engine.subscribers(), 1);
        drop(output);
        assert_eq!(engine.subscribers(), 0);
    }

    #[test]
    fn a_listener_gets_the_parts_it_asked_for_once_each_time_they_change() {
        let engine = Engine::with_epoch("e".to_owned());
        publish(&engine, &[("live", "1"), ("now", "{\"song\":null}")]);
        let mut listener = engine.listen(&["now"]);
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
    fn a_listener_waits_on_its_own_thread_until_something_is_published() {
        let engine = Engine::with_epoch("e".to_owned());
        let mut listener = engine.listen(&[]);
        assert!(listener.wait(Duration::from_millis(20)).is_empty(), "nothing published: the time runs out");
        let publisher = engine.clone();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            publish(&publisher, &[("timers", "[]")]);
        });
        let heard = listener.wait(Duration::from_secs(5));
        thread.join().unwrap();
        assert_eq!(heard.parts.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["timers"]);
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
