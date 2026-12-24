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
//! - **After a scene, everything.** A scene brings its own mutes and levels, and the desk isn't
//!   known to say each of them. So once one is recalled, here or at the desk, every value is asked
//!   for again, as on connecting but beside the steps, twice ([`Timing::scene`]): the desk may
//!   still be taking the scene the first time, so a level is said to be settled
//!   ([`Heard::Settled`]) only by an answer to the second. A soft key sent is taken for a scene,
//!   as it may recall one, or move or mute anything, and the desk doesn't say so.
//! - **An answer that comes very late** (the desk or the network was held up for seconds) can't be
//!   told from a change made on the desk: the protocol marks neither. A get given up on is
//!   remembered for a while ([`Timing::late`]), and what the desk says of its value until then is
//!   taken to be as old as that get, so it settles no level a scene may have changed since, and is
//!   no change made by hand unless it says something new ([`By::LateOrDesk`]).
//! - **A mute the desk didn't answer for on connecting** may be one it never does. What it says of
//!   it while a get is open is taken the same way: no answer will follow to tell a hand by.
//! - **A connection opened counts as a scene.** One may have been recalled just before: at the desk
//!   while nobody was connected, or here before the line dropped, the desk was let go or the app
//!   was started again. So what is read on connecting is shown, and asked for again the same way
//!   before a toggle or a step up or down counts from it.
//! - **Each step is numbered,** and once it is written or dropped that is said ([`Heard::Done`]), so
//!   the window knows what was found before a step from what was found after it. What a step
//!   dropped would have set is asked for.
//! - **The desk's own changes** are passed on as such and never written back: this thread writes
//!   only the steps it is handed and its own gets. One made while a step is being read back ends
//!   the read-back: the engineer's change is the desk's value.
//! - **A trace** of every byte written and read, in hex with the milliseconds since the
//!   connection opened, goes to the log with `SOFTPRESENTER_TRACE_MIXER=1`, for a test on a real
//!   desk.
//! - **A desk that floods the connection,** or a broken one, never grows what waits without end.
//!   What it sends waits for the worker up to [`BYTES_WAITING_MOST`]; past that the reading thread
//!   waits too, and the network holds the desk back (nothing it sent is dropped, so its messages
//!   stay whole). What the worker found waits for the window up to [`HEARD_MOST`]; past that,
//!   what newer news makes old is let go ([`Told`]): the newest value always wins.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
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
    /// Either of those: said unasked, while an answer given up on may still come; or said of a
    /// mute the desk didn't answer for on connecting, and may never.
    LateOrDesk,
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
    /// The worker is done with every step up to this one: written, or dropped. Said before what
    /// it finds from then on.
    Done(u64),
    Scene(u16),
    /// A scene, or a soft key, was sent, or a connection was opened and read, which counts as one.
    /// No value said before is known to be the desk's, until it is said again.
    SceneSent,
    /// The level said just before this was asked for, or came unasked, late enough after a scene:
    /// it is the scene's by now, not from before it. Said once for each level after each scene,
    /// also for one first heard of long after.
    Settled(Param),
    /// The desk answered a step's read-back with another value.
    NotTaken(Param),
    /// The desk didn't answer a step's read-back in time.
    NoAnswer(Param),
    /// Steps dropped, never sent: there was no connection, or they couldn't go in time.
    Dropped(usize),
}

/// How much of what the worker found may wait for the window to read it ([`Told`]) before what
/// newer news makes old is let go. The window reads it on a timer, so this is reached only by a
/// desk that says far more than any desk does (flooding the connection, or broken): a CQ knows
/// about 400 values, and what is kept once room is made is at most three of each.
pub(super) const HEARD_MOST: usize = 4096;

/// What the worker tells the window, kept in the order it was said until the window reads it
/// ([`Told::take`]). Never more than [`HEARD_MOST`]: past that, what newer news makes old is let
/// go (`make_room`), so the newest always wins and nothing is lost to something older.
#[derive(Clone, Default)]
pub(super) struct Told {
    waiting: Arc<Mutex<VecDeque<Heard>>>,
}

impl Told {
    /// Keeps what the worker says for the window; never waits for the window.
    pub fn say(&self, heard: Heard) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push_back(heard);
        if waiting.len() >= HEARD_MOST {
            make_room(&mut waiting);
        }
    }

    /// Everything said since the window last read it, oldest first.
    pub fn take(&self) -> Vec<Heard> {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *waiting).into()
    }

    /// How much waits now (for the tests).
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

/// Lets go of what newer news in `waiting` (oldest first) makes old, keeping the rest in order:
/// of a value the desk said, only the newest, and the newest change made on the desk if that is
/// older (so the window still knows the engineer touched it, for the guard that lets the desk
/// win); of a scene, and of one sent, only the newest; nothing of either said before a snapshot, which holds
/// every value and the scene; of how the connection stands, only the newest; of a step not
/// taken or not answered, once for each value; steps dropped are counted together, said last; how
/// far the steps have come, only the newest, said first (what is left is of after them, or of
/// values they didn't change).
/// What is left is at most three of each value the desk knows, and a few.
fn make_room(waiting: &mut VecDeque<Heard>) {
    let mut values = HashSet::new();
    let mut desk_changes = HashSet::new();
    let mut not_taken = HashSet::new();
    let mut no_answer = HashSet::new();
    let mut settled = HashSet::new();
    let (mut status, mut scene, mut scene_sent, mut snapshot) = (false, false, false, false);
    let (mut dropped, mut done) = (0, 0);
    let mut kept = VecDeque::with_capacity(waiting.len());
    // From the newest back: whatever is kept is newer than what it makes old.
    while let Some(heard) = waiting.pop_back() {
        let keep = match &heard {
            Heard::Value { param, by, .. } => {
                let newest = values.insert(*param);
                let newest_on_desk = *by == By::Desk && desk_changes.insert(*param);
                !snapshot && (newest || newest_on_desk)
            }
            Heard::Scene(_) => !snapshot && !std::mem::replace(&mut scene, true),
            Heard::SceneSent => !snapshot && !std::mem::replace(&mut scene_sent, true),
            // Only since the newest scene: one before it settles nothing any more.
            Heard::Settled(param) => !snapshot && !scene && !scene_sent && settled.insert(*param),
            Heard::Snapshot(_) => !std::mem::replace(&mut snapshot, true),
            Heard::Status { .. } => !std::mem::replace(&mut status, true),
            Heard::NotTaken(param) => not_taken.insert(*param),
            Heard::NoAnswer(param) => no_answer.insert(*param),
            Heard::Dropped(count) => {
                dropped += count;
                false
            }
            Heard::Done(step) => {
                done = done.max(*step);
                false
            }
        };
        if keep {
            kept.push_front(heard);
        }
    }
    if done > 0 {
        kept.push_front(Heard::Done(done));
    }
    if dropped > 0 {
        kept.push_back(Heard::Dropped(dropped));
    }
    *waiting = kept;
}

/// How many bytes the desk sent may wait for the worker before the thread reading them waits
/// too, and the network holds the desk back: a quarter of a megabyte, some 20,000 values.
pub(super) const BYTES_WAITING_MOST: usize = 256 * 1024;

/// How often the thread reading the desk looks whether the worker has caught up, while it waits.
const ROOM_LOOK_EVERY: Duration = Duration::from_millis(2);

/// How many of the bytes the desk sent are read and wait for the worker, shared by the thread
/// reading them and the worker.
#[derive(Clone, Default)]
pub(super) struct BytesWaiting(Arc<AtomicUsize>);

impl BytesWaiting {
    /// Waits while `most` bytes or more wait for the worker, unless `ended` is set; true when
    /// there is room.
    pub(super) fn room(&self, most: usize, ended: &AtomicBool) -> bool {
        while self.0.load(Ordering::Acquire) >= most {
            if ended.load(Ordering::SeqCst) {
                return false;
            }
            std::thread::sleep(ROOM_LOOK_EVERY);
        }
        true
    }

    pub(super) fn read(&self, count: usize) {
        self.0.fetch_add(count, Ordering::AcqRel);
    }

    /// The worker took what came: bytes it took no longer wait. (They were counted before they
    /// were handed over, by the thread that read them, so the count never goes below none.)
    pub(super) fn took(&self, input: &Input) {
        if let Input::Bytes { bytes, .. } = input {
            self.0.fetch_sub(bytes.len(), Ordering::AcqRel);
        }
    }

    /// How many wait now (for the tests).
    #[cfg(test)]
    pub fn now(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

/// The waits the worker keeps. Tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub connect: Duration,
    /// How long a get waits for its answer while a connection is being read.
    pub answer: Duration,
    /// How long a get given up on may still be answered: until then, what the desk says of its value
    /// may be that answer, as old as the get.
    pub late: Duration,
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
    /// How long after a scene every value is asked for again, each time counted from the scene. A
    /// level counts as settled from the last on ([`super::belief`]).
    pub scene: &'static [Duration],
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
        // (By then a desk that says nothing at all counts as lost.)
        late: Duration::from_secs(16),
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
        scene: &[Duration::from_secs(1), Duration::from_secs(6)],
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
    /// A scene, or a soft key, which may recall one: everything is read again after it.
    pub scene: bool,
    /// Its number, counted by the window.
    pub step: u64,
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
    /// How many of the bytes it read wait in `inputs`, and the most that may.
    pub bytes: BytesWaiting,
    pub bytes_most: usize,
    pub heard: Told,
    pub stop: Arc<AtomicBool>,
    /// How many times the worker and the thread reading the desk have woken, in all.
    pub wakes: Arc<AtomicU64>,
}

impl Wires {
    /// The next thing handed in, as [`Receiver::recv_timeout`] (`None`: as [`Receiver::recv`]).
    fn next(&self, wait: Option<Duration>) -> Result<Input, RecvTimeoutError> {
        let got = match wait {
            Some(wait) => self.inputs.recv_timeout(wait),
            None => self.inputs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        if let Ok(input) = &got {
            self.bytes.took(input);
        }
        got
    }

    /// Everything handed in that waits now, without waiting.
    fn waiting(&self) -> Vec<Input> {
        let inputs: Vec<Input> = self.inputs.try_iter().collect();
        for input in &inputs {
            self.bytes.took(input);
        }
        inputs
    }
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
    let say = |status: Status, epoch: u64| wires.heard.say(Heard::Status { status, epoch });
    let mut epoch = 0;
    let mut wait = timing.first_wait;
    while !wires.stop.load(Ordering::SeqCst) {
        say(Status::Connecting, epoch);
        let status = match open(&target, timing.connect) {
            Err(status) => status,
            // Let go meanwhile: the desk's one connection isn't kept from whoever asks next.
            Ok(_) if wires.stop.load(Ordering::SeqCst) => break,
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
                    silent: HashMap::new(),
                    given_up: HashMap::new(),
                    recalled: opened,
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
            let got = wires.next(Some(left));
            wires.wakes.fetch_add(1, Ordering::Relaxed);
            match got {
                Ok(Input::Job(_)) => wires.heard.say(Heard::Dropped(1)),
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
    let dropped = wires.waiting().iter().filter(|input| matches!(input, Input::Job(_))).count();
    if dropped > 0 {
        wires.heard.say(Heard::Dropped(dropped));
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
    /// The mutes it didn't answer for as this connection was read. It may never do so (the second of
    /// a stereo-linked pair), so what it says of one may be a hand on it even while a get is open.
    /// Each with what it last said of it, if no step or scene came since: a hand always changes that,
    /// so the same again while a get is open is an answer, and the mute is taken out.
    silent: HashMap<Param, Option<u16>>,
    /// When the gets were sent that weren't answered in time, and whose answers may still come,
    /// oldest first ([`Timing::late`]).
    given_up: HashMap<Param, VecDeque<Instant>>,
    /// When the desk may last have begun to take a scene, as far as is known once it is read: as
    /// this connection opened, or as it said one while it was read.
    recalled: Instant,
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
        let (waiting, most) = (self.wires.bytes.clone(), self.wires.bytes_most);
        let thread = std::thread::Builder::new().name("mixer-read".to_owned()).spawn(move || {
            let mut buffer = [0u8; 4096];
            // (Not read while the worker is that far behind: the desk is held back meanwhile.)
            while waiting.room(most, &ended) && !ended.load(Ordering::SeqCst) {
                let got = stream.read(&mut buffer);
                wakes.fetch_add(1, Ordering::Relaxed);
                match got {
                    Ok(0) => break,
                    Ok(n) => {
                        waiting.read(n);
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
        let got = self.wires.next(until.map(|until| until.saturating_duration_since(Instant::now())));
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

    /// Reads what the desk sent: what it said, noting each value it has answered for, and a scene.
    fn take_in(&mut self, bytes: &[u8]) -> Vec<Reading> {
        if self.trace {
            let at = self.opened.elapsed().as_millis();
            crate::applog::event("mixer", &format!("trace {at} ms read {}", hex(bytes)));
        }
        let readings = self.mixer.read(bytes);
        for reading in &readings {
            match reading {
                Reading::Value { param, .. } => {
                    self.known.insert(*param);
                }
                Reading::Scene(_) => self.recalled = Instant::now(),
            }
        }
        readings
    }

    /// The desk said a value: when the oldest get for it that was given up on was sent, if one
    /// was. As it answers in turn, this is that one's answer, if it ever comes.
    fn given_up_on(&mut self, param: Param) -> Option<Instant> {
        self.given_up.get_mut(&param)?.pop_front()
    }

    /// Gives up on the gets not answered in time (a strip that never answers, or a desk held up),
    /// and forgets those given up on whose answers can't come any more.
    fn give_up(&mut self, asked: &mut HashMap<Param, VecDeque<Ask>>, now: Instant) {
        let older = |at: Instant, than: Duration| now.saturating_duration_since(at) >= than;
        for (param, waiting) in asked.iter_mut() {
            while let Some(ask) = waiting.pop_front_if(|ask| older(ask.at, self.timing.answer * 4)) {
                self.given_up.entry(*param).or_default().push_back(ask.at);
            }
        }
        asked.retain(|_, waiting| !waiting.is_empty());
        let late = self.timing.late;
        self.given_up.retain(|_, sent| {
            sent.retain(|at| !older(*at, late));
            !sent.is_empty()
        });
    }

    fn say(&self, heard: Heard) {
        self.wires.heard.say(heard);
    }

    /// Reads every mute and level, sending nothing but gets, one at a time; then sends what it is
    /// handed until the connection ends.
    fn talk(&mut self) -> Ended {
        self.say(Heard::Status { status: Status::Reading, epoch: self.epoch });
        let asked = self.mixer.everything();
        let mut answered = 0;
        // What it has answered for, and the mutes changed on it by hand since.
        let mut read = HashSet::new();
        let mut by_hand = Vec::new();
        for param in asked.iter().copied() {
            let Some(get) = self.mixer.get(param) else { continue };
            if self.write(&get).is_err() {
                return Ended::As(if answered == 0 { Status::Taken } else { Status::Lost });
            }
            let sent = Instant::now();
            let until = sent + self.timing.answer;
            let mut got = false;
            while !got {
                match self.next(Some(until)) {
                    None => break,
                    Some(Input::Stop) => return Ended::Stopped,
                    Some(Input::Job(_)) => self.say(Heard::Dropped(1)),
                    Some(Input::Bytes { epoch, bytes }) if epoch == self.epoch => {
                        for reading in self.take_in(&bytes) {
                            let Reading::Value { param: said, raw, value } = reading else { continue };
                            if let Some(last) = self.silent.get_mut(&said) {
                                *last = Some(raw);
                            }
                            if said == param && !got {
                                got = true;
                                read.insert(said);
                            } else if self.given_up_on(said).is_none()
                                && read.contains(&said)
                                && matches!(said, Param::Mute(_))
                            {
                                by_hand.push(Heard::Value { param: said, raw, value, by: By::Desk });
                            }
                        }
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
            } else {
                self.given_up.entry(param).or_default().push_back(sent);
                if matches!(param, Param::Mute(_)) {
                    self.silent.insert(param, None);
                }
            }
            if !self.timing.pace.is_zero() {
                std::thread::sleep(self.timing.pace);
            }
        }
        crate::applog::event("mixer", &format!("connected; read {answered} of {} values", asked.len()));
        self.say(Heard::Snapshot(self.mixer.state().clone()));
        for heard in by_hand {
            self.say(heard);
        }
        // A scene may still have been being taken meanwhile: read again, as after one here.
        self.say(Heard::SceneSent);
        self.say(Heard::Status { status: Status::Connected, epoch: self.epoch });
        self.live()
    }

    /// Every value to ask for again after a scene at `recalled`, and when: at once, when that has
    /// passed. Those the desk is asked for on connecting, then any other it has said on this
    /// connection (a channel's level to an output, once it was moved or set), as the scene may have
    /// changed that too. A mute it isn't asked for on connecting is a group's or a DCA's: it
    /// answers "off" for those whatever they are.
    fn everything_after_a_scene(&self, recalled: Instant) -> VecDeque<(Instant, Param)> {
        let now = Instant::now();
        let mut everything = self.mixer.everything();
        let mut others: Vec<Param> = self
            .known
            .iter()
            .filter(|param| !matches!(param, Param::Mute(_)) && !everything.contains(param))
            .copied()
            .collect();
        others.sort();
        everything.extend(others);
        let mut again = VecDeque::with_capacity(everything.len() * self.timing.scene.len());
        for after in self.timing.scene {
            let from = (recalled + *after).max(now);
            again.extend(everything.iter().zip(0u32..).map(|(param, n)| (from + self.timing.pace * n, *param)));
        }
        again
    }

    /// How long after a scene what the desk says of a level is the scene's.
    fn settling_time(&self) -> Duration {
        self.timing.scene.last().copied().unwrap_or_default()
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
        // What is asked for again after a scene, and when, the soonest first.
        let mut again = self.everything_after_a_scene(self.recalled);
        // From when on what the desk says of a level is the last scene's, and the levels it has
        // said since. Any other is still in doubt, one never heard of too.
        let mut settles = self.recalled + self.settling_time();
        let mut settled: HashSet<Param> = HashSet::new();
        let mut last_heard = Instant::now();
        let mut last_sent = Instant::now();
        loop {
            let now = Instant::now();
            while again.front().is_some_and(|(at, _)| *at <= now) {
                let Some((_, param)) = again.pop_front() else { break };
                // A step being read back is asked for by itself; a level not settled yet, again
                // once that is over.
                if pending.contains_key(&param) {
                    if now >= settles && matches!(param, Param::Level(_)) && !settled.contains(&param) {
                        again.push_back((now + self.timing.check, param));
                    }
                    continue;
                }
                let Some(get) = self.mixer.get(param) else { continue };
                if self.write(&get).is_err() {
                    return Ended::As(Status::Lost);
                }
                last_sent = now;
                asked.entry(param).or_default().push_back(Ask { at: now, stale: false });
            }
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
            self.give_up(&mut asked, now);
            sent.retain(|(_, _, at)| now.saturating_duration_since(*at) < Duration::from_secs(1));

            // Sleep until a step or the desk's bytes come, or the next of the times kept.
            let wake = pending
                .values()
                .flat_map(|step| [step.ask_at, step.answer_by])
                .flatten()
                .chain(self.timing.heartbeat.map(|every| last_sent + every))
                .chain(self.timing.silent.map(|silent| last_heard + silent))
                .chain(again.front().map(|(at, _)| *at))
                .min();
            let Some(first) = self.next(wake) else { continue };
            let mut late = 0;
            for input in std::iter::once(first).chain(self.wires.waiting()) {
                match input {
                    Input::Stop => return Ended::Stopped,
                    Input::Closed { epoch } if epoch == self.epoch => return Ended::As(Status::Lost),
                    Input::Job(job) => {
                        let now = Instant::now();
                        let dropped = job.epoch != self.epoch || now > job.by;
                        if dropped {
                            late += 1;
                        } else {
                            // One step's bytes in one write, never split or mixed with another's.
                            if self.write(&job.bytes).is_err() {
                                return Ended::As(Status::Lost);
                            }
                            last_sent = now;
                        }
                        self.say(Heard::Done(job.step));
                        // (After one dropped too: the window took it for sent.)
                        if job.scene {
                            again = self.everything_after_a_scene(now);
                            settles = now + self.settling_time();
                            settled.clear();
                            not_before_a_scene(&mut asked, &mut pending, &mut self.silent);
                            self.say(Heard::SceneSent);
                        }
                        let Some((param, wanted)) = job.check else { continue };
                        // The window passes over what was said of it before this step, that it was
                        // settled too: said again with the answer to come.
                        settled.remove(&param);
                        if dropped {
                            // What the desk has instead of it is asked for.
                            again.push_front((now, param));
                            continue;
                        }
                        if let Some(last) = self.silent.get_mut(&param) {
                            *last = None;
                        }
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
                        // As of now: this may have slept since.
                        self.give_up(&mut asked, now);
                        for reading in self.take_in(&bytes) {
                            let (param, raw, value) = match reading {
                                Reading::Value { param, raw, value } => (param, raw, value),
                                Reading::Scene(number) => {
                                    again = self.everything_after_a_scene(now);
                                    settles = now + self.settling_time();
                                    settled.clear();
                                    not_before_a_scene(&mut asked, &mut pending, &mut self.silent);
                                    self.say(Heard::Scene(number));
                                    continue;
                                }
                            };
                            let ask = asked.get_mut(&param).and_then(VecDeque::pop_front);
                            // As old as the oldest get it may answer; said unasked, as it comes.
                            let given_up = self.given_up_on(param);
                            let as_of = given_up.or(ask.as_ref().map(|ask| ask.at)).unwrap_or(now);
                            if let (Some(_), Some(ask)) = (given_up, &ask) {
                                // It answers one of the two, and the other's may still come.
                                self.given_up.entry(param).or_default().push_back(ask.at);
                            }
                            let last = self.silent.get_mut(&param).and_then(|last| last.replace(raw));
                            if ask.is_some() && last == Some(raw) {
                                self.silent.remove(&param);
                            }
                            let mut not_taken = false;
                            let by = match ask {
                                // An answer to a get sent before a step on it: maybe from before.
                                Some(Ask { stale: true, .. }) => continue,
                                Some(_) => {
                                    // Not known to answer for it: an answer, or a hand on it.
                                    let silent = self.silent.contains_key(&param);
                                    if let Some(step) = pending.get_mut(&param) {
                                        if close(param, raw, step.wanted) {
                                            pending.remove(&param);
                                        } else if step.answer_by.is_some() {
                                            // The read-back differs: the desk may not have taken
                                            // the step yet. Asked again, later; what was sent is
                                            // still what is shown, until the last read-back. (Not
                                            // where it may be a hand: that is passed on.)
                                            step.answer_by = None;
                                            if step.round + 1 < confirm.len() {
                                                step.round += 1;
                                                step.ask_at = Some(now + confirm[step.round]);
                                                if !silent {
                                                    continue;
                                                }
                                            } else {
                                                pending.remove(&param);
                                                not_taken = true;
                                            }
                                        } else if !silent {
                                            // A read-back's answer that differs and came after its
                                            // round ended: the next round is asked already.
                                            continue;
                                        }
                                    }
                                    if silent { By::LateOrDesk } else { By::Answer }
                                }
                                None if sent
                                    .iter()
                                    .any(|&(at, wanted, _)| at == param && close(param, raw, wanted)) =>
                                {
                                    By::Us
                                }
                                // (A step being read back goes on being: that says which it was.)
                                None if given_up.is_some() => By::LateOrDesk,
                                None => {
                                    // Changed on the desk: that is its value now.
                                    pending.remove(&param);
                                    By::Desk
                                }
                            };
                            self.say(Heard::Value { param, raw, value, by });
                            if matches!(param, Param::Level(_)) && !settled.contains(&param) {
                                let asks = |ask: &Ask| !ask.stale && ask.at >= settles;
                                if as_of >= settles {
                                    settled.insert(param);
                                    self.say(Heard::Settled(param));
                                } else if !again.iter().any(|(_, next)| *next == param)
                                    && !asked.get(&param).is_some_and(|waiting| waiting.iter().any(asks))
                                {
                                    // Nothing yet to come would settle it (a level to an output,
                                    // first heard of just now): asked for once it can be.
                                    again.push_back((settles.max(now), param));
                                }
                            }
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

/// A scene was recalled: answers to the gets sent before it are passed over, and the steps sent
/// before it aren't read back, as the scene may have changed what they set, and what was last said
/// of the `silent` mutes too.
fn not_before_a_scene(
    asked: &mut HashMap<Param, VecDeque<Ask>>,
    pending: &mut HashMap<Param, Pending>,
    silent: &mut HashMap<Param, Option<u16>>,
) {
    for last in silent.values_mut() {
        *last = None;
    }
    for ask in asked.values_mut().flatten() {
        ask.stale = true;
    }
    pending.clear();
}

/// Whether a value the desk said is the one sent: a mute exactly, a level or pan within half a
/// coarse step (the desk may round).
fn close(param: Param, said: u16, wanted: u16) -> bool {
    match param {
        Param::Mute(_) => said == wanted,
        Param::Level(_) | Param::Pan(_) => said.abs_diff(wanted) <= 64,
    }
}
