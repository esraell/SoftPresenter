//! The Remote Control server: HTTPS and one WebSocket a page, on a thread of its own with a small
//! tokio runtime of its own, running only while Remote Control is switched on. Switching it off
//! ends the runtime: the port is let go and every connection closes.
//!
//! It never touches the windows or the screens. Everything it asks of the app goes through the
//! [`Backend`] (in the app, the event loop's proxy: a command is carried out on the main thread
//! by the same handler `sp` reaches, and its reply comes back), and the state it sends is what
//! the app publishes into the [`Hub`].
//!
//! What every request goes through, in order:
//! 1. Connections: at most [`MOST_CONNECTIONS`], [`MOST_FROM_ONE_ADDRESS`] from one address; the
//!    TLS handshake must finish within [`HANDSHAKE_WITHIN`]; HTTP/1.1 only (no h2), headers within
//!    [`HEADERS_WITHIN`] and [`MOST_HEADER_BYTES`]; a connection lasts [`LONGEST_CONNECTION`] (a
//!    WebSocket, once upgraded, lives on its own).
//! 2. `Host` must be the address the connection came in on, with the port (or `localhost` on
//!    this computer): a page from another site that got its name pointed here (DNS rebinding)
//!    is refused.
//! 3. A device token (the cookie given at sign-in, or the token a program was given when it
//!    paired, which it sends as that cookie) for everything but the sign-in page, its script,
//!    the style sheet and the pairing itself. A page's WebSocket runs in its device's role:
//!    Control for one signed in with the password, the role chosen at the computer for a program.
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
/// Slide pictures being drawn for pages at once, and the bytes of them kept.
pub const MOST_DRAWING: usize = 2;
pub const THUMB_CACHE_BYTES: usize = 24 * 1024 * 1024;
/// Slide pictures kept at once, whatever their size.
pub const MOST_THUMBS_KEPT: usize = 4096;

/// The cookie a remembered device carries. `__Host-` makes browsers insist on Secure, path /
/// and no domain.
pub const COOKIE: &str = "__Host-sp_device";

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
    /// The version of the state its page had when it sent this command, as far as is known.
    pub seen: Option<u64>,
}

/// What the server asks of the app. Each answer comes back on its channel; none blocks.
pub trait Backend: Send + Sync + 'static {
    /// Carries a command out as `sp`'s are, and replies.
    fn command(
        &self,
        caller: Caller,
        args: Vec<String>,
        expect: Option<Expect>,
        ask: Option<String>,
    ) -> oneshot::Receiver<Reply>;
    /// Draws a slide (by id, in a theme version or the usual look) as the window's thumbnails
    /// are drawn, but only when `look` is the look it has now: the app compares first, so an
    /// address with a made-up look draws nothing.
    fn thumb(&self, slide: Uuid, version: Option<Uuid>, look: String) -> oneshot::Receiver<Thumbed>;
    /// Publishes the state now (a page has just connected); answers once it has.
    fn refresh(&self) -> oneshot::Receiver<()>;
    /// A page connected or went: Settings and the status line show how many.
    fn pages_changed(&self);
    /// A line for the app's log.
    fn log(&self, line: &str);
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
    hub: Mutex<Hub>,
    hub_tx: watch::Sender<u64>,
    pages: Mutex<Vec<Connected>>,
    /// Pages disconnected at the computer that may not have heard it (their network was silent), by
    /// device and what the page calls itself: each is told when it connects again by itself. Locked
    /// after `pages`.
    disconnected: Mutex<VecDeque<(String, String, Instant)>>,
    page_count: AtomicUsize,
    next_page: AtomicU64,
    guard: Mutex<auth::Guard>,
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
}

impl Shared {
    pub fn new(store: Arc<Mutex<auth::Store>>, backend: Box<dyn Backend>) -> Result<Arc<Shared>, String> {
        let epoch = auth::random_word(9)?;
        Ok(Arc::new(Shared {
            store,
            hub: Mutex::new(Hub::new(epoch)),
            hub_tx: watch::channel(0).0,
            pages: Mutex::new(Vec::new()),
            disconnected: Mutex::new(VecDeque::new()),
            page_count: AtomicUsize::new(0),
            next_page: AtomicU64::new(1),
            guard: Mutex::new(auth::Guard::default()),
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
            versions: Mutex::new(std::collections::HashSet::new()),
            local_name: Mutex::new(None),
            language: AtomicU8::new(0),
            pairing: Mutex::new(None),
        }))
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

    /// Words the server says to a page (a sign-in answer, a refusal, an error), made in the
    /// app's language.
    fn said<R>(&self, words: impl FnOnce() -> R) -> R {
        crate::i18n::with_language(self.language(), words)
    }

    /// Takes the state as it is now (from the app's main thread); pages are sent what changed.
    /// The new version, when anything changed.
    pub fn publish<'a>(&self, parts: impl IntoIterator<Item = (&'a str, String)>) -> Option<u64> {
        let version = {
            let mut hub = self.hub.lock().ok()?;
            if !hub.publish(parts) {
                return None;
            }
            hub.version()
        };
        self.hub_tx.send_replace(version);
        Some(version)
    }

    /// The version of the state published last.
    pub fn version(&self) -> Option<u64> {
        self.hub.lock().ok().map(|hub| hub.version())
    }

    /// Checks against the state published by the app's main thread.
    pub fn check_expect(&self, expect: &Expect) -> Expectation {
        match self.hub.lock() {
            Ok(hub) => hub.check(expect),
            Err(_) => Expectation::Moved(expect.parts.clone()),
        }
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
        // A page whose network was silent has connected again before its old connection is given up,
        // and is listed twice meanwhile: both go, whichever was pressed.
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
    fn is_called(&self, id: u64, name: &str) -> bool {
        let known = self.pages.lock().is_ok_and(|mut pages| {
            let Some(connected) = pages.iter_mut().find(|c| c.page.id == id) else { return false };
            connected.called = Some(name.to_owned());
            self.disconnected.lock().is_ok_and(|mut gone| {
                gone.retain(|(_, _, since)| since.elapsed() < DISCONNECTED_FOR);
                gone.iter().any(|(device, called, _)| *device == connected.page.device && called == name)
            })
        });
        if known {
            self.disconnect(id);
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
    }

    /// Closes every connection, every device having been forgotten, and the pairing open. A
    /// program whose code was right a moment before, still waiting to be kept, is refused then
    /// (the store counts every time all devices are forgotten, and its pairing noted the count
    /// when it opened): a code read out before a new password or Forget All lets no program in
    /// after it.
    pub fn sign_out_all(&self) {
        self.close_pairing();
        self.kick_where(|_| true, close::SIGNED_OUT);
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

    /// Wrong passwords and pairing codes in the last hour (the guard counts them together), for
    /// Settings and the status line.
    pub fn wrong_passwords_lately(&self) -> usize {
        self.guard.lock().map_or(0, |guard| guard.wrong_lately(Instant::now()))
    }

    /// Whether a device is still remembered (a page signed in with the password, or a program
    /// paired).
    fn remembered(&self, device: &str) -> bool {
        self.store.lock().is_ok_and(|store| store.remembers(device))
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
    fn try_pairing(&self, typed: &str, ip: IpAddr, now: Instant) -> auth::PairTry {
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
    if (1..1024).contains(&config.port) {
        return Err("Choose a port from 1024 up.".to_owned());
    }
    let listener = std::net::TcpListener::bind((config.bind, config.port)).map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse => format!("Port {} is in use by another program; choose another.", config.port),
        _ => format!("Could not listen on port {}: {e}", config.port),
    })?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    let tls = tls_config(&config.cert)?;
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

/// TLS 1.2 and 1.3 as rustls has them (ring), HTTP/1.1 only.
fn tls_config(cert: &super::cert::Cert) -> Result<Arc<rustls::ServerConfig>, String> {
    let mut config =
        rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(cert.chain.clone(), cert.key.clone_key())
            .map_err(|e| format!("The certificate can't be used: {e}"))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// Where a request came in: the address the page reached, and the page's own.
#[derive(Clone, Copy, Debug)]
struct Conn {
    local: SocketAddr,
    peer: SocketAddr,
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
            let service = hyper::service::service_fn(move |mut request: Request<hyper::body::Incoming>| {
                request.extensions_mut().insert(conn);
                tower::ServiceExt::oneshot(router.clone(), request)
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(HEADERS_WITHIN)
                .max_buf_size(MOST_HEADER_BYTES.max(8192))
                .max_headers(64)
                .keep_alive(true);
            let serving = http.serve_connection(hyper_util::rt::TokioIo::new(stream), service).with_upgrades();
            let _ = tokio::time::timeout(LONGEST_CONNECTION, serving).await;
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
        .route("/api/ws", any(socket))
        .route("/thumb/{slide}/{version}/{file}", any(thumb))
        .fallback(not_found)
        .with_state(shared)
}

/// What the checks found out about a request that passed them.
struct Gate {
    host: String,
    ip: IpAddr,
    /// The device signed in or paired, by id, name and role, when the request carried a token
    /// that is one.
    device: Option<(String, String, Role)>,
}

/// Checks a request's `Host` against the address its connection came in on, and reads its
/// device token. `Err` is the answer to send instead.
fn gate(shared: &Shared, parts: &Parts) -> Result<Gate, Box<Response<Body>>> {
    let Some(conn) = parts.extensions.get::<Conn>().copied() else {
        return Err(Box::new(plain(StatusCode::INTERNAL_SERVER_ERROR, "", "Something went wrong.")));
    };
    let host = parts.headers.get(header::HOST).and_then(|value| value.to_str().ok()).unwrap_or("");
    let named = shared.local_name.lock().ok().and_then(|name| name.clone());
    if !host_allowed(host, conn.local)
        && !named.is_some_and(|name| host.eq_ignore_ascii_case(&format!("{name}:{}", conn.local.port())))
    {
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
    let host = host.to_ascii_lowercase();
    let ip = conn.peer.ip();
    let mut save = false;
    let device = cookie(parts).and_then(|token| {
        let mut store = shared.store.lock().ok()?;
        let device = store.device_of(&token).map(|d| (d.id.clone(), d.name.clone(), d.role))?;
        store.seen(&device.0, ip);
        save = store.seen_due();
        Some(device)
    });
    // When devices were last seen is written at most once a minute, on a thread for such work.
    if save {
        let store = shared.store.clone();
        tokio::task::spawn_blocking(move || {
            if let Ok(mut store) = store.lock() {
                store.save_seen();
            }
        });
    }
    Ok(Gate { host, ip, device })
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

/// Whether a `Host` is the address a connection came in on, with the server's port: the
/// address as figures (IPv6 in brackets), or `localhost` on this computer.
pub(super) fn host_allowed(host: &str, local: SocketAddr) -> bool {
    let port = local.port();
    let ip = match local.ip() {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    };
    let figures = match ip {
        IpAddr::V4(v4) => format!("{v4}:{port}"),
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
    };
    host.eq_ignore_ascii_case(&figures) || (ip.is_loopback() && host.eq_ignore_ascii_case(&format!("localhost:{port}")))
}

/// Whether a request's `Origin` is this server's own page.
fn origin_allowed(parts: &Parts, host: &str) -> bool {
    parts
        .headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|origin| origin.eq_ignore_ascii_case(&format!("https://{host}")))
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

fn plain(status: StatusCode, host: &str, words: &str) -> Response<Body> {
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(words.to_owned()))
        .unwrap_or_default();
    finish(response, host)
}

fn allow(mut response: Response<Body>, methods: &'static str) -> Response<Body> {
    response.headers_mut().insert(header::ALLOW, HeaderValue::from_static(methods));
    response
}

fn not_allowed(host: &str, methods: &'static str, words: &str) -> Response<Body> {
    allow(plain(StatusCode::METHOD_NOT_ALLOWED, host, words), methods)
}

fn json(status: StatusCode, host: &str, value: serde_json::Value) -> Response<Body> {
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
        return if path == "/" {
            see_other(&gate.host, "/login")
        } else {
            plain(StatusCode::UNAUTHORIZED, &gate.host, "Sign in first.")
        };
    }
    if let Some(answer) = only_get(&parts, &gate.host) {
        return answer;
    }
    // In the app's language; the tag is the bytes sent, so a page cached in another language
    // is sent again.
    let (body, tag) = in_language(path, body, shared.language());
    let fresh = parts.headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) == Some(tag.as_str());
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "no-cache");
    let response = if fresh {
        builder.status(StatusCode::NOT_MODIFIED).body(Body::empty())
    } else {
        builder.body(Body::from(body))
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
            serde_json::json!({"ok": false, "text": shared.said(|| t("remote.signin.no_password", "No password is set: set one in Settings › Phone remote."))}),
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
    let agent = parts.headers.get(header::USER_AGENT).and_then(|value| value.to_str().ok()).unwrap_or("");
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
    let remembered = tokio::task::spawn_blocking(move || {
        let mut store = store.lock().map_err(|_| "busy".to_owned())?;
        // Now the password is known, so is whether it is long enough (Settings says if not).
        store.note_password_length(&verified, typed_chars);
        store.remember(&named, ip, &verified)
    })
    .await
    .unwrap_or_else(|_| Err("Could not remember the device.".to_owned()));
    match remembered {
        Ok((token, id)) => {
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
    let answer =
        json(StatusCode::TOO_MANY_REQUESTS, host, serde_json::json!({"ok": false, "text": text, "wait": seconds}));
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
    if parts.headers.contains_key(header::ORIGIN) && !origin_allowed(&parts, host) {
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
    let pass = match shared.try_pairing(&code, gate.ip, now) {
        auth::PairTry::Right(pass) => pass,
        auth::PairTry::Wrong { closed: true } => {
            let text = shared.said(|| {
                t("remote.pair.closed", "Too many wrong codes: the pairing has closed. Open it again in SoftPresenter.")
            });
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
    let Ok(Ok(permit)) = tokio::time::timeout(Duration::from_secs(10), shared.drawing.acquire()).await else {
        return with_retry_after(
            plain(StatusCode::SERVICE_UNAVAILABLE, host, "Busy; try again in a moment."),
            Duration::from_secs(2),
        );
    };
    let drawn =
        match tokio::time::timeout(Duration::from_secs(10), shared.backend.thumb(slide, version, look.clone())).await {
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
            Ok(Ok(Thumbed::Missing)) => return plain(StatusCode::NOT_FOUND, host, "No such slide."),
            _ => {
                return with_retry_after(
                    plain(StatusCode::SERVICE_UNAVAILABLE, host, "SoftPresenter did not answer in time."),
                    Duration::from_secs(2),
                );
            }
        };
    let read = drawn.read;
    let jpeg = tokio::task::spawn_blocking(move || read().and_then(|rgba| jpeg(&rgba, 82))).await.ok().flatten();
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
        let frame = tokio::task::spawn_blocking(move || read().and_then(|rgba| jpeg(&rgba, 72))).await.ok().flatten();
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
    if !origin_allowed(&parts, &host) {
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

/// A page's place among those connected, given back when it goes.
struct Registered {
    shared: Arc<Shared>,
    id: u64,
    watching: bool,
}

impl Registered {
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
    let registered = Registered { shared: shared.clone(), id: caller.client, watching: false };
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

/// Whether a command takes something off the screens. Those have places of their own among a
/// page's commands waiting for the app, so that a Clear isn't refused for what waits before it.
fn takes_off(args: &[String]) -> bool {
    let word = |n: usize| args.get(n).map(String::as_str);
    match word(0) {
        Some("clear") => true,
        Some("message" | "prop") => word(1) == Some("hide"),
        Some("stage") => word(1) == Some("message") && word(2) == Some("clear"),
        _ => false,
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

fn snapshot_message(hub: &Hub, caller: &Caller) -> String {
    let you = serde_json::json!({"client": caller.client, "device": caller.name, "role": caller.role.word()});
    format!(
        "{{\"type\":\"snapshot\",\"epoch\":{},\"version\":{},\"now\":{},\"you\":{},\"parts\":{}}}",
        serde_json::to_string(hub.epoch()).unwrap_or_default(),
        hub.version(),
        now_ms(),
        you,
        hub::parts_object(&hub.all())
    )
}

fn change_message(version: u64, parts: &[(String, Arc<str>)]) -> String {
    format!("{{\"type\":\"change\",\"version\":{version},\"now\":{},\"parts\":{}}}", now_ms(), hub::parts_object(parts))
}

fn error_message(text: &str) -> String {
    serde_json::json!({"type": "error", "text": text}).to_string()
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
        Some(Message::Ping(Bytes::new()))
    }

    /// An answer. One with bytes in it answers no ping of ours.
    fn pong(&mut self, said: &[u8]) {
        if !said.is_empty() {
            return;
        }
        let Some(version) = self.asked.take() else { return };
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
    seen: Seen,
    bucket: Bucket,
    expects: ExpectLimit,
    waiting: Arc<Semaphore>,
    /// The commands waiting that take something off the screens ([`takes_off`]).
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
    let mut changes = shared.hub_tx.subscribe();
    let mut frames = shared.preview_frame.subscribe();
    let mut closing = shared.closing.subscribe();
    let (replies_tx, mut replies) = mpsc::channel::<String>(32);
    let mut state = PageState {
        epoch: String::new(),
        version: None,
        seen: Seen::default(),
        bucket: Bucket::new(COMMANDS_A_SECOND, COMMANDS_A_SECOND * 2.0),
        expects: ExpectLimit::default(),
        waiting: Arc::new(Semaphore::new(MOST_WAITING_COMMANDS)),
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
                    }
                    Message::Binary(_) => {
                        // Counted as any message is; past the limit, not even answered.
                        if state.bucket.take()
                            && !say(&mut socket, Message::text(error_message(shared.said(|| t("remote.error.binary", "Send messages as text (JSON)."))))).await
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
                let out = {
                    let Ok(hub) = shared.hub.lock() else { break };
                    let had = state.version.unwrap_or(0);
                    let out = match hub.since(&state.epoch, had) {
                        Some(parts) if parts.is_empty() => None,
                        Some(parts) => {
                            state.seen.ask |= parts.iter().any(|(name, _)| name == "live");
                            Some(change_message(hub.version(), &parts))
                        }
                        None => {
                            state.seen.ask = true;
                            Some(snapshot_message(&hub, &caller))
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
            changed = frames.changed(), if registered.watching => {
                if changed.is_err() {
                    break;
                }
                if !shared.remembered(&caller.device) {
                    close_with(&mut socket, close::SIGNED_OUT, "Signed out.").await;
                    break;
                }
                let frame = frames.borrow_and_update().clone();
                if let Some(frame) = frame
                    && !say(&mut socket, Message::Binary(frame)).await
                {
                    break;
                }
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
        let reason = if code == close::SIGNED_OUT { "Signed out." } else { "Disconnected at the computer." };
        if close_with(&mut socket, code, reason).await && code == close::DISCONNECTED {
            shared.told(caller.client);
        }
    }
    let _ = started;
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
    // and nothing is locked.
    let allowed = state.bucket.take();
    let Ok(message) = serde_json::from_str::<serde_json::Value>(text) else {
        return allowed.then(|| error_message(shared.said(|| t("remote.error.not_json", "That isn't JSON."))));
    };
    let kind = message.get("type").and_then(serde_json::Value::as_str);
    if !allowed {
        return match (kind, message.get("id")) {
            (Some("command"), Some(id)) if id.is_number() || id.as_str().is_some_and(|id| id.len() <= 64) => {
                let refused = shared.said(|| t("remote.refused.too_many", "Too many commands at once; slow down."));
                Some(reply_message(id, &Reply::failed(refused)))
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
            // The app publishes the state as it is now, so the first snapshot is fresh; a hello
            // after that is answered from what was published (it is never more than a moment old).
            if state.version.is_none() {
                let _ = tokio::time::timeout(Duration::from_secs(2), shared.backend.refresh()).await;
            }
            let resume = message
                .get("resume")
                .and_then(|resume| Some((resume.get("epoch")?.as_str()?.to_owned(), resume.get("version")?.as_u64()?)));
            let hub = shared.hub.lock().ok()?;
            let had = resume.as_ref().map(|(_, version)| *version);
            let out = match resume.and_then(|(epoch, version)| hub.since(&epoch, version)) {
                Some(parts) => {
                    // It says itself what it has: a press sent again at once counts from there.
                    state.seen.version = had;
                    change_message(hub.version(), &parts)
                }
                None => {
                    state.seen.version = None;
                    snapshot_message(&hub, caller)
                }
            };
            state.seen.ask = true;
            state.version = Some(hub.version());
            state.epoch = hub.epoch().to_owned();
            Some(out)
        }
        Some("preview") => {
            registered.watch(message.get("on").and_then(serde_json::Value::as_bool).unwrap_or(false));
            None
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
                    shared.said(|| t("remote.error.no_id", "A command needs an id: a number, or a short word.")),
                ));
            }
            let args: Option<Vec<String>> =
                message.get("args").and_then(serde_json::Value::as_array).and_then(|args| {
                    (args.len() <= 64).then(|| args.iter().map(|arg| arg.as_str().map(str::to_owned)).collect())?
                });
            let refused = |words: &'static str| reply_message(&id, &Reply::failed(words));
            let Some(args) = args else {
                return Some(refused(
                    shared.said(|| t("remote.refused.args", "A command's args are a list of words.")),
                ));
            };
            // The device is still remembered (it is closed as soon as it is forgotten; this is
            // the check at the moment it counts).
            if !shared.remembered(&caller.device) {
                shared.sign_out(&caller.device);
                return Some(refused(shared.said(|| t("remote.error.signed_out", "This device has been signed out."))));
            }
            if let Some(refusal) = shared.said(|| policy::refusal(caller.role, &args)) {
                return Some(reply_message(&id, &Reply::failed(refusal)));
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
                    return Some(refused(shared.said(|| {
                        t("remote.refused.buttons_expect", "A device paired to run the show can't use expect.")
                    })));
                }
                Some(value) => {
                    let Some(expect) = parse_expect(value) else {
                        return Some(refused(shared.said(|| {
                            t(
                                "remote.refused.expect",
                                "A command's expect needs a version and a list of up to 16 part names, each at most 32 bytes.",
                            )
                        })));
                    };
                    Some(expect)
                }
            };
            if expect.is_some() && !state.expects.take(Instant::now()) {
                return Some(refused(
                    shared.said(|| t("remote.refused.too_many", "Too many commands at once; slow down.")),
                ));
            }
            let ask = message.get("ask").and_then(serde_json::Value::as_str).map(str::to_owned);
            // Every page's commands together are counted too: the app carries each out.
            if !shared.commands.lock().is_ok_and(|mut all| all.take()) {
                return Some(refused(shared.said(|| {
                    t(
                        "remote.refused.busy",
                        "Remote Control is busy with other pages' commands; try again in a moment.",
                    )
                })));
            }
            let places = if takes_off(&args) { &state.clears } else { &state.waiting };
            let Ok(permit) = places.clone().try_acquire_owned() else {
                return Some(refused(
                    shared.said(|| t("remote.refused.waiting", "Still busy with the commands before; try again.")),
                ));
            };
            let caller = Caller { seen: state.seen.now(), ..caller.clone() };
            let answer = shared.backend.command(caller, args, expect, ask);
            let replies = replies.clone();
            let late = shared.said(|| t("remote.refused.late", "SoftPresenter did not answer in time."));
            tokio::spawn(async move {
                let reply = match tokio::time::timeout(ANSWER_WITHIN, answer).await {
                    Ok(Ok(reply)) => reply,
                    _ => Reply::failed(late),
                };
                let _ = replies.send(reply_message(&id, &reply)).await;
                drop(permit);
            });
            None
        }
        _ => Some(error_message(
            shared.said(|| t("remote.error.unknown", "Unknown message: send hello, command or preview.")),
        )),
    }
}

#[cfg(test)]
mod tests;
