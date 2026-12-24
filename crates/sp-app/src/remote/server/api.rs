//! `/api/v1/…`: the show's state for programs over plain HTTP, and its changes and events as
//! Server-Sent Events, for an overlay, a dashboard or a script that wants no WebSocket.
//!
//! - `GET /api/v1/state`: every part; `GET /api/v1/state/{part}`: one; `GET /api/v1/now`: the
//!   `now` part. Each carries `"api": 1`, the epoch and version, and `ETag: "<epoch>.<version>"`;
//!   asked again with that tag in `If-None-Match`, an answer is `304 Not Modified` while nothing
//!   changed.
//! - `GET /api/v1/events?parts=…&events=…`: a `snapshot`, then each `change` and `event`, as a
//!   page is sent them, each with `id: <epoch>.<version>.<seq>`; sent back as `Last-Event-ID`, a
//!   stream starts with what was missed (or a snapshot, when that can't be said). A `: beat`
//!   comment every 15 seconds.
//!
//! Every request passes the checks the WebSocket's does (this address, a device remembered),
//! with a program's token as `Authorization: Bearer` or a page's cookie; one with the cookie
//! that another site's page made is refused. No answer carries an `Access-Control-*` header, so
//! no other site's page can read one, and each says `Cross-Origin-Resource-Policy: same-origin`.
//! A stream counts as a connected page (the pages' limits, Disconnect and a forgotten device
//! close it), and a reader too slow to take what it is sent is let go.

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, Response, StatusCode, header, request::Parts};
use tokio::sync::mpsc;

use super::{
    BEAT_EVERY, Backend, Bucket, CONNECTS_A_MINUTE, Caller, Kick, SEEN_EVERY, Shared, WRITE_WITHIN, auth,
    change_message, close, finish, full, gate, hub, now_ms, only_wanted, origin_allowed, plain, policy, register,
    snapshot_message,
};
use crate::remote::state::SLOW_PARTS;
use crate::showstate::{API, Engine, Patterns};

/// How many requests to `/api/v1/` a device may make a second, with room for a burst of twice
/// that: a dashboard asking every second is far below it.
pub const READS_A_SECOND: f64 = 10.0;
/// How many messages wait for an event stream's reader before it is let go as too slow.
pub const EVENTS_WAITING: usize = 8;
/// While nothing else reads the state, the app is asked to publish it for a request at most
/// this often (each publish is the app's work, on its window's thread).
const REFRESH_EVERY: Duration = Duration::from_millis(200);
/// The longest query and `Last-Event-ID` read.
const LONGEST_QUERY: usize = 4096;
const LONGEST_EVENT_ID: usize = 64;

/// An event stream's hold on its connection. A connection is let go after
/// [`super::LONGEST_CONNECTION`]; one carrying an event stream is kept past that for as long as
/// its reader keeps taking what it is sent (a beat at least every [`BEAT_EVERY`]), and let go
/// [`WRITE_WITHIN`] after it stops.
pub struct Streaming {
    on: AtomicBool,
    born: Instant,
    /// Until when it is kept, in milliseconds after `born`.
    until: AtomicU64,
}

impl Streaming {
    pub fn new() -> Streaming {
        Streaming { on: AtomicBool::new(false), born: Instant::now(), until: AtomicU64::new(0) }
    }

    fn start(&self) {
        self.taken();
        self.on.store(true, Ordering::Release);
    }

    /// Its reader took a message: kept a while longer.
    fn taken(&self) {
        let until = self.born.elapsed() + BEAT_EVERY + WRITE_WITHIN;
        self.until.store(until.as_millis() as u64, Ordering::Release);
    }

    /// How much longer it is kept: `None` when the connection carries no event stream, or its
    /// reader has stopped taking what it is sent.
    pub fn left(&self) -> Option<Duration> {
        if !self.on.load(Ordering::Acquire) {
            return None;
        }
        let until = Duration::from_millis(self.until.load(Ordering::Acquire));
        until.checked_sub(self.born.elapsed()).filter(|left| !left.is_zero())
    }
}

/// A request that passed the checks: where it was sent and who is reading.
struct Reader {
    host: String,
    caller: Caller,
}

/// The checks every request to `/api/v1/` passes: those of [`gate`], then only `GET` and
/// `HEAD`, a device remembered, a page's cookie only from this page, and no more requests than
/// [`READS_A_SECOND`]. What to answer when one fails.
fn reader(shared: &Shared, parts: &Parts) -> Result<Reader, Box<Response<Body>>> {
    let gate = gate(shared, parts)?;
    let host = gate.host.clone();
    if parts.method != Method::GET && parts.method != Method::HEAD {
        let mut answer = plain(StatusCode::METHOD_NOT_ALLOWED, &host, "Only GET and HEAD.");
        answer.headers_mut().insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return Err(Box::new(answer));
    }
    let Some((device, name, role)) = gate.device else {
        let mut answer = plain(StatusCode::UNAUTHORIZED, &host, "Sign in first.");
        answer.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return Err(Box::new(answer));
    };
    if !gate.bearer && !from_this_page(parts, &host) {
        return Err(Box::new(plain(StatusCode::FORBIDDEN, &host, "Not from this page.")));
    }
    let may = shared.reads.lock().is_ok_and(|mut reads| {
        if reads.len() > 4 * auth::MOST_DEVICES {
            reads.clear();
        }
        reads.entry(device.clone()).or_insert_with(|| Bucket::new(READS_A_SECOND, READS_A_SECOND * 2.0)).take()
    });
    if !may {
        let mut answer = plain(StatusCode::TOO_MANY_REQUESTS, &host, "Too many requests from this device; slow down.");
        answer.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return Err(Box::new(answer));
    }
    let caller = Caller {
        client: shared.next_page.fetch_add(1, Ordering::AcqRel),
        device,
        name,
        ip: gate.ip,
        role,
        via: gate.via,
        seen: None,
    };
    Ok(Reader { host, caller })
}

/// Whether a request carrying a page's cookie came from this page, as far as its browser says:
/// an `Origin` (which a browser sends with another site's script's requests, and with an
/// `EventSource`'s across sites) must be this page's, and a `Sec-Fetch-Site`, where the browser
/// sends one, must say the same origin, or none (an address typed). One that says neither is
/// answered: only a page of this address could read the answer.
fn from_this_page(parts: &Parts, host: &str) -> bool {
    let origin = parts.headers.get(header::ORIGIN).is_none() || origin_allowed(parts, host);
    let site = parts
        .headers
        .get("sec-fetch-site")
        .map(|site| site.to_str().is_ok_and(|site| matches!(site, "same-origin" | "none")))
        .unwrap_or(true);
    origin && site
}

/// Asks the app to publish the state as it is now, for one `part` of it or all of them, unless
/// that is published as it changes already (once it has been for something that reads the state,
/// and the seldom-changing parts for something that reads them) or it did a moment ago. One request
/// asks at a time: another that comes meanwhile waits, and has what the first asked for. (The
/// overlay pages' own listener asks by the same rule, with a `published` of its own.)
pub(super) async fn fresh(
    engine: &Engine,
    published: &tokio::sync::Mutex<Option<Instant>>,
    backend: &dyn Backend,
    part: Option<&str>,
) {
    let mut seldom = SLOW_PARTS.into_iter().filter(|seldom| part.is_none_or(|part| part == *seldom));
    if engine.kept_current() && seldom.all(|part| engine.kept_up(part)) {
        return;
    }
    let mut published = published.lock().await;
    if published.is_none_or(|at| at.elapsed() >= REFRESH_EVERY) {
        let _ = tokio::time::timeout(Duration::from_secs(2), backend.refresh()).await;
        *published = Some(Instant::now());
    }
}

/// `GET /api/v1/state`: every part.
pub(super) async fn state(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    snapshot(&shared, request, None).await
}

/// `GET /api/v1/state/{part}`: one part.
pub(super) async fn state_part(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let name = request.uri().path().rsplit('/').next().unwrap_or_default().to_owned();
    snapshot(&shared, request, Some(&name)).await
}

/// `GET /api/v1/now`: the `now` part, as `/api/v1/state/now` gives it.
pub(super) async fn now(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    snapshot(&shared, request, Some("now")).await
}

async fn snapshot(shared: &Shared, request: Request, part: Option<&str>) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let reader = match reader(shared, &parts) {
        Ok(reader) => reader,
        Err(answer) => return *answer,
    };
    fresh(&shared.engine, &shared.refreshed, &*shared.backend, part).await;
    let (tag, body) = {
        let hub = shared.engine.hub();
        let tag = format!("\"{}.{}\"", hub.epoch(), hub.version());
        let head = format!(
            "{{\"api\":{API},\"epoch\":{},\"version\":{},\"now\":{}",
            serde_json::to_string(hub.epoch()).unwrap_or_default(),
            hub.version(),
            now_ms()
        );
        // Only the parts the reader's role is sent (`policy::part_open`): for a room phone the
        // others don't exist, and asking for one by name finds no such part.
        let role = reader.caller.role;
        let body = match part {
            None => Some(format!("{head},\"parts\":{}}}", hub::parts_object(&only_wanted(hub.all(), None, role)))),
            Some(name) => hub.part(name).filter(|_| policy::part_open(role, name)).map(|value| {
                let value = policy::part_for(role, name, value);
                format!("{head},\"part\":{},\"value\":{value}}}", serde_json::to_string(name).unwrap_or_default())
            }),
        };
        (tag, body)
    };
    let Some(body) = body else {
        return plain(StatusCode::NOT_FOUND, &reader.host, "No such part.");
    };
    let unchanged = unchanged(&parts, &tag);
    let response = Response::builder()
        .status(if unchanged { StatusCode::NOT_MODIFIED } else { StatusCode::OK })
        .header(header::ETAG, tag);
    let response = if unchanged {
        response.body(Body::empty())
    } else {
        response.header(header::CONTENT_TYPE, "application/json").body(Body::from(body))
    };
    finish(response.unwrap_or_default(), &reader.host)
}

/// Whether a request's `If-None-Match` names this tag (weak or strong), or any.
fn unchanged(parts: &Parts, tag: &str) -> bool {
    parts
        .headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|asked| asked == "*" || asked.strip_prefix("W/").unwrap_or(asked) == tag)
}

/// What a stream asked for in its query: the parts (all when it names none) and the events
/// (none when it names none), as a page asks in its hello.
#[derive(Default)]
struct Asked {
    parts: Option<Vec<String>>,
    events: Patterns,
}

impl Asked {
    /// `parts=now,timers&events=slide.*,timer.*`: words separated by commas, `%2C` and `%2A`
    /// taken as a comma and a star. `None` when a list can't be read (too long, or a pattern
    /// that isn't one); other words in the query are passed over.
    fn read(query: &str) -> Option<Asked> {
        if query.len() > LONGEST_QUERY {
            return None;
        }
        let mut asked = Asked::default();
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            match key {
                "parts" => {
                    let names = unescape(value)?
                        .split(',')
                        .filter(|name| !name.is_empty())
                        .map(serde_json::Value::from)
                        .collect();
                    asked.parts = Some(crate::showstate::read_parts(&serde_json::Value::Array(names))?);
                }
                "events" => asked.events = Patterns::from_words(&unescape(value)?)?,
                _ => {}
            }
        }
        Some(asked)
    }
}

/// A query's value with its `%XX` escapes undone; `None` when one is broken or the bytes aren't
/// UTF-8.
fn unescape(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte == b'%' {
            let hex = bytes.get(at + 1..at + 3).filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))?;
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Where a stream's reader got to, as each message's `id:` says it: `<epoch>.<version>.<seq>`.
#[derive(Default)]
struct Sent {
    epoch: String,
    version: u64,
    seq: u64,
}

impl Sent {
    fn read(id: &str) -> Option<Sent> {
        if id.len() > LONGEST_EVENT_ID {
            return None;
        }
        let mut words = id.trim().rsplitn(3, '.');
        let seq = words.next()?.parse().ok()?;
        let version = words.next()?.parse().ok()?;
        let epoch = words.next().filter(|epoch| !epoch.is_empty())?.to_owned();
        Some(Sent { epoch, version, seq })
    }

    fn id(&self) -> String {
        format!("{}.{}.{}", self.epoch, self.version, self.seq)
    }
}

/// `GET /api/v1/events`: the state's changes and the events, as Server-Sent Events.
pub(super) async fn events(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let Reader { host, caller } = match reader(&shared, &parts) {
        Ok(reader) => reader,
        Err(answer) => return *answer,
    };
    let Some(asked) = Asked::read(parts.uri.query().unwrap_or_default()) else {
        return plain(
            StatusCode::BAD_REQUEST,
            &host,
            "parts and events: up to 32 words each, separated by commas (events: a name, name.* or *).",
        );
    };
    let last = parts.headers.get("last-event-id").and_then(|id| id.to_str().ok()).and_then(Sent::read);
    // Its headers alone: nothing is started for a request that takes no body.
    if parts.method == Method::HEAD {
        return finish(stream_response(Body::empty()), &host);
    }
    if let Some(full) = full(&shared, &caller.device) {
        return plain(StatusCode::SERVICE_UNAVAILABLE, &host, full);
    }
    let may_connect = shared.connects.lock().is_ok_and(|mut connects| {
        if connects.len() > 4 * auth::MOST_DEVICES {
            connects.clear();
        }
        connects.entry(caller.device.clone()).or_insert_with(|| Bucket::new(CONNECTS_A_MINUTE / 60.0, 10.0)).take()
    });
    if !may_connect {
        return plain(StatusCode::TOO_MANY_REQUESTS, &host, "This device has connected too often; wait a minute.");
    }
    let Some(streaming) = parts.extensions.get::<Arc<Streaming>>().cloned() else {
        return plain(StatusCode::INTERNAL_SERVER_ERROR, &host, "Something went wrong.");
    };
    let kick = Arc::new(Kick::default());
    let Some(registered) = register(&shared, &caller, kick.clone()) else {
        return if shared.remembered(&caller.device) {
            plain(StatusCode::SERVICE_UNAVAILABLE, &host, "Too many pages are connected; close one first.")
        } else {
            plain(StatusCode::UNAUTHORIZED, &host, "Sign in first.")
        };
    };
    registered.read_only(asked.parts.as_deref());
    // The app publishes the state as it is now, so the first message is fresh.
    let _ = tokio::time::timeout(Duration::from_secs(2), shared.backend.refresh()).await;
    let (frames, taken) = mpsc::channel::<Bytes>(EVENTS_WAITING);
    streaming.start();
    let stream = Stream { shared, caller, kick, frames, asked, sent: Sent::default(), _registered: registered };
    tokio::spawn(stream.run(last));
    finish(stream_response(Body::new(EventBody { taken, streaming })), &host)
}

pub(super) fn stream_response(body: Body) -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        // Not kept for another request once the stream ends: it has no limit of its own.
        .header(header::CONNECTION, "close")
        .body(body)
        .unwrap_or_default()
}

/// The body of a stream whose messages come through `taken`, on a connection kept by
/// `streaming` for as long as its reader takes them (the overlay pages' own stream).
pub(super) fn stream_body(taken: mpsc::Receiver<Bytes>, streaming: Arc<Streaming>) -> Body {
    streaming.start();
    Body::new(EventBody { taken, streaming })
}

/// An event stream's body: the messages its [`Stream`] puts in, as the connection takes them.
struct EventBody {
    taken: mpsc::Receiver<Bytes>,
    streaming: Arc<Streaming>,
}

impl hyper::body::Body for EventBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, Infallible>>> {
        let body = self.get_mut();
        let frame = body.taken.poll_recv(cx);
        if let Poll::Ready(Some(_)) = frame {
            body.streaming.taken();
        }
        frame.map(|frame| frame.map(|bytes| Ok(hyper::body::Frame::data(bytes))))
    }
}

/// One event stream, while it lasts: what its reader asked for and has been sent.
struct Stream {
    shared: Arc<Shared>,
    caller: Caller,
    kick: Arc<Kick>,
    frames: mpsc::Sender<Bytes>,
    asked: Asked,
    sent: Sent,
    /// Its place among the pages connected, given back as it ends.
    _registered: super::Registered,
}

impl Stream {
    async fn run(mut self, last: Option<Sent>) {
        let shared = self.shared.clone();
        let mut changes = shared.engine.versions();
        let mut seqs = shared.engine.seqs();
        let mut closing = shared.closing.subscribe();
        let mut beat = tokio::time::interval(BEAT_EVERY);
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        beat.tick().await;
        let mut seen = Instant::now();
        // Marked as seen before the first message is made: what is published after that is
        // looked at again.
        changes.borrow_and_update();
        seqs.borrow_and_update();
        let first = self.first(last);
        if self.sent.seq < shared.engine.seq() {
            seqs.mark_changed();
        }
        if !self.put(first).await {
            return;
        }
        loop {
            let out = tokio::select! {
                _ = self.kick.notify.notified() => {
                    let code = self.kick.code.load(Ordering::Acquire);
                    let reason = if code == close::SIGNED_OUT { "Signed out." } else { "Disconnected at the computer." };
                    self.last_word(code, reason);
                    break;
                }
                _ = closing.changed() => {
                    self.last_word(close::SWITCHED_OFF, "Remote Control was switched off.");
                    break;
                }
                _ = self.frames.closed() => break,
                changed = changes.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    if !shared.remembered(&self.caller.device) {
                        self.last_word(close::SIGNED_OUT, "Signed out.");
                        break;
                    }
                    self.changes()
                }
                changed = seqs.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    // Events are checked as changes are: a device forgotten is sent none.
                    if !self.asked.events.is_empty() && !shared.remembered(&self.caller.device) {
                        self.last_word(close::SIGNED_OUT, "Signed out.");
                        break;
                    }
                    self.events()
                }
                _ = beat.tick() => {
                    // A reader that sends nothing is in use while it reads: noted as seen, at
                    // most once a minute, so it isn't forgotten as unused.
                    if seen.elapsed() >= SEEN_EVERY {
                        seen = Instant::now();
                        shared.seen(&self.caller.device, self.caller.ip);
                    }
                    vec![Bytes::from_static(b": beat\n\n")]
                }
            };
            for frame in out {
                if !self.put(frame).await {
                    return;
                }
            }
        }
    }

    /// Puts a message in for the reader; `false` when it has gone, or is too slow to take it.
    async fn put(&self, frame: Bytes) -> bool {
        self.frames.send_timeout(frame, WRITE_WITHIN).await.is_ok()
    }

    /// Says why the stream ends, if there is room for it, as a page's close code and reason do.
    fn last_word(&self, code: u16, reason: &str) {
        let data = serde_json::json!({"type": "closed", "code": code, "reason": reason}).to_string();
        let _ = self.frames.try_send(frame("closed", &self.sent.id(), &data));
    }

    /// The first message: what the reader missed since the id it had, when its epoch is this
    /// one and every event since is still kept, else a snapshot.
    fn first(&mut self, last: Option<Sent>) -> Bytes {
        let shared = self.shared.clone();
        let room = shared.room_name();
        let seq = shared.engine.seq();
        let hub = shared.engine.hub();
        let resumed = last.and_then(|last| {
            let parts = hub.since(&last.epoch, last.version)?;
            shared.engine.events_since(last.seq)?;
            Some((parts, last.seq))
        });
        self.sent.epoch = hub.epoch().to_owned();
        self.sent.version = hub.version();
        match resumed {
            Some((parts, had)) => {
                self.sent.seq = had;
                let parts = only_wanted(parts, self.asked.parts.as_deref(), self.caller.role);
                frame("change", &self.sent.id(), &change_message(hub.version(), &parts))
            }
            None => {
                self.sent.seq = seq;
                frame(
                    "snapshot",
                    &self.sent.id(),
                    &snapshot_message(&hub, &self.caller, &room, self.asked.parts.as_deref(), seq),
                )
            }
        }
    }

    /// The parts asked for that changed since it was last sent them, or a snapshot when the
    /// epoch changed.
    fn changes(&mut self) -> Vec<Bytes> {
        let shared = self.shared.clone();
        let room = shared.room_name();
        let seq = shared.engine.seq();
        let hub = shared.engine.hub();
        match hub.since(&self.sent.epoch, self.sent.version) {
            Some(parts) => {
                self.sent.version = hub.version();
                let parts = only_wanted(parts, self.asked.parts.as_deref(), self.caller.role);
                if parts.is_empty() {
                    return Vec::new();
                }
                vec![frame("change", &self.sent.id(), &change_message(hub.version(), &parts))]
            }
            None => {
                self.sent = Sent { epoch: hub.epoch().to_owned(), version: hub.version(), seq };
                let snapshot = snapshot_message(&hub, &self.caller, &room, self.asked.parts.as_deref(), seq);
                vec![frame("snapshot", &self.sent.id(), &snapshot)]
            }
        }
    }

    /// The events asked for since the last it was sent; a snapshot when more came than are
    /// kept since then.
    fn events(&mut self) -> Vec<Bytes> {
        let shared = self.shared.clone();
        // Events it hasn't asked for move it on all the same.
        if self.asked.events.is_empty() {
            self.sent.seq = shared.engine.seq();
            return Vec::new();
        }
        match shared.engine.events_since(self.sent.seq) {
            Some(events) => events
                .into_iter()
                .filter_map(|event| {
                    self.sent.seq = event.seq;
                    // Only the events its role is sent (`policy::event_open`).
                    (self.asked.events.matches(&event.name) && policy::event_open(self.caller.role, &event.name))
                        .then(|| frame("event", &self.sent.id(), &event.json))
                })
                .collect(),
            None => {
                let room = shared.room_name();
                let seq = shared.engine.seq();
                let hub = shared.engine.hub();
                self.sent = Sent { epoch: hub.epoch().to_owned(), version: hub.version(), seq };
                let snapshot = snapshot_message(&hub, &self.caller, &room, self.asked.parts.as_deref(), seq);
                vec![frame("snapshot", &self.sent.id(), &snapshot)]
            }
        }
    }
}

/// A stream with no connection, for a test: `frames` is its reader's end.
#[cfg(test)]
pub(super) fn stream_for_test(
    shared: Arc<Shared>,
    caller: Caller,
    kick: Arc<Kick>,
    registered: super::Registered,
    frames: mpsc::Sender<Bytes>,
) -> impl std::future::Future<Output = ()> {
    Stream { shared, caller, kick, frames, asked: Asked::default(), sent: Sent::default(), _registered: registered }
        .run(None)
}

/// One Server-Sent Event: its type, its id and its JSON (one line; a line break in it, which
/// JSON as written here never has, would be a `data:` line each).
fn frame(kind: &str, id: &str, json: &str) -> Bytes {
    let mut out = String::with_capacity(json.len() + kind.len() + id.len() + 24);
    out.push_str("event: ");
    out.push_str(kind);
    out.push_str("\nid: ");
    out.push_str(id);
    out.push('\n');
    for line in json.split('\n') {
        out.push_str("data: ");
        out.push_str(&line.replace('\r', ""));
        out.push('\n');
    }
    out.push('\n');
    Bytes::from(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_names_parts_and_events_with_commas_escaped_or_not() {
        let asked = Asked::read("parts=now,timers&events=slide.*%2Ctimer.%2A&other=1").expect("read");
        assert_eq!(asked.parts.as_deref(), Some(&["now".to_owned(), "timers".to_owned()][..]));
        assert!(asked.events.matches("slide.changed") && asked.events.matches("timer.zero"));
        assert!(!asked.events.matches("media.started"));
        // Nothing named: every part, no event; an empty list: no part.
        let none = Asked::read("").expect("read");
        assert!(none.parts.is_none() && none.events.is_empty());
        assert_eq!(Asked::read("parts=").expect("read").parts, Some(Vec::new()));
        // What can't be read is refused.
        for query in ["events=Slide", "events=a%2", "events=%zz", "parts=%ff", &format!("events={}", "a,".repeat(40))] {
            assert!(Asked::read(query).is_none(), "{query}");
        }
        assert!(Asked::read(&"x".repeat(LONGEST_QUERY + 1)).is_none());
    }

    #[test]
    fn an_event_id_is_read_from_the_right_and_bounded() {
        let sent = Sent::read("ab.cd-9.12.345").expect("read");
        assert_eq!((sent.epoch.as_str(), sent.version, sent.seq), ("ab.cd-9", 12, 345));
        assert_eq!(sent.id(), "ab.cd-9.12.345");
        for id in ["", "12.345", ".12.345", "e.x.1", "e.1.-1", &format!("{}.1.1", "e".repeat(64))] {
            assert!(Sent::read(id).is_none(), "{id}");
        }
    }

    #[test]
    fn an_event_is_one_type_one_id_and_its_data() {
        assert_eq!(&frame("event", "e.1.2", r#"{"a":1}"#)[..], b"event: event\nid: e.1.2\ndata: {\"a\":1}\n\n");
        assert_eq!(&frame("change", "e.1.2", "{\n}")[..], b"event: change\nid: e.1.2\ndata: {\ndata: }\n\n");
    }

    #[test]
    fn a_tag_asked_for_is_matched_weak_or_strong_among_others() {
        let parts = |value: &str| {
            let request = axum::http::Request::builder().header(header::IF_NONE_MATCH, value).body(()).unwrap();
            request.into_parts().0
        };
        assert!(unchanged(&parts("\"e.3\""), "\"e.3\""));
        assert!(unchanged(&parts("\"x.1\", W/\"e.3\""), "\"e.3\""));
        assert!(unchanged(&parts("*"), "\"e.3\""));
        assert!(!unchanged(&parts("\"e.2\""), "\"e.3\""));
    }

    #[test]
    fn a_stream_is_kept_past_the_limit_only_while_its_reader_takes_what_it_is_sent() {
        let streaming = Streaming::new();
        assert_eq!(streaming.left(), None, "no stream on the connection");
        streaming.start();
        let left = streaming.left().expect("kept");
        assert!(left > BEAT_EVERY && left <= BEAT_EVERY + WRITE_WITHIN);
        // Nothing taken for that long: let go.
        streaming.until.store(0, Ordering::Release);
        assert_eq!(streaming.left(), None);
        streaming.taken();
        assert!(streaming.left().is_some());
    }
}
