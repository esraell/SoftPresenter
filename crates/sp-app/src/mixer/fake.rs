//! A pretend CQ on 127.0.0.1, for the tests: it takes one connection at a time, as the desk
//! does, answers gets, keeps what it is sent, and can push a change as if made on the desk, drop
//! the line, refuse, close at once or never answer. It reads what it is sent by the raw bytes of
//! the protocol document's message forms, not through `cq`, so a wrong number there shows here.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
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
    /// Drop the connection now.
    pub kick: bool,
    /// Values it never answers a get for, as a real desk doesn't for some of its strips (the
    /// second channel of a linked pair, it seems).
    pub never_answers: Vec<(u8, u8)>,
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
            never_answers: Vec::new(),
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

/// One connection, until it ends. Only one at a time: another waits in the listener's queue, as
/// a desk holding its one connection doesn't serve a second.
fn talk(mut stream: TcpStream, mode: Mode, desk: &Mutex<Desk>, stop: &AtomicBool) {
    let lock = || desk.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2)));
    let mut pending: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 1024];
    let started = Instant::now();
    while !stop.load(Ordering::SeqCst) && started.elapsed() < Duration::from_secs(60) {
        let (push, kick) = {
            let mut desk = lock();
            (std::mem::take(&mut desk.push), std::mem::take(&mut desk.kick))
        };
        if kick {
            return;
        }
        if !push.is_empty() && stream.write_all(&push).is_err() {
            return;
        }
        match stream.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => {
                lock().reads.push(buffer[..n].to_vec());
                pending.extend_from_slice(&buffer[..n]);
            }
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(_) => return,
        }
        let mut reply = Vec::new();
        while let Some((heard, used)) = parse(&pending) {
            pending.drain(..used);
            let mut desk = lock();
            match heard {
                Heard::Set { msb, lsb, coarse, fine } => {
                    if !desk.deaf {
                        desk.values.insert((msb, lsb), (coarse, fine));
                    }
                    if desk.echo {
                        reply.extend(nrpn(msb, lsb, coarse, fine));
                    }
                }
                Heard::Get { msb, lsb } if mode == Mode::Answer && !desk.never_answers.contains(&(msb, lsb)) => {
                    let (coarse, fine) = desk.values.get(&(msb, lsb)).copied().unwrap_or((0, 0));
                    reply.extend(nrpn(msb, lsb, coarse, fine));
                }
                _ => {}
            }
            desk.heard.push(heard);
        }
        if !reply.is_empty() && stream.write_all(&reply).is_err() {
            return;
        }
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
