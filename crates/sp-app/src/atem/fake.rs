//! A pretend switcher for the tests, on this computer only (127.0.0.1): it answers a hello,
//! sends a state made up here, keeps talking as a real one does, sends again what isn't
//! acknowledged, and writes down every command a client sends it. A test can make it lose
//! packets, be full, or go away. Never a real switcher: a studio's may be on air.
//!
//! The state is written byte by byte from the documented layouts, not with the client's own
//! code, so the two can't agree by sharing a mistake.
//!
//! Its sound mixer takes a change of an input's sound as a real one does: it reads the command
//! by its own layout, sets only what the command's mask names, and tells every client the
//! channel as it now is. A mask that named more than the mix option would show in what comes
//! back.

use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::wire::{self, Header};

/// The stream key the pretend switcher sends every client, as a real one does. No log line,
/// reply or value may ever hold it.
pub const STREAM_KEY: &str = "live_SECRET-KEY-0123456789";
/// The address it streams to, which is as private.
pub const STREAM_URL: &str = "rtmp://a.rtmp.example.invalid/live2";

/// One channel of an input's sound, as the pretend switcher holds it. The numbers are the
/// wire's: on the Fairlight mixer off 1, on 2, AFV 4, and the options it takes as those bits; on
/// the classic mixer off 0, on 1, AFV 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    pub takes: u8,
    pub mix: u8,
    /// Fairlight's fader and gain in hundredths of a dB; the classic mixer's gain is 32768 for
    /// 0 dB.
    pub fader: i32,
    pub gain: i32,
}

struct Sess {
    peer: SocketAddr,
    hello_id: u16,
    id: u16,
    started: bool,
    next_id: u16,
    last_from_client: u16,
    unacked: Vec<(Vec<u8>, Instant)>,
    talked: Instant,
}

#[derive(Default)]
pub struct Inner {
    /// Every slot is taken: a hello is answered with "no room".
    pub full: bool,
    /// Switched off: nothing is read or sent.
    pub gone: bool,
    /// The next this many hellos get no answer.
    pub drop_hellos: u32,
    /// Every nth packet of state is lost on its first sending (0: none).
    pub drop_every: u32,
    /// The next this many of the client's packets are lost: not written down, not acknowledged.
    pub drop_from_client: u32,
    /// The state sent after a hello, one payload a packet.
    pub dump: Vec<Vec<u8>>,
    /// Every command clients sent, in order.
    pub received: Vec<([u8; 4], Vec<u8>)>,
    pub hellos: u32,
    pub goodbyes: u32,
    /// Every datagram that came, as it came.
    pub seen: Vec<Vec<u8>>,
    /// Its sound mixer is the classic one (`CAMI`, `AMIP`); otherwise Fairlight (`CFSP`,
    /// `FASP`).
    pub classic: bool,
    /// Each input's channels, by the input and the channel's number (0 on the classic mixer).
    pub sound: BTreeMap<(u16, i64), Sound>,
    sessions: Vec<Sess>,
    to_push: Vec<Vec<u8>>,
    given: u16,
    sent: u32,
}

impl Inner {
    /// How many clients it holds a session for.
    pub fn sessions(&self) -> usize {
        self.sessions.len()
    }

    /// The names of the commands clients sent.
    pub fn names(&self) -> Vec<String> {
        self.received.iter().map(|(name, _)| String::from_utf8_lossy(name).into_owned()).collect()
    }
}

pub struct Fake {
    pub address: SocketAddr,
    inner: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fake {
    pub fn start(dump: Vec<Vec<u8>>) -> Fake {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("a socket on this computer");
        socket.set_nonblocking(true).expect("nonblocking");
        let address = socket.local_addr().expect("its address");
        let inner = Arc::new(Mutex::new(Inner { dump, sound: studio_sound(), ..Inner::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopping) = (inner.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(&socket, &shared, &stopping));
        Fake { address, inner, stop, thread: Some(thread) }
    }

    pub fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Something changes on the switcher: every client is told.
    pub fn push(&self, commands: &[Vec<u8>]) {
        self.inner().to_push.push(commands.concat());
    }

    /// Switched off (its sessions are forgotten), or on again.
    pub fn set_gone(&self, gone: bool) {
        let mut inner = self.inner();
        inner.gone = gone;
        inner.sessions.clear();
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn send_data(socket: &UdpSocket, session: &mut Sess, payload: &[u8], lose: bool) {
    let header =
        Header { flags: wire::ACK_REQUEST, session: session.id, acked: 0, resend_from: 0, id: session.next_id };
    session.next_id = (session.next_id + 1) % wire::MAX_ID;
    let bytes = wire::datagram(header, payload).expect("a payload that fits");
    if !lose {
        let _ = socket.send_to(&bytes, session.peer);
    }
    session.unacked.push((bytes, Instant::now()));
    session.talked = Instant::now();
}

fn run(socket: &UdpSocket, shared: &Mutex<Inner>, stop: &AtomicBool) {
    let mut datagram = [0u8; 2048];
    while !stop.load(Ordering::Relaxed) {
        // Never the system's limit on a read: on Windows one that ran out can take the next datagram.
        let came = socket.recv_from(&mut datagram).ok();
        if came.is_none() {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut inner = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if inner.gone {
            continue;
        }
        if let Some((length, peer)) = came {
            took(socket, &mut inner, &datagram[..length], peer);
        }
        let pushes = std::mem::take(&mut inner.to_push);
        let now = Instant::now();
        for session in inner.sessions.iter_mut().filter(|session| session.started) {
            for payload in &pushes {
                send_data(socket, session, payload, false);
            }
            // A real one keeps talking: the time, many times a second.
            if now.duration_since(session.talked) >= Duration::from_millis(40) {
                send_data(socket, session, &wire::command(b"Time", &[0, 0, 1, 2, 0, 0, 0, 0]), false);
            }
            for (bytes, sent) in &mut session.unacked {
                if now.duration_since(*sent) >= Duration::from_millis(30) {
                    *sent = now;
                    let mut again = bytes.clone();
                    again[0] |= wire::RESEND << 3;
                    let _ = socket.send_to(&again, session.peer);
                }
            }
        }
    }
}

fn took(socket: &UdpSocket, inner: &mut Inner, datagram: &[u8], peer: SocketAddr) {
    inner.seen.push(datagram.to_vec());
    let Some((header, payload)) = wire::read(datagram) else { return };
    if header.flags & wire::HELLO != 0 {
        match payload.first() {
            Some(&wire::STATUS_HELLO) => {
                inner.hellos += 1;
                if inner.drop_hellos > 0 {
                    inner.drop_hellos -= 1;
                } else if inner.full {
                    let _ = socket.send_to(&wire::greeting(header.session, wire::STATUS_FULL), peer);
                } else {
                    inner.sessions.retain(|session| session.peer != peer);
                    inner.given += 1;
                    let id = 0x8000 | inner.given;
                    inner.sessions.push(Sess {
                        peer,
                        hello_id: header.session,
                        id,
                        started: false,
                        next_id: 1,
                        last_from_client: 0,
                        unacked: Vec::new(),
                        talked: Instant::now(),
                    });
                    let _ = socket.send_to(&wire::greeting(header.session, wire::STATUS_ACCEPTED), peer);
                }
            }
            Some(&wire::STATUS_GOODBYE) => {
                inner.goodbyes += 1;
                inner.sessions.retain(|session| !(session.peer == peer && session.id == header.session));
            }
            _ => {}
        }
        return;
    }
    let Some(at) = inner.sessions.iter().position(|session| session.peer == peer) else { return };
    if header.flags & wire::ACK != 0 {
        if !inner.sessions[at].started && header.session == inner.sessions[at].hello_id {
            inner.sessions[at].started = true;
            let dump = inner.dump.clone();
            for payload in &dump {
                inner.sent += 1;
                let lose = inner.drop_every > 0 && inner.sent.is_multiple_of(inner.drop_every);
                send_data(socket, &mut inner.sessions[at], payload, lose);
            }
        } else if header.session == inner.sessions[at].id {
            inner.sessions[at].unacked.retain(|(bytes, _)| {
                let id = u16::from_be_bytes([bytes[10], bytes[11]]);
                !wire::covers(header.acked, id)
            });
        }
    }
    if header.flags & wire::ACK_REQUEST != 0 && header.session == inner.sessions[at].id {
        if inner.drop_from_client > 0 {
            inner.drop_from_client -= 1;
            return;
        }
        if header.id == (inner.sessions[at].last_from_client + 1) % wire::MAX_ID {
            inner.sessions[at].last_from_client = header.id;
            let commands: Vec<([u8; 4], Vec<u8>)> =
                wire::commands(payload).map(|(name, body)| (name, body.to_vec())).collect();
            for (name, body) in &commands {
                mix(inner, *name, body);
            }
            inner.received.extend(commands);
        } else if !wire::covers(inner.sessions[at].last_from_client, header.id) {
            // Ahead of its turn: not acknowledged, so the client sends from the lost one again.
            return;
        }
        let reply = Header { flags: wire::ACK, session: header.session, acked: header.id, resend_from: 0, id: 0 };
        let _ = socket.send_to(&wire::datagram(reply, &[]).expect("an ack"), peer);
    }
}

fn u16_at(body: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([body[at], body[at + 1]])
}

fn i32_at(body: &[u8], at: usize) -> i32 {
    i32::from_be_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]])
}

/// A change to an input's sound, set as its mask says, and told to every client. A command too
/// short, for the other mixer, or for a channel it hasn't changes nothing.
fn mix(inner: &mut Inner, name: [u8; 4], body: &[u8]) {
    match (&name, inner.classic) {
        // The mask at 0 (two bytes): 0x0002 the gain at 20, 0x0080 the fader at 40, 0x0100 the
        // mix option at 44; the input at 2 and the channel's number at 8.
        (b"CFSP", false) if body.len() >= 48 => {
            let (mask, input) = (u16_at(body, 0), u16_at(body, 2));
            let source = i64::from_be_bytes(body[8..16].try_into().expect("eight bytes"));
            let Some(sound) = inner.sound.get_mut(&(input, source)) else { return };
            if mask & 0x0002 != 0 {
                sound.gain = i32_at(body, 20);
            }
            if mask & 0x0080 != 0 {
                sound.fader = i32_at(body, 40);
            }
            if mask & 0x0100 != 0 {
                sound.mix = body[44];
            }
            let told = fairlight_source(input, source, *sound);
            inner.to_push.push(told);
        }
        // The mask at 0 (one byte): 1 the mix option at 4, 2 the gain at 6; the input at 2.
        (b"CAMI", true) if body.len() >= 12 => {
            let (mask, input) = (body[0], u16_at(body, 2));
            let Some(sound) = inner.sound.get_mut(&(input, 0)) else { return };
            if mask & 1 != 0 {
                sound.mix = body[4];
            }
            if mask & 2 != 0 {
                sound.gain = i32::from(u16_at(body, 6));
            }
            let told = classic_input(input, *sound);
            inner.to_push.push(told);
        }
        _ => {}
    }
}

fn text(into: &mut [u8], words: &str) {
    into[..words.len()].copy_from_slice(words.as_bytes());
}

pub fn version(major: u16, minor: u16) -> Vec<u8> {
    wire::command(b"_ver", &[(major >> 8) as u8, major as u8, (minor >> 8) as u8, minor as u8])
}

pub fn product(name: &str, model: u8) -> Vec<u8> {
    let mut body = [0u8; 44];
    text(&mut body, name);
    body[40] = model;
    wire::command(b"_pin", &body)
}

pub fn video_mode(mode: u8) -> Vec<u8> {
    wire::command(b"VidM", &[mode, 0, 0, 0])
}

/// The standards it can be set to, as a 2.28 or later switcher lists them (13 bytes each).
pub fn supported(modes: &[u8]) -> Vec<u8> {
    let mut body = vec![0, modes.len() as u8, 0, 0];
    for mode in modes {
        body.extend_from_slice(&[*mode, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    wire::command(b"_VMC", &body)
}

pub fn auto_mode(enabled: bool, detected: bool) -> Vec<u8> {
    wire::command(b"AiVM", &[u8::from(enabled), u8::from(detected), 0, 0])
}

pub fn input(id: u16, name: &str, short: &str) -> Vec<u8> {
    let mut body = [0u8; 36];
    body[..2].copy_from_slice(&id.to_be_bytes());
    text(&mut body[2..22], name);
    text(&mut body[22..26], short);
    wire::command(b"InPr", &body)
}

pub fn program(me: u8, input: u16) -> Vec<u8> {
    wire::command(b"PrgI", &[me, 0, (input >> 8) as u8, input as u8])
}

pub fn preview(me: u8, input: u16) -> Vec<u8> {
    wire::command(b"PrvI", &[me, 0, (input >> 8) as u8, input as u8, 0, 0, 0, 0])
}

pub fn transition(me: u8, running: bool, frames: u8, position: u16) -> Vec<u8> {
    wire::command(b"TrPs", &[me, u8::from(running), frames, 0, (position >> 8) as u8, position as u8, 0, 0])
}

pub fn tally(sources: &[(u16, bool, bool)]) -> Vec<u8> {
    let mut body = vec![0, sources.len() as u8];
    for (source, on_program, on_preview) in sources {
        body.extend_from_slice(&source.to_be_bytes());
        body.push(u8::from(*on_program) | (u8::from(*on_preview) << 1));
    }
    body.resize(body.len().next_multiple_of(4), 0);
    wire::command(b"TlSr", &body)
}

pub fn upstream(me: u8, keyer: u8, fill: u16, key: u16) -> Vec<u8> {
    let mut body = [0u8; 20];
    body[0] = me;
    body[1] = keyer;
    body[6..8].copy_from_slice(&fill.to_be_bytes());
    body[8..10].copy_from_slice(&key.to_be_bytes());
    wire::command(b"KeBP", &body)
}

pub fn upstream_on_air(me: u8, keyer: u8, on_air: bool) -> Vec<u8> {
    wire::command(b"KeOn", &[me, keyer, u8::from(on_air), 0])
}

pub fn dsk_sources(keyer: u8, fill: u16, key: u16) -> Vec<u8> {
    wire::command(b"DskB", &[keyer, 0, (fill >> 8) as u8, fill as u8, (key >> 8) as u8, key as u8, 0, 0])
}

pub fn dsk_properties(keyer: u8, tie: bool, rate: u8, premultiplied: bool) -> Vec<u8> {
    let mut body = [0u8; 20];
    body[..4].copy_from_slice(&[keyer, u8::from(tie), rate, u8::from(premultiplied)]);
    // Clip 50.0 % and gain 70.0 %.
    body[4..8].copy_from_slice(&[0x01, 0xf4, 0x02, 0xbc]);
    wire::command(b"DskP", &body)
}

/// As a 2.29 or later switcher sends it: the frames left are the sixth byte.
pub fn dsk_state(keyer: u8, on_air: bool, in_transition: bool, frames: u8) -> Vec<u8> {
    wire::command(b"DskS", &[keyer, u8::from(on_air), u8::from(in_transition), 0, 1, frames, 0, 0])
}

pub fn macro_slot(index: u16, name: &str) -> Vec<u8> {
    let mut body = vec![(index >> 8) as u8, index as u8, 1, 0, 0, name.len() as u8, 0, 0];
    body.extend_from_slice(name.as_bytes());
    body.resize(body.len().next_multiple_of(4), 0);
    wire::command(b"MPrp", &body)
}

pub fn macro_run(running: bool, index: u16) -> Vec<u8> {
    wire::command(b"MRPr", &[u8::from(running), 0, (index >> 8) as u8, index as u8])
}

/// The stream's state as its bits: 1 idle, 2 connecting, 4 streaming, 0x24 stopping.
pub fn stream_state(bits: u16) -> Vec<u8> {
    wire::command(b"StRS", &[(bits >> 8) as u8, bits as u8, 0, 0])
}

/// The service, its address and its key, as every client is sent them.
pub fn stream_service() -> Vec<u8> {
    let mut body = vec![0u8; 1096];
    text(&mut body[..64], "YouTube");
    text(&mut body[64..576], STREAM_URL);
    text(&mut body[576..1088], STREAM_KEY);
    wire::command(b"SRSU", &body)
}

/// The recording's state as its bits (1 recording, 2 no error) and the seconds there is room
/// for.
pub fn record_state(bits: u16, seconds_left: u32) -> Vec<u8> {
    let mut body = vec![(bits >> 8) as u8, bits as u8, 0, 0];
    body.extend_from_slice(&seconds_left.to_be_bytes());
    wire::command(b"RTMS", &body)
}

pub fn disk(id: u32, seconds_left: u32, status: u16, name: &str) -> Vec<u8> {
    let mut body = vec![0u8; 76];
    body[..4].copy_from_slice(&id.to_be_bytes());
    body[4..8].copy_from_slice(&seconds_left.to_be_bytes());
    body[8..10].copy_from_slice(&status.to_be_bytes());
    text(&mut body[10..74], name);
    wire::command(b"RTMD", &body)
}

/// Which mixer: `_FAC` (Fairlight) or `_AMC` (classic), with its count of inputs first.
pub fn mixer(classic: bool, inputs: u8) -> Vec<u8> {
    wire::command(if classic { b"_AMC" } else { b"_FAC" }, &[inputs, 1, 0, 0])
}

/// A channel of an input on the Fairlight mixer, 52 bytes as a Mini Extreme ISO sends it: the
/// input at 0, the channel's number at 8, stereo (1) or mono (0) at 16, the gain at 20, the
/// balance at 40, the fader at 44, the options it takes at 48, its option at 49. A real one
/// leaves odd bytes in the gaps; so does this.
pub fn fairlight_source(input: u16, source: i64, sound: Sound) -> Vec<u8> {
    let mut body = vec![0u8; 52];
    body[..2].copy_from_slice(&input.to_be_bytes());
    body[2..4].copy_from_slice(&[0x42, 0x50]);
    body[8..16].copy_from_slice(&source.to_be_bytes());
    body[16] = u8::from(source == -65280);
    body[20..24].copy_from_slice(&sound.gain.to_be_bytes());
    body[28] = 6;
    body[42..44].copy_from_slice(&[0xfb, 0x50]);
    body[44..48].copy_from_slice(&sound.fader.to_be_bytes());
    body[48] = sound.takes;
    body[49] = sound.mix;
    wire::command(b"FASP", &body)
}

/// An input on the classic mixer, 16 bytes: the input at 0, its kind at 2 (0 a picture's sound),
/// its option at 8, its gain at 10.
pub fn classic_input(input: u16, sound: Sound) -> Vec<u8> {
    let mut body = vec![0u8; 16];
    body[..2].copy_from_slice(&input.to_be_bytes());
    body[6..8].copy_from_slice(&[0, 2]);
    body[8] = sound.mix;
    body[10..12].copy_from_slice(&(sound.gain as u16).to_be_bytes());
    wire::command(b"AMIP", &body)
}

/// The studio's Fairlight mixer: camera 1 split into mono (left -256, right -255), the other
/// cameras and our fill and key in stereo (-65280), all off, and two microphones that take no
/// AFV, on. Camera 2's fader is down 12 dB, and its gain up 3.
pub fn studio_sound() -> BTreeMap<(u16, i64), Sound> {
    let off = Sound { takes: 7, mix: 1, fader: 0, gain: 0 };
    let mut sound = BTreeMap::new();
    sound.insert((1, -256), off);
    sound.insert((1, -255), off);
    for input in 2..=8 {
        sound.insert((input, -65280), off);
    }
    sound.insert((2, -65280), Sound { fader: -1200, gain: 300, ..off });
    for microphone in [1301, 1302] {
        sound.insert((microphone, -65280), Sound { takes: 3, mix: 2, fader: 0, gain: 0 });
    }
    sound
}

/// A studio's switcher as it stands before a stream: a Mini Extreme ISO in 1080p23.98, two
/// cameras, our fill on input 7 and key on input 8 in downstream keyer 1, off air. `program` is
/// the camera on program.
pub fn studio(on_program: u16) -> Vec<Vec<u8>> {
    let mut first = vec![version(2, 30), product("ATEM Mini Extreme ISO", 0x11), supported(&[4, 5, 8, 9, 10, 13, 27])];
    first.extend([video_mode(8), auto_mode(true, true)]);
    let mut inputs = vec![input(0, "Black", "BLK")];
    for camera in 1..=6 {
        inputs.push(input(camera, &format!("Camera {camera}"), &format!("CAM{camera}")));
    }
    inputs.extend([input(7, "SP Fill", "SPF"), input(8, "SP Key", "SPK"), input(3010, "Media Player 1", "MP1")]);
    let mix = vec![
        program(0, on_program),
        preview(0, 2),
        transition(0, false, 25, 0),
        wire::command(b"TrSS", &[0, 0, 1, 0, 1, 0, 0, 0]),
        upstream(0, 0, 3010, 3011),
        upstream_on_air(0, 0, false),
        tally(&[(on_program, true, false), (2, false, true), (7, false, false)]),
    ];
    let keyers = vec![
        dsk_sources(0, 7, 8),
        dsk_properties(0, false, 12, true),
        dsk_state(0, false, false, 12),
        dsk_sources(1, 3010, 3011),
        dsk_properties(1, false, 25, false),
        dsk_state(1, false, false, 25),
        macro_slot(4, "Open the show"),
        macro_run(false, 0),
    ];
    let sound = studio_sound().into_iter().map(|((input, source), sound)| fairlight_source(input, source, sound));
    let last = vec![
        mixer(false, 10),
        stream_state(1),
        wire::command(b"SRSS", &[0, 0x5b, 0x8d, 0x80, 0, 3, 0, 0]),
        stream_service(),
        record_state(2, 12_000),
        wire::command(b"ISOi", &[1, 0, 0, 0]),
        disk(1, 12_000, 1, "Studio SSD"),
        // One a client has never heard of.
        wire::command(b"Zzzz", &[1, 2, 3, 4]),
    ];
    let audio: Vec<Vec<u8>> = sound.chain([wire::command(b"InCm", &[1, 0, 0, 0])]).collect();
    [first, inputs, mix, keyers, last, audio].iter().map(|commands| commands.concat()).collect()
}
