//! The main desk's side of the room link (PROTOCOL.md 8.1, steps 6 to 8).
//!
//! - **The tee.** `OutputHandle::send` hands each `Show` and `Overlay` to a [`Tee`], which turns
//!   them into the state a box follows (`wire`), numbers it within this run's epoch, and keeps only
//!   the newest in a `watch`: a link that is slow, or away, sends the newest when it can, never a
//!   queue.
//! - **One link a box,** on a thread of its own with a current-thread tokio runtime, as the
//!   Remote Control server runs. It connects, checks the box's key before writing a byte
//!   ([`Pinned`]), opens `/api/room` with the token kept at attach, says hello, and sends the
//!   theme documents the box may not hold ([`SentDocs`]), then the newest state, at most 25 a
//!   second; a document the box says it lacks goes again, and the state after it.
//!   Dropped, it tries again after 0.5 s, doubling to 8 s; told the main is forgotten (4401, 4403),
//!   or the protocol differs (4426), it stops and says why. Told the room's admin disconnected it
//!   (4423, or 423 before the link opens), it says so and tries again every 15 s, so it follows
//!   once the admin turns that back on; so it does when a message was refused (4413), as what is
//!   on screen by then may be taken. A state the box doesn't answer in about 3 s
//!   ([`answer_within`]) means it hears nothing any more: the link is dropped and made again.
//! - **Let go** (`sp room release`): the link closes with 4411, so the box knows the main let go
//!   and a room phone may take over, and isn't made again, even when this computer starts again,
//!   until "Take control" (`sp room take`).
//! - **The WebSocket** is tungstenite's own, driven over an in-memory [`Pipe`] that the link
//!   fills from and empties to the TLS stream. tokio-tungstenite's async client would need
//!   futures-util as a dependency, which only the tests have (owner's yes covered
//!   tokio-tungstenite alone).
//! - **Attaching** (`sp room attach`) runs off the main thread too: it connects with the typed key
//!   check as the pin, then sends the code to `/api/pair` over that same connection, so the code
//!   never reaches a box whose key doesn't match ("Pin the key first", `docs/remote-api.md`).
//! - **What is kept:** each box's id, name, address and whole key fingerprint in `room/rooms.json`
//!   in the data folder, and its token in the secure store. At start the main reconnects to each by
//!   itself.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_model::Uuid;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls::{
    self, DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use tokio_tungstenite::tungstenite::{
    self, Message,
    client::IntoClientRequest,
    handshake::HandshakeError,
    protocol::{WebSocket, WebSocketConfig},
};

use super::wire::{self, Applied, Doc, FrameWire, MOST_TEXT_BYTES, OverlayWire, RoomMsg, RoomState, ThemeDocs};
use crate::output::{OutputMsg, Overlay};

/// The first wait before trying again, and the longest.
const FIRST_WAIT: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_secs(8);
/// How long a connection, its TLS handshake, its WebSocket handshake and the box's welcome may
/// each take.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How long a write to the box may take before the link is given up and made again.
const WRITE_WITHIN: Duration = Duration::from_secs(10);
/// How often a main the room's admin disconnected, or whose message a box refused, tries again
/// (half a second in the unit tests, so they don't wait).
const HELD_WAIT: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(15) };
/// Heartbeats, as the box's own (`remote::server`): a ping every 15 s, given up after 45 s silent.
const BEAT_EVERY: Duration = Duration::from_secs(15);
const SILENT_FOR: Duration = Duration::from_secs(45);
/// The least time between two states sent: 25 a second, half the box's limit of 50.
const STATE_EVERY: Duration = Duration::from_millis(40);
/// How long the box may take to answer a state: 3 s, and longer after a large message, as a slow
/// network needs (100 KB a second).
fn answer_within(bytes: usize) -> Duration {
    Duration::from_secs(3) + Duration::from_millis(bytes as u64 / 100)
}
/// The secure store's name for the tokens of the boxes attached.
const SERVICE: &str = "SoftPresenter room link";
/// The port of a SoftPresenter Room box when an address has none (`remote::ROOM_PORT`).
const BOX_PORT: u16 = crate::remote::ROOM_PORT;

/// The newest state, as a link sends it.
#[derive(Debug)]
pub struct Current {
    pub seq: u64,
    /// The `state` message, as sent.
    pub text: Arc<str>,
    /// Its SHA-256, which the box gives back once it has applied it.
    pub hash: String,
    /// The theme document it names.
    pub doc: Doc,
}

/// What the main's screens are given, as the boxes are to follow it.
pub struct Tee {
    epoch: String,
    inner: Mutex<TeeInner>,
    current: watch::Sender<Option<Arc<Current>>>,
}

struct TeeInner {
    seq: u64,
    docs: ThemeDocs,
    frame: Option<(FrameWire, Doc)>,
    overlay: OverlayWire,
    /// The last state's text with its number and time left out: a state that would be the same
    /// isn't numbered and sent again.
    same: String,
}

impl Tee {
    /// A tee for this run, with an epoch of its own: 128 random bits.
    pub fn new() -> Result<Arc<Tee>, String> {
        Ok(Arc::new(Tee {
            epoch: crate::remote::auth::random_word(16)?,
            inner: Mutex::new(TeeInner {
                seq: 0,
                docs: ThemeDocs::default(),
                frame: None,
                overlay: OverlayWire::from_overlay(&Overlay::default()),
                same: String::new(),
            }),
            current: watch::channel(None).0,
        }))
    }

    /// Takes what the screens are sent: a frame or the overlay makes a new state, if it changes
    /// what a box draws.
    pub fn take(&self, msg: &OutputMsg) {
        let Ok(mut inner) = self.inner.lock() else { return };
        match msg {
            OutputMsg::Show(frame) => {
                let made = FrameWire::from_frame(frame, &mut inner.docs);
                inner.frame = Some(made);
            }
            OutputMsg::Overlay(overlay) => inner.overlay = OverlayWire::from_overlay(overlay),
            _ => return,
        }
        let Some((frame, doc)) = inner.frame.clone() else { return };
        let mut state = RoomState {
            epoch: self.epoch.clone(),
            seq: 0,
            main_ms: 0,
            frame,
            overlay: inner.overlay.clone(),
            docs: vec![doc.hash.clone()],
        };
        let same = serde_json::to_string(&state).unwrap_or_default();
        if same == inner.same {
            return;
        }
        inner.same = same;
        inner.seq += 1;
        state.seq = inner.seq;
        state.main_ms = crate::remote::server::now_ms();
        let text = serde_json::to_string(&RoomMsg::State(state)).unwrap_or_default();
        let hash = wire::doc_hash(&text);
        self.current.send_replace(Some(Arc::new(Current { seq: inner.seq, text: text.into(), hash, doc })));
    }

    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// The newest state.
    #[cfg(test)]
    pub fn current(&self) -> Option<Arc<Current>> {
        self.current.borrow().clone()
    }

    fn subscribe(&self) -> watch::Receiver<Option<Arc<Current>>> {
        self.current.subscribe()
    }
}

/// A box attached, as kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub box_id: Uuid,
    /// The room's name, as the box last said it (or as typed at attach).
    pub name: String,
    /// Where it is: `192.168.1.50:443`.
    pub address: String,
    /// Its key's whole fingerprint, pinned at attach.
    pub fingerprint: String,
    /// Its device id at the box.
    pub device: String,
    /// This computer let go of the room (`sp room release`): no link is made to it until "Take
    /// control" (`sp room take`). Left out of the file while false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub let_go: bool,
}

/// What `room/rooms.json` holds.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// This main's own id, made once.
    main_id: Option<Uuid>,
    #[serde(default)]
    rooms: Vec<Room>,
}

/// Where the main keeps the boxes attached: `room` in the data folder, a folder only this user
/// may enter.
fn folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("room"))
}

const KEPT_FILE: &str = "rooms.json";

fn read_kept() -> Kept {
    let Some(file) = folder().map(|folder| folder.join(KEPT_FILE)) else { return Kept::default() };
    std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn write_kept(kept: &Kept) -> Result<(), String> {
    let folder = folder().ok_or_else(|| crate::i18n::t("room.link.no_folder", "No data folder.").to_owned())?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(kept).map_err(|e| e.to_string())?;
    crate::remote::auth::write_private(&folder, KEPT_FILE, text.as_bytes())
}

/// How a link is doing, for `sp room`.
#[derive(Clone, Debug, Default)]
pub struct LinkStatus {
    pub connected: bool,
    /// The room's name, as the box said it in its welcome.
    pub room: Option<String>,
    pub sent_seq: Option<u64>,
    /// The SHA-256 of the last state sent.
    pub sent_hash: Option<String>,
    /// What the box last said it applied, and that state's hash.
    pub applied: Option<Applied>,
    pub box_hash: Option<String>,
    pub missing: Vec<String>,
    pub left_out: Vec<String>,
    pub unknown_objects: u32,
    /// Why it isn't connected, or what went wrong last.
    pub problem: Option<String>,
    /// It has stopped trying: the box forgot this main, or the protocol differs.
    pub stopped: bool,
    /// The room's admin disconnected this main at the box: it tries again now and then.
    pub admin_off: bool,
    /// This computer let go of the room: no link until it takes control again.
    pub let_go: bool,
}

/// What taking control of a box finds ([`Rooms::take`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taking {
    /// Its link is made again: this computer had let go of it, or the link had stopped.
    Again,
    /// It is connected.
    Connected,
    /// Its link is being tried, and why it isn't there yet, if that is known.
    Trying(Option<String>),
}

impl LinkStatus {
    fn taking(&self) -> Taking {
        if self.let_go || self.stopped {
            Taking::Again
        } else if self.connected {
            Taking::Connected
        } else {
            Taking::Trying(self.problem.clone())
        }
    }

    /// The link ended: that and why are said in one step, so nobody who reads the status finds it
    /// gone without a reason. Gives back what was said before. Let go of (`released`), it has no
    /// problem to tell.
    fn end(&mut self, ended: &Ended, released: bool) -> Option<String> {
        self.connected = false;
        self.admin_off = *ended == Ended::AdminOff;
        let said = self.problem.clone();
        if released {
            self.let_go = true;
            self.problem = None;
            return said;
        }
        match ended {
            Ended::Stopped => {}
            Ended::AdminOff => self.problem = Some(admin_off().to_owned()),
            Ended::Again { problem, .. } | Ended::Refused(problem) => self.problem = Some(problem.clone()),
            Ended::GiveUp(problem) => {
                self.problem = Some(problem.clone());
                self.stopped = true;
            }
        }
        said
    }
}

fn admin_off() -> &'static str {
    crate::i18n::t(
        "room.link.admin_off",
        "The room's admin disconnected this computer from the room; it follows again once the admin turns that back on.",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Run,
    Quit,
    /// Tell the box to forget this main, then stop.
    Detach,
    /// Tell the box this main lets go of the room (close 4411), then stop.
    Release,
}

/// A link to one box, running.
pub struct Link {
    pub room: Room,
    status: Arc<Mutex<LinkStatus>>,
    stop: watch::Sender<Stop>,
}

impl Link {
    pub fn status(&self) -> LinkStatus {
        self.status.lock().map(|status| status.clone()).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn detach_for_test(&self) {
        self.stop.send_replace(Stop::Detach);
    }

    #[cfg(test)]
    pub fn release_for_test(&self) {
        self.stop.send_replace(Stop::Release);
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if *self.stop.borrow() == Stop::Run {
            self.stop.send_replace(Stop::Quit);
        }
    }
}

/// Who this main is, as it says hello.
#[derive(Clone, Debug)]
struct Me {
    id: Uuid,
    name: String,
}

/// Where a box is: the host as typed (figures, or a name) and its port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub host: String,
    pub port: u16,
}

impl Address {
    /// `192.168.1.50:443`, `[fe80::1]:4316`, `fellowship.local` (port 443).
    pub fn parse(text: &str) -> Result<Address, String> {
        let text = text.trim();
        let bad = || {
            crate::i18n::tf(
                "room.link.bad_address",
                "Not an address with a port: {text} (as 192.168.1.50:443)",
                &[("text", text)],
            )
        };
        let (host, port) = if let Some(rest) = text.strip_prefix('[') {
            let (host, after) = rest.split_once(']').ok_or_else(bad)?;
            let port = match after.strip_prefix(':') {
                Some(port) => port.parse().map_err(|_| bad())?,
                None if after.is_empty() => BOX_PORT,
                None => return Err(bad()),
            };
            (host.to_owned(), port)
        } else {
            match text.rsplit_once(':') {
                Some((host, port)) if !host.contains(':') => (host.to_owned(), port.parse().map_err(|_| bad())?),
                Some(_) => return Err(bad()),
                None => (text.to_owned(), BOX_PORT),
            }
        };
        let fine = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
        if !fine || port == 0 {
            return Err(bad());
        }
        Ok(Address { host, port })
    }

    /// The host as it goes in a URL and the `Host` header: IPv6 figures in brackets.
    fn host_in_url(&self) -> String {
        if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() }
    }

    /// `host:port`, or `host` alone on 443, as a browser says it (and the box's `Origin` check
    /// compares).
    fn authority(&self) -> String {
        if self.port == 443 { self.host_in_url() } else { format!("{}:{}", self.host_in_url(), self.port) }
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host_in_url(), self.port)
    }
}

/// A key's fingerprint as the box writes its own (`remote::cert`): the SHA-256 of the
/// certificate's SubjectPublicKeyInfo, in capital hex pairs with colons.
pub fn fingerprint_of(cert: &CertificateDer<'_>) -> Option<String> {
    let end = webpki::EndEntityCert::try_from(cert).ok()?;
    let spki = end.subject_public_key_info();
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, spki.as_ref());
    Some(digest.as_ref().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
}

/// A typed key check, as `remote::key_check` writes it: 16 hex figures in four groups; dashes,
/// spaces and case as typed don't matter.
pub fn typed_check(typed: &str) -> Result<String, String> {
    let figures: String = typed.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    if figures.len() != 16 || !figures.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(crate::i18n::tf(
            "room.link.bad_check",
            "A key check is 16 figures, as 3FA2-0B1C-9D4E-77AA: {typed}",
            &[("typed", typed)],
        ));
    }
    Ok(crate::remote::key_check(&figures))
}

/// What a box's key must be.
#[derive(Clone, Debug)]
enum PinRule {
    /// The whole fingerprint pinned at attach.
    Whole(String),
    /// While attaching: the key check typed.
    Check(String),
}

/// The certificate check: the box's key against the pin, and nothing else (no names, no dates,
/// no authority), then the handshake's own signature checked with the key, so the box proves it
/// holds it.
#[derive(Debug)]
struct Pinned {
    rule: PinRule,
    provider: Arc<rustls::crypto::CryptoProvider>,
    /// The fingerprint of the key the box showed, and whether it was refused.
    seen: Mutex<Option<(String, bool)>>,
}

impl Pinned {
    fn seen(&self) -> Option<(String, bool)> {
        self.seen.lock().ok().and_then(|seen| seen.clone())
    }
}

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let Some(seen) = fingerprint_of(end_entity) else {
            return Err(rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding));
        };
        let right = match &self.rule {
            PinRule::Whole(pinned) => seen == *pinned,
            PinRule::Check(check) => crate::remote::key_check(&seen) == *check,
        };
        if let Ok(mut kept) = self.seen.lock() {
            *kept = Some((seen, !right));
        }
        if right {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::ApplicationVerificationFailure))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A TLS connection to a box whose key passed the pin; `Err` says why not. No byte of ours has
/// been written on it yet but the handshake's own.
/// Why a pinned connection wasn't made: in words, and whether the box showed another key.
struct Unpinned {
    problem: String,
    other_key: bool,
}

impl From<String> for Unpinned {
    fn from(problem: String) -> Unpinned {
        Unpinned { problem, other_key: false }
    }
}

async fn connect_pinned(address: &Address, rule: PinRule) -> Result<TlsStream<TcpStream>, Unpinned> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let pinned = Arc::new(Pinned { rule, provider: provider.clone(), seen: Mutex::new(None) });
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(pinned.clone())
        .with_no_client_auth();
    // No name is sent: the box then always shows its own key, never a public certificate it may
    // hold for its name (`remote::name::Certs`).
    config.enable_sni = false;
    let tcp = tokio::time::timeout(CONNECT_WITHIN, TcpStream::connect((address.host.as_str(), address.port)))
        .await
        .map_err(|_| {
            crate::i18n::tf("room.link.no_answer", "{address} didn't answer.", &[("address", &address.to_string())])
        })?
        .map_err(|e| {
            crate::i18n::tf(
                "room.link.unreachable",
                "Can't reach {address}: {problem}",
                &[("address", &address.to_string()), ("problem", &e.to_string())],
            )
        })?;
    let _ = tcp.set_nodelay(true);
    let name = ServerName::try_from(address.host.clone()).map_err(|_| {
        crate::i18n::tf("room.link.not_address", "Not an address: {address}", &[("address", &address.to_string())])
    })?;
    let connected = tokio::time::timeout(CONNECT_WITHIN, TlsConnector::from(Arc::new(config)).connect(name, tcp)).await;
    match connected {
        Ok(Ok(tls)) => Ok(tls),
        Ok(Err(error)) => Err(match pinned.seen() {
            Some((_, true)) => Unpinned {
                problem: crate::i18n::tf(
                    "room.link.other_key",
                    "The box at {address} showed another key; nothing was sent to it.",
                    &[("address", &address.to_string())],
                ),
                other_key: true,
            },
            _ => Unpinned::from(crate::i18n::tf(
                "room.link.no_secure",
                "No secure connection to {address}: {problem}",
                &[("address", &address.to_string()), ("problem", &error.to_string())],
            )),
        }),
        Err(_) => Err(Unpinned::from(crate::i18n::tf(
            "room.link.secure_slow",
            "{address} didn't finish the secure connection.",
            &[("address", &address.to_string())],
        ))),
    }
}

/// The fingerprint a connection's key had (it passed the pin).
fn fingerprint_on(tls: &TlsStream<TcpStream>) -> Option<String> {
    let (_, connection) = tls.get_ref();
    fingerprint_of(connection.peer_certificates()?.first()?)
}

async fn write_all(tls: &mut TlsStream<TcpStream>, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        let n = std::future::poll_fn(|cx| Pin::new(&mut *tls).poll_write(cx, bytes)).await?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        bytes = &bytes[n..];
    }
    std::future::poll_fn(|cx| Pin::new(&mut *tls).poll_flush(cx)).await
}

/// Reads what has come, at most 16 KiB; 0 when the box closed the connection. Cancelling it
/// loses nothing.
async fn read_some(tls: &mut TlsStream<TcpStream>, into: &mut Vec<u8>) -> io::Result<usize> {
    let mut bytes = [0u8; 16 * 1024];
    let mut buf = ReadBuf::new(&mut bytes);
    std::future::poll_fn(|cx| Pin::new(&mut *tls).poll_read(cx, &mut buf)).await?;
    into.extend_from_slice(buf.filled());
    Ok(buf.filled().len())
}

/// The bytes between tungstenite and the TLS stream: what has come in and not been read yet,
/// and what tungstenite wrote and the link hasn't sent. Reading an empty pipe says
/// `WouldBlock`, so tungstenite keeps its place and is asked again once more has come.
#[derive(Clone, Default)]
struct Pipe(Rc<RefCell<Buffers>>);

#[derive(Default)]
struct Buffers {
    inbox: VecDeque<u8>,
    outbox: Vec<u8>,
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut buffers = self.0.borrow_mut();
        if buffers.inbox.is_empty() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let n = buffers.inbox.len().min(buf.len());
        for (slot, byte) in buf.iter_mut().zip(buffers.inbox.drain(..n)) {
            *slot = byte;
        }
        Ok(n)
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().outbox.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Pipe {
    fn came(&self, bytes: &[u8]) {
        self.0.borrow_mut().inbox.extend(bytes);
    }

    /// Sends what tungstenite wrote.
    async fn send(&self, tls: &mut TlsStream<TcpStream>) -> Result<(), String> {
        let out = std::mem::take(&mut self.0.borrow_mut().outbox);
        if out.is_empty() {
            return Ok(());
        }
        match tokio::time::timeout(WRITE_WITHIN, write_all(tls, &out)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(crate::i18n::tf(
                "room.link.broke",
                "The connection to the box broke: {problem}",
                &[("problem", &e.to_string())],
            )),
            Err(_) => {
                Err(crate::i18n::t("room.link.slow_take", "The box took too long to take what was sent.").to_owned())
            }
        }
    }

    /// Reads once from the TLS stream into the pipe; `Err` once the box has gone.
    async fn fill(&self, tls: &mut TlsStream<TcpStream>) -> Result<(), String> {
        let mut came = Vec::new();
        match read_some(tls, &mut came).await {
            Ok(0) => Err(crate::i18n::t("room.link.closed", "The box closed the connection.").to_owned()),
            Ok(_) => {
                self.came(&came);
                Ok(())
            }
            Err(e) => Err(crate::i18n::tf(
                "room.link.broke",
                "The connection to the box broke: {problem}",
                &[("problem", &e.to_string())],
            )),
        }
    }
}

/// The theme documents one connection has sent its box. The box holds only the newest
/// ([`wire::MOST_DOCS`]), so a link doesn't count on it for longer than that.
#[derive(Default)]
struct SentDocs {
    /// The newest sent, newest last: half as many as the box holds, so each is still there
    /// whatever else it kept.
    sent: VecDeque<String>,
    /// The last one over [`MOST_TEXT_BYTES`]: never sent, so never asked for again either.
    too_large: Option<String>,
    /// The document and the state's number last sent again because the box lacked it: once each,
    /// so that a box that can't keep a document isn't sent it for ever.
    again: Option<(String, u64)>,
}

impl SentDocs {
    /// Whether a document is to be sent before the state that names it.
    fn needs(&self, hash: &str) -> bool {
        self.too_large.as_deref() != Some(hash) && !self.sent.iter().any(|sent| sent == hash)
    }

    fn went(&mut self, hash: &str) {
        self.sent.push_back(hash.to_owned());
        if self.sent.len() > wire::MOST_DOCS / 2 {
            self.sent.pop_front();
        }
    }

    /// The box's status said which documents it lacks: those are to be sent again before they are
    /// next needed. Whether the newest state (the document it names, and its number) is to go
    /// again now, after its document.
    fn lacks(&mut self, missing: &[String], newest: Option<(&str, u64)>) -> bool {
        self.sent.retain(|sent| !missing.contains(sent));
        let Some((hash, seq)) = newest else { return false };
        if !missing.iter().any(|lacked| lacked == hash) || self.too_large.as_deref() == Some(hash) {
            return false;
        }
        let this = Some((hash.to_owned(), seq));
        if self.again == this {
            return false;
        }
        self.again = this;
        true
    }
}

/// How a connection ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    /// Asked to stop (the app quits, or the box was detached).
    Stopped,
    /// Try again after a wait; `welcomed` when the box had said welcome (the wait starts short
    /// again).
    Again { problem: String, welcomed: bool },
    /// Don't try again, and say why.
    GiveUp(String),
    /// The box refused a message: say so, and try again after [`HELD_WAIT`].
    Refused(String),
    /// The room's admin disconnected this main: say so, and try again after [`HELD_WAIT`].
    AdminOff,
}

/// What a close code from the box means for the link.
fn ended_by(code: u16, reason: &str, welcomed: bool) -> Ended {
    use crate::remote::server::close;
    match code {
        close::SIGNED_OUT | close::NOT_MAIN => Ended::GiveUp(
            crate::i18n::t("room.link.forgotten", "The box has forgotten this main computer: attach it again.")
                .to_owned(),
        ),
        close::PROTOCOL => Ended::GiveUp(crate::i18n::tf(
            "room.link.versions",
            "The box and this main computer speak different versions: {reason}",
            &[("reason", reason)],
        )),
        close::MAIN_OFF => Ended::AdminOff,
        close::TOO_MUCH => Ended::Refused(crate::i18n::tf(
            "room.link.refused_sent",
            "The box refused what was sent (a fault in SoftPresenter): {reason}",
            &[("reason", reason)],
        )),
        _ => Ended::Again {
            problem: crate::i18n::tf(
                "room.link.closed_code",
                "The box closed the link ({code}): {reason}",
                &[("code", &code.to_string()), ("reason", reason)],
            ),
            welcomed,
        },
    }
}

/// Messages that came, and the close code and reason, if the box closed.
type Taken = (Vec<Message>, Option<(u16, String)>);

/// Every message tungstenite has whole now; the close code and reason, if the box closed.
fn take_messages(ws: &mut WebSocket<Pipe>) -> Result<Taken, String> {
    let mut messages = Vec::new();
    loop {
        match ws.read() {
            Ok(Message::Close(frame)) => {
                let closed =
                    frame.map_or((1005, String::new()), |frame| (u16::from(frame.code), frame.reason.to_string()));
                let _ = ws.flush();
                return Ok((messages, Some(closed)));
            }
            Ok(message) => messages.push(message),
            Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Ok((messages, Some((1006, String::new()))));
            }
            Err(e) => {
                return Err(crate::i18n::tf(
                    "room.link.wrong",
                    "The box's link went wrong: {problem}",
                    &[("problem", &e.to_string())],
                ));
            }
        }
    }
    // Pongs to the box's pings go out with what is sent next.
    match ws.flush() {
        Ok(()) => {}
        Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
        Err(e) => {
            return Err(crate::i18n::tf(
                "room.link.wrong",
                "The box's link went wrong: {problem}",
                &[("problem", &e.to_string())],
            ));
        }
    }
    Ok((messages, None))
}

fn put(ws: &mut WebSocket<Pipe>, message: Message) -> Result<(), String> {
    ws.send(message).map_err(|e| {
        crate::i18n::tf("room.link.wrong", "The box's link went wrong: {problem}", &[("problem", &e.to_string())])
    })
}

/// One connection to a box, from the TCP connection to its end.
async fn connect_once(
    room: &Room,
    token: &str,
    me: &Me,
    tee: &Tee,
    stop: &mut watch::Receiver<Stop>,
    status: &Mutex<LinkStatus>,
) -> Ended {
    let address = match Address::parse(&room.address) {
        Ok(address) => address,
        Err(problem) => return Ended::GiveUp(problem),
    };
    let mut tls = match connect_pinned(&address, PinRule::Whole(room.fingerprint.clone())).await {
        Ok(tls) => tls,
        Err(refused) => return Ended::Again { problem: refused.problem, welcomed: false },
    };
    let again = |problem: String| Ended::Again { problem, welcomed: false };
    // The WebSocket's own handshake, through the pipe.
    let url = format!("wss://{}/api/room", address.authority());
    let Ok(mut request) = url.as_str().into_client_request() else {
        return Ended::GiveUp(crate::i18n::tf(
            "room.link.not_address",
            "Not an address: {address}",
            &[("address", &address.to_string())],
        ));
    };
    let headers = request.headers_mut();
    let origin = format!("https://{}", address.authority());
    let cookie = format!("{}={token}", crate::remote::server::COOKIE);
    match (origin.parse(), cookie.parse()) {
        (Ok(origin), Ok(cookie)) => {
            headers.insert("Origin", origin);
            headers.insert("Cookie", cookie);
        }
        _ => {
            return Ended::GiveUp(
                crate::i18n::t("room.link.token_unsendable", "The kept token can't be sent.").to_owned(),
            );
        }
    }
    let pipe = Pipe::default();
    let config =
        WebSocketConfig::default().max_message_size(Some(MOST_TEXT_BYTES)).max_frame_size(Some(MOST_TEXT_BYTES));
    let mut attempt = tungstenite::client::client_with_config(request, pipe.clone(), Some(config));
    let until = Instant::now() + ANSWER_WITHIN;
    let mut ws = loop {
        match attempt {
            Ok((ws, _)) => break ws,
            Err(HandshakeError::Interrupted(mid)) => {
                if let Err(problem) = pipe.send(&mut tls).await {
                    return again(problem);
                }
                match tokio::time::timeout_at(until.into(), pipe.fill(&mut tls)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(problem)) => return again(problem),
                    Err(_) => {
                        return again(
                            crate::i18n::t("room.link.open_slow", "The box didn't open the link in time.").to_owned(),
                        );
                    }
                }
                attempt = mid.handshake();
            }
            Err(HandshakeError::Failure(tungstenite::Error::Http(response))) => {
                return match response.status().as_u16() {
                    401 => Ended::GiveUp(
                        crate::i18n::t(
                            "room.link.forgotten",
                            "The box has forgotten this main computer: attach it again.",
                        )
                        .to_owned(),
                    ),
                    423 => Ended::AdminOff,
                    status => again(crate::i18n::tf(
                        "room.link.refused_link",
                        "The box refused the link ({status}).",
                        &[("status", &status.to_string())],
                    )),
                };
            }
            Err(HandshakeError::Failure(e)) => {
                return again(crate::i18n::tf(
                    "room.link.not_opened",
                    "The box didn't open the link: {problem}",
                    &[("problem", &e.to_string())],
                ));
            }
        }
    };
    // Hello, then the box's welcome.
    let hello = RoomMsg::Hello {
        protocol: wire::PROTOCOL,
        model: sp_model::FORMAT_VERSION,
        app: crate::updates::VERSION.to_owned(),
        main_id: me.id,
        main_name: me.name.clone(),
        epoch: tee.epoch().to_owned(),
    };
    if let Err(problem) = put(&mut ws, Message::text(serde_json::to_string(&hello).unwrap_or_default())) {
        return again(problem);
    }
    if let Err(problem) = pipe.send(&mut tls).await {
        return again(problem);
    }
    let pending: Vec<Message>;
    'welcome: loop {
        match tokio::time::timeout_at(until.into(), pipe.fill(&mut tls)).await {
            Ok(Ok(())) => {}
            Ok(Err(problem)) => return again(problem),
            Err(_) => {
                return again(
                    crate::i18n::t("room.link.welcome_slow", "The box didn't say welcome in time.").to_owned(),
                );
            }
        }
        let (messages, closed) = match take_messages(&mut ws) {
            Ok(taken) => taken,
            Err(problem) => return again(problem),
        };
        for (at, message) in messages.iter().enumerate() {
            let Message::Text(text) = message else { continue };
            match RoomMsg::parse(text.as_str()) {
                Ok((RoomMsg::Welcome { room: name, box_id, applied, .. }, _)) => {
                    if let Ok(mut status) = status.lock() {
                        status.connected = true;
                        // Shown and kept: cleaned as any name another device gives itself.
                        status.room = Some(crate::remote::auth::program_name(&name));
                        status.applied = applied;
                        status.problem = None;
                        status.admin_off = false;
                    }
                    if box_id != room.box_id {
                        crate::applog::event(
                            "room",
                            &format!("The box at {address} gave the id {box_id}, not {}.", room.box_id),
                        );
                    }
                    pending = messages[at + 1..].to_vec();
                    break 'welcome;
                }
                Ok((RoomMsg::Refused { why }, _)) => return Ended::GiveUp(why),
                _ => {}
            }
        }
        if let Some((code, reason)) = closed {
            return ended_by(code, &reason, false);
        }
    }
    crate::applog::event("room", &format!("Linked to the room at {address}."));
    let welcomed = |problem: String| Ended::Again { problem, welcomed: true };
    let mut sent_docs = SentDocs::default();
    let mut sent_seq: Option<u64> = None;
    let mut sent_at: Option<Instant> = None;
    let mut current = tee.subscribe();
    current.mark_changed();
    let mut heard = Instant::now();
    let mut beat = tokio::time::interval(BEAT_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    beat.tick().await;
    // The answer to a state sent is due by now, and whether the box has answered one on this
    // link: one that never does is tried again after a growing wait.
    let mut answer_due: Option<tokio::time::Instant> = None;
    let mut answered = false;
    // How much went with the last state.
    let mut sent_bytes = 0;
    // The number of the state the box says it has applied, and the documents it said it lacks, if
    // a status came.
    let take_status = |messages: &[Message]| {
        let mut said: Option<(Option<u64>, Vec<String>)> = None;
        for message in messages {
            let Message::Text(text) = message else { continue };
            if let Ok((RoomMsg::Status { applied, state_hash, missing, left_out, unknown_objects, .. }, _)) =
                RoomMsg::parse(text.as_str())
                && let Ok(mut status) = status.lock()
            {
                let ours = applied.as_ref().filter(|applied| applied.epoch == tee.epoch());
                said = Some((ours.map(|applied| applied.seq), missing.clone()));
                status.applied = applied;
                status.box_hash = state_hash;
                status.missing = missing;
                status.left_out = left_out;
                status.unknown_objects = unknown_objects;
            }
        }
        said
    };
    take_status(&pending);
    loop {
        // In this order: what has come is read before the box is taken for silent, and that is
        // looked at before the next state goes, however many there are.
        tokio::select! {
            biased;
            changed = stop.changed() => {
                // Detach is read even once the desk let the link go.
                let asked = match *stop.borrow() {
                    Stop::Run if changed.is_err() => Stop::Quit,
                    asked => asked,
                };
                if asked == Stop::Release {
                    let frame = tungstenite::protocol::CloseFrame {
                        code: crate::remote::server::close::LET_GO.into(),
                        reason: "Let go.".into(),
                    };
                    let _ = ws.close(Some(frame));
                    let _ = pipe.send(&mut tls).await;
                    // The box answers the close; waited for a moment, so the close reaches it.
                    let until = tokio::time::Instant::now() + Duration::from_secs(2);
                    while let Ok(Ok(())) = tokio::time::timeout_at(until, pipe.fill(&mut tls)).await {
                        if !matches!(take_messages(&mut ws), Ok((_, None))) {
                            break;
                        }
                    }
                } else if asked == Stop::Detach {
                    let detach = serde_json::to_string(&RoomMsg::Detach).unwrap_or_default();
                    if put(&mut ws, Message::text(detach)).is_ok() && pipe.send(&mut tls).await.is_ok() {
                        // The box forgets this main, then closes: waited for a moment.
                        let until = tokio::time::Instant::now() + Duration::from_secs(2);
                        while let Ok(Ok(())) = tokio::time::timeout_at(until, pipe.fill(&mut tls)).await {
                            if !matches!(take_messages(&mut ws), Ok((_, None))) {
                                break;
                            }
                        }
                    }
                } else {
                    let _ = ws.close(None);
                    let _ = pipe.send(&mut tls).await;
                }
                return Ended::Stopped;
            }
            filled = pipe.fill(&mut tls) => {
                if let Err(problem) = filled {
                    return welcomed(problem);
                }
                heard = Instant::now();
                let (messages, closed) = match take_messages(&mut ws) {
                    Ok(taken) => taken,
                    Err(problem) => return welcomed(problem),
                };
                if let Some((applied, lacked)) = take_status(&messages) {
                    // An answer to a state before the last: the last one's is still to come.
                    answered = true;
                    answer_due = (applied < sent_seq).then(|| tokio::time::Instant::now() + answer_within(sent_bytes));
                    let newest = current.borrow().clone();
                    if sent_docs.lacks(&lacked, newest.as_deref().map(|newest| (newest.doc.hash.as_str(), newest.seq))) {
                        sent_seq = None;
                        current.mark_changed();
                    }
                }
                if let Err(problem) = pipe.send(&mut tls).await {
                    return welcomed(problem);
                }
                if let Some((code, reason)) = closed {
                    return ended_by(code, &reason, true);
                }
            }
            _ = tokio::time::sleep_until(answer_due.unwrap_or_else(tokio::time::Instant::now)), if answer_due.is_some() => {
                return Ended::Again {
                    problem: crate::i18n::t("room.link.unanswered", "The box stopped answering.").to_owned(),
                    welcomed: answered,
                };
            }
            changed = current.changed() => {
                if changed.is_err() {
                    return Ended::Stopped;
                }
                // At most 25 states a second: the newest once the time has come.
                if let Some(at) = sent_at {
                    tokio::time::sleep_until((at + STATE_EVERY).into()).await;
                }
                let Some(newest) = current.borrow_and_update().clone() else { continue };
                if sent_seq == Some(newest.seq) {
                    continue;
                }
                sent_bytes = newest.text.len();
                if sent_docs.needs(&newest.doc.hash) {
                    let doc = serde_json::to_string(&newest.doc.message()).unwrap_or_default();
                    if doc.len() > MOST_TEXT_BYTES {
                        if let Ok(mut status) = status.lock() {
                            status.problem = Some(crate::i18n::t("room.link.theme_big", "The theme is over 1 MiB; the room draws the built-in theme.").to_owned());
                        }
                        sent_docs.too_large = Some(newest.doc.hash.clone());
                    } else {
                        sent_bytes += doc.len();
                        if let Err(problem) = put(&mut ws, Message::text(doc)) {
                            return welcomed(problem);
                        }
                        sent_docs.went(&newest.doc.hash);
                    }
                }
                if newest.text.len() > MOST_TEXT_BYTES {
                    if let Ok(mut status) = status.lock() {
                        status.problem = Some(crate::i18n::t("room.link.screen_big", "What is on screen is over 1 MiB as the room is sent it; it wasn't sent.").to_owned());
                    }
                    continue;
                }
                if let Err(problem) = put(&mut ws, Message::text(newest.text.to_string())) {
                    return welcomed(problem);
                }
                if let Err(problem) = pipe.send(&mut tls).await {
                    return welcomed(problem);
                }
                sent_seq = Some(newest.seq);
                sent_at = Some(Instant::now());
                // From the first state not answered, however many follow it.
                answer_due = answer_due.or(Some(tokio::time::Instant::now() + answer_within(sent_bytes)));
                if let Ok(mut status) = status.lock() {
                    status.sent_seq = Some(newest.seq);
                    status.sent_hash = Some(newest.hash.clone());
                }
            }
            _ = beat.tick() => {
                if heard.elapsed() > SILENT_FOR {
                    return welcomed(crate::i18n::t("room.link.silent", "Nothing heard from the box for too long.").to_owned());
                }
                if put(&mut ws, Message::Ping(Vec::new().into())).is_err() || pipe.send(&mut tls).await.is_err() {
                    return welcomed(crate::i18n::t("room.link.broke_plain", "The connection to the box broke.").to_owned());
                }
            }
        }
    }
}

/// A link's life: connect, and again after a growing wait, until told to stop or given up.
async fn run(
    room: Room,
    token: String,
    me: Me,
    tee: Arc<Tee>,
    mut stop: watch::Receiver<Stop>,
    status: Arc<Mutex<LinkStatus>>,
) {
    let mut wait = FIRST_WAIT;
    // The refusal logged last: one that comes again each time is logged once.
    let mut refused = String::new();
    loop {
        if *stop.borrow() != Stop::Run {
            return;
        }
        let ended = connect_once(&room, &token, &me, &tee, &mut stop, &status).await;
        let released = *stop.borrow() == Stop::Release;
        let said = status.lock().ok().and_then(|mut status| status.end(&ended, released));
        match ended {
            Ended::Stopped => return,
            Ended::AdminOff => {
                let problem = admin_off();
                if said.as_deref() != Some(problem) {
                    crate::applog::event("room", &format!("The link to {}: {problem}", room.address));
                }
                tokio::select! {
                    _ = tokio::time::sleep(HELD_WAIT) => {}
                    _ = stop.changed() => {}
                }
                wait = FIRST_WAIT;
            }
            Ended::Refused(problem) => {
                if refused != problem {
                    crate::applog::event("room", &format!("The link to {}: {problem}", room.address));
                    refused.clone_from(&problem);
                }
                tokio::select! {
                    _ = tokio::time::sleep(HELD_WAIT) => {}
                    _ = stop.changed() => {}
                }
                wait = FIRST_WAIT;
            }
            Ended::GiveUp(problem) => {
                crate::applog::event("room", &format!("The link to {} stopped: {problem}", room.address));
                let _ = stop.changed().await;
                return;
            }
            Ended::Again { problem, welcomed } => {
                if welcomed {
                    crate::applog::event("room", &format!("The link to {} dropped: {problem}", room.address));
                    wait = FIRST_WAIT;
                }
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = stop.changed() => {}
                }
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }
}

/// A box this computer let go of: kept and listed, with no link running.
fn let_go_link(room: Room) -> Link {
    let status = LinkStatus { let_go: true, ..LinkStatus::default() };
    Link { room, status: Arc::new(Mutex::new(status)), stop: watch::channel(Stop::Release).0 }
}

fn spawn(room: Room, token: String, me: Me, tee: Arc<Tee>) -> Result<Link, String> {
    let (stop, stop_rx) = watch::channel(Stop::Run);
    let status = Arc::new(Mutex::new(LinkStatus::default()));
    let (kept_room, kept_status) = (room.clone(), status.clone());
    std::thread::Builder::new()
        .name("room link".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
            match runtime {
                Ok(runtime) => runtime.block_on(run(kept_room, token, me, tee, stop_rx, kept_status)),
                Err(e) => {
                    if let Ok(mut status) = kept_status.lock() {
                        status.problem = Some(e.to_string());
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Link { room, status, stop })
}

/// A box attached just now: what is kept of it, and its token.
pub struct Attached {
    pub room: Room,
    pub token: String,
}

/// Attaches to a box (`sp room attach`), off the main thread: connects with the key check as the
/// pin, and only then sends the code. `name` is this main's, as the box will list it.
pub async fn attach(address: Address, code: String, check: String, name: String) -> Result<Attached, String> {
    let mut tls = connect_pinned(&address, PinRule::Check(check)).await.map_err(|refused| {
        if refused.other_key {
            crate::i18n::tf("room.link.key_mismatch", "The key check doesn't match the box at {address}: check the figures on the box's screen. Nothing was sent.", &[("address", &address.to_string())])
        } else {
            refused.problem
        }
    })?;
    let fingerprint = fingerprint_on(&tls)
        .ok_or_else(|| crate::i18n::t("room.link.key_unread", "The box's key can't be read.").to_owned())?;
    let body = serde_json::json!({ "code": code, "name": name }).to_string();
    let authority = address.authority();
    let request = format!(
        "POST /api/pair HTTP/1.1\r\nHost: {authority}\r\nOrigin: https://{authority}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tokio::time::timeout(WRITE_WITHIN, write_all(&mut tls, request.as_bytes()))
        .await
        .map_err(|_| {
            crate::i18n::tf("room.link.too_long", "{address} took too long.", &[("address", &address.to_string())])
        })?
        .map_err(|e| {
            crate::i18n::tf(
                "room.link.broke_at",
                "The connection to {address} broke: {problem}",
                &[("address", &address.to_string()), ("problem", &e.to_string())],
            )
        })?;
    let mut answer = Vec::new();
    let read = async {
        loop {
            match read_some(&mut tls, &mut answer).await {
                Ok(0) => return Ok(()),
                Ok(_) if answer.len() > 64 * 1024 => {
                    return Err(crate::i18n::t("room.link.answer_long", "The box's answer is too long.").to_owned());
                }
                Ok(_) => {}
                // A box that closes without TLS's own goodbye has still said all it will.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Err(e) => {
                    return Err(crate::i18n::tf(
                        "room.link.broke_at",
                        "The connection to {address} broke: {problem}",
                        &[("address", &address.to_string()), ("problem", &e.to_string())],
                    ));
                }
            }
        }
    };
    tokio::time::timeout(ANSWER_WITHIN, read).await.map_err(|_| {
        crate::i18n::tf(
            "room.link.answer_slow",
            "{address} didn't answer in time.",
            &[("address", &address.to_string())],
        )
    })??;
    let text = String::from_utf8_lossy(&answer);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head.split_whitespace().nth(1).and_then(|code| code.parse().ok()).unwrap_or(0);
    let said: serde_json::Value = serde_json::from_str(body.trim()).unwrap_or_default();
    if status != 200 || said["ok"] != serde_json::Value::Bool(true) {
        let words = said["text"].as_str().map(str::to_owned).unwrap_or_else(|| body.trim().chars().take(200).collect());
        return Err(crate::i18n::tf("room.link.refused", "The box refused: {words}", &[("words", &words)]));
    }
    let token = said["token"].as_str().filter(|token| !token.is_empty() && token.len() <= 128);
    let device = said["device"]["id"].as_str();
    let (Some(token), Some(device)) = (token, device) else {
        return Err(crate::i18n::t("room.link.no_token", "The box's answer had no token.").to_owned());
    };
    if said["device"]["role"].as_str() != Some("main") {
        return Err(crate::i18n::t("room.link.not_main", "The box paired this computer, but not as a main computer: open the attach with `sp remote pair --main` on the box.").to_owned());
    }
    Ok(Attached {
        room: Room {
            box_id: super::box_id_of(&fingerprint),
            name: address.host.clone(),
            address: address.to_string(),
            fingerprint,
            device: device.to_owned(),
            let_go: false,
        },
        token: token.to_owned(),
    })
}

/// An attach running off the main thread, with its answer to come.
pub struct Attaching {
    pub answer: std::sync::mpsc::Receiver<Result<Attached, String>>,
}

/// Starts an attach on a thread of its own.
pub fn start_attach(address: Address, code: String, check: String) -> Result<Attaching, String> {
    let (tx, answer) = std::sync::mpsc::channel();
    let name = crate::mirror::computer_name().unwrap_or_else(|| "SoftPresenter".to_owned());
    std::thread::Builder::new()
        .name("room attach".to_owned())
        .spawn(move || {
            let result = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime.block_on(attach(address, code, check, format!("SoftPresenter on {name}"))),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(result);
        })
        .map_err(|e| e.to_string())?;
    Ok(Attaching { answer })
}

/// The boxes attached to this main, and their links.
#[derive(Default)]
pub struct Rooms {
    /// Whether the kept boxes have been read and linked (once the screens' thread is there).
    pub started: bool,
    me: Option<Me>,
    tee: Option<Arc<Tee>>,
    pub links: Vec<Link>,
}

impl Rooms {
    /// Reads the boxes kept and links to each. The tee, when there are any, for the screens'
    /// handle.
    pub fn start(&mut self) -> Option<Arc<Tee>> {
        self.started = true;
        let kept = read_kept();
        for room in kept.rooms {
            if room.let_go {
                self.links.push(let_go_link(room));
                continue;
            }
            if let Err(problem) = self.link(room) {
                crate::applog::event("room", &problem);
            }
        }
        // A tee only while a box is followed (`link` makes it).
        self.tee.clone()
    }

    fn me(&mut self) -> Result<Me, String> {
        if let Some(me) = &self.me {
            return Ok(me.clone());
        }
        let mut kept = read_kept();
        let id = match kept.main_id {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4();
                kept.main_id = Some(id);
                write_kept(&kept)?;
                id
            }
        };
        let name = crate::mirror::computer_name().unwrap_or_else(|| "SoftPresenter".to_owned());
        let me = Me { id, name };
        self.me = Some(me.clone());
        Ok(me)
    }

    /// The tee, made with the first box.
    pub fn tee(&mut self) -> Result<Arc<Tee>, String> {
        if let Some(tee) = &self.tee {
            return Ok(tee.clone());
        }
        let tee = Tee::new()?;
        self.tee = Some(tee.clone());
        Ok(tee)
    }

    fn link(&mut self, room: Room) -> Result<(), String> {
        let token = crate::secrets::read(SERVICE, &room.box_id.to_string(), crate::secrets::Access::Silent)
            .map_err(|e| {
                crate::i18n::tf(
                    "room.link.token_unread",
                    "The token for {name} can't be read: {problem}",
                    &[("name", &room.name), ("problem", &e.words())],
                )
            })?
            .ok_or_else(|| {
                crate::i18n::tf(
                    "room.link.no_token_kept",
                    "No token is kept for {name}: attach it again.",
                    &[("name", &room.name)],
                )
            })?;
        let me = self.me()?;
        let tee = self.tee()?;
        self.links.retain(|link| link.room.box_id != room.box_id);
        self.links.push(spawn(room, token, me, tee)?);
        Ok(())
    }

    /// Keeps a box just attached, in place of any kept with its id, and links to it.
    pub fn keep(&mut self, attached: Attached) -> Result<(), String> {
        let Attached { room, token } = attached;
        crate::secrets::set(SERVICE, &room.box_id.to_string(), &token)?;
        let mut kept = read_kept();
        if kept.main_id.is_none() {
            kept.main_id = Some(self.me()?.id);
        }
        kept.rooms.retain(|have| have.box_id != room.box_id && have.address != room.address);
        kept.rooms.push(room.clone());
        write_kept(&kept)?;
        self.links.retain(|link| link.room.address != room.address);
        self.link(room)
    }

    /// The box these words name: by its name (kept, or as it says it now), its address or its id.
    pub fn find(&self, which: &str) -> Result<usize, String> {
        self.links
            .iter()
            .position(|link| {
                let status = link.status();
                link.room.name.eq_ignore_ascii_case(which)
                    || status.room.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(which))
                    || link.room.address == which
                    || link.room.box_id.to_string() == which
            })
            .ok_or_else(|| crate::i18n::tf("room.link.no_such", "No room attached is {which}.", &[("which", which)]))
    }

    /// Notes in what is kept whether this computer let go of a box.
    fn keep_let_go(&self, box_id: Uuid, let_go: bool) -> Result<(), String> {
        let mut kept = read_kept();
        for room in &mut kept.rooms {
            if room.box_id == box_id {
                room.let_go = let_go;
            }
        }
        write_kept(&kept)
    }

    /// Lets go of a box (`sp room release`), by its name, address or id: its link closes, telling
    /// the box so, and none is made again, even when this computer starts again, until
    /// [`Rooms::take`]. The box keeps the picture and a room phone may take over. Its room, and
    /// whether it was connected; `Ok(None)` when it was let go already.
    pub fn release(&mut self, which: &str) -> Result<Option<(Room, bool)>, String> {
        let at = self.find(which)?;
        if self.links[at].status().let_go {
            return Ok(None);
        }
        let box_id = self.links[at].room.box_id;
        self.keep_let_go(box_id, true)?;
        let link = &mut self.links[at];
        let connected = link.status().connected;
        link.room.let_go = true;
        link.stop.send_replace(Stop::Release);
        if let Ok(mut status) = link.status.lock() {
            status.let_go = true;
        }
        Ok(Some((link.room.clone(), connected)))
    }

    /// Takes control of a box again (`sp room take`), by its name, address or id: its link is made
    /// again, and the box follows this computer's screens as soon as it connects. So is a link
    /// that had stopped trying (the box had forgotten this computer, or was of another version);
    /// one that is there, or is being tried, is left as it is.
    pub fn take(&mut self, which: &str) -> Result<(Room, Taking), String> {
        let at = self.find(which)?;
        let mut room = self.links[at].room.clone();
        let status = self.links[at].status();
        let taking = status.taking();
        if taking != Taking::Again {
            return Ok((room, taking));
        }
        if status.let_go {
            self.keep_let_go(room.box_id, false)?;
        }
        room.let_go = false;
        if let Err(problem) = self.link(room.clone()) {
            // Still let go, as before: kept so, for the next start too.
            if status.let_go {
                let _ = self.keep_let_go(room.box_id, true);
            }
            return Err(problem);
        }
        Ok((room, taking))
    }

    /// Detaches a box, by its name, address or id: the box is told to forget this main if it is
    /// connected, and what is kept of it goes. Whether it was connected.
    pub fn detach(&mut self, which: &str) -> Result<(Room, bool), String> {
        let at = self.find(which)?;
        let link = self.links.remove(at);
        let connected = link.status().connected;
        link.stop.send_replace(Stop::Detach);
        let room = link.room.clone();
        let mut kept = read_kept();
        kept.rooms.retain(|have| have.box_id != room.box_id);
        write_kept(&kept)?;
        let _ = crate::secrets::delete(SERVICE, &room.box_id.to_string());
        Ok((room, connected))
    }

    /// The app quits: each box is told so (its link closes now, by its own thread, not when the
    /// process ends), so the room is free for a phone at once rather than kept for a link lost.
    pub fn goodbye(&mut self) {
        self.links.clear();
    }

    /// Notes each room's name as its box said it, in what is kept.
    pub fn keep_names(&mut self) {
        let mut renamed = false;
        for link in &mut self.links {
            if let Some(name) = link.status().room
                && !name.is_empty()
                && name != link.room.name
            {
                link.room.name = name;
                renamed = true;
            }
        }
        if renamed {
            let mut kept = read_kept();
            for room in &mut kept.rooms {
                if let Some(link) = self.links.iter().find(|link| link.room.box_id == room.box_id) {
                    room.name = link.room.name.clone();
                }
            }
            let _ = write_kept(&kept);
        }
    }
}

#[cfg(test)]
pub(crate) fn test_link(room: Room, token: String, tee: Arc<Tee>) -> Link {
    spawn(room, token, Me { id: Uuid::from_u128(7), name: "Test main".to_owned() }, tee).expect("link thread")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_rustls::rustls::server::{ClientHello, ResolvesServerCert};
    use tokio_rustls::rustls::sign::CertifiedKey;

    /// A document is counted on at the box for as long as it surely holds it, sent again once the
    /// box says it lacks it, once for each state, and never when it is too large to be sent.
    #[test]
    fn a_theme_the_box_lacks_is_sent_again_once_and_one_too_large_never() {
        let mut docs = SentDocs::default();
        for n in 0..=wire::MOST_DOCS / 2 {
            let hash = format!("theme {n}");
            assert!(docs.needs(&hash));
            docs.went(&hash);
            assert!(!docs.needs(&hash));
        }
        assert!(docs.needs("theme 0") && !docs.needs("theme 1"), "the oldest may have been let go at the box");
        // Lacked, and named by the newest state: both go again, once.
        let lacked = ["theme 1".to_owned()];
        assert!(docs.lacks(&lacked, Some(("theme 1", 9))));
        assert!(docs.needs("theme 1"));
        docs.went("theme 1");
        assert!(!docs.lacks(&lacked, Some(("theme 1", 9))), "no loop with a box that can't keep it");
        assert!(docs.lacks(&lacked, Some(("theme 1", 10))), "tried again with the next state");
        // Lacked by a state before the newest: the newest names another, and stays.
        assert!(!docs.lacks(&lacked, Some(("theme 2", 11))));
        assert!(docs.needs("theme 1"), "sent again when it is next needed");
        assert!(!docs.lacks(&[], Some(("theme 2", 11))));
        // Over 1 MiB: never sent, whatever the box says.
        docs.too_large = Some("huge".to_owned());
        assert!(!docs.needs("huge"));
        assert!(!docs.lacks(&["huge".to_owned()], Some(("huge", 12))));
        assert!(!docs.needs("huge"));
    }

    /// However a link ends, the status that says it is gone says why in the same step.
    #[test]
    fn a_link_that_ended_says_so_and_why_in_one_step() {
        let why = || "The box stopped answering.".to_owned();
        let up = || LinkStatus { connected: true, ..LinkStatus::default() };
        for ended in [Ended::Again { problem: why(), welcomed: true }, Ended::Refused(why()), Ended::GiveUp(why())] {
            let mut status = up();
            assert_eq!(status.end(&ended, false), None);
            assert!(!status.connected && !status.admin_off);
            assert_eq!(status.problem, Some(why()));
            assert_eq!(status.stopped, matches!(ended, Ended::GiveUp(_)));
            // Let go of meanwhile: that is no problem, and nothing is given up.
            let mut status = up();
            status.end(&ended, true);
            assert!(status.let_go && !status.stopped && status.problem.is_none());
        }
        let mut status = up();
        assert_eq!(status.end(&Ended::AdminOff, false), None);
        assert!(status.admin_off && status.problem.is_some());
        // The next try finds the same: what was said before is given back, so it is logged once.
        let first = status.problem.clone();
        assert_eq!(status.end(&Ended::AdminOff, false), first);
    }

    /// Taking control makes a link again that was let go or has stopped, and tells one that is
    /// there from one still being tried.
    #[test]
    fn taking_control_starts_a_stopped_link_and_knows_one_that_is_not_there() {
        let status = LinkStatus::default;
        let away = Some("No answer.".to_owned());
        assert_eq!(LinkStatus { let_go: true, ..status() }.taking(), Taking::Again);
        assert_eq!(LinkStatus { stopped: true, problem: away.clone(), ..status() }.taking(), Taking::Again);
        assert_eq!(LinkStatus { connected: true, ..status() }.taking(), Taking::Connected);
        assert_eq!(LinkStatus { problem: away.clone(), ..status() }.taking(), Taking::Trying(away));
        assert_eq!(status().taking(), Taking::Trying(None), "just started");
    }

    #[test]
    fn addresses_and_key_checks_are_read_as_typed() {
        let at = |host: &str, port| Address { host: host.to_owned(), port };
        assert_eq!(Address::parse("192.168.1.50:4316"), Ok(at("192.168.1.50", 4316)));
        assert_eq!(Address::parse("192.168.1.50"), Ok(at("192.168.1.50", 443)));
        assert_eq!(Address::parse("[fe80::1]:443"), Ok(at("fe80::1", 443)));
        assert_eq!(Address::parse("fellowship.local"), Ok(at("fellowship.local", 443)));
        for bad in ["", ":443", "box:", "box:99999", "fe80::1", "a b:443", "box/x:443", "[fe80::1]x"] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(at("fe80::1", 443).authority(), "[fe80::1]");
        assert_eq!(at("192.168.1.50", 4316).authority(), "192.168.1.50:4316");
        assert_eq!(typed_check("3fa2 0b1c-9D4E77aa"), Ok("3FA2-0B1C-9D4E-77AA".to_owned()));
        for bad in ["3FA2-0B1C-9D4E", "3FA2-0B1C-9D4E-77AG", "3FA2-0B1C-9D4E-77AA-1"] {
            assert!(typed_check(bad).is_err(), "{bad}");
        }
    }

    /// How a link ends decides whether it tries again: a main the room's admin disconnected
    /// tries again now and then (4423 as its link closes, 423 while it stays disconnected), so it
    /// follows once the admin turns that back on; a forgotten one stops.
    #[test]
    fn a_main_the_admin_disconnected_tries_again_and_a_forgotten_one_stops() {
        use crate::remote::server::close;
        assert_eq!(ended_by(close::MAIN_OFF, "", true), Ended::AdminOff);
        assert!(matches!(ended_by(close::SIGNED_OUT, "", true), Ended::GiveUp(_)));
        assert!(matches!(ended_by(close::NOT_MAIN, "", false), Ended::GiveUp(_)));
        assert!(matches!(ended_by(close::DISCONNECTED, "", true), Ended::Again { welcomed: true, .. }));
    }

    /// A box let go of is kept so: `let_go` in `rooms.json`, left out while false, so a file from
    /// before reads as it did.
    #[test]
    fn a_room_let_go_is_kept_so_and_left_out_while_not() {
        let room = Room {
            box_id: Uuid::from_u128(7),
            name: "Hall".to_owned(),
            address: "192.168.1.50:443".to_owned(),
            fingerprint: "AB".to_owned(),
            device: "d".to_owned(),
            let_go: false,
        };
        let text = serde_json::to_string(&room).expect("JSON");
        assert!(!text.contains("let_go"), "{text}");
        let read: Room = serde_json::from_str(&text).expect("read");
        assert!(!read.let_go);
        let let_go = Room { let_go: true, ..room };
        let read: Room = serde_json::from_str(&serde_json::to_string(&let_go).expect("JSON")).expect("read");
        assert!(read.let_go);
    }

    #[test]
    fn the_fingerprint_seen_is_the_one_the_box_shows() {
        let folder = crate::test_folder::folder().join(format!("sp-room-link-fp-{}", std::process::id()));
        let cert = crate::remote::cert::make(&folder, &crate::remote::cert::Names::now(None), false).expect("cert");
        assert_eq!(fingerprint_of(&cert.chain[0]).as_deref(), Some(cert.fingerprint.as_str()));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_tee_numbers_only_what_changes() {
        let tee = Tee::new().expect("tee");
        tee.take(&OutputMsg::Overlay(Overlay::default()));
        assert!(tee.current().is_none(), "no state before the first frame");
        let frame = super::super::wire::tests::frame();
        tee.take(&OutputMsg::Show(frame.clone()));
        tee.take(&OutputMsg::Show(frame.clone()));
        assert_eq!(tee.current().unwrap().seq, 1);
        let overlay = Overlay { copyright: Some("CCLI 1234".to_owned()), ..Overlay::default() };
        tee.take(&OutputMsg::Overlay(overlay));
        let current = tee.current().unwrap();
        assert_eq!(current.seq, 2);
        assert_eq!(current.hash, wire::doc_hash(&current.text));
        assert!(current.text.contains("CCLI 1234") && current.text.contains(tee.epoch()));
        assert_eq!(Tee::new().unwrap().epoch().len(), 22, "128 random bits");
    }

    /// A server that shows `chain` and signs the handshake with `key`.
    #[derive(Debug)]
    struct Shows(Arc<CertifiedKey>);

    impl ResolvesServerCert for Shows {
        fn resolve(&self, _: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
            Some(self.0.clone())
        }
    }

    /// Whether `connect_pinned` takes a server that shows `real`'s certificate and signs with
    /// `signs`'s key, pinned to `real`'s fingerprint; and whether the server finished its side.
    fn pinned_against(real: &crate::remote::cert::Cert, signs: &crate::remote::cert::Cert) -> (bool, bool) {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let key = provider.key_provider.load_private_key(signs.key.clone_key()).expect("key");
        let shows = Arc::new(Shows(Arc::new(CertifiedKey::new(real.chain.clone(), key))));
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_cert_resolver(shows);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("listening");
            let port = listener.local_addr().expect("port").port();
            let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
            let served = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.expect("accepted");
                let Ok(mut tls) = acceptor.accept(tcp).await else { return false };
                // A client that took the key says nothing until asked; one that refused it has
                // closed by now.
                let mut came = Vec::new();
                !matches!(
                    tokio::time::timeout(Duration::from_millis(300), read_some_server(&mut tls, &mut came)).await,
                    Ok(Ok(0)) | Ok(Err(_))
                )
            });
            let address = Address { host: "127.0.0.1".to_owned(), port };
            let kept = connect_pinned(&address, PinRule::Whole(real.fingerprint.clone())).await;
            let served = served.await.unwrap_or(false);
            (kept.is_ok(), served)
        })
    }

    async fn read_some_server(
        tls: &mut tokio_rustls::server::TlsStream<TcpStream>,
        into: &mut Vec<u8>,
    ) -> io::Result<usize> {
        let mut bytes = [0u8; 1024];
        let mut buf = ReadBuf::new(&mut bytes);
        std::future::poll_fn(|cx| Pin::new(&mut *tls).poll_read(cx, &mut buf)).await?;
        into.extend_from_slice(buf.filled());
        Ok(buf.filled().len())
    }

    /// The pin is on the key, and the handshake proves the key: the box's own certificate shown by
    /// a server without its private key is refused.
    #[test]
    fn the_right_certificate_with_another_private_key_is_refused() {
        let made = |name: &str| {
            let folder = crate::test_folder::folder().join(format!("sp-room-link-{name}-{}", std::process::id()));
            let cert = crate::remote::cert::make(&folder, &crate::remote::cert::Names::now(None), false).expect("cert");
            let _ = std::fs::remove_dir_all(folder);
            cert
        };
        let (real, other) = (made("real"), made("other"));
        assert_eq!(pinned_against(&real, &real), (true, true), "the box's own key is taken");
        let (taken, _) = pinned_against(&real, &other);
        assert!(!taken, "the box's certificate signed for with another key is refused");
    }
}
