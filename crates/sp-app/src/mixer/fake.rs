//! A pretend CQ on 127.0.0.1, for the tests: it takes one connection at a time, as the desk
//! does, answers gets, keeps what it is sent, and can push a change as if made on the desk, drop
//! the line, refuse, close at once or never answer. It reads what it is sent by the raw bytes of
//! the protocol document's message forms, not through `cq`, so a wrong number there shows here.
//!
//! **As the studio's CQ-18T did on 18 Dec:** a value it is sent is taken a moment later
//! ([`Desk::takes`]), so a get sent right after a set is answered with the value from before it,
//! and a set sent over MIDI is never said back to the connection that sent it ([`Desk::echo`] is
//! off). Changes made on the desk itself are said ([`Fake::change`]).

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How the desk behaves to a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// As a desk that is free: answers every get.
    Answer,
    /// Closes each connection at once, as a desk whose one connection is held may.
    CloseAtOnce,
    /// Takes the connection and never answers.
    Silent,
}

/// One message the desk was sent, read by its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// An NRPN value: the parameter's MSB and LSB, the value's coarse and fine bytes.
    Set {
        msb: u8,
        lsb: u8,
        coarse: u8,
        fine: u8,
    },
    /// A get.
    Get {
        msb: u8,
        lsb: u8,
    },
    /// An increment (`60 00`: a toggle on a mute, +1 dB on a level).
    Up {
        msb: u8,
        lsb: u8,
    },
    Down {
        msb: u8,
        lsb: u8,
    },
    Scene {
        program: u8,
    },
    NoteOn {
        note: u8,
    },
    NoteOff {
        note: u8,
    },
    /// Bytes that are none of the protocol's forms.
    Garbage(Vec<u8>),
}

/// A set heard and not yet taken: when it is taken, its parameter (MSB, LSB) and its value
/// (coarse, fine).
type Waiting = (Instant, (u8, u8), (u8, u8));

/// A value a scene or a soft key sets: which one, by its number, and what to.
pub type Brings = ((u8, u8), (u8, u8));

/// What the desk holds, and what it was sent.
pub struct Desk {
    pub mode: Mode,
    /// Says back each value it is sent, as some desks may.
    pub echo: bool,
    /// Hears values but doesn't take them.
    pub deaf: bool,
    /// Its values, by MSB and LSB: coarse and fine.
    pub values: HashMap<(u8, u8), (u8, u8)>,
    /// Every message sent, in order, from every connection.
    pub heard: Vec<Heard>,
    /// Each read's bytes as they came, to see that a message came in one piece.
    pub reads: Vec<Vec<u8>>,
    /// Connections taken, in all.
    pub connections: usize,
    /// Bytes to send to the connection, as if changed on the desk.
    pub push: Vec<u8>,
    /// Drop the connection now: nothing more is answered on it, so a value set together with this (under
    /// one lock) is first heard on the next connection.
    pub kick: bool,
    /// A value changed on the desk by hand just as the app asks for it, and the line lost at once:
    /// at the get of that number (1: the next) for it, the change is said, unasked, and the
    /// connection ends before the get is answered.
    pub hand_as_asked: Option<(u32, Brings)>,
    /// How many gets it answers on each connection, or all: the rest wait until this lets them, and are
    /// answered in turn then, with what it has by then. So a test, not the computer's speed, says when
    /// a value read on connecting is read again.
    pub answers: Option<usize>,
    /// Values it never answers a get for, as a real desk doesn't for the second channel of a
    /// stereo-linked pair (ch8, ch10 and out2 on the studio's desk, 18 Dec).
    pub never_answers: Vec<(u8, u8)>,
    /// How long a value sent takes to be taken. A get before then is answered with the value it
    /// had: the studio's desk answered a get sent right after a set with the old value.
    pub takes: Duration,
    /// What each scene, by its program number, sets its values to as it is recalled: silently,
    /// as the studio's desk may.
    pub scenes: HashMap<u8, Vec<Brings>>,
    /// What each soft key, by its note, does the same way.
    pub soft_keys: HashMap<u8, Vec<Brings>>,
    /// Slow to take a scene: each value it brings is answered once more as it was before.
    pub slow_scenes: bool,
    /// What a slow scene brings, not taken yet.
    coming: HashMap<(u8, u8), (u8, u8)>,
    /// Sets heard and not yet taken.
    waiting: Vec<Waiting>,
    /// Answers in the shortest form MIDI allows: running status (no `B0` after the first), and a
    /// parameter's MSB left out when it is the last one's.
    pub compact: bool,
    /// Values whose answers come late, each after its own wait (so they arrive while another
    /// value is being asked for).
    pub late: Vec<((u8, u8), Duration)>,
}

impl Desk {
    /// Whether this get is the one a hand comes before ([`Desk::hand_as_asked`]); the value is
    /// changed then.
    fn hand_now(&mut self, asked: (u8, u8)) -> bool {
        match &mut self.hand_as_asked {
            Some((gets, (param, value))) if *param == asked => {
                *gets -= 1;
                if *gets > 0 {
                    return false;
                }
                self.values.insert(asked, *value);
                self.hand_as_asked = None;
                true
            }
            _ => false,
        }
    }

    /// What it answers a get with. Slow to take a scene, it has what that brings from the next on.
    fn answer(&mut self, asked: (u8, u8)) -> (u8, u8) {
        let value = self.values.get(&asked).copied().unwrap_or((0, 0));
        if let Some(coming) = self.coming.remove(&asked) {
            self.values.insert(asked, coming);
        }
        value
    }

    fn bring(&mut self, values: Vec<Brings>) {
        match self.slow_scenes {
            true => self.coming.extend(values),
            false => self.values.extend(values),
        }
    }
}

/// The pretend desk, running on its own thread until dropped.
pub struct Fake {
    pub address: SocketAddr,
    desk: Arc<Mutex<Desk>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fake {
    pub fn start(mode: Mode) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
        listener.set_nonblocking(true).expect("nonblocking");
        let address = listener.local_addr().expect("address");
        let desk = Arc::new(Mutex::new(Desk {
            mode,
            echo: false,
            deaf: false,
            values: HashMap::new(),
            heard: Vec::new(),
            reads: Vec::new(),
            connections: 0,
            push: Vec::new(),
            kick: false,
            hand_as_asked: None,
            answers: None,
            never_answers: Vec::new(),
            takes: Duration::from_millis(40),
            scenes: HashMap::new(),
            soft_keys: HashMap::new(),
            slow_scenes: false,
            coming: HashMap::new(),
            waiting: Vec::new(),
            compact: false,
            late: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (desk, stop) = (desk.clone(), stop.clone());
            std::thread::spawn(move || serve(listener, desk, stop))
        };
        Fake { address, desk, stop, thread: Some(thread) }
    }

    pub fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `127.0.0.1:PORT`, as `sp mixer connect` takes it.
    pub fn typed(&self) -> String {
        format!("127.0.0.1:{}", self.address.port())
    }

    /// Sets a value on the desk without telling anyone (as it was before connecting).
    pub fn set(&self, msb: u8, lsb: u8, coarse: u8, fine: u8) {
        self.desk().values.insert((msb, lsb), (coarse, fine));
    }

    /// Changes a value as if on the desk itself: kept, and sent to the connection.
    pub fn change(&self, msb: u8, lsb: u8, coarse: u8, fine: u8) {
        let mut desk = self.desk();
        desk.values.insert((msb, lsb), (coarse, fine));
        desk.push.extend(nrpn(msb, lsb, coarse, fine));
    }

    /// Every message heard but gets.
    pub fn changes(&self) -> Vec<Heard> {
        self.desk().heard.iter().filter(|heard| !matches!(heard, Heard::Get { .. })).cloned().collect()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn nrpn(msb: u8, lsb: u8, coarse: u8, fine: u8) -> [u8; 12] {
    [0xB0, 0x63, msb, 0xB0, 0x62, lsb, 0xB0, 0x06, coarse, 0xB0, 0x26, fine]
}

fn serve(listener: TcpListener, desk: Arc<Mutex<Desk>>, stop: Arc<AtomicBool>) {
    let lock = || desk.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while !stop.load(Ordering::SeqCst) {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(_) => return,
        };
        let mode = {
            let mut desk = lock();
            desk.connections += 1;
            desk.kick = false;
            desk.mode
        };
        if mode == Mode::CloseAtOnce {
            drop(stream);
            continue;
        }
        talk(stream, mode, &desk, &stop);
    }
}

/// Sends all of `bytes`, waiting where the app reads slowly. False when the connection has ended,
/// or the desk is stopped.
fn send(stream: &mut TcpStream, mut bytes: &[u8], stop: &AtomicBool) -> bool {
    while !bytes.is_empty() {
        match stream.write(bytes) {
            Ok(0) => return false,
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == ErrorKind::WouldBlock && !stop.load(Ordering::SeqCst) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

/// One connection, until it ends. Only one at a time: another waits in the listener's queue, as
/// a desk holding its one connection doesn't serve a second.
fn talk(mut stream: TcpStream, mode: Mode, desk: &Mutex<Desk>, stop: &AtomicBool) {
    let lock = || desk.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Never the system's limit on a read, as in the app. (On Windows an accepted connection is
    // nonblocking already, as its listener is; elsewhere it isn't.)
    let _ = stream.set_nonblocking(true);
    let mut pending: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 1024];
    // Answers waiting for their time, and what the stream last carried (for the compact form).
    let mut outbox: Vec<(Instant, Vec<u8>)> = Vec::new();
    let mut said = Said::default();
    // How many gets were answered, and those that wait ([`Desk::answers`]).
    let mut answered = 0;
    let mut held: VecDeque<(u8, u8)> = VecDeque::new();
    let started = Instant::now();
    while !stop.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(60) {
        let now = Instant::now();
        let (push, kick) = {
            let mut desk = lock();
            // Sets whose time has come are taken.
            let due: Vec<_> = desk.waiting.iter().filter(|(at, ..)| *at <= now).copied().collect();
            desk.waiting.retain(|(at, ..)| *at > now);
            for (_, at, value) in due {
                desk.values.insert(at, value);
            }
            (std::mem::take(&mut desk.push), std::mem::take(&mut desk.kick))
        };
        if kick {
            return end(stream, stop);
        }
        if !push.is_empty() {
            said.full(&push);
            if !send(&mut stream, &push, stop) {
                return;
            }
        }
        let due: Vec<u8> = outbox.iter().filter(|(at, _)| *at <= now).flat_map(|(_, bytes)| bytes.clone()).collect();
        outbox.retain(|(at, _)| *at > now);
        if !due.is_empty() {
            said.full(&due);
            if !send(&mut stream, &due, stop) {
                return;
            }
        }
        let mut freed = Vec::new();
        {
            let mut desk = lock();
            while desk.answers.is_none_or(|most| answered < most) {
                let Some((msb, lsb)) = held.pop_front() else { break };
                let (coarse, fine) = desk.answer((msb, lsb));
                freed.extend(nrpn(msb, lsb, coarse, fine));
                answered += 1;
            }
        }
        if !freed.is_empty() {
            said.full(&freed);
            if !send(&mut stream, &freed, stop) {
                return;
            }
        }
        match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => {
                lock().reads.push(buffer[..n].to_vec());
                pending.extend_from_slice(&buffer[..n]);
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            Err(_) => return,
        }
        let mut reply = Vec::new();
        let compact = lock().compact;
        let mut lost = false;
        while let Some((heard, used)) = parse(&pending) {
            pending.drain(..used);
            let mut desk = lock();
            if desk.kick {
                drop(desk);
                return end(stream, stop);
            }
            match heard {
                Heard::Set { msb, lsb, coarse, fine } => {
                    if !desk.deaf {
                        match desk.takes.is_zero() {
                            true => {
                                desk.values.insert((msb, lsb), (coarse, fine));
                            }
                            false => {
                                let at = Instant::now() + desk.takes;
                                desk.waiting.push((at, (msb, lsb), (coarse, fine)));
                            }
                        }
                    }
                    if desk.echo {
                        reply.extend(said.nrpn(msb, lsb, coarse, fine, compact));
                    }
                }
                Heard::Get { msb, lsb } if desk.hand_now((msb, lsb)) => {
                    let (coarse, fine) = desk.values[&(msb, lsb)];
                    reply.extend(said.nrpn(msb, lsb, coarse, fine, compact));
                    lost = true;
                }
                Heard::Get { msb, lsb } if mode == Mode::Answer && !desk.never_answers.contains(&(msb, lsb)) => {
                    if desk.answers.is_some_and(|most| answered >= most) {
                        held.push_back((msb, lsb));
                        desk.heard.push(heard);
                        continue;
                    }
                    answered += 1;
                    let (coarse, fine) = desk.answer((msb, lsb));
                    // A late answer goes in the full form: other messages go out before it.
                    match desk.late.iter().find(|(at, _)| *at == (msb, lsb)) {
                        Some((_, after)) => {
                            outbox.push((Instant::now() + *after, nrpn(msb, lsb, coarse, fine).to_vec()))
                        }
                        None => reply.extend(said.nrpn(msb, lsb, coarse, fine, compact)),
                    }
                }
                Heard::Scene { program } => {
                    let brings = desk.scenes.get(&program).cloned().unwrap_or_default();
                    desk.bring(brings);
                }
                Heard::NoteOn { note } => {
                    let brings = desk.soft_keys.get(&note).cloned().unwrap_or_default();
                    desk.bring(brings);
                }
                _ => {}
            }
            desk.heard.push(heard);
            if lost {
                break;
            }
        }
        if !reply.is_empty() && !send(&mut stream, &reply, stop) {
            return;
        }
        if lost {
            return end(stream, stop);
        }
    }
}

/// Ends the connection so that what was said on it still arrives: what the app goes on sending is
/// read until it closes its side too. (Closing with bytes unread may throw away what was sent, and on a Mac
/// the app's end may never hear of it: only its heartbeat, which the tests leave out, finds that.)
fn end(mut stream: TcpStream, stop: &AtomicBool) {
    let _ = stream.shutdown(Shutdown::Write);
    let mut buffer = [0u8; 1024];
    while !stop.load(Ordering::SeqCst) {
        match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => return,
        }
    }
}

/// What the desk's stream last carried, so an answer can leave out what MIDI lets it.
#[derive(Default)]
struct Said {
    /// A control change's status byte has been sent (running status holds from then on).
    status: bool,
    /// The last NRPN's MSB.
    msb: Option<u8>,
}

impl Said {
    /// Notes bytes sent in the full form.
    fn full(&mut self, bytes: &[u8]) {
        self.status |= bytes.contains(&0xB0);
        if let Some(at) = bytes.windows(3).rposition(|w| w[0] == 0xB0 && w[1] == 0x63) {
            self.msb = Some(bytes[at + 2]);
        }
    }

    /// An NRPN value, in the full form or the shortest one.
    fn nrpn(&mut self, msb: u8, lsb: u8, coarse: u8, fine: u8, compact: bool) -> Vec<u8> {
        if !compact {
            let bytes = nrpn(msb, lsb, coarse, fine).to_vec();
            self.full(&bytes);
            return bytes;
        }
        let mut bytes = Vec::new();
        if !self.status {
            bytes.push(0xB0);
            self.status = true;
        }
        if self.msb != Some(msb) {
            bytes.extend([0x63, msb]);
            self.msb = Some(msb);
        }
        bytes.extend([0x62, lsb, 0x06, coarse, 0x26, fine]);
        bytes
    }
}

/// The first message in `bytes`, by the document's forms, and how many bytes it took; `None`
/// until a whole one is there. Bytes that start none of the forms are taken as garbage.
fn parse(bytes: &[u8]) -> Option<(Heard, usize)> {
    let first = *bytes.first()?;
    match first {
        0xB0 => {
            let second = *bytes.get(1)?;
            match second {
                0x63 => {
                    if bytes.len() < 9 {
                        return None;
                    }
                    let (msb, lsb) = (bytes[2], bytes[5]);
                    if bytes[3..5] != [0xB0, 0x62] || bytes[6] != 0xB0 {
                        return Some((Heard::Garbage(bytes[..9].to_vec()), 9));
                    }
                    match (bytes[7], bytes[8]) {
                        (0x60, 0x7F) => Some((Heard::Get { msb, lsb }, 9)),
                        (0x60, _) => Some((Heard::Up { msb, lsb }, 9)),
                        (0x61, _) => Some((Heard::Down { msb, lsb }, 9)),
                        (0x06, coarse) => {
                            if bytes.len() < 12 {
                                return None;
                            }
                            if bytes[9..11] != [0xB0, 0x26] {
                                return Some((Heard::Garbage(bytes[..12].to_vec()), 12));
                            }
                            Some((Heard::Set { msb, lsb, coarse, fine: bytes[11] }, 12))
                        }
                        _ => Some((Heard::Garbage(bytes[..9].to_vec()), 9)),
                    }
                }
                0x00 => {
                    if bytes.len() < 5 {
                        return None;
                    }
                    match bytes[2..4] == [0x00, 0xC0] {
                        true => Some((Heard::Scene { program: bytes[4] }, 5)),
                        false => Some((Heard::Garbage(bytes[..5].to_vec()), 5)),
                    }
                }
                _ => Some((Heard::Garbage(bytes[..2].to_vec()), 2)),
            }
        }
        0x90 | 0x80 => {
            if bytes.len() < 3 {
                return None;
            }
            let note = bytes[1];
            Some((if first == 0x90 && bytes[2] != 0 { Heard::NoteOn { note } } else { Heard::NoteOff { note } }, 3))
        }
        _ => Some((Heard::Garbage(vec![first]), 1)),
    }
}
