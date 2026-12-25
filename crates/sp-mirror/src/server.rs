//! The receiver: the control channel's listeners and requests, the one session, and the video
//! stream.
//!
//! The rules it keeps:
//! - One sender at a time. A second is told the receiver is busy and never replaces the first.
//! - With "ask" on, the answer to a sender's first `SETUP` is held until the operator allows
//!   it, so nothing flows before then; no answer in [`ASK_TIME`] is a refusal.
//! - The video port takes one connection, from the address of the sender that was allowed, and
//!   only once that sender has asked for the stream. One it opens again takes the place of the
//!   one before, whose FFmpeg has gone before the new one's starts.
//! - A few connections at once, a few a minute from one address, a time limit on every request,
//!   and only so many requests before a sender is let in; a flood costs this feature, never the
//!   service.
//! - A sender that is only being asked about takes no other's place: several can be asked about
//!   at once, one from each address, and the first allowed is the session.
//!
//! Follows UxPlay's `lib/raop.c`, `lib/raop_handlers.h`, `lib/raop_rtp_mirror.c` and
//! `lib/raop_ntp.c` (copyright (C) 2011-2012 Juho Vähä-Herttua, (C) 2019 dsafa22, modified by
//! Florian Draschbacher, (C) 2021-2026 F. Duncanh; LGPL-2.1-or-later).

use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::decode::{self, Decoder, Kind, Pictures, Stopper, Wanted};
use crate::events::{PerMinute, clean, log, say};
use crate::fairplay::{self, FairPlay};
use crate::keys::{Identity, Pairing, VideoCipher};
use crate::late::{HeldUp, Lateness};
use crate::request::{Bad, Request, Response, read_request};
use crate::sound::{Format, Sound};
use crate::{discovery, events, plists, sound, stream};

/// How long the operator has to answer before a sender is refused.
pub const ASK_TIME: Duration = Duration::from_secs(30);
/// How long a connection with no session may say nothing.
const IDLE_TIME: Duration = Duration::from_secs(30);
/// How long the sender of the session may say nothing at all before it is taken to have gone
/// (its network dropped, its battery ran out). It sends a request about every two seconds and
/// a report on the video stream about every second, whether its picture changes or not, and
/// either counts; until then the room looks at its last picture, standing still.
const HEARTBEAT_TIME: Duration = Duration::from_secs(6);
/// How often that is looked at while a session is on.
const HEARTBEAT_LOOK: Duration = Duration::from_secs(1);
/// How many control connections are served at once.
const MAX_CONNECTIONS: usize = 8;
/// How many of them may come from one address, so that one device cannot take them all.
const MAX_CONNECTIONS_EACH: usize = 3;
/// How many connections one address may open in a minute.
const MAX_PER_MINUTE: usize = 30;
/// How many requests one connection may make before its sender is let in (a proper one makes
/// about ten), and how many one address may make in a minute.
const MAX_REQUESTS: u32 = 100;
const MAX_REQUESTS_ADDRESS: u32 = 300;
/// How long an address the operator refused (Don't Allow) is not asked about again, so that
/// nobody can keep a question in front of the operator.
const REFUSED_TIME: Duration = Duration::from_secs(60);
/// How many senders are asked about at once, one from each address.
const MAX_ASKING: usize = 4;
/// An address that got no answer this often within this time (nobody gave one, or it hung up
/// first) is not asked about again until the first of those is that long ago. Until then it may
/// try again at once.
const MAX_UNANSWERED: usize = 3;
const UNANSWERED_TIME: Duration = Duration::from_secs(120);
/// How often in a minute the operator is told that a sender from one address found another one
/// showing its screen.
const MAX_TOLD_BUSY: u32 = 3;
/// How many times in ten seconds a sender's picture may change size (each is a new FFmpeg).
const MAX_SIZE_CHANGES: usize = 8;
/// How many times in ten seconds a sender may open its video stream (each has an FFmpeg).
const MAX_VIDEOS: usize = 8;
/// How long the end of a video stream is waited for. It takes a few milliseconds: its FFmpeg is
/// ended, and its thread waits for nothing else.
const VIDEO_ENDS_WITHIN: Duration = Duration::from_secs(1);
/// The same where a newer one takes its place. One whose FFmpeg is only just starting can't be
/// ended before it has started, which takes long on a slow computer, and the sender would be put
/// off for it.
const REPLACED_WITHIN: Duration = Duration::from_secs(3);
/// How many times in ten seconds a sender may begin its sound (each is a new FFmpeg).
const MAX_SOUNDS: usize = 8;
/// The size and rate asked of a sender.
const ASK_FPS: u32 = 30;
/// The size asked of the next sender once this computer could not keep up with one.
const SMALLER: (u32, u32) = (1280, 720);

/// How the program was started.
pub struct Config {
    pub name: String,
    pub device_id: String,
    pub ask: bool,
    pub pictures: Wanted,
    pub ffmpeg: PathBuf,
    pub model: String,
    pub features_2: u32,
}

/// What becomes of a sender that is being asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Allowed,
    Denied,
    /// Another one was allowed.
    Busy,
    Stopped,
}

/// A sender the operator is being asked about.
struct Asking {
    id: u32,
    peer: IpAddr,
    verdict: mpsc::Sender<Verdict>,
}

/// The sender that was let in (allowed by the operator, or nobody is asked).
struct Session {
    id: u32,
    name: String,
    peer: IpAddr,
    /// The video stream's cipher, from when the sender asks for the stream until it connects.
    video: Option<VideoCipher>,
    control: Option<TcpStream>,
    /// Its video stream, and when it lately opened one.
    showing: Option<Arc<Video>>,
    videos: Vec<Instant>,
    /// Its sound, while it sends any, and when it lately began to.
    sound: Option<Sound>,
    sounds: Vec<Instant>,
    /// When the video stream or the sound last brought something.
    heard: Arc<Mutex<Instant>>,
    ended: Arc<AtomicBool>,
}

/// A video stream being received, for whoever has to end it: there is one at a time, with one
/// FFmpeg at most.
struct Video {
    stream: TcpStream,
    life: Mutex<Life>,
    changed: Condvar,
}

#[derive(Default)]
struct Life {
    /// It is to end: no FFmpeg may start for it any more.
    over: bool,
    /// Its FFmpeg, while it has one.
    decoder: Option<Stopper>,
    /// Its FFmpeg has gone, and no picture of it comes any more.
    gone: bool,
}

impl Video {
    fn new(stream: TcpStream) -> Arc<Video> {
        Arc::new(Video { stream, life: Mutex::default(), changed: Condvar::new() })
    }

    fn life(&self) -> MutexGuard<'_, Life> {
        self.life.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has it end, whatever its thread waits for: the network, or its FFmpeg. Doesn't wait.
    /// (Shutting the connection wakes its reader at once on a Mac and on Linux; on Windows the
    /// reader finds out as it next looks, [`Reading`].)
    fn stop(&self) {
        let mut life = self.life();
        life.over = true;
        if let Some(decoder) = life.decoder.take() {
            decoder.stop();
        }
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    /// Its thread has started an FFmpeg: `false` when it was told to end meanwhile.
    fn decodes_with(&self, decoder: Stopper) -> bool {
        let mut life = self.life();
        if !life.over {
            life.decoder = Some(decoder);
        }
        !life.over
    }

    /// Waits until its FFmpeg has gone, for `most` at most: whether it has.
    /// (Nothing else may be locked meanwhile.)
    fn ended(&self, most: Duration) -> bool {
        let waited = self.changed.wait_timeout_while(self.life(), most, |life| !life.gone);
        waited.unwrap_or_else(PoisonError::into_inner).0.gone
    }
}

/// How often the reader of a video stream that brings nothing looks whether it is to end.
const LOOKS_EVERY: Duration = Duration::from_millis(200);

/// A video stream's connection, for its thread to read from: at its end once the stream is to
/// end. On Windows, shutting a connection doesn't wake a thread that is reading from it: it would
/// read on until the sender closed its side.
struct Reading<'a>(&'a Video);

impl Read for Reading<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        loop {
            match (&self.0.stream).read(into) {
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if self.0.life().over {
                        return Ok(0);
                    }
                }
                other => return other,
            }
        }
    }
}

/// Held by a video stream's thread for as long as an FFmpeg may run for it.
struct Runs(Arc<Video>);

impl Drop for Runs {
    fn drop(&mut self) {
        self.0.life().gone = true;
        self.0.changed.notify_all();
    }
}

struct State {
    session: Option<Session>,
    asking: Vec<Asking>,
    /// The requests made before a sender was let in, and the times the operator was told that a
    /// sender found another one there.
    requests: PerMinute,
    told_busy: PerMinute,
    /// When each address lately opened a connection.
    recent: Vec<(IpAddr, Instant)>,
    /// The addresses of the control connections being served.
    serving: Vec<IpAddr>,
    /// The addresses refused lately, when, and whether the operator has been told that one
    /// tried again.
    refused: Vec<(IpAddr, Instant, bool)>,
    /// The addresses that asked and got no answer, when, and the same.
    unanswered: Vec<(IpAddr, Instant, bool)>,
}

impl State {
    fn new() -> State {
        let now = Instant::now();
        State {
            session: None,
            asking: Vec::new(),
            requests: PerMinute::new(now),
            told_busy: PerMinute::new(now),
            recent: Vec::new(),
            serving: Vec::new(),
            refused: Vec::new(),
            unanswered: Vec::new(),
        }
    }
}

/// Why a sender is turned away without being asked about, and whether the operator is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TurnedAway {
    why: &'static str,
    tell: bool,
}

pub struct Shared {
    config: Config,
    identity: Identity,
    public_key: [u8; 32],
    pub pictures: Arc<Pictures>,
    /// This computer could not decode a sender's pictures as fast as they came.
    behind: Arc<AtomicBool>,
    state: Mutex<State>,
    next_id: AtomicU32,
    pub control_port: u16,
    pub video_port: u16,
}

/// The listeners, bound and not yet served.
pub struct Listeners {
    control: Vec<TcpListener>,
    video: Vec<TcpListener>,
}

fn listen(address: IpAddr, port: u16) -> std::io::Result<TcpListener> {
    let socket = socket2::Socket::new(
        if address.is_ipv4() { socket2::Domain::IPV4 } else { socket2::Domain::IPV6 },
        socket2::Type::STREAM,
        None,
    )?;
    if address.is_ipv6() {
        socket.set_only_v6(true)?;
    }
    #[cfg(not(windows))]
    socket.set_reuse_address(true)?;
    socket.bind(&SocketAddr::new(address, port).into())?;
    socket.listen(16)?;
    Ok(socket.into())
}

/// Binds the control and video ports: on 127.0.0.1 only, or on every interface (IPv4 and IPv6,
/// which senders often use). The ports asked for, or the next free ones.
pub fn bind(open: bool, port: u16) -> std::io::Result<(Listeners, u16, u16)> {
    let addresses: &[IpAddr] = if open {
        &[IpAddr::V4(Ipv4Addr::UNSPECIFIED), IpAddr::V6(Ipv6Addr::UNSPECIFIED)]
    } else {
        &[IpAddr::V4(Ipv4Addr::LOCALHOST)]
    };
    let attempt = |control: u16, video: u16| -> std::io::Result<(Listeners, u16, u16)> {
        let first_control = listen(addresses[0], control)?;
        let control = first_control.local_addr()?.port();
        let first_video = listen(addresses[0], video)?;
        let video = first_video.local_addr()?.port();
        let mut listeners = Listeners { control: vec![first_control], video: vec![first_video] };
        for address in &addresses[1..] {
            // IPv6 may be switched off on a computer; the receiver then works over IPv4 alone.
            match (listen(*address, control), listen(*address, video)) {
                (Ok(c), Ok(v)) => {
                    listeners.control.push(c);
                    listeners.video.push(v);
                }
                (Err(error), _) | (_, Err(error)) if error.kind() == std::io::ErrorKind::AddrInUse => {
                    return Err(error);
                }
                _ => log("IPv6 is not available on this computer; listening on IPv4 only"),
            }
        }
        Ok((listeners, control, video))
    };
    let mut last = None;
    if port != 0 {
        for step in 0..5_u16 {
            let Some(control) = port.checked_add(step * 10) else { break };
            let Some(video) = control.checked_add(1) else { break };
            match attempt(control, video) {
                Ok(bound) => return Ok(bound),
                Err(error) => last = Some(error),
            }
        }
    }
    for _ in 0..5 {
        match attempt(0, 0) {
            Ok(bound) => return Ok(bound),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::AddrInUse.into()))
}

impl Shared {
    pub fn new(config: Config, identity: Identity, control_port: u16, video_port: u16) -> Arc<Shared> {
        let public_key = identity.public();
        Arc::new(Shared {
            config,
            identity,
            public_key,
            pictures: Arc::new(Pictures::default()),
            behind: Arc::default(),
            state: Mutex::new(State::new()),
            next_id: AtomicU32::new(1),
            control_port,
            video_port,
        })
    }

    pub fn record(&self) -> discovery::Record<'_> {
        discovery::Record {
            name: &self.config.name,
            device_id: &self.config.device_id,
            public_key: self.public_key(),
            model: &self.config.model,
            features_2: self.config.features_2,
        }
    }

    fn public_key(&self) -> &[u8; 32] {
        &self.public_key
    }

    /// Whether the operator is asked about each sender.
    pub fn asks(&self) -> bool {
        self.config.ask
    }

    pub fn model(&self) -> &str {
        &self.config.model
    }

    /// The operator's answer to a sender that asked.
    pub fn answer(&self, id: u32, allow: bool) {
        if let Ok(state) = self.state.lock()
            && let Some(asking) = state.asking.iter().find(|asking| asking.id == id)
        {
            let _ = asking.verdict.send(if allow { Verdict::Allowed } else { Verdict::Denied });
        }
    }

    /// Ends the session now connected, as the operator's Stop does, and every question.
    pub fn stop(&self) {
        if let Ok(state) = self.state.lock() {
            for asking in &state.asking {
                let _ = asking.verdict.send(Verdict::Stopped);
            }
        }
        let id = self.state.lock().ok().and_then(|state| state.session.as_ref().map(|session| session.id));
        if let Some(id) = id {
            self.end(id, "stopped here");
        }
    }

    /// Ends a session, if it is still the one: its connections close, its threads stop, and
    /// SoftPresenter is told.
    fn end(&self, id: u32, why: &str) {
        self.close(id, why, true);
    }

    /// As [`Shared::end`], for a video stream that ended: only if it is the session's still. One
    /// whose place a newer one took ends alone.
    fn end_with(&self, id: u32, video: &Arc<Video>, why: &str) {
        self.close_if(id, why, true, |session| session.showing.as_ref().is_some_and(|now| Arc::ptr_eq(now, video)));
    }

    /// As [`Shared::end`]; with `hang_up` false the control connection is left open, for the
    /// answer still to be written on it.
    fn close(&self, id: u32, why: &str, hang_up: bool) {
        self.close_if(id, why, hang_up, |_| true);
    }

    fn close_if(&self, id: u32, why: &str, hang_up: bool, is_it: impl Fn(&Session) -> bool) {
        let session = {
            let Ok(mut state) = self.state.lock() else { return };
            state.session.take_if(|session| session.id == id && is_it(session))
        };
        let Some(mut session) = session else { return };
        // Its sound first: nothing of it comes once the session is said to be over.
        drop(session.sound.take());
        session.ended.store(true, Ordering::Relaxed);
        if hang_up && let Some(control) = &session.control {
            let _ = control.shutdown(Shutdown::Both);
        }
        // Then its pictures: once it is said to be over, no FFmpeg runs for it.
        if let Some(video) = &session.showing {
            video.stop();
            if !video.ended(VIDEO_ENDS_WITHIN) {
                log("the video stream has not ended yet");
            }
        }
        self.pictures.forget(id);
        log(format!("session {id} ended: {why}"));
        say(json!({ "event": "stopped", "id": id, "name": session.name, "why": why }));
    }

    /// Begins to ask about a sender from this address: the question's number, and where its
    /// answer comes. Not while one shows its screen, nor about an address refused lately or one
    /// that keeps asking and gets no answer.
    fn ask(&self, peer: IpAddr, now: Instant) -> Result<(u32, mpsc::Receiver<Verdict>), TurnedAway> {
        let Ok(mut state) = self.state.lock() else { return Err(TurnedAway { why: "busy", tell: false }) };
        let state = &mut *state;
        let within = |at: Instant, time| now.saturating_duration_since(at) < time;
        if let Some((.., told)) =
            state.refused.iter_mut().find(|(address, at, _)| *address == peer && within(*at, REFUSED_TIME))
        {
            return Err(TurnedAway { why: "denied_lately", tell: !std::mem::replace(told, true) });
        }
        state.unanswered.retain(|(_, at, _)| within(*at, UNANSWERED_TIME));
        let mut times: Vec<_> = state.unanswered.iter_mut().filter(|(address, ..)| *address == peer).collect();
        if times.len() >= MAX_UNANSWERED {
            // Told once, for as long as it goes on.
            let tell = times.iter().all(|(.., told)| !*told);
            times.iter_mut().for_each(|(.., told)| *told = true);
            return Err(TurnedAway { why: "keeps_asking", tell });
        }
        if state.session.is_some()
            || state.asking.len() >= MAX_ASKING
            || state.asking.iter().any(|asking| asking.peer == peer)
        {
            return Err(TurnedAway { why: "busy", tell: state.told_busy.count(peer, now) <= MAX_TOLD_BUSY });
        }
        let (verdict, answers) = mpsc::channel();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        state.asking.push(Asking { id, peer, verdict });
        Ok((id, answers))
    }

    /// The question about a sender is over.
    fn asked(&self, id: u32, verdict: Option<Verdict>, now: Instant) {
        let Ok(mut state) = self.state.lock() else { return };
        let Some(at) = state.asking.iter().position(|asking| asking.id == id) else { return };
        let peer = state.asking.remove(at).peer;
        let list = match verdict {
            Some(Verdict::Denied) => &mut state.refused,
            None => &mut state.unanswered,
            Some(Verdict::Allowed) => {
                state.unanswered.retain(|(address, ..)| *address != peer);
                return;
            }
            _ => return,
        };
        list.retain(|(_, at, _)| now.saturating_duration_since(*at) < REFUSED_TIME.max(UNANSWERED_TIME));
        if list.len() < 256 {
            list.push((peer, now, false));
        }
    }

    /// Makes this the session, unless there is one. The senders still being asked about are told
    /// that another one was let in.
    fn let_in(&self, session: Session) -> bool {
        let Ok(mut state) = self.state.lock() else { return false };
        if state.session.is_some() {
            return false;
        }
        for asking in &state.asking {
            let _ = asking.verdict.send(Verdict::Busy);
        }
        state.session = Some(session);
        true
    }

    /// Counts a request from a sender not let in, the connection's `number`th: `false` when it
    /// is one too many.
    fn may_request(&self, peer: IpAddr, number: u32) -> bool {
        let Ok(mut state) = self.state.lock() else { return false };
        state.requests.count(peer, Instant::now()) <= MAX_REQUESTS_ADDRESS && number <= MAX_REQUESTS
    }

    /// Does something with the sound of a session, if it is still the one.
    fn with_sound<T>(&self, id: u32, act: impl FnOnce(&mut Option<Sound>) -> T) -> Option<T> {
        let mut state = self.state.lock().ok()?;
        state.session.as_mut().filter(|session| session.id == id).map(|session| act(&mut session.sound))
    }

    /// Whether the session's video stream or its sound has brought anything lately.
    fn stream_heard(&self, id: u32) -> bool {
        self.state
            .lock()
            .ok()
            .and_then(|state| {
                let session = state.session.as_ref().filter(|session| session.id == id)?;
                session.heard.lock().ok().map(|heard| heard.elapsed() < HEARTBEAT_TIME)
            })
            .unwrap_or(false)
    }

    /// The largest picture asked of a sender.
    fn size_asked(&self) -> (u32, u32) {
        if self.behind.load(Ordering::Relaxed) { SMALLER } else { (decode::MAX_WIDTH, decode::MAX_HEIGHT) }
    }

    /// True when this address may open another connection now.
    fn admit(&self, peer: IpAddr) -> bool {
        let Ok(mut state) = self.state.lock() else { return false };
        let now = Instant::now();
        state.recent.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(60));
        if state.recent.iter().filter(|(address, _)| *address == peer).count() >= MAX_PER_MINUTE {
            return false;
        }
        // The list itself is bounded: a flood from many addresses is refused too.
        if state.recent.len() >= MAX_PER_MINUTE * 16 {
            return false;
        }
        state.recent.push((peer, now));
        true
    }

    /// Takes a place among the control connections served, if there is one for this address.
    fn take_place(&self, peer: IpAddr) -> bool {
        let Ok(mut state) = self.state.lock() else { return false };
        if state.serving.len() >= MAX_CONNECTIONS
            || state.serving.iter().filter(|address| **address == peer).count() >= MAX_CONNECTIONS_EACH
        {
            return false;
        }
        state.serving.push(peer);
        true
    }

    fn give_place(&self, peer: IpAddr) {
        if let Ok(mut state) = self.state.lock()
            && let Some(at) = state.serving.iter().position(|address| *address == peer)
        {
            state.serving.swap_remove(at);
        }
    }
}

/// Serves the listeners on threads of their own, for as long as the program runs.
pub fn serve(shared: &Arc<Shared>, listeners: Listeners) {
    for listener in listeners.control {
        let shared = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(peer) = stream.peer_addr() else { continue };
                if !shared.admit(peer.ip()) || !shared.take_place(peer.ip()) {
                    // Too many: closed without a word.
                    continue;
                }
                let place = Place { shared: shared.clone(), peer: peer.ip() };
                let shared = shared.clone();
                std::thread::spawn(move || control_connection(&shared, stream, peer, place));
            }
        });
    }
    for listener in listeners.video {
        let shared = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Ok(peer) = stream.peer_addr() else { continue };
                if !shared.admit(peer.ip()) {
                    continue;
                }
                let shared = shared.clone();
                // Only the expected connection gets past the first lines of this; a newer one
                // takes the older one's place.
                std::thread::spawn(move || video_connection(&shared, stream, peer));
            }
        });
    }
}

/// A control connection's place among those served ([`Shared::take_place`]), given back when
/// it is dropped: before the sender can know the connection is over (before an answer that
/// closes it is written, and before it is closed), so that a sender may connect again at once,
/// and also when the connection's thread panics. Given back after, a sender quick to connect
/// again found its address still holding every place, and was closed without a word. A
/// session ended from elsewhere (the operator's Stop, its video stream failing) is shut by
/// that thread ([`Shared::end`]), and its place is given back a moment later, when the
/// connection's own thread finds it shut.
struct Place {
    shared: Arc<Shared>,
    peer: IpAddr,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.shared.give_place(self.peer);
    }
}

/// What one control connection knows.
struct Connection {
    fairplay: FairPlay,
    pairing: Pairing,
    /// The session this connection began, its key, where the decrypting of its sound begins, and
    /// its timing port.
    session: Option<(u32, [u8; 16], [u8; 16], u16)>,
}

fn control_connection(shared: &Arc<Shared>, stream: TcpStream, peer: SocketAddr, place: Place) {
    let mut place = Some(place);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);
    events::about_stranger(peer.ip());
    log(format!("a connection from {}", peer.ip()));
    let mut connection = Connection { fairplay: FairPlay::default(), pairing: Pairing::default(), session: None };
    let mut pending = Vec::new();
    let mut asked = Instant::now();
    let mut requests = 0;
    let why = loop {
        let quiet = if connection.session.is_some() { HEARTBEAT_LOOK } else { IDLE_TIME };
        let request = match read_request(&mut &stream, &mut pending, quiet) {
            Ok(request) => request,
            // Looked at every second, so the time is counted from the last thing that came,
            // here, on the video stream or as sound, and not from one to the other.
            Err(Bad::Quiet)
                if connection
                    .session
                    .is_some_and(|(id, ..)| asked.elapsed() < HEARTBEAT_TIME || shared.stream_heard(id)) =>
            {
                continue;
            }
            Err(Bad::Closed) => break "the sender closed the connection".to_owned(),
            Err(Bad::Quiet) => break "nothing came from the sender for too long".to_owned(),
            Err(Bad::Refused(reason)) => {
                log(format!("a request from {} was refused: {reason}", peer.ip()));
                break "a request was not understood".to_owned();
            }
            Err(Bad::Io(kind)) => break format!("the connection failed ({kind:?})"),
        };
        asked = Instant::now();
        if connection.session.is_none() {
            requests += 1;
            if !shared.may_request(peer.ip(), requests) {
                break "too many requests before it was let in".to_owned();
            }
        }
        if request.url != "/feedback" {
            log(format!("{} {} ({} bytes)", request.method, clean(&request.url, "?"), request.body.len()));
        }
        let mut response = handle(shared, &stream, peer, &mut connection, &request);
        if request.cseq.is_some() && request.method != "RECORD" {
            response = response.header("Audio-Jack-Status", "connected; type=digital");
        }
        if response.code() != 200 {
            log(format!("answered {}", response.code()));
        }
        if response.close {
            drop(place.take());
        }
        if (&stream).write_all(&response.to_bytes(&request.protocol, request.cseq)).is_err() {
            break "the connection failed while answering".to_owned();
        }
        if response.close {
            break "the session was closed".to_owned();
        }
    };
    drop(place);
    let _ = stream.shutdown(Shutdown::Both);
    match connection.session {
        Some((id, ..)) => shared.end(id, &why),
        None => log(format!("the connection from {} ended: {why}", peer.ip())),
    }
}

fn bad_request() -> Response {
    Response::status(400, "Bad Request")
}

fn octets(bytes: &[u8]) -> Response {
    Response::with_body("application/octet-stream", bytes.to_vec())
}

fn handle(
    shared: &Arc<Shared>,
    stream: &TcpStream,
    peer: SocketAddr,
    connection: &mut Connection,
    request: &Request,
) -> Response {
    if request.protocol != "RTSP/1.0" {
        return Response::status(501, "Not Implemented");
    }
    match (request.method.as_str(), request.url.as_str()) {
        ("GET", url) if url == "/info" || url.starts_with("/info?") => {
            let asks_txt = request.content_type.is_some()
                && plists::parse(&request.body).is_some_and(|body| plists::asks_for_txt(&body));
            let answer = if asks_txt {
                plists::info_txt(&shared.record().airplay_txt_bytes())
            } else {
                let (width, height) = shared.size_asked();
                plists::info(&plists::Info {
                    name: &shared.config.name,
                    device_id: &shared.config.device_id,
                    public_key: shared.public_key(),
                    features: discovery::features(shared.config.features_2),
                    width,
                    height,
                    fps: ASK_FPS,
                })
            };
            Response::with_body("application/x-apple-binary-plist", plists::to_bytes(&answer))
        }
        ("POST", "/pair-setup") => {
            if request.body.len() != 32 {
                return bad_request();
            }
            octets(shared.public_key())
        }
        ("POST", "/pair-verify") => pair_verify(shared, connection, &request.body),
        ("POST", "/fp-setup") => {
            if let Ok(message) = <&[u8; fairplay::SETUP_LEN]>::try_from(request.body.as_slice()) {
                match connection.fairplay.setup(message) {
                    Ok(answer) => {
                        log(format!("FairPlay: first message, mode {}", message[14]));
                        octets(&answer)
                    }
                    Err(_) => Response::status(501, "Not Implemented"),
                }
            } else if let Ok(message) = <&[u8; fairplay::HANDSHAKE_LEN]>::try_from(request.body.as_slice()) {
                match connection.fairplay.handshake(message) {
                    Ok(answer) => {
                        log("FairPlay: second message");
                        octets(&answer)
                    }
                    Err(_) => Response::status(501, "Not Implemented"),
                }
            } else {
                bad_request()
            }
        }
        ("SETUP", _) => setup(shared, stream, peer, connection, &request.body),
        ("RECORD", _) => {
            Response::ok().header("Audio-Latency", "0").header("Audio-Jack-Status", "connected; type=analog")
        }
        ("GET_PARAMETER", _) => {
            if request.content_type.is_none() {
                return Response::status(451, "Parameter not understood");
            }
            if request.content_type.as_deref() == Some("text/parameters") && request.body.starts_with(b"volume\r\n") {
                return Response::with_body("text/parameters", b"volume: 0.000000\r\n".to_vec());
            }
            Response::ok()
        }
        ("SET_PARAMETER", _) => {
            if request.content_type.is_none() {
                return Response::status(451, "Parameter not understood");
            }
            Response::ok()
        }
        ("OPTIONS", _) => {
            Response::ok().header("Public", "SETUP, RECORD, FLUSH, TEARDOWN, OPTIONS, GET_PARAMETER, SET_PARAMETER")
        }
        ("FLUSH", _) => {
            if let Some((id, ..)) = connection.session {
                shared.with_sound(id, |sound| sound.as_ref().map(Sound::flush));
            }
            Response::ok()
        }
        ("POST", "/feedback" | "/audioMode") => Response::ok(),
        ("TEARDOWN", _) => {
            let (sound, video) = plists::teardown(&request.body);
            let response = Response::ok().header("Connection", "close");
            if sound && !video {
                // Only the sound stream stops.
                if let Some((id, ..)) = connection.session {
                    drop(shared.with_sound(id, Option::take));
                }
                return response;
            }
            // The video stream, or (as iOS 27 sends it) everything: the session is over.
            if let Some((id, ..)) = connection.session.take() {
                shared.close(id, "the sender stopped", false);
            }
            response.closing()
        }
        _ => Response::status(501, "Not Implemented"),
    }
}

fn pair_verify(shared: &Arc<Shared>, connection: &mut Connection, body: &[u8]) -> Response {
    if body.len() != 68 {
        return bad_request();
    }
    match body[0] {
        1 => {
            let (Ok(their_key), Ok(their_identity)) =
                (<&[u8; 32]>::try_from(&body[4..36]), <&[u8; 32]>::try_from(&body[36..68]))
            else {
                return bad_request();
            };
            match connection.pairing.start(&shared.identity, their_key, their_identity) {
                Some(answer) => {
                    log("pairing: keys exchanged");
                    octets(&answer)
                }
                None => bad_request(),
            }
        }
        0 => {
            let Ok(signature) = <&[u8; 64]>::try_from(&body[4..68]) else { return bad_request() };
            if connection.pairing.finish(signature) {
                log("pairing: the sender's signature checked");
                Response::with_body("application/octet-stream", Vec::new())
            } else {
                log("pairing: the sender's signature was wrong");
                bad_request().closing()
            }
        }
        _ => bad_request(),
    }
}

fn setup(
    shared: &Arc<Shared>,
    stream: &TcpStream,
    peer: SocketAddr,
    connection: &mut Connection,
    body: &[u8],
) -> Response {
    let Some(setup) = plists::parse(body).as_ref().and_then(plists::setup) else { return bad_request() };
    if setup.bad_keys {
        return bad_request();
    }
    if let Some(asked) = &setup.session {
        if connection.session.is_some() {
            return bad_request();
        }
        let Ok(key) = connection.fairplay.decrypt(&asked.ekey) else {
            log("SETUP came before the FairPlay messages");
            return bad_request();
        };
        let key = connection.pairing.session_key(key);
        let name = clean(&asked.name, "A device");
        let model = clean(&asked.model, "unknown");
        let id = if shared.config.ask {
            match ask(shared, stream, peer.ip(), &name, &model) {
                Ok(id) => id,
                Err(answer) => return answer,
            }
        } else {
            shared.next_id.fetch_add(1, Ordering::Relaxed)
        };
        let ended = Arc::new(AtomicBool::new(false));
        let begun = shared.let_in(Session {
            id,
            name: name.clone(),
            peer: peer.ip(),
            video: None,
            control: stream.try_clone().ok(),
            showing: None,
            videos: Vec::new(),
            sound: None,
            sounds: Vec::new(),
            heard: Arc::new(Mutex::new(Instant::now())),
            ended: ended.clone(),
        });
        if !begun {
            let tell = shared
                .state
                .lock()
                .is_ok_and(|mut state| state.told_busy.count(peer.ip(), Instant::now()) <= MAX_TOLD_BUSY);
            // (One that was asked about is always told of: its question goes with this.)
            return turned_away(&name, shared.config.ask.then_some(id), TurnedAway { why: "busy", tell });
        }
        events::let_in();
        say(json!({ "event": "connected", "id": id, "name": name, "model": model }));
        let timing = start_timing(peer.ip(), asked.timing_port, shared.control_port, ended);
        connection.session = Some((id, key, asked.eiv, timing));
    }
    let mut ports = plists::Ports { timing: 0, video: shared.video_port, sound_data: 0, sound_control: 0 };
    if !setup.streams.is_empty() {
        let Some((id, key, iv, _)) = connection.session else {
            log("SETUP asked for streams before a session");
            return bad_request().closing();
        };
        for wanted in &setup.streams {
            match wanted {
                plists::Stream::Video { connection_id } => {
                    let Ok(mut state) = shared.state.lock() else { return bad_request() };
                    let Some(session) = state.session.as_mut().filter(|session| session.id == id) else {
                        return bad_request().closing();
                    };
                    session.video = Some(VideoCipher::new(&key, *connection_id));
                    log("the sender asked for the video stream");
                }
                plists::Stream::Sound { .. } => {
                    (ports.sound_data, ports.sound_control) = start_sound(shared, id, key, iv, wanted);
                }
                plists::Stream::Other(kind) => log(format!("the sender asked for a stream of kind {kind}; ignored")),
            }
        }
    }
    if let Some((.., timing)) = connection.session {
        ports.timing = timing;
    }
    Response::with_body("application/x-apple-binary-plist", plists::to_bytes(&plists::setup_answer(&setup, &ports)))
}

/// Tells a sender it can't show its screen now, and the operator if need be; `id` is that of its
/// question, if there was one.
fn turned_away(name: &str, id: Option<u32>, because: TurnedAway) -> Response {
    log(format!("{name} was turned away: {}", because.why));
    if because.tell || id.is_some() {
        say(json!({ "event": "refused", "id": id, "name": name, "why": because.why }));
    }
    Response::status(453, "Not Enough Bandwidth").closing()
}

/// Asks the operator about a sender and waits for the answer: the number it is let in with, or
/// what the sender is answered instead.
fn ask(shared: &Shared, stream: &TcpStream, peer: IpAddr, name: &str, model: &str) -> Result<u32, Response> {
    let asked_at = Instant::now();
    let (id, answers) = shared.ask(peer, asked_at).map_err(|because| turned_away(name, None, because))?;
    log(format!("{name} ({model}) asks to show its screen; holding the answer for the operator"));
    say(json!({ "event": "asks", "id": id, "name": name, "model": model }));
    let verdict = wait_for_answer(stream, &answers);
    let waited = asked_at.elapsed();
    let why = match verdict {
        Some(Verdict::Allowed) => None,
        Some(Verdict::Denied) => Some("denied"),
        Some(Verdict::Busy) => Some("busy"),
        Some(Verdict::Stopped) => Some("stopped"),
        None if waited >= ASK_TIME => Some("timeout"),
        None => Some("gone"),
    };
    shared.asked(id, verdict, Instant::now());
    let Some(why) = why else {
        log(format!("allowed; the sender waited {} ms for the answer", waited.as_millis()));
        return Ok(id);
    };
    log(format!("question {id} ended: {why}; the sender waited {} ms", waited.as_millis()));
    say(json!({ "event": "refused", "id": id, "name": name, "why": why }));
    Err(Response::status(401, "Unauthorized").closing())
}

/// Waits for the operator: `None` when the time ran out or the sender went away.
fn wait_for_answer(stream: &TcpStream, answers: &mpsc::Receiver<Verdict>) -> Option<Verdict> {
    let started = Instant::now();
    let mut probe = [0_u8; 1];
    while started.elapsed() < ASK_TIME {
        match answers.recv_timeout(Duration::from_millis(200)) {
            Ok(verdict) => return Some(verdict),
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        // A sender that hangs up while waiting is not waited for.
        let _ = stream.set_nonblocking(true);
        let gone = matches!(stream.peek(&mut probe), Ok(0));
        let _ = stream.set_nonblocking(false);
        if gone {
            return None;
        }
    }
    None
}

/// Where a session's own sockets are bound: every interface of the sender's kind of address,
/// or this computer only when the sender is on it (test runs).
fn our_side(peer: IpAddr) -> IpAddr {
    match peer {
        IpAddr::V4(address) if address.is_loopback() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(address) if address.is_loopback() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    }
}

/// A UDP socket for a session, of the sender's address family: on the port wished for (when the
/// control port was fixed), or any.
fn session_socket(peer: IpAddr, wish: Option<u16>) -> Option<UdpSocket> {
    let address = our_side(peer);
    wish.and_then(|port| UdpSocket::bind((address, port)).ok()).or_else(|| UdpSocket::bind((address, 0)).ok())
}

fn port_after(control_port: u16, step: u16) -> Option<u16> {
    // Fixed ports only beside the usual control port, so a firewall rule can name them.
    control_port.is_multiple_of(10).then(|| control_port.checked_add(step)).flatten()
}

/// Asks the sender the time every three seconds, as a receiver is expected to, until the
/// session ends. The answers are read and dropped: pictures and sound carry times on the one clock,
/// so putting them in step needs nothing from them.
fn start_timing(peer: IpAddr, their_port: u16, control_port: u16, ended: Arc<AtomicBool>) -> u16 {
    let Some(socket) = session_socket(peer, port_after(control_port, 2)) else { return 0 };
    let port = socket.local_addr().map(|address| address.port()).unwrap_or(0);
    if their_port == 0 {
        return port;
    }
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));
    std::thread::spawn(move || {
        let mut answer = [0_u8; 128];
        let mut last: Option<Instant> = None;
        while !ended.load(Ordering::Relaxed) {
            if last.is_none_or(|at| at.elapsed() >= Duration::from_secs(3)) {
                last = Some(Instant::now());
                let _ = socket.send_to(&timing_request(SystemTime::now()), (peer, their_port));
            }
            let _ = socket.recv_from(&mut answer);
        }
    });
    port
}

/// A request for the sender's time: 32 bytes, with ours (seconds since 1900 and a fraction, big
/// end first) in the last eight.
fn timing_request(now: SystemTime) -> [u8; 32] {
    let mut request = [0_u8; 32];
    request[..4].copy_from_slice(&[0x80, 0xd2, 0x00, 0x07]);
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs().wrapping_add(2_208_988_800) as u32;
    let fraction = ((u64::from(since.subsec_nanos()) << 32) / 1_000_000_000) as u32;
    request[24..28].copy_from_slice(&seconds.to_be_bytes());
    request[28..].copy_from_slice(&fraction.to_be_bytes());
    request
}

/// Takes the sender's sound from now on, in place of any it was sending: gives the ports for its
/// packets and for its control channel, or 0 for both when there is none to give.
fn start_sound(shared: &Shared, id: u32, key: [u8; 16], iv: [u8; 16], asked: &plists::Stream) -> (u16, u16) {
    let plists::Stream::Sound { compression, samples, rate, control_port } = *asked else { return (0, 0) };
    let before = {
        let Ok(mut state) = shared.state.lock() else { return (0, 0) };
        let Some(session) = state.session.as_mut().filter(|session| session.id == id) else { return (0, 0) };
        session.sounds.retain(|at| at.elapsed() < Duration::from_secs(10));
        if session.sounds.len() >= MAX_SOUNDS {
            log("the sender asked for its sound too often; not started again");
            return (0, 0);
        }
        session.sounds.push(Instant::now());
        (session.sound.take(), session.peer, session.heard.clone())
    };
    let (sound, peer, heard) = before;
    // It ends before the next begins, and its ports are free again.
    drop(sound);
    let (Some(data), Some(control)) = (
        session_socket(peer, port_after(shared.control_port, 3)),
        session_socket(peer, port_after(shared.control_port, 4)),
    ) else {
        return (0, 0);
    };
    let port = |socket: &UdpSocket| socket.local_addr().map(|address| address.port()).unwrap_or(0);
    let ports = (port(&data), port(&control));
    let format = Format::asked(compression, samples, rate);
    match format {
        Some(format) => log(format!("the sender asked for the sound stream: {}", format.name())),
        None => {
            log(format!("the sound is in a format not known here ({compression}, {samples}, {rate:?})"));
            say(json!({ "event": "no_sound", "id": id, "why": "format" }));
        }
    }
    let sound = Sound::start(sound::Start {
        peer,
        their_control: control_port,
        data,
        control,
        format,
        key,
        iv,
        session: id,
        pictures: shared.pictures.clone(),
        ffmpeg: shared.config.ffmpeg.clone(),
        heard,
    });
    // The session may have ended meanwhile: its sound then ends here, as it is dropped.
    if let Ok(mut state) = shared.state.lock()
        && let Some(session) = state.session.as_mut().filter(|session| session.id == id)
    {
        session.sound = Some(sound);
    }
    ports
}

/// How a stream's pictures go on to SoftPresenter.
enum Way {
    /// Decoded here, by FFmpeg.
    Decoded(Decoder),
    /// As they are, for the computer's own decoder: with the parameter sets in front of the
    /// first. `lost` is since when pictures are left out, SoftPresenter having taken none for
    /// too long: the rest are made from them, so it starts again at the next whole picture.
    Coded { first: bool, lost: Option<Instant> },
}

/// How long after a stall a whole picture is waited for before the session ends: a phone may
/// send none until something calls for it, and the room must not look at a still one.
const WHOLE_WITHIN: Duration = Duration::from_secs(3);

impl Way {
    fn start(shared: &Shared, settings: &stream::Settings, session: u32) -> std::io::Result<Way> {
        let kind = match shared.config.pictures {
            Wanted::H264 if decode::chip_takes(settings) => return Ok(Way::Coded { first: true, lost: None }),
            Wanted::H264 | Wanted::Nv12 => Kind::Nv12,
            Wanted::Rgba => Kind::Rgba,
        };
        let (pictures, behind) = (shared.pictures.clone(), shared.behind.clone());
        Decoder::start(&shared.config.ffmpeg, settings, kind, session, pictures, behind).map(Way::Decoded)
    }

    /// The size its pictures are shown at.
    fn size(&self, settings: &stream::Settings) -> (u32, u32) {
        match self {
            Way::Decoded(decoder) => (decoder.width, decoder.height),
            Way::Coded { .. } => (settings.width, settings.height),
        }
    }
}

fn video_connection(shared: &Arc<Shared>, stream: TcpStream, peer: SocketAddr) {
    events::about_stranger(peer.ip());
    let Ok(video) = stream.try_clone().map(Video::new) else { return };
    // Only the sender that was allowed, and only once it has asked for the stream.
    let expected = {
        let Ok(mut state) = shared.state.lock() else { return };
        match state.session.as_mut() {
            Some(session) if session.peer == peer.ip() && session.video.is_some() => {
                session.videos.retain(|at| at.elapsed() < Duration::from_secs(10));
                session.videos.push(Instant::now());
                let too_often = session.videos.len() > MAX_VIDEOS;
                let older = session.showing.replace(video.clone());
                let (ended, heard) = (session.ended.clone(), session.heard.clone());
                session.video.take().map(|cipher| (session.id, cipher, ended, heard, older, too_often))
            }
            _ => None,
        }
    };
    let Some((id, mut cipher, ended, heard, older, too_often)) = expected else {
        log(format!("a video connection from {} that nobody was expecting was closed", peer.ip()));
        return;
    };
    events::let_in();
    log("the video stream connected");
    let runs = Runs(video.clone());
    // One the sender opened before this is over: its FFmpeg has gone before one starts here, and
    // no picture of it comes after this one's.
    let mut refused = None;
    if let Some(older) = older {
        log("it takes the place of the one before it");
        older.stop();
        if !older.ended(REPLACED_WITHIN) {
            refused = Some("the video stream before this one did not end");
        }
        shared.pictures.forget_pictures(id);
    }
    if too_often {
        refused = Some("the video stream was opened again too often");
    }
    if let Some(why) = refused {
        drop(runs);
        shared.end_with(id, &video, why);
        return;
    }
    let _ = stream.set_nodelay(true);
    // (On the handle that is read from: on Windows a limit set on another one of the same
    // connection doesn't hold for it.)
    let _ = video.stream.set_read_timeout(Some(LOOKS_EVERY));
    let mut reader = Reading(&video);
    let mut way: Option<Way> = None;
    let mut settings: Option<stream::Settings> = None;
    let mut payload = Vec::new();
    let mut annex_b = Vec::new();
    let (mut pictures, mut dropped) = (0_u64, 0_u64);
    let mut size_changes: Vec<Instant> = Vec::new();
    let mut coming = Lateness::default();
    let mut held_before = HeldUp::new("before they were read from the network");
    let mut held_after = HeldUp::new("on their way into FFmpeg");
    let why = loop {
        let mut head = [0_u8; stream::HEADER_LEN];
        if reader.read_exact(&mut head).is_err() {
            break "the video stream closed";
        }
        let Some(head) = stream::header(&head) else {
            log("a video packet claimed to be longer than any may be");
            break "the video stream was not understood";
        };
        payload.resize(head.payload_len, 0);
        if reader.read_exact(&mut payload).is_err() {
            break "the video stream closed";
        }
        if let Ok(mut heard) = heard.lock() {
            *heard = Instant::now();
        }
        match head.kind {
            stream::Kind::Settings => {
                let Some(new) = stream::settings(&head, &payload) else {
                    log(format!("the codec's settings were not understood ({} bytes)", payload.len()));
                    continue;
                };
                if settings.as_ref() == Some(&new) && way.is_some() {
                    continue;
                }
                // A new size (a phone turned on its side) is a new FFmpeg: it would stretch the
                // new pictures to the old size otherwise. Not without end, though.
                size_changes.retain(|at| at.elapsed() < Duration::from_secs(10));
                if size_changes.len() >= MAX_SIZE_CHANGES {
                    break "the picture changed size too often";
                }
                size_changes.push(Instant::now());
                way = None;
                match Way::start(shared, &new, id) {
                    Ok(started) => {
                        if let Way::Decoded(decoder) = &started
                            && !video.decodes_with(decoder.stopper())
                        {
                            break "it was to end";
                        }
                        let (width, height) = started.size(&new);
                        log(format!(
                            "{} at {}x{}, shown at {width}x{height}{}",
                            new.codec.name(),
                            new.width,
                            new.height,
                            if matches!(started, Way::Coded { .. }) {
                                ", decoded by the computer's own decoder"
                            } else {
                                ""
                            },
                        ));
                        say(json!({
                            "event": "picture_size", "id": id, "width": width, "height": height,
                            "codec": new.codec.name(),
                        }));
                        way = Some(started);
                        settings = Some(new);
                    }
                    Err(error) => {
                        crate::events::problem(format!("FFmpeg could not be started ({:?})", error.kind()));
                        break "FFmpeg could not be started";
                    }
                }
            }
            stream::Kind::Picture => {
                let came = Instant::now();
                held_before.note(coming.of(head.stamp, came));
                // Every picture is decrypted, shown or not: the cipher runs across them all.
                cipher.decrypt(&mut payload);
                let (Some(way), Some(settings)) = (way.as_mut(), settings.as_ref()) else {
                    dropped += 1;
                    continue;
                };
                if !stream::annex_b(settings.codec, &payload, &mut annex_b) {
                    dropped += 1;
                    if dropped == 1 {
                        log("a picture could not be read after decrypting; dropped");
                    }
                    continue;
                }
                pictures += 1;
                let taken = match way {
                    Way::Decoded(decoder) => decoder.feed(&annex_b, head.stamp),
                    Way::Coded { first, lost } => {
                        let unit = annex_b.as_slice();
                        if lost.is_some() && !stream::is_whole(unit) {
                            dropped += 1;
                        } else {
                            let sets = if *first { settings.parameter_sets.as_slice() } else { &[] };
                            let len = (sets.len() + unit.len()) as u32;
                            let size = (settings.width, settings.height);
                            let head = decode::header(Kind::H264, id, size, len, head.stamp);
                            if shared.pictures.queue(id, [&head[..], sets, unit].concat()) {
                                (*first, *lost) = (false, None);
                            } else {
                                *first = true;
                                lost.get_or_insert_with(Instant::now);
                                dropped += 1;
                            }
                        }
                        lost.is_none_or(|since| since.elapsed() < WHOLE_WITHIN)
                    }
                };
                held_after.note(came.elapsed());
                if !taken {
                    break "the decoder stopped";
                }
            }
            stream::Kind::Other(_) => {}
        }
        if ended.load(Ordering::Relaxed) {
            break "the session ended";
        }
    };
    drop(way);
    drop(runs);
    log(format!(
        "the video stream ended ({why}): {pictures} pictures in, {dropped} dropped, {} decoded, {} replaced by a newer one before SoftPresenter took them",
        shared.pictures.decoded.load(Ordering::Relaxed),
        shared.pictures.replaced.load(Ordering::Relaxed),
    ));
    shared.end_with(id, &video, why);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timing_request_carries_the_time_since_1900() {
        let request = timing_request(UNIX_EPOCH + Duration::new(1_000_000_000, 500_000_000));
        assert_eq!(&request[..4], &[0x80, 0xd2, 0x00, 0x07]);
        assert!(request[4..24].iter().all(|byte| *byte == 0));
        assert_eq!(u32::from_be_bytes(request[24..28].try_into().unwrap()), 3_208_988_800);
        assert_eq!(u32::from_be_bytes(request[28..].try_into().unwrap()), 0x8000_0000);
    }

    #[test]
    fn fixed_ports_follow_only_the_usual_control_port() {
        assert_eq!(port_after(7100, 2), Some(7102));
        assert_eq!(port_after(7110, 4), Some(7114));
        assert_eq!(port_after(51_237, 2), None);
        assert_eq!(port_after(65_530, 9), None);
    }

    fn asking() -> Arc<Shared> {
        let (_, control, video) = bind(false, 0).unwrap();
        let config = Config {
            name: "Test".into(),
            device_id: "AA:BB:CC:DD:EE:FF".into(),
            ask: true,
            pictures: Wanted::Rgba,
            ffmpeg: PathBuf::from("ffmpeg"),
            model: discovery::MODEL.into(),
            features_2: discovery::FEATURES_2,
        };
        Shared::new(config, Identity::from_seed(&[1; 32]).unwrap(), control, video)
    }

    fn session(id: u32, peer: IpAddr) -> Session {
        Session {
            id,
            name: "A phone".into(),
            peer,
            video: None,
            control: None,
            showing: None,
            videos: Vec::new(),
            sound: None,
            sounds: Vec::new(),
            heard: Arc::new(Mutex::new(Instant::now())),
            ended: Arc::default(),
        }
    }

    fn away(why: &'static str, tell: bool) -> TurnedAway {
        TurnedAway { why, tell }
    }

    #[test]
    fn one_that_only_asks_takes_no_others_place_and_the_first_allowed_is_the_session() {
        let (shared, now) = (asking(), Instant::now());
        let peers = [1_u8, 2, 3, 4, 5].map(|n| IpAddr::from([10, 0, 0, n]));
        let (stranger, _held) = shared.ask(peers[0], now).unwrap();
        // The real phone is asked about too. One question for each address, and four in all.
        let (phone, answers) = shared.ask(peers[1], now).unwrap();
        assert_eq!(shared.ask(peers[0], now).unwrap_err(), away("busy", true));
        let (_, third) = shared.ask(peers[2], now).unwrap();
        let _fourth = shared.ask(peers[3], now).unwrap();
        assert_eq!(shared.ask(peers[4], now).unwrap_err(), away("busy", true));
        // An answer goes to the one it is for.
        shared.answer(phone, true);
        assert_eq!((answers.try_recv(), third.try_recv().is_err()), (Ok(Verdict::Allowed), true));
        shared.asked(phone, Some(Verdict::Allowed), now);
        assert!(shared.let_in(session(phone, peers[1])));
        // The others' questions end, and a late Allow for one lets nobody in.
        assert_eq!(third.try_recv(), Ok(Verdict::Busy));
        shared.asked(stranger, Some(Verdict::Allowed), now);
        assert!(!shared.let_in(session(stranger, peers[0])));
        assert_eq!(shared.ask(peers[4], now).unwrap_err().why, "busy");
    }

    #[test]
    fn one_that_asks_again_and_again_with_no_answer_is_turned_away_for_a_while() {
        let (shared, now) = (asking(), Instant::now());
        let (one, other) = (IpAddr::from([10, 0, 0, 1]), IpAddr::from([10, 0, 0, 2]));
        // Once let in, what came before is forgotten.
        for verdict in [None, None, Some(Verdict::Allowed)] {
            let (id, _answers) = shared.ask(one, now).unwrap();
            shared.asked(id, verdict, now);
        }
        // Half a minute each, as when nobody is at the computer.
        for turn in 0..MAX_UNANSWERED as u32 {
            let (id, _answers) = shared.ask(one, now + ASK_TIME * turn).unwrap();
            shared.asked(id, None, now + ASK_TIME * (turn + 1));
        }
        let (first, now) = (now + ASK_TIME, now + ASK_TIME * MAX_UNANSWERED as u32);
        // The operator is told once; another device is asked about as ever.
        assert_eq!(shared.ask(one, now).unwrap_err(), away("keeps_asking", true));
        assert_eq!(shared.ask(one, now).unwrap_err(), away("keeps_asking", false));
        assert!(shared.ask(other, now).is_ok());
        assert!(shared.ask(one, first + UNANSWERED_TIME).is_ok());
    }

    #[test]
    fn only_so_many_requests_are_answered_before_a_sender_is_let_in() {
        let shared = asking();
        let (one, other) = (IpAddr::from([10, 0, 0, 1]), IpAddr::from([10, 0, 0, 2]));
        assert!((1..=MAX_REQUESTS).all(|number| shared.may_request(one, number)));
        assert!(!shared.may_request(one, MAX_REQUESTS + 1));
        // Over many connections it is the address that counts.
        let more = (0..1000).filter(|_| shared.may_request(one, 1)).count() as u32;
        assert_eq!(more, MAX_REQUESTS_ADDRESS - MAX_REQUESTS - 1);
        assert!(shared.may_request(other, 1));
    }

    #[test]
    fn one_address_is_admitted_only_so_often_in_a_minute() {
        let shared = asking();
        let one = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
        for _ in 0..MAX_PER_MINUTE {
            assert!(shared.admit(one));
        }
        assert!(!shared.admit(one));
        assert!(shared.admit(other));
        // One address takes only so many of the places, and all of them together only so many.
        for _ in 0..MAX_CONNECTIONS_EACH {
            assert!(shared.take_place(one));
        }
        assert!(!shared.take_place(one));
        shared.give_place(one);
        assert!(shared.take_place(one));
        for n in 0..(MAX_CONNECTIONS - MAX_CONNECTIONS_EACH) as u8 {
            assert!(shared.take_place(IpAddr::V4(Ipv4Addr::new(10, 0, 1, n))));
        }
        assert!(!shared.take_place(other));
        // A refused address is remembered; another is not.
        let now = Instant::now();
        let (id, _answers) = shared.ask(one, now).unwrap();
        shared.asked(id, Some(Verdict::Denied), now);
        // The first try again is said to the operator; the ones after are not.
        assert_eq!(shared.ask(one, now).unwrap_err(), away("denied_lately", true));
        assert_eq!(shared.ask(one, now).unwrap_err(), away("denied_lately", false));
        assert!(shared.ask(other, now).is_ok());
        assert!(shared.ask(one, now + REFUSED_TIME).is_ok());
        // Stopping with nobody connected, or answering a sender that is not there, does nothing.
        shared.stop();
        shared.answer(99, true);
    }

    /// The session's sender opens its video stream: its end, and the thread that serves it.
    fn opens_its_video(shared: &Arc<Shared>, port: &TcpListener) -> (TcpStream, std::thread::JoinHandle<()>) {
        let theirs = TcpStream::connect(port.local_addr().unwrap()).unwrap();
        let (stream, peer) = port.accept().unwrap();
        let shared = shared.clone();
        (theirs, std::thread::spawn(move || video_connection(&shared, stream, peer)))
    }

    /// Asked for as in a `SETUP`, and as if the sender had not opened one lately.
    fn asks_for_video(shared: &Shared, number: u64) {
        let mut state = shared.state.lock().unwrap();
        let session = state.session.as_mut().unwrap();
        session.video = Some(VideoCipher::new(&[1; 16], number));
        session.videos.clear();
    }

    #[test]
    fn fifty_video_streams_one_after_another_leave_one_thread_and_stop_leaves_none() {
        let (shared, port) = (asking(), TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());
        assert!(shared.let_in(session(7, Ipv4Addr::LOCALHOST.into())));
        let mut opened = Vec::new();
        for number in 0..50 {
            asks_for_video(&shared, number);
            opened.push(opens_its_video(&shared, &port));
            // It has been taken once nobody is expected any more.
            let since = Instant::now();
            while shared.state.lock().unwrap().session.as_ref().unwrap().video.is_some() {
                assert!(since.elapsed() < Duration::from_secs(10), "number {number} was not taken");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let (_last, thread) = opened.pop().unwrap();
        // The sender closed none of them: each older one's thread ends by itself.
        for (_theirs, older) in opened {
            older.join().unwrap();
        }
        assert!(!thread.is_finished());
        assert!(shared.state.lock().unwrap().session.is_some(), "the session goes on");
        shared.stop();
        thread.join().unwrap();
        assert!(shared.state.lock().unwrap().session.is_none());
    }

    #[test]
    fn an_older_video_stream_that_does_not_end_is_waited_for_only_so_long_and_holds_nobody_up() {
        let (shared, port) = (asking(), TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());
        assert!(shared.let_in(session(7, Ipv4Addr::LOCALHOST.into())));
        // One with no thread that could end it.
        let stuck = Video::new(TcpStream::connect(port.local_addr().unwrap()).unwrap());
        let _its_other_end = port.accept().unwrap();
        shared.state.lock().unwrap().session.as_mut().unwrap().showing = Some(stuck.clone());
        asks_for_video(&shared, 1);
        let since = Instant::now();
        let (_theirs, thread) = opens_its_video(&shared, &port);
        while !stuck.life().over {
            assert!(since.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
        // Meanwhile the rest goes on: a heartbeat, another sender's question.
        assert!(shared.stream_heard(7));
        assert_eq!(shared.ask(IpAddr::from([10, 0, 0, 1]), Instant::now()).unwrap_err().why, "busy");
        assert!(!thread.is_finished(), "nothing of that waited");
        thread.join().unwrap();
        assert!((REPLACED_WITHIN..REPLACED_WITHIN * 4).contains(&since.elapsed()), "{:?}", since.elapsed());
        assert!(shared.state.lock().unwrap().session.is_none(), "never two: the session ends");
    }

    #[test]
    fn a_loopback_bind_is_on_127_0_0_1_only() {
        let (listeners, control, video) = bind(false, 0).unwrap();
        assert_eq!(listeners.control.len(), 1);
        assert_eq!(listeners.control[0].local_addr().unwrap().ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(listeners.video[0].local_addr().unwrap().ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(control, 0);
        assert_ne!(video, 0);
    }
}
