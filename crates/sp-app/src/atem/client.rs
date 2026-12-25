//! The connection's own thread: a UDP socket and a [`Session`], and nothing else waits on it.
//! The window's thread only hands it actions and reads what it last knew, so a slow or missing
//! switcher never holds up a slide or the screens.
//!
//! - It talks to one address only (the socket is connected to it, so nothing from anywhere else
//!   is read).
//! - Every command it sends goes through [`action::may_send`], here and nowhere else.
//! - Events are worked out by comparing: nothing while the state is first read, and after a
//!   reconnect only what truly differs from before, so a blip on the network never looks like a
//!   camera change.
//! - The socket never waits: what has come is read, then the thread sleeps on its queue for at
//!   most [`LOOK_EVERY`], so an action wakes it at once. The system's own limit on a read
//!   (`SO_RCVTIMEO`) isn't used: on Windows a read that has reached it may still be finished by
//!   the system afterwards, into memory the thread uses for something else by then. (Shown on
//!   25 Dec 2026: the thread crashed in about 3 of 100 test runs.)
//! - Its log lines name the address, the model and the reason for a change, never a packet's
//!   bytes.

use std::net::{SocketAddr, UdpSocket};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::action::{self, Action, Switches};
use super::session::{Out, Session, Timing};
use super::state::{self, AtemState, Event, RecordState, StreamState};
use super::wire;

/// How long the thread sleeps before it looks at the socket again.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// The most datagrams read before the actions and the clocks have their turn.
const MOST_AT_ONCE: usize = 64;

/// How the connection stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Saying hello, or waiting to say it again.
    #[default]
    Connecting,
    /// Accepted, and reading the switcher's state.
    Reading,
    Connected,
    /// The switcher has no room for another client; it is asked again after a long wait.
    Refused,
}

/// What the window's thread reads.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub status: Status,
    /// The switcher's state as last read (kept while the connection is being tried again).
    pub state: AtemState,
}

/// Where the thread's log lines go.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

enum Do {
    Act(Action),
    Switches(Switches),
    /// Any command at all, to prove the gate stops it.
    #[cfg(test)]
    Raw([u8; 4], Vec<u8>),
}

/// A running connection. Dropping it says goodbye to the switcher.
pub struct Client {
    to: Sender<Do>,
    known: Arc<Mutex<Known>>,
    events: Receiver<Event>,
    quit: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn locked(known: &Mutex<Known>) -> std::sync::MutexGuard<'_, Known> {
    known.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Client {
    /// Starts talking to the switcher at `address`. The error is the system's, when no socket
    /// could be opened.
    pub fn start(address: SocketAddr, switches: Switches, timing: Timing, log: Log) -> std::io::Result<Client> {
        let bind: SocketAddr = if address.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
        let socket = UdpSocket::bind(bind)?;
        socket.connect(address)?;
        socket.set_nonblocking(true)?;
        let (to, from) = std::sync::mpsc::channel();
        let (events_to, events) = std::sync::mpsc::channel();
        let known = Arc::new(Mutex::new(Known::default()));
        let quit = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker = Worker {
            socket,
            session: Session::new(timing, seed(), Instant::now()),
            switches,
            from,
            events: events_to,
            known: known.clone(),
            quit: quit.clone(),
            log,
            reading: None,
            before: None,
            asked: Instant::now(),
        };
        let thread = std::thread::Builder::new().name("atem".to_owned()).spawn(move || worker.run())?;
        Ok(Client { to, known, events, quit, thread: Some(thread) })
    }

    pub fn known(&self) -> Known {
        locked(&self.known).clone()
    }

    pub fn status(&self) -> Status {
        locked(&self.known).status
    }

    /// What changed since this was last asked.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// The switches changed.
    pub fn set_switches(&self, switches: Switches) {
        let _ = self.to.send(Do::Switches(switches));
    }

    /// Hands an action to the thread, which sends it if its switch is on. Whether it may be
    /// done now is the caller's to check first ([`Action::refusal`]).
    pub fn act(&self, action: Action) {
        let _ = self.to.send(Do::Act(action));
    }

    #[cfg(test)]
    pub fn raw(&self, name: [u8; 4], body: Vec<u8>) {
        let _ = self.to.send(Do::Raw(name, body));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.quit.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            crate::gear::let_end(thread);
        }
    }
}

/// A number for the first hello's id that differs from run to run.
fn seed() -> u16 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u16
}

struct Worker {
    socket: UdpSocket,
    session: Session,
    switches: Switches,
    from: Receiver<Do>,
    events: Sender<Event>,
    known: Arc<Mutex<Known>>,
    quit: Arc<std::sync::atomic::AtomicBool>,
    log: Log,
    /// The state being read after a hello, until the switcher says it is complete.
    reading: Option<AtemState>,
    /// The state before the connection was lost, to compare the next one with.
    before: Option<AtemState>,
    /// When the durations were last asked for.
    asked: Instant,
}

impl Worker {
    fn run(mut self) {
        let mut datagram = [0u8; 2048];
        loop {
            if self.quit.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            for _ in 0..MOST_AT_ONCE {
                // An error is nothing waiting, or nobody at the address (the system says so on
                // some): the hellos go on, at their own pace.
                let Ok(length) = self.socket.recv(&mut datagram) else { break };
                let out = self.session.received(&datagram[..length], Instant::now());
                self.took(out);
            }
            while let Ok(what) = self.from.try_recv() {
                self.does(what);
            }
            let now = Instant::now();
            let out = self.session.tick(now);
            self.took(out);
            self.ask_durations(now);
            self.flush();
            match self.from.recv_timeout(LOOK_EVERY) {
                Ok(what) => {
                    self.does(what);
                    self.flush();
                }
                Err(RecvTimeoutError::Timeout) => {}
                // Let go of.
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.session.goodbye();
        self.flush();
        (self.log)("said goodbye");
    }

    fn does(&mut self, what: Do) {
        match what {
            Do::Act(action) => {
                // Encoded from the state as it is now: an input's sound names its channels as
                // the switcher last said them.
                let commands = action.encode(&locked(&self.known).state);
                let mut sent = false;
                for (name, body) in commands {
                    sent |= self.command(&name, &body);
                }
                if sent {
                    (self.log)(&format!("sent: {}", action.switch().word()));
                }
            }
            Do::Switches(switches) => self.switches = switches,
            #[cfg(test)]
            Do::Raw(name, body) => {
                self.command(&name, &body);
            }
        }
    }

    fn flush(&mut self) {
        for datagram in self.session.take_datagrams() {
            let _ = self.socket.send(&datagram);
        }
    }

    /// The one place a command is put on the wire: only what the gate passes, and only while
    /// the switcher's state is known.
    fn command(&mut self, name: &[u8; 4], body: &[u8]) -> bool {
        if !action::may_send(name, &self.switches) || locked(&self.known).status != Status::Connected {
            return false;
        }
        self.session.send(&wire::command(name, body), Instant::now())
    }

    /// While streaming or recording, how long for is asked once a second: the switcher says it
    /// only when asked.
    fn ask_durations(&mut self, now: Instant) {
        if now.saturating_duration_since(self.asked) < Duration::from_secs(1) {
            return;
        }
        self.asked = now;
        let (streaming, recording) = {
            let known = locked(&self.known);
            (
                known.state.streaming.as_ref().is_some_and(|streaming| streaming.state == StreamState::Streaming),
                known.state.recording.as_ref().is_some_and(|recording| recording.state == RecordState::Recording),
            )
        };
        if streaming {
            self.command(b"SRDR", &[]);
        }
        if recording {
            self.command(b"RMDR", &[]);
        }
    }

    fn took(&mut self, out: Vec<Out>) {
        for out in out {
            match out {
                Out::Opened => {
                    self.reading = Some(AtemState::default());
                    locked(&self.known).status = Status::Reading;
                }
                Out::Refused => {
                    if locked(&self.known).status != Status::Refused {
                        (self.log)("the switcher has no room for another client; asking again later");
                    }
                    locked(&self.known).status = Status::Refused;
                }
                Out::Lost(why) => {
                    self.reading = None;
                    let was = std::mem::replace(&mut locked(&self.known).status, Status::Connecting);
                    if was == Status::Connected {
                        self.before = Some(locked(&self.known).state.clone());
                        (self.log)(&format!("connection lost ({why:?}); connecting again"));
                        let _ = self.events.send(Event::Disconnected);
                    }
                }
                Out::Commands(payload) => self.commands(&payload),
            }
        }
    }

    fn commands(&mut self, payload: &[u8]) {
        if let Some(reading) = &mut self.reading {
            let mut complete = false;
            for (name, body) in wire::commands(payload) {
                complete |= &name == b"InCm";
                reading.apply(name, body);
            }
            if complete {
                let state = self.reading.take().unwrap_or_default();
                let version = state.version.map_or_else(|| "?".to_owned(), |(major, minor)| format!("{major}.{minor}"));
                (self.log)(&format!("connected: {} (protocol {version})", state.product));
                let changed = self.before.take().map(|before| state::changes(&before, &state)).unwrap_or_default();
                {
                    let mut known = locked(&self.known);
                    known.state = state;
                    known.status = Status::Connected;
                }
                let _ = self.events.send(Event::Connected);
                for event in changed {
                    let _ = self.events.send(event);
                }
            }
            return;
        }
        let mut known = locked(&self.known);
        if known.status != Status::Connected {
            return;
        }
        let mut next = known.state.clone();
        let mut read = false;
        for (name, body) in wire::commands(payload) {
            read |= next.apply(name, body);
        }
        if !read || next == known.state {
            return;
        }
        let changed = state::changes(&known.state, &next);
        known.state = next;
        drop(known);
        for event in changed {
            let _ = self.events.send(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letting go of the switcher never waits for its thread to be done with something slow.
    #[test]
    fn a_thread_that_is_slow_to_end_is_not_waited_for() {
        let (let_go, busy) = std::sync::mpsc::channel::<()>();
        let quit = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let client = Client {
            to: std::sync::mpsc::channel().0,
            known: Arc::default(),
            events: std::sync::mpsc::channel().1,
            quit: quit.clone(),
            thread: Some(std::thread::spawn(move || {
                let _ = busy.recv_timeout(Duration::from_secs(5));
            })),
        };
        let asked = Instant::now();
        drop(client);
        assert!(asked.elapsed() < Duration::from_secs(1), "waited {:?}", asked.elapsed());
        assert!(quit.load(std::sync::atomic::Ordering::Relaxed), "it is told to end");
        let _ = let_go.send(());
    }
}
