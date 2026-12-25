//! Loopback HTTP proxy for web boxes. Outside pages cannot connect to this computer or the
//! local network. The proxy checks the requested host and every IP returned by the resolver,
//! then dials a checked IP directly so a DNS change cannot redirect that connection.
//! Loopback HTTP privilege grants access only to loopback destinations among local addresses.
//!
//! An address counts as local when the classifier says so, when it is this computer's own (the
//! address it would send from to reach it: its public or global IPv6 addresses), or when it is
//! an IPv6 address on the same /64 network as that address (a device on the local network with
//! a global address). The route is asked of the system without sending anything, so a refused
//! destination never sees a connection.
//!
//! A page loses its privilege when it goes outside. From then on, the connections it opened to
//! local destinations carry nothing more in either direction, and they close.
//!
//! A plain HTTP request is one exchange: its header and body (by its Content-Length, or its
//! chunks) go to the destination it names, and a second request on the same connection is
//! never sent there; the connection closes instead, and the browser asks again on a new one.
//!
//! No read or write goes on after a limit in time of the system's (`SO_RCVTIMEO`,
//! `SO_SNDTIMEO`) has run out: on Windows the system may still finish it afterwards, into memory
//! used for something else by then, and what it carried is lost. A connection that reached such
//! a limit closes. What passes waits without one, and a thread beside it looks when it must end.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use crate::web::Opening;
use crate::web::{TestHost, is_local_host, loopback, parts};

const HEADER_LIMIT: usize = 16 * 1024;
const CONNECTION_LIMIT: usize = 256;
const DEADLINE: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(600);
const LOG_INTERVAL: Duration = Duration::from_secs(60);
/// How often a connection is looked at for whether it may go on, and how long a reply may take.
const POLL: Duration = Duration::from_millis(200);

/// The web box's current permission to reach local destinations.
#[derive(Clone)]
pub struct Privilege(Arc<AtomicU8>);

impl Privilege {
    pub fn new(opening: Opening) -> Self {
        Self(Arc::new(AtomicU8::new(opening as u8)))
    }

    pub fn set(&self, opening: Opening) {
        self.0.store(opening as u8, Ordering::Release);
    }

    pub fn get(&self) -> Opening {
        match self.0.load(Ordering::Acquire) {
            value if value == Opening::Local as u8 => Opening::Local,
            value if value == Opening::LoopbackHttp as u8 => Opening::LoopbackHttp,
            _ => Opening::Outside,
        }
    }
}

/// Owns the listener and signals its connections to close on drop.
pub struct Proxy {
    port: u16,
    state: Arc<State>,
    listener: Option<JoinHandle<()>>,
}

impl Proxy {
    pub fn start(privilege: Privilege, log: fn(&str)) -> io::Result<Self> {
        // In a test copy on Windows and Linux, the web block's probe gives its made-up names
        // their addresses.
        #[cfg(any(target_os = "linux", windows))]
        let stand_ins = crate::web::test_hosts();
        #[cfg(not(any(target_os = "linux", windows)))]
        let stand_ins = Vec::new();
        Self::start_with(privilege, log, Environment { stand_ins, ..Environment::default() })
    }

    fn start_with(privilege: Privilege, log: fn(&str), environment: Environment) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let state = Arc::new(State {
            privilege,
            log,
            environment,
            stopped: AtomicBool::new(false),
            connections: Arc::default(),
            lookups: Arc::default(),
            refusals: Mutex::default(),
        });
        let workers = state.clone();
        let listener = thread::Builder::new().name("web proxy".into()).spawn(move || workers.accept(&listener))?;
        Ok(Self { port, state, listener: Some(listener) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.state.stopped.store(true, Ordering::Release);
        if let Some(listener) = self.listener.take() {
            listener.thread().unpark();
            let _ = listener.join();
        }
    }
}

type Resolve = fn(&str, u16) -> io::Result<Vec<SocketAddr>>;

struct Environment {
    resolve: Resolve,
    now: fn() -> Instant,
    local_ip: fn(IpAddr) -> bool,
    /// The address this computer would send from to reach an address.
    source: fn(IpAddr) -> Option<IpAddr>,
    /// Names given their addresses in a test copy (the probe's); one marked outside skips the
    /// address checks.
    stand_ins: Vec<TestHost>,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            resolve: |host, port| Ok((host, port).to_socket_addrs()?.collect()),
            now: Instant::now,
            local_ip: |ip| is_local_host(&ip.to_string()),
            source: route_source,
            stand_ins: Vec::new(),
        }
    }
}

/// The address the system would send from to reach `peer`. Connecting a UDP socket only picks
/// a route; nothing is sent.
fn route_source(peer: IpAddr) -> Option<IpAddr> {
    let any = match peer {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((peer, 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Whether an address a name resolved to is this computer or its local network, as a web page
/// box that may only go outside judges it: a loopback, private, link-local or shared address
/// ([`is_local_host`]), this computer's own address, or one on its IPv6 /64 network. For
/// anything else that fetches an address an outsider chose (a picture a value names).
pub fn is_local_address(ip: IpAddr) -> bool {
    is_local_host(&ip.to_string()) || route_source(ip).is_some_and(|source| own_network(source, ip))
}

/// Whether `peer` is this computer's own address (the one it sends from to reach it), or an
/// IPv6 address on the same /64 network as that one.
fn own_network(source: IpAddr, peer: IpAddr) -> bool {
    match (source.to_canonical(), peer.to_canonical()) {
        (source, peer) if source == peer => true,
        (IpAddr::V6(source), IpAddr::V6(peer)) => source.segments()[..4] == peer.segments()[..4],
        _ => false,
    }
}

/// What a destination asks of the page's privilege.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    /// The internet: every page may go there.
    Outside,
    /// This computer by its loopback name or address: a page opened on it by plain HTTP may go
    /// there too.
    Loopback,
    /// This computer by another address, or the local network.
    Local,
}

impl Reach {
    fn of_name(host: &str) -> Self {
        if !is_local_host(host) {
            Self::Outside
        } else if host == "::1" || loopback(host) {
            Self::Loopback
        } else {
            Self::Local
        }
    }

    fn allowed(self, opening: Opening) -> bool {
        match self {
            Self::Outside => true,
            Self::Loopback => opening != Opening::Outside,
            Self::Local => opening == Opening::Local,
        }
    }
}

struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn acquire(counter: &Arc<AtomicUsize>) -> Option<Self> {
        counter
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| (count < CONNECTION_LIMIT).then_some(count + 1))
            .ok()?;
        Some(Self(counter.clone()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Refusals {
    hosts: HashMap<String, Instant>,
    pruned_at: Option<Instant>,
}

struct State {
    privilege: Privilege,
    log: fn(&str),
    environment: Environment,
    stopped: AtomicBool,
    connections: Arc<AtomicUsize>,
    lookups: Arc<AtomicUsize>,
    refusals: Mutex<Refusals>,
}

impl State {
    fn now(&self) -> Instant {
        (self.environment.now)()
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn accept(self: &Arc<Self>, listener: &TcpListener) {
        while !self.stopped() {
            match listener.accept() {
                Ok((mut client, peer)) if peer.ip().is_loopback() => {
                    let Some(slot) = Slot::acquire(&self.connections) else {
                        let _ = client.set_nonblocking(true);
                        let _ = reply(&mut client, "503 Service Unavailable", "Too many connections.\n");
                        continue;
                    };
                    let state = self.clone();
                    let accepted = self.now();
                    let _ = thread::Builder::new().name("web proxy connection".into()).spawn(move || {
                        let _slot = slot;
                        let _ = state.serve(client, accepted);
                    });
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => thread::park_timeout(Duration::from_millis(20)),
            }
        }
    }

    fn serve(&self, mut client: TcpStream, accepted: Instant) -> io::Result<()> {
        client.set_nonblocking(false)?;
        client.set_write_timeout(Some(POLL))?;
        let Some((bytes, end)) = self.read_header(&mut client, accepted)? else {
            return reject(client, "400 Bad Request", "Invalid proxy request.\n");
        };
        let Some(request) = Request::parse(&bytes[..end - 4]) else {
            return reject(client, "400 Bad Request", "Invalid proxy request.\n");
        };

        let (mut upstream, reach) = match self.destination(&request) {
            Ok(upstream) => upstream,
            Err(DestinationError::Local) => {
                self.log_refusal(request.host);
                return reject(client, "403 Forbidden", "Local addresses are blocked.\n");
            }
            Err(DestinationError::Port) => {
                return reject(client, "403 Forbidden", "Port zero is blocked.\n");
            }
            Err(DestinationError::Unavailable) => {
                return reject(client, "502 Bad Gateway", "Could not reach the destination.\n");
            }
        };
        if self.stopped() {
            return Ok(());
        }
        // The page may have gone outside while this connection was being made.
        if !reach.allowed(self.privilege.get()) {
            self.log_refusal(request.host);
            return reject(client, "403 Forbidden", "Local addresses are blocked.\n");
        }
        for stream in [&client, &upstream] {
            stream.set_read_timeout(None)?;
            stream.set_write_timeout(Some(IDLE))?;
        }
        if let Some(header) = &request.forward {
            upstream.write_all(header)?;
        } else {
            client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        }
        // A plain HTTP request ends with its body; a CONNECT or WebSocket tunnel carries anything.
        let one_request = (request.forward.is_some() && !request.upgrade).then_some(request.body);
        self.relay(&client, &upstream, &bytes[end..], one_request, reach);
        Ok(())
    }

    /// The bytes read and where the header in them ends; `None` when it isn't one. An error, a
    /// header that took too long among them, closes the connection without a reply.
    fn read_header(&self, client: &mut TcpStream, accepted: Instant) -> io::Result<Option<(Vec<u8>, usize)>> {
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        while !self.stopped() && bytes.len() < HEADER_LIMIT {
            let left = DEADLINE.saturating_sub(self.now().duration_since(accepted));
            if left.is_zero() {
                break;
            }
            client.set_read_timeout(Some(left))?;
            let size = buffer.len().min(HEADER_LIMIT - bytes.len());
            match client.read(&mut buffer[..size]) {
                Ok(0) => break,
                Ok(count) => {
                    let start = bytes.len().saturating_sub(3);
                    bytes.extend_from_slice(&buffer[..count]);
                    if let Some(end) = bytes[start..].windows(4).position(|four| four == b"\r\n\r\n") {
                        let in_time = self.now().duration_since(accepted) < DEADLINE;
                        return Ok(in_time.then_some((bytes, start + end + 4)));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn destination(&self, request: &Request<'_>) -> Result<(TcpStream, Reach), DestinationError> {
        let Request { host, port, .. } = *request;
        let name = Reach::of_name(host);
        if !name.allowed(self.privilege.get()) {
            return Err(DestinationError::Local);
        }
        if port == 0 {
            return Err(DestinationError::Port);
        }
        let stand_in = self
            .environment
            .stand_ins
            .iter()
            .find(|stand_in| stand_in.name.eq_ignore_ascii_case(host.trim_end_matches('.')));
        let addresses = match (stand_in, host.parse::<IpAddr>()) {
            (Some(stand_in), _) => vec![SocketAddr::new(stand_in.address, port)],
            (None, Ok(ip)) => vec![SocketAddr::new(ip, port)],
            (None, Err(_)) => self.resolve(host, port).ok_or(DestinationError::Unavailable)?,
        };
        // Every address the name has counts, not only the one connected to.
        let reach = if stand_in.is_some_and(|stand_in| stand_in.outside) {
            name
        } else {
            addresses.iter().map(|address| self.reach(address.ip())).fold(name, Ord::max)
        };

        let until = self.now() + DEADLINE;
        for address in &addresses {
            if self.stopped() {
                break;
            }
            if !reach.allowed(self.privilege.get()) {
                return Err(DestinationError::Local);
            }
            let left = until.saturating_duration_since(self.now());
            if left.is_zero() {
                break;
            }
            if let Ok(stream) = TcpStream::connect_timeout(address, left) {
                return Ok((stream, reach));
            }
        }
        Err(DestinationError::Unavailable)
    }

    fn reach(&self, ip: IpAddr) -> Reach {
        if (self.environment.local_ip)(ip) {
            Reach::of_name(&ip.to_string()).max(Reach::Loopback)
        } else if (self.environment.source)(ip).is_some_and(|source| own_network(source, ip)) {
            Reach::Local
        } else {
            Reach::Outside
        }
    }

    fn resolve(&self, host: &str, port: u16) -> Option<Vec<SocketAddr>> {
        // The system resolver cannot be interrupted with std. Limit both the wait and the
        // number of lookups that may still be blocked inside it after their clients leave.
        let slot = Slot::acquire(&self.lookups)?;
        let host = host.to_owned();
        let resolve = self.environment.resolve;
        let (send, receive) = mpsc::sync_channel(1);
        let until = self.now() + DEADLINE;
        thread::Builder::new()
            .name("web proxy DNS".into())
            .spawn(move || {
                let _slot = slot;
                let _ = send.send(resolve(&host, port));
            })
            .ok()?;
        while !self.stopped() {
            let left = until.saturating_duration_since(self.now());
            if left.is_zero() {
                break;
            }
            match receive.recv_timeout(left.min(POLL)) {
                Ok(answer) if self.now() < until => return answer.ok(),
                Ok(_) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        None
    }

    fn log_refusal(&self, host: &str) {
        let now = self.now();
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let mut refusals = self.refusals.lock().unwrap();
        if refusals.pruned_at.is_none_or(|at| now.duration_since(at) >= LOG_INTERVAL) {
            refusals.hosts.retain(|_, at| now.duration_since(*at) < LOG_INTERVAL);
            refusals.pruned_at = Some(now);
        }
        if refusals.hosts.get(&host).is_some_and(|at| now.duration_since(*at) < LOG_INTERVAL) {
            return;
        }
        refusals.hosts.insert(host.clone(), now);
        drop(refusals);
        (self.log)(&format!("refused a web page's connection to {host}: local address"));
    }

    fn relay(&self, client: &TcpStream, upstream: &TcpStream, prefix: &[u8], one_request: Option<Body>, reach: Reach) {
        let active = Mutex::new(self.now());
        let close = || {
            let _ = client.shutdown(Shutdown::Both);
            let _ = upstream.shutdown(Shutdown::Both);
        };
        // Never sent on: it hangs up when the download has ended.
        let (downloading, ended) = mpsc::channel::<()>();
        thread::scope(|scope| {
            let upload = thread::Builder::new().name("web proxy upload".into()).spawn_scoped(scope, || {
                let end = one_request.map(BodyEnd::new);
                if self.copy(client, upstream, prefix, &active, reach, end).is_ok() && one_request.is_some() {
                    // An HTTP client can finish sending its request and still read the reply.
                    let _ = upstream.shutdown(Shutdown::Write);
                } else {
                    close();
                }
            });
            let download = thread::Builder::new().name("web proxy download".into()).spawn_scoped(scope, || {
                let _downloading = downloading;
                let _ = self.copy(upstream, client, &[], &active, reach, None);
            });
            // The reads wait without a limit: closing is what ends them.
            while upload.is_ok()
                && download.is_ok()
                && ended.recv_timeout(POLL) == Err(mpsc::RecvTimeoutError::Timeout)
                && self.relay_active(&active, reach)
            {}
            close();
        });
    }

    fn copy(
        &self,
        mut from: &TcpStream,
        to: &TcpStream,
        prefix: &[u8],
        active: &Mutex<Instant>,
        reach: Reach,
        mut end: Option<BodyEnd>,
    ) -> io::Result<()> {
        self.pass(to, prefix, active, reach, &mut end)?;
        let mut buffer = [0; 16 * 1024];
        while self.relay_active(active, reach) {
            match from.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(count) => self.pass(to, &buffer[..count], active, reach, &mut end)?,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    /// Forwards what may go on: everything, or for a plain HTTP request its body and nothing
    /// after it (a byte more is a second request, and ends the connection).
    fn pass(
        &self,
        to: &TcpStream,
        bytes: &[u8],
        active: &Mutex<Instant>,
        reach: Reach,
        end: &mut Option<BodyEnd>,
    ) -> io::Result<()> {
        let Some(end) = end else { return self.forward(to, bytes, active, reach) };
        let body = end.take(bytes).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed chunks"))?;
        self.forward(to, &bytes[..body], active, reach)?;
        if body < bytes.len() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a second request on one connection"));
        }
        Ok(())
    }

    /// Writes only while the page may still reach the destination: every write asks again.
    fn forward(&self, mut to: &TcpStream, mut pending: &[u8], active: &Mutex<Instant>, reach: Reach) -> io::Result<()> {
        while !pending.is_empty() {
            if !self.relay_active(active, reach) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match to.write(pending) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(count) => {
                    pending = &pending[count..];
                    *active.lock().unwrap() = self.now();
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn relay_active(&self, active: &Mutex<Instant>, reach: Reach) -> bool {
        !self.stopped()
            && reach.allowed(self.privilege.get())
            && self.now().duration_since(*active.lock().unwrap()) < IDLE
    }
}

enum DestinationError {
    Local,
    Port,
    Unavailable,
}

fn reply(client: &mut TcpStream, status: &str, body: &str) -> io::Result<()> {
    let response = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    client.write_all(response.as_bytes())?;
    client.shutdown(Shutdown::Write)
}

fn reject(mut client: TcpStream, status: &str, body: &str) -> io::Result<()> {
    reply(&mut client, status, body)?;
    // Give the peer time to see the reply and close. A close with unread request bytes can
    // reset the socket and discard the reply. Discard any trailing bytes within fixed limits.
    let until = Instant::now() + POLL;
    let mut remaining = HEADER_LIMIT;
    let mut buffer = [0; 4096];
    while remaining > 0 {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        client.set_read_timeout(Some(left))?;
        let size = remaining.min(buffer.len());
        match client.read(&mut buffer[..size]) {
            Ok(0) | Err(_) => break,
            Ok(count) => remaining -= count,
        }
    }
    Ok(())
}

/// How a request's body ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Body {
    Length(u64),
    Chunked,
}

/// Follows a request body as it passes, to find where it ends.
#[derive(Clone, Copy, Debug)]
enum BodyEnd {
    Length(u64),
    /// A chunk's size line: the size so far, how many digits it has, and whether an extension
    /// (after `;`) has begun.
    Size(u64, u8, bool),
    SizeLf(u64),
    Data(u64),
    DataCr,
    DataLf,
    /// A trailer line, and whether it is empty so far (the empty one ends the body).
    Trailer(bool),
    TrailerLf(bool),
    Done,
}

impl BodyEnd {
    fn new(body: Body) -> Self {
        match body {
            Body::Length(0) => Self::Done,
            Body::Length(length) => Self::Length(length),
            Body::Chunked => Self::Size(0, 0, false),
        }
    }

    /// How many of these bytes belong to the body (the rest come after it), or `None` when the
    /// chunks are malformed.
    fn take(&mut self, bytes: &[u8]) -> Option<usize> {
        let mut at = 0;
        while at < bytes.len() {
            let byte = bytes[at];
            let available = (bytes.len() - at) as u64;
            *self = match *self {
                Self::Done => return Some(at),
                Self::Length(left) => {
                    let taken = left.min(available);
                    at += taken as usize;
                    *self = if taken == left { Self::Done } else { Self::Length(left - taken) };
                    continue;
                }
                Self::Data(left) => {
                    let taken = left.min(available);
                    at += taken as usize;
                    *self = if taken == left { Self::DataCr } else { Self::Data(left - taken) };
                    continue;
                }
                Self::Size(size, digits, false) if byte.is_ascii_hexdigit() => {
                    let digit = u64::from((byte as char).to_digit(16)?);
                    if digits == 15 {
                        return None;
                    }
                    Self::Size((size << 4) | digit, digits + 1, false)
                }
                Self::Size(size, digits, _) if byte == b'\r' && digits > 0 => Self::SizeLf(size),
                Self::Size(size, digits, _) if byte == b';' && digits > 0 => Self::Size(size, digits, true),
                Self::Size(size, digits, true) if !byte.is_ascii_control() || byte == b'\t' => {
                    Self::Size(size, digits, true)
                }
                Self::SizeLf(0) if byte == b'\n' => Self::Trailer(true),
                Self::SizeLf(size) if byte == b'\n' => Self::Data(size),
                Self::DataCr if byte == b'\r' => Self::DataLf,
                Self::DataLf if byte == b'\n' => Self::Size(0, 0, false),
                Self::Trailer(empty) if byte == b'\r' => Self::TrailerLf(empty),
                Self::Trailer(_) if !byte.is_ascii_control() || byte == b'\t' => Self::Trailer(false),
                Self::TrailerLf(true) if byte == b'\n' => Self::Done,
                Self::TrailerLf(false) if byte == b'\n' => Self::Trailer(true),
                _ => return None,
            };
            at += 1;
        }
        Some(at)
    }
}

struct Request<'a> {
    host: &'a str,
    port: u16,
    forward: Option<Vec<u8>>,
    upgrade: bool,
    body: Body,
}

impl<'a> Request<'a> {
    fn parse(header: &'a [u8]) -> Option<Self> {
        let mut lines = header.split(|&byte| byte == b'\n').peekable();
        let line = std::str::from_utf8(next_line(&mut lines)?).ok()?;
        let mut words = line.split(' ');
        let (method, target, version) = (words.next()?, words.next()?, words.next()?);
        if words.next().is_some()
            || !token(method.as_bytes())
            || !matches!(version, "HTTP/1.0" | "HTTP/1.1")
            || !target.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return None;
        }

        let (authority, path, default_port) = if method == "CONNECT" {
            (target, "", None)
        } else {
            let (scheme, authority, path) = parts(target)?;
            if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("ws")) || path.contains(['#', '\\'])
            {
                return None;
            }
            (authority, path, Some(80))
        };
        let (host, port) = authority_host(authority, default_port)?;
        let mut headers = Vec::new();
        let mut upgrade = false;
        let mut connection_upgrade = false;
        let mut length = None;
        let mut chunked = false;
        while lines.peek().is_some() {
            let line = next_line(&mut lines)?;
            let colon = line.iter().position(|&byte| byte == b':')?;
            let (name, value) = (&line[..colon], &line[colon + 1..]);
            if !token(name) || value.iter().any(|&byte| byte.is_ascii_control() && byte != b'\t') {
                return None;
            }
            if name.eq_ignore_ascii_case(b"Connection") {
                connection_upgrade |=
                    value.split(|&byte| byte == b',').any(|word| word.trim_ascii().eq_ignore_ascii_case(b"upgrade"));
                continue;
            }
            if name.eq_ignore_ascii_case(b"Proxy-Connection")
                || name.eq_ignore_ascii_case(b"Proxy-Authorization")
                || name.eq_ignore_ascii_case(b"Host")
            {
                continue;
            }
            upgrade |= name.eq_ignore_ascii_case(b"Upgrade") && !value.trim_ascii().is_empty();
            if name.eq_ignore_ascii_case(b"Content-Length") {
                let value = std::str::from_utf8(value.trim_ascii()).ok()?;
                if value.is_empty() || !value.bytes().all(|digit| digit.is_ascii_digit()) {
                    return None;
                }
                let value = value.parse::<u64>().ok()?;
                if length.replace(value).is_some_and(|before| before != value) {
                    return None;
                }
            }
            if name.eq_ignore_ascii_case(b"Transfer-Encoding") {
                // Chunks are all a browser sends; anything else can't be followed to its end.
                if chunked || !value.trim_ascii().eq_ignore_ascii_case(b"chunked") {
                    return None;
                }
                chunked = true;
            }
            headers.extend_from_slice(line);
            headers.extend_from_slice(b"\r\n");
        }
        let upgrade = upgrade && connection_upgrade;
        let body = match (length, chunked) {
            // Both at once can be read two ways, so neither is taken.
            (Some(_), true) => return None,
            (_, true) => Body::Chunked,
            (length, false) => Body::Length(length.unwrap_or(0)),
        };
        let forward = (method != "CONNECT").then(|| {
            let slash = if path.starts_with('/') { "" } else { "/" };
            let mut out = format!("{method} {slash}{path} {version}\r\nHost: {authority}\r\n").into_bytes();
            out.extend_from_slice(&headers);
            out.extend_from_slice(if upgrade { b"Connection: Upgrade\r\n\r\n" } else { b"Connection: close\r\n\r\n" });
            out
        });
        Some(Self { host, port, forward, upgrade, body })
    }
}

fn next_line<'a>(lines: &mut std::iter::Peekable<impl Iterator<Item = &'a [u8]>>) -> Option<&'a [u8]> {
    let line = lines.next()?;
    if lines.peek().is_some() { line.strip_suffix(b"\r") } else { Some(line) }
}

fn token(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|&byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&byte))
}

fn authority_host(authority: &str, default_port: Option<u16>) -> Option<(&str, u16)> {
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, tail) = bracketed.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        (host, if tail.is_empty() { None } else { Some(tail.strip_prefix(':')?) })
    } else {
        let (host, port) = authority.split_once(':').map_or((authority, None), |(host, port)| (host, Some(port)));
        if host.is_empty() || !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte)) {
            return None;
        }
        (host, port)
    };
    let port = match port {
        Some(port) if port.bytes().all(|digit| digit.is_ascii_digit()) => port.parse().ok()?,
        Some(_) => return None,
        None => default_port?,
    };
    Some((host, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::Ipv4Addr;
    use std::sync::atomic::AtomicU64;

    const TEST_TIMEOUT: Duration = Duration::from_secs(3);

    fn proxy(opening: Opening) -> (Privilege, Proxy) {
        let privilege = Privilege::new(opening);
        let proxy = Proxy::start(privilege.clone(), |_| {}).unwrap();
        (privilege, proxy)
    }

    fn listener() -> TcpListener {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        listener
    }

    fn port(listener: &TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    fn accept(listener: &TcpListener) -> TcpStream {
        let start = Instant::now();
        loop {
            match listener.accept() {
                Ok((stream, _)) => return timed(stream),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock && start.elapsed() < TEST_TIMEOUT => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("destination did not accept the proxy: {error}"),
            }
        }
    }

    fn timed(stream: TcpStream) -> TcpStream {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(TEST_TIMEOUT)).unwrap();
        stream.set_write_timeout(Some(TEST_TIMEOUT)).unwrap();
        stream
    }

    fn client(proxy: &Proxy) -> BufReader<TcpStream> {
        BufReader::new(timed(TcpStream::connect((Ipv4Addr::LOCALHOST, proxy.port())).unwrap()))
    }

    fn send(stream: &mut BufReader<TcpStream>, request: &str) {
        stream.get_mut().write_all(request.as_bytes()).unwrap();
    }

    fn header(stream: &mut BufReader<TcpStream>) -> String {
        let mut header = String::new();
        while !header.ends_with("\r\n\r\n") {
            assert_ne!(stream.read_line(&mut header).unwrap(), 0, "{header:?}");
        }
        header
    }

    fn refused(mut stream: BufReader<TcpStream>, code: &str) {
        let response = header(&mut stream);
        assert!(response.starts_with(&format!("HTTP/1.1 {code} ")), "{response}");
        let mut body = String::new();
        stream.read_to_string(&mut body).unwrap();
        assert!(!body.is_empty());
    }

    fn connect(proxy: &Proxy, host: &str, listener: &TcpListener) -> BufReader<TcpStream> {
        let mut stream = client(proxy);
        send(&mut stream, &format!("CONNECT {host}:{} HTTP/1.1\r\n\r\n", port(listener)));
        stream
    }

    fn tunnel(stream: &mut BufReader<TcpStream>, destination: &TcpListener) -> TcpStream {
        assert_eq!(header(stream), "HTTP/1.1 200 Connection established\r\n\r\n");
        accept(destination)
    }

    fn echo(stream: &mut BufReader<TcpStream>, upstream: &mut TcpStream) {
        send(stream, "ping");
        let mut bytes = [0; 4];
        upstream.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ping");
        upstream.write_all(&bytes).unwrap();
        stream.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"ping");
    }

    fn no_connection(destination: &TcpListener) {
        assert_eq!(destination.accept().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn outside_refuses_loopback() {
        let (_, proxy) = proxy(Opening::Outside);
        let destination = listener();
        refused(connect(&proxy, "127.0.0.1", &destination), "403");
        no_connection(&destination);
    }

    #[test]
    fn local_connect_relays_both_ways() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let mut stream = client(&proxy);
        send(&mut stream, &format!("CONNECT 127.0.0.1:{} HTTP/1.1\r\n\r\nearly", port(&destination)));
        let mut upstream = tunnel(&mut stream, &destination);
        let mut early = [0; 5];
        upstream.read_exact(&mut early).unwrap();
        assert_eq!(&early, b"early");
        echo(&mut stream, &mut upstream);
    }

    #[test]
    fn outside_refuses_any_local_dns_answer() {
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |_| {},
            Environment {
                resolve: |host, port| {
                    let local = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
                    match host {
                        "captions.example" => Ok(vec![local]),
                        "mixed.example" => Ok(vec![SocketAddr::from(([127, 0, 0, 2], port)), local]),
                        _ => panic!("unexpected DNS name {host}"),
                    }
                },
                local_ip: |ip| ip == IpAddr::V4(Ipv4Addr::LOCALHOST),
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        for host in ["captions.example", "mixed.example"] {
            refused(connect(&proxy, host, &destination), "403");
            no_connection(&destination);
        }
    }

    #[test]
    fn outside_connects_to_checked_dns_address() {
        static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |_| {},
            Environment {
                resolve: |host, port| {
                    assert_eq!(host, "captions.example");
                    LOOKUPS.fetch_add(1, Ordering::Relaxed);
                    Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))])
                },
                local_ip: |_| false,
                source: |_| None,
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        let mut stream = connect(&proxy, "captions.example", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        echo(&mut stream, &mut upstream);
        assert_eq!(LOOKUPS.load(Ordering::Relaxed), 1);
    }

    /// Loopback stands in for an address of this computer the classifier doesn't know (a
    /// public or global IPv6 one): the system's route to it starts at that same address.
    #[test]
    fn outside_refuses_this_computers_own_address() {
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |_| {},
            Environment {
                resolve: |_, port| Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))]),
                local_ip: |_| false,
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        refused(connect(&proxy, "own.example", &destination), "403");
        no_connection(&destination);
    }

    #[test]
    fn outside_refuses_the_local_networks_ipv6_addresses() {
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |_| {},
            Environment {
                resolve: |_, port| Ok(vec![SocketAddr::new("2001:db8:5:6::99".parse().unwrap(), port)]),
                source: |_| Some("2001:db8:5:6::10".parse().unwrap()),
                ..Environment::default()
            },
        )
        .unwrap();
        // Refused before any connection is tried (that would answer 502).
        refused(connect(&proxy, "printer.example", &listener()), "403");
    }

    #[test]
    fn a_local_address_is_this_computer_or_a_local_network_and_nothing_outside() {
        let local = ["127.0.0.1", "10.1.2.3", "172.20.0.5", "192.168.1.20", "169.254.1.1", "100.64.0.9", "0.0.0.0"];
        let local_v6 = ["::1", "::", "fe80::1", "fd12:3456::1", "::ffff:192.168.0.1", "64:ff9b::a00:1"];
        for address in local.iter().chain(&local_v6) {
            assert!(is_local_address(address.parse().unwrap()), "{address}");
        }
        for address in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111"] {
            assert!(!is_local_address(address.parse().unwrap()), "{address}");
        }
    }

    #[test]
    fn own_network_is_this_computer_or_its_ipv6_network() {
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        for (source, peer, own) in [
            ("203.0.113.7", "203.0.113.7", true),
            ("203.0.113.7", "203.0.113.8", false),
            ("203.0.113.7", "::ffff:203.0.113.7", true),
            ("2001:db8:5:6::10", "2001:db8:5:6:a:b:c:d", true),
            ("2001:db8:5:6::10", "2001:db8:5:7::10", false),
            ("2001:db8:5:6::10", "203.0.113.7", false),
        ] {
            assert_eq!(own_network(ip(source), ip(peer)), own, "{source} {peer}");
        }
    }

    #[test]
    fn going_outside_closes_local_tunnels_before_another_byte() {
        let (privilege, proxy) = proxy(Opening::Local);
        let destination = listener();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        echo(&mut stream, &mut upstream);
        privilege.set(Opening::Outside);
        // Whichever way the page writes next, nothing arrives, and both ends close.
        let _ = stream.get_mut().write_all(b"after");
        let mut bytes = [0; 8];
        assert!(!matches!(upstream.read(&mut bytes), Ok(count) if count > 0), "{bytes:?}");
        let _ = upstream.write_all(b"reply");
        assert!(!matches!(stream.read(&mut bytes), Ok(count) if count > 0), "{bytes:?}");
    }

    #[test]
    fn going_outside_keeps_outside_tunnels() {
        let privilege = Privilege::new(Opening::Local);
        let proxy = Proxy::start_with(
            privilege.clone(),
            |_| {},
            Environment {
                resolve: |_, port| Ok(vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))]),
                local_ip: |_| false,
                source: |_| None,
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        let mut stream = connect(&proxy, "captions.example", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        privilege.set(Opening::Outside);
        echo(&mut stream, &mut upstream);
    }

    #[test]
    fn a_test_copys_stand_ins_are_outside_only_when_marked() {
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |_| {},
            Environment {
                resolve: |host, _| panic!("{host} was looked up"),
                stand_ins: crate::web::parse_test_hosts("outside.test=127.0.0.1!,rebind.test=127.0.0.1"),
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        let mut stream = connect(&proxy, "Outside.Test", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        echo(&mut stream, &mut upstream);
        refused(connect(&proxy, "rebind.test", &destination), "403");
        no_connection(&destination);
    }

    #[test]
    fn forwards_http_and_websocket_in_origin_form() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let authority = format!("127.0.0.1:{}", port(&destination));
        for upgrade in [false, true] {
            let mut stream = client(&proxy);
            let websocket = if upgrade {
                "Connection: keep-alive, upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
            } else {
                "Connection: keep-alive\r\n"
            };
            send(
                &mut stream,
                &format!(
                    "GET http://{authority}/captions?q=1 HTTP/1.1\r\nHost: {authority}\r\nX-Example: kept\r\n\
                 proxy-connection: keep-alive\r\nProxy-Authorization: test\r\n{websocket}\r\n"
                ),
            );
            let mut upstream = BufReader::new(accept(&destination));
            let request = header(&mut upstream);
            let framing = if upgrade {
                "Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\nConnection: Upgrade\r\n"
            } else {
                "Connection: close\r\n"
            };
            assert_eq!(
                request,
                format!("GET /captions?q=1 HTTP/1.1\r\nHost: {authority}\r\nX-Example: kept\r\n{framing}\r\n")
            );
            if upgrade {
                let response = "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
                send(&mut upstream, response);
                assert_eq!(header(&mut stream), response);
                echo(&mut stream, upstream.get_mut());
            } else {
                stream.get_ref().shutdown(Shutdown::Write).unwrap();
                send(&mut upstream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
                upstream.get_ref().shutdown(Shutdown::Write).unwrap();
                let mut response = String::new();
                stream.read_to_string(&mut response).unwrap();
                assert_eq!(response, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
            }
        }
    }

    #[test]
    fn a_plain_request_is_one_exchange() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let authority = format!("127.0.0.1:{}", port(&destination));
        let mut stream = client(&proxy);
        send(&mut stream, &format!("POST http://{authority}/one HTTP/1.1\r\nContent-Length: 5\r\n\r\nhel"));
        let mut upstream = BufReader::new(accept(&destination));
        assert_eq!(
            header(&mut upstream),
            format!("POST /one HTTP/1.1\r\nHost: {authority}\r\nContent-Length: 5\r\nConnection: close\r\n\r\n")
        );
        send(&mut stream, "lo");
        let mut body = [0; 5];
        upstream.read_exact(&mut body).unwrap();
        assert_eq!(&body, b"hello");
        // The destination answers and keeps the connection open, as a server may.
        send(&mut upstream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
        assert_eq!(header(&mut stream), "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n");
        let mut answer = [0; 2];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"ok");
        // A second request on the connection, for another site, never reaches this one: the
        // connection ends.
        send(&mut stream, "GET http://captions.example/two HTTP/1.1\r\n\r\n");
        let mut rest = Vec::new();
        upstream.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "{:?}", String::from_utf8_lossy(&rest));
        stream.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "{:?}", String::from_utf8_lossy(&rest));
    }

    #[test]
    fn chunks_go_to_their_end_and_no_further() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let authority = format!("127.0.0.1:{}", port(&destination));
        let chunks = "5;name=value\r\nhello\r\n0\r\nTrailer: kept\r\n\r\n";
        let mut stream = client(&proxy);
        send(
            &mut stream,
            &format!(
                "POST http://{authority}/ HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{chunks}GET /two HTTP/1.1\r\n\r\n"
            ),
        );
        let mut upstream = BufReader::new(accept(&destination));
        header(&mut upstream);
        let mut rest = String::new();
        upstream.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, chunks);
    }

    #[test]
    fn a_body_ends_where_its_framing_says() {
        let chunked = b"4\r\nwiki\r\n5;ext\r\npedia\r\n0\r\nExpires: never\r\n\r\n";
        let followed = [chunked.as_slice(), b"GET"].concat();
        assert_eq!(BodyEnd::new(Body::Chunked).take(&followed), Some(chunked.len()));
        // Byte by byte, the same end.
        let mut end = BodyEnd::new(Body::Chunked);
        let taken: usize = chunked.iter().map(|byte| end.take(&[*byte]).unwrap()).sum();
        assert_eq!(taken, chunked.len());
        assert_eq!(end.take(b"G"), Some(0));
        assert_eq!(BodyEnd::new(Body::Length(3)).take(b"abcdef"), Some(3));
        assert_eq!(BodyEnd::new(Body::Length(0)).take(b"x"), Some(0));
        let mut end = BodyEnd::new(Body::Length(4));
        assert_eq!((end.take(b"ab"), end.take(b"cdef")), (Some(2), Some(2)));
        for malformed in [&b"x\r\n"[..], b"\r\n", b"5\n", b"5\r\nhelloX", b"1000000000000000\r\n"] {
            assert_eq!(BodyEnd::new(Body::Chunked).take(malformed), None, "{malformed:?}");
        }
    }

    #[test]
    fn next_connection_observes_changed_privilege() {
        let (privilege, proxy) = proxy(Opening::Local);
        let destination = listener();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let _upstream = tunnel(&mut stream, &destination);
        privilege.set(Opening::Outside);
        refused(connect(&proxy, "127.0.0.1", &destination), "403");
        no_connection(&destination);
    }

    #[test]
    fn loopback_http_excludes_other_local_hosts() {
        let (_, proxy) = proxy(Opening::LoopbackHttp);
        let destination = listener();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let _upstream = tunnel(&mut stream, &destination);
        refused(connect(&proxy, "captions.local", &destination), "403");
        no_connection(&destination);
    }

    #[test]
    fn rejects_malformed_oversized_and_unsupported_requests() {
        let (_, proxy) = proxy(Opening::Local);
        let oversized = format!("GET http://127.0.0.1/ HTTP/1.1\r\nX-Long: {}", "x".repeat(HEADER_LIMIT));
        for request in [
            "CONNECT 127.0.0.1 HTTP/1.1\r\n\r\n",
            "CONNECT [::1]junk:80 HTTP/1.1\r\n\r\n",
            "GET http://127.0.0.1/ HTTP/1.1\r\nwrong header\r\n\r\n",
            "GET /captions HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            "GET ftp://127.0.0.1/captions HTTP/1.1\r\n\r\n",
            "POST http://127.0.0.1/ HTTP/1.1\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n",
            "POST http://127.0.0.1/ HTTP/1.1\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\n",
            "POST http://127.0.0.1/ HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
            "POST http://127.0.0.1/ HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
            &oversized,
        ] {
            let mut stream = client(&proxy);
            send(&mut stream, request);
            refused(stream, "400");
        }
        let mut stream = client(&proxy);
        send(&mut stream, "CONNECT 127.0.0.1:0 HTTP/1.1\r\n\r\n");
        refused(stream, "403");
    }

    #[test]
    fn rejects_the_257th_connection() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        // Reserve the first 255 slots through the production limiter so this test fits
        // within the file descriptor limit on macOS and leaves room for other tests.
        let held: Vec<_> = (0..255).map(|_| Slot::acquire(&proxy.state.connections).unwrap()).collect();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        assert_eq!(proxy.state.connections.load(Ordering::Relaxed), 256);
        refused(client(&proxy), "503");
        echo(&mut stream, &mut upstream);
        drop(held);
    }

    /// A page that stops reading for a while gets all of it once it reads on, and a tunnel quiet
    /// for longer than a look at it carries on.
    #[test]
    fn a_slow_reader_and_a_quiet_tunnel_lose_nothing() {
        const BLOCKS: usize = 512;
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        thread::sleep(POLL * 3);
        echo(&mut stream, &mut upstream);
        let block = |n: usize| (0..32 * 1024).map(|at| (at * 7 + n * 13) as u8).collect::<Vec<u8>>();
        let sender = thread::spawn(move || {
            upstream.set_write_timeout(None).unwrap();
            for n in 0..BLOCKS {
                upstream.write_all(&block(n)).unwrap();
            }
        });
        thread::sleep(POLL * 4);
        let mut got = vec![0; 32 * 1024];
        for n in 0..BLOCKS {
            stream.read_exact(&mut got).unwrap();
            assert!(got == block(n), "block {n} came as it was sent");
        }
        sender.join().unwrap();
    }

    #[test]
    fn dropping_proxy_closes_listener_and_tunnel() {
        let (_, proxy) = proxy(Opening::Local);
        let destination = listener();
        let mut stream = connect(&proxy, "127.0.0.1", &destination);
        let mut upstream = tunnel(&mut stream, &destination);
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, proxy.port()));
        drop(proxy);
        assert!(TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err());
        stream.get_ref().set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        upstream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        assert_eq!(upstream.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn refusal_logging_is_limited_per_host() {
        static TICKS: AtomicU64 = AtomicU64::new(0);
        static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let proxy = Proxy::start_with(
            Privilege::new(Opening::Outside),
            |line| LOGS.lock().unwrap().push(line.to_owned()),
            Environment {
                now: || Instant::now() + Duration::from_secs(TICKS.load(Ordering::Relaxed)),
                ..Environment::default()
            },
        )
        .unwrap();
        let destination = listener();
        for host in ["localhost", "LOCALHOST.", "127.0.0.1"] {
            refused(connect(&proxy, host, &destination), "403");
        }
        assert_eq!(LOGS.lock().unwrap().len(), 2);
        TICKS.store(60, Ordering::Relaxed);
        refused(connect(&proxy, "localhost", &destination), "403");
        assert_eq!(
            *LOGS.lock().unwrap(),
            [
                "refused a web page's connection to localhost: local address",
                "refused a web page's connection to 127.0.0.1: local address",
                "refused a web page's connection to localhost: local address",
            ]
        );
        no_connection(&destination);
    }
}
