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
//! - **Nothing is sent later.** Each step carries the connection it was asked on and a time by
//!   which it must go (about a second); one that misses either is dropped and counted, never sent.
//!   Whatever was handed over while there was no connection is dropped as the next one opens.
//! - **Read-back.** After a mute or an absolute level or pan, the value is asked for again; an
//!   answer that differs, or none within half a second, is said. Nothing is ever sent again.
//! - **The desk's own changes** are passed on as such and never written back: this thread writes
//!   only the steps it is handed and its own gets.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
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
    /// How long a read waits before the thread looks for steps to send.
    pub tick: Duration,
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
    /// How long a step's read-back may take.
    pub check: Duration,
    /// A get sent this often while nothing else is, to find a dead connection.
    pub heartbeat: Option<Duration>,
    /// How long the desk may say nothing before the connection counts as lost.
    pub silent: Option<Duration>,
}

impl Timing {
    /// For a real desk.
    pub const DESK: Timing = Timing {
        connect: Duration::from_secs(3),
        tick: Duration::from_millis(10),
        answer: Duration::from_millis(500),
        pace: Duration::from_millis(20),
        first_wait: Duration::from_secs(1),
        longest_wait: Duration::from_secs(30),
        stable: Duration::from_secs(60),
        deadline: Duration::from_secs(1),
        check: Duration::from_millis(500),
        heartbeat: Some(Duration::from_secs(5)),
        silent: Some(Duration::from_secs(16)),
    };
}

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
pub(super) fn run(
    target: Target,
    mut mixer: Box<dyn Mixer>,
    timing: Timing,
    jobs: Receiver<Job>,
    heard: Sender<Heard>,
    stop: Arc<AtomicBool>,
) {
    let say = |heard: &Sender<Heard>, status: Status, epoch: u64| {
        let _ = heard.send(Heard::Status { status, epoch });
    };
    let mut epoch = 0;
    let mut wait = timing.first_wait;
    while !stop.load(Ordering::SeqCst) {
        say(&heard, Status::Connecting, epoch);
        let status = match open(&target, timing.connect) {
            Err(status) => status,
            Ok(stream) => {
                epoch += 1;
                let opened = Instant::now();
                let ended =
                    Session { stream, epoch, mixer: mixer.as_mut(), timing, jobs: &jobs, heard: &heard, stop: &stop }
                        .run();
                if opened.elapsed() >= timing.stable {
                    wait = timing.first_wait;
                }
                match ended {
                    Ended::Stopped => break,
                    Ended::As(status) => status,
                }
            }
        };
        if stop.load(Ordering::SeqCst) {
            break;
        }
        crate::applog::event("mixer", &format!("{}; trying again in {} s", status.word(), wait.as_secs_f32()));
        say(&heard, status, epoch);
        // Wait, dropping whatever is handed over meanwhile.
        let until = Instant::now() + wait;
        while Instant::now() < until && !stop.load(Ordering::SeqCst) {
            drop_all(&jobs, &heard);
            std::thread::sleep(timing.tick.min(until.saturating_duration_since(Instant::now())));
        }
        wait = (wait * 2).min(timing.longest_wait);
    }
    drop_all(&jobs, &heard);
    say(&heard, Status::Off, epoch);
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

/// Drops every step handed over, counting them.
fn drop_all(jobs: &Receiver<Job>, heard: &Sender<Heard>) {
    let dropped = jobs.try_iter().count();
    if dropped > 0 {
        let _ = heard.send(Heard::Dropped(dropped));
    }
}

/// One connection, from opening to its end.
struct Session<'a> {
    stream: TcpStream,
    epoch: u64,
    mixer: &'a mut dyn Mixer,
    timing: Timing,
    jobs: &'a Receiver<Job>,
    heard: &'a Sender<Heard>,
    stop: &'a AtomicBool,
}

/// What a read found.
enum Got {
    Bytes(usize),
    Nothing,
    Closed,
}

impl Session<'_> {
    fn run(mut self) -> Ended {
        if self.stream.set_nodelay(true).is_err() || self.stream.set_read_timeout(Some(self.timing.tick)).is_err() {
            return Ended::As(Status::Lost);
        }
        // Anything handed over before this connection is never sent on it.
        drop_all(self.jobs, self.heard);
        let _ = self.heard.send(Heard::Status { status: Status::Reading, epoch: self.epoch });
        let mut buffer = [0u8; 4096];
        // Read every mute and level, sending nothing but gets, one at a time.
        let asked = self.mixer.everything();
        let mut answered = 0;
        for param in asked.iter().copied() {
            let Some(get) = self.mixer.get(param) else { continue };
            if self.stream.write_all(&get).is_err() {
                return Ended::As(if answered == 0 { Status::Taken } else { Status::Lost });
            }
            let until = Instant::now() + self.timing.answer;
            let mut got = false;
            while !got && Instant::now() < until {
                if self.stop.load(Ordering::SeqCst) {
                    return Ended::Stopped;
                }
                drop_all(self.jobs, self.heard);
                match self.read(&mut buffer) {
                    Got::Closed => return Ended::As(if answered == 0 { Status::Taken } else { Status::Lost }),
                    Got::Nothing => {}
                    Got::Bytes(n) => {
                        got = self
                            .mixer
                            .read(&buffer[..n])
                            .iter()
                            .any(|reading| matches!(reading, Reading::Value { param: said, .. } if *said == param));
                    }
                }
            }
            if got {
                answered += 1;
            } else if answered == 0 {
                // It took the connection, but doesn't answer this one.
                return Ended::As(Status::Silent);
            }
            std::thread::sleep(self.timing.pace);
        }
        crate::applog::event("mixer", &format!("connected; read {answered} of {} values", asked.len()));
        let _ = self.heard.send(Heard::Snapshot(self.mixer.state().clone()));
        let _ = self.heard.send(Heard::Status { status: Status::Connected, epoch: self.epoch });
        self.live(&mut buffer)
    }

    fn read(&mut self, buffer: &mut [u8]) -> Got {
        match self.stream.read(buffer) {
            Ok(0) => Got::Closed,
            Ok(n) => Got::Bytes(n),
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) =>
            {
                Got::Nothing
            }
            Err(_) => Got::Closed,
        }
    }

    /// Sends what it is handed, and passes on what the desk says, until the connection ends.
    fn live(&mut self, buffer: &mut [u8]) -> Ended {
        // Gets sent and not yet answered, with when they were sent.
        let mut asked: HashMap<Param, Instant> = HashMap::new();
        // Read-backs waiting: the value wanted, and by when.
        let mut checks: HashMap<Param, (u16, Instant)> = HashMap::new();
        // Steps sent in the last second, to know the desk saying one back.
        let mut sent: Vec<(Param, u16, Instant)> = Vec::new();
        let mut last_heard = Instant::now();
        let mut last_sent = Instant::now();
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Ended::Stopped;
            }
            let now = Instant::now();
            let mut late = 0;
            while let Ok(job) = self.jobs.try_recv() {
                if job.epoch != self.epoch || Instant::now() > job.by {
                    late += 1;
                    continue;
                }
                // One step's bytes in one write, never split or mixed with another's.
                if self.stream.write_all(&job.bytes).is_err() {
                    return Ended::As(Status::Lost);
                }
                last_sent = Instant::now();
                if let Some((param, wanted)) = job.check {
                    sent.push((param, wanted, last_sent));
                    if let Some(get) = self.mixer.get(param) {
                        if self.stream.write_all(&get).is_err() {
                            return Ended::As(Status::Lost);
                        }
                        asked.insert(param, last_sent);
                        checks.insert(param, (wanted, last_sent + self.timing.check));
                    }
                }
            }
            if late > 0 {
                let _ = self.heard.send(Heard::Dropped(late));
            }
            match self.read(buffer) {
                Got::Closed => return Ended::As(Status::Lost),
                Got::Nothing => {}
                Got::Bytes(n) => {
                    last_heard = Instant::now();
                    for reading in self.mixer.read(&buffer[..n]) {
                        match reading {
                            Reading::Value { param, raw, value } => {
                                let by = if asked.remove(&param).is_some() {
                                    if let Some((wanted, _)) = checks.remove(&param)
                                        && !close(param, raw, wanted)
                                    {
                                        let _ = self.heard.send(Heard::NotTaken(param));
                                    }
                                    By::Answer
                                } else if sent.iter().any(|&(at, wanted, _)| at == param && close(param, raw, wanted)) {
                                    By::Us
                                } else {
                                    By::Desk
                                };
                                let _ = self.heard.send(Heard::Value { param, raw, value, by });
                            }
                            Reading::Scene(number) => {
                                let _ = self.heard.send(Heard::Scene(number));
                            }
                        }
                    }
                }
            }
            let now = now.max(Instant::now());
            checks.retain(|param, (_, by)| {
                let waiting = now <= *by;
                if !waiting {
                    let _ = self.heard.send(Heard::NoAnswer(*param));
                }
                waiting
            });
            sent.retain(|(_, _, at)| now.saturating_duration_since(*at) < Duration::from_secs(1));
            asked.retain(|_, at| now.saturating_duration_since(*at) < self.timing.answer * 4);
            if let Some(every) = self.timing.heartbeat
                && now.saturating_duration_since(last_sent) >= every
            {
                let param = Param::Mute(Strip::Main);
                if let Some(get) = self.mixer.get(param) {
                    if self.stream.write_all(&get).is_err() {
                        return Ended::As(Status::Lost);
                    }
                    asked.insert(param, now);
                }
                last_sent = now;
            }
            if let Some(silent) = self.timing.silent
                && now.saturating_duration_since(last_heard) > silent
            {
                return Ended::As(Status::Lost);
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
