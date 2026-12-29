//! The Remote Control server: HTTPS and one WebSocket a page, on a thread of its own with a small
//! tokio runtime of its own, running only while Remote Control is switched on. Switching it off
//! ends the runtime: the port is let go and every connection closes.
//!
//! It never touches the windows or the screens. Everything it asks of the app goes through the
//! [`Backend`] (in the app, the event loop's proxy: a command is carried out on the main thread
//! by the same handler `sp` reaches, and its reply comes back), and the state it sends is what
//! the app publishes into the show's state ([`crate::showstate::Engine`]), which outlives it.
//!
//! What every request goes through, in order:
//! 1. Connections: at most [`MOST_CONNECTIONS`], [`MOST_FROM_ONE_ADDRESS`] from one address; the
//!    TLS handshake must finish within [`HANDSHAKE_WITHIN`]; HTTP/1.1 only (no h2), headers within
//!    [`HEADERS_WITHIN`] and [`MOST_HEADER_BYTES`]; a connection lasts [`LONGEST_CONNECTION`] (a
//!    WebSocket, once upgraded, lives on its own; one a page is sending a file on, signed in and
//!    let send it, [`upload::LONGEST_SENDING`]).
//! 2. `Host` must be the address the connection came in on, with the port (or `localhost` on
//!    this computer): a page from another site that got its name pointed here (DNS rebinding)
//!    is refused.
//! 3. A device token (the cookie given at sign-in or on joining the room, or the token a program
//!    was given when it paired, which it sends as that cookie) for everything but the sign-in
//!    page, its script, the style sheet, the pairing itself and the room's join page, its script
//!    and the join. A page's WebSocket runs in its device's role: Control for one signed in with
//!    the password, the role chosen at the computer for a program, Room for the room phone.
//! 4. `Origin` must be this server's on the WebSocket and on every POST: a page elsewhere can't
//!    use a signed-in browser's cookie (cross-site requests; the cookie is SameSite=Strict too).
//!    The pairing alone also takes a POST with no `Origin`, as a program sends it: it carries no
//!    cookie to misuse, only a code, and the guard counts wrong codes as it counts wrong passwords.
//! 5. No file is served by a path from a request: the pages are compiled into the app, and
//!    pictures are found by slide id.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU8, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::{HeaderValue, Method, Response, StatusCode, header, request::Parts};
use axum::response::IntoResponse;
use axum::routing::any;
use hyper::body::Body as _;
use sp_model::Uuid;
use tokio::sync::{Notify, Semaphore, mpsc, oneshot, watch};
use tokio_rustls::rustls;

use super::auth;
use super::hub::{self, Expect, Expectation, Hub};
use super::policy::{self, Role};
use super::state::SLOW_PARTS;
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::{Language, t, tf};

/// Connections at once, from everywhere.
pub const MOST_CONNECTIONS: usize = 64;
/// Connections at once from one address.
pub const MOST_FROM_ONE_ADDRESS: usize = 16;
/// Pages connected at once (WebSockets), and from one device.
pub const MOST_PAGES: usize = 16;
pub const MOST_PAGES_A_DEVICE: usize = 4;
pub const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);
pub const HEADERS_WITHIN: Duration = Duration::from_secs(10);
pub const MOST_HEADER_BYTES: usize = 16 * 1024;
pub const LONGEST_CONNECTION: Duration = Duration::from_secs(120);
/// The longest sign-in request.
pub const MOST_LOGIN_BYTES: usize = 4 * 1024;
/// The longest message a page may send (as the control socket's request).
pub const MOST_MESSAGE_BYTES: usize = 64 * 1024;
/// A page is sent a heartbeat this often, and let go when nothing has come from it for
/// [`SILENT_FOR`].
pub const BEAT_EVERY: Duration = Duration::from_secs(15);
pub const SILENT_FOR: Duration = Duration::from_secs(45);
/// A page must say hello within this.
pub const HELLO_WITHIN: Duration = Duration::from_secs(10);
/// A message to a page must be written within this, or the page is let go (it reconnects and
/// catches up).
pub const WRITE_WITHIN: Duration = Duration::from_secs(10);
/// A page that is disconnected is given this long to hear why.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);
/// A page disconnected at the computer that didn't say it heard so is remembered this long, and at
/// most this many are ([`Shared::disconnected`]).
const DISCONNECTED_FOR: Duration = Duration::from_secs(60 * 60);
const MOST_DISCONNECTED: usize = 32;
/// A page that has never answered a ping is given this long to ([`Seen`]).
const SEEN_WITHIN: Duration = Duration::from_secs(10);
/// Commands from one page waiting for the app at once; and how many a second it may send,
/// with a burst of twice that.
pub const MOST_WAITING_COMMANDS: usize = 4;
pub const COMMANDS_A_SECOND: f64 = 20.0;
/// Commands from every page together, a second (twice that at once): the app's main thread
/// carries each out, so all the pages at once can't keep it busy.
pub const ALL_COMMANDS_A_SECOND: f64 = 40.0;
/// Pages one device may connect, a minute (ten at once): a page reconnecting over and over
/// can't keep the app publishing fresh snapshots.
pub const CONNECTS_A_MINUTE: f64 = 12.0;
/// How long a command may take before the page is told the app didn't answer (as `sp`).
pub const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// A command that says when it was pressed (`sent`, on this computer's clock) is refused when it
/// comes later than this. A phone whose Wi-Fi went silent keeps what is pressed meanwhile and
/// delivers it all when the Wi-Fi is back, up to a minute later: carried out then, it would move
/// what the audience sees when nobody expects it, or put words up again after a Clear.
pub const LATE_AFTER: Duration = Duration::from_secs(3);
/// The live preview is sent at most this often.
pub const PREVIEW_EVERY: Duration = Duration::from_millis(100);
/// How long after a read of the live preview that gave nothing it is tried again, and the
/// longest that wait grows to, doubling with each read after it that gives nothing either.
const PREVIEW_AGAIN_AFTER: Duration = Duration::from_millis(250);
const PREVIEW_AGAIN_MOST: Duration = Duration::from_secs(2);
/// How long the live preview's next picture waits for the page to say that the last has come. A
/// page that never says so still sees the picture move.
const PICTURE_WAITS: Duration = Duration::from_secs(5);
/// How long a page waits for a slide's picture: for the one before it, for its turn with the window's other
/// pictures, and for the graphics to finish it, each. Graphics that work in software take seconds for each
/// picture. Past that the page asks again (`remote.js`).
pub const PICTURE_WITHIN: Duration = Duration::from_secs(30);
/// Slide pictures being drawn for pages at once, and the bytes of them kept.
pub const MOST_DRAWING: usize = 2;
pub const THUMB_CACHE_BYTES: usize = 24 * 1024 * 1024;
/// Slide pictures kept at once, whatever their size.
pub const MOST_THUMBS_KEPT: usize = 4096;

/// The cookie a remembered device carries. `__Host-` makes browsers insist on Secure, path /
/// and no domain.
pub const COOKIE: &str = "__Host-sp_device";

/// A page sending commands is noted as seen at most this often (its device's `last_seen`, which
/// tells when a room phone is unused).
const SEEN_EVERY: Duration = Duration::from_secs(60);

/// How long the app has to say whether anything is on the audience screens, as a phone joins
/// the room; with no answer, it isn't let in.
const SCREENS_ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// WebSocket close codes the page reads.
pub mod close {
    /// Signed out: the device was forgotten, or the password changed. Sign in again.
    pub const SIGNED_OUT: u16 = 4401;
    /// Disconnected at the computer, in Settings › Remote Control. Don't reconnect by itself.
    pub const DISCONNECTED: u16 = 4000;
    /// Remote Control was switched off.
    pub const SWITCHED_OFF: u16 = 1001;
    /// Too slow to take what it was sent, silent too long, or no hello: reconnect and catch up.
    pub const TOO_SLOW: u16 = 4008;
    /// Too many pages connected.
    pub const FULL: u16 = 1013;
    /// The same page of the same device connected again ([`Shared::is_called`]): this is its old
    /// connection, over. Nothing to reconnect.
    pub const REPLACED: u16 = 4009;
    /// Another phone joined the room (scanned its code), and this room phone is forgotten: the
    /// last to scan runs the room. Scan the room's code again to take it back.
    pub const TAKEN_OVER: u16 = 4409;
    /// The room was let go at the computer (`sp remote room release`), and this room phone is
    /// forgotten: its code is on the room's screen again.
    pub const RELEASED: u16 = 4410;
    /// On `/api/room`: the token isn't a main desk's (a phone's, a page's or a paired
    /// program's). Attach again.
    pub const NOT_MAIN: u16 = 4403;
    /// On `/api/room`: a message over its limit, or one the box can't read. A fault of the main's:
    /// it waits a while before it tries again (`room::link`).
    pub const TOO_MUCH: u16 = 4413;
    /// On `/api/room`: the main's protocol version isn't this box's. Update one of them.
    pub const PROTOCOL: u16 = 4426;
    /// On `/api/room`, from the box: the room's admin disconnected this box from its main
    /// computer (`sp room main disconnect`). The main stays paired; it tries again now and then,
    /// and is let in once an admin turns following back on (refused meanwhile with `423`).
    pub const MAIN_OFF: u16 = 4423;
    /// On `/api/room`, from the main: it let go of the room (`sp room release`). The box keeps
    /// its picture, and a room phone may take over, as when the main has gone.
    pub const LET_GO: u16 = 4411;
}

/// Whether the room phone holds the room now (the same rule as `Remote::room_hold`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomHolding {
    /// It does: a page of it is connected, or it was here less than
    /// [`super::ROOM_HELD_FOR`] ago.
    Held,
    /// A room phone is remembered, but it has been gone that long or more (or hasn't been heard
    /// from since this copy started): on a box, the next phone may take the room over whatever
    /// is showing.
    Lapsed,
    /// No room phone is remembered.
    Nobody,
}

const LOGIN_HTML: &str = include_str!("page/login.html");
const LOGIN_JS: &str = include_str!("page/login.js");
const INDEX_HTML: &str = include_str!("page/index.html");
const APP_JS: &str = include_str!("page/app.js");
const STYLE_CSS: &str = include_str!("page/style.css");

/// How a built-in file is served.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Who {
    /// Anyone who can reach the server (the sign-in page, its script, the style sheet).
    Anyone,
    /// A signed-in device; a signed-out one is sent to the sign-in (the page itself) or refused.
    SignedIn,
}

/// The files the page is made of: content type (from the extension), body and who may have
/// it. A fixed table of exact names: nothing is ever looked up by a path from a request.
fn page_file(path: &str) -> Option<(&'static str, &'static [u8], Who)> {
    let kind = |name: &str| match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    let signed_in = |name: &str, body: &'static [u8]| Some((kind(name), body, Who::SignedIn));
    let anyone = |name: &str, body: &'static [u8]| Some((kind(name), body, Who::Anyone));
    match path {
        "/" => signed_in("index.html", INDEX_HTML.as_bytes()),
        "/app.js" => signed_in("app.js", APP_JS.as_bytes()),
        "/login" => anyone("login.html", LOGIN_HTML.as_bytes()),
        "/login.js" => anyone("login.js", LOGIN_JS.as_bytes()),
        "/style.css" => anyone("style.css", STYLE_CSS.as_bytes()),
        // The slide face, SoftPresenter Sans, and its licence (SIL OFL 1.1), which goes with it.
        "/fonts/SoftPresenterSans-Regular.woff2" => {
            signed_in("x.woff2", include_bytes!("page/fonts/SoftPresenterSans-Regular.woff2"))
        }
        "/fonts/SoftPresenterSans-Bold.woff2" => {
            signed_in("x.woff2", include_bytes!("page/fonts/SoftPresenterSans-Bold.woff2"))
        }
        "/fonts/SoftPresenterSans-Italic.woff2" => {
            signed_in("x.woff2", include_bytes!("page/fonts/SoftPresenterSans-Italic.woff2"))
        }
        "/fonts/SoftPresenterSans-BoldItalic.woff2" => {
            signed_in("x.woff2", include_bytes!("page/fonts/SoftPresenterSans-BoldItalic.woff2"))
        }
        "/fonts/OFL.txt" => signed_in("OFL.txt", include_bytes!("page/fonts/OFL.txt")),
        // The interface's two faces, as the window has them (docs/licences/interface-fonts.md):
        // the web files of the same releases, with their licences from beside the window's own.
        // Open to anyone, like the style sheet, so the sign-in page is set in them too.
        "/fonts/InterVariable.woff2" => anyone("x.woff2", include_bytes!("page/fonts/InterVariable.woff2")),
        "/fonts/JetBrainsMono-Regular.woff2" => {
            anyone("x.woff2", include_bytes!("page/fonts/JetBrainsMono-Regular.woff2"))
        }
        "/fonts/JetBrainsMono-Medium.woff2" => {
            anyone("x.woff2", include_bytes!("page/fonts/JetBrainsMono-Medium.woff2"))
        }
        "/fonts/JetBrainsMono-Bold.woff2" => anyone("x.woff2", include_bytes!("page/fonts/JetBrainsMono-Bold.woff2")),
        "/fonts/JetBrainsMono-ExtraBold.woff2" => {
            anyone("x.woff2", include_bytes!("page/fonts/JetBrainsMono-ExtraBold.woff2"))
        }
        "/fonts/Inter-LICENSE.txt" => anyone("x.txt", include_bytes!("../../fonts/Inter-LICENSE.txt")),
        "/fonts/JetBrainsMono-OFL.txt" => anyone("x.txt", include_bytes!("../../fonts/JetBrainsMono-OFL.txt")),
        _ => None,
    }
}

/// The line of the page's script after which the app writes the language its words are in
/// (`window.SP_LANGUAGE`), so the page's own words match before the first snapshot comes.
const REMOTE_MARK: &str = "window.SP_REMOTE = true;";

/// A built-in file as it is sent: its bytes, and its tag.
type Sent = (Bytes, String);

/// A built-in file as it is sent, in the app's language: the page and the sign-in page say it
/// in `<html lang>`, and their scripts set `window.SP_LANGUAGE` (after `window.SP_REMOTE` in the
/// page's, after `"use strict";` in the sign-in page's). Any other file is sent as it is. Made
/// once per file and language, with its tag.
fn in_language(path: &str, body: &'static [u8], language: Language) -> Sent {
    let text = match path {
        "/" | "/login" | "/app.js" | "/login.js" => String::from_utf8_lossy(body),
        _ => return (Bytes::from_static(body), file_tag(body)),
    };
    static MADE: OnceLock<Mutex<HashMap<(String, Language), Sent>>> = OnceLock::new();
    let key = (path.to_owned(), language);
    if let Some(kept) = MADE.get_or_init(Default::default).lock().ok().and_then(|made| made.get(&key).cloned()) {
        return kept;
    }
    let code = language.code();
    let sent = if path.ends_with(".js") {
        let line = format!("window.SP_LANGUAGE = \"{code}\";");
        let after = [REMOTE_MARK, "\"use strict\";", "'use strict';"]
            .into_iter()
            .find_map(|mark| text.find(mark).map(|at| at + mark.len()));
        match after {
            Some(at) => format!("{}\n{line}{}", &text[..at], &text[at..]),
            None => format!("{line}\n{text}"),
        }
    } else {
        text.replacen("<html lang=\"en\"", &format!("<html lang=\"{code}\""), 1)
    };
    let bytes = Bytes::from(sent);
    let sent = (bytes.clone(), file_tag(&bytes));
    if let Ok(mut made) = MADE.get_or_init(Default::default).lock() {
        made.insert(key, sent.clone());
    }
    sent
}

/// Whether the browser says it can unpack gzip (`Accept-Encoding`); not when it says so with `q=0`.
fn takes_gzip(parts: &Parts) -> bool {
    let said = parts.headers.get_all(header::ACCEPT_ENCODING).iter().filter_map(|value| value.to_str().ok());
    said.flat_map(|value| value.split(',')).any(|one| {
        let mut words = one.split(';').map(str::trim);
        words.next().is_some_and(|name| name.eq_ignore_ascii_case("gzip"))
            && !words.any(|word| {
                word.split_once('=').is_some_and(|(name, much)| {
                    name.trim().eq_ignore_ascii_case("q") && much.trim().parse::<f32>().is_ok_and(|much| much <= 0.0)
                })
            })
    })
}

/// A built-in file packed with gzip, made once per file and language (`tag` stands for both): the
/// page's script and style sheet are 1.9 MB, and about 0.5 MB packed. Only for the files built into
/// the app, which are the same for everyone; an answer that carries anything of this church's or
/// this device's is never packed. `None` if it can't be made, and the file goes as it is.
async fn packed(tag: &str, body: &Bytes) -> Option<Bytes> {
    static MADE: OnceLock<Mutex<HashMap<String, Bytes>>> = OnceLock::new();
    let made = MADE.get_or_init(Default::default);
    if let Some(kept) = made.lock().ok().and_then(|made| made.get(tag).cloned()) {
        return Some(kept);
    }
    let body = body.clone();
    let pack = move || {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gzip, &body).and_then(|()| gzip.finish()).ok()
    };
    let bytes = Bytes::from(tokio::task::spawn_blocking(pack).await.ok().flatten()?);
    if let Ok(mut made) = made.lock() {
        made.insert(tag.to_owned(), bytes.clone());
    }
    Some(bytes)
}

/// A tag for a file built into the app: the same bytes give the same tag, so a browser that has
/// the file asks once whether it changed and is told it didn't (a font is fetched once, not on
/// every load), and a new build with new bytes is fetched afresh.
fn file_tag(body: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    body.hash(&mut hasher);
    format!("\"{:016x}\"", hasher.finish())
}

/// A picture read back from the GPU: tightly packed RGBA rows.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A slide drawn for a page: how to read it back, which blocks and so is done on a thread of
/// the server's own.
pub struct Drawn {
    pub read: Box<dyn FnOnce() -> Option<Rgba> + Send>,
}

/// What the app says to a request for a slide's picture.
pub enum Thumbed {
    /// Drawn: the look asked for is the current one.
    Drawn(Drawn),
    /// The slide looks different now: its current look, for the address to go to instead. Nothing
    /// was drawn.
    Moved(String),
    /// There is no such slide.
    Missing,
    /// Too many wait already: to be asked for again.
    Busy,
}

/// Reads the newest live preview back (blocks; done on a thread of the server's own).
pub type PreviewRead = Arc<dyn Fn() -> Option<Rgba> + Send + Sync>;

/// Who sent a command: for the log, and for what the role allows.
#[derive(Clone, Debug)]
pub struct Caller {
    pub client: u64,
    pub device: String,
    pub name: String,
    pub ip: IpAddr,
    pub role: Role,
    /// Signed in with the password, or paired (`policy::admin_refusal`).
    pub via: policy::Via,
    /// The version of the state its page had when it sent this command, as far as is known.
    pub seen: Option<u64>,
}

/// What the server asks of the app. Each answer comes back on its channel; none blocks.
pub trait Backend: Send + Sync + 'static {
    /// Carries a command out as `sp`'s are, and replies; with `dry_run`, says what would happen
    /// and carries nothing out (`control::dry`).
    fn command(
        &self,
        caller: Caller,
        args: Vec<String>,
        expect: Option<Expect>,
        if_rev: Option<serde_json::Value>,
        ask: Option<String>,
        dry_run: bool,
    ) -> oneshot::Receiver<Reply>;
    /// Draws a slide (by id, in a theme version or the usual look) as the window's thumbnails
    /// are drawn, but only when `look` is the look it has now: the app compares first, so an
    /// address with a made-up look draws nothing.
    fn thumb(&self, slide: Uuid, version: Option<Uuid>, look: String) -> oneshot::Receiver<Thumbed>;
    /// Publishes the state now (a page has just connected); answers once it has.
    fn refresh(&self) -> oneshot::Receiver<()>;
    /// A page connected or went: Settings and the status line show how many.
    fn pages_changed(&self);
    /// Whether anything is on the audience screens now (a slide, media, props, a message or an
    /// announcement), as the app's own layer keys show it: a phone may join the room only while
    /// nothing is.
    fn screens_in_use(&self) -> oneshot::Receiver<bool>;
    /// A line for the app's log.
    fn log(&self, line: &str);
    /// The main desk sent something on `/api/room`, or its link opened or closed: what it holds
    /// is in [`Shared::follow`], for the main thread to hand to the screens.
    fn room_changed(&self) {}
    /// A picture or video a page sent, in the Media folder now (`upload`): added to the media
    /// bin as a file dropped on the window is, and the reply the page is given. `placed` says the
    /// file was put there for it (not one there already with the same contents), so the app
    /// takes it away again when it can't be added.
    fn media_uploaded(&self, caller: Caller, file: std::path::PathBuf, placed: bool) -> oneshot::Receiver<Reply>;
}

/// One page connected, as Settings lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub id: u64,
    pub device: String,
    pub name: String,
    pub ip: IpAddr,
    pub since: SystemTime,
}

/// Asks a page's connection to close, with a code from [`close`].
#[derive(Default)]
struct Kick {
    notify: Notify,
    code: AtomicU16,
}

impl Kick {
    fn kick(&self, code: u16) {
        self.code.store(code, Ordering::Release);
        self.notify.notify_one();
    }
}

struct Connected {
    page: Page,
    /// What the page calls itself in its hello: the same when it connects again by itself, another
    /// once it is loaded again or its Connect Again is pressed.
    called: Option<String>,
    kick: Arc<Kick>,
}

impl Connected {
    fn active(&self) -> bool {
        self.kick.code.load(Ordering::Acquire) == 0
    }
}

/// A connected page's device, and what the page calls itself if it said.
fn called(pages: &[Connected], id: u64) -> Option<(String, String)> {
    let connected = pages.iter().find(|c| c.page.id == id)?;
    Some((connected.page.device.clone(), connected.called.clone()?))
}

/// A slide picture kept, by slide and version: its look and its JPEG.
struct Kept {
    look: String,
    jpeg: Bytes,
    used: u64,
}

#[derive(Default)]
struct ThumbCache {
    kept: HashMap<(Uuid, Option<Uuid>), Kept>,
    bytes: usize,
    tick: u64,
}

impl ThumbCache {
    fn get(&mut self, key: &(Uuid, Option<Uuid>), look: &str) -> Option<Bytes> {
        self.tick += 1;
        let tick = self.tick;
        let kept = self.kept.get_mut(key).filter(|kept| kept.look == look)?;
        kept.used = tick;
        Some(kept.jpeg.clone())
    }

    fn put(&mut self, key: (Uuid, Option<Uuid>), look: String, jpeg: Bytes) {
        self.tick += 1;
        if let Some(old) = self.kept.remove(&key) {
            self.bytes -= old.jpeg.len();
        }
        self.bytes += jpeg.len();
        self.kept.insert(key, Kept { look, jpeg, used: self.tick });
        while self.bytes > THUMB_CACHE_BYTES || self.kept.len() > MOST_THUMBS_KEPT {
            let Some(oldest) = self.kept.iter().min_by_key(|(_, kept)| kept.used).map(|(key, _)| *key) else { break };
            if let Some(gone) = self.kept.remove(&oldest) {
                self.bytes -= gone.jpeg.len();
            }
        }
    }
}

/// What the server and the app share while Remote Control is on.
pub struct Shared {
    pub store: Arc<Mutex<auth::Store>>,
    /// The show's state, as the app publishes it: the same engine for the whole run, whatever
    /// switches the server on and off.
    pub engine: Arc<crate::showstate::Engine>,
    pages: Mutex<Vec<Connected>>,
    /// Pages disconnected at the computer that may not have heard it (their network was silent), by
    /// device and what the page calls itself: each is told when it connects again by itself. Locked
    /// after `pages`.
    disconnected: Mutex<VecDeque<(String, String, Instant)>>,
    page_count: AtomicUsize,
    next_page: AtomicU64,
    guard: Mutex<auth::Guard>,
    /// Counts wrong room codes: past a few, a new code is drawn and joins are refused a while.
    room_guard: Mutex<auth::RoomGuard>,
    /// The room phone (by its id) and when it was last here: it joined, or a request of its
    /// came. Not kept across a start: a box started anew holds for nobody until its phone is back.
    room_last: Mutex<Option<(String, Instant)>>,
    /// Whether a phone that joins holds the room, so that no code is drawn after its join: so
    /// it is on a box that runs its screens only.
    room_held_by_its_phone: std::sync::atomic::AtomicBool,
    hashing: Semaphore,
    drawing: Semaphore,
    thumbs: Mutex<ThumbCache>,
    preview_watchers: AtomicUsize,
    preview_wanted: Notify,
    preview_frame: watch::Sender<Option<Bytes>>,
    preview_drawn: watch::Sender<u64>,
    preview_read: Mutex<Option<PreviewRead>>,
    backend: Box<dyn Backend>,
    connections: Mutex<HashMap<IpAddr, usize>>,
    connection_count: AtomicUsize,
    closing: watch::Sender<bool>,
    /// Commands from every page together.
    commands: Mutex<Bucket>,
    /// Connects by each device.
    connects: Mutex<HashMap<String, Bucket>>,
    /// Requests to `/api/v1/` by each device.
    reads: Mutex<HashMap<String, Bucket>>,
    /// When the app last published for a request to `/api/v1/` (`api::fresh`); held while it is
    /// asked to, so that another request waits for that publish too.
    refreshed: tokio::sync::Mutex<Option<Instant>>,
    /// The theme versions there are: a picture asked for in any other is drawn in the usual
    /// look, so made-up version ids can't make the app draw again and again.
    versions: Mutex<std::collections::HashSet<Uuid>>,
    /// The computer's own name on the network (`church-mac.local`), answered as a Host as its
    /// address is.
    local_name: Mutex<Option<String>>,
    /// The language the app's words are in now (its place in [`Language::ALL`]), set by the
    /// app: what the server says to pages (sign-in answers, refusals, errors) is said in it,
    /// and the page files say it.
    language: AtomicU8,
    /// The pairing opened at the computer, if one is: a program that sends its code is
    /// remembered in the role chosen then.
    pairing: Mutex<Option<auth::Pairing>>,
    /// The room's code drawn at the computer, if one is: a phone that opens its address while
    /// nothing is on the audience screens is remembered as the room phone.
    room: Mutex<Option<auth::RoomCode>>,
    /// The certificates the server presents (set as it starts): the one made here, and the
    /// public one for this computer's public name while one is held (`name`), whose name is
    /// answered as a Host too.
    certs: OnceLock<Arc<super::name::Certs>>,
    /// The room's name as it is set (`room_name`), set by the app: the join page and the room
    /// phone's page show it as the TV does ([`crate::room_screen::name_shown`]).
    room_name: Mutex<String>,
    /// What the attached main desk has sent on `/api/room`, kept across its reconnects
    /// (`room::follow`).
    pub follow: Mutex<crate::room::follow::Follower>,
    /// The main desk's link open now, if one is: at most one.
    main_link: Mutex<Option<room::MainLink>>,
    /// This box's id, as a main desk is told it: made from its key's fingerprint, so it stays
    /// the same while the key does (set as the server starts).
    box_id: OnceLock<Uuid>,
    /// The pictures and videos pages are sending, and where they go (`upload`).
    uploads: Mutex<upload::Uploads>,
}

impl Shared {
    pub fn new(
        store: Arc<Mutex<auth::Store>>,
        backend: Box<dyn Backend>,
        engine: Arc<crate::showstate::Engine>,
    ) -> Arc<Shared> {
        Arc::new(Shared {
            store,
            engine,
            pages: Mutex::new(Vec::new()),
            disconnected: Mutex::new(VecDeque::new()),
            page_count: AtomicUsize::new(0),
            next_page: AtomicU64::new(1),
            guard: Mutex::new(auth::Guard::default()),
            room_guard: Mutex::new(auth::RoomGuard::default()),
            room_last: Mutex::new(None),
            room_held_by_its_phone: std::sync::atomic::AtomicBool::new(crate::screens_only::on()),
            hashing: Semaphore::new(1),
            drawing: Semaphore::new(MOST_DRAWING),
            thumbs: Mutex::new(ThumbCache::default()),
            preview_watchers: AtomicUsize::new(0),
            preview_wanted: Notify::new(),
            preview_frame: watch::channel(None).0,
            preview_drawn: watch::channel(0).0,
            preview_read: Mutex::new(None),
            backend,
            connections: Mutex::new(HashMap::new()),
            connection_count: AtomicUsize::new(0),
            closing: watch::channel(false).0,
            commands: Mutex::new(Bucket::new(ALL_COMMANDS_A_SECOND, ALL_COMMANDS_A_SECOND * 2.0)),
            connects: Mutex::new(HashMap::new()),
            reads: Mutex::new(HashMap::new()),
            refreshed: tokio::sync::Mutex::new(None),
            versions: Mutex::new(std::collections::HashSet::new()),
            local_name: Mutex::new(None),
            language: AtomicU8::new(0),
            pairing: Mutex::new(None),
            room: Mutex::new(None),
            certs: OnceLock::new(),
            room_name: Mutex::new(String::new()),
            follow: Mutex::new(crate::room::follow::Follower::default()),
            main_link: Mutex::new(None),
            box_id: OnceLock::new(),
            uploads: Mutex::new(upload::Uploads::default()),
        })
    }

    /// The room's name as it is set now (from the app's main thread, on each pass).
    pub fn set_room_name(&self, set: &str) {
        if let Ok(mut name) = self.room_name.lock()
            && *name != set
        {
            set.clone_into(&mut name);
        }
    }

    /// The room's name as the TV shows it: the one set, or until one is, the computer's own.
    pub fn room_name(&self) -> String {
        crate::room_screen::name_shown(&self.room_name.lock().map(|name| name.clone()).unwrap_or_default())
    }

    /// Whose screens these are, as a snapshot tells its reader.
    fn here(&self) -> Here {
        Here { room: self.room_name(), room_box: self.is_room_box() }
    }

    /// The language the app's words are in now (from the app's main thread, which sets it as
    /// it changes).
    pub fn set_language(&self, language: Language) {
        let at = Language::ALL.iter().position(|each| *each == language).unwrap_or(0);
        self.language.store(at as u8, Ordering::Release);
    }

    /// The language the app's words are in, as last set (English until the app sets one).
    pub fn language(&self) -> Language {
        Language::ALL.get(usize::from(self.language.load(Ordering::Acquire))).copied().unwrap_or(Language::English)
    }

    /// Whether this box's main computer is connected and in control now: `true` too when its lock
    /// was poisoned (a phone then only watches; `room::follow::or_refused`).
    pub fn main_connected(&self) -> bool {
        crate::room::follow::or_refused(&self.follow, |follow| follow.connected)
    }

    /// Whether the room is kept for its main computer now ([`crate::room::follow::Follower::holds`]):
    /// `true` too when its lock was poisoned.
    pub fn main_holds(&self, now: Instant) -> bool {
        crate::room::follow::or_refused(&self.follow, |follow| follow.holds(now))
    }

    /// Whether the room's admin disconnected this box from its main computer: `true` too when the
    /// store's lock was poisoned (the main then isn't let in; `room::follow::or_refused`).
    pub fn main_off(&self) -> bool {
        crate::room::follow::or_refused(&self.store, auth::Store::main_off)
    }

    /// Words the server says to a page (a sign-in answer, a refusal, an error), made in the
    /// app's language.
    fn said<R>(&self, words: impl FnOnce() -> R) -> R {
        crate::i18n::with_language(self.language(), words)
    }

    /// Checks against the state published by the app's main thread.
    pub fn check_expect(&self, expect: &Expect) -> Expectation {
        self.engine.check(expect)
    }

    /// How many pages are connected now.
    pub fn page_count(&self) -> usize {
        self.page_count.load(Ordering::Acquire)
    }

    fn update_page_count(&self, pages: &[Connected]) {
        self.page_count.store(pages.iter().filter(|c| c.active()).count(), Ordering::Release);
    }

    /// The pages connected now.
    pub fn pages(&self) -> Vec<Page> {
        self.pages
            .lock()
            .map(|pages| pages.iter().filter(|c| c.active()).map(|c| c.page.clone()).collect())
            .unwrap_or_default()
    }

    /// Closes one page's connection (its device stays remembered).
    pub fn disconnect(&self, id: u64) {
        // A page can be listed twice for a moment, when its old connection's hello is read after its
        // new one's (`is_called` lets go of the old one otherwise): both go, whichever was pressed.
        let mut ids = vec![id];
        if let Ok(pages) = self.pages.lock()
            && let Some((device, called)) = called(&pages, id)
            && let Ok(mut gone) = self.disconnected.lock()
        {
            let same = |c: &&Connected| c.page.device == device && c.called.as_ref() == Some(&called);
            ids.extend(pages.iter().filter(same).map(|c| c.page.id));
            gone.retain(|(d, c, _)| (d, c) != (&device, &called));
            gone.push_back((device, called, Instant::now()));
            if gone.len() > MOST_DISCONNECTED {
                gone.pop_front();
            }
        }
        self.kick_where(|page| ids.contains(&page.id), close::DISCONNECTED);
    }

    /// Notes what a page calls itself. Whether it was disconnected at the computer and may not know:
    /// it is disconnected again then, and told so.
    ///
    /// Otherwise the page's connections from before are let go of, and their places are free at
    /// once: a phone back from its lock has left one that would count for [`SILENT_FOR`] more, and a
    /// few phones back together would find no place. Only connections of the same device, which is
    /// told by its token and never by what the page says, and only of the same name: a page makes up
    /// its own when it is loaded, so another tab of the device has another.
    fn is_called(&self, id: u64, name: &str) -> bool {
        let mut replaced = false;
        let known = self.pages.lock().is_ok_and(|mut pages| {
            let Some(connected) = pages.iter_mut().find(|c| c.page.id == id) else { return false };
            connected.called = Some(name.to_owned());
            let device = connected.page.device.clone();
            let known = self.disconnected.lock().is_ok_and(|mut gone| {
                gone.retain(|(_, _, since)| since.elapsed() < DISCONNECTED_FOR);
                gone.iter().any(|(whose, called, _)| *whose == device && called == name)
            });
            if !known && !name.is_empty() {
                pages.retain(|c| {
                    // One already being closed is told why by that.
                    let old =
                        c.page.id < id && c.active() && c.page.device == device && c.called.as_deref() == Some(name);
                    if old {
                        c.kick.kick(close::REPLACED);
                        replaced = true;
                    }
                    !old
                });
                self.update_page_count(&pages);
            }
            known
        });
        if known {
            self.disconnect(id);
        }
        if replaced {
            self.backend.pages_changed();
        }
        known
    }

    /// A page heard that it was disconnected.
    fn told(&self, id: u64) {
        if let Ok(pages) = self.pages.lock()
            && let Some((device, called)) = called(&pages, id)
            && let Ok(mut gone) = self.disconnected.lock()
        {
            gone.retain(|(d, c, _)| (d, c) != (&device, &called));
        }
    }

    /// Closes the connections of a device that was forgotten.
    pub fn sign_out(&self, device: &str) {
        self.kick_where(|page| page.device == device, close::SIGNED_OUT);
        self.kick_main_link(Some(device), close::SIGNED_OUT);
    }

    /// The room's admin disconnected this box from its main computer, or lets it follow again
    /// (`sp room main disconnect|connect`): kept, and the main's link, if one is open, closed
    /// with [`close::MAIN_OFF`] so the main can say why.
    pub fn set_main_off(&self, off: bool) -> Result<(), String> {
        self.store.lock().map_err(|_| "Busy.".to_owned())?.set_main_off(off)?;
        if off {
            self.kick_main_link(None, close::MAIN_OFF);
        }
        Ok(())
    }

    /// Closes the pages of the room phone let go at the computer (it was forgotten), with
    /// [`close::RELEASED`], so its page can say why.
    pub fn release(&self, device: &str) {
        self.kick_where(|page| page.device == device, close::RELEASED);
    }

    /// Closes every connection, every device having been forgotten, and the pairing open. A
    /// program whose code was right a moment before, still waiting to be kept, is refused then
    /// (the store counts every time all devices are forgotten, and its pairing noted the count
    /// when it opened): a code read out before a new password or Forget All lets no program in
    /// after it.
    pub fn sign_out_all(&self) {
        self.close_pairing();
        self.close_room();
        self.kick_where(|_| true, close::SIGNED_OUT);
        self.kick_main_link(None, close::SIGNED_OUT);
    }

    fn kick_where(&self, which: impl Fn(&Page) -> bool, code: u16) {
        if let Ok(pages) = self.pages.lock() {
            for connected in pages.iter().filter(|c| which(&c.page)) {
                connected.kick.kick(code);
            }
            // Keep the sockets' places in the connection limits until they finish closing.
            self.update_page_count(&pages);
        }
    }

    /// The live preview has a new picture (from the app's main thread).
    pub fn preview_drawn(&self, drawn: u64) {
        if self.preview_watchers.load(Ordering::Acquire) > 0 {
            self.preview_drawn.send_replace(drawn);
        }
    }

    /// How to read the live preview back, once the app has one.
    pub fn set_preview_read(&self, read: Option<PreviewRead>) {
        if let Ok(mut slot) = self.preview_read.lock() {
            *slot = read;
        }
    }

    /// The theme versions there are now (from the app's main thread).
    pub fn set_versions(&self, versions: impl IntoIterator<Item = Uuid>) {
        if let Ok(mut known) = self.versions.lock() {
            *known = versions.into_iter().collect();
        }
    }

    /// The computer's own name on the network, answered as a Host too.
    pub fn set_local_name(&self, name: Option<String>) {
        if let Ok(mut slot) = self.local_name.lock() {
            *slot = name.map(|name| name.to_ascii_lowercase());
        }
    }

    /// The certificates the server presents, once it has started.
    pub fn certs(&self) -> Option<&Arc<super::name::Certs>> {
        self.certs.get()
    }

    /// Wrong passwords and pairing codes in the last hour (the guard counts them together), for
    /// Settings and the status line.
    pub fn wrong_passwords_lately(&self) -> usize {
        self.guard.lock().map_or(0, |guard| guard.wrong_lately(Instant::now()))
    }

    /// Whether a device is still remembered (a page signed in with the password, a program
    /// paired, or the room phone).
    fn remembered(&self, device: &str) -> bool {
        self.store.lock().is_ok_and(|store| store.remembers(device))
    }

    /// Notes that a device was seen now, from `ip`; when devices were last seen is written at
    /// most once a minute, on a thread for such work.
    fn seen(&self, device: &str, ip: IpAddr) {
        let due = self.store.lock().is_ok_and(|mut store| {
            store.seen(device, ip);
            store.seen_due()
        });
        if due {
            let store = self.store.clone();
            tokio::task::spawn_blocking(move || {
                if let Ok(mut store) = store.lock() {
                    store.save_seen();
                }
            });
        }
    }

    /// Draws a new room code, in place of any drawn before (which lets nobody in from now on):
    /// the code, for the address a phone opens.
    pub fn open_room(&self) -> Result<String, String> {
        // The times every device has been forgotten, so far: the store is looked at and let go,
        // then the code set, never both held at once.
        let wiped = self.store.lock().map_err(|_| t("remote.busy", "Busy.").to_owned())?.wiped();
        let room = auth::RoomCode::draw(wiped)?;
        let code = room.code().to_owned();
        *self.room.lock().map_err(|_| t("remote.busy", "Busy.").to_owned())? = Some(room);
        Ok(code)
    }

    /// Whether this is a room box (a copy that runs its screens only): its bare address asks for
    /// the room's code, not the password.
    pub fn is_room_box(&self) -> bool {
        self.room_held_by_its_phone.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The room's code, while one is drawn and not being used this moment.
    pub fn room_code(&self) -> Option<String> {
        let room = self.room.lock().ok()?;
        room.as_ref().filter(|room| !room.spent()).map(|room| room.code().to_owned())
    }

    /// Whether a room code is drawn at all, one a phone is using this moment too.
    pub fn room_drawn(&self) -> bool {
        self.room.lock().is_ok_and(|room| room.is_some())
    }

    /// Closes the room's code, if one is drawn: it lets nobody in any more.
    pub fn close_room(&self) {
        if let Ok(mut room) = self.room.lock() {
            *room = None;
        }
    }

    /// Takes the room's code out, to be given to the server started in this one's place
    /// ([`Shared::keep_room`]) when Remote Control starts again at once (a new certificate).
    /// A code being used this moment, by a join the server switching off may cut short, is
    /// given as a new code: the one in use can't let a second phone in, nor stay spent.
    pub fn take_room(&self) -> Option<auth::RoomCode> {
        let room = self.room.lock().ok()?.take()?;
        if room.spent() { room.redrawn().ok() } else { Some(room) }
    }

    /// Keeps the room's code taken from the server before ([`Shared::take_room`]).
    pub fn keep_room(&self, room: auth::RoomCode) {
        if let Ok(mut kept) = self.room.lock() {
            *kept = Some(room);
        }
    }

    /// The room phone `id` is here now: it joined, a request of its came, or a page of it is
    /// connected.
    pub fn room_present(&self, id: &str, now: Instant) {
        if let Ok(mut last) = self.room_last.lock() {
            *last = Some((id.to_owned(), now));
        }
    }

    /// When the room phone `id` was last here, since this server started.
    pub fn room_last(&self, id: &str) -> Option<Instant> {
        self.room_last.lock().ok()?.as_ref().filter(|(phone, _)| phone == id).map(|(_, at)| *at)
    }

    /// Which room phone was last here and when, taken out to be given to the server started in
    /// this one's place ([`Shared::room_present`]) when Remote Control starts again at once (a
    /// new certificate, port or place to listen): a phone put down locked a few minutes ago still
    /// holds the room then, and its code doesn't come back on the TV over what is showing. A page
    /// of it connected this moment is noted as here now first.
    pub fn take_room_last(&self, now: Instant) -> Option<(String, Instant)> {
        let _ = self.room_phone_hold(now);
        self.room_last.lock().ok()?.take()
    }

    /// The room phone, if one is remembered, and how it holds the room now, if it does: while a
    /// page of it is connected (which notes it as here now) or it was last here less than
    /// [`super::ROOM_HELD_FOR`] ago. The one rule for the hold: `Remote::room_hold`, the join
    /// and [`Shared::room_holding`] all read it here.
    pub fn room_phone_hold(&self, now: Instant) -> Option<(auth::Device, Option<super::RoomHold>)> {
        // The store is looked at and let go, then the pages: never both held at once.
        let phone = self.store.lock().ok()?.room_phone().cloned()?;
        let connected =
            self.pages.lock().is_ok_and(|pages| pages.iter().any(|c| c.active() && c.page.device == phone.id));
        if connected {
            self.room_present(&phone.id, now);
        }
        let hold = super::room_hold(connected, self.room_last(&phone.id), now);
        Some((phone, hold))
    }

    /// Whether the room phone holds the room now, has let it lapse, or none is remembered.
    pub fn room_holding(&self, now: Instant) -> RoomHolding {
        match self.room_phone_hold(now) {
            None => RoomHolding::Nobody,
            Some((_, Some(_))) => RoomHolding::Held,
            Some((_, None)) => RoomHolding::Lapsed,
        }
    }

    /// Whether a phone with the room's code may take the room over whatever is on the screens
    /// now: on a box that runs its screens only, once the room phone before has let its hold
    /// lapse (the owner, 15 December). With no room phone remembered (an admin running the
    /// screens with the password), or on a copy with a window, the screens must be clear.
    pub fn room_free_over_content(&self, now: Instant) -> bool {
        self.is_room_box() && self.room_holding(now) == RoomHolding::Lapsed
    }

    /// How long a room join from `ip` is refused for, after too many wrong room codes.
    fn room_wait(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        self.room_guard.lock().ok().and_then(|guard| guard.wait(ip, now))
    }

    /// A code sent for the room, from `ip`. It is tried with the code held, and the right one
    /// spends it, so two phones sending it at the same moment can't both be right. Anything
    /// else (a wrong code, a spent one, none drawn) is counted against the address by the guard,
    /// as a wrong password is.
    fn try_room(&self, typed: &str, ip: IpAddr, now: Instant) -> Option<auth::RoomPass> {
        let pass = self.room.lock().ok().and_then(|mut room| room.as_mut()?.try_code(typed));
        if pass.is_some() {
            if let Ok(mut guard) = self.room_guard.lock() {
                guard.right();
            }
        } else {
            if let Ok(mut guard) = self.guard.lock() {
                guard.wrong(ip, now);
            }
            // One too many from everywhere: whatever was learnt of the code is worth nothing
            // now. A code a phone is joining with this moment is drawn anew as well; that join
            // goes on, and the new code stays. Neither code nor guess is ever written down.
            let too_many = self.room_guard.lock().is_ok_and(|mut guard| guard.wrong(ip, now));
            if too_many {
                if let Ok(mut room) = self.room.lock()
                    && let Some(fresh) = room.as_ref().map(|open| open.redrawn().ok())
                {
                    *room = fresh;
                }
                self.backend.log("Too many wrong room codes: a new one was drawn, and joining waits.");
            }
            self.backend.log(&format!("A wrong room code from {ip}."));
            // Settings and the status line say when wrong codes keep coming, as wrong passwords.
            self.backend.pages_changed();
        }
        pass
    }

    /// The phone that sent `code` wasn't let in: the code works again, if it is still the
    /// room's code (none was drawn since).
    fn unspend_room(&self, code: &str) {
        if let Ok(mut room) = self.room.lock()
            && let Some(open) = room.as_mut().filter(|open| open.code() == code)
        {
            open.unspend();
        }
    }

    /// A phone joined with `code`: a new code is drawn in its place, if it is still the room's
    /// code (the computer drew none since), so the address it opened works no more. With every
    /// device forgotten meanwhile (`wiped`), or no new code to be had, the room's code closes.
    fn spent_room(&self, code: &str, wiped: bool) {
        // A box that runs its screens only is held by the phone that joined: no code is drawn
        // while it is (the app draws the next one when the hold ends), so nobody takes the
        // room over with a code seen on the TV before.
        let held = self.room_held_by_its_phone.load(std::sync::atomic::Ordering::Relaxed);
        let fresh = if wiped || held {
            None
        } else {
            self.store.lock().ok().map(|store| store.wiped()).and_then(|at| auth::RoomCode::draw(at).ok())
        };
        if let Ok(mut room) = self.room.lock()
            && room.as_ref().is_some_and(|open| open.code() == code)
        {
            *room = fresh;
        }
    }

    /// Opens a pairing for a program (a button panel's module or plugin) to be remembered in
    /// `role`, closing any open before: its code, for the operator to read out, and how long it
    /// works.
    pub fn open_pairing(&self, role: Role) -> Result<(String, Duration), String> {
        let now = Instant::now();
        // The times every device has been forgotten, so far: the store is looked at and let go,
        // then the pairing set, never both held at once.
        let wiped = self.store.lock().map_err(|_| t("remote.busy", "Busy.").to_owned())?.wiped();
        let pairing = auth::Pairing::open(role, wiped, now)?;
        let opened = (pairing.code().to_owned(), pairing.left(now).unwrap_or(auth::PAIRING_LASTS));
        *self.pairing.lock().map_err(|_| t("remote.busy", "Busy.").to_owned())? = Some(pairing);
        Ok(opened)
    }

    /// Closes the pairing open, if one is: its code lets nobody in any more.
    pub fn close_pairing(&self) {
        if let Ok(mut pairing) = self.pairing.lock() {
            *pairing = None;
        }
    }

    /// The role of the pairing open and how long its code still works; `None` when none is
    /// open, or its code has run out or been used.
    pub fn pairing_left(&self) -> Option<(Role, Duration)> {
        let now = Instant::now();
        let pairing = self.pairing.lock().ok()?;
        let open = pairing.as_ref()?;
        Some((open.role(), open.left(now)?))
    }

    /// Whether a pairing was opened and hasn't been closed since (its code may have run out or
    /// been used).
    fn pairing_opened(&self) -> bool {
        self.pairing.lock().is_ok_and(|pairing| pairing.is_some())
    }

    /// A code typed for the pairing open, from `ip`. It is tried with the pairing held, and the
    /// right one spends it, so two at the same moment can't both be right: the second is told
    /// the code has run out. A wrong one is counted against the address by the guard, as a
    /// wrong password is; the one that closes the pairing lets it go, so the next is told none is
    /// open. With none open, `RunOut`.
    pub(super) fn try_pairing(&self, typed: &str, ip: IpAddr, now: Instant) -> auth::PairTry {
        let tried = {
            let Ok(mut pairing) = self.pairing.lock() else { return auth::PairTry::RunOut };
            let Some(open) = pairing.as_mut() else { return auth::PairTry::RunOut };
            let tried = open.try_code(typed, now);
            if tried == (auth::PairTry::Wrong { closed: true }) {
                *pairing = None;
            }
            tried
        };
        if let auth::PairTry::Wrong { closed } = tried {
            if let Ok(mut guard) = self.guard.lock() {
                guard.wrong(ip, now);
            }
            self.backend.log(&format!("A wrong pairing code from {ip}."));
            if closed {
                self.backend.log(&format!("The pairing closed after {} wrong codes.", auth::PAIRING_WRONG_CLOSES));
            }
            // Settings and the status line say when wrong codes keep coming, as wrong passwords.
            self.backend.pages_changed();
        }
        tried
    }

    /// The program that typed `code` couldn't be remembered: the code works again, for the time
    /// its pairing has left, if that pairing is still the one open (none was opened since).
    fn unspend_pairing(&self, code: &str) {
        if let Ok(mut pairing) = self.pairing.lock()
            && let Some(open) = pairing.as_mut().filter(|open| open.code() == code)
        {
            open.unspend();
        }
    }

    /// Every device was forgotten while the program that typed `code` waited to be kept: its
    /// pairing closes, if it is still the one open, so the next is told none is open.
    fn close_pairing_of(&self, code: &str) {
        if let Ok(mut pairing) = self.pairing.lock()
            && pairing.as_ref().is_some_and(|open| open.code() == code)
        {
            *pairing = None;
        }
    }

    /// The pictures of slides kept are let go (the themes changed, say): they are drawn again
    /// when next asked for. Their looks would differ anyway; this only frees the memory sooner.
    pub fn forget_pictures(&self) {
        if let Ok(mut thumbs) = self.thumbs.lock() {
            *thumbs = ThumbCache::default();
        }
    }
}

/// Where Remote Control listens, and with what certificate.
pub struct Config {
    pub bind: IpAddr,
    pub port: u16,
    pub cert: super::cert::Cert,
}

/// The server while it runs. Dropping it (or `stop`) switches it off.
pub struct Running {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    pub shared: Arc<Shared>,
    pub local: SocketAddr,
}

impl Running {
    /// Switches the server off: every connection closes and the port is let go once the
    /// returned thread ends (within about a second).
    pub fn stop(mut self) -> Option<std::thread::JoinHandle<()>> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        self.thread.take()
    }

    /// The scheme of the addresses it serves: it speaks only TLS ([`tls_config`]), so `https`.
    /// The addresses made for others to open (the room's join address) take it from here.
    pub fn scheme(&self) -> &'static str {
        "https"
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

/// Starts listening (at once, so a port in use is said now) and serving on a thread of its own.
pub fn start(config: Config, shared: Arc<Shared>) -> Result<Running, String> {
    // 443 only as a Room box's own choice (`remote::ROOM_PORT`), never typed.
    if (1..1024).contains(&config.port) && config.port != HTTPS_PORT {
        return Err("Choose a port from 1024 up.".to_owned());
    }
    let listener = std::net::TcpListener::bind((config.bind, config.port)).map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => format!("Port {} is in use by another program; choose another.", config.port),
        _ => format!("Could not listen on port {}: {e}", config.port),
    })?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    let certs = Arc::new(super::name::Certs::new(&config.cert)?);
    let tls = tls_config(certs.clone())?;
    let _ = shared.certs.set(certs);
    let _ = shared.box_id.set(room::box_id_of(&config.cert.fingerprint));
    let (stop_tx, stop_rx) = oneshot::channel();
    let serving = shared.clone();
    let thread = std::thread::Builder::new()
        .name("remote".to_owned())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .max_blocking_threads(4)
                .thread_name("remote-work")
                .build()
            {
                Ok(runtime) => runtime,
                Err(e) => {
                    serving.backend.log(&format!("Remote Control could not start: {e}"));
                    return;
                }
            };
            runtime.block_on(serve(listener, tls, serving, stop_rx));
            // What is still reading a picture back or checking a password is given a moment.
            runtime.shutdown_timeout(Duration::from_secs(1));
        })
        .map_err(|e| format!("Could not start Remote Control: {e}"))?;
    Ok(Running { stop: Some(stop_tx), thread: Some(thread), shared, local })
}

/// TLS 1.2 and 1.3 as rustls has them (aws-lc-rs), HTTP/1.1 only, with the certificate chosen by
/// the name asked for (`name::Certs`).
fn tls_config(certs: Arc<super::name::Certs>) -> Result<Arc<rustls::ServerConfig>, String> {
    let mut config =
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_cert_resolver(certs);
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Where a request came in: the address the page reached, and the page's own.
#[derive(Clone, Copy, Debug)]
struct Conn {
    local: SocketAddr,
    peer: SocketAddr,
}

/// When a connection ends: [`LONGEST_CONNECTION`] after it opened, unless a request on it lets it
/// last longer (a file being sent, `upload`). Each request on the connection carries it.
#[derive(Clone)]
struct Longest(Arc<Mutex<tokio::time::Instant>>);

impl Longest {
    fn new() -> Longest {
        Longest(Arc::new(Mutex::new(tokio::time::Instant::now() + LONGEST_CONNECTION)))
    }

    fn until(&self) -> tokio::time::Instant {
        self.0.lock().map_or_else(|_| tokio::time::Instant::now(), |until| *until)
    }

    /// Lets the connection last at least `more` from now.
    fn at_least(&self, more: Duration) {
        if let Ok(mut until) = self.0.lock() {
            *until = (*until).max(tokio::time::Instant::now() + more);
        }
    }
}

/// A place among the connections, given back when the connection ends.
struct Slot {
    shared: Arc<Shared>,
    ip: IpAddr,
}

impl Slot {
    fn take(shared: &Arc<Shared>, ip: IpAddr) -> Option<Slot> {
        let mut connections = shared.connections.lock().ok()?;
        let from_here = connections.get(&ip).copied().unwrap_or(0);
        if shared.connection_count.load(Ordering::Acquire) >= MOST_CONNECTIONS || from_here >= MOST_FROM_ONE_ADDRESS {
            return None;
        }
        connections.insert(ip, from_here + 1);
        shared.connection_count.fetch_add(1, Ordering::AcqRel);
        Some(Slot { shared: shared.clone(), ip })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut connections) = self.shared.connections.lock()
            && let Some(count) = connections.get_mut(&self.ip)
        {
            *count -= 1;
            if *count == 0 {
                connections.remove(&self.ip);
            }
        }
        self.shared.connection_count.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn serve(
    listener: std::net::TcpListener,
    tls: Arc<rustls::ServerConfig>,
    shared: Arc<Shared>,
    mut stop: oneshot::Receiver<()>,
) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => listener,
        Err(e) => {
            shared.backend.log(&format!("Remote Control could not listen: {e}"));
            return;
        }
    };
    let acceptor = tokio_rustls::TlsAcceptor::from(tls);
    let router = router(shared.clone());
    let feed = tokio::spawn(preview_feed(shared.clone()));
    loop {
        let accepted = tokio::select! {
            _ = &mut stop => break,
            accepted = listener.accept() => accepted,
        };
        let Ok((tcp, peer)) = accepted else {
            // Out of file handles, say: a moment's rest rather than a busy loop.
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        // Only the local network: a computer reached from the internet (a forwarded port, a
        // public address) answers nobody out there.
        if !local_network(peer.ip()) {
            continue;
        }
        let Some(slot) = Slot::take(&shared, peer.ip()) else { continue };
        let Ok(local) = tcp.local_addr() else { continue };
        let _ = tcp.set_nodelay(true);
        let (acceptor, router) = (acceptor.clone(), router.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let Ok(Ok(stream)) = tokio::time::timeout(HANDSHAKE_WITHIN, acceptor.accept(tcp)).await else { return };
            let conn = Conn { local, peer };
            let streaming = Arc::new(api::Streaming::new());
            let held = streaming.clone();
            let longest = Longest::new();
            let lets_last = longest.clone();
            let service = hyper::service::service_fn(move |mut request: Request<hyper::body::Incoming>| {
                request.extensions_mut().insert(conn);
                request.extensions_mut().insert(held.clone());
                request.extensions_mut().insert(lets_last.clone());
                tower::ServiceExt::oneshot(router.clone(), request)
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(HEADERS_WITHIN)
                .max_buf_size(MOST_HEADER_BYTES.max(8192))
                .max_headers(64)
                .keep_alive(true);
            let serving = http.serve_connection(hyper_util::rt::TokioIo::new(stream), service).with_upgrades();
            let mut serving = std::pin::pin!(serving);
            // Ends at its time, looked at again when that comes: a request may have moved it on
            // (a file being sent), and an event stream outlives it for as long as its reader
            // keeps taking what it is sent; one that stops is let go, its connection with it.
            loop {
                match tokio::time::timeout_at(longest.until(), serving.as_mut()).await {
                    Ok(_) => break,
                    Err(_) if longest.until() > tokio::time::Instant::now() => {}
                    Err(_) => {
                        let Some(left) = streaming.left() else { break };
                        if tokio::time::timeout(left, serving.as_mut()).await.is_ok() {
                            break;
                        }
                    }
                }
            }
        });
    }
    // Every page is told Remote Control is switching off, and given a moment to hear it.
    shared.closing.send_replace(true);
    drop(listener);
    feed.abort();
    tokio::time::sleep(Duration::from_millis(300)).await;
}

fn router(shared: Arc<Shared>) -> Router {
    Router::new()
        .route("/", any(page_at))
        .route("/login", any(page_at))
        .route("/join", any(join_typed))
        .route("/login.js", any(page_at))
        .route("/style.css", any(page_at))
        .route("/app.js", any(page_at))
        .route("/fonts/{file}", any(page_at))
        .route("/favicon.ico", any(favicon))
        .route("/next/", any(moved))
        .route("/next/{file}", any(moved))
        .route("/next/fonts/{file}", any(moved))
        .route("/api/login", any(login))
        .route("/api/logout", any(logout))
        .route("/api/pair", any(pair))
        .route("/join/{code}", any(join_page))
        .route("/join.js", any(join_script))
        .route("/join.css", any(join_style))
        .route("/api/join", any(join))
        .route("/api/ws", any(socket))
        .route("/api/room", any(room::link))
        .route("/api/v1/state", any(api::state))
        .route("/api/v1/state/{part}", any(api::state_part))
        .route("/api/v1/now", any(api::now))
        .route("/api/v1/events", any(api::events))
        .route("/api/media/upload", any(upload::receive))
        .route("/thumb/{slide}/{version}/{file}", any(thumb))
        .route("/overlay", any(overlays::at))
        .route("/overlay/", any(overlays::at))
        .route("/overlay/{page}", any(overlays::at))
        .route("/overlay/{page}/{name}", any(overlays::at))
        .route("/api/overlay/pair", any(overlays::pair))
        .fallback(not_found)
        .with_state(shared)
}

/// What the checks found out about a request that passed them.
struct Gate {
    host: String,
    ip: IpAddr,
    /// The device signed in or paired, by id, name and role, when the request carried a token
    /// that is one. Never a main desk's: its token is good on `/api/room` only.
    device: Option<(String, String, Role)>,
    /// The main desk, by id and name, when the request carried its token.
    main: Option<(String, String)>,
    /// The request carried `Authorization` (a program's `Bearer` token), not a cookie. Another
    /// site's page can't send that header here (nothing answers the browser's preflight for
    /// it), so such a request needs no `Origin`.
    bearer: bool,
    /// Whether that device signed in with the password, or was paired.
    via: policy::Via,
}

/// Checks a request's `Host` against the address its connection came in on, and reads its
/// device token. `Err` is the answer to send instead.
fn gate(shared: &Shared, parts: &Parts) -> Result<Gate, Box<Response<Body>>> {
    let Some(conn) = parts.extensions.get::<Conn>().copied() else {
        return Err(Box::new(plain(StatusCode::INTERNAL_SERVER_ERROR, "", "Something went wrong.")));
    };
    let host = parts.headers.get(header::HOST).and_then(|value| value.to_str().ok()).unwrap_or("");
    let port = conn.local.port();
    let named = shared.local_name.lock().ok().and_then(|name| name.clone());
    // The public name, only while a certificate for it is held.
    let public = shared.certs().and_then(|certs| certs.public()).map(|public| public.about.name.clone());
    if !host_allowed(host, conn.local) && ![named, public].iter().flatten().any(|name| host_is(host, name, port)) {
        return Err(Box::new(plain(
            StatusCode::MISDIRECTED_REQUEST,
            "",
            "This address isn't one SoftPresenter serves.",
        )));
    }
    // A request naming another place in its first line is refused too.
    if parts.uri.authority().is_some_and(|authority| !authority.as_str().eq_ignore_ascii_case(host)) {
        return Err(Box::new(plain(
            StatusCode::MISDIRECTED_REQUEST,
            "",
            "This address isn't one SoftPresenter serves.",
        )));
    }
    // On 443 a browser leaves the port out of Host and Origin: kept so, the Origin check and the
    // page's policy compare like with like.
    let host = host.to_ascii_lowercase();
    let host = match host.strip_suffix(":443") {
        Some(bare) if port == HTTPS_PORT => bare.to_owned(),
        _ => host,
    };
    let ip = conn.peer.ip();
    let (token, bearer) = token(parts);
    let mut via = policy::Via::Paired;
    let device = token.and_then(|token| {
        let store = shared.store.lock().ok()?;
        let found = store.device_of(&token)?;
        via = store.via(&found.id);
        Some((found.id.clone(), found.name.clone(), found.role))
    });
    if let Some((id, _, role)) = &device {
        if *role == Role::Room {
            shared.room_present(id, Instant::now());
        }
        shared.seen(id, ip);
    }
    // A main desk's token is taken on `/api/room` alone: every other route sees no device.
    let (device, main) = match device {
        Some((id, name, Role::Main)) => (None, Some((id, name))),
        other => (other, None),
    };
    Ok(Gate { host, ip, device, main, bearer, via })
}

/// Whether an address is on a local network: this computer, the private ranges (10/8,
/// 172.16/12, 192.168/16), link-local (169.254/16), and the shared range some networks and
/// VPNs hand out (100.64/10); for IPv6, this computer, unique local (fc00::/7) and link-local
/// (fe80::/10). Anything else is the internet.
pub fn local_network(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    };
    match (v4, ip) {
        (Some(v4), _) => {
            let [a, b, ..] = v4.octets();
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        (None, IpAddr::V6(v6)) => {
            let first = v6.segments()[0];
            v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
        (None, IpAddr::V4(_)) => false,
    }
}

/// Whether a `Host` is the address a connection came in on, with the server's port (none needed
/// on 443): the address as figures (IPv6 in brackets), or `localhost` on this computer.
pub(super) fn host_allowed(host: &str, local: SocketAddr) -> bool {
    let port = local.port();
    let ip = match local.ip() {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    };
    let figures = match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    host_is(host, &figures, port) || (ip.is_loopback() && host_is(host, "localhost", port))
}

/// The port HTTPS needs no number for: on it, a Host may leave the port out.
pub const HTTPS_PORT: u16 = 443;

/// Whether a `Host` is `name` at `port`: `name:port`, or on 443 also `name` alone, as browsers
/// send it.
pub(super) fn host_is(host: &str, name: &str, port: u16) -> bool {
    host.eq_ignore_ascii_case(&format!("{name}:{port}")) || (port == HTTPS_PORT && host.eq_ignore_ascii_case(name))
}

/// Whether a request's `Origin` is this server's own page.
fn origin_allowed(parts: &Parts, host: &str) -> bool {
    parts
        .headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| origin.eq_ignore_ascii_case(&format!("https://{host}")))
}

/// The device token a request carries, and whether it came in `Authorization: Bearer …` (a
/// program's) rather than in a cookie (a page's). A request with that header is read by it
/// alone, never by a cookie besides.
fn token(parts: &Parts) -> (Option<String>, bool) {
    match bearer_token(parts) {
        Some(token) => (token, true),
        None => (cookie(parts), false),
    }
}

/// The token a program sends as `Authorization: Bearer TOKEN`: `None` without that header,
/// `Some(None)` with one that isn't a single bearer token of a token's length.
fn bearer_token(parts: &Parts) -> Option<Option<String>> {
    let mut all = parts.headers.get_all(header::AUTHORIZATION).iter();
    let value = all.next()?;
    if all.next().is_some() {
        return Some(None);
    }
    Some(value.to_str().ok().and_then(|value| {
        let (scheme, token) = value.trim().split_once(' ')?;
        let token = token.trim();
        (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty() && token.len() <= 128 && !token.contains(' '))
            .then(|| token.to_owned())
    }))
}

/// The device token in a request's cookies.
fn cookie(parts: &Parts) -> Option<String> {
    let prefix = format!("{COOKIE}=");
    parts
        .headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|line| line.split(';'))
        .map(str::trim)
        .find_map(|pair| pair.strip_prefix(&prefix))
        .filter(|token| !token.is_empty() && token.len() <= 128)
        .map(str::to_owned)
}

/// The headers every answer carries: what the page may load (only its own scripts and styles,
/// pictures from here, the WebSocket here), and never in a frame, sniffed or cached.
fn finish(mut response: Response<Body>, host: &str) -> Response<Body> {
    let headers = response.headers_mut();
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; font-src 'self'; connect-src 'self' wss://{host}; \
         base-uri 'none'; form-action 'self'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types 'none'"
    );
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

/// A refusal over HTTP: `{"ok": false, "code", "text"}`, the code the one its status stands for
/// ([`code_of_status`]).
fn plain(status: StatusCode, host: &str, words: &str) -> Response<Body> {
    json(status, host, serde_json::json!({"ok": false, "text": words}))
}

/// The code an HTTP refusal of this status carries, where the place that refused gave none:
/// the request wasn't one this server takes (400, 405, 413, 415, 421), not signed in or a wrong
/// code (401), not from this page (403), nothing there (404), nothing for it to act on (409, 410:
/// no password set, no pairing open, a code run out, the room held), too often (429), busy (503),
/// no answer in time (504), else failed.
fn code_of_status(status: StatusCode) -> Code {
    match status.as_u16() {
        400 | 405 | 413 | 415 | 421 => Code::BadRequest,
        401 => Code::SignedOut,
        403 => Code::RefusedRole,
        404 => Code::NotFound,
        409 | 410 => Code::NothingDone,
        429 => Code::RateLimited,
        503 => Code::Busy,
        504 => Code::Timeout,
        _ => Code::Failed,
    }
}

fn allow(mut response: Response<Body>, methods: &'static str) -> Response<Body> {
    response.headers_mut().insert(header::ALLOW, HeaderValue::from_static(methods));
    response
}

fn not_allowed(host: &str, methods: &'static str, words: &str) -> Response<Body> {
    allow(plain(StatusCode::METHOD_NOT_ALLOWED, host, words), methods)
}

fn json(status: StatusCode, host: &str, mut value: serde_json::Value) -> Response<Body> {
    // A refusal says what kind it is in a word a program can match, whatever language the words
    // are in (`commands::codes`).
    if value["ok"] == false
        && let Some(said) = value.as_object_mut()
    {
        said.entry("code").or_insert_with(|| code_of_status(status).word().into());
    }
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .unwrap_or_default();
    finish(response, host)
}

fn see_other(host: &str, to: &'static str) -> Response<Body> {
    let response = Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(header::LOCATION, to)
        .body(Body::empty())
        .unwrap_or_default();
    finish(response, host)
}

/// Only GET (and HEAD) for a page or picture.
fn only_get(parts: &Parts, host: &str) -> Option<Response<Body>> {
    (parts.method != Method::GET && parts.method != Method::HEAD).then(|| not_allowed(host, "GET, HEAD", "Not here."))
}

/// The page that opens `/` anew at once, from this server's own page. It says nothing about
/// whether a device is known, and takes nothing from the request.
const ASK_AGAIN: &str = "<!doctype html>\n<meta charset=\"utf-8\">\n<meta name=\"color-scheme\" content=\"dark\">\n\
     <title>SoftPresenter</title>\n<meta http-equiv=\"refresh\" content=\"0;url=/\">\n";

/// Whether the browser says that another site's page led here. Asked again from [`ASK_AGAIN`]
/// it says `same-origin`, so that page can't lead to itself.
fn from_another_site(parts: &Parts) -> bool {
    parts.headers.get("sec-fetch-site").is_some_and(|site| site.as_bytes() == b"cross-site")
}

/// A built-in file: the page, its script and the slide fonts for a signed-in device, the
/// sign-in page, style sheet and interface fonts for anyone. A file is sent with a tag and
/// `no-cache`, so a browser can check whether it has the latest.
async fn page_at(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let path = parts.uri.path();
    let Some((kind, body, who)) = page_file(path) else {
        return plain(StatusCode::NOT_FOUND, &gate.host, "Not here.");
    };
    if who == Who::SignedIn && gate.device.is_none() {
        return if path == "/" && from_another_site(&parts) {
            // Followed from a link on another site, so the browser kept back a SameSite=Strict
            // cookie it may hold: asked again from here, it sends it.
            html(StatusCode::OK, &gate.host, ASK_AGAIN.to_owned())
        } else if path == "/" {
            // A room box is joined with the room's code; its admin signs in from that page.
            see_other(&gate.host, if shared.is_room_box() { "/join" } else { "/login" })
        } else {
            plain(StatusCode::UNAUTHORIZED, &gate.host, "Sign in first.")
        };
    }
    if let Some(answer) = only_get(&parts, &gate.host) {
        return answer;
    }
    // In the app's language; the tag is the bytes sent, so a page cached in another language
    // is sent again.
    let (body, mut tag) = in_language(path, body, shared.language());
    // The words of the page are sent packed to a browser that takes it; the fonts are packed
    // already. The tag says which of the two was sent.
    let words = kind.starts_with("text/");
    let mut gzip = None;
    if words && takes_gzip(&parts) {
        gzip = packed(&tag, &body).await;
        if gzip.is_some() {
            tag.insert_str(tag.len() - 1, "-gzip");
        }
    }
    let fresh = parts.headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) == Some(tag.as_str());
    let mut builder = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "no-cache");
    if words {
        builder = builder.header(header::VARY, "Accept-Encoding");
    }
    let response = if fresh {
        builder.status(StatusCode::NOT_MODIFIED).body(Body::empty())
    } else {
        if gzip.is_some() {
            builder = builder.header(header::CONTENT_ENCODING, "gzip");
        }
        builder.body(Body::from(gzip.unwrap_or(body)))
    };
    finish(response.unwrap_or_default(), &gate.host)
}

/// The page used to be tried out under `/next/`; bookmarks to it go to the same file at `/`.
/// Only the page's own names are sent on (the new address is never made from the request's
/// text), anything else under `/next/` is not here.
async fn moved(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let to = match parts.uri.path() {
        "/next/" => "/",
        "/next/app.js" => "/app.js",
        "/next/style.css" => "/style.css",
        "/next/fonts/SoftPresenterSans-Regular.woff2" => "/fonts/SoftPresenterSans-Regular.woff2",
        "/next/fonts/SoftPresenterSans-Bold.woff2" => "/fonts/SoftPresenterSans-Bold.woff2",
        "/next/fonts/SoftPresenterSans-Italic.woff2" => "/fonts/SoftPresenterSans-Italic.woff2",
        "/next/fonts/SoftPresenterSans-BoldItalic.woff2" => "/fonts/SoftPresenterSans-BoldItalic.woff2",
        "/next/fonts/OFL.txt" => "/fonts/OFL.txt",
        "/next/fonts/InterVariable.woff2" => "/fonts/InterVariable.woff2",
        "/next/fonts/JetBrainsMono-Regular.woff2" => "/fonts/JetBrainsMono-Regular.woff2",
        "/next/fonts/JetBrainsMono-Medium.woff2" => "/fonts/JetBrainsMono-Medium.woff2",
        "/next/fonts/JetBrainsMono-Bold.woff2" => "/fonts/JetBrainsMono-Bold.woff2",
        "/next/fonts/JetBrainsMono-ExtraBold.woff2" => "/fonts/JetBrainsMono-ExtraBold.woff2",
        "/next/fonts/Inter-LICENSE.txt" => "/fonts/Inter-LICENSE.txt",
        "/next/fonts/JetBrainsMono-OFL.txt" => "/fonts/JetBrainsMono-OFL.txt",
        _ => return plain(StatusCode::NOT_FOUND, &gate.host, "Not here."),
    };
    only_get(&parts, &gate.host).unwrap_or_else(|| {
        let response = Response::builder()
            .status(StatusCode::TEMPORARY_REDIRECT)
            .header(header::LOCATION, to)
            .body(Body::empty())
            .unwrap_or_default();
        finish(response, &gate.host)
    })
}

async fn favicon(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    match gate(&shared, &parts) {
        Ok(gate) => finish(
            Response::builder().status(StatusCode::NO_CONTENT).body(Body::empty()).unwrap_or_default(),
            &gate.host,
        ),
        Err(answer) => *answer,
    }
}

async fn not_found(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    match gate(&shared, &parts) {
        Ok(gate) => plain(StatusCode::NOT_FOUND, &gate.host, "Not here."),
        Err(answer) => *answer,
    }
}

#[derive(serde::Deserialize)]
struct LoginBody {
    password: String,
}

/// Why nobody can sign in while no password is set, and where to set one: a room box (`room`) has
/// no Settings window.
fn no_password(room: bool) -> &'static str {
    match room {
        true => t("remote.signin.no_password_room", "No password is set: set one at the box with sp remote password."),
        false => t("remote.signin.no_password", "No password is set: set one in Settings › Phone remote."),
    }
}

/// POST /api/login `{"password": "…"}`: a right password remembers the device and gives it its
/// token as a cookie; a wrong one is counted against the address.
async fn login(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    // Read before anything is refused: a refusal that leaves it unread cuts the connection off,
    // and the page may say that the computer didn't answer instead of how long to wait.
    let body = read_credentials(body).await;
    if parts.method != Method::POST {
        return not_allowed(host, "POST", "Sign in with POST.");
    }
    if !origin_allowed(&parts, host) {
        return plain(StatusCode::FORBIDDEN, host, "Not from this page.");
    }
    if !is_json(&parts) {
        return plain(StatusCode::UNSUPPORTED_MEDIA_TYPE, host, "Send JSON.");
    }
    let Some(hash) = shared.store.lock().ok().and_then(|store| store.saved.password.clone()) else {
        return json(
            StatusCode::CONFLICT,
            host,
            serde_json::json!({"ok": false, "text": shared.said(|| no_password(crate::screens_only::on()))}),
        );
    };
    let refuse_wait = |wait: Duration| {
        wait_answer(host, wait, |seconds| {
            shared.said(|| {
                tf(
                    "remote.signin.wait",
                    "Too many wrong passwords. Try again in {n} s.",
                    &[("n", &crate::i18n::count(seconds))],
                )
            })
        })
    };
    // An address that must wait isn't even looked at: no hashing for it.
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, Instant::now())) {
        return refuse_wait(wait);
    }
    let bad_request = || plain(StatusCode::BAD_REQUEST, host, "Send {\"password\": \"…\"}.");
    let body = match body {
        Ok(body) => body,
        Err(BodyRead::TooLong) => return plain(StatusCode::PAYLOAD_TOO_LARGE, host, "Too long."),
        Err(BodyRead::Failed) => return bad_request(),
    };
    let Ok(LoginBody { password }) = serde_json::from_slice(&body) else {
        return bad_request();
    };
    let agent = user_agent(&parts);
    let name = auth::device_name(agent);
    // One password checked at a time, off the runtime's own thread.
    let Ok(Ok(permit)) = tokio::time::timeout(Duration::from_secs(5), shared.hashing.acquire()).await else {
        return with_retry_after(
            plain(StatusCode::SERVICE_UNAVAILABLE, host, "Busy; try again in a moment."),
            Duration::from_secs(2),
        );
    };
    // Looked at again now it is this one's turn: several sent at once from one address all
    // passed the first look before any was counted.
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, Instant::now())) {
        return refuse_wait(wait);
    }
    let verified = hash.clone();
    let typed_chars = password.chars().count();
    let right = tokio::task::spawn_blocking(move || auth::password_is(&hash, &password)).await.unwrap_or(false);
    if !right {
        // Counted before the next sign-in may be checked, whatever runs the server's tasks.
        let wait = shared.guard.lock().ok().and_then(|mut guard| guard.wrong(gate.ip, Instant::now()));
        drop(permit);
        shared.backend.log(&format!("A wrong password from {}.", gate.ip));
        // Settings and the status line say when wrong passwords keep coming.
        shared.backend.pages_changed();
        return match wait {
            Some(wait) => {
                if wait >= Duration::from_secs(60) {
                    shared.backend.log(&format!("{} must wait {} s before trying again.", gate.ip, wait.as_secs()));
                }
                refuse_wait(wait)
            }
            None => json(
                StatusCode::UNAUTHORIZED,
                host,
                serde_json::json!({"ok": false, "text": shared.said(|| t("remote.signin.wrong", "That password isn't right."))}),
            ),
        };
    }
    if let Ok(mut guard) = shared.guard.lock() {
        guard.right(gate.ip);
    }
    drop(permit);
    let store = shared.store.clone();
    let (ip, named) = (gate.ip, name.clone());
    // The room phone signing in with the password (Sign In with the Password on its page): it
    // runs the room no more once it is signed in, so it is forgotten, as when it leaves. The
    // room is let go and its code comes back on the TV, which would otherwise stay black for a
    // phone that is now a Control device.
    let room_phone = gate.device.as_ref().filter(|(_, _, role)| *role == Role::Room).map(|(id, _, _)| id.clone());
    let leaving = room_phone.clone();
    let remembered = tokio::task::spawn_blocking(move || {
        let mut store = store.lock().map_err(|_| "busy".to_owned())?;
        // Now the password is known, so is whether it is long enough (Settings says if not).
        store.note_password_length(&verified, typed_chars);
        let kept = store.remember(&named, ip, &verified)?;
        if let Some(phone) = &leaving {
            // One that couldn't be saved is refused all the same, and saved later.
            let _ = store.forget(phone);
        }
        Ok(kept)
    })
    .await
    .unwrap_or_else(|_| Err("Could not remember the device.".to_owned()));
    match remembered {
        Ok((token, id)) => {
            if let Some(phone) = &room_phone {
                shared.sign_out(phone);
                shared
                    .backend
                    .log(&format!("The room phone ({phone}) signed in with the password, and let the room go."));
            }
            shared.backend.log(&format!("{name} ({id}) signed in from {}.", gate.ip));
            let mut answer = json(StatusCode::OK, host, serde_json::json!({"ok": true, "device": name}));
            let cookie = format!("{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000");
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                answer.headers_mut().insert(header::SET_COOKIE, value);
            }
            answer
        }
        Err(problem) => json(StatusCode::SERVICE_UNAVAILABLE, host, serde_json::json!({"ok": false, "text": problem})),
    }
}

/// Whether a request says its body is JSON. A page elsewhere can send a form or text unasked,
/// but not JSON.
fn is_json(parts: &Parts) -> bool {
    parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/json"))
}

enum BodyRead {
    TooLong,
    Failed,
}

/// Reads a bounded sign-in or pairing body while distinguishing a failed read from the limit.
async fn read_credentials(mut body: Body) -> Result<Vec<u8>, BodyRead> {
    let mut data = Vec::new();
    while let Some(frame) = std::future::poll_fn(|cx| std::pin::Pin::new(&mut body).poll_frame(cx)).await {
        if let Ok(chunk) = frame.map_err(|_| BodyRead::Failed)?.into_data() {
            if chunk.len() > MOST_LOGIN_BYTES - data.len() {
                return Err(BodyRead::TooLong);
            }
            data.extend_from_slice(&chunk);
        }
    }
    Ok(data)
}

/// The answer to an address that must wait, after too many wrong passwords or codes: how long,
/// in the words `said` makes of the seconds, and in `Retry-After`.
fn wait_answer(host: &str, wait: Duration, said: impl FnOnce(u64) -> String) -> Response<Body> {
    let seconds = wait.as_secs().max(1);
    let text = said(seconds);
    let answer = json(
        StatusCode::TOO_MANY_REQUESTS,
        host,
        serde_json::json!({"ok": false, "text": text, "wait": seconds, "retry_after_ms": seconds * 1000}),
    );
    with_retry_after(answer, Duration::from_secs(seconds))
}

fn with_retry_after(mut answer: Response<Body>, wait: Duration) -> Response<Body> {
    let seconds = wait.as_secs().saturating_add(u64::from(wait.subsec_nanos() != 0)).max(1);
    if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
        answer.headers_mut().insert(header::RETRY_AFTER, value);
    }
    answer
}

#[derive(serde::Deserialize)]
struct PairBody {
    code: String,
    /// What the program calls itself ("Companion on studio-pc"), cleaned before it is kept.
    #[serde(default)]
    name: String,
}

/// POST /api/pair `{"code": "123456", "name": "…"}`: a program (a button panel's module or
/// plugin) sends the code of the pairing opened at the computer, and is remembered in the role
/// chosen there. Its token comes back in the answer only, never as a cookie; the program sends
/// it back as the cookie a page carries, with this server's `Origin` on the WebSocket. A program
/// sends no `Origin`, so none is taken here; another page's is refused. Wrong codes are counted
/// by the guard that counts wrong passwords.
async fn pair(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    pair_as(shared, request, false).await
}

/// [`pair`], or with `browser` the overlay pages' own (`overlays::pair`): a browser source's
/// page sends the code, so the `Origin` must be there and this server's; only a pairing opened
/// to read is taken (any other is left open, its code unspent); and the token goes back as the
/// cookie a page carries, never in the body.
async fn pair_as(shared: Arc<Shared>, request: Request, browser: bool) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    // Read before anything is refused, as for a sign-in.
    let body = read_credentials(body).await;
    // The guard counts wrong passwords and codes together, so its wait is said of neither.
    let refuse_wait = |wait: Duration| {
        wait_answer(host, wait, |seconds| {
            shared.said(|| {
                tf(
                    "remote.pair.wait",
                    "Too many wrong tries. Try again in {n} s.",
                    &[("n", &crate::i18n::count(seconds))],
                )
            })
        })
    };
    if parts.method != Method::POST {
        return not_allowed(host, "POST", "Pair with POST.");
    }
    // A browser always says which page sends a POST; only this server's own is let by. Whatever
    // is there and isn't that (an `Origin` that can't be read, or `null`) is refused too.
    if (browser || parts.headers.contains_key(header::ORIGIN)) && !origin_allowed(&parts, host) {
        return plain(StatusCode::FORBIDDEN, host, "Not from this page.");
    }
    if !is_json(&parts) {
        return plain(StatusCode::UNSUPPORTED_MEDIA_TYPE, host, "Send JSON.");
    }
    // An address that must wait has no code looked at.
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, Instant::now())) {
        return refuse_wait(wait);
    }
    let bad_request = || plain(StatusCode::BAD_REQUEST, host, "Send {\"code\": \"…\", \"name\": \"…\"}.");
    let body = match body {
        Ok(body) => body,
        Err(BodyRead::TooLong) => return plain(StatusCode::PAYLOAD_TOO_LARGE, host, "Too long."),
        Err(BodyRead::Failed) => return bad_request(),
    };
    let Ok(PairBody { code, name }) = serde_json::from_slice(&body) else {
        return bad_request();
    };
    // Looked at again now the body is in: several sent at once from one address all passed the
    // first look before any was counted. Nothing waits between here and the code being tried.
    let now = Instant::now();
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, now)) {
        return refuse_wait(wait);
    }
    let refuse = |status: StatusCode, text: &str| json(status, host, serde_json::json!({"ok": false, "text": text}));
    if !shared.pairing_opened() {
        let text =
            shared.said(|| t("remote.pair.none", "No pairing is open: choose Pair a Device in SoftPresenter first."));
        return refuse(StatusCode::CONFLICT, text);
    }
    // A browser is given only what reads: a pairing opened for anything else isn't tried here,
    // so its code is neither spent nor counted wrong.
    let not_to_read = || {
        let text = shared.said(|| {
            t(
                "remote.overlays.pair.not_read",
                "The pairing open isn't for an overlay: choose Pair an Overlay in SoftPresenter first.",
            )
        });
        refuse(StatusCode::CONFLICT, text)
    };
    if browser && shared.pairing_left().is_some_and(|(role, _)| role != Role::Read) {
        return not_to_read();
    }
    let pass = match shared.try_pairing(&code, gate.ip, now) {
        auth::PairTry::Right(pass) => pass,
        auth::PairTry::Wrong { closed: true } => {
            let text = shared.said(|| {
                t("remote.pair.closed", "Too many wrong codes: the pairing has closed. Open it again in SoftPresenter.")
            });
            // A wrong code, as the one before, but the pairing is gone until it is opened again.
            return refuse(StatusCode::UNAUTHORIZED, text);
        }
        auth::PairTry::Wrong { closed: false } => {
            // Counted already: past the first few, the address now waits, as for a password.
            if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, now)) {
                return refuse_wait(wait);
            }
            return refuse(StatusCode::UNAUTHORIZED, shared.said(|| t("remote.pair.wrong", "That code isn't right.")));
        }
        auth::PairTry::RunOut => {
            let text = shared.said(|| t("remote.pair.run_out", "That code has run out: open Pair a Device again."));
            return refuse(StatusCode::GONE, text);
        }
    };
    let role = pass.role();
    // Another pairing was opened between the look above and the try: put back as it was.
    if browser && role != Role::Read {
        shared.unspend_pairing(&code);
        return not_to_read();
    }
    // The name the program chose, made fit to keep, show and log before anything is done with it.
    let name = shared.said(|| auth::program_name(&name));
    let busy = shared.said(|| t("remote.busy", "Busy.")).to_owned();
    let (keeping, ip, named) = (shared.clone(), gate.ip, name.clone());
    // Kept off the runtime's own thread, as a sign-in is, and what it comes to is seen to there
    // too: a program that lets its connection go meanwhile can't leave the log unwritten, the
    // pairing open or its code spent.
    let remembered = tokio::task::spawn_blocking(move || {
        let kept = match keeping.store.lock() {
            Ok(mut store) => store.remember_paired(&named, pass, ip),
            Err(_) => Err(auth::NotPaired::Failed(busy)),
        };
        match &kept {
            Ok((_, id)) => {
                keeping.backend.log(&format!("{named} ({id}) paired from {ip}: {}.", role.word()));
                // One main desk a box: the one before is forgotten, and its link closed.
                if role == Role::Main {
                    keeping.kick_main_link(None, close::SIGNED_OUT);
                }
                keeping.backend.pages_changed();
            }
            // Every device was forgotten since the pairing opened: it lets nobody in now.
            Err(auth::NotPaired::Wiped) => {
                keeping.close_pairing_of(&code);
                keeping.backend.log(&format!(
                    "{named} wasn't kept: every device was forgotten as it paired from {ip}; the pairing closed."
                ));
            }
            // Too many devices, or the file couldn't be written: the code works again for the time
            // it has left, wrong codes still counted.
            Err(auth::NotPaired::Failed(_)) => keeping.unspend_pairing(&code),
        }
        kept
    })
    .await;
    match remembered {
        Ok(Ok((token, id))) if browser => {
            let device = serde_json::json!({"id": id, "name": name, "role": role.word()});
            let mut answer = json(StatusCode::OK, host, serde_json::json!({"ok": true, "device": device}));
            let cookie = format!("{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000");
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                answer.headers_mut().insert(header::SET_COOKIE, value);
            }
            answer
        }
        Ok(Ok((token, id))) => json(
            StatusCode::OK,
            host,
            serde_json::json!({"ok": true, "token": token, "device": {"id": id, "name": name, "role": role.word()}}),
        ),
        Ok(Err(auth::NotPaired::Wiped)) => {
            let text = shared.said(|| {
                t(
                    "remote.pair.wiped",
                    "Devices were forgotten or the password changed while pairing: open Pair a Device again.",
                )
            });
            refuse(StatusCode::CONFLICT, text)
        }
        Ok(Err(auth::NotPaired::Failed(problem))) => refuse(StatusCode::CONFLICT, &problem),
        // Whether it was kept can't be told, so the code stays spent: the operator opens another.
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, shared.said(|| t("remote.busy", "Busy."))),
    }
}

/// The script of the room's join page. Its words are all the server's: the page's own, the
/// `data-` words on its answer line, and each answer's `text`.
/// - After a scan (a hidden `code` in the form), it sends that code to `POST /api/join` at
///   once, or, where the page has "Join here anyway", when that is pressed. Refused, the page
///   becomes the page to type the code, with the refusal said.
/// - The field shows what is typed or pasted as the TV shows the code: capitals, a dash after
///   the fourth, anything not a letter or a figure dropped. Join waits for eight.
/// - Let in, it opens the remote page. Refused, it says why in red and selects the field; told
///   to wait, it keeps Join resting that long.
///
/// Served from here, not from `page/`, so the page needs no script of its own in it (none
/// could run: the policy lets in only this server's script files).
const JOIN_JS: &str = r#""use strict";
(function () {
  var form = document.getElementById("join");
  var said = document.getElementById("said");
  var go = document.getElementById("joinGo");
  var field = document.getElementById("code");
  if (!form || !said || !go || !field) { return; }
  var scan = form.querySelector("input[type=hidden][name=code]");
  var anyway = document.getElementById("joinAnyway");
  var resting = 0, timer = 0;
  function clean(v) { return String(v).toUpperCase().replace(/[^A-Z0-9]/g, "").slice(0, 8); }
  function shown(v) { return v.length > 4 ? v.slice(0, 4) + "-" + v.slice(4) : v; }
  function tell(text, bad) {
    said.textContent = text || "";
    said.classList.toggle("bad", !!bad);
    field.setAttribute("aria-invalid", bad ? "true" : "false");
  }
  function ready() { go.disabled = !!scan || clean(field.value).length !== 8 || Date.now() < resting; }
  function rest(seconds) {
    resting = Date.now() + seconds * 1000;
    clearTimeout(timer);
    timer = setTimeout(ready, seconds * 1000 + 50);
  }
  // A scan that didn't get in: the page to type the code that is on the screen now.
  function typed() {
    if (scan && scan.parentNode) { scan.parentNode.removeChild(scan); }
    scan = null;
    ["head", "codeLabel", "code", "hint", "joinGo", "note"].forEach(function (id) {
      var part = document.getElementById(id);
      if (part) { part.hidden = false; }
    });
    ["scanHead", "scanWhy", "joinAnyway"].forEach(function (id) {
      var part = document.getElementById(id);
      if (part) { part.hidden = true; }
    });
  }
  function refused(text, wait) {
    if (scan) { typed(); }
    tell(text, true);
    if (wait > 0) { rest(wait); }
    ready();
    field.focus();
    field.select();
  }
  function join(code) {
    if (!scan || anyway) { tell(said.getAttribute("data-sending"), false); }
    go.disabled = true;
    if (anyway) { anyway.disabled = true; }
    fetch("/api/join", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ code: code }),
      credentials: "same-origin",
      cache: "no-store"
    }).then(function (answer) {
      return answer.json().catch(function () { return {}; }).then(function (body) {
        if (answer.ok && body.ok) { window.location.replace("/"); return; }
        var text = typeof body.text === "string" && body.text ? body.text : said.getAttribute("data-no-answer");
        refused(text, typeof body.wait === "number" ? body.wait : 0);
      });
    }).catch(function () { refused(said.getAttribute("data-no-answer"), 0); });
  }
  field.addEventListener("input", function () {
    var end = field.selectionStart === field.value.length;
    var v = shown(clean(field.value));
    if (field.value !== v) {
      field.value = v;
      if (end) { field.setSelectionRange(v.length, v.length); }
    }
    if (said.classList.contains("bad") && Date.now() >= resting) { tell(""); }
    ready();
  });
  form.addEventListener("submit", function (event) {
    event.preventDefault();
    if (scan) { join(scan.value); return; }
    ready();
    if (!go.disabled) { join(shown(clean(field.value))); }
  });
  if (scan && !anyway) { join(scan.value); return; }
  ready();
  if (said.textContent) { field.focus(); field.select(); }
})();
"#;

/// What the join page's look needs besides `/style.css`: "Join here anyway" as tall as a finger
/// needs, on two lines where the words are long.
const JOIN_CSS: &str =
    "#joinAnyway { height: auto; min-height: 48px; padding: 8px 13px; font-size: 16px; white-space: normal; }\n";

/// Whether a word could be a room code: URL-safe base64, as the code is, and not too long. Only
/// such a word is put in the join page (anything else could carry markup).
fn code_shaped(word: &str) -> bool {
    (1..=64).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Text made safe to put in a page's markup.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// What a phone is told when the code it sent doesn't let it in: wrong, used already, or none
/// drawn (one answer for all, so it tells a guesser nothing).
fn room_code_refused(shared: &Shared) -> &'static str {
    shared.said(|| {
        t(
            "remote.room.wrong",
            "This code doesn't work. Each code lets in one phone, once. If this phone joined already, open the page where you joined. Otherwise ask for a new code.",
        )
    })
}

/// What a phone is told when it sent the right code while something is on the audience screens.
fn screens_in_use_said(shared: &Shared) -> &'static str {
    shared.said(|| t("remote.room.in_use", "The screens are in use; ask whoever is running them."))
}

/// What a phone is told when it sent a code while the room phone holds the room (on a box,
/// where no code is drawn then): whatever it sent.
fn room_held_said(shared: &Shared) -> &'static str {
    shared.said(|| {
        t("remote.room.held", "Someone is running this room now. Its code comes back on the screen when they leave.")
    })
}

/// GET /join/{code}: the page the room's QR code opens. It spends nothing (a link preview or a
/// browser fetching ahead can't use the code up): it is a small page, made here in the app's
/// language, whose script sends the code to `POST /api/join` at once, from this server's own
/// page, so the cookie it is given is this site's and goes with the next request. With scripts
/// off, its button sends the same form. Inside another app on an iPhone or iPad it sends nothing
/// by itself: the sign-in would stay in that app, so it says to open the page in Safari, and
/// "Join here anyway" sends the code. A device signed in already (with the password, paired,
/// or the room phone) goes to the remote page, its code unspent and its cookie as it is.
async fn join_page(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    if let Some(answer) = only_get(&parts, host) {
        return answer;
    }
    if gate.device.is_some() {
        return see_other(host, "/");
    }
    // As it is shown, however it was typed: in any case, with or without its hyphen.
    let code = auth::room_code_typed(parts.uri.path().strip_prefix("/join/").unwrap_or(""));
    let code = code.as_str();
    if !code_shaped(code) {
        return plain(StatusCode::NOT_FOUND, host, room_code_refused(&shared));
    }
    // Told here and not by the page's script, so that the page says the same with scripts off.
    let inside_another_app = auth::inside_another_app(user_agent(&parts));
    html(StatusCode::OK, host, join_html(&shared, Some(Scan { code, inside_another_app }), None))
}

/// What the address the QR code opens brings to the join page.
struct Scan<'a> {
    /// Only a word that is [`code_shaped`].
    code: &'a str,
    /// Opened inside another app ([`auth::inside_another_app`]).
    inside_another_app: bool,
}

/// The join page, in the app's language. With the code from the QR in it (`scan`), it says only
/// that it is joining, and its script sends the code at once; inside another app it says to open
/// it in Safari, and has the button "Join here anyway" (`joinAnyway`), which the script then
/// waits for. The page to type the code is in it
/// too, hidden, for the script to show if that join is refused. With none, it is the page to
/// type the code shown on the room's screen, and a way to the password for the box's admin.
/// `said` is what the last join was told, for a form sent with scripts off: always one of the
/// server's own sentences, chosen by the join's outcome, never words from the request.
fn join_html(shared: &Shared, scan: Option<Scan<'_>>, said: Option<&str>) -> String {
    let language = shared.language().code();
    let room = shared.room_name();
    let (title, joining, heading, label, hint, button, sending, no_answer, password) = shared.said(|| {
        (
            t("remote.room.title", "Join the room"),
            t("remote.room.joining", "Joining the room's screens…"),
            t("remote.room.type_heading", "Type the room's code"),
            t("remote.room.code_label", "Room code"),
            t("remote.room.code_hint", "It is on the room's screen, under the square code."),
            t("remote.room.join", "Join"),
            t("remote.room.sending", "Joining…"),
            t("remote.room.no_answer", "The room didn't answer. Try again."),
            t("remote.room.password_instead", "Sign in with the password"),
        )
    });
    let (in_safari, in_safari_why, anyway) = shared.said(|| {
        (
            t("remote.room.in_safari", "Open this page in Safari"),
            t("remote.room.in_safari_why", "Then this phone stays signed in."),
            t("remote.room.join_anyway", "Join here anyway"),
        )
    });
    // The page to type the code is hidden while a scan's code is sent; its field is then
    // neither named nor required, so the form sent with scripts off carries the scan's code
    // alone and isn't stopped by an empty field nobody sees.
    let (scan, typed, field_named, button_hidden, scan_sent) = match scan {
        Some(Scan { code, inside_another_app: false }) => (
            format!("<h1 class=\"lg-h\" id=\"scanHead\">{}</h1>\n", escaped(joining)),
            " hidden",
            String::new(),
            " hidden",
            format!(
                "<input type=\"hidden\" name=\"code\" value=\"{}\">\n<noscript><button class=\"btn primary lg-go\" \
                 type=\"submit\">{}</button></noscript>\n",
                escaped(code),
                escaped(button)
            ),
        ),
        Some(Scan { code, inside_another_app: true }) => (
            format!(
                "<h1 class=\"lg-h\" id=\"scanHead\">{}</h1>\n<p class=\"lg-p\" id=\"scanWhy\">{}</p>\n",
                escaped(in_safari),
                escaped(in_safari_why)
            ),
            " hidden",
            String::new(),
            " hidden",
            format!(
                "<input type=\"hidden\" name=\"code\" value=\"{}\">\n<button class=\"btn lg-go\" type=\"submit\" \
                 id=\"joinAnyway\">{}</button>\n",
                escaped(code),
                escaped(anyway)
            ),
        ),
        None => (String::new(), "", " name=\"code\" required autofocus".to_owned(), "", String::new()),
    };
    let (said_class, said) = match said {
        Some(said) => (" bad", escaped(said)),
        None => ("", String::new()),
    };
    format!(
        "<!doctype html>\n<html lang=\"{language}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"referrer\" content=\"no-referrer\">\n<title>{title}</title>\n\
         <link rel=\"stylesheet\" href=\"/style.css\">\n<link rel=\"stylesheet\" href=\"/join.css\">\n\
         </head>\n<body class=\"login\">\n<main class=\"lg-card\">\n\
         <div class=\"lg-brand\"><span class=\"mark\"></span><b>SoftPresenter</b></div>\n\
         <p class=\"lg-what\"><span class=\"rm-content\">{room}</span></p>\n\
         {scan}<h1 class=\"lg-h\" id=\"head\"{typed}>{heading}</h1>\n\
         <form id=\"join\" class=\"lg-form\" method=\"post\" action=\"/api/join\">\n\
         {scan_sent}\
         <label class=\"ui-f\" for=\"code\" id=\"codeLabel\"{typed}><span class=\"cap\">{label}</span></label>\n\
         <input class=\"field lg-code\" id=\"code\"{field_named} type=\"text\" inputmode=\"text\" autocomplete=\"off\" \
         autocapitalize=\"characters\" autocorrect=\"off\" spellcheck=\"false\" maxlength=\"9\" placeholder=\"XXXX-XXXX\" \
         aria-describedby=\"hint\"{typed}>\n\
         <p class=\"lg-hint\" id=\"hint\"{typed}>{hint}</p>\n\
         <button class=\"btn primary lg-go\" type=\"submit\" id=\"joinGo\"{button_hidden}>{button}</button>\n\
         <p id=\"said\" class=\"lg-said{said_class}\" role=\"status\" data-sending=\"{sending}\" \
         data-no-answer=\"{no_answer}\">{said}</p>\n</form>\n\
         <p class=\"lg-note\" id=\"note\"{typed}><a href=\"/login\">{password}</a></p>\n</main>\n\
         <script src=\"/join.js\"></script>\n</body>\n</html>\n",
        language = escaped(language),
        title = escaped(title),
        room = escaped(&room),
        heading = escaped(heading),
        label = escaped(label),
        hint = escaped(hint),
        button = escaped(button),
        sending = escaped(sending),
        no_answer = escaped(no_answer),
        password = escaped(password),
    )
}

/// A page made here (the join page) as an answer.
fn html(status: StatusCode, host: &str, page: String) -> Response<Body> {
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(page))
        .unwrap_or_default();
    finish(response, host)
}

/// GET /join: on a room box, the page to type the room's code (the line under the QR, typed on
/// a laptop, or the box's bare address). A device signed in already goes to the remote page.
async fn join_typed(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    if let Some(answer) = only_get(&parts, host) {
        return answer;
    }
    if gate.device.is_some() {
        return see_other(host, "/");
    }
    html(StatusCode::OK, host, join_html(&shared, None, None))
}

/// GET /join.js: the join page's script, for anyone who can reach the server.
async fn join_script(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    join_file(&shared, request, "text/javascript; charset=utf-8", JOIN_JS)
}

/// GET /join.css: the join page's few styles of its own, for anyone who can reach the server.
async fn join_style(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    join_file(&shared, request, "text/css; charset=utf-8", JOIN_CSS)
}

/// A file of the join page's, made here.
fn join_file(shared: &Shared, request: Request, kind: &'static str, file: &'static str) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    if let Some(answer) = only_get(&parts, &gate.host) {
        return answer;
    }
    let response = Response::builder().header(header::CONTENT_TYPE, kind).body(Body::from(file)).unwrap_or_default();
    finish(response, &gate.host)
}

#[derive(serde::Deserialize)]
struct JoinBody {
    code: String,
}

/// The room's code spent by a join under way, made to work again if the join ends before the
/// phone is kept: the screens in use, no answer from the app, or the phone gone meanwhile (its
/// connection closed or past its time, which drops the request's handler where it waits).
struct Spending {
    shared: Arc<Shared>,
    code: Option<String>,
}

impl Spending {
    /// The phone is to be kept: from here the join sees to the code itself.
    fn keep(mut self) -> String {
        self.code.take().unwrap_or_default()
    }
}

impl Drop for Spending {
    fn drop(&mut self) {
        if let Some(code) = self.code.take() {
            self.shared.unspend_room(&code);
        }
    }
}

/// The code in a form's body (`code=…`), as the join page's button sends it with scripts off. A
/// room code has nothing in it a form encodes, so the word is taken as it comes.
fn form_code(body: &[u8]) -> Option<String> {
    let body = std::str::from_utf8(body).ok()?;
    // A space typed in the field comes as `+`, which no code has.
    body.split('&').find_map(|pair| pair.strip_prefix("code=")).map(|code| code.replace('+', " "))
}

/// What the browser calls itself, or nothing.
fn user_agent(parts: &Parts) -> &str {
    parts.headers.get(header::USER_AGENT).and_then(|value| value.to_str().ok()).unwrap_or("")
}

/// Whether a request's body is a form, as a page's form without its script sends it.
fn is_form(parts: &Parts) -> bool {
    parts.headers.get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()).is_some_and(|kind| {
        kind.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("application/x-www-form-urlencoded")
    })
}

/// POST /api/join `{"code": "…"}` (or the same as a form, from the join page with scripts off):
/// the room's code spent, and the phone that sent it remembered as the room phone, given its
/// token as a cookie as a sign-in is, in place of the room phone before (whose pages close with
/// [`close::TAKEN_OVER`]). Only while nothing is on the audience screens, asked of the app now,
/// unless on a box the room phone before has let its hold lapse
/// ([`Shared::room_free_over_content`]). On a box while its phone holds the room, any code is
/// told so, untried and uncounted. No password is asked: the code is the proof (at a room box
/// none may be set yet).
/// `Origin` must be this server's. A wrong, spent or missing code is counted by the guard that
/// counts wrong passwords. A device signed in already spends nothing and keeps its cookie. JSON
/// answers JSON; a form is sent on to `/`, or answered with the join page saying why not.
async fn join(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    if parts.method != Method::POST {
        return not_allowed(host, "POST", "Join with POST.");
    }
    if !origin_allowed(&parts, host) {
        return plain(StatusCode::FORBIDDEN, host, "Not from this page.");
    }
    let form = is_form(&parts);
    if !form && !is_json(&parts) {
        return plain(StatusCode::UNSUPPORTED_MEDIA_TYPE, host, "Send JSON.");
    }
    // A form (scripts off) is answered with the page to type the code, saying why: always one of
    // the server's own sentences, chosen here by what came of the join.
    let refuse = |status: StatusCode, text: &str| {
        if form {
            html(status, host, join_html(&shared, None, Some(text)))
        } else {
            json(status, host, serde_json::json!({"ok": false, "text": text}))
        }
    };
    let refuse_wait = |wait: Duration| {
        let said = |seconds: u64| {
            shared.said(|| {
                tf(
                    "remote.pair.wait",
                    "Too many wrong tries. Try again in {n} s.",
                    &[("n", &crate::i18n::count(seconds))],
                )
            })
        };
        if form {
            let seconds = wait.as_secs().max(1);
            let mut answer = html(StatusCode::TOO_MANY_REQUESTS, host, join_html(&shared, None, Some(&said(seconds))));
            if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                answer.headers_mut().insert(header::RETRY_AFTER, value);
            }
            answer
        } else {
            wait_answer(host, wait, said)
        }
    };
    // Signed in already: on to the remote page, nothing spent, its cookie as it is.
    if gate.device.is_some() {
        return if form { see_other(host, "/") } else { json(StatusCode::OK, host, serde_json::json!({"ok": true})) };
    }
    // An address that must wait isn't even read.
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, Instant::now())) {
        return refuse_wait(wait);
    }
    let bad_request = || plain(StatusCode::BAD_REQUEST, host, "Send {\"code\": \"…\"}.");
    let body = match read_credentials(body).await {
        Ok(body) => body,
        Err(BodyRead::TooLong) => return plain(StatusCode::PAYLOAD_TOO_LARGE, host, "Too long."),
        Err(BodyRead::Failed) => return bad_request(),
    };
    let code = if form {
        form_code(&body)
    } else {
        serde_json::from_slice::<JoinBody>(&body).ok().map(|JoinBody { code }| code)
    };
    let Some(code) = code else {
        return bad_request();
    };
    // As it is shown, however it was typed: what is spent and drawn again is compared so.
    let code = auth::room_code_typed(&code);
    // Looked at again now the body is in: several sent at once from one address all passed the
    // first look before any was counted. Nothing waits between here and the code being tried.
    let now = Instant::now();
    if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, now)) {
        return refuse_wait(wait);
    }
    if let Some(wait) = shared.room_wait(gate.ip, now) {
        return refuse_wait(wait);
    }
    // On a box that runs its screens only, no code can be right while its phone holds the room
    // (none is drawn then): any code is told that someone is running the room, untried and
    // uncounted, so the answer says nothing of what was sent. With none drawn and the room not
    // held (a moment after a start, or after a hold ends, or the main's link lost a short while
    // ago), the screens are said to be in use,
    // untried and uncounted too. A copy with a window answers as before. While a main computer
    // is connected no phone joins, untried and uncounted: a code still drawn a moment after the
    // main connected (the screen takes it off at its next picture) lets nobody in.
    if shared.is_room_box() {
        if shared.main_connected() {
            return refuse(StatusCode::CONFLICT, shared.said(crate::room::follow::main_in_control));
        }
        if shared.room_holding(now) == RoomHolding::Held {
            return refuse(StatusCode::CONFLICT, room_held_said(&shared));
        }
        if !shared.room_drawn() {
            return refuse(StatusCode::CONFLICT, screens_in_use_said(&shared));
        }
    }
    let Some(pass) = shared.try_room(&code, gate.ip, now) else {
        // Counted already: past the first few, the address now waits, as for a password.
        if let Some(wait) = shared.guard.lock().ok().and_then(|guard| guard.wait(gate.ip, now)) {
            return refuse_wait(wait);
        }
        return refuse(StatusCode::FORBIDDEN, room_code_refused(&shared));
    };
    let spending = Spending { shared: shared.clone(), code: Some(code) };
    // Only while nothing is on the audience screens, as the app has them now. No answer in time
    // lets nobody in. Whichever way the join ends here, the code works again. On a box whose
    // room phone has been gone its ten minutes, the next phone takes the room over whatever is
    // showing (the owner, 15 December): the phone before isn't coming back to clear it.
    if shared.room_free_over_content(Instant::now()) {
        shared.backend.log(&format!("A phone from {} takes the room the phone before let lapse.", gate.ip));
    } else {
        let in_use = tokio::time::timeout(SCREENS_ANSWER_WITHIN, shared.backend.screens_in_use()).await;
        match in_use {
            Ok(Ok(false)) => {}
            Ok(Ok(true)) => {
                drop(spending);
                shared
                    .backend
                    .log(&format!("A phone from {} wasn't let into the room: the screens are in use.", gate.ip));
                return refuse(StatusCode::CONFLICT, screens_in_use_said(&shared));
            }
            _ => {
                drop(spending);
                return refuse(StatusCode::SERVICE_UNAVAILABLE, shared.said(|| t("remote.busy", "Busy.")));
            }
        }
    }
    let code = spending.keep();
    let agent = user_agent(&parts);
    let name = auth::device_name(agent);
    let busy = shared.said(|| t("remote.busy", "Busy.")).to_owned();
    let (keeping, ip, named) = (shared.clone(), gate.ip, name.clone());
    // Kept off the runtime's own thread, as a sign-in is, and what it comes to is seen to there
    // too: a phone that lets its connection go meanwhile can't leave the code spent or the room
    // phone before still connected.
    let joined = tokio::task::spawn_blocking(move || {
        let kept = match keeping.store.lock() {
            Ok(mut store) => store.remember_room(&named, pass, ip),
            Err(_) => Err(auth::NotPaired::Failed(busy)),
        };
        match &kept {
            Ok(joined) => {
                keeping.room_present(&joined.id, Instant::now());
                keeping.spent_room(&code, false);
                for before in &joined.replaced {
                    keeping.kick_where(|page| page.device == *before, close::TAKEN_OVER);
                }
                keeping.backend.log(&format!("{named} ({}) joined the room from {ip}.", joined.id));
                keeping.backend.pages_changed();
            }
            // Every device was forgotten since the code was drawn: it lets nobody in now.
            Err(auth::NotPaired::Wiped) => {
                keeping.spent_room(&code, true);
                keeping.backend.log(&format!(
                    "{named} wasn't let into the room from {ip}: every device was forgotten since its code was drawn."
                ));
            }
            // Too many devices, or the file couldn't be written: the code works again.
            Err(auth::NotPaired::Failed(_)) => keeping.unspend_room(&code),
        }
        kept
    })
    .await;
    match joined {
        Ok(Ok(joined)) => {
            let mut answer =
                if form { see_other(host, "/") } else { json(StatusCode::OK, host, serde_json::json!({"ok": true})) };
            let cookie =
                format!("{COOKIE}={}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000", joined.token);
            if let Ok(value) = HeaderValue::from_str(&cookie) {
                answer.headers_mut().insert(header::SET_COOKIE, value);
            }
            answer
        }
        Ok(Err(auth::NotPaired::Wiped)) => refuse(StatusCode::FORBIDDEN, room_code_refused(&shared)),
        Ok(Err(auth::NotPaired::Failed(problem))) => refuse(StatusCode::SERVICE_UNAVAILABLE, &problem),
        // Whether it was kept can't be told, so the code stays spent: the operator draws another.
        Err(_) => refuse(StatusCode::SERVICE_UNAVAILABLE, shared.said(|| t("remote.busy", "Busy."))),
    }
}

/// POST /api/logout: this device is forgotten, and its pages close.
async fn logout(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, body) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    // Nothing in it counts, but the answer could be lost with it left unread, as for a sign-in.
    let _ = read_credentials(body).await;
    if parts.method != Method::POST {
        return not_allowed(host, "POST", "Sign out with POST.");
    }
    if !origin_allowed(&parts, host) {
        return plain(StatusCode::FORBIDDEN, host, "Not from this page.");
    }
    let Some((id, name, _)) = gate.device else {
        return plain(StatusCode::UNAUTHORIZED, host, "Not signed in.");
    };
    let store = shared.store.clone();
    let forgot = id.clone();
    let _ = tokio::task::spawn_blocking(move || {
        if let Ok(mut store) = store.lock() {
            // One that couldn't be saved is refused all the same; the app says so at the computer
            // and saves it later.
            let _ = store.forget(&forgot);
        }
    })
    .await;
    shared.sign_out(&id);
    shared.backend.pages_changed();
    shared.backend.log(&format!("{name} ({id}) signed out."));
    let mut answer = json(StatusCode::OK, host, serde_json::json!({"ok": true}));
    let cookie = format!("{COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0");
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        answer.headers_mut().insert(header::SET_COOKIE, value);
    }
    answer
}

/// GET /thumb/{slide}/{version|usual}/{look}.jpg: a slide drawn as the window draws it, as a
/// JPEG, kept for as long as its look stays the same.
async fn thumb(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    if gate.device.is_none() {
        return plain(StatusCode::UNAUTHORIZED, host, "Sign in first.");
    }
    if let Some(answer) = only_get(&parts, host) {
        return answer;
    }
    let Some((slide, version, look)) = thumb_path(parts.uri.path()) else {
        return plain(StatusCode::NOT_FOUND, host, "Not here.");
    };
    // A version no theme has is the usual look: made-up versions can't make the app draw anew.
    let version = version.filter(|v| shared.versions.lock().is_ok_and(|known| known.contains(v)));
    let key = (slide, version);
    let kept = shared.thumbs.lock().ok().and_then(|mut thumbs| thumbs.get(&key, &look));
    if let Some(jpeg) = kept {
        return picture(&parts, host, &look, jpeg);
    }
    let Ok(Ok(permit)) = tokio::time::timeout(PICTURE_WITHIN, shared.drawing.acquire()).await else {
        return with_retry_after(
            plain(StatusCode::SERVICE_UNAVAILABLE, host, "Busy; try again in a moment."),
            Duration::from_secs(2),
        );
    };
    let drawn = match tokio::time::timeout(PICTURE_WITHIN, shared.backend.thumb(slide, version, look.clone())).await {
        Ok(Ok(Thumbed::Drawn(drawn))) => drawn,
        Ok(Ok(Thumbed::Moved(current))) => {
            // The slide looks different now: on to the address of the picture it has, which
            // costs nothing to say (the app drew nothing for this one).
            let version = version.map_or_else(|| "usual".to_owned(), |v| v.to_string());
            let to = format!("/thumb/{slide}/{version}/{current}.jpg");
            let response = Response::builder()
                .status(StatusCode::TEMPORARY_REDIRECT)
                .header(header::LOCATION, to)
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::empty());
            return finish(response.unwrap_or_default(), host);
        }
        Ok(Ok(Thumbed::Busy)) => {
            return with_retry_after(
                plain(StatusCode::SERVICE_UNAVAILABLE, host, "Busy; try again in a moment."),
                Duration::from_secs(2),
            );
        }
        Ok(Ok(Thumbed::Missing)) => return plain(StatusCode::NOT_FOUND, host, "No such slide."),
        _ => {
            return with_retry_after(
                plain(StatusCode::SERVICE_UNAVAILABLE, host, "SoftPresenter did not answer in time."),
                Duration::from_secs(2),
            );
        }
    };
    let read = drawn.read;
    let jpeg = tokio::task::spawn_blocking(move || read_as_jpeg(read, 82)).await.ok().flatten();
    drop(permit);
    let Some(jpeg) = jpeg.map(Bytes::from) else {
        return with_retry_after(
            plain(StatusCode::SERVICE_UNAVAILABLE, host, "The slide couldn't be drawn."),
            Duration::from_secs(1),
        );
    };
    if let Ok(mut thumbs) = shared.thumbs.lock() {
        thumbs.put(key, look.clone(), jpeg.clone());
    }
    picture(&parts, host, &look, jpeg)
}

/// A slide picture's address: its slide, its version (`usual` for none) and its look.
fn thumb_path(path: &str) -> Option<(Uuid, Option<Uuid>, String)> {
    let mut parts = path.strip_prefix("/thumb/")?.split('/');
    let slide = Uuid::parse_str(parts.next()?).ok()?;
    let version = match parts.next()? {
        "usual" => None,
        id => Some(Uuid::parse_str(id).ok()?),
    };
    let look = parts.next()?.strip_suffix(".jpg")?;
    if parts.next().is_some() || look.is_empty() || look.len() > 32 || !look.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((slide, version, look.to_ascii_lowercase()))
}

/// A slide picture, kept by the browser for good: its address carries its look.
fn picture(parts: &Parts, host: &str, look: &str, jpeg: Bytes) -> Response<Body> {
    let tag = format!("\"{look}\"");
    let fresh = parts.headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) == Some(tag.as_str());
    let builder = Response::builder()
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "private, max-age=31536000, immutable");
    let response = if fresh {
        builder.status(StatusCode::NOT_MODIFIED).body(Body::empty())
    } else {
        builder.header(header::CONTENT_TYPE, "image/jpeg").body(Body::from(jpeg))
    };
    finish(response.unwrap_or_default(), host)
}

/// RGBA as a JPEG (the alpha is let go: pictures are drawn on black).
pub fn jpeg(rgba: &Rgba, quality: u8) -> Option<Vec<u8>> {
    let pixels = (rgba.width as usize).checked_mul(rgba.height as usize)?;
    if rgba.pixels.len() < pixels * 4 || pixels == 0 {
        return None;
    }
    let rgb: Vec<u8> =
        rgba.pixels.as_chunks::<4>().0.iter().take(pixels).flat_map(|px| [px[0], px[1], px[2]]).collect();
    let mut out = Vec::with_capacity(pixels / 4);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode(&rgb, rgba.width, rgba.height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// Reads a picture back and makes a JPEG of it, on one of the server's working threads: while a page
/// watches, such a thread lives on from one picture to the next (`main_pool`).
fn read_as_jpeg(read: impl FnOnce() -> Option<Rgba>, quality: u8) -> Option<Vec<u8>> {
    crate::main_pool::pass(|| jpeg(&read()?, quality))
}

/// Reads the live preview back and turns it into a JPEG, at most every [`PREVIEW_EVERY`] and
/// only while a page watches it; pages are sent only the newest.
///
/// A read that gives nothing (the GPU didn't hand the picture back in the time allowed, as
/// on a computer that draws with its processor, busy with the screens' own pictures) is tried
/// again while a page watches, after [`PREVIEW_AGAIN_AFTER`] and then after longer and longer,
/// up to [`PREVIEW_AGAIN_MOST`]. It was not: the picture was never sent, and with nothing
/// else drawn (a slide stands for minutes) the page went on showing the one before it, or none.
async fn preview_feed(shared: Arc<Shared>) {
    let mut drawn = shared.preview_drawn.subscribe();
    let mut last = Instant::now() - PREVIEW_EVERY;
    // How long until a read that gave nothing is tried again; `None` when nothing is owed.
    let mut again: Option<Duration> = None;
    loop {
        tokio::select! {
            changed = drawn.changed() => if changed.is_err() { return },
            _ = shared.preview_wanted.notified() => {}
            _ = tokio::time::sleep(again.unwrap_or_default()), if again.is_some() => {}
        }
        if shared.preview_watchers.load(Ordering::Acquire) == 0 {
            again = None;
            continue;
        }
        let wait = PREVIEW_EVERY.saturating_sub(last.elapsed());
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        last = Instant::now();
        let Some(read) = shared.preview_read.lock().ok().and_then(|read| read.clone()) else {
            again = None;
            continue;
        };
        let frame = tokio::task::spawn_blocking(move || read_as_jpeg(|| read(), 72)).await.ok().flatten();
        again = match frame {
            Some(frame) => {
                let mut tagged = Vec::with_capacity(frame.len() + 1);
                tagged.push(1);
                tagged.extend_from_slice(&frame);
                shared.preview_frame.send_replace(Some(Bytes::from(tagged)));
                None
            }
            None => Some(again.map_or(PREVIEW_AGAIN_AFTER, |waited| (waited * 2).min(PREVIEW_AGAIN_MOST))),
        };
    }
}

/// GET /api/ws: the page's one WebSocket.
async fn socket(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (mut parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.clone();
    let Some((device, name, role)) = gate.device else {
        return plain(StatusCode::UNAUTHORIZED, &host, "Sign in first.");
    };
    // A page's cookie goes with any request its browser makes, so its Origin must be this page;
    // a program's bearer token is sent only by that program.
    if !gate.bearer && !origin_allowed(&parts, &host) {
        return plain(StatusCode::FORBIDDEN, &host, "Not from this page.");
    }
    if let Some(full) = full(&shared, &device) {
        return with_retry_after(plain(StatusCode::SERVICE_UNAVAILABLE, &host, full), Duration::from_secs(5));
    }
    let wait = shared.connects.lock().map_or(Some(Duration::from_secs(1)), |mut connects| {
        if connects.len() > 4 * auth::MOST_DEVICES {
            connects.clear();
        }
        let bucket = connects.entry(device.clone()).or_insert_with(|| Bucket::new(CONNECTS_A_MINUTE / 60.0, 10.0));
        if bucket.take() { None } else { Some(Duration::from_secs_f64((1.0 - bucket.tokens) / bucket.rate)) }
    });
    if let Some(wait) = wait {
        return with_retry_after(
            plain(StatusCode::TOO_MANY_REQUESTS, &host, "This device has connected too often; wait a minute."),
            wait,
        );
    }
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => {
            let response = finish(rejection.into_response(), &host);
            return if response.status() == StatusCode::METHOD_NOT_ALLOWED { allow(response, "GET") } else { response };
        }
    };
    let caller = Caller {
        client: shared.next_page.fetch_add(1, Ordering::AcqRel),
        device,
        name,
        ip: gate.ip,
        // What its device may do: Control for a page signed in with the password, the role
        // chosen at the computer for a program that paired.
        role,
        via: gate.via,
        seen: None,
    };
    let response = upgrade
        .max_message_size(MOST_MESSAGE_BYTES)
        .max_frame_size(MOST_MESSAGE_BYTES)
        .write_buffer_size(64 * 1024)
        .max_write_buffer_size(4 * 1024 * 1024)
        .on_upgrade(move |socket| page(shared, socket, caller));
    finish(response, &host)
}

/// Why another page can't connect now, if it can't.
fn full(shared: &Shared, device: &str) -> Option<&'static str> {
    let pages = shared.pages.lock().ok()?;
    if pages.len() >= MOST_PAGES {
        return Some("Too many pages are connected; close one first.");
    }
    if pages.iter().filter(|c| c.page.device == device).count() >= MOST_PAGES_A_DEVICE {
        return Some("This device has too many pages open; close one first.");
    }
    None
}

/// A page's place among those connected, given back when it goes. While it is there, the app
/// publishes the state (it counts as a reader of the show's state).
struct Registered {
    shared: Arc<Shared>,
    id: u64,
    watching: bool,
    reading: crate::showstate::Subscription,
}

impl Registered {
    /// Says which parts of the state it is sent (`None`: all of them). True when one of them is a
    /// seldom-changing one that isn't kept up: what is published of it may be from long ago, and
    /// the app is asked for it anew before it is sent.
    fn read_only(&self, parts: Option<&[String]>) -> bool {
        self.reading.read_only(parts);
        let wanted = |part: &str| parts.is_none_or(|parts| parts.iter().any(|name| name == part));
        SLOW_PARTS.into_iter().any(|part| wanted(part) && !self.shared.engine.kept_up(part))
    }

    fn watch(&mut self, on: bool) {
        if on == self.watching {
            return;
        }
        self.watching = on;
        if on {
            if self.shared.preview_watchers.fetch_add(1, Ordering::AcqRel) == 0 {
                self.shared.preview_wanted.notify_one();
            }
        } else {
            self.shared.preview_watchers.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.watch(false);
        if let Ok(mut pages) = self.shared.pages.lock() {
            pages.retain(|c| c.page.id != self.id);
            self.shared.update_page_count(&pages);
        }
        self.shared.backend.pages_changed();
    }
}

fn register(shared: &Arc<Shared>, caller: &Caller, kick: Arc<Kick>) -> Option<Registered> {
    if full(shared, &caller.device).is_some() {
        return None;
    }
    let mut pages = shared.pages.lock().ok()?;
    pages.push(Connected {
        page: Page {
            id: caller.client,
            device: caller.device.clone(),
            name: caller.name.clone(),
            ip: caller.ip,
            since: SystemTime::now(),
        },
        called: None,
        kick,
    });
    shared.update_page_count(&pages);
    drop(pages);
    let registered =
        Registered { shared: shared.clone(), id: caller.client, watching: false, reading: shared.engine.subscribe() };
    // Listed first, then looked at: a device forgotten from here on is closed by the forget's
    // own sign-out; one forgotten since its connection was let in is caught now.
    if !shared.remembered(&caller.device) {
        return None;
    }
    shared.backend.pages_changed();
    Some(registered)
}

/// Milliseconds since 1970, the clock every time in the state is on.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// How many of something may still be done now: `rate` a second, at most `most` at once.
struct Bucket {
    tokens: f64,
    at: Instant,
    rate: f64,
    most: f64,
}

impl Bucket {
    fn new(rate: f64, most: f64) -> Bucket {
        Bucket { tokens: most, at: Instant::now(), rate, most }
    }

    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.at).as_secs_f64() * self.rate).min(self.most);
        self.at = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// How long until [`Bucket::take`] lets one more in, as of its last look.
    fn wait(&self) -> Duration {
        Duration::from_secs_f64((1.0 - self.tokens).max(0.0) / self.rate).saturating_sub(self.at.elapsed())
    }
}

/// A reply to a command: the page's id for it, and the reply exactly as `sp` gets it.
pub fn reply_message(id: &serde_json::Value, reply: &Reply) -> String {
    format!(
        "{{\"type\":\"reply\",\"id\":{},\"reply\":{}}}",
        serde_json::to_string(id).unwrap_or_else(|_| "null".to_owned()),
        serde_json::to_string(reply).unwrap_or_else(|_| "{}".to_owned())
    )
}

/// How late a command comes, if that is too late to carry it out ([`LATE_AFTER`]). One that
/// doesn't say when it was pressed, or not in a way that can be read, is never too late; nor is
/// one from ahead of this computer's clock (it was set back meanwhile).
fn too_late(message: &serde_json::Value, now: u64) -> Option<Duration> {
    let sent = message.get("sent")?.as_u64()?;
    Some(Duration::from_millis(now.saturating_sub(sent))).filter(|late| *late > LATE_AFTER)
}

/// Whether a command, by its words, takes something off the screens. Those have a limit and
/// places of their own among a page's commands, so that a Clear isn't refused for what else is
/// sent.
fn takes_off<'a>(word: impl Fn(usize) -> Option<&'a str>) -> bool {
    match word(0) {
        Some("clear") => true,
        Some("message" | "prop" | "words") => word(1) == Some("hide"),
        Some("stage") => word(1) == Some("message") && word(2) == Some("clear"),
        _ => false,
    }
}

/// Whether a page's message is a command that takes something off the screens ([`takes_off`]), in
/// words or by its id (`stage.message-clear`): read before the message is counted, so without
/// making its words.
fn is_clear(message: &serde_json::Value) -> bool {
    if message.get("type").and_then(serde_json::Value::as_str) != Some("command") {
        return false;
    }
    match message.get("cmd").and_then(serde_json::Value::as_str) {
        Some(id) => takes_off(|n| id.split(['.', '-']).nth(n)),
        None => takes_off(|n| message.get("args")?.get(n)?.as_str()),
    }
}

/// The answer to a command that came too late. It says what this computer's clock says now: when
/// that was set forward since the page last heard it, a press comes out as too late that isn't,
/// and with this the page's next one is right.
fn late_message(id: &serde_json::Value, text: &str, now: u64) -> String {
    let mut reply = Reply::failed(text);
    reply.data = serde_json::json!({"late": true});
    serde_json::json!({"type": "reply", "id": id, "now": now, "reply": reply}).to_string()
}

/// What a command message may carry that a server from before didn't take, as every snapshot
/// lists it (`takes`): the structured form (`cmd`, with `params`), and `dry_run`, which a server
/// from before ignored, carrying the command out. A page sends them only when listed.
const TAKES: &str = r#"["cmd","dry_run"]"#;

/// Whose screens a page runs, as every snapshot says in `you`.
struct Here {
    /// The room's name as its TV shows it, for a room phone's page.
    room: String,
    /// Whether this is a Room box, where a room phone may send more (`Opens::room_at_a_box`), so
    /// a page can tell which of its keys to connect. The app decides all the same.
    room_box: bool,
}

/// The whole state as the page asked for it (`wanted`: the parts it subscribed to, all with
/// none, of those its role is sent), with `seq`: the last event before it.
fn snapshot_message(hub: &Hub, caller: &Caller, here: &Here, wanted: Option<&[String]>, seq: u64) -> String {
    let you = serde_json::json!({
        "client": caller.client, "device": caller.name, "role": caller.role.word(),
        "room": here.room, "room_box": here.room_box,
    });
    format!(
        "{{\"type\":\"snapshot\",\"api\":{},\"epoch\":{},\"version\":{},\"seq\":{seq},\"now\":{},\"you\":{},\"takes\":{TAKES},\"parts\":{}}}",
        crate::showstate::API,
        serde_json::to_string(hub.epoch()).unwrap_or_default(),
        hub.version(),
        now_ms(),
        you,
        hub::parts_object(&only_wanted(hub.all(), wanted, caller.role))
    )
}

fn change_message(version: u64, parts: &[(String, Arc<str>)]) -> String {
    format!("{{\"type\":\"change\",\"version\":{version},\"now\":{},\"parts\":{}}}", now_ms(), hub::parts_object(parts))
}

/// The parts a page subscribed to, of these (all of them when it didn't say), less those its
/// role is never sent (`policy::part_open`), each as its role is sent it (`policy::part_for`):
/// every snapshot, change and resume, over the WebSocket and `/api/v1/events`, comes through here.
fn only_wanted(parts: Vec<(String, Arc<str>)>, wanted: Option<&[String]>, role: Role) -> Vec<(String, Arc<str>)> {
    parts
        .into_iter()
        .filter(|(name, _)| policy::part_open(role, name))
        .filter(|(name, _)| wanted.is_none_or(|wanted| wanted.iter().any(|want| want == name)))
        .map(|(name, value)| {
            let value = policy::part_for(role, &name, value);
            (name, value)
        })
        .collect()
}

/// An error the page's message gets, with its code (`commands::codes`), and the message's own
/// id when it had one a program can tie the error to.
fn error_message(code: Code, text: &str) -> String {
    serde_json::json!({"type": "error", "code": code.word(), "text": text}).to_string()
}

fn error_message_for(id: Option<&serde_json::Value>, code: Code, text: &str) -> String {
    let id = id.filter(|id| id.is_number() || id.as_str().is_some_and(|id| id.len() <= 64));
    match id {
        Some(id) => serde_json::json!({"type": "error", "id": id, "code": code.word(), "text": text}).to_string(),
        None => error_message(code, text),
    }
}

async fn say(socket: &mut WebSocket, message: Message) -> bool {
    matches!(tokio::time::timeout(WRITE_WITHIN, socket.send(message)).await, Ok(Ok(())))
}

/// Closes a page's connection, saying why, and waits a moment for the page to have heard it.
///
/// What the page still sends (its answer to a ping, mostly) is read and dropped until then: a
/// connection let go with something unread is cut off, not closed, and the page may lose the
/// reason with it. It would take that for a lost connection, and connect again by itself after
/// Disconnect at the computer. Whether the page said that it heard.
async fn close_with(socket: &mut WebSocket, code: u16, reason: &str) -> bool {
    let mut heard = false;
    let frame = CloseFrame { code, reason: reason.into() };
    let _ = tokio::time::timeout(CLOSE_WITHIN, async {
        if socket.send(Message::Close(Some(frame))).await.is_ok() {
            while let Some(Ok(message)) = socket.recv().await {
                // It says the same code back; a page that closed by itself says its own.
                heard |= matches!(message, Message::Close(Some(said)) if said.code == code);
            }
        }
    })
    .await;
    heard
}

/// A rolling second of commands requiring a full state publish for one page.
#[derive(Default)]
struct ExpectLimit(VecDeque<Instant>);

impl ExpectLimit {
    fn take(&mut self, now: Instant) -> bool {
        while self.0.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1)) {
            self.0.pop_front();
        }
        if self.0.len() >= 10 {
            return false;
        }
        self.0.push_back(now);
        true
    }
}

/// Which version of the state a page has received, not only been sent: after each change of what
/// is on screen it is sent a WebSocket ping, which every browser and WebSocket library answers by
/// itself, in its turn. A command that comes before the answer was sent before the page had the
/// change, or as good as. So pages need send nothing for it, and an older one has it too.
///
/// The ping is always empty. Older Chrome (133, of early 2025, still does) writes a ping's bytes
/// over the end of the message before it when the two reach it cut apart there, and the page
/// can't read that message. So the version isn't in the ping: one ping at a time is on its way,
/// and what was sent before it is noted here.
///
/// The live preview's pictures go by the same ping: one goes behind each picture, and the next
/// picture waits for the answer. A picture counted as sent once it was written waits in the
/// computer's own network queue, where nothing can go past it: on a slow line a playing video
/// filled that queue, and the answer to a tap came seconds later.
#[derive(Default)]
struct Seen {
    version: Option<u64>,
    /// The ping on its way, by the version sent before it.
    asked: Option<u64>,
    /// Since when an answer has been waited for.
    waiting: Option<Instant>,
    /// It has answered on this connection.
    answers: bool,
    /// Ask what it has: a change of what is on screen went out, or a heartbeat is due. It stays
    /// until the ping on its way is answered.
    ask: bool,
    /// Until when the live preview's next picture waits for the answer to the ping on its way
    /// ([`PICTURE_WAITS`]); `None` when it may go.
    ///
    /// One ping serves pictures and changes alike, so while a video plays one is nearly always on
    /// its way, and a change that comes meanwhile is asked about only after its answer. The page
    /// then counts as behind for up to one round trip more. At worst a Next aimed on purpose at the
    /// item just left, within that time, goes on from what is on screen: the safe side.
    picture_waits: Option<Instant>,
}

impl Seen {
    /// The ping to send after `version`, if one is called for and none is on its way.
    fn ping(&mut self, version: Option<u64>) -> Option<Message> {
        let version = version.filter(|_| self.ask)?;
        self.waiting.get_or_insert_with(Instant::now);
        if self.asked.is_some() {
            return None;
        }
        self.ask = false;
        self.asked = Some(version);
        self.picture_waits = Some(Instant::now() + PICTURE_WAITS);
        Some(Message::Ping(Bytes::new()))
    }

    /// A picture of the live preview went out: the ping to send right behind it. None when one is
    /// still unanswered (the picture went all the same, after [`PICTURE_WAITS`]).
    fn picture_sent(&mut self, version: Option<u64>) -> Option<Message> {
        self.ask = true;
        self.picture_waits = Some(Instant::now() + PICTURE_WAITS);
        self.ping(version)
    }

    /// An answer. One with bytes in it answers no ping of ours.
    fn pong(&mut self, said: &[u8]) {
        if !said.is_empty() {
            return;
        }
        let Some(version) = self.asked.take() else { return };
        self.picture_waits = None;
        self.version = Some(version);
        self.answers = true;
        self.waiting = self.ask.then(Instant::now);
    }

    /// The version the page has now; `None` when it has never answered, and what it has is
    /// anyone's guess. One that has, and leaves a ping unanswered however long, is behind: a phone
    /// that slept, or lost its signal for a while (it is let go after [`SILENT_FOR`]).
    fn now(&self) -> Option<u64> {
        self.version.filter(|_| self.answers || self.waiting.is_none_or(|since| since.elapsed() < SEEN_WITHIN))
    }
}

/// What a page has said it wants, between its messages.
struct PageState {
    epoch: String,
    version: Option<u64>,
    /// The parts it subscribed to (`None`: all of them) and the events (none until it asks).
    parts: Option<Vec<String>>,
    events: crate::showstate::Patterns,
    /// The last event it has been sent, or that came before its snapshot.
    seq: u64,
    /// Events after `seq` are to be sent now (it resumed, or subscribed).
    events_due: bool,
    seen: Seen,
    bucket: Bucket,
    /// What takes something off the screens, counted apart ([`is_clear`]).
    clear_bucket: Bucket,
    expects: ExpectLimit,
    waiting: Arc<Semaphore>,
    /// When its device was last noted as seen ([`SEEN_EVERY`]).
    noted: Instant,
    /// The commands waiting that take something off the screens ([`is_clear`]).
    clears: Arc<Semaphore>,
}

/// One page's connection: its messages in, the state's changes, replies and preview pictures
/// out, and a heartbeat.
async fn page(shared: Arc<Shared>, mut socket: WebSocket, caller: Caller) {
    let kick = Arc::new(Kick::default());
    let Some(mut registered) = register(&shared, &caller, kick.clone()) else {
        let (code, reason) = if shared.remembered(&caller.device) {
            (close::FULL, "Too many pages are connected.")
        } else {
            (close::SIGNED_OUT, "Signed out.")
        };
        close_with(&mut socket, code, reason).await;
        return;
    };
    let mut changes = shared.engine.versions();
    let mut frames = shared.preview_frame.subscribe();
    let mut closing = shared.closing.subscribe();
    let (replies_tx, mut replies) = mpsc::channel::<String>(32);
    let mut seqs = shared.engine.seqs();
    let mut state = PageState {
        epoch: String::new(),
        version: None,
        parts: None,
        events: crate::showstate::Patterns::default(),
        seq: shared.engine.seq(),
        events_due: false,
        seen: Seen::default(),
        bucket: Bucket::new(COMMANDS_A_SECOND, COMMANDS_A_SECOND * 2.0),
        clear_bucket: Bucket::new(COMMANDS_A_SECOND, COMMANDS_A_SECOND * 2.0),
        expects: ExpectLimit::default(),
        waiting: Arc::new(Semaphore::new(MOST_WAITING_COMMANDS)),
        // Seen as it connected (the WebSocket's own request).
        noted: Instant::now(),
        clears: Arc::new(Semaphore::new(MOST_WAITING_COMMANDS)),
    };
    let started = Instant::now();
    let mut heard = Instant::now();
    let mut beat = tokio::time::interval(BEAT_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    beat.tick().await;
    let hello_check = tokio::time::sleep(HELLO_WITHIN);
    tokio::pin!(hello_check);
    loop {
        tokio::select! {
            _ = kick.notify.notified() => break,
            _ = closing.changed() => {
                close_with(&mut socket, close::SWITCHED_OFF, "Remote Control was switched off.").await;
                break;
            }
            message = socket.recv() => {
                let message = match message {
                    Some(Ok(message)) => message,
                    Some(Err(error)) => {
                        // A message past `max_message_size`/`max_frame_size` is tungstenite's
                        // `Error::Capacity`. Axum gives the error only boxed (`axum::Error`), and
                        // telling the variant by its type would take tungstenite as a dependency
                        // of its own, so it is told by its words ("Space limit exceeded: Message
                        // too long: …"). `audit_a5_…` fails if a new tungstenite changes them.
                        if error.to_string().starts_with("Space limit exceeded:") {
                            close_with(&mut socket, 1009, "Too long.").await;
                            // Nothing more can be read after this error, so the rest of the
                            // message would cut the connection off before the page has heard why.
                            // Its place is free meanwhile.
                            drop(registered);
                            tokio::time::sleep(CLOSE_WITHIN).await;
                        }
                        break;
                    }
                    None => break,
                };
                heard = Instant::now();
                match message {
                    Message::Text(text) => {
                        let watched = registered.watching;
                        let out = take_message(&shared, &caller, &mut state, &mut registered, &replies_tx, text.as_str()).await;
                        if let Some(out) = out
                            && !say(&mut socket, Message::text(out)).await
                        {
                            break;
                        }
                        if let Some(ping) = state.seen.ping(state.version)
                            && !say(&mut socket, ping).await
                        {
                            break;
                        }
                        // A page that starts watching is sent the picture there is now (another
                        // page may have been watching a still slide, so none new is coming).
                        if !watched && registered.watching {
                            frames.mark_changed();
                        }
                        if std::mem::take(&mut state.events_due) {
                            seqs.mark_changed();
                        }
                    }
                    Message::Binary(_) => {
                        // Counted as any message is; past the limit, not even answered.
                        if state.bucket.take()
                            && !say(&mut socket, Message::text(error_message(Code::BadRequest, shared.said(|| t("remote.error.binary", "Send messages as text (JSON)."))))).await
                        {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    Message::Pong(said) => {
                        state.seen.pong(&said);
                        // What went out while that one was on its way.
                        if let Some(ping) = state.seen.ping(state.version)
                            && !say(&mut socket, ping).await
                        {
                            break;
                        }
                    }
                    Message::Ping(_) => {}
                }
            }
            Some(reply) = replies.recv() => {
                if !say(&mut socket, Message::text(reply)).await {
                    break;
                }
            }
            changed = changes.changed(), if state.version.is_some() => {
                if changed.is_err() {
                    break;
                }
                if !shared.remembered(&caller.device) {
                    close_with(&mut socket, close::SIGNED_OUT, "Signed out.").await;
                    break;
                }
                let here = shared.here();
                let seq = shared.engine.seq();
                let out = {
                    let hub = shared.engine.hub();
                    let had = state.version.unwrap_or(0);
                    let out = match hub.since(&state.epoch, had).map(|parts| only_wanted(parts, state.parts.as_deref(), caller.role)) {
                        Some(parts) if parts.is_empty() => None,
                        Some(parts) => {
                            state.seen.ask |= parts.iter().any(|(name, _)| name == "live");
                            Some(change_message(hub.version(), &parts))
                        }
                        None => {
                            state.seen.ask = true;
                            state.seq = seq;
                            Some(snapshot_message(&hub, &caller, &here, state.parts.as_deref(), seq))
                        }
                    };
                    state.version = Some(hub.version());
                    state.epoch = hub.epoch().to_owned();
                    out
                };
                if let Some(out) = out
                    && !say(&mut socket, Message::text(out)).await
                {
                    break;
                }
                if let Some(ping) = state.seen.ping(state.version)
                    && !say(&mut socket, ping).await
                {
                    break;
                }
            }
            changed = seqs.changed(), if state.version.is_some() => {
                if changed.is_err() {
                    break;
                }
                // Events it hasn't asked for move it on all the same.
                if state.events.is_empty() {
                    state.seq = shared.engine.seq();
                    continue;
                }
                // Events are checked as changes are: a device forgotten is sent none.
                if !shared.remembered(&caller.device) {
                    close_with(&mut socket, close::SIGNED_OUT, "Signed out.").await;
                    break;
                }
                let out = match shared.engine.events_since(state.seq) {
                    Some(events) => {
                        state.seq = events.last().map_or(state.seq, |event| event.seq);
                        // Only the events its role is sent (`policy::event_open`).
                        events
                            .into_iter()
                            .filter(|event| state.events.matches(&event.name) && policy::event_open(caller.role, &event.name))
                            .map(|event| event.json.to_string())
                            .collect()
                    }
                    // More came than are kept since it was last sent one: it starts again from
                    // a snapshot.
                    None => {
                        let here = shared.here();
                        let seq = shared.engine.seq();
                        let hub = shared.engine.hub();
                        state.seq = seq;
                        state.seen.ask = true;
                        state.version = Some(hub.version());
                        state.epoch = hub.epoch().to_owned();
                        vec![snapshot_message(&hub, &caller, &here, state.parts.as_deref(), seq)]
                    }
                };
                let mut gone = false;
                for out in out {
                    if !say(&mut socket, Message::text(out)).await {
                        gone = true;
                        break;
                    }
                }
                if gone {
                    break;
                }
                if let Some(ping) = state.seen.ping(state.version)
                    && !say(&mut socket, ping).await
                {
                    break;
                }
            }
            // One picture at a time ([`Seen`]), and an answer that is ready goes first. Only the
            // newest picture waits (`preview_frame`).
            changed = frames.changed(), if registered.watching && state.seen.picture_waits.is_none() && replies.is_empty() => {
                if changed.is_err() {
                    break;
                }
                if !shared.remembered(&caller.device) {
                    close_with(&mut socket, close::SIGNED_OUT, "Signed out.").await;
                    break;
                }
                let frame = frames.borrow_and_update().clone();
                if let Some(frame) = frame {
                    if !say(&mut socket, Message::Binary(frame)).await {
                        break;
                    }
                    if let Some(ping) = state.seen.picture_sent(state.version)
                        && !say(&mut socket, ping).await
                    {
                        break;
                    }
                }
            }
            _ = tokio::time::sleep_until(state.seen.picture_waits.unwrap_or_else(Instant::now).into()), if state.seen.picture_waits.is_some() => {
                state.seen.picture_waits = None;
            }
            _ = &mut hello_check, if state.version.is_none() => {
                close_with(&mut socket, close::TOO_SLOW, "Say hello first.").await;
                break;
            }
            _ = beat.tick() => {
                if heard.elapsed() > SILENT_FOR {
                    close_with(&mut socket, close::TOO_SLOW, "Nothing heard for too long.").await;
                    break;
                }
                let beat = format!("{{\"type\":\"beat\",\"now\":{}}}", now_ms());
                if !say(&mut socket, Message::text(beat)).await {
                    break;
                }
                state.seen.ask = true;
                if let Some(ping) = state.seen.ping(state.version)
                    && !say(&mut socket, ping).await
                {
                    break;
                }
            }
        }
    }
    // Here, not where it is noticed: a write that was stuck and given up ends the loop too, and a
    // page disconnected meanwhile would connect again by itself.
    let code = kick.code.load(Ordering::Acquire);
    if code != 0 {
        let reason = match code {
            close::SIGNED_OUT => "Signed out.",
            close::TAKEN_OVER => "Another phone joined the room.",
            close::RELEASED => "The room was let go at the computer.",
            close::REPLACED => "This page connected again.",
            _ => "Disconnected at the computer.",
        };
        if close_with(&mut socket, code, reason).await && code == close::DISCONNECTED {
            shared.told(caller.client);
        }
    }
    let _ = started;
}

/// Takes the parts and events a page asks for (in its hello or a subscribe), leaving what it
/// doesn't name as it was; what to answer when it can't be read.
fn take_subscription(shared: &Shared, state: &mut PageState, message: &serde_json::Value) -> Option<String> {
    let parts = message.get("parts").map(crate::showstate::read_parts);
    let events = message.get("events").map(crate::showstate::Patterns::read);
    if matches!(parts, Some(None)) || matches!(events, Some(None)) {
        return Some(error_message(Code::BadRequest, shared.said(|| {
            t(
                "remote.error.subscribe",
                "Parts are a list of up to 32 part names, and events a list of up to 32 event names or families such as slide.*.",
            )
        })));
    }
    if let Some(Some(parts)) = parts {
        state.parts = Some(parts);
    }
    if let Some(Some(events)) = events {
        state.events = events;
    }
    None
}

fn parse_expect(value: &serde_json::Value) -> Option<Expect> {
    let object = value.as_object()?;
    let version = object.get("version")?.as_u64()?;
    let parts = object.get("parts")?.as_array()?;
    if parts.len() > 16 {
        return None;
    }
    let parts = parts
        .iter()
        .map(|name| name.as_str().filter(|name| name.len() <= 32).map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let epoch = object.get("epoch").and_then(serde_json::Value::as_str).map(str::to_owned);
    Some(Expect { version, epoch, parts })
}

/// A page's command as its words: `args`, a list of at most 64 words, or the structured form,
/// `cmd` (a command's id) with `params`, turned into the row's words as a page gives it
/// (`commands::structured`): a file or a secret is refused before it is put in any words. In the
/// page's language: called inside `Shared::said`.
fn page_words(message: &serde_json::Value) -> Result<Vec<String>, Reply> {
    use crate::commands::structured::{self, Giver};
    let given = |key: &str| message.get(key).filter(|value| !value.is_null());
    match (given("cmd"), given("args"), given("params")) {
        (Some(_), Some(_), _) => Err(Reply::refused(
            Code::BadRequest,
            t("control.structured.both", "A command is given as args or as cmd, not both."),
        )),
        (Some(cmd), None, params) => {
            let Some(cmd) = cmd.as_str() else {
                return Err(Reply::refused(
                    Code::BadRequest,
                    t("control.structured.params_alone", "params go with cmd, a command's id."),
                ));
            };
            structured::words_of(cmd, params, Giver::Page).map(|(_, words)| words).map_err(|refused| refused.reply())
        }
        (None, _, Some(_)) => Err(Reply::refused(
            Code::BadRequest,
            t("control.structured.params_alone", "params go with cmd, a command's id."),
        )),
        (None, args, None) => args
            .and_then(serde_json::Value::as_array)
            .and_then(|args| {
                (args.len() <= 64).then(|| args.iter().map(|arg| arg.as_str().map(str::to_owned)).collect())?
            })
            .ok_or_else(|| {
                Reply::refused(Code::BadRequest, t("remote.refused.args", "A command's args are a list of words."))
            }),
    }
}

/// Acts on one message from a page; what to send it back at once, if anything.
async fn take_message(
    shared: &Arc<Shared>,
    caller: &Caller,
    state: &mut PageState,
    registered: &mut Registered,
    replies: &mpsc::Sender<String>,
    text: &str,
) -> Option<String> {
    // When it came: what follows may wait, for the devices' list while it is written to a slow disk.
    let came = now_ms();
    // Every message counts, whatever it is, before anything else is done for it: a page sending
    // too many gets a refusal only for a command (with its id); anything else is not answered,
    // and nothing is locked. What takes something off the screens counts apart, by a limit of
    // its own: nothing else sent, by this page or another, keeps a Clear from the app.
    let message = serde_json::from_str::<serde_json::Value>(text);
    let clears = message.as_ref().is_ok_and(is_clear);
    let allowed = if clears { state.clear_bucket.take() } else { state.bucket.take() };
    let Ok(message) = message else {
        return allowed
            .then(|| error_message(Code::BadRequest, shared.said(|| t("remote.error.not_json", "That isn't JSON."))));
    };
    let kind = message.get("type").and_then(serde_json::Value::as_str);
    if !allowed {
        return match (kind, message.get("id")) {
            (Some("command"), Some(id)) if id.is_number() || id.as_str().is_some_and(|id| id.len() <= 64) => {
                let refused = shared.said(|| t("remote.refused.too_many", "Too many commands at once; slow down."));
                Some(reply_message(id, &Reply::refused(Code::RateLimited, refused)))
            }
            _ => None,
        };
    }
    match kind {
        Some("hello") => {
            // A device forgotten since it connected is told so, and closed.
            if !shared.remembered(&caller.device) {
                shared.sign_out(&caller.device);
                return Some(error_message(
                    Code::SignedOut,
                    shared.said(|| t("remote.error.signed_out", "This device has been signed out.")),
                ));
            }
            let called = message.get("page").and_then(serde_json::Value::as_str).filter(|page| page.len() <= 64);
            if called.is_some_and(|page| shared.is_called(registered.id, page)) {
                return None;
            }
            if let Some(on) = message.get("preview").and_then(serde_json::Value::as_bool) {
                registered.watch(on);
            }
            // What it wants may come with its hello, so a resume can send the events it missed.
            if let Some(refused) = take_subscription(shared, state, &message) {
                return Some(refused);
            }
            let anew = registered.read_only(state.parts.as_deref());
            // The app publishes the state as it is now, so the first snapshot is fresh; a hello
            // after that is answered from what was published (it is never more than a moment old,
            // but for a part nothing read).
            if state.version.is_none() || anew {
                let _ = tokio::time::timeout(Duration::from_secs(2), shared.backend.refresh()).await;
            }
            let resume = message.get("resume").and_then(|resume| {
                let seq = resume.get("seq").and_then(serde_json::Value::as_u64);
                Some((resume.get("epoch")?.as_str()?.to_owned(), resume.get("version")?.as_u64()?, seq))
            });
            let here = shared.here();
            let seq = shared.engine.seq();
            let hub = shared.engine.hub();
            // Its parts since the version it had; and the events since the seq it had, when it
            // says one, if they are all still kept (else it starts again from a snapshot).
            let has = resume.as_ref().map(|(_, version, _)| *version);
            let since = resume.and_then(|(epoch, version, had)| {
                let parts = hub.since(&epoch, version)?;
                match had {
                    Some(had) => shared.engine.events_since(had).map(|_| (parts, had)),
                    None => Some((parts, seq)),
                }
            });
            let out = match since {
                Some((parts, had)) => {
                    // It says itself what it has: a press sent again at once counts from there.
                    state.seen.version = has;
                    state.seq = had;
                    state.events_due = had < seq;
                    change_message(hub.version(), &only_wanted(parts, state.parts.as_deref(), caller.role))
                }
                None => {
                    state.seen.version = None;
                    state.seq = seq;
                    snapshot_message(&hub, caller, &here, state.parts.as_deref(), seq)
                }
            };
            state.seen.ask = true;
            state.version = Some(hub.version());
            state.epoch = hub.epoch().to_owned();
            Some(out)
        }
        // Whether the connection lives: answered here, however busy the app is.
        Some("beat") => {
            let mut beat = serde_json::json!({"type": "beat", "now": now_ms()});
            if let Some(id) = message.get("id").filter(|id| id.is_number()) {
                beat["id"] = id.clone();
            }
            Some(beat.to_string())
        }
        Some("preview") => {
            registered.watch(message.get("on").and_then(serde_json::Value::as_bool).unwrap_or(false));
            None
        }
        Some("subscribe") => {
            if let Some(refused) = take_subscription(shared, state, &message) {
                return Some(refused);
            }
            let anew = registered.read_only(state.parts.as_deref());
            // After its hello, it is sent the state again as it now asks for it, and the events
            // from now on.
            state.version?;
            if anew {
                let _ = tokio::time::timeout(Duration::from_secs(2), shared.backend.refresh()).await;
            }
            let here = shared.here();
            let seq = shared.engine.seq();
            let hub = shared.engine.hub();
            state.seq = seq;
            state.version = Some(hub.version());
            state.epoch = hub.epoch().to_owned();
            Some(snapshot_message(&hub, caller, &here, state.parts.as_deref(), seq))
        }
        Some("command") => {
            let id = message.get("id").cloned().unwrap_or(serde_json::Value::Null);
            let id_ok = match &id {
                serde_json::Value::Number(_) => true,
                serde_json::Value::String(id) => id.len() <= 64,
                _ => false,
            };
            if !id_ok {
                return Some(error_message(
                    Code::BadRequest,
                    shared.said(|| t("remote.error.no_id", "A command needs an id: a number, or a short word.")),
                ));
            }
            let refused = |code: Code, words: &'static str| reply_message(&id, &Reply::refused(code, words));
            // Its words, typed or in the structured form; and whether it is only a dry run.
            let args = match shared.said(|| page_words(&message)) {
                Ok(args) => args,
                Err(reply) => return Some(reply_message(&id, &reply)),
            };
            let dry_run = match message.get("dry_run") {
                None | Some(serde_json::Value::Null) => false,
                Some(serde_json::Value::Bool(dry_run)) => *dry_run,
                Some(_) => {
                    return Some(refused(
                        Code::BadRequest,
                        shared.said(|| t("control.structured.dry_run", "dry_run is true or false.")),
                    ));
                }
            };
            // The device is still remembered (it is closed as soon as it is forgotten; this is
            // the check at the moment it counts).
            if !shared.remembered(&caller.device) {
                shared.sign_out(&caller.device);
                return Some(refused(
                    Code::SignedOut,
                    shared.said(|| t("remote.error.signed_out", "This device has been signed out.")),
                ));
            }
            // A device sending commands is in use: noted as seen, at most once a minute a page,
            // so the room phone running the room is never forgotten as unused.
            if state.noted.elapsed() >= SEEN_EVERY {
                state.noted = Instant::now();
                shared.seen(&caller.device, caller.ip);
            }
            let room_box = shared.is_room_box();
            if let Some((code, refusal)) =
                shared.said(|| policy::refusal_here(caller.role, caller.via, room_box, &args))
            {
                return Some(reply_message(&id, &Reply::refused(code, refusal)));
            }
            // Its age is what it was as it came, never once the app gets to it: a busy app is no
            // reason to refuse a press that came in time.
            if let Some(late) = too_late(&message, came) {
                shared
                    .backend
                    .log(&format!("a command came {} ms after it was pressed: not carried out", late.as_millis()));
                let words = shared.said(|| t("remote.refused.too_late", "That came too late, so nothing changed."));
                return Some(late_message(&id, words, now_ms()));
            }
            let expect = match message.get("expect") {
                None => None,
                Some(_) if caller.role == Role::Buttons => {
                    return Some(refused(
                        Code::RefusedRole,
                        shared.said(|| {
                            t("remote.refused.buttons_expect", "A device paired to run the show can't use expect.")
                        }),
                    ));
                }
                // Nothing it may send changes anything, so it has nothing to expect.
                Some(_) if caller.role == Role::Read => {
                    return Some(refused(
                        Code::RefusedRole,
                        shared.said(|| t("remote.refused.read_expect", "A device paired to read can't use expect.")),
                    ));
                }
                Some(value) => {
                    let Some(expect) = parse_expect(value) else {
                        return Some(refused(Code::BadRequest, shared.said(|| {
                            t(
                                "remote.refused.expect",
                                "A command's expect needs a version and a list of up to 16 part names, each at most 32 bytes.",
                            )
                        })));
                    };
                    // A part its role is never sent is one the app doesn't have, for this page: no
                    // refusal tells it when that part last changed.
                    if let Some(part) = expect.parts.iter().find(|part| !policy::part_open(caller.role, part)) {
                        let words = shared.said(|| {
                            tf(
                                "remote.refused.unknown_part",
                                "This page asked about a part SoftPresenter doesn't have: {part}.",
                                &[("part", part)],
                            )
                        });
                        return Some(reply_message(&id, &Reply::refused(Code::BadRequest, words)));
                    }
                    Some(expect)
                }
            };
            if expect.is_some() && !state.expects.take(Instant::now()) {
                return Some(refused(
                    Code::RateLimited,
                    shared.said(|| t("remote.refused.too_many", "Too many commands at once; slow down.")),
                ));
            }
            let ask = message.get("ask").and_then(serde_json::Value::as_str).map(str::to_owned);
            // What the change depends on, each thing with the revision it was read at; checked
            // by the app, where the things are (`control::revs`).
            let if_rev = message.get("if_rev").cloned();
            if let Some(Err(shape)) = if_rev.as_ref().map(crate::control::revs::if_rev_of) {
                return Some(reply_message(&id, &Reply::refused(Code::BadRequest, shape)));
            }
            // Every page's commands together are counted too: the app carries each out. (Not what
            // takes something off the screens: its places below are few enough.)
            if !clears && !shared.commands.lock().is_ok_and(|mut all| all.take()) {
                return Some(refused(
                    Code::Busy,
                    shared.said(|| {
                        t(
                            "remote.refused.busy",
                            "Remote Control is busy with other pages' commands; try again in a moment.",
                        )
                    }),
                ));
            }
            let places = if clears { &state.clears } else { &state.waiting };
            let Ok(permit) = places.clone().try_acquire_owned() else {
                return Some(refused(
                    Code::Busy,
                    shared.said(|| t("remote.refused.waiting", "Still busy with the commands before; try again.")),
                ));
            };
            let caller = Caller { seen: state.seen.now(), ..caller.clone() };
            let answer = shared.backend.command(caller, args, expect, if_rev, ask, dry_run);
            let replies = replies.clone();
            let late = shared.said(|| t("remote.refused.late", "SoftPresenter did not answer in time."));
            tokio::spawn(async move {
                let reply = match tokio::time::timeout(ANSWER_WITHIN, answer).await {
                    Ok(Ok(reply)) => reply,
                    _ => Reply::refused(Code::Timeout, late),
                };
                let _ = replies.send(reply_message(&id, &reply)).await;
                drop(permit);
            });
            None
        }
        _ => Some(error_message_for(
            message.get("id"),
            Code::BadRequest,
            shared.said(|| t("remote.error.unknown", "Unknown message: send hello, command or preview.")),
        )),
    }
}

mod api;
pub mod overlays;
mod room;
#[cfg(test)]
mod tests;
pub mod upload;
