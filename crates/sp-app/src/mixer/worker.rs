//! The one thread that holds the connection to the desk. It connects, reads every mute and level
//! (sending nothing but gets until it has), then sends the steps it is handed and passes on what
//! the desk says. The window's thread never waits for it ([`super::Connection`]).
//!
//! - **Who holds the connection.** The desk takes one network MIDI connection. A refused
//!   connection, one closed at once, and one taken but never answered each have their own status
//!   and none is "connected": only a desk that has answered a get is.
//! - **Trying again** waits 1 s, then twice as long each time up to 30 s. It goes back to 1 s only
//!   after a connection has held for a while, so SoftPresenter and another program that also
//!   keeps trying don't take the desk from each other every few seconds.
//! - **It sleeps until something comes.** What the desk sends is read on a thread of its own and
//!   handed in with the steps, so the worker wakes for a step, for the desk's bytes, or for a time
//!   it keeps (a read-back, the heartbeat), and never on a clock of its own: left alone with a
//!   desk connected, the two threads wake about once a second between them.
//! - **Nothing is sent later.** Each step carries the connection it was asked on and a time by
//!   which it must go (about a second); one that misses either is dropped and counted, never sent.
//!   Whatever was handed over while there was no connection is dropped as the next one opens.
//! - **After a step, the value it set.** The studio's CQ-18T (18 Dec) takes a value a moment after
//!   it hears it, answers a get sent at once with the value from before, and never says a step it
//!   was sent over MIDI back. So a mute, or an absolute level or pan, is passed on as sent the
//!   moment it is written (for a value the desk has answered for on this connection), and asked
//!   for again a little later ([`Timing::confirm`]). An answer that differs is asked again, a few
//!   times, further apart; only if the last still differs is it said ("not taken") and what the
//!   desk answered kept. The answer to a get sent before the step is passed over, whatever it
//!   says. Nothing is ever sent again.
//! - **The desk's own changes** are passed on as such and never written back: this thread writes
//!   only the steps it is handed and its own gets. One made while a step is being read back ends
//!   the read-back: the engineer's change is the desk's value.
//! - **A trace** of every byte written and read, in hex with the milliseconds since the
//!   connection opened, goes to the log with `SOFTPRESENTER_TRACE_MIXER=1`, for a test on a real
//!   desk.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{Mixer, Param, Reading, State, Strip, Value};
use crate::i18n::t;

/// How the connection stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Not connecting: nothing set up, or disconnected.
    #[default]
    Off,
    Connecting,
    /// Connected, and reading every mute and level; nothing else is sent yet.
    Reading,
    /// SoftPresenter holds the desk's connection, and has read it.
    Connected,
    /// The desk refused the connection.
    Refused,
    /// The desk closed the connection at once: another program holds it.
    Taken,
    /// The desk took the connection but never answered: another program may hold it.
    Silent,
    /// Nothing answers at the address.
    Unreachable,
    /// A connection that worked was lost.
    Lost,
}

impl Status {
    /// One word, for the command line's JSON and the live values.
    pub fn word(self) -> &'static str {
        match self {
            Status::Off => "off",
            Status::Connecting => "connecting",
            Status::Reading => "reading",
            Status::Connected => "connected",
            Status::Refused => "refused",
            Status::Taken => "taken",
            Status::Silent => "silent",
            Status::Unreachable => "unreachable",
            Status::Lost => "lost",
        }
    }

    /// Whether SoftPresenter holds the desk's connection and has read it: steps are sent.
    pub fn holds(self) -> bool {
        self == Status::Connected
    }

    /// In English, for the command line.
    pub fn english(self) -> &'static str {
        match self {
            Status::Off => "Not connected.",
            Status::Connecting => "Connecting to the mixer.",
            Status::Reading => "Connected; reading every mute and level before anything is sent.",
            Status::Connected => "Connected: SoftPresenter holds the mixer's control connection.",
            Status::Refused => {
                "The mixer refused the connection: another program may hold its only control connection (Companion's CQ module, or MIDI Control), or the address is wrong. Trying again."
            }
            Status::Taken => {
                "The mixer closed the connection at once: another program holds its only control connection (Companion's CQ module, or MIDI Control). Turn that program's connection off; trying again."
            }
            Status::Silent => {
                "The mixer took the connection but doesn't answer: another program may hold its only control connection. Trying again."
            }
            Status::Unreachable => "No mixer answers at that address. Trying again.",
            Status::Lost => "The connection to the mixer was lost. Trying again.",
        }
    }

    /// In the window's language.
    pub fn said(self) -> &'static str {
        match self {
            Status::Off => t("integrations.mixer.status.off", "Not connected."),
            Status::Connecting => t("integrations.mixer.status.connecting", "Connecting to the mixer."),
            Status::Reading => t(
                "integrations.mixer.status.reading",
                "Connected; reading every mute and level before anything is sent.",
            ),
            Status::Connected => t(
                "integrations.mixer.status.connected",
                "Connected: SoftPresenter holds the mixer's control connection.",
            ),
            Status::Refused => t(
                "integrations.mixer.status.refused",
                "The mixer refused the connection. Another program may hold its only control connection, or the address is wrong. Trying again.",
            ),
            Status::Taken => t(
                "integrations.mixer.status.taken",
                "Another program holds the mixer's only control connection, such as Companion. Turn its connection off; trying again.",
            ),
            Status::Silent => t(
                "integrations.mixer.status.silent",
                "The mixer took the connection but doesn't answer: another program may hold it. Trying again.",
            ),
            Status::Unreachable => {
                t("integrations.mixer.status.unreachable", "No mixer answers at that address. Trying again.")
            }
            Status::Lost => t("integrations.mixer.status.lost", "The connection to the mixer was lost. Trying again."),
        }
    }
}

/// Who a value the desk said came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// An answer to a get SoftPresenter sent.
    Answer,
    /// The desk saying back a step SoftPresenter sent a moment ago.
    Us,
    /// A change made on the desk, or in an app connected to it.
    Desk,
}

/// What the worker tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    /// How the connection stands now; `epoch` counts connections, so a step is sent only on the
    /// one it was asked on.
    Status {
        status: Status,
        epoch: u64,
    },
    /// Every mute and level read, as a connection opens: the whole state.
    Snapshot(State),
    /// A value the desk said: `raw` is its 14 bits as sent, `value` what they mean.
    Value {
        param: Param,
        raw: u16,
        value: Value,
        by: By,
    },
    Scene(u16),
    /// The desk answered a step's read-back with another value.
    NotTaken(Param),
    /// The desk didn't answer a step's read-back in time.
    NoAnswer(Param),
    /// Steps dropped, never sent: there was no connection, or they couldn't go in time.
    Dropped(usize),
}

/// The waits the worker keeps. Tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub connect: Duration,
    /// How long a get waits for its answer while a connection is being read.
    pub answer: Duration,
    /// The pause between gets while a connection is being read.
    pub pace: Duration,
    pub first_wait: Duration,
    pub longest_wait: Duration,
    /// How long a connection must hold before trying again starts from the first wait again.
    pub stable: Duration,
    /// How long a step may wait to be sent before it is dropped.
    pub deadline: Duration,
    /// How long a read-back's get may wait for its answer.
    pub check: Duration,
    /// The waits before a step's read-backs: the first counted from the step, each next one from
    /// the answer before it that differed. None: a step isn't read back.
    pub confirm: &'static [Duration],
    /// A get sent this often while nothing else is, to find a dead connection.
    pub heartbeat: Option<Duration>,
    /// How long the desk may say nothing before the connection counts as lost.
    pub silent: Option<Duration>,
}

impl Timing {
    /// For a real desk. The read-backs come about 0.25, 1, 3 and 7 s after a step: on 18 Dec the
    /// studio's desk answered a get sent at once with the value from before the step, and one sent
    /// six seconds after it with the new one.
    pub const DESK: Timing = Timing {
        connect: Duration::from_secs(3),
        answer: Duration::from_millis(500),
        pace: Duration::from_millis(20),
        first_wait: Duration::from_secs(1),
        longest_wait: Duration::from_secs(30),
        stable: Duration::from_secs(60),
        deadline: Duration::from_secs(1),
        check: Duration::from_millis(500),
        confirm: &[
            Duration::from_millis(250),
            Duration::from_millis(750),
            Duration::from_secs(2),
            Duration::from_secs(4),
        ],
        heartbeat: Some(Duration::from_secs(5)),
        silent: Some(Duration::from_secs(16)),
    };
}

/// How long the thread reading the desk waits before it looks whether its connection has ended.
/// Where the system allows, it is woken at once when it has (the connection is shut down).
const READ_WAKE: Duration = Duration::from_secs(1);

/// How long one write to the desk may take before the connection counts as lost.
const WRITE_WAIT: Duration = Duration::from_secs(2);

/// A step handed to the worker.
pub(super) struct Job {
    /// The connection it was asked on.
    pub epoch: u64,
    /// When it must be sent by.
    pub by: Instant,
    pub bytes: Vec<u8>,
    /// The value it leaves, to read back.
    pub check: Option<(Param, u16)>,
}

/// What the worker is handed: a step, what the desk sent (read on a thread of its own), or the
/// word to stop. It sleeps until one of them, or a time it keeps, comes.
pub(super) enum Input {
    Job(Job),
    /// Bytes read on the connection counted `epoch`.
    Bytes {
        epoch: u64,
        bytes: Vec<u8>,
    },
    /// That connection was closed, or failed.
    Closed {
        epoch: u64,
    },
    /// Let go of the desk and end (sent as the mixer is dropped, after `stop` is set).
    Stop,
}

/// The worker's channels.
pub(super) struct Wires {
    pub inputs: Receiver<Input>,
    /// For the thread that reads the desk: what it reads goes in beside the steps.
    pub feed: Sender<Input>,
    pub heard: Sender<Heard>,
    pub stop: Arc<AtomicBool>,
    /// How many times the worker and the thread reading the desk have woken, in all.
    pub wakes: Arc<AtomicU64>,
}

/// Where to connect.
#[derive(Clone, Debug)]
pub(super) struct Target {
    pub host: String,
    pub port: u16,
}

/// What ended a try.
enum Ended {
    Stopped,
    As(Status),
}

/// Runs until `stop` is set: connects, reads, sends, and tries again when the connection fails.
pub(super) fn run(target: Target, mut mixer: Box<dyn Mixer>, timing: Timing, wires: Wires) {
    let trace = std::env::var_os("SOFTPRESENTER_TRACE_MIXER").is_some();
    let say = |status: Status, epoch: u64| {
        let _ = wires.heard.send(Heard::Status { status, epoch });
    };
    let mut epoch = 0;
    let mut wait = timing.first_wait;
    while !wires.stop.load(Ordering::SeqCst) {
        say(Status::Connecting, epoch);
        let status = match open(&target, timing.connect) {
            Err(status) => status,
            Ok(stream) => {
                epoch += 1;
                // Nothing read on another connection is kept into this one.
                mixer.forget();
                let opened = Instant::now();
                let session = Session {
                    stream,
                    epoch,
                    mixer: mixer.as_mut(),
                    timing,
                    wires: &wires,
                    trace,
                    opened,
                    known: HashSet::new(),
                };
                let ended = session.run();
                if opened.elapsed() >= timing.stable {
                    wait = timing.first_wait;
                }
                match ended {
                    Ended::Stopped => break,
                    Ended::As(status) => status,
                }
            }
        };
        if wires.stop.load(Ordering::SeqCst) {
            break;
        }
        crate::applog::event("mixer", &format!("{}; trying again in {} s", status.word(), wait.as_secs_f32()));
        say(status, epoch);
        // Wait, dropping whatever is handed over meanwhile.
        let until = Instant::now() + wait;
        while !wires.stop.load(Ordering::SeqCst) {
            let left = until.saturating_duration_since(Instant::now());
            let got = wires.inputs.recv_timeout(left);
            wires.wakes.fetch_add(1, Ordering::Relaxed);
            match got {
                Ok(Input::Job(_)) => {
                    let _ = wires.heard.send(Heard::Dropped(1));
                }
                // Stop is set before it is sent: the loop's own test ends it.
                Ok(Input::Stop) => {}
                // What a connection already ended read, or its closing.
                Ok(Input::Bytes { .. } | Input::Closed { .. }) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        wait = (wait * 2).min(timing.longest_wait);
    }
    drop_waiting(&wires);
    say(Status::Off, epoch);
}

/// Connects to the first address the host has on the studio's network. A name is looked up here,
/// on the worker, and an address it gives outside the studio's network is never connected to.
fn open(target: &Target, timeout: Duration) -> Result<TcpStream, Status> {
    let addresses: Vec<SocketAddr> = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|_| Status::Unreachable)?
        .filter(|address| super::store::local(address.ip()))
        .collect();
    let mut status = Status::Unreachable;
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) if error.kind() == ErrorKind::ConnectionRefused => status = Status::Refused,
            Err(_) => {}
        }
    }
    Err(status)
}

/// Drops every step handed over and not sent, counting them, and what a connection already ended
/// read.
fn drop_waiting(wires: &Wires) {
    let dropped = wires.inputs.try_iter().filter(|input| matches!(input, Input::Job(_))).count();
    if dropped > 0 {
        let _ = wires.heard.send(Heard::Dropped(dropped));
    }
}

/// Bytes as hex, for the trace.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// One connection, from opening to its end.
struct Session<'a> {
    stream: TcpStream,
    epoch: u64,
    mixer: &'a mut dyn Mixer,
    timing: Timing,
    wires: &'a Wires,
    trace: bool,
    opened: Instant,
    /// The values the desk has said on this connection.
    known: HashSet<Param>,
}

/// A get sent and not yet answered.
struct Ask {
    at: Instant,
    /// Sent before a step on the same value: its answer may be from before the step, and is
    /// passed over.
    stale: bool,
}

/// A step being read back.
struct Pending {
    /// The value it set, as the desk will answer it.
    wanted: u16,
    /// Which read-back this is (into [`Timing::confirm`]).
    round: usize,
    /// When its get is to go.
    ask_at: Option<Instant>,
    /// When its get, sent, must have been answered by.
    answer_by: Option<Instant>,
}

impl Session<'_> {
    fn run(mut self) -> Ended {
        if self.stream.set_nodelay(true).is_err() || self.stream.set_write_timeout(Some(WRITE_WAIT)).is_err() {
            return Ended::As(Status::Lost);
        }
        // Anything handed over before this connection is never sent on it. Dropped before the
        // reading thread starts, so this connection's first bytes, or its closing, are kept.
        drop_waiting(self.wires);
        let Ok((reader, done)) = self.read_on_its_own() else { return Ended::As(Status::Lost) };
        let ended = self.talk();
        // The reading thread ends: told, and woken by the connection's end where the system
        // wakes a read for it (otherwise within READ_WAKE).
        done.store(true, Ordering::SeqCst);
        let _ = self.stream.shutdown(Shutdown::Both);
        let _ = reader.join();
        ended
    }

    /// Starts the thread that reads what the desk sends and hands it to the worker.
    fn read_on_its_own(&self) -> std::io::Result<(JoinHandle<()>, Arc<AtomicBool>)> {
        let mut stream = self.stream.try_clone()?;
        stream.set_read_timeout(Some(READ_WAKE))?;
        let done = Arc::new(AtomicBool::new(false));
        let (feed, epoch, wakes, ended) = (self.wires.feed.clone(), self.epoch, self.wires.wakes.clone(), done.clone());
        let thread = std::thread::Builder::new().name("mixer-read".to_owned()).spawn(move || {
            let mut buffer = [0u8; 4096];
            while !ended.load(Ordering::SeqCst) {
                let got = stream.read(&mut buffer);
                wakes.fetch_add(1, Ordering::Relaxed);
                match got {
                    Ok(0) => break,
                    Ok(n) => {
                        if feed.send(Input::Bytes { epoch, bytes: buffer[..n].to_vec() }).is_err() {
                            return;
                        }
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                        ) => {}
                    Err(_) => break,
                }
            }
            let _ = feed.send(Input::Closed { epoch });
        })?;
        Ok((thread, done))
    }

    /// The next thing handed in, waiting at most until `until` (`None`: time is up). Stop comes
    /// as soon as it is set, whatever is waiting.
    fn next(&self, until: Option<Instant>) -> Option<Input> {
        if self.wires.stop.load(Ordering::SeqCst) {
            return Some(Input::Stop);
        }
        let got = match until {
            Some(until) => self.wires.inputs.recv_timeout(until.saturating_duration_since(Instant::now())),
            None => self.wires.inputs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        self.wires.wakes.fetch_add(1, Ordering::Relaxed);
        match got {
            Ok(input) => Some(input),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Input::Stop),
        }
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.trace {
            let at = self.opened.elapsed().as_millis();
            crate::applog::event("mixer", &format!("trace {at} ms sent {}", hex(bytes)));
        }
        self.stream.write_all(bytes)
    }

    /// Reads what the desk sent: what it said, noting each value it has answered for.
    fn take_in(&mut self, bytes: &[u8]) -> Vec<Reading> {
        if self.trace {
            let at = self.opened.elapsed().as_millis();
            crate::applog::event("mixer", &format!("trace {at} ms read {}", hex(bytes)));
        }
        let readings = self.mixer.read(bytes);
        for reading in &readings {
            if let Reading::Value { param, .. } = reading {
                self.known.insert(*param);
            }
        }
        readings
    }

    fn say(&self, heard: Heard) {
        let _ = self.wires.heard.send(heard);
    }

    /// Reads every mute and level, sending nothing but gets, one at a time; then sends what it is
    /// handed until the connection ends.
    fn talk(&mut self) -> Ended {
        self.say(Heard::Status { status: Status::Reading, epoch: self.epoch });
        let asked = self.mixer.everything();
        let mut answered = 0;
        for param in asked.iter().copied() {
            let Some(get) = self.mixer.get(param) else { continue };
            if self.write(&get).is_err() {
                return Ended::As(if answered == 0 { Status::Taken } else { Status::Lost });
            }
            let until = Instant::now() + self.timing.answer;
            let mut got = false;
            while !got {
                match self.next(Some(until)) {
                    None => break,
                    Some(Input::Stop) => return Ended::Stopped,
                    Some(Input::Job(_)) => self.say(Heard::Dropped(1)),
                    Some(Input::Bytes { epoch, bytes }) if epoch == self.epoch => {
                        got = self
                            .take_in(&bytes)
                            .iter()
                            .any(|reading| matches!(reading, Reading::Value { param: said, .. } if *said == param));
                    }
                    Some(Input::Closed { epoch }) if epoch == self.epoch => {
                        return Ended::As(if answered == 0 { Status::Taken } else { Status::Lost });
                    }
                    Some(Input::Bytes { .. } | Input::Closed { .. }) => {}
                }
            }
            if got {
                answered += 1;
            } else if answered == 0 {
                // It took the connection, but doesn't answer this one.
                return Ended::As(Status::Silent);
            }
            if !self.timing.pace.is_zero() {
                std::thread::sleep(self.timing.pace);
            }
        }
        crate::applog::event("mixer", &format!("connected; read {answered} of {} values", asked.len()));
        self.say(Heard::Snapshot(self.mixer.state().clone()));
        self.say(Heard::Status { status: Status::Connected, epoch: self.epoch });
        self.live()
    }

    /// Sends what it is handed, and passes on what the desk says, until the connection ends.
    fn live(&mut self) -> Ended {
        let confirm = self.timing.confirm;
        // Gets sent and not yet answered, oldest first (the desk answers in turn).
        let mut asked: HashMap<Param, VecDeque<Ask>> = HashMap::new();
        // Steps being read back.
        let mut pending: HashMap<Param, Pending> = HashMap::new();
        // Steps sent in the last second, to know the desk saying one back (a desk that does).
        let mut sent: Vec<(Param, u16, Instant)> = Vec::new();
        let mut last_heard = Instant::now();
        let mut last_sent = Instant::now();
        loop {
            let now = Instant::now();
            // Read-backs due.
            let due: Vec<Param> =
                pending.iter().filter(|(_, step)| step.ask_at.is_some_and(|at| at <= now)).map(|(p, _)| *p).collect();
            for param in due {
                let Some(get) = self.mixer.get(param) else {
                    pending.remove(&param);
                    continue;
                };
                if self.write(&get).is_err() {
                    return Ended::As(Status::Lost);
                }
                last_sent = now;
                if let Some(step) = pending.get_mut(&param) {
                    step.ask_at = None;
                    step.answer_by = Some(now + self.timing.check);
                    asked.entry(param).or_default().push_back(Ask { at: now, stale: false });
                }
            }
            // Read-backs not answered in time: asked again, until the last.
            let mut unanswered = Vec::new();
            pending.retain(|param, step| {
                if !step.answer_by.is_some_and(|by| by <= now) {
                    return true;
                }
                step.answer_by = None;
                if step.round + 1 < confirm.len() {
                    step.round += 1;
                    step.ask_at = Some(now + confirm[step.round]);
                    return true;
                }
                unanswered.push(*param);
                false
            });
            for param in unanswered {
                self.say(Heard::NoAnswer(param));
            }
            if let Some(every) = self.timing.heartbeat
                && now.saturating_duration_since(last_sent) >= every
            {
                let param = Param::Mute(Strip::Main);
                if let Some(get) = self.mixer.get(param) {
                    if self.write(&get).is_err() {
                        return Ended::As(Status::Lost);
                    }
                    asked.entry(param).or_default().push_back(Ask { at: now, stale: false });
                }
                last_sent = now;
            }
            if let Some(silent) = self.timing.silent
                && now.saturating_duration_since(last_heard) >= silent
            {
                return Ended::As(Status::Lost);
            }
            // A get never answered is forgotten after a while (a strip that never answers).
            for waiting in asked.values_mut() {
                while waiting.front().is_some_and(|ask| now.saturating_duration_since(ask.at) >= self.timing.answer * 4)
                {
                    waiting.pop_front();
                }
            }
            asked.retain(|_, waiting| !waiting.is_empty());
            sent.retain(|(_, _, at)| now.saturating_duration_since(*at) < Duration::from_secs(1));

            // Sleep until a step or the desk's bytes come, or the next of the times kept.
            let wake = pending
                .values()
                .flat_map(|step| [step.ask_at, step.answer_by])
                .flatten()
                .chain(self.timing.heartbeat.map(|every| last_sent + every))
                .chain(self.timing.silent.map(|silent| last_heard + silent))
                .min();
            let Some(first) = self.next(wake) else { continue };
            let mut late = 0;
            for input in std::iter::once(first).chain(self.wires.inputs.try_iter().collect::<Vec<_>>()) {
                match input {
                    Input::Stop => return Ended::Stopped,
                    Input::Closed { epoch } if epoch == self.epoch => return Ended::As(Status::Lost),
                    Input::Job(job) => {
                        let now = Instant::now();
                        if job.epoch != self.epoch || now > job.by {
                            late += 1;
                            continue;
                        }
                        // One step's bytes in one write, never split or mixed with another's.
                        if self.write(&job.bytes).is_err() {
                            return Ended::As(Status::Lost);
                        }
                        last_sent = now;
                        let Some((param, wanted)) = job.check else { continue };
                        // A get already sent for this value may be answered from before the step.
                        for ask in asked.get_mut(&param).into_iter().flatten() {
                            ask.stale = true;
                        }
                        sent.push((param, wanted, now));
                        // What was sent is what the desk has now, as far as anyone can know until
                        // it is read back (only for a value it has answered for).
                        if self.known.contains(&param) {
                            let value = self.mixer.meaning(param, wanted);
                            self.say(Heard::Value { param, raw: wanted, value, by: By::Us });
                        }
                        match confirm.first() {
                            Some(wait) => {
                                pending.insert(
                                    param,
                                    Pending { wanted, round: 0, ask_at: Some(now + *wait), answer_by: None },
                                );
                            }
                            None => {
                                pending.remove(&param);
                            }
                        }
                    }
                    Input::Bytes { epoch, bytes } if epoch == self.epoch => {
                        let now = Instant::now();
                        last_heard = now;
                        for reading in self.take_in(&bytes) {
                            let (param, raw, value) = match reading {
                                Reading::Value { param, raw, value } => (param, raw, value),
                                Reading::Scene(number) => {
                                    self.say(Heard::Scene(number));
                                    continue;
                                }
                            };
                            let ask = asked.get_mut(&param).and_then(VecDeque::pop_front);
                            let mut not_taken = false;
                            let by = match ask {
                                // An answer to a get sent before a step on it: maybe from before.
                                Some(Ask { stale: true, .. }) => continue,
                                Some(_) => {
                                    if let Some(step) = pending.get_mut(&param) {
                                        if close(param, raw, step.wanted) {
                                            pending.remove(&param);
                                        } else if step.answer_by.is_some() {
                                            // The read-back differs: the desk may not have taken
                                            // the step yet. Asked again, later; what was sent is
                                            // still what is shown, until the last read-back.
                                            step.answer_by = None;
                                            if step.round + 1 < confirm.len() {
                                                step.round += 1;
                                                step.ask_at = Some(now + confirm[step.round]);
                                                continue;
                                            }
                                            pending.remove(&param);
                                            not_taken = true;
                                        } else {
                                            // A read-back's answer that differs and came after its
                                            // round ended: the next round is asked already.
                                            continue;
                                        }
                                    }
                                    By::Answer
                                }
                                None if sent
                                    .iter()
                                    .any(|&(at, wanted, _)| at == param && close(param, raw, wanted)) =>
                                {
                                    By::Us
                                }
                                None => {
                                    // Changed on the desk: that is its value now.
                                    pending.remove(&param);
                                    By::Desk
                                }
                            };
                            self.say(Heard::Value { param, raw, value, by });
                            // Said after the desk's value, so the window has it by then.
                            if not_taken {
                                self.say(Heard::NotTaken(param));
                            }
                        }
                    }
                    // What a connection already ended read, or its closing.
                    Input::Bytes { .. } | Input::Closed { .. } => {}
                }
            }
            if late > 0 {
                self.say(Heard::Dropped(late));
            }
        }
    }
}

/// Whether a value the desk said is the one sent: a mute exactly, a level or pan within half a
/// coarse step (the desk may round).
fn close(param: Param, said: u16, wanted: u16) -> bool {
    match param {
        Param::Mute(_) => said == wanted,
        Param::Level(_) | Param::Pan(_) => said.abs_diff(wanted) <= 64,
    }
}
