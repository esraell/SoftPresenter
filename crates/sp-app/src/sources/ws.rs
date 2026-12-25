//! `websocket`: a WebSocket held open. Each text or binary message is a document in the source's
//! format. The `subscribe` message is sent each time it connects. A message or frame bigger
//! than [`Limits::message`] ends the connection; a quiet one is pinged every [`Limits::ping`]
//! (and one opened again at once, so that its answer says that the values still hold), and one
//! that says nothing at all for [`Limits::idle`] is opened again. `wss` is TLS checked
//! against the same roots the app's other downloads use (webpki-roots), never less.
//!
//! The socket waits at most [`Limits::poll`] for each read, so a stopped source notices within
//! that.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use tokio_rustls::rustls;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use crate::pictures::remote::LocalCheck;

use super::mapping;
use super::net::{self, Url};
use super::run::{Backoff, Ctx, Limits, Tried};
use super::{SourceConfig, Trouble};

pub fn run(mut ctx: Ctx) {
    let mut backoff = Backoff::new();
    while ctx.running() {
        ctx.connecting();
        let started = ctx.clock.now();
        let (trouble, heard) = session(&mut ctx);
        if !ctx.running() {
            break;
        }
        if heard || ctx.clock.now().duration_since(started) >= ctx.limits.settled {
            backoff.reset();
        }
        let wait = backoff.failed();
        ctx.trouble(trouble, wait);
        if !ctx.wait(wait) {
            break;
        }
    }
}

/// One connection, until it ends: why, and whether any message came.
fn session(ctx: &mut Ctx) -> (Trouble, bool) {
    let mut socket = match connect(&ctx.config, ctx.limits) {
        Ok(socket) => socket,
        Err(trouble) => return (trouble, false),
    };
    ctx.opened();
    if ctx.has_sent() && socket.send(Message::Ping(Default::default())).is_err() {
        return (Trouble::Closed, false);
    }
    let mut heard = false;
    let mut last_heard = ctx.clock.now();
    let mut last_ping = last_heard;
    loop {
        if !ctx.running() {
            let _ = socket.close(None);
            let _ = socket.flush();
            return (Trouble::Closed, heard);
        }
        let now = ctx.clock.now();
        match socket.read() {
            Ok(Message::Text(text)) => {
                (heard, last_heard) = (true, now);
                take(ctx, text.as_str().as_bytes());
            }
            Ok(Message::Binary(bytes)) => {
                (heard, last_heard) = (true, now);
                take(ctx, &bytes);
            }
            Ok(Message::Close(_)) => return (Trouble::Closed, heard),
            Ok(_) => {
                last_heard = now;
                ctx.heard();
            }
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                if now.duration_since(last_heard) >= ctx.limits.idle {
                    return (Trouble::Idle, heard);
                }
                ctx.quiet();
                if now.duration_since(last_heard) >= ctx.limits.ping && now.duration_since(last_ping) >= ctx.limits.ping
                {
                    last_ping = now;
                    if socket.send(Message::Ping(Default::default())).is_err() {
                        return (Trouble::Closed, heard);
                    }
                }
            }
            Err(error) => return (trouble_of(&error), heard),
        }
    }
}

/// A message's document, mapped and set.
fn take(ctx: &mut Ctx, bytes: &[u8]) {
    match mapping::read(ctx.config.format, bytes) {
        Ok(document) => {
            let picked = mapping::apply(ctx.config.target(), &ctx.config.map, &document, None);
            ctx.message(picked);
        }
        Err(trouble) => ctx.unreadable(trouble),
    }
}

/// The connection with limits in time of its own: a read or a write that can't go on is tried
/// again after a pause, until its time is up (then [`std::io::ErrorKind::WouldBlock`]). The
/// system's own limits (`SO_RCVTIMEO`) aren't used: on Windows a read that has reached one may
/// still be finished by the system afterwards, into memory used for something else by then.
struct Timed {
    tcp: TcpStream,
    read: Duration,
    write: Duration,
}

/// The first pause and the longest: each is twice the one before, so that values that come one
/// after another aren't held up and a quiet connection costs little.
const PAUSES: (Duration, Duration) = (Duration::from_millis(1), Duration::from_millis(16));

impl Timed {
    fn new(tcp: TcpStream, read: Duration, write: Duration) -> std::io::Result<Timed> {
        tcp.set_nonblocking(true)?;
        Ok(Timed { tcp, read, write })
    }

    fn within(limit: Duration, mut go: impl FnMut() -> std::io::Result<usize>) -> std::io::Result<usize> {
        let until = Instant::now() + limit;
        let mut pause = PAUSES.0;
        loop {
            match go() {
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(error);
                    }
                    std::thread::sleep(pause.min(left));
                    pause = (pause * 2).min(PAUSES.1);
                }
                done => return done,
            }
        }
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        Timed::within(self.read, || self.tcp.read(buffer))
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        Timed::within(self.write, || self.tcp.write(buffer))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.tcp.flush()
    }
}

/// Either side of the socket: plain, or TLS.
enum Stream {
    Plain(Timed),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, Timed>>),
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(stream) => stream.read(buffer),
            Stream::Tls(stream) => stream.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            Stream::Plain(stream) => stream.write(buffer),
            Stream::Tls(stream) => stream.write(buffer),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Stream::Plain(stream) => stream.flush(),
            Stream::Tls(stream) => stream.flush(),
        }
    }
}

/// The socket opened, its handshake done and its `subscribe` message sent, within
/// [`Limits::timeout`].
fn connect(config: &SourceConfig, limits: Limits) -> Result<WebSocket<Stream>, Trouble> {
    let url = config.address().map_err(|_| Trouble::Network)?;
    let deadline = Instant::now() + limits.timeout;
    let tcp = tcp(&url, limits.timeout, &limits.local)?;
    let _ = tcp.set_nodelay(true);
    let tcp = Timed::new(tcp, limits.poll, limits.timeout).map_err(|error| net::trouble_of_io(&error))?;
    let stream = if url.scheme.is_secure() {
        let name = rustls::pki_types::ServerName::try_from(url.host.clone()).map_err(|_| Trouble::Tls)?;
        let connection = rustls::ClientConnection::new(tls_config()?, name).map_err(|_| Trouble::Tls)?;
        Stream::Tls(Box::new(rustls::StreamOwned::new(connection, tcp)))
    } else {
        Stream::Plain(tcp)
    };
    let mut request = url.text().into_client_request().map_err(|_| Trouble::Network)?;
    for header in &config.headers {
        let name = tungstenite::http::HeaderName::from_bytes(header.name.as_bytes()).map_err(|_| Trouble::Network)?;
        let value = tungstenite::http::HeaderValue::from_str(&header.value).map_err(|_| Trouble::Network)?;
        request.headers_mut().append(name, value);
    }
    let settings =
        WebSocketConfig::default().max_message_size(Some(limits.message)).max_frame_size(Some(limits.message));
    let mut attempt = tungstenite::client::client_with_config(request, stream, Some(settings));
    let mut socket = loop {
        match attempt {
            Ok((socket, _)) => break socket,
            Err(HandshakeError::Interrupted(midway)) => {
                if Instant::now() >= deadline {
                    return Err(Trouble::TimedOut);
                }
                attempt = midway.handshake();
            }
            Err(HandshakeError::Failure(error)) => return Err(trouble_of(&error)),
        }
    };
    if let Some(message) = &config.subscribe {
        socket.send(Message::text(message.clone())).map_err(|error| trouble_of(&error))?;
    }
    Ok(socket)
}

/// A TCP connection to the address's host, trying each of its addresses. A host not written as
/// this computer's own network is looked up once, and refused ([`Trouble::Local`]) if any of its
/// addresses is local; the addresses checked are the ones connected to.
fn tcp(url: &Url, timeout: Duration, local: &LocalCheck) -> Result<TcpStream, Trouble> {
    use std::net::ToSocketAddrs;
    let addresses: Vec<_> =
        (url.host.as_str(), url.port).to_socket_addrs().map_err(|_| Trouble::HostNotFound)?.collect();
    if !(local.host)(&url.host) && addresses.iter().any(|address| (local.address)(address.ip())) {
        return Err(Trouble::Local);
    }
    let mut trouble = Trouble::HostNotFound;
    for address in addresses {
        match TcpStream::connect_timeout(&address, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => trouble = net::trouble_of_io(&error),
        }
    }
    Err(trouble)
}

/// TLS 1.2 and 1.3 as rustls has them, on aws-lc-rs (as ureq's), checked against webpki-roots.
fn tls_config() -> Result<Arc<rustls::ClientConfig>, Trouble> {
    static CONFIG: OnceLock<Option<Arc<rustls::ClientConfig>>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .ok()
                .map(|builder| Arc::new(builder.with_root_certificates(roots).with_no_client_auth()))
        })
        .clone()
        .ok_or(Trouble::Tls)
}

fn trouble_of(error: &tungstenite::Error) -> Trouble {
    match error {
        tungstenite::Error::Io(error) => match net::trouble_of_io(error) {
            Trouble::TimedOut => Trouble::Idle,
            trouble => trouble,
        },
        tungstenite::Error::Capacity(_) => Trouble::TooLarge,
        tungstenite::Error::Http(response) => Trouble::Status(response.status().as_u16()),
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => Trouble::Closed,
        _ => Trouble::Network,
    }
}

/// Waits for the first message, for `source test`: all within [`Limits::timeout`].
pub fn once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    let deadline = Instant::now() + limits.timeout;
    let mut socket = connect(config, limits)?;
    loop {
        if Instant::now() >= deadline {
            return Err(Trouble::Idle);
        }
        let bytes = match socket.read() {
            Ok(Message::Text(text)) => text.as_str().as_bytes().to_vec(),
            Ok(Message::Binary(bytes)) => bytes.to_vec(),
            Ok(Message::Close(_)) => return Err(Trouble::Closed),
            Ok(_) => continue,
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                continue;
            }
            Err(error) => return Err(trouble_of(&error)),
        };
        let _ = socket.close(None);
        let document = mapping::read(config.format, &bytes)?;
        let picked = mapping::apply(config.target(), &config.map, &document, None);
        return Ok(Tried { batch: picked.batch, missing: picked.missing, event: None });
    }
}

#[cfg(test)]
mod timed {
    use super::*;

    /// Nothing comes: the read gives up at its limit. Something comes: it is read then, not at
    /// the limit; and a write to somebody who doesn't read gives up too.
    #[test]
    fn reads_and_writes_keep_their_limits() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let tcp = TcpStream::connect(listener.local_addr().expect("address")).expect("connect");
        let (mut other, _) = listener.accept().expect("accept");
        let mut timed = Timed::new(tcp, Duration::from_millis(150), Duration::from_millis(150)).expect("timed");
        let at = Instant::now();
        let error = timed.read(&mut [0; 8]).expect_err("nothing came");
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        assert!(at.elapsed() >= Duration::from_millis(145), "{:?}", at.elapsed());

        timed.read = Duration::from_secs(60);
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            other.write_all(b"seven").expect("write");
            other
        });
        let mut got = [0; 8];
        assert_eq!(timed.read(&mut got).expect("read"), 5);
        assert!(at.elapsed() < Duration::from_secs(30), "read as it came");
        let _other = writer.join().expect("writer");

        let block = vec![0u8; 1 << 20];
        let full = (0..1000).find_map(|_| timed.write(&block).err()).expect("nobody reads");
        assert_eq!(full.kind(), std::io::ErrorKind::WouldBlock);
    }
}
