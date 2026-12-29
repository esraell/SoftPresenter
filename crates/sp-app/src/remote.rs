//! Remote Control: a web page any computer or tablet on the church's network can open to run the
//! show, served by the app itself over HTTPS while switched on in Settings › Remote Control.
//!
//! - `server`: the HTTPS and WebSocket server, on a thread and tokio runtime of its own.
//! - `auth`: the password (argon2id), the devices remembered, the guard against guessing.
//! - `cert`: the certificate made on this computer, and its fingerprint.
//! - `policy`: which of `sp`'s commands a page may send.
//! - `state`: what the app publishes into the show's state (`crate::showstate`, whose versioned
//!   parts pages are sent), and the pictures it draws for pages.
//! - `pane`: Settings › Remote Control.
//! - `announce`: announcing itself on the network while it listens there, for programs to list.
//!
//! The page sends the same commands `sp` does; each reaches the main thread as `sp`'s do
//! (`AppEvent::Remote`) and is carried out by `App::control`. docs/remote-api.md describes the
//! API, and the security model.

pub mod announce;
#[path = "asks.rs"]
pub(crate) mod asks;
pub mod auth;
pub mod cert;
pub use crate::showstate::hub;
mod items_up;
pub mod name;
pub mod overlays;
pub mod pane;
pub mod policy;
pub mod server;
pub mod state;

use std::collections::{HashSet, VecDeque};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sp_model::Uuid;
use tokio::sync::oneshot;

use crate::commands::codes::Code;
use crate::control::Reply;
use crate::control::revs::Reader;
use crate::i18n::{t, tf, tn};
use policy::Role;

/// What the server asks of the app's main thread.
pub enum ToApp {
    Command {
        caller: server::Caller,
        args: Vec<String>,
        expect: Option<hub::Expect>,
        /// What the change depends on (`control::revs`), as the page sent it.
        if_rev: Option<serde_json::Value>,
        ask: Option<String>,
        /// Only say what would happen (`control::dry`).
        dry_run: bool,
        reply: oneshot::Sender<Reply>,
    },
    Thumb {
        slide: Uuid,
        version: Option<Uuid>,
        /// The look the address asked for: drawn only when it is the current one.
        look: String,
        reply: oneshot::Sender<server::Thumbed>,
    },
    Refresh {
        reply: oneshot::Sender<()>,
    },
    /// A page connected or went.
    Pages,
    /// Whether anything is on the audience screens now (a phone is joining the room).
    ScreensInUse {
        reply: oneshot::Sender<bool>,
    },
    /// The main desk sent a state, or its link opened or closed (`room::follow`).
    Room,
    /// A picture or video a page sent, in the Media folder now (`server::upload`): to add to the
    /// media bin.
    Uploaded {
        caller: server::Caller,
        file: PathBuf,
        placed: bool,
        reply: oneshot::Sender<Reply>,
    },
}

impl ToApp {
    /// A command nobody waits for the answer of any more: the page was told that SoftPresenter
    /// didn't answer in time ([`server::ANSWER_WITHIN`]), and may have pressed again since.
    fn given_up(&self) -> bool {
        matches!(self, ToApp::Command { reply, .. } if reply.is_closed())
    }
}

struct ThumbRequest {
    slide: Uuid,
    version: Option<Uuid>,
    look: String,
    reply: oneshot::Sender<server::Thumbed>,
}

/// The server's way to the app: each request wakes the event loop.
pub struct Bridge {
    send: Arc<dyn Fn(ToApp) -> bool + Send + Sync>,
}

impl Bridge {
    pub fn new(send: impl Fn(ToApp) -> bool + Send + Sync + 'static) -> Bridge {
        Bridge { send: Arc::new(send) }
    }
}

/// How long a page's `output add` or `output set` waits for the names it gives to be looked up
/// before it is carried out; past that it is carried out, and what the name resolves to is judged
/// as each message is sent.
const OUTPUT_LOOKUP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

impl server::Backend for Bridge {
    fn command(
        &self,
        caller: server::Caller,
        args: Vec<String>,
        expect: Option<hub::Expect>,
        if_rev: Option<serde_json::Value>,
        ask: Option<String>,
        dry_run: bool,
    ) -> oneshot::Receiver<Reply> {
        let (reply, answer) = oneshot::channel();
        // A page's output never sends to this computer itself: a name it gives that resolves here
        // is refused as one written so is. Looking it up waits for the network, so it is done here,
        // on a thread of its own, before the app sees the command. Only a page signed in with the
        // password gets that far; anyone else is refused by the policy. Refused as done at the
        // computer only (`refused_here`), as a target written so is.
        if caller.via == policy::Via::Password && !crate::outputs::page_targets(&args).is_empty() {
            let send = Arc::clone(&self.send);
            // With no thread to look it up, the reply is dropped: the page is told it failed.
            let _ = std::thread::Builder::new().name("output lookup".into()).spawn(move || {
                match crate::outputs::refuse_page_target_here_within(&args, OUTPUT_LOOKUP_WAIT) {
                    Some(refused) => {
                        let _ = reply.send(if dry_run {
                            crate::control::dry::refused(Code::RefusedHere, refused)
                        } else {
                            Reply::refused(Code::RefusedHere, refused)
                        });
                    }
                    None => {
                        send(ToApp::Command { caller, args, expect, if_rev, ask, dry_run, reply });
                    }
                }
            });
            return answer;
        }
        (self.send)(ToApp::Command { caller, args, expect, if_rev, ask, dry_run, reply });
        answer
    }

    fn thumb(&self, slide: Uuid, version: Option<Uuid>, look: String) -> oneshot::Receiver<server::Thumbed> {
        let (reply, answer) = oneshot::channel();
        (self.send)(ToApp::Thumb { slide, version, look, reply });
        answer
    }

    fn refresh(&self) -> oneshot::Receiver<()> {
        let (reply, answer) = oneshot::channel();
        (self.send)(ToApp::Refresh { reply });
        answer
    }

    fn pages_changed(&self) {
        (self.send)(ToApp::Pages);
    }

    fn screens_in_use(&self) -> oneshot::Receiver<bool> {
        let (reply, answer) = oneshot::channel();
        (self.send)(ToApp::ScreensInUse { reply });
        answer
    }

    fn log(&self, line: &str) {
        crate::applog::event("remote", line);
    }

    fn room_changed(&self) {
        (self.send)(ToApp::Room);
    }

    fn media_uploaded(&self, caller: server::Caller, file: PathBuf, placed: bool) -> oneshot::Receiver<Reply> {
        let (reply, answer) = oneshot::channel();
        (self.send)(ToApp::Uploaded { caller, file, placed, reply });
        answer
    }
}

/// A picture or video a page sent, its item in the bin and its picture still being read: the answer
/// it gets once it is read.
struct UploadReading {
    id: sp_model::Uuid,
    file: PathBuf,
    answer: Reply,
    reply: oneshot::Sender<Reply>,
}

/// The answer to a page whose file couldn't be added, with why: the reader's words begin with the
/// file's name, which the answer says itself.
fn not_added(file: &Path, problem: &str) -> Reply {
    let name = file.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let problem = problem.strip_prefix(&format!("{name}: ")).unwrap_or(problem);
    Reply::failed(tf(
        "remote.upload.not_added",
        "{name} couldn't be added: {problem}",
        &[("name", &name), ("problem", problem)],
    ))
}

/// Where Remote Control keeps its settings, devices and certificate: `remote` in the data
/// folder, a folder only this user may enter.
pub fn folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("remote"))
}

/// A quiet test copy (`SOFTPRESENTER_QUIET=1`).
fn quiet() -> bool {
    std::env::var_os("SOFTPRESENTER_QUIET").is_some_and(|v| !v.is_empty())
}

/// The address to bind: this computer only (127.0.0.1) when that is chosen (`sp remote listen
/// this-computer`), for a remote that runs on it, and in a quiet test copy whatever is chosen,
/// so a test never asks the system's firewall to let the network in; otherwise every network
/// the computer is on (0.0.0.0).
fn bind_address(this_computer_only: bool) -> IpAddr {
    // Testing aid: SOFTPRESENTER_QUIET=1 listens on this computer only (127.0.0.1).
    listen_on(this_computer_only, quiet())
}

/// [`bind_address`], told whether this is a quiet copy.
fn listen_on(this_computer_only: bool, quiet: bool) -> IpAddr {
    if this_computer_only || quiet { IpAddr::from([127, 0, 0, 1]) } else { IpAddr::from([0, 0, 0, 0]) }
}

/// The port a Room box (a screens-only copy) listens on, so its addresses need no port number:
/// `https://k7q2m9.r.example.com/join/…`. When it can't (no permission, or in use), it listens
/// on the port kept (4316) and `sp remote` says why. The desktop app keeps 4316.
pub const ROOM_PORT: u16 = server::HTTPS_PORT;

/// The port as an address writes it: nothing for 443, which HTTPS needs no number for.
fn at_port(port: u16) -> String {
    if port == server::HTTPS_PORT { String::new() } else { format!(":{port}") }
}

/// The computer's address on its network, as other devices reach it: the one the system would
/// send from (no packet is sent to find it); 127.0.0.1 in a quiet copy, which listens there.
pub fn lan_address() -> Option<IpAddr> {
    let quiet_here = bind_address(false);
    if quiet_here.is_loopback() {
        return Some(quiet_here);
    }
    let socket = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    socket.local_addr().ok().map(|addr| addr.ip()).filter(|ip| !ip.is_unspecified())
}

/// Turns `Instant`s into milliseconds since 1970 by one pair of readings taken once, so the same
/// instant always gives the same time (and the state doesn't change every time it is read).
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    at: Instant,
    unix_ms: u64,
}

impl Clock {
    pub fn new() -> Clock {
        Clock { at: Instant::now(), unix_ms: server::now_ms() }
    }

    /// Resyncs after sleep or a wall clock adjustment, ignoring small differences.
    pub fn follow_wall(&mut self) -> bool {
        let wall = Self::new();
        if self.ms(wall.at).abs_diff(wall.unix_ms) <= 1000 {
            return false;
        }
        *self = wall;
        true
    }

    pub fn ms(&self, instant: Instant) -> u64 {
        match instant.checked_duration_since(self.at) {
            Some(after) => self.unix_ms + after.as_millis() as u64,
            None => self.unix_ms.saturating_sub(self.at.duration_since(instant).as_millis() as u64),
        }
    }
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new()
    }
}

/// Remote Control as the app holds it: switched on or off, its settings and devices, the
/// server while it runs, and what is waiting for the main thread.
pub struct Remote {
    store: Option<Arc<Mutex<auth::Store>>>,
    /// The show's state for this run of the app, which the server reads (`crate::showstate`):
    /// the same across every switch on and off.
    engine: Arc<crate::showstate::Engine>,
    /// A quiet test copy, which listens on this computer only whatever is chosen
    /// ([`bind_address`]). Where it listens is decided each time it is switched on, from this
    /// and what is kept then.
    quiet: bool,
    /// A box that runs its screens only (`screens_only`). It needs no password to be on: a phone
    /// joins by the code its TV shows, in the Room role, and until a password is set nobody signs
    /// in with one (`server::login`), so no page has an admin's rights.
    room: bool,
    /// The listening option chosen when the current server was switched on.
    here_only: bool,
    /// The responder announcing Remote Control on the network, while it listens there, kept
    /// across a restart ([`announce`]). Above `running`, so that dropped as the app ends, the
    /// record is taken back before the server stops.
    announcer: Option<Box<dyn announce::Responder>>,
    running: Option<server::Running>,
    /// The thread of a server switched off, while it lets its port go.
    stopping: Option<std::thread::JoinHandle<()>>,
    fingerprint: Option<String>,
    /// The computer's own name on its network (`church-mac.local`), as the certificate names it.
    local_name: Option<String>,
    /// That it couldn't be announced has been logged, and it hasn't been announced since.
    announce_failure_said: bool,
    /// The copy was started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1`: without it, Remote Control never
    /// announces itself ([`announce::SWITCH`]).
    announce_switched: bool,
    /// Testing aid (tests only): announcing goes to a stand-in that counts what it is asked and
    /// sends nothing, as a person's copy named church-mac would announce, though this copy is
    /// quiet and still listens on this computer only.
    #[cfg(test)]
    announcing_for_tests: Option<Arc<Mutex<announce::Asked>>>,
    /// What went wrong at the last switch, to show in Settings.
    pub problem: Option<String>,
    /// What a password being set came to, from its thread.
    password_said: Arc<Mutex<Option<Result<String, String>>>>,
    hashing: bool,
    /// Remote Control goes on once the password being set is kept ([`Request::FirstPassword`]).
    on_with_password: bool,
    /// Slides waiting to be drawn for pages, a few at a time.
    asks: asks::Pending,
    thumbs_waiting: VecDeque<ThumbRequest>,
    thumbs_reading: Vec<(ThumbRequest, HashSet<String>)>,
    /// When the state was last published, and its seldom-changing parts.
    pub(crate) published: Option<Instant>,
    pub(crate) published_slow: Option<Instant>,
    /// What the library and the bin were made of when last published: neither is made again until
    /// that changes.
    library_from: Option<state::LibraryFrom<'static>>,
    bin_from: Option<state::BinFrom<'static>>,
    /// Something has happened since the state was last published that may have changed it: an
    /// event came, or a clock's time ([`Remote::stir`]).
    pub(crate) stirred: bool,
    /// The language the state was last published in: when the app's language changes, every
    /// part is published at once, so a page never shows two languages.
    pub(crate) published_language: Option<crate::i18n::Language>,
    pub clock: Clock,
    pub(crate) looks: state::Looks,
    /// The items that have been on screen lately, for a page a moment behind ([`items_up`]).
    items_up: items_up::ItemsUp,
    /// The same of the pictures, videos and media playlists on the Media layer, by their own ids.
    media_up: items_up::ItemsUp,
    /// While a page's command is carried out: the version of the state that page had when it sent
    /// it, if known ([`server::Caller::seen`]).
    page_seen: Option<u64>,
    /// A new certificate the operator should hear of, once.
    pub cert_news: Option<String>,
    /// When it was last looked whether the certificate must be made again.
    cert_checked: Option<Instant>,
    /// When devices not seen for half a year were last looked for.
    devices_checked: Option<Instant>,
    /// Wrong passwords or pairing codes have been said in the notices, and not yet stopped for
    /// the hour.
    wrong_said: bool,
    /// The room's code, while the server is switched off to start again at once (a new
    /// certificate, port or place to listen): the code a QR code on the wall shows works on.
    room_kept: Option<auth::RoomCode>,
    /// The room phone and when it was last here, kept the same way: one put down locked a few
    /// minutes before still holds the room on the server started again.
    room_last_kept: Option<(String, Instant)>,
    /// When the main computer's link was lost, kept the same way: a box goes on being kept for a
    /// main that links again in a moment.
    main_lost_kept: Option<Instant>,
    /// Pictures and videos sent from pages, in the bin and still being read: their pages wait for
    /// their answer (`App::upload_read`).
    uploads_reading: Vec<UploadReading>,
    /// This computer's lookup of its public name (`name`), for the join address.
    lookup: name::Lookup,
    /// Why a Room box listens on the port kept rather than [`ROOM_PORT`], when it couldn't.
    port_problem: Option<String>,
    /// Why the public certificate kept can't be used, when one is kept that can't.
    name_problem: Option<String>,
    /// The overlay pages' own listener on this computer, and what is kept of it.
    pub overlays: overlays::Overlays,
    /// It has been said that what was forgotten couldn't be saved, and that Remote Control being
    /// off, or on, couldn't, and none has been saved since.
    forgotten_said: bool,
    off_said: bool,
    on_said: bool,
}

/// How many wrong passwords or pairing codes in the hour are said in the notices.
const WRONG_TO_SAY: usize = 3;

/// The notice said when wrong tries keep coming: wrong pairing codes are counted with wrong
/// passwords, by the same guard, so the words name both.
fn wrong_notice() -> &'static str {
    t(
        "remote.wrong.notice",
        "Wrong Remote Control passwords or pairing codes were tried several times in the last hour. See Settings › Phone remote.",
    )
}

/// What is said when devices were forgotten and that couldn't be saved.
pub(crate) fn forgotten_unsaved(problem: &str) -> String {
    tf(
        "remote.forget.not_saved",
        "Forgotten devices are refused now, but Remote Control couldn't save that. {error}. SoftPresenter tries again in a moment; if it still can't when it closes, they may be let in again the next time it opens.",
        &[("error", problem.trim_end_matches('.'))],
    )
}

/// What is said when Remote Control was switched off and that couldn't be saved.
fn off_unsaved(problem: &str) -> String {
    tf(
        "remote.off.not_saved",
        "Remote Control is off now, but that couldn't be saved. {error}. SoftPresenter tries again in a moment; if it still can't when it closes, Remote Control may be on again the next time it opens.",
        &[("error", problem.trim_end_matches('.'))],
    )
}

/// What is said when Remote Control was switched on and that couldn't be saved.
fn on_unsaved(problem: &str) -> String {
    tf(
        "remote.on.not_saved",
        "Remote Control is on now, but that couldn't be saved. {error}. SoftPresenter tries again in a moment; if it still can't when it closes, Remote Control may be off the next time it opens.",
        &[("error", problem.trim_end_matches('.'))],
    )
}

/// Slides drawn for pages each time the event loop goes round, at most.
pub const DRAW_AT_ONCE: usize = 3;
/// The most slides waiting to be drawn; past that a page is told the app is busy.
pub const MOST_WAITING_THUMBS: usize = 64;

impl Remote {
    /// Reads Remote Control's settings; nothing listens yet. Its server reads the show's state
    /// from `engine`.
    pub fn open(engine: Arc<crate::showstate::Engine>) -> Remote {
        Remote::with_store(folder().map(|folder| Arc::new(Mutex::new(auth::Store::open(&folder)))), engine)
    }

    /// Remote Control with these settings and devices (none without a data folder); nothing
    /// listens yet.
    fn with_store(store: Option<Arc<Mutex<auth::Store>>>, engine: Arc<crate::showstate::Engine>) -> Remote {
        let folder = store.as_ref().and_then(|store| store.lock().ok().map(|store| store.folder().to_owned()));
        Remote {
            overlays: overlays::Overlays::open(folder),
            store,
            engine,
            quiet: quiet(),
            room: crate::screens_only::on(),
            here_only: false,
            announcer: None,
            running: None,
            stopping: None,
            fingerprint: None,
            local_name: None,
            announce_failure_said: false,
            announce_switched: announce::switched_on(),
            #[cfg(test)]
            announcing_for_tests: None,
            problem: None,
            password_said: Arc::default(),
            hashing: false,
            on_with_password: false,
            asks: asks::Pending::default(),
            thumbs_waiting: VecDeque::new(),
            thumbs_reading: Vec::new(),
            published: None,
            published_slow: None,
            library_from: None,
            bin_from: None,
            stirred: false,
            published_language: None,
            clock: Clock::new(),
            looks: state::Looks::default(),
            items_up: items_up::ItemsUp::default(),
            media_up: items_up::ItemsUp::default(),
            page_seen: None,
            cert_news: None,
            cert_checked: None,
            devices_checked: None,
            wrong_said: false,
            room_kept: None,
            room_last_kept: None,
            main_lost_kept: None,
            uploads_reading: Vec::new(),
            lookup: name::Lookup::default(),
            port_problem: None,
            name_problem: None,
            forgotten_said: false,
            off_said: false,
            on_said: false,
        }
    }

    fn saved(&self) -> Option<auth::Saved> {
        self.store.as_ref().and_then(|store| store.lock().ok().map(|store| store.saved.clone()))
    }

    /// Whether to switch it on as the app opens: it was left switched on, or this is a room box
    /// ([`Remote::room`]) where nobody has chosen yet, whose TV is to show the code to join by with
    /// nothing set up. Switched off there, it stays off. (Never by itself in a quiet test copy.)
    pub fn wanted_on(&self) -> bool {
        let never_kept = || self.store.as_ref().is_some_and(|store| store.lock().is_ok_and(|store| store.never_kept()));
        self.saved().is_some_and(|saved| saved.on && (saved.password.is_some() || self.room))
            || (self.room && !self.quiet && never_kept())
    }

    pub fn is_on(&self) -> bool {
        self.running.is_some()
    }

    /// Whether it is kept to listen on this computer only (`sp remote listen this-computer`).
    pub fn this_computer_only(&self) -> bool {
        self.saved().is_some_and(|saved| saved.this_computer_only)
    }

    /// Whether it listens on this computer only, as the operator is told: while on, the
    /// address it bound; while off, the choice kept.
    pub fn listens_here(&self) -> bool {
        self.running.as_ref().map_or_else(|| self.this_computer_only(), |running| running.local.ip().is_loopback())
    }

    /// Something happened that may have changed the state pages are sent: an event came to the
    /// app (a key, a click, a drawing of a window, a command, a thread's news) or the loop woke at
    /// a clock's time. The state is published once the loop has done what it came for (and right
    /// after a command: [`state::Pass`]), so a change goes to the pages at once, while a loop that
    /// wakes for nothing publishes nothing.
    pub fn stir(&mut self) {
        self.stirred = true;
    }

    pub fn shared(&self) -> Option<&Arc<server::Shared>> {
        self.running.as_ref().map(|running| &running.shared)
    }

    /// Pages connected now.
    pub fn page_count(&self) -> usize {
        self.shared().map_or(0, |shared| shared.page_count())
    }

    pub fn port(&self) -> u16 {
        self.saved().map_or(auth::DEFAULT_PORT, |saved| saved.port)
    }

    /// The address to open on another device, while on: by the computer's own name
    /// (`https://church-mac.local:4316`) when it has one, which the certificate names and which
    /// stays the same when the network gives the computer another address; otherwise by address.
    /// Listening on this computer only, the address to open on the computer itself, the figures
    /// it listens on: `https://127.0.0.1:4316`, which the certificate names as an address and
    /// the Host check lets in. Never `localhost`: it listens on 127.0.0.1 alone, and a client
    /// that looks `localhost` up as `::1` first could reach whatever another account of this
    /// computer has listening on `[::1]` at that port.
    pub fn address(&self) -> Option<String> {
        let running = self.running.as_ref()?;
        if running.local.ip().is_loopback() {
            return Some(format!("https://{}{}", running.local.ip(), at_port(running.local.port())));
        }
        match &self.local_name {
            Some(name) => Some(format!("https://{name}{}", at_port(running.local.port()))),
            None => self.address_by_ip(),
        }
    }

    /// The address as figures, while on: it works too, but a browser warns about it, as the
    /// certificate doesn't name it. None while it listens on this computer only: no other
    /// device could open it, or while the computer has none that the system would send from.
    pub fn address_by_ip(&self) -> Option<String> {
        let running = self.running.as_ref().filter(|running| !running.local.ip().is_loopback())?;
        by_figures(running.local, lan_address())
    }

    /// Where a phone on the network opens the page, for the code in Settings ([`PhoneDoor`]):
    /// `lan` is the computer's address there ([`lan_address`]).
    pub fn phone_door(&self, lan: Option<IpAddr>) -> PhoneDoor {
        self.running.as_ref().map_or(PhoneDoor::Off, |running| phone_door_at(running.local, lan))
    }

    pub fn fingerprint(&self) -> Option<&str> {
        self.fingerprint.as_deref()
    }

    /// What Remote Control announces on the network as it runs now ([`announce::announcement`]):
    /// while on, the port the server listens on and the key it presents.
    fn announcement(&self) -> Result<Option<announce::Announcement>, &'static str> {
        let (quiet, local_name) = (self.quiet, self.local_name.as_deref());
        // A test announcing to a stand-in: as a person's copy named church-mac would.
        #[cfg(test)]
        let (quiet, local_name) =
            if self.announcing_for_tests.is_some() { (false, Some("church-mac.local")) } else { (quiet, local_name) };
        announce::announcement(&announce::State {
            switched_on: self.announce_switched,
            listening_on: self.running.as_ref().map(|running| running.local.port()),
            quiet,
            this_computer_only: self.here_only,
            local_name,
            fingerprint: self.fingerprint.as_deref(),
        })
    }

    /// A responder to announce with, started now (a test's stand-in, in a test that asks for
    /// one).
    fn new_responder(&self) -> Result<Box<dyn announce::Responder>, &'static str> {
        #[cfg(test)]
        if let Some(asked) = &self.announcing_for_tests {
            return Ok(Box::new(announce::Counted::start(asked)));
        }
        Ok(Box::new(announce::Daemon::start()?))
    }

    /// Announces Remote Control on the network as it runs now, once the server listens: on the
    /// responder kept across a restart, over the record it announced, or on one started now. When nothing is to be announced
    /// (this computer only, say), the responder stops. Not being announced never stops Remote
    /// Control: it is logged, once until it is announced again, and programs can still be given
    /// the address.
    fn announce_as_it_runs(&mut self) {
        let failed = match self.announcement() {
            Ok(None) => {
                self.stop_announcing_soon();
                return;
            }
            Ok(Some(wanted)) => {
                let responder = match self.announcer.take() {
                    Some(kept) => Ok(kept),
                    None => self.new_responder(),
                };
                match responder {
                    Ok(mut responder) => match responder.announce(&wanted) {
                        Ok(()) => {
                            self.announcer = Some(responder);
                            self.announce_failure_said = false;
                            // Asked: the responder sends it on its own thread.
                            crate::applog::event("remote", "Asked to announce Remote Control on the network.");
                            return;
                        }
                        Err(failed) => {
                            responder.stop_soon();
                            failed
                        }
                    },
                    Err(failed) => failed,
                }
            }
            Err(failed) => {
                self.stop_announcing_soon();
                failed
            }
        };
        if !self.announce_failure_said {
            self.announce_failure_said = true;
            // The words are fixed, with none of the record's fields and no name.
            crate::applog::problem(
                "remote",
                &format!(
                    "Remote Control is on but not announced on the network ({failed}): programs can't list this computer, though they can still be given its address."
                ),
            );
        }
    }

    /// Takes the record back now and stops the responder, without waiting for it: as Remote
    /// Control is switched off, or has nothing to announce.
    fn stop_announcing_soon(&mut self) {
        if let Some(responder) = self.announcer.take() {
            responder.stop_soon();
            crate::applog::event("remote", "Asked to stop announcing Remote Control on the network.");
        }
    }

    /// Takes the record back and stops the responder, waited for here (half a second at most):
    /// as the app quits, when a thread of its own would race the program's end.
    pub(crate) fn stop_announcing(&mut self) {
        if let Some(responder) = self.announcer.take() {
            responder.stop_now();
            crate::applog::event("remote", "Asked to stop announcing Remote Control on the network.");
        }
    }

    /// Switches Remote Control on (listening at once) or off (every connection closed). An error
    /// when off couldn't be saved: it is off all the same, and saved later
    /// ([`Remote::save_narrowed`]).
    pub fn switch(&mut self, on: bool, bridge: impl FnOnce() -> Bridge) -> Result<(), String> {
        let store = self
            .store
            .clone()
            .ok_or(t("remote.no_folder.settings", "There is no data folder to keep Remote Control's settings in."))?;
        if !on {
            self.off(false);
            return match store.lock() {
                Ok(mut store) => store.switched_off().map_err(|problem| off_unsaved(&problem)),
                Err(_) => Err(t("remote.busy", "Busy.").to_owned()),
            };
        }
        if self.running.is_some() {
            return Ok(());
        }
        let (port, this_computer_only, has_password, folder) = {
            let store = store.lock().map_err(|_| t("remote.busy", "Busy."))?;
            let saved = &store.saved;
            (saved.port, saved.this_computer_only, saved.password.is_some(), store.folder().to_owned())
        };
        if !has_password && !self.room {
            return Err(t("remote.password.first", "Set a password first.").to_owned());
        }
        // A server switched off a moment ago is let finish letting its port go.
        if let Some(stopping) = self.stopping.take() {
            let _ = stopping.join();
        }
        // Devices not seen for half a year are forgotten.
        self.forget_unused_devices();
        let names = cert::Names::now(cert::own_name());
        let had = self.fingerprint.clone().or_else(|| cert::kept_fingerprint(&folder));
        let (cert, made) = cert::load_or_make(&folder, &names)?;
        let fingerprint = cert.fingerprint.clone();
        if made {
            crate::applog::event("remote", &format!("Made a certificate, for {}.", names.names.join(", ")));
            // A certificate made again keeps its key, so what the operator checked still holds.
            // Only a different key is news: each device must be checked again.
            if had.is_some_and(|had| had != fingerprint) {
                self.cert_news = Some(
                    t("remote.cert.new_key", "Remote Control has a new certificate key. Each device warns once more: check the key fingerprint it shows against Settings › Phone remote.")
                        .to_owned(),
                );
            }
        }
        let shared = server::Shared::new(store, Box::new(bridge()), self.engine.clone());
        // Pictures and videos sent from pages go into a folder of their own in the library's
        // Media folder (`media::UPLOADS`), each written first in a folder of the server's own in
        // the data folder (on the same disk, so it is moved).
        shared.set_upload_place(crate::bible_store::data_dir().map(|data| server::upload::Place {
            media: data.join("Media").join(crate::media::UPLOADS),
            uploading: data.join(".uploading"),
            keep_free: server::upload::KEEP_FREE,
            free: crate::pack::free_space,
        }));
        // The room's code drawn before a restart works on.
        if let Some(room) = self.room_kept.take() {
            shared.keep_room(room);
        }
        // And the room phone's hold goes on as it was: not from the restart's moment, nor ended.
        if let Some((phone, at)) = self.room_last_kept.take() {
            shared.room_present(&phone, at);
        }
        if let Some(at) = self.main_lost_kept.take()
            && let Ok(mut follow) = shared.follow.lock()
        {
            follow.was_lost(Some(at));
        }
        self.local_name = names.local_name();
        shared.set_local_name(self.local_name.clone());
        shared.set_language(crate::i18n::current());
        // Where it listens is decided here, each time it is switched on (a new port or
        // certificate switches it off and on too), from what is kept now.
        let bind = listen_on(this_computer_only, self.quiet);
        // A test never listens on the network: the computers the tests run on may be live.
        #[cfg(test)]
        assert!(bind.is_loopback(), "a test would listen on the network");
        // A Room box listens on 443 unless another port was chosen, and on the port kept when it
        // can't; never a quiet test copy.
        let room_port = crate::screens_only::on() && !self.quiet && port == auth::DEFAULT_PORT;
        self.port_problem = None;
        let running = match room_port {
            true => match server::start(server::Config { bind, port: ROOM_PORT, cert: cert.clone() }, shared.clone()) {
                Ok(running) => running,
                Err(problem) => {
                    crate::applog::problem("remote", &format!("Could not listen on port {ROOM_PORT}: {problem}"));
                    self.port_problem = Some(problem);
                    server::start(server::Config { bind, port, cert }, shared)?
                }
            },
            false => server::start(server::Config { bind, port, cert }, shared)?,
        };
        // The public certificate kept, presented for its name; its name looked up here.
        self.name_problem = None;
        self.lookup.clear();
        if let Some(certs) = running.shared.certs() {
            match name::load(&folder, certs.key()) {
                Ok(Some(public)) => {
                    self.lookup.start(public.about.name.clone(), running.local);
                    certs.set_public(Some(Arc::new(public)));
                }
                Ok(None) => {}
                Err(problem) => {
                    crate::applog::problem("remote", &format!("The public certificate kept can't be used: {problem}"));
                    self.name_problem = Some(problem);
                }
            }
        }
        let only = if this_computer_only { ", on this computer only" } else { "" };
        crate::applog::event("remote", &format!("Switched on, on port {}{only}.", running.local.port()));
        self.here_only = this_computer_only;
        self.problem = None;
        self.cert_checked = Some(Instant::now());
        self.running = Some(running);
        self.fingerprint = Some(fingerprint);
        self.asks = asks::Pending::default();
        self.published = None;
        self.published_slow = None;
        self.stirred = true;
        self.published_language = None;
        // Announced with the port it listens on and the key it presents, now that it listens.
        self.announce_as_it_runs();
        if let Some(mut store) = self.store.as_ref().and_then(|store| store.lock().ok()) {
            store.switched_on();
        }
        Ok(())
    }

    /// Switches off: every connection closes. Switched off for good, announcing stops: the record
    /// is taken back before the server stops. Switched off to start again at once
    /// (`restarting`), the responder and its record are kept: once the server listens again, the
    /// next record is registered over it, in place (`announce_as_it_runs`), so lists keep the
    /// computer; a restart that ends up announcing nothing stops it then.
    fn off(&mut self, restarting: bool) {
        // (On again, it is looked up anew.)
        self.lookup.clear();
        if !restarting {
            self.stop_announcing_soon();
        }
        if let Some(running) = self.running.take() {
            // A pairing open closes now, while the server's own thread lets its last
            // requests go, and is never open after: the next switch on starts with none.
            running.shared.close_pairing();
            // The room's code is kept for the server started again at once, so the address a
            // QR code shows works on; switched off for good, it closes.
            let room = running.shared.take_room();
            self.room_kept = room.filter(|_| restarting);
            self.room_last_kept = running.shared.take_room_last(Instant::now()).filter(|_| restarting);
            self.main_lost_kept = running
                .shared
                .follow
                .lock()
                .ok()
                .and_then(|follow| follow.lost_for_restart(Instant::now()))
                .filter(|_| restarting);
            self.stopping = running.stop();
            crate::applog::event("remote", "Switched off.");
        }
        self.here_only = false;
    }

    /// Switches off and on again at once, to listen anew: the responder and its record are kept,
    /// for the next record to be registered over it, and stop when it doesn't come back on.
    fn off_and_on(&mut self, bridge: impl FnOnce() -> Bridge) -> Result<(), String> {
        self.off(true);
        let on = self.switch(true, bridge);
        if on.is_err() {
            self.stop_announcing_soon();
            // Off now: the room's code isn't kept for some later switch on, nor its phone's hold.
            self.room_kept = None;
            self.room_last_kept = None;
            self.main_lost_kept = None;
            // It stays off, for the next start too.
            if let Some(mut store) = self.store.as_ref().and_then(|store| store.lock().ok()) {
                let _ = store.switched_off();
            }
        }
        on
    }

    /// A new port: kept, and listened on at once if Remote Control is on.
    pub fn set_port(&mut self, port: u16, bridge: impl FnOnce() -> Bridge) -> Result<(), String> {
        if port < 1024 {
            return Err(t("remote.port.system", "Choose a port from 1024 up: those below are the system's.").to_owned());
        }
        let store = self.store.clone().ok_or(t("remote.no_folder", "There is no data folder."))?;
        {
            let mut store = store.lock().map_err(|_| t("remote.busy", "Busy."))?;
            if store.saved.port == port {
                return Ok(());
            }
            let kept = store.saved.port;
            store.saved.port = port;
            // Not kept: nothing changes, and what is said stays true.
            if let Err(problem) = store.save() {
                store.saved.port = kept;
                return Err(problem);
            }
        }
        if self.running.is_some() {
            self.restart(bridge)?;
        }
        Ok(())
    }

    /// Switches off and on again, to listen anew. When it can't listen again it is off, and
    /// says so with the reason: in the reply, which ends "Remote Control is off.", in the log,
    /// and in `problem`, as when it can't switch on as the app opens.
    fn restart(&mut self, bridge: impl FnOnce() -> Bridge) -> Result<(), String> {
        self.off_and_on(bridge).map_err(|problem| {
            crate::applog::problem("remote", &format!("Could not switch Remote Control on again: {problem}"));
            self.problem = Some(problem.clone());
            format!("{problem}\n{}", t("remote.off", "Remote Control is off."))
        })
    }

    /// Where it listens, kept: on this computer only, for a remote that runs on it, or on every
    /// network the computer is on. With Remote Control on, it listens on the new address at
    /// once, as for a new port: every connection closes (a page's or a paired program's), and a
    /// pairing open with it. How many connections were open.
    pub fn set_this_computer_only(&mut self, only: bool, bridge: impl FnOnce() -> Bridge) -> Result<usize, String> {
        let store = self.store.clone().ok_or(t("remote.no_folder", "There is no data folder."))?;
        {
            let mut store = store.lock().map_err(|_| t("remote.busy", "Busy."))?;
            if store.saved.this_computer_only != only {
                store.saved.this_computer_only = only;
                // Not kept: nothing changes, and what is said stays true.
                if let Err(problem) = store.save() {
                    store.saved.this_computer_only = !only;
                    return Err(problem);
                }
                let said = if only { "Listens on this computer only." } else { "Listens on every network." };
                crate::applog::event("remote", said);
            }
        }
        // A server listening where it was chosen goes on as it is.
        if self.running.is_none() || self.here_only == only {
            return Ok(0);
        }
        let pages = self.page_count();
        self.restart(bridge)?;
        // Listening on this computer only, no phone could join: the room's code closes.
        if only && let Some(shared) = self.shared() {
            shared.close_room();
        }
        Ok(pages)
    }

    /// `sp remote listen this-computer|network` (the words after `listen`): where it listens,
    /// kept ([`Remote::set_this_computer_only`]), and what to say of it: where it listens now,
    /// and how many connections (pages and paired programs) closed as it started again there.
    pub fn listen(&mut self, words: &[String], bridge: impl FnOnce() -> Bridge) -> Result<String, String> {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let only = match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["this-computer"] => true,
            ["network"] => false,
            _ => return Err(LISTEN_USAGE.to_owned()),
        };
        let disconnected = self.set_this_computer_only(only, bridge)?;
        Ok(listen_said(self.listens_here(), disconnected))
    }

    /// Sets a new password, hashed on a thread of its own; every device is forgotten (and its
    /// pages closed) once it is kept. `password_news` says how it went.
    pub fn set_password(&mut self, password: String) {
        let Some(store) = self.store.clone() else { return };
        let said = self.password_said.clone();
        let shared = self.running.as_ref().map(|running| running.shared.clone());
        self.hashing = true;
        let _ = std::thread::Builder::new().name("remote-password".to_owned()).spawn(move || {
            let outcome = auth::hash_password(&password).and_then(|hash| {
                store.lock().map_err(|_| t("remote.busy", "Busy.").to_owned())?.set_password(hash)?;
                if let Some(shared) = &shared {
                    shared.sign_out_all();
                }
                crate::applog::event("remote", "A new password was set; every device was forgotten.");
                Ok(t("remote.password.done", "The password is set. Devices sign in again with it.").to_owned())
            });
            if let Ok(mut said) = said.lock() {
                *said = Some(outcome);
            }
        });
    }

    /// How a password being set went, once it has.
    pub fn password_news(&mut self) -> Option<Result<String, String>> {
        let news = self.password_said.lock().ok()?.take();
        if news.is_some() {
            self.hashing = false;
        }
        news
    }

    pub fn hashing(&self) -> bool {
        self.hashing
    }

    pub fn has_password(&self) -> bool {
        self.saved().is_some_and(|saved| saved.password.is_some())
    }

    /// The saved password is known to be shorter than Settings asks for.
    pub fn password_short(&self) -> bool {
        self.saved().is_some_and(|saved| saved.password.is_some() && saved.password_short)
    }

    /// Every device remembered: the pages signed in with the password, the programs paired (each
    /// with its role), the room phone, then the programs paired to read.
    pub fn devices(&self) -> Vec<auth::Device> {
        self.saved()
            .map(|saved| saved.devices.into_iter().chain(saved.paired).chain(saved.room).chain(saved.read).collect())
            .unwrap_or_default()
    }

    pub fn pages(&self) -> Vec<server::Page> {
        self.shared().map(|shared| shared.pages()).unwrap_or_default()
    }

    /// Sets the password, already hashed: every device is forgotten with the old one, and every
    /// page closes now.
    pub(crate) fn keep_password(&self, hash: String) -> Result<(), String> {
        let store = self.store.clone().ok_or("There is no data folder.")?;
        store.lock().map_err(|_| "Busy.")?.set_password(hash)?;
        if let Some(shared) = self.shared() {
            shared.sign_out_all();
        }
        crate::applog::event("remote", "A new password was set; every device was forgotten.");
        Ok(())
    }

    /// Whether there is a data folder to keep the password and the devices in.
    pub(crate) fn has_store(&self) -> bool {
        self.store.is_some()
    }

    /// Whether a device is remembered by this id (so [`Remote::forget`] would forget one).
    pub(crate) fn keeps(&self, id: &str) -> bool {
        self.store.as_ref().and_then(|store| store.lock().ok()).is_some_and(|store| store.keeps(id))
    }

    /// Forgets a device: it signs in again with the password, and its pages close now. An error
    /// when that couldn't be saved: it is refused all the same, and saved later
    /// ([`Remote::save_narrowed`]).
    pub fn forget(&mut self, id: &str) -> Result<bool, String> {
        let gone = match self.store.as_ref().and_then(|store| store.lock().ok()) {
            Some(mut store) => store.forget(id),
            None => Ok(false),
        };
        if let Some(shared) = self.shared() {
            shared.sign_out(id);
        }
        if gone != Ok(false) {
            crate::applog::event("remote", &format!("Forgot the device {id}."));
        }
        gone
    }

    /// The main computer paired with this box, if one is (`sp remote pair --main`).
    pub fn main_desk(&self) -> Option<auth::Device> {
        self.store.as_ref().and_then(|store| store.lock().ok()).and_then(|store| store.main_desk().cloned())
    }

    /// Whether the room's admin disconnected this box from its main computer (`true` too when
    /// the store's lock was poisoned: the main then isn't followed; `room::follow::or_refused`).
    pub fn main_off(&self) -> bool {
        self.store.as_ref().is_some_and(|store| crate::room::follow::or_refused(store, auth::Store::main_off))
    }

    /// Whether this box's main computer is connected and in control now (`true` too when the
    /// lock was poisoned). Never with Remote Control off: no main can be connected then.
    pub fn main_connected(&self) -> bool {
        self.shared().is_some_and(|shared| shared.main_connected())
    }

    /// Whether the room is kept for its main computer now ([`server::Shared::main_holds`]).
    pub fn main_holds(&self, now: Instant) -> bool {
        self.shared().is_some_and(|shared| shared.main_holds(now))
    }

    /// Disconnects this box from its main computer (the pairing kept), closing its link if one is
    /// open, or lets it follow again: kept, whether Remote Control is on or not.
    pub fn set_main_off(&mut self, off: bool) -> Result<(), String> {
        if let Some(shared) = self.shared() {
            return shared.set_main_off(off);
        }
        let store = self.store.as_ref().ok_or_else(|| t("remote.no_folder", "There is no data folder.").to_owned())?;
        store.lock().map_err(|_| "Busy.".to_owned())?.set_main_off(off)
    }

    /// Forgets every device, as [`Remote::forget`] does one.
    pub fn forget_all(&mut self) -> Result<(), String> {
        let saved = match self.store.as_ref().and_then(|store| store.lock().ok()) {
            Some(mut store) => store.forget_all(),
            None => Ok(()),
        };
        if let Some(shared) = self.shared() {
            shared.sign_out_all();
        }
        crate::applog::event("remote", "Forgot every device.");
        saved
    }

    /// Saves again what was forgotten or switched and couldn't be saved, when that is due: on
    /// a thread of its own, as the disk may be slow. What to tell the operator, once each (what
    /// couldn't be saved, or that it is saved now), and when to look again.
    fn save_narrowed(&mut self) -> (Option<Result<(), String>>, Option<Instant>) {
        use std::sync::TryLockError;
        let Some(store) = self.store.clone() else { return (None, None) };
        let now = Instant::now();
        let soon = now + std::time::Duration::from_secs(1);
        let mut held = match store.try_lock() {
            Ok(held) => held,
            // Being written, perhaps: never waited for here.
            Err(TryLockError::WouldBlock) => return (None, Some(soon)),
            Err(TryLockError::Poisoned(_)) => return (None, None),
        };
        let forgotten = held.unsaved_forgotten().map(forgotten_unsaved);
        let off = held.unsaved_off().map(off_unsaved);
        let on = held.unsaved_on().map(on_unsaved);
        let waiting = forgotten.is_some() || off.is_some() || on.is_some();
        let saved = !waiting && (self.forgotten_said || self.off_said || self.on_said);
        self.forgotten_said &= forgotten.is_some();
        self.off_said &= off.is_some();
        self.on_said &= on.is_some();
        // One at a time: the other is said the next time round.
        let news = if let Some(said) = forgotten.filter(|_| !self.forgotten_said) {
            self.forgotten_said = true;
            Some(Err(said))
        } else if let Some(said) = off.filter(|_| !self.off_said) {
            self.off_said = true;
            Some(Err(said))
        } else if let Some(said) = on.filter(|_| !self.on_said) {
            self.on_said = true;
            Some(Err(said))
        } else {
            saved.then_some(Ok(()))
        };
        if held.save_again_due(now) {
            let store = store.clone();
            let _ = std::thread::Builder::new().name("remote-saving".to_owned()).spawn(move || {
                if let Ok(mut store) = store.lock() {
                    store.save_again();
                }
            });
        }
        (news, waiting.then_some(soon))
    }

    /// As the app quits: a last try to save what was forgotten or switched.
    pub fn save_at_quit(&mut self) {
        if let Some(mut store) = self.store.as_ref().and_then(|store| store.lock().ok()) {
            store.save_again();
        }
    }

    /// Forgets the devices not seen for half a year, and closes their pages.
    pub fn forget_unused_devices(&mut self) {
        let gone = self
            .store
            .as_ref()
            .and_then(|store| store.lock().ok())
            .map(|mut store| store.forget_unused(auth::now_seconds()));
        for id in gone.unwrap_or_default() {
            if let Some(shared) = self.shared() {
                shared.sign_out(&id);
            }
            crate::applog::event(
                "remote",
                &format!("Forgot the device {id}: not seen for half a year (the room phone: for twelve hours)."),
            );
        }
    }

    /// `sp remote room open`: draws a new room code, in place of any before, and gives the
    /// address a phone opens to join with it (the QR code's). Refused while Remote Control is
    /// off, or listens on this computer only: no phone could reach it.
    pub fn open_room(&self) -> Result<String, String> {
        let Some(shared) = self.shared() else {
            return Err(t("remote.pair.switch_on", "Switch Remote Control on first: sp remote on.").to_owned());
        };
        if self.here_only {
            return Err(t(
                "remote.room.here_only",
                "Remote Control listens on this computer only, so no phone could join: sp remote listen network.",
            )
            .to_owned());
        }
        shared.open_room()?;
        let Some(url) = self.room_join_url() else {
            shared.close_room();
            return Err(t("remote.room.no_address", "This computer has no address on a network for a phone to open.")
                .to_owned());
        };
        crate::applog::event("remote", "A room code was drawn at the computer.");
        Ok(url)
    }

    /// The address a phone opens to join the room with the code drawn now (`sp remote room
    /// open`), made from what the server listens on: its scheme, the computer's address on the
    /// network and its port. `None` while no code is drawn (or one is being used this moment),
    /// Remote Control is off, or it listens on this computer only. Asking draws no code: the same
    /// code gives the same address until a phone joins with it, then the next one drawn does.
    pub fn room_join_url(&self) -> Option<String> {
        self.room_join_url_at(lan_address)
    }

    /// As [`Remote::room_join_url`], with the computer's address on the network asked of `lan`,
    /// and only when it is needed: looking for it opens a socket.
    fn room_join_url_at(&self, lan: impl FnOnce() -> Option<IpAddr>) -> Option<String> {
        let running = self.running.as_ref().filter(|_| !self.here_only)?;
        let code = running.shared.room_code()?;
        // Listening on one address (a quiet copy's 127.0.0.1), that one; on every network, the
        // computer's address there.
        let bound = running.local.ip();
        let ip = if bound.is_unspecified() { lan()? } else { bound };
        // By the public name when it can be used, which phones open with no warning.
        let host = self.public_name(ip).unwrap_or_else(|_| host_of(ip));
        Some(join_url_at(running.scheme(), &host, running.local.port(), &code))
    }

    /// The public name, when the join address uses it for a phone reaching this computer at `ip`
    /// (`name::usable_name`); otherwise why not. Reads only what is held: the lookup runs on a
    /// thread of its own.
    fn public_name(&self, ip: IpAddr) -> Result<String, name::Unused> {
        let public = self.shared().and_then(|shared| shared.certs()).and_then(|certs| certs.public());
        name::usable_name(public.as_deref(), self.lookup.looked().as_ref(), ip, auth::now_seconds())
    }

    /// Whether the room's join address uses the public name now (phones open it with no
    /// warning), for a computer whose address on the network is `lan` (as `room_door` takes it):
    /// what the waiting screen's line about the browser's warning can follow.
    #[allow(dead_code, reason = "for the waiting screen's Ready line (room_screen.rs browser_warns), next")]
    pub fn uses_public_name(&self, lan: Option<IpAddr>) -> bool {
        let Some(running) = self.running.as_ref().filter(|_| !self.here_only) else { return false };
        let bound = running.local.ip();
        let ip = if bound.is_unspecified() { lan } else { Some(bound) };
        ip.is_some_and(|ip| self.public_name(ip).is_ok())
    }

    /// The public name's line for `sp remote`, and the same as JSON: whether the join address
    /// uses it, or why not, and when its certificate ends. `None` when none is kept.
    fn name_said(&self) -> Option<(String, serde_json::Value)> {
        let held = self.shared().and_then(|shared| shared.certs()).and_then(|certs| certs.public());
        let public = match held {
            Some(public) => public,
            None => {
                let folder = self.store.as_ref()?.lock().ok()?.folder().to_owned();
                if let Some(problem) = &self.name_problem {
                    let line = format!("Name: not used: the certificate kept can't be used: {problem}");
                    return Some((line, serde_json::json!({"in_use": false, "reason": problem})));
                }
                // While off, what is kept (checked against the key kept).
                let key = name::kept_key(&folder).ok()?;
                Arc::new(name::load(&folder, &key).ok()??)
            }
        };
        let ip = self.running.as_ref().map(|running| running.local.ip()).filter(|ip| !ip.is_unspecified());
        let used = match ip.or_else(lan_address) {
            _ if !self.is_on() => Err("Remote Control is off".to_owned()),
            _ if self.here_only => Err("it listens on this computer only".to_owned()),
            Some(ip) => self.public_name(ip).map_err(|why| why.said()),
            None => Err("no address on a network".to_owned()),
        };
        let until = name::when(public.about.not_after);
        let line = match &used {
            Ok(_) => format!("Name: {} (in use), certificate until {until}", public.about.name),
            Err(why) => format!("Name: {} (not used: {why}), certificate until {until}", public.about.name),
        };
        let json = serde_json::json!({
            "host": public.about.name,
            "in_use": used.is_ok(),
            "reason": used.err(),
            "until": public.about.not_after,
        });
        Some((line, json))
    }

    /// The Remote Control folder, where the key and certificates are kept.
    fn kept_folder(&self) -> Result<PathBuf, String> {
        self.store
            .as_ref()
            .and_then(|store| store.lock().ok().map(|store| store.folder().to_owned()))
            .ok_or_else(|| t("remote.no_folder.short", "No data folder.").to_owned())
    }

    /// `sp remote name csr NAME`: a certificate signing request for NAME (PEM), made with this
    /// computer's Remote Control key, which never leaves it.
    pub fn name_request(&self, name: &str) -> Result<String, String> {
        name::request(&self.kept_folder()?, name)
    }

    /// `sp remote name install FILE`: checks the chain (PEM) in FILE and keeps it; with Remote
    /// Control on, it is presented for its name at once, with no restart, and the name looked up.
    pub fn name_install(&mut self, file: &str) -> Result<name::About, String> {
        let path = std::path::Path::new(file);
        if !path.is_absolute() {
            return Err("Give the chain file's full path: sp remote name install /path/to/chain.pem".to_owned());
        }
        let size = std::fs::metadata(path).map_err(|e| format!("Could not read {file}: {e}"))?.len();
        if size > name::MOST_PEM_BYTES {
            return Err(format!("{file} is too big to be a certificate chain."));
        }
        let pem = std::fs::read(path).map_err(|e| format!("Could not read {file}: {e}"))?;
        let public = name::install(&self.kept_folder()?, &pem, auth::now_seconds())?;
        let about = public.about.clone();
        crate::applog::event("remote", &format!("Installed the public certificate for {}.", about.name));
        self.name_problem = None;
        if let Some(running) = self.running.as_ref()
            && let Some(certs) = running.shared.certs()
        {
            self.lookup.start(about.name.clone(), running.local);
            certs.set_public(Some(Arc::new(public)));
        }
        Ok(about)
    }

    /// `sp remote name release`: the public certificate removed, and no longer presented;
    /// whether one was kept.
    pub fn name_release(&mut self) -> Result<bool, String> {
        let had = name::release(&self.kept_folder()?);
        self.lookup.clear();
        self.name_problem = None;
        if let Some(certs) = self.shared().and_then(|shared| shared.certs()) {
            certs.set_public(None);
        }
        if had {
            crate::applog::event("remote", "Released the public certificate.");
        }
        Ok(had)
    }

    /// Where a phone joining the room stands, for the room's waiting screen ([`RoomDoor`]). No
    /// address is looked at before whether a code is drawn: drawing one is refused without an
    /// address, so "no code" alone would hide that the network is what is missing.
    ///
    /// `lan` is the computer's address on the network as the caller last found it
    /// ([`lan_address`]): the waiting screen asks every second and looks for the address less
    /// often, so nothing is opened here.
    pub fn room_door(&self, lan: Option<IpAddr>) -> RoomDoor {
        let Some(running) = self.running.as_ref() else { return RoomDoor::Off };
        if self.here_only {
            return RoomDoor::HereOnly;
        }
        if running.local.ip().is_unspecified() && lan.is_none() {
            return RoomDoor::NoAddress;
        }
        if !running.shared.room_drawn() {
            return RoomDoor::Closed;
        }
        self.room_join_url_at(|| lan).map_or(RoomDoor::InUse, RoomDoor::Open)
    }

    /// The room phone, if one is remembered, and whether a page of it is connected now.
    pub fn room_phone(&self) -> Option<(auth::Device, bool)> {
        let phone = self.store.as_ref()?.lock().ok()?.room_phone().cloned()?;
        let connected = self.pages().iter().any(|page| page.device == phone.id);
        Some((phone, connected))
    }

    /// Whether a phone holds the room now, and which: the room phone, while a page of it is
    /// connected or it was last here less than [`ROOM_HELD_FOR`] ago (a locked phone lets its
    /// connection go within seconds, and is still the one running the room). Never a phone not
    /// heard from since this copy started: a box started overnight is nobody's.
    pub fn room_hold(&self, now: Instant) -> Option<(auth::Device, RoomHold)> {
        // The server's own reading of the hold, which its join answers by too.
        let (phone, hold) = self.shared()?.room_phone_hold(now)?;
        Some((phone, hold?))
    }

    /// Closes the room's code, if one is drawn.
    pub fn close_room(&self) {
        if let Some(shared) = self.shared() {
            shared.close_room();
        }
    }

    /// Whether a room code is drawn now, and not being used this moment.
    pub fn room_open(&self) -> bool {
        self.shared().is_some_and(|shared| shared.room_code().is_some())
    }

    /// `sp remote room release`: forgets the room phone, closing its pages with
    /// [`server::close::RELEASED`] (its page says the room was let go); its id, if one was
    /// remembered.
    pub fn release_room(&mut self) -> Option<String> {
        let id = self.store.as_ref()?.lock().ok()?.forget_room()?;
        if let Some(shared) = self.shared() {
            shared.release(&id);
        }
        crate::applog::event("remote", &format!("Released the room phone {id} at the computer."));
        Some(id)
    }

    /// Closes one page's connection; its device stays remembered.
    pub fn disconnect(&self, page: u64) {
        if let Some(shared) = self.shared() {
            shared.disconnect(page);
        }
    }

    /// `sp remote pair …`: opens a pairing for a program (a button panel's module or plugin) in
    /// `role`: to run the show, to edit too, as a page signed in with the password may, or only
    /// to read; closing any open before. The code is said here once, with the key fingerprint the
    /// program is to pin, and is never logged. Refused while Remote Control is off: nothing could
    /// pair.
    pub(crate) fn pair_for(&self, role: Role) -> Result<Reply, String> {
        // The fingerprint said is the key of the server listening now; a new key switches it
        // off and on, which closes the pairing.
        let (Some(shared), Some(fingerprint)) = (self.shared(), self.fingerprint()) else {
            return Err(t("remote.pair.switch_on", "Switch Remote Control on first: sp remote on.").to_owned());
        };
        let (code, left) = shared.open_pairing(role)?;
        crate::applog::event("remote", &format!("A pairing was opened at the computer: {}.", role.word()));
        if role == Role::Main {
            return Ok(attach_reply(&code, left, fingerprint));
        }
        Ok(pair_reply(&code, left, role, fingerprint))
    }

    /// `sp remote pair off`: closes the pairing open.
    pub(crate) fn pair_off(&self) -> Reply {
        if let Some(shared) = self.shared() {
            shared.close_pairing();
            crate::applog::event("remote", "The pairing was closed at the computer.");
        }
        Reply::done(t("remote.pair.ended", "Pairing is closed."))
    }

    /// Refused while a program couldn't pair, as Remote Control is off ([`Remote::pair_for`]).
    pub(crate) fn may_pair(&self) -> Result<(), String> {
        match (self.shared(), self.fingerprint()) {
            (Some(_), Some(_)) => Ok(()),
            _ => Err(t("remote.pair.switch_on", "Switch Remote Control on first: sp remote on.").to_owned()),
        }
    }

    /// The role of the pairing open and how long its code still works, while Remote Control
    /// is on; `None` when none is open, or its code has run out or been used.
    pub fn pairing_left(&self) -> Option<(Role, Duration)> {
        self.shared()?.pairing_left()
    }

    /// Makes the certificate again when it must be (it is running out, or the computer's own
    /// name changed), switching off and on to listen with it: looked at every ten minutes while
    /// Remote Control is on, and only while no page is connected (`pages`), which would have to
    /// accept the new one in the middle of a service, and no pairing is open, which switching
    /// off would close while its code may be being read out. A renewal keeps the key, so it
    /// loses nothing by waiting: it is looked at again as soon as the pairing has ended (its
    /// code used, run out or closed). True when it was made again.
    pub(crate) fn renew_certificate_when_due(
        &mut self,
        pages: usize,
        bridge: impl FnOnce() -> Bridge,
    ) -> Result<bool, String> {
        if !self.is_on()
            || pages > 0
            || self.pairing_left().is_some()
            || self.cert_checked.is_some_and(|at| at.elapsed() < CERT_CHECK_EVERY)
        {
            return Ok(false);
        }
        self.cert_checked = Some(Instant::now());
        let folder = self.store.as_ref().and_then(|store| store.lock().ok().map(|store| store.folder().to_owned()));
        if !folder.is_some_and(|folder| cert::needs_making(&folder, &cert::Names::now(cert::own_name()))) {
            return Ok(false);
        }
        self.off_and_on(bridge)?;
        Ok(true)
    }

    /// Makes a new certificate with a new key; with Remote Control on, it listens again with it
    /// (pages reconnect, and browsers warn again: the fingerprint is new).
    pub fn new_certificate(&mut self, bridge: impl FnOnce() -> Bridge) -> Result<(), String> {
        let folder = self
            .store
            .as_ref()
            .and_then(|s| s.lock().ok().map(|s| s.folder().to_owned()))
            .ok_or(t("remote.no_folder.short", "No data folder."))?;
        // On request the key is new too: the operator asked for what an old key can't give.
        let cert = cert::make(&folder, &cert::Names::now(cert::own_name()), true)?;
        self.fingerprint = Some(cert.fingerprint);
        crate::applog::event("remote", "Made a new certificate.");
        if self.running.is_some() {
            self.off_and_on(bridge)?;
        }
        Ok(())
    }
}

/// What `sp remote pair` was asked to do.
pub(crate) enum PairingAsked {
    /// Open a pairing for a program in this role.
    Open(Role),
    /// Close the one open.
    Close,
    /// A role that isn't built yet, with its refusal.
    NotBuilt(Box<Reply>),
}

/// The words after `remote pair` read, or how it is used.
pub(crate) fn pairing_asked(words: &[String]) -> Result<PairingAsked, String> {
    let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    Ok(PairingAsked::Open(match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["off"] => return Ok(PairingAsked::Close),
        [] => Role::Buttons,
        ["--editing"] => Role::Control,
        // A program that only reads: an overlay, a dashboard, a confidence screen.
        ["--read"] => Role::Read,
        // Attaching this box to a main desk: only here, at the box (`sp`), never from a page.
        ["--main"] => Role::Main,
        // A program on the network paired as an agent with Full control (a role of its own, its
        // token as a bearer, 12 hours, revoked by `remote forget`) isn't built: refused, so
        // nothing is paired as something else. An assistant on this computer has `sp mcp`.
        ["--agent"] => {
            return Ok(PairingAsked::NotBuilt(Box::new(Reply::refused(
                crate::commands::codes::Code::Failed,
                t(
                    "remote.pair.agent_not_built",
                    "Pairing a program as an agent isn't built yet. An AI assistant on this computer connects through sp mcp.",
                ),
            ))));
        }
        _ => return Err(PAIR_USAGE.to_owned()),
    }))
}

/// The folders a path written in words starts in. Only these are recognised inside words, so a
/// song's own words ("C /E /G", "Medley /Part 1/ Part 2") are never cut.
const PATH_ROOTS: &[&str] = &[
    "/Users/",
    "/home/",
    "/Volumes/",
    "/private/",
    "/var/",
    "/tmp/",
    "/Library/",
    "/Applications/",
    "/opt/",
    "/mnt/",
    "/media/",
    "/root/",
    "/srv/",
    "/data/",
    "/usr/",
    "/etc/",
    "/nix/",
    "file://",
    "\\\\",
];

/// Whether a path written in words starts at `at`: a home, volume or system folder (`/Users/`,
/// `file://`, a network share), or a drive letter (`C:\` or `C:/`), at the start of the words or after a
/// space, a bracket or a quote.
fn path_starts(text: &str, at: usize) -> bool {
    let bytes = text.as_bytes();
    let before = at.checked_sub(1).map(|b| bytes[b]);
    let starts = before.is_none_or(|b| matches!(b, b' ' | b'\t' | b'\n' | b'(' | b'[' | b'"' | b'\'' | b'='));
    let rest = &text[at..];
    let windows = drive_path(&bytes[at..]);
    // The stage's own description of a picture names its file whatever folder it is in.
    let picture = text[..at].ends_with("a picture (") && (bytes[at] == b'/' || windows);
    starts && (windows || picture || PATH_ROOTS.iter().any(|root| rest.starts_with(root)))
}

/// The file name a whole path ends in.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|part| !part.is_empty()).unwrap_or("")
}

/// Whether a whole string is an absolute path (`/…` or `C:\…` with a folder and a name in it).
fn is_whole_path(text: &str) -> bool {
    let absolute = text.starts_with('/') || text.starts_with("file://") || drive_path(text.as_bytes());
    absolute && !text.contains('\n') && text.matches(['/', '\\']).count() >= 2 && !text.starts_with("/thumb/")
}

fn drive_path(bytes: &[u8]) -> bool {
    matches!(bytes, [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

/// Words with every absolute path that starts in a known folder cut to its file name, for what
/// a remote page is sent: the computer's folders (and the user's name in them) stay on the
/// computer. A path ends at a closing bracket, a quote or the end of the line. Anything else
/// that has slashes in it (a song's own words) is left alone.
pub fn without_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if path_starts(text, at) {
            let end = text[at..].find([')', ']', '"', '\'', '\n']).map_or(text.len(), |len| at + len);
            out.push_str(file_name(&text[at..end]));
            at = end;
            continue;
        }
        let next = text[at..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[at..at + next]);
        at += next;
    }
    out
}

/// The same for every string in a piece of JSON, except in what is a slide's own (`raw`): its
/// words are never touched, only the file a picture in it names.
pub fn json_without_paths(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::String(text) if text.contains(['/', '\\']) => *text = without_paths(text),
        serde_json::Value::Array(items) => items.iter_mut().for_each(json_without_paths),
        serde_json::Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if key == "raw" {
                    raw_without_paths(item);
                } else {
                    json_without_paths(item);
                }
            }
        }
        _ => {}
    }
}

/// A slide's raw document: only a picture's `file` is cut to its name, when it is a path.
fn raw_without_paths(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(items) => items.iter_mut().for_each(raw_without_paths),
        serde_json::Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                match item {
                    serde_json::Value::String(file) if key == "file" && is_whole_path(file) => {
                        *file = file_name(file).to_owned();
                    }
                    _ => raw_without_paths(item),
                }
            }
        }
        _ => {}
    }
}

/// A reply as a remote page is sent it: `sp`'s, with the computer's paths cut to file names.
pub fn reply_for_page(mut reply: Reply) -> Reply {
    if reply.text.contains(['/', '\\']) {
        reply.text = without_paths(&reply.text);
    }
    json_without_paths(&mut reply.data);
    reply
}

/// Publish even the parts that are not yet due before checking a page's command.
fn check_expect_after_publish(publish: impl FnOnce(), check: impl FnOnce() -> hub::Expectation) -> Option<Reply> {
    publish();
    match check() {
        hub::Expectation::Holds => None,
        hub::Expectation::Moved(parts) => {
            let mut reply = Reply::refused(
                Code::Changed,
                t("remote.refused.moved", "That changed since this page last showed it. Look again, then try."),
            );
            reply.data = serde_json::json!({"moved": parts});
            Some(reply)
        }
        hub::Expectation::UnknownPart(name) => Some(Reply::refused(
            Code::BadRequest,
            tf(
                "remote.refused.unknown_part",
                "This page asked about a part SoftPresenter doesn't have: {part}.",
                &[("part", &name)],
            ),
        )),
    }
}

/// How long the GPU may take to hand the live preview back for the phone pages before the read
/// gives up (it is then tried again, see `server::preview_feed`). The copy waits its turn
/// behind the drawing already handed to the GPU. A graphics card is through with that in
/// milliseconds; a computer that draws with its processor (no graphics driver, or GitHub's
/// Windows machines) takes a second or two over the screens' and the window's pictures, and
/// with one second allowed nearly every read gave up just before its picture came (38 of 39,
/// measured on such a PC with a stage screen's time drawn each second; allowed longer, they took
/// 1.2 to 1.9 s), so the pages were left on the picture before. Nothing waits for it but
/// Remote Control's own reading, which looks every millisecond and never holds the device.
const PREVIEW_READ_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

/// How often it is looked, while Remote Control is on, whether its certificate must be made
/// again (it is running out, or the computer's own name changed).
const CERT_CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

/// Switching off needs no bridge.
#[cfg(test)]
fn unreachable_bridge() -> Bridge {
    Bridge::new(|_| false)
}

/// The server's way to the app through its event loop's waker: each request wakes the loop
/// with it.
fn bridge_through(waker: Option<crate::host::LoopWaker>) -> Bridge {
    let proxy = waker.map(Mutex::new);
    Bridge::new(move |asked| {
        proxy
            .as_ref()
            .and_then(|proxy| proxy.lock().ok())
            .is_some_and(|proxy| proxy.send_event(crate::AppEvent::Remote(asked)).is_ok())
    })
}

/// The words `sp remote pair` takes.
const PAIR_USAGE: &str = "remote pair [--editing | --read | --main] | remote pair off";

/// The words `sp remote listen` takes.
const LISTEN_USAGE: &str = "remote listen this-computer | remote listen network";

/// Where Remote Control listens, as `sp remote` says it.
fn listening_line(this_computer_only: bool) -> &'static str {
    if this_computer_only {
        t(
            "remote.listen.this_computer",
            "Remote Control listens on this computer only: a program here can connect; other devices can't.",
        )
    } else {
        t("remote.listen.network", "Remote Control listens on every network this computer is on.")
    }
}

/// What `sp remote listen` says: where it listens now, and how many connections closed as it
/// started again there: pages and paired programs alike, each its own connection.
fn listen_said(this_computer_only: bool, disconnected: usize) -> String {
    let said = listening_line(this_computer_only);
    if disconnected == 0 {
        return said.to_owned();
    }
    let gone = tn(
        "remote.listen.disconnected",
        disconnected as u64,
        "{n} connection was closed.",
        "{n} connections were closed.",
        &[],
    );
    format!("{said} {gone}")
}

/// Whole seconds, any part of one counted as one: a code with 119.4 s left has 120.
fn whole_seconds(left: Duration) -> u64 {
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

/// What a program paired in `role` may do, as a sentence.
fn role_sentence(role: Role) -> &'static str {
    match role {
        Role::Buttons => t("remote.pair.buttons", "It runs the show only."),
        Role::Control => t("remote.pair.editing", "It may also edit, as the phone remote does."),
        // No pairing is opened as Room (a phone joins the room by its code), but it is said too.
        Role::Room => t(
            "remote.room.may",
            "It runs the show and edits, but can't change settings, delete what is kept or quit the app.",
        ),
        Role::Main => t("remote.pair.main", "It drives this room's screens, and nothing else."),
        Role::Read => t("remote.pair.read", "It only reads what is on the screens; it can't change anything."),
    }
}

/// The key check typed at a main desk as it attaches to this box: the first 16 hex figures of
/// the key's fingerprint, in four groups (`3FA2-0B1C-9D4E-77AA`). 64 bits, so a key made to
/// match it can't be searched for ahead of time (PROTOCOL.md 6.2, step 4).
pub fn key_check(fingerprint: &str) -> String {
    let figures: String = fingerprint.chars().filter(char::is_ascii_hexdigit).take(16).collect();
    let figures = figures.to_ascii_uppercase();
    figures.as_bytes().chunks(4).map(|group| String::from_utf8_lossy(group).into_owned()).collect::<Vec<_>>().join("-")
}

/// What `sp remote pair --main` says: how long the code works, the code and the key check to type
/// at the main desk, and the same as JSON (`code`, `check`, `seconds_left`, `role`,
/// `fingerprint`).
fn attach_reply(code: &str, left: Duration, fingerprint: &str) -> Reply {
    let seconds = whole_seconds(left);
    let minutes = seconds.div_ceil(60);
    let check = key_check(fingerprint);
    let open = tn(
        "remote.pair.main_open",
        minutes,
        "Attaching is open for {n} minute: at the main computer, type the code {code} and the key check {check}.",
        "Attaching is open for {n} minutes: at the main computer, type the code {code} and the key check {check}.",
        &[("code", code), ("check", &check)],
    );
    Reply::with(
        format!("{open} {}", role_sentence(Role::Main)),
        serde_json::json!({
            "code": code,
            "check": check,
            "seconds_left": seconds,
            "role": Role::Main.word(),
            "fingerprint": fingerprint,
        }),
    )
}

/// How long the room phone holds the room after its last page went: a phone put down locked is
/// still the one running the room, and the TV stays black for it, not back on the code to scan.
pub const ROOM_HELD_FOR: Duration = Duration::from_secs(10 * 60);

/// How a phone holds the room: a page of it is connected, or it has been away this long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomHold {
    Connected,
    Away(Duration),
}

/// Whether the room phone holds the room: `connected` (a page of it is), or last here (`last`)
/// less than [`ROOM_HELD_FOR`] before `now`.
fn room_hold(connected: bool, last: Option<Instant>, now: Instant) -> Option<RoomHold> {
    if connected {
        return Some(RoomHold::Connected);
    }
    let away = now.saturating_duration_since(last?);
    (away < ROOM_HELD_FOR).then_some(RoomHold::Away(away))
}

/// Whether a phone can join the room now, and if not, why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomDoor {
    /// Remote Control is off.
    Off,
    /// It listens on this computer only: no phone reaches it.
    HereOnly,
    /// It listens on the network, but the computer has no address there.
    NoAddress,
    /// No room code is drawn.
    Closed,
    /// A phone is joining with the code this moment: the next one isn't drawn yet.
    InUse,
    /// A phone joins by opening this address.
    Open(String),
}

/// What the code in Settings › Phone remote holds, or why there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PhoneDoor {
    /// Remote Control is off.
    #[default]
    Off,
    /// It listens on this computer only: no phone reaches it.
    HereOnly,
    /// The computer has no address a phone could open.
    NoNetwork,
    /// The page's address in figures, which need nothing from the phone, and nothing else: no
    /// password and no code of any kind. Whoever has it gets to the page that asks for the password.
    Open(String),
}

/// [`Remote::address_by_ip`] for a server at `local`: never 0.0.0.0, which only says that it
/// listens on every address there is.
fn by_figures(local: std::net::SocketAddr, lan: Option<IpAddr>) -> Option<String> {
    let ip = lan.unwrap_or(local.ip());
    (!ip.is_unspecified()).then(|| format!("https://{}{}", host_of(ip), at_port(local.port())))
}

/// [`Remote::phone_door`] for a server at `local`. An address the computer gave itself, as it does
/// when the network gave it none (169.254/16), is no address for a phone.
fn phone_door_at(local: std::net::SocketAddr, lan: Option<IpAddr>) -> PhoneDoor {
    if local.ip().is_loopback() {
        return PhoneDoor::HereOnly;
    }
    let reached =
        |ip: &IpAddr| !ip.is_loopback() && !ip.is_unspecified() && !matches!(ip, IpAddr::V4(v4) if v4.is_link_local());
    match lan.filter(reached) {
        Some(ip) => PhoneDoor::Open(format!("https://{}{}", host_of(ip), at_port(local.port()))),
        None => PhoneDoor::NoNetwork,
    }
}

/// The address a phone opens to join the room: the server's scheme, an address of the computer
/// (an IPv6 one in brackets, one mapped from IPv4 as its IPv4 figures), its port and the code.
#[cfg(test)]
fn join_url(scheme: &str, ip: IpAddr, port: u16, code: &str) -> String {
    join_url_at(scheme, &host_of(ip), port, code)
}

/// The address a phone opens to join the room at `host` (an address as [`host_of`] writes it,
/// or the public name): the port left out on 443.
fn join_url_at(scheme: &str, host: &str, port: u16, code: &str) -> String {
    format!("{scheme}://{host}{}/join/{code}", at_port(port))
}

/// An address as a URL holds it: IPv6 in brackets, one mapped from IPv4 as its IPv4 figures.
fn host_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => format!("[{v6}]"),
        },
        IpAddr::V4(v4) => v4.to_string(),
    }
}

/// What `sp remote room` (the words after `room`) says: a code drawn and the address to open
/// with it (`open`), the room phone and whether it is connected (`status`, never its token nor
/// the code), or the room phone forgotten (`release`); the same as JSON.
fn room_status_reply(open: bool, phone: Option<(auth::Device, bool)>, held: Option<RoomHold>, now: u64) -> Reply {
    let name = phone.as_ref().map_or("", |(device, _)| device.name.as_str());
    let held_said = held.map(|hold| match hold {
        RoomHold::Connected => tf("remote.room.held_connected", "Held by {name} (connected).", &[("name", name)]),
        RoomHold::Away(away) => tn(
            "remote.room.held_away",
            away.as_secs() / 60,
            "Held by {name}, away for {n} minute.",
            "Held by {name}, away for {n} minutes.",
            &[("name", name)],
        ),
    });
    let code = if let Some(held) = &held_said {
        held.as_str()
    } else if open {
        t("remote.room.open", "A room code is drawn: a phone may join while nothing is on the screens.")
    } else {
        t("remote.room.closed", "No room code is drawn: sp remote room open.")
    };
    let mut lines = vec![code.to_owned()];
    match &phone {
        None => lines.push(t("remote.room.no_phone", "No room phone is remembered.").to_owned()),
        Some((device, true)) => lines.push(tf(
            "remote.room.phone_connected",
            "Room phone {id}: {name}, connected.",
            &[("id", &device.id), ("name", &device.name)],
        )),
        Some((device, false)) => {
            let minutes = now.saturating_sub(device.last_seen) / 60;
            lines.push(tn(
                "remote.room.phone_seen",
                minutes,
                "Room phone {id}: {name}, not connected; last seen {n} minute ago.",
                "Room phone {id}: {name}, not connected; last seen {n} minutes ago.",
                &[("id", &device.id), ("name", &device.name)],
            ));
        }
    }
    let phone = phone.map(|(device, connected)| {
        serde_json::json!({
            "id": device.id,
            "name": device.name,
            "connected": connected,
            "last_seen": device.last_seen,
            "ip": device.ip,
        })
    });
    let held = held.map(|hold| match hold {
        RoomHold::Connected => serde_json::json!({"connected": true}),
        RoomHold::Away(away) => serde_json::json!({"connected": false, "away_seconds": away.as_secs()}),
    });
    let mut data = serde_json::json!({"open": open, "phone": phone});
    // Said only of a room that is held (a copy with a window of its own never is).
    if let Some(held) = held {
        data["held"] = held;
    }
    Reply::with(lines.join("\n"), data)
}

/// How `sp remote room` is said.
const ROOM_USAGE: &str = "remote room open | remote room status | remote room release";

/// How `sp remote name` is said.
const NAME_USAGE: &str =
    "remote name [status] | remote name csr NAME | remote name install /full/path/chain.pem | remote name release";

/// What `sp remote pair` says of the pairing it opened: how long its code works and the code,
/// what a program that types it may do, and the key fingerprint the program is to pin; the same
/// as JSON (`code`, `seconds_left`, `role`, `fingerprint`).
fn pair_reply(code: &str, left: Duration, role: Role, fingerprint: &str) -> Reply {
    let seconds = whole_seconds(left);
    let minutes = seconds.div_ceil(60);
    let open = tn(
        "remote.pair.open",
        minutes,
        "Pairing is open for {n} minute: type {code} into the program being paired.",
        "Pairing is open for {n} minutes: type {code} into the program being paired.",
        &[("code", code)],
    );
    let key =
        tf("remote.pair.fingerprint", "Key fingerprint (SHA-256): {fingerprint}", &[("fingerprint", fingerprint)]);
    Reply::with(
        format!("{open} {} {key}", role_sentence(role)),
        serde_json::json!({"code": code, "seconds_left": seconds, "role": role.word(), "fingerprint": fingerprint}),
    )
}

/// The pairing open, as `sp remote` says it: how long its code still works and what a program
/// that types it may do (never the code itself).
fn pairing_line(role: Role, left: Duration) -> String {
    let seconds = whole_seconds(left);
    let open =
        tn("remote.pair.left", seconds, "Pairing is open: {n} second left.", "Pairing is open: {n} seconds left.", &[]);
    format!("{open} {}", role_sentence(role))
}

/// The devices remembered as `sp remote` lists them, the pages signed in with the password
/// first, then the programs paired, then the room phone: a line each, a program's name (and the
/// room phone's) followed by what it may do
/// (a page signed in with the password is Control too, so only the list it is in tells them
/// apart), and the same as JSON, with each one's role and whether it paired. Never a token's
/// hash.
fn listed_devices(saved: &auth::Saved) -> (Vec<String>, Vec<serde_json::Value>) {
    let every = saved
        .devices
        .iter()
        .map(|device| (device, false))
        .chain(saved.paired.iter().map(|device| (device, true)))
        .chain(saved.room.iter().map(|device| (device, false)))
        .chain(saved.main.iter().map(|device| (device, true)))
        .chain(saved.read.iter().map(|device| (device, true)));
    every
        .map(|(device, paired)| {
            let listed =
                tf("remote.device.listed", "Device {id}: {name}", &[("id", &device.id), ("name", &device.name)]);
            let line = match (paired, device.role) {
                (_, Role::Room) => format!("{listed} {}", t("remote.device.room", "(room phone)")),
                (_, Role::Main) => format!("{listed} {}", t("remote.device.main", "(main computer)")),
                (_, Role::Read) => format!("{listed} {}", t("remote.device.reads_only", "(only reads)")),
                (false, _) => listed,
                (true, Role::Buttons) => format!("{listed} {}", t("remote.device.runs_the_show", "(runs the show)")),
                (true, Role::Control) => format!("{listed} {}", t("remote.device.may_edit", "(may edit)")),
            };
            let json = serde_json::json!({
                "id": device.id,
                "name": device.name,
                "first_seen": device.first_seen,
                "last_seen": device.last_seen,
                "ip": device.ip,
                "role": device.role.word(),
                "paired": paired,
            });
            (line, json)
        })
        .unzip()
}

/// Refuses what is done at the computer only to whoever else asks for it.
pub(crate) fn at_the_computer(asked: crate::outputs::Asked, what: policy::AtComputer) -> Result<(), String> {
    use crate::outputs::Asked;
    match asked {
        Asked::Computer => Ok(()),
        // The page's words name the page; an assistant is told plainly.
        Asked::Page | Asked::Device => Err(what.words().to_owned()),
        Asked::Assistant => Err("That is done at the computer, never by an AI assistant.".to_owned()),
    }
}

impl crate::App {
    /// Refuses, while a remote page's command runs (or an AI assistant's, `mcp`), what would open
    /// a file or folder on the computer: called where each such command opens it, behind the
    /// policy's own refusal.
    pub(crate) fn only_at_the_computer(&self, what: policy::AtComputer) -> Result<(), String> {
        at_the_computer(self.asked_by(), what)
    }

    /// `remote [status] | on | off | port N | listen this-computer|network | certificate new`, and
    /// what is under `overlays`, `room` and `name`: Remote Control from the command line (never
    /// from a remote page: see `policy`). `remote password | forget ID|all | disconnect N | pair
    /// [--editing | --read | --main] | pair off` are carried out by plan and apply
    /// (`commands::remote`).
    pub(crate) fn ctl_remote(&mut self, args: &[String]) -> Result<Reply, String> {
        let word = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        // `listen` says where it listens in its own first line, and the address to open after it.
        let mut told_where = false;
        let said = match word.as_str() {
            "" | "status" => None,
            "on" => {
                self.remote_switch(true)?;
                None
            }
            "off" => {
                self.remote_switch(false)?;
                None
            }
            "port" => {
                let port = args.get(2).and_then(|w| w.parse::<u16>().ok()).ok_or("remote port N   (1024 to 65535)")?;
                let bridge = self.remote_bridge();
                self.remote.set_port(port, move || bridge)?;
                self.remote_preview_source();
                Some(format!("Remote Control's port is {port}."))
            }
            "listen" => {
                let bridge = self.remote_bridge();
                let said = self.remote.listen(&args[2..], move || bridge)?;
                self.remote_preview_source();
                told_where = true;
                Some(said)
            }
            // Its own reply: the new key's fingerprint.
            "certificate" if args.len() == 3 && args[2].eq_ignore_ascii_case("new") => {
                return self.remote_certificate_new();
            }
            // Words no row of `remote pair` takes (`remote pair off now`, `--agent`).
            "pair" => {
                return match pairing_asked(&args[2..])? {
                    PairingAsked::NotBuilt(refused) => Ok(*refused),
                    _ => Err(PAIR_USAGE.to_owned()),
                };
            }
            // Its own reply: where the overlay pages are.
            "overlays" => return self.remote_overlays(&args[2..]),
            // Its own reply: the address with the room's code, or the room phone.
            "room" => return self.remote_room(&args[2..]),
            // Its own reply: a request, a certificate installed or released, or the name's line.
            "name" => return self.remote_name(&args[2..]),
            _ => {
                return Err("remote [status] | on | off | port N | listen this-computer|network | password | forget \
                            ID|all | disconnect N | certificate new | pair [--editing | --read] | pair off | \
                            overlays [status|on|off|port N|pair [off]|logo FILE|off|custom [example]] | \
                            room open|status|release | name [status] | name csr NAME | name install FILE | name release"
                    .to_owned());
            }
        };
        Ok(self.remote_said(said, told_where))
    }

    /// Remote Control's status, after what a command did (`said`; it says where Remote Control
    /// listens itself when `told_where`): whether it is on, its address, the pages connected and
    /// the devices remembered.
    pub(crate) fn remote_said(&self, said: Option<String>, told_where: bool) -> Reply {
        let (page_lines, pages): (Vec<_>, Vec<_>) = self
            .remote
            .pages()
            .iter()
            .map(|page| {
                let since = page.since.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                let at = crate::when::local_at(since as i64).map(|at| at.strftime("%H:%M").to_string());
                let name = if page.name.is_empty() { &page.device } else { &page.name };
                let mut line = format!("  page {}: {name} ({})", page.id, page.ip);
                if let Some(at) = at {
                    line.push_str(", since ");
                    line.push_str(&at);
                }
                let json = serde_json::json!({"id": page.id, "device": page.device, "name": page.name, "ip": page.ip.to_string(), "since": since});
                (line, json)
            })
            .unzip();
        let (device_lines, devices) = listed_devices(&self.remote.saved().unwrap_or_default());
        let pairing = self.remote.pairing_left();
        let address = self.remote.address();
        let address_ip = self.remote.address_by_ip().filter(|ip| address.as_ref() != Some(ip));
        // While on, where the server running listens; while off, where it is kept to.
        let listens_here = self.remote.listens_here();
        let open = |address: &str| format!("Remote Control is on: open {address}");
        // On, with neither a name nor an address on a network: there is nothing to open yet.
        let nowhere = self.remote.is_on() && address.is_none();
        let no_address = || "Remote Control is on, but this computer has no address on a network.".to_owned();
        let mut lines = vec![match (&address, said) {
            (_, Some(said)) => said,
            (Some(address), None) => open(address),
            (None, None) if nowhere => no_address(),
            (None, None) => "Remote Control is off.".to_owned(),
        }];
        if told_where {
            lines.push(match &address {
                Some(address) => open(address),
                None if nowhere => no_address(),
                None => t("remote.off", "Remote Control is off.").to_owned(),
            });
        }
        if let Some(ip) = &address_ip {
            lines.push(format!("By address: {ip} (the browser may warn again if the address changes)"));
        }
        if !told_where {
            lines.push(listening_line(listens_here).to_owned());
        }
        if let Some(fingerprint) = self.remote.fingerprint().filter(|_| self.remote.is_on()) {
            lines.push(format!("Key fingerprint (SHA-256): {fingerprint}"));
        }
        if let Some(problem) = self.remote.port_problem.as_ref().filter(|_| self.remote.is_on()) {
            lines
                .push(format!("Port {ROOM_PORT} couldn't be used, so it listens on {}: {problem}", self.remote.port()));
        }
        let name = self.remote.name_said();
        if let Some((line, _)) = &name {
            lines.push(line.clone());
        }
        if let Some((role, left)) = pairing {
            lines.push(pairing_line(role, left));
        }
        if self.remote.password_short() {
            lines.push(format!(
                "The password is shorter than {} characters: set a new one (echo \"$PASSWORD\" | sp remote password).",
                auth::SHORTEST_PASSWORD
            ));
        }
        if !self.remote.has_password() {
            lines.push("No password is set: echo \"$PASSWORD\" | sp remote password".to_owned());
        }
        lines.push(format!("Pages connected: {}   Devices remembered: {}", pages.len(), devices.len()));
        lines.extend(page_lines);
        lines.extend(device_lines);
        Reply::with(
            lines.join("\n"),
            serde_json::json!({
                "on": self.remote.is_on(),
                "port": self.remote.running.as_ref().map_or(self.remote.port(), |running| running.local.port()),
                "port_problem": self.remote.port_problem.as_ref().filter(|_| self.remote.is_on()),
                "name": name.map(|(_, json)| json),
                "listen": if listens_here { "this-computer" } else { "network" },
                "address": address,
                "address_by_ip": address_ip,
                "fingerprint": self.remote.fingerprint().filter(|_| self.remote.is_on()),
                "password_set": self.remote.has_password(),
                "password_short": self.remote.password_short(),
                "pages": pages,
                "devices": devices,
                "pairing": pairing.map(|(role, left)| {
                    serde_json::json!({"role": role.word(), "seconds_left": whole_seconds(left)})
                }),
            }),
        )
    }

    /// `sp remote room open|status|release` (the words after `room`): draws the room's code and
    /// says the address a phone opens with it (said here only, never logged), says whether a room
    /// phone is remembered and connected, or forgets it.
    fn remote_room(&mut self, words: &[String]) -> Result<Reply, String> {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["open"] => {
                let url = self.remote.open_room()?;
                let said = tf(
                    "remote.room.opened",
                    "A phone joins the room by opening {url} while nothing is on the screens. The code works once; then a new one is drawn.",
                    &[("url", &url)],
                );
                Ok(Reply::with(said, serde_json::json!({"url": url})))
            }
            ["status"] | [] => {
                // Only a copy that runs its screens only is held by its phone.
                let held = crate::screens_only::on().then(|| self.remote.room_hold(Instant::now())).flatten();
                let held = held.map(|(_, hold)| hold);
                Ok(room_status_reply(self.remote.room_open(), self.remote.room_phone(), held, auth::now_seconds()))
            }
            ["release"] => Ok(match self.remote.release_room() {
                Some(id) => Reply::with(
                    tf(
                        "remote.room.released",
                        "Room phone {id} is forgotten: it scans the room's code to join again.",
                        &[("id", &id)],
                    ),
                    serde_json::json!({"released": true}),
                ),
                None => Reply::with(
                    t("remote.room.no_phone", "No room phone is remembered.").to_owned(),
                    serde_json::json!({"released": false}),
                ),
            }),
            _ => Err(ROOM_USAGE.to_owned()),
        }
    }

    /// `sp remote name [status] | csr NAME | install FILE | release` (the words after `name`):
    /// the public name's line, a request for a certificate for NAME (PEM, said here), a chain
    /// installed, or the certificate released.
    fn remote_name(&mut self, words: &[String]) -> Result<Reply, String> {
        let first = words.first().map(|word| word.to_lowercase()).unwrap_or_default();
        match (first.as_str(), &words[words.len().min(1)..]) {
            ("" | "status", []) => Ok(match self.remote.name_said() {
                Some((line, json)) => Reply::with(line, json),
                None => Reply::with("No public certificate is kept.".to_owned(), serde_json::Value::Null),
            }),
            ("csr", [name]) => {
                let csr = self.remote.name_request(name)?;
                Ok(Reply::with(csr.trim_end().to_owned(), serde_json::json!({"csr": csr})))
            }
            ("install", [file]) => {
                let about = self.remote.name_install(file)?;
                let said = format!(
                    "Installed the certificate for {}, until {}. New connections to that name get it at once.",
                    about.name,
                    name::when(about.not_after)
                );
                Ok(Reply::with(said, serde_json::json!({"host": about.name, "until": about.not_after})))
            }
            ("release", []) => {
                let had = self.remote.name_release()?;
                let said = if had { "The public certificate is removed." } else { "No public certificate was kept." };
                Ok(Reply::with(said.to_owned(), serde_json::json!({"released": had})))
            }
            _ => Err(NAME_USAGE.to_owned()),
        }
    }

    /// Whether anything is on the audience screens now, as the window's layer keys show it (a
    /// slide, media, props, a message or an announcement): a phone may join the room only while
    /// nothing is. A screens-only copy has no window but keeps the same state, so it is told the
    /// same way. Before the app has started, it can't be told, so it counts as in use.
    pub(crate) fn audience_screens_in_use(&self) -> bool {
        self.running.as_ref().is_none_or(|running| crate::studio::on_audience_screens(&self.show, &running.home_state))
    }

    /// The server's way to this app: each request wakes the event loop with it.
    pub(crate) fn remote_bridge(&self) -> Bridge {
        bridge_through(self.waker.clone())
    }

    /// Switches Remote Control on or off, and says so in the log; with it on, the live preview
    /// is read for pages from the window's own textures.
    pub(crate) fn remote_switch(&mut self, on: bool) -> Result<(), String> {
        // Switched by hand meanwhile: a password still being set switches nothing afterwards.
        self.remote.on_with_password = false;
        let bridge = self.remote_bridge();
        self.remote.switch(on, move || bridge)?;
        self.remote_preview_source();
        Ok(())
    }

    /// Gives the server the way to read the live preview back: the two textures the output thread
    /// draws it into, turn about, and which holds the newest. (See [`PREVIEW_READ_WITHIN`] for
    /// how long a read may take.)
    pub(crate) fn remote_preview_source(&mut self) {
        let Some(shared) = self.remote.shared().cloned() else { return };
        let Some(running) = self.running.as_ref() else { return };
        let Some(output) = running.output.as_ref() else { return };
        let newest = output.live_preview_shared();
        let read_from = newest.clone();
        let textures = running.live_textures.clone();
        let (device, queue) = (running.gpu.device.clone(), running.gpu.queue.clone());
        shared.set_preview_read(Some(Arc::new(move || {
            let (front, drawn) = read_from.newest();
            if drawn == 0 {
                return None;
            }
            let texture = textures.get(front)?;
            // A screen shown with no texture (on a display's planes) gives its picture as it
            // was painted: made as small as the preview's textures here, when a page asks.
            if let Some(shown) = read_from.pixels() {
                let (width, height) = (texture.width(), texture.height());
                let pixels = shown.small((width, height))?;
                return Some(server::Rgba { width, height, pixels });
            }
            let pixels = sp_render::read_pixels_gently(&device, &queue, texture, PREVIEW_READ_WITHIN).ok()?;
            Some(server::Rgba { width: texture.width(), height: texture.height(), pixels })
        })));
        let shared = Arc::downgrade(&shared);
        newest.listen_for_remote_preview(Arc::new(move |drawn| {
            if let Some(shared) = shared.upgrade() {
                shared.preview_drawn(drawn);
            }
        }));
    }

    /// Something the server asked of the main thread.
    pub(crate) fn remote_event(&mut self, el: &dyn crate::host::Host, asked: ToApp) {
        if asked.given_up() {
            crate::applog::event("remote", "a page's command waited too long for the app: not carried out");
            return;
        }
        match asked {
            ToApp::Command { caller, mut args, expect, if_rev, ask, dry_run, reply } => {
                let now = Instant::now();
                // Spend the token even if the command is later refused (for example by expect);
                // never on a dry run, which asks nothing and carries nothing out.
                let confirmation = if asks::asked_of(caller.role) && !dry_run {
                    self.remote.asks.take(ask.as_deref(), now)
                } else {
                    None
                };
                // The policy was checked by the server; checked again here, where it counts, and
                // with what is on screen, which only the main thread knows.
                let ndi_on_screen = self.live_ndi_item().is_some();
                // While the main desk drives this room, its phone, and any program paired with
                // it, only watches; an admin acts.
                let asker = crate::room::follow::Asker::of_device(caller.role, caller.via);
                // Read once: what the command is let in for is what it is carried out by.
                let main_connected = self.room_main_in_control();
                let main_drives = crate::room::follow::refused_while_main_drives(asker, &args, main_connected);
                let room_box = self.remote.shared().is_some_and(|shared| shared.is_room_box());
                match policy::refusal_here(caller.role, caller.via, room_box, &args)
                    .or_else(|| {
                        policy::refusal_on_screen(caller.role, &args, ndi_on_screen)
                            .map(|refused| (Code::RefusedRole, refused))
                    })
                    .or_else(|| self.refused_at_a_room_box(caller.role, caller.via, &args))
                {
                    Some((code, refused)) if dry_run => {
                        let _ = reply.send(reply_for_page(crate::control::dry::refused(code, refused)));
                    }
                    Some((code, refused)) => {
                        let _ = reply.send(Reply::refused(code, refused));
                    }
                    None if main_drives && dry_run => {
                        let refused = crate::room::follow::main_in_control().to_owned();
                        let _ = reply.send(reply_for_page(crate::control::dry::refused(Code::RefusedRole, refused)));
                    }
                    // A dry run, allowed: a playlist change's plan, or for any other command what
                    // needs no change looked at; nothing carried out.
                    // What the window asks first is said, never asked (no token is made or spent).
                    None if dry_run => {
                        let asks_first = asks::asked_of(caller.role) && asks::window_asks(self, &args).is_some();
                        let reader = Reader::Page { role: caller.role, via: caller.via };
                        // A page's, while it is planned as while it is carried out: what is only
                        // for the computer is refused in its plan.
                        self.remote_call = true;
                        self.remote_from = Some((caller.role, caller.via));
                        self.remote.page_seen = caller.seen;
                        let answer = self.dry_run(&args, if_rev.as_ref(), asks_first, reader);
                        self.remote_call = false;
                        self.remote_from = None;
                        self.remote.page_seen = None;
                        let _ = reply.send(reply_for_page(answer));
                    }
                    None if main_drives => {
                        let _ = reply.send(crate::room::follow::refused_main_in_control());
                    }
                    None => {
                        if let Some(expect) = expect {
                            let Some(shared) = self.remote.shared().cloned() else {
                                let _ = reply.send(Reply::refused(
                                    Code::SignedOut,
                                    t("remote.error.signed_out", "This device has been signed out."),
                                ));
                                return;
                            };
                            if let Some(refused) = check_expect_after_publish(
                                || {
                                    self.tick_remote_state(true);
                                },
                                || shared.check_expect(&expect),
                            ) {
                                let _ = reply.send(refused);
                                return;
                            }
                        }
                        if asks::asked_of(caller.role)
                            && let Some(ask) = asks::window_asks(self, &args)
                        {
                            if let Err(answer) =
                                self.remote.asks.confirm(&caller.device, &mut args, ask, confirmation, Instant::now())
                            {
                                let _ = reply.send(reply_for_page(answer));
                                return;
                            }
                            // A window-only command has had its --yes removed. Check the final
                            // shape, including the rule that reload must name one song.
                            if let Some((code, refused)) = policy::refusal_by_coded(caller.role, caller.via, &args) {
                                let _ = reply.send(Reply::refused(code, refused));
                                return;
                            }
                        }
                        // Done only if what it names is as the page read it (`if_rev`), and
                        // named only if the page may read it.
                        let reader = Reader::Page { role: caller.role, via: caller.via };
                        if let Some(refused) = self.refused_by_if_rev(if_rev.as_ref(), reader) {
                            let _ = reply.send(reply_for_page(refused));
                            return;
                        }
                        let from = format!("{} ({}, {})", caller.name, caller.device, caller.ip);
                        // Files and folders on the computer stay closed while it runs, at the
                        // places they would be opened, whatever words reached the handler.
                        self.remote_call = true;
                        self.remote.page_seen = caller.seen;
                        // The admin's commands are a password sign-in's alone, here too
                        // (`outputs::Asked`), and who is a Room box's admin (`App::room_asker`).
                        self.remote_from = Some((caller.role, caller.via));
                        self.remote_main_connected = Some(main_connected);
                        self.acting_device = Some(caller.device.clone());
                        // A change's reply says the state's version with it in, published first
                        // (`run_control`), so the page can wait for its change to show.
                        let engine = self.show_state.clone();
                        let reads = crate::control::only_reads(&args) || crate::live_values::is_reading(&args);
                        let by = crate::By::of_page(caller.role, caller.name);
                        self.run_control(el, &args, Some(&from), by, true, move |mut answer| {
                            if answer.ok && !reads {
                                answer.put("state", Self::page_state(&engine));
                            }
                            let _ = reply.send(reply_for_page(answer));
                        });
                        self.remote_call = false;
                        self.remote_from = None;
                        self.remote_main_connected = None;
                        self.remote.page_seen = None;
                    }
                }
            }
            ToApp::Thumb { slide, version, look, reply } => {
                self.remote.thumbs_reading.retain(|(request, _)| !request.reply.is_closed());
                self.remote.thumbs_waiting.retain(|request| !request.reply.is_closed());
                if self.remote.thumbs_waiting.len() + self.remote.thumbs_reading.len() >= MOST_WAITING_THUMBS {
                    let _ = reply.send(server::Thumbed::Busy);
                } else {
                    self.remote.thumbs_waiting.push_back(ThumbRequest { slide, version, look, reply });
                }
            }
            ToApp::Refresh { reply } => {
                self.tick_remote_state(true);
                let _ = reply.send(());
            }
            // Seen by `tick_remote`, which runs once the event loop has nothing else to do.
            ToApp::Pages => {}
            ToApp::ScreensInUse { reply } => {
                // A box that still shows the picture of a main that has gone: a phone may join over
                // it, whatever its own show has behind it, once the room isn't kept for the main.
                let in_use = if self.room_following() {
                    self.remote.main_holds(Instant::now())
                } else {
                    self.audience_screens_in_use()
                };
                let _ = reply.send(in_use);
            }
            ToApp::Room => {
                // The gate shut or opened: the screens go by another audience switch now.
                if self.room_followed() {
                    self.sync_screens(el);
                }
            }
            ToApp::Uploaded { reply, .. } if self.safety.copying_at_quit() => {
                let _ = reply.send(Reply::refused(Code::NotReady, crate::control::closing_words()));
            }
            ToApp::Uploaded { caller, file, placed, reply } => {
                let answer = self.media_sent(&caller, &file, placed);
                // One whose picture is still being read may yet turn out not to be readable: the
                // page is told once it is known (`upload_read`).
                let reading = self
                    .show
                    .media()
                    .iter()
                    .find(|item| item.path == file)
                    .map(|item| item.id)
                    .filter(|id| answer.ok && self.added_by_hand.contains(id));
                match reading {
                    Some(id) => self.remote.uploads_reading.push(UploadReading { id, file, answer, reply }),
                    None => {
                        let _ = reply.send(reply_for_page(answer));
                    }
                }
            }
        }
    }

    /// Refused at a Room box to a room phone, a paired program or a Stream Deck key, though
    /// elsewhere its role may send it: what the box's admin keeps
    /// (`commands::policy::refused_by_room_box`), and changing a theme one of the audience screens draws
    /// with as its own, which is that screen's setup ([`App::edits_a_screens_own_theme`]; a room
    /// phone's anywhere). And on an ordinary computer, to every page and device, what is only a Room
    /// box's to leave to them (`Opens::only_at_a_box`). With its reply's code; `None` when it may.
    pub(crate) fn refused_at_a_room_box(
        &self,
        role: policy::Role,
        via: policy::Via,
        args: &[String],
    ) -> Option<(Code, String)> {
        let room_box = self.remote.shared().is_some_and(|shared| shared.is_room_box());
        if let Some(refused) = crate::commands::policy::refused_by_room_box(role, via, room_box, args) {
            return Some((refused.code, refused.words()));
        }
        if role == Role::Room
            && let Some(parsed) = crate::commands::resolve::resolve(args)
        {
            // What is on the screens isn't deleted from under them by a phone.
            if parsed.spec.id == "media.delete"
                && let Some(name) = self.media_on_the_screens(parsed.rest())
            {
                return Some((
                    Code::RefusedRole,
                    tf(
                        "remote.media.on_screen",
                        "{name} is on the screens now. Take it off first, then delete it.",
                        &[("name", &crate::i18n::quoted(&name))],
                    ),
                ));
            }
        }
        if role != Role::Room && (!room_box || via == policy::Via::Password) {
            return None;
        }
        self.edits_a_screens_own_theme(args).then(|| policy::refused_as_a_screens_setup(role, args))
    }

    /// Of the media these words name (`media delete`'s), one that is on the screens now, behind the
    /// words or as an announcement: its name.
    fn media_on_the_screens(&self, named: &[String]) -> Option<String> {
        let named: Vec<String> = named.iter().filter(|word| *word != "--yes").cloned().collect();
        let bin = self.show.media();
        let announced = self.running.as_ref().and_then(|running| match running.home_state.announcement_live {
            Some((crate::announcements::Announce::Media(id), _)) => Some(id),
            _ => None,
        });
        let places = crate::control::find_media_many(bin, &named).ok()?;
        places
            .into_iter()
            .find(|at| self.show.live_media() == Some(*at) || announced == Some(bin[*at].id))
            .map(|at| bin[at].name.clone())
    }

    /// Whether a page sent this item, and hasn't been told yet if it could be read.
    pub(crate) fn upload_waits(&self, id: sp_model::Uuid) -> bool {
        self.remote.uploads_reading.iter().any(|upload| upload.id == id)
    }

    /// An item just added was read, or not (`problem`): each page that sent it is answered.
    pub(crate) fn upload_read(&mut self, id: sp_model::Uuid, problem: Option<&str>) {
        let (read, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.remote.uploads_reading).into_iter().partition(|upload| upload.id == id);
        self.remote.uploads_reading = waiting;
        for UploadReading { file, answer, reply, .. } in read {
            let answer = match problem {
                None => answer,
                Some(problem) => not_added(&file, problem),
            };
            let _ = reply.send(reply_for_page(answer));
        }
    }

    /// A picture or video a page sent (`server::upload`), in the Media folder now: added to the
    /// media bin as a file dropped on the window is, and said in the log with who sent it. One
    /// that can't be added is taken away again, so nothing is left in the folder that the bin
    /// doesn't show.
    fn media_sent(&mut self, caller: &server::Caller, file: &Path, placed: bool) -> Reply {
        let name = file.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let from = format!("{} ({}, {})", caller.name, caller.device, caller.ip);
        // Checked by the server before any of it was kept, and again here, where it counts: the
        // main computer may have come in while the file came.
        let asker = crate::room::follow::Asker::of_device(caller.role, caller.via);
        if crate::room::follow::upload_refused_while_main_drives(asker, self.room_main_in_control()) {
            if placed {
                let _ = std::fs::remove_file(file);
            }
            crate::applog::event("remote", &format!("{from} sent {name}: not kept, the main computer is in control"));
            return crate::room::follow::refused_main_in_control();
        }
        // Never into the media playlist open in this computer's window, which may be playing: what
        // a phone sends comes up only once somebody shows it.
        match self.add_media_file_to(file, None, &Default::default()) {
            Ok(fresh) => {
                let said = if fresh { "added to the media bin" } else { "in the media bin already" };
                crate::applog::event("remote", &format!("{from} sent {name}: {said}"));
                self.remote_bin_changed();
                let item = self.show.media().iter().find(|item| item.path == file);
                let data =
                    serde_json::json!({"id": item.map(|item| item.id), "name": item.map(|item| item.name.clone())});
                let text = if fresh {
                    tf("remote.media.added", "Added {name} to the media bin.", &[("name", &name)])
                } else {
                    tf("remote.upload.already", "{name} is in the media bin already.", &[("name", &name)])
                };
                Reply::with(text, data)
            }
            Err(problem) => {
                // (Kept while it waits for FFmpeg, to be added then.)
                self.delete_sent_file(file);
                crate::applog::problem("remote", &format!("{from} sent {name}, which couldn't be added: {problem}"));
                not_added(file, &problem)
            }
        }
    }

    /// Does what Settings › Remote Control asked, keeps its pane up to date while it shows,
    /// publishes the state for pages and draws the slides they asked for. Says when to look again.
    pub(crate) fn tick_remote(&mut self) -> Option<Instant> {
        // Left on when the app last closed (or a room box's first start): on, once the window is
        // there.
        if !self.remote_started && self.running.is_some() {
            self.remote_started = true;
            if self.remote.wanted_on()
                && let Err(problem) = self.remote_switch(true)
            {
                self.remote.problem = Some(problem.clone());
                crate::applog::problem("remote", &format!("Could not switch Remote Control on: {problem}"));
            }
            self.overlays_start_as_kept();
        }
        let asked = self.running.as_mut().and_then(|r| r.home_state.remote.request.take());
        if let Some(asked) = asked {
            let outcome = match asked {
                Request::Switch(on) => self.remote_switch(on).map(|()| None),
                Request::Port(port) => {
                    let bridge = self.remote_bridge();
                    let changed = self
                        .remote
                        .set_port(port, move || bridge)
                        .map(|()| Some(tf("remote.port.done", "Port {port} it is.", &[("port", &port.to_string())])));
                    self.remote_preview_source();
                    changed
                }
                Request::Password(password) => {
                    self.remote.set_password(password);
                    Ok(None)
                }
                Request::FirstPassword(password) => {
                    self.remote.set_password(password);
                    self.remote.on_with_password = true;
                    Ok(None)
                }
                Request::Forget(id) => {
                    self.remote.forget(&id).map(|_| None).map_err(|problem| forgotten_unsaved(&problem))
                }
                Request::ForgetAll => {
                    self.remote.forget_all().map(|()| None).map_err(|problem| forgotten_unsaved(&problem))
                }
                Request::Disconnect(page) => {
                    self.remote.disconnect(page);
                    Ok(None)
                }
                Request::Overlays(ask) => self.overlays_asked(ask),
                Request::NewCertificate => {
                    let bridge = self.remote_bridge();
                    let made = self
                        .remote
                        .new_certificate(move || bridge)
                        .map(|()| Some(t("remote.cert.made", "A new certificate is made.").to_owned()));
                    self.remote_preview_source();
                    made
                }
            };
            let said = match outcome {
                Ok(said) => said.map(|said| (said, false)),
                Err(problem) => Some((problem, true)),
            };
            if let Some(running) = self.running.as_mut() {
                running.home_state.remote.said = said;
                running.home_window.request_redraw();
            }
        }
        if let Some(news) = self.remote.password_news() {
            let switch_on = std::mem::take(&mut self.remote.on_with_password);
            let said = match news {
                // The first password: the code to scan stands there now, and says enough.
                Ok(_) if switch_on => self.remote_switch(true).err().map(|problem| (problem, true)),
                Ok(said) => Some((said, false)),
                Err(problem) => Some((problem, true)),
            };
            if let Some(running) = self.running.as_mut() {
                running.home_state.remote.said = said;
                running.home_window.request_redraw();
            }
        }
        // Devices forgotten (here, by `sp`, or by signing out on a page), or Remote Control
        // switched off or on, that couldn't be saved:
        // said once in the notices, which a remote page can't clear, and again once they are.
        let (news, forgotten_at) = self.remote.save_narrowed();
        if let Some(news) = news
            && let Some(running) = self.running.as_mut()
        {
            match news {
                Err(problem) => running.home_state.notices.secure(crate::notices::Kind::Trouble, problem),
                Ok(()) => running.home_state.notices.info(tf(
                    "notices.save.saved_now",
                    "{name} is saved now.",
                    &[("name", t("remote.title", "Remote Control"))],
                )),
            }
            running.home_window.request_redraw();
        }
        // The pane shows the settings, devices and pages as they are now, while it is open; the
        // window is drawn again when the pages connected change.
        let pages = self.remote.page_count();
        let wrong = self.remote.shared().map_or(0, |shared| shared.wrong_passwords_lately());
        // Wrong passwords coming again and again are said once in the notices, which a remote
        // page can't clear; said again only after they stopped for the hour.
        if wrong >= WRONG_TO_SAY && !self.remote.wrong_said {
            self.remote.wrong_said = true;
            if let Some(running) = self.running.as_mut() {
                running.home_state.notices.secure(crate::notices::Kind::Warning, wrong_notice());
                running.home_window.request_redraw();
            }
        } else if wrong == 0 {
            self.remote.wrong_said = false;
        }
        let showing = self.running.as_ref().is_some_and(|r| {
            r.home_state.preferences_open && r.home_state.preferences_pane == crate::home::Pane::PhoneRemote
        });
        let view_at = showing.then(|| Instant::now() + std::time::Duration::from_secs(1));
        if showing
            || self.running.as_ref().is_some_and(|r| r.home_state.remote.on != self.remote.is_on())
            || pages != self.remote_pages_seen
            || self.running.as_ref().is_some_and(|r| r.home_state.remote.wrong != wrong)
        {
            self.remote_pages_seen = pages;
            let now = Now {
                on: self.remote.is_on(),
                port: self.remote.port(),
                address: self.remote.address(),
                address_ip: self.remote.address_by_ip(),
                door: self.remote.phone_door(lan_address()),
                fingerprint: self.remote.fingerprint().map(str::to_owned),
                has_password: self.remote.has_password(),
                password_short: self.remote.password_short(),
                hashing: self.remote.hashing(),
                devices: self.remote.devices(),
                pages: self.remote.pages(),
                wrong,
                overlays: self.remote.overlays_view(),
            };
            if let Some(running) = self.running.as_mut()
                && running.home_state.remote.take_in(now)
            {
                running.home_window.request_redraw();
            }
        }
        // Devices not seen for half a year are forgotten, while on, every ten minutes too.
        if self.remote.is_on() && self.remote.devices_checked.is_none_or(|at| at.elapsed() >= CERT_CHECK_EVERY) {
            self.remote.devices_checked = Some(Instant::now());
            self.remote.forget_unused_devices();
        }
        // The certificate made again when it must be, while nobody is connected and no pairing
        // is open.
        let waker = &self.waker;
        match self.remote.renew_certificate_when_due(pages, || bridge_through(waker.clone())) {
            Ok(false) => {}
            Ok(true) => self.remote_preview_source(),
            Err(problem) => {
                crate::applog::problem("remote", &format!("Could not make a new certificate: {problem}"));
                self.remote_preview_source();
            }
        }
        if let Some(news) = self.remote.cert_news.take()
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.remote.said = Some((news.clone(), false));
            running.home_state.notices.secure(crate::notices::Kind::Info, news);
            running.home_window.request_redraw();
        }
        // The outputs saved start with the app: fed once they run.
        self.sync_outputs_feed();
        let state_at = self.tick_remote_state(false);
        [state_at, view_at, forgotten_at].into_iter().flatten().min()
    }
}

/// Settings › Remote Control as the window shows it: copied from the app while the pane is open,
/// and what the operator asked, for the app to do.
#[derive(Default)]
pub struct View {
    pub on: bool,
    /// The port as its field has it, somebody's typing and all.
    pub port: String,
    /// The port last written into the field: written again only once it is another.
    port_taken: Option<u16>,
    pub address: Option<String>,
    /// The address as figures, when the one above is by name.
    pub address_ip: Option<String>,
    /// Whether a phone can open the page, and where: the code's words.
    pub door: PhoneDoor,
    /// The code last drawn, by the address it holds.
    code: Option<(String, Option<sp_render::WaitingCode>)>,
    pub fingerprint: Option<String>,
    pub has_password: bool,
    /// The saved password is shorter than 10 characters (seen when a device signed in).
    pub password_short: bool,
    pub hashing: bool,
    pub password: String,
    pub password_again: String,
    /// The first password is shown as it is typed (Show); its letters are dots otherwise.
    pub password_shown: bool,
    /// Change Password… was chosen: the two fields show, with Cancel, until it is set or cancelled.
    pub changing: bool,
    pub devices: Vec<auth::Device>,
    pub pages: Vec<server::Page>,
    /// Wrong passwords in the last hour.
    pub wrong: usize,
    /// What to tell the operator: a problem, or how a change went.
    pub said: Option<(String, bool)>,
    pub request: Option<Request>,
    /// The overlay pages, as their card shows them.
    pub overlays: overlays::CardView,
}

/// What there is to show of Remote Control at one look ([`View::take_in`]).
#[derive(Clone, Default)]
struct Now {
    on: bool,
    port: u16,
    address: Option<String>,
    address_ip: Option<String>,
    door: PhoneDoor,
    fingerprint: Option<String>,
    has_password: bool,
    password_short: bool,
    hashing: bool,
    devices: Vec<auth::Device>,
    pages: Vec<server::Page>,
    wrong: usize,
    overlays: overlays::CardView,
}

impl View {
    /// Takes in how Remote Control stands now; true when anything the page shows is different,
    /// so the window is to be drawn again.
    fn take_in(&mut self, now: Now) -> bool {
        let address_ip = now.address_ip.filter(|ip| now.address.as_ref() != Some(ip));
        // The port is a field somebody may be typing in, or has emptied to type in: written only
        // when the port itself is another, never because something else on the page changed.
        let other_port = self.port_taken.replace(now.port) != Some(now.port);
        if other_port {
            self.port = now.port.to_string();
        }
        let changed = other_port
            || self.on != now.on
            || self.pages != now.pages
            || self.devices != now.devices
            || self.wrong != now.wrong
            || self.overlays != now.overlays
            || self.address != now.address
            || self.address_ip != address_ip
            || self.door != now.door
            || self.fingerprint != now.fingerprint
            || self.has_password != now.has_password
            || self.password_short != now.password_short
            || self.hashing != now.hashing;
        self.on = now.on;
        self.address = now.address;
        self.address_ip = address_ip;
        self.door = now.door;
        self.fingerprint = now.fingerprint;
        self.has_password = now.has_password;
        self.password_short = now.password_short;
        self.hashing = now.hashing;
        self.devices = now.devices;
        self.pages = now.pages;
        self.wrong = now.wrong;
        self.overlays = now.overlays;
        changed
    }

    /// The code that holds `address`, made once for each address. `None` for one no code holds.
    fn code_for(&mut self, address: &str) -> Option<&sp_render::WaitingCode> {
        if self.code.as_ref().is_none_or(|(held, _)| held != address) {
            self.code = Some((address.to_owned(), crate::room_screen::code_of(address)));
        }
        self.code.as_ref()?.1.as_ref()
    }
}

/// What Settings › Remote Control asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Switch(bool),
    Port(u16),
    Password(String),
    /// The first password: kept, then Remote Control goes on.
    FirstPassword(String),
    Forget(String),
    ForgetAll,
    Disconnect(u64),
    NewCertificate,
    /// What the Overlays card asked.
    Overlays(overlays::Ask),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A port being typed stays as it is while phones come and go, wrong passwords are tried and
    /// the overlay pages change, also with the field emptied; another port in use is written.
    #[test]
    fn a_port_being_typed_is_written_over_only_by_another_port() {
        let mut view = View::default();
        let mut now = Now { port: 4316, ..Now::default() };
        assert!(view.take_in(now.clone()));
        assert_eq!(view.port, "4316");
        for typed in ["43", ""] {
            view.port = typed.to_owned();
            now.on = !now.on;
            assert!(view.take_in(now.clone()), "switched");
            now.wrong += 1;
            assert!(view.take_in(now.clone()), "a wrong password");
            now.overlays.local = !now.overlays.local;
            assert!(view.take_in(now.clone()), "the overlay pages");
            assert!(!view.take_in(now.clone()), "nothing new");
            assert_eq!(view.port, typed);
        }
        now.port = 4320;
        assert!(view.take_in(now.clone()), "another port");
        assert_eq!(view.port, "4320");
        assert!(!view.take_in(now), "once");
    }

    /// Settings › Remote Control is drawn again for each thing it shows that changes, once; an
    /// address that changes leaves a port being typed alone.
    #[test]
    fn whatever_changes_on_remote_controls_page_has_it_drawn_again_once() {
        let mut view = View::default();
        let mut now = Now { on: true, port: 4316, ..Now::default() };
        assert!(view.take_in(now.clone()), "switched on");
        assert!(!view.take_in(now.clone()), "nothing new");
        view.port = "43".to_owned();
        type Change = (&'static str, fn(&mut Now));
        let changes: [Change; 7] = [
            ("the address", |now| now.address = Some("https://192.0.2.7:4316".to_owned())),
            ("the address as figures", |now| now.address_ip = Some("https://192.0.2.8:4316".to_owned())),
            ("where a phone opens it", |now| now.door = PhoneDoor::Open("https://192.0.2.8:4316".to_owned())),
            ("the fingerprint", |now| now.fingerprint = Some("AB:CD".to_owned())),
            ("a password", |now| now.has_password = true),
            ("a short password", |now| now.password_short = true),
            ("a password being set", |now| now.hashing = true),
        ];
        for (what, change) in changes {
            change(&mut now);
            assert!(view.take_in(now.clone()), "{what}");
            assert!(!view.take_in(now.clone()), "{what}: once");
        }
        assert_eq!(view.port, "43", "the port being typed");
        // The figures say nothing the address doesn't: not shown twice, and nothing new.
        now.address_ip = now.address.clone();
        assert!(view.take_in(now.clone()) && view.address_ip.is_none());
        assert!(!view.take_in(now));
    }

    /// The code in Settings holds the page's address in figures and nothing else: no way in, no
    /// path. There is none while the remote is off, listens on this computer only, or the
    /// computer has no address a phone reaches.
    #[test]
    fn the_code_in_settings_holds_the_address_alone_and_only_one_a_phone_can_open() {
        let at = |local: &str, lan: Option<&str>| {
            phone_door_at(local.parse().unwrap(), lan.map(|ip| ip.parse::<IpAddr>().unwrap()))
        };
        assert_eq!(at("0.0.0.0:4316", Some("192.168.1.20")), PhoneDoor::Open("https://192.168.1.20:4316".to_owned()));
        assert_eq!(at("0.0.0.0:443", Some("10.0.0.7")), PhoneDoor::Open("https://10.0.0.7".to_owned()));
        assert_eq!(at("127.0.0.1:4316", Some("192.168.1.20")), PhoneDoor::HereOnly);
        for none in [None, Some("127.0.0.1"), Some("0.0.0.0"), Some("169.254.10.2")] {
            assert_eq!(at("0.0.0.0:4316", none), PhoneDoor::NoNetwork, "{none:?}");
        }
        assert_eq!(PhoneDoor::default(), PhoneDoor::Off);
        // Nor is 0.0.0.0 ever given as an address to type.
        let everywhere = "0.0.0.0:4316".parse().unwrap();
        assert_eq!(by_figures(everywhere, None), None);
        let lan = Some("192.168.1.20".parse().unwrap());
        assert_eq!(by_figures(everywhere, lan).as_deref(), Some("https://192.168.1.20:4316"));
        // Made once for an address, and again for another.
        let mut view = View::default();
        let first = view.code_for("https://192.168.1.20:4316").cloned().expect("a code");
        assert_eq!(view.code_for("https://192.168.1.20:4316"), Some(&first));
        assert_ne!(view.code_for("https://192.168.1.21:4316"), Some(&first));
    }

    /// A page's `output add` naming this computer is refused before the app sees it, whatever
    /// name it is given by; one naming another computer, and any other command, reaches the app.
    #[test]
    fn a_pages_output_to_a_name_that_is_this_computer_never_reaches_the_app() {
        use server::Backend;
        let reached = Arc::new(Mutex::new(Vec::new()));
        let bridge = {
            let reached = Arc::clone(&reached);
            Bridge::new(move |asked| {
                if let ToApp::Command { args, reply, .. } = asked {
                    reached.lock().unwrap().push(args.join(" "));
                    let _ = reply.send(Reply::with("done", serde_json::Value::Null));
                }
                true
            })
        };
        let caller = |via| server::Caller {
            client: 1,
            device: "d".into(),
            name: "Page".into(),
            ip: std::net::Ipv4Addr::LOCALHOST.into(),
            role: policy::Role::Control,
            via,
            seen: None,
        };
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        // A dry run is refused the same, and says that it was one.
        for (dry_run, marked) in [(false, serde_json::Value::Null), (true, serde_json::json!("policy"))] {
            let refused = bridge
                .command(
                    caller(policy::Via::Password),
                    words("output add osc localhost:9000"),
                    None,
                    None,
                    None,
                    dry_run,
                )
                .blocking_recv()
                .expect("an answer");
            assert_eq!((refused.ok, refused.code.as_deref()), (false, Some("refused_here")), "{}", refused.text);
            assert_eq!(refused.data["dry_run"], marked);
        }
        assert!(reached.lock().unwrap().is_empty(), "the app never saw it");
        for line in ["output add osc 10.255.255.1:9000", "output list", "next"] {
            let answer = bridge.command(caller(policy::Via::Password), words(line), None, None, None, false);
            assert!(answer.blocking_recv().expect("an answer").ok, "{line}");
        }
        // A device paired is refused by the policy in the app: nothing is looked up for it.
        let answer = bridge.command(
            caller(policy::Via::Paired),
            words("output add osc localhost:9000"),
            None,
            None,
            None,
            false,
        );
        assert!(answer.blocking_recv().expect("an answer").ok, "passed on as it came");
        assert_eq!(reached.lock().unwrap().len(), 4);
    }

    /// The page was told "did not answer in time" and may have pressed again: carried out after
    /// that, one press would move the show twice.
    #[test]
    fn a_command_whose_page_was_told_it_was_not_answered_is_given_up() {
        let caller = server::Caller {
            client: 1,
            device: "device".into(),
            name: "A phone".into(),
            ip: IpAddr::from([127, 0, 0, 1]),
            role: Role::Control,
            via: policy::Via::Password,
            seen: None,
        };
        let (send, asked) = std::sync::mpsc::channel();
        let bridge = Bridge::new(move |to_app| send.send(to_app).is_ok());
        let press = || server::Backend::command(&bridge, caller.clone(), vec!["next".into()], None, None, None, false);
        let answer = press();
        assert!(!asked.recv().expect("asked").given_up(), "its page still waits");
        drop(answer);
        drop(press());
        assert!(asked.recv().expect("asked").given_up(), "nobody waits for it");
    }

    #[test]
    fn a_change_not_yet_sent_to_pages_counts_against_expect() {
        let mut hub = hub::Hub::new("test".to_owned());
        hub.publish([("playlist", r#"{"name":"Before"}"#.to_owned())]);
        let expect = hub::Expect {
            version: hub.version(),
            epoch: Some(hub.epoch().to_owned()),
            parts: vec!["playlist".to_owned()],
        };
        let hub = std::cell::RefCell::new(hub);
        let playlist_now = r#"{"name":"After"}"#;
        assert_eq!(hub.borrow().check(&expect), hub::Expectation::Holds);

        let refused = check_expect_after_publish(
            || {
                hub.borrow_mut().publish([("playlist", playlist_now.to_owned())]);
            },
            || hub.borrow().check(&expect),
        )
        .expect("the unpublished change counts");
        assert!(!refused.ok);
        assert_eq!(refused.data, serde_json::json!({"moved": ["playlist"]}));
    }

    #[test]
    fn paths_are_cut_to_file_names_and_nothing_else_is_touched() {
        assert_eq!(
            without_paths("a picture (/Users/pat/Documents/SoftPresenter/Images/x 1.png)"),
            "a picture (x 1.png)"
        );
        assert_eq!(without_paths("/Users/pat/Movies/Walk in.mp4"), "Walk in.mp4");
        assert_eq!(
            without_paths("Run: launchctl unload /Users/pat/Library/LaunchAgents/com.old.plist\nthen"),
            "Run: launchctl unload com.old.plist\nthen"
        );
        assert_eq!(without_paths("Saved C:\\Users\\pat\\song.sppack, done"), "Saved song.sppack, done");
        // Words that only look like paths in part are left as they are.
        for text in [
            "slide 2/3",
            "https://example.org/a/b",
            "1/2 of the way",
            "On screen: River Song.",
            "and/or",
            "/",
            "Psalm 23 /Gospel version",
            "C /E /G",
            "Medley /Part 1/ Part 2",
            "Verse 1 /Chorus/ Verse 2 /Bridge/ end",
            "(/a/b/c)",
            "/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff00ff00ff00ff.jpg",
        ] {
            assert_eq!(without_paths(text), text);
        }
        // The state's own picture addresses stay whole.
        let mut part = serde_json::json!({"thumb": "/thumb/a/usual/b.jpg", "poster": "/thumb/c/usual/d.jpg"});
        json_without_paths(&mut part);
        assert_eq!(part, serde_json::json!({"thumb": "/thumb/a/usual/b.jpg", "poster": "/thumb/c/usual/d.jpg"}));
        let mut value = serde_json::json!({"raw": {"objects": [{"file": "/Users/pat/x.png", "words": "a/b"}]}, "n": 1});
        json_without_paths(&mut value);
        assert_eq!(value, serde_json::json!({"raw": {"objects": [{"file": "x.png", "words": "a/b"}]}, "n": 1}));
        // A slide's words with slashes read back whole, in its raw document and beside it.
        let words = serde_json::json!({
            "words": "C /E /G\nMedley /Part 1/ Part 2",
            "title": "Medley /Part 1/ Part 2",
            "raw": {"objects": [{"file": "", "text": "C /E /G /Users/ ok"}, {"file": "/Volumes/Church/Sky.png"}]},
        });
        let mut cut = words.clone();
        json_without_paths(&mut cut);
        assert_eq!(cut["words"], words["words"]);
        assert_eq!(cut["title"], words["title"]);
        assert_eq!(cut["raw"]["objects"][0], words["raw"]["objects"][0]);
        assert_eq!(cut["raw"]["objects"][1]["file"], "Sky.png");
        assert_eq!(without_paths("a picture (/Library/Pictures/Sky 1.png)"), "a picture (Sky 1.png)");
        assert_eq!(without_paths("Cannot open file:///Volumes/Church/a.mp4"), "Cannot open a.mp4");
        assert_eq!(without_paths("Cannot read \\\\server\\share\\a.png"), "Cannot read a.png");
        let reply = reply_for_page(Reply::with("Made /Users/pat/a.txt", serde_json::json!(["/private/tmp/b.png"])));
        assert_eq!(reply.text, "Made a.txt");
        assert_eq!(reply.data, serde_json::json!(["b.png"]));
    }

    #[test]
    fn a_room_box_switches_on_at_its_first_start_and_needs_no_password() {
        let folder = crate::test_folder::folder().join(format!("sp-remote-first-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let open = |room: bool| {
            let store = auth::Store::open(&folder);
            let mut remote = Remote::with_store(Some(Arc::new(Mutex::new(store))), crate::showstate::Engine::new());
            // (Asked as a person's copy is; quiet again before anything listens.)
            (remote.quiet, remote.room) = (false, room);
            remote
        };
        assert!(!open(false).wanted_on(), "an ordinary copy waits to be switched on");
        let mut ordinary = open(false);
        ordinary.quiet = true;
        assert!(ordinary.switch(true, unreachable_bridge).is_err(), "and for a password");
        assert!(open(true).wanted_on(), "a room box doesn't");
        let mut quiet = open(true);
        quiet.quiet = true;
        assert!(!quiet.wanted_on(), "a test copy never by itself");
        // On with no password, and so at the next start; an ordinary copy with this folder isn't.
        let mut room = quiet;
        room.store.as_ref().expect("a store").lock().expect("free").saved.port = 0;
        room.switch(true, unreachable_bridge).expect("switched on");
        assert!(room.is_on() && !room.has_password());
        assert!(open(true).wanted_on() && !open(false).wanted_on());
        // Switched off by somebody: it stays off.
        room.switch(false, unreachable_bridge).expect("switched off");
        assert!(!open(true).wanted_on());
        drop(room);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_clock_gives_one_time_for_one_instant() {
        let clock = Clock::new();
        let later = Instant::now() + std::time::Duration::from_millis(1500);
        assert_eq!(clock.ms(later), clock.ms(later));
        assert!(clock.ms(later) >= clock.unix_ms + 1500);
        let earlier = clock.at - std::time::Duration::from_millis(250);
        assert_eq!(clock.ms(earlier), clock.unix_ms - 250);
    }

    use crate::i18n::{Language, english_of, with_language};

    const PASSWORD: &str = "a password for this test";

    /// Remote Control kept in a folder of the test's own, never the data folder, with a
    /// password set, listening on this computer only and on a port the system gives: never the
    /// usual 4316, which the owner's copy may use. Quiet, as a quiet copy is, whatever this test
    /// program was started with, so it listens on this computer only whatever is chosen.
    /// Switched off and taken away when it ends.
    struct Trial {
        remote: Remote,
        folder: PathBuf,
    }

    impl Trial {
        fn new(name: &str) -> Trial {
            let folder = crate::test_folder::folder().join(format!("sp-remote-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            let mut store = auth::Store::open(&folder);
            store.set_password(auth::hash_password(PASSWORD).expect("hashed")).expect("kept");
            store.saved.port = 0;
            let mut remote = Remote::with_store(Some(Arc::new(Mutex::new(store))), crate::showstate::Engine::new());
            remote.quiet = true;
            Trial { remote, folder }
        }

        /// The same, but not quiet, as a person's copy: it listens on this computer only when
        /// that is chosen, and is never switched on otherwise ([`Trial::on_here`]), as it would
        /// then listen on the network.
        fn unpinned(name: &str) -> Trial {
            let mut trial = Trial::new(name);
            trial.remote.quiet = false;
            trial
        }

        /// The same, announcing to a stand-in that counts what it is asked and sends nothing, as
        /// a person's copy named church-mac would announce; what it was asked, so far.
        fn announcing(name: &str) -> (Trial, Arc<Mutex<announce::Asked>>) {
            let mut trial = Trial::new(name);
            let asked = Arc::new(Mutex::new(announce::Asked::default()));
            trial.remote.announcing_for_tests = Some(asked.clone());
            // As a copy started with SOFTPRESENTER_REMOTE_ANNOUNCE=1.
            trial.remote.announce_switched = true;
            (trial, asked)
        }

        fn on(&mut self) {
            self.remote.switch(true, unreachable_bridge).expect("switched on");
        }

        /// Switched on in a trial that isn't quiet: only with this computer only chosen.
        fn on_here(&mut self) {
            assert!(self.store().saved.this_computer_only, "a trial that isn't quiet would listen on the network");
            self.on();
        }

        /// `sp remote listen` with these words after `listen`, in English.
        fn listen(&mut self, words: &[&str]) -> Result<String, String> {
            let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            with_language(Language::English, || self.remote.listen(&words, unreachable_bridge))
        }

        /// The address the server running listens on.
        fn local(&self) -> std::net::SocketAddr {
            self.remote.running.as_ref().expect("on").local
        }

        /// The address to open on this computer itself, listening on this computer only, on the
        /// port it listens on now: the figures it listens on, never `localhost`, which a client
        /// may look up as `::1` first, where another account's program may listen on that port.
        fn here(&self) -> Option<String> {
            Some(format!("https://127.0.0.1:{}", self.local().port()))
        }

        fn off(&mut self) {
            self.remote.switch(false, unreachable_bridge).expect("switched off");
        }

        /// `sp remote pair` with these words after `pair`, in English.
        fn pair(&self, words: &[&str]) -> Result<Reply, String> {
            let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            with_language(Language::English, || match pairing_asked(&words)? {
                PairingAsked::Open(role) => {
                    self.remote.may_pair()?;
                    self.remote.pair_for(role)
                }
                PairingAsked::Close => Ok(self.remote.pair_off()),
                PairingAsked::NotBuilt(refused) => Ok(*refused),
            })
        }

        fn store(&self) -> std::sync::MutexGuard<'_, auth::Store> {
            self.remote.store.as_ref().expect("a store").lock().expect("the store")
        }

        /// A program paired as a pairing opened in `role` lets one in, as the server does it;
        /// its id.
        fn paired(&self, name: &str, role: Role) -> String {
            let mut store = self.store();
            let now = Instant::now();
            let mut pairing = auth::Pairing::open(role, store.wiped(), now).expect("opened");
            let code = pairing.code().to_owned();
            let auth::PairTry::Right(pass) = pairing.try_code(&code, now) else { panic!("the right code") };
            store.remember_paired(name, pass, IpAddr::from([192, 168, 1, 30])).expect("kept").1
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            let _ = self.remote.switch(false, unreachable_bridge);
            if let Some(stopping) = self.remote.stopping.take() {
                let _ = stopping.join();
            }
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    /// What `sp remote pair` says, as the brief has it, for a code and a fingerprint.
    fn opened_words(code: &str, role: &str, fingerprint: &str) -> String {
        format!(
            "Pairing is open for 2 minutes: type {code} into the program being paired. {role} \
             Key fingerprint (SHA-256): {fingerprint}"
        )
    }

    #[test]
    fn remote_pair_opens_a_code_and_says_the_role_and_fingerprint() {
        // "2 minutes" is how long a code works.
        assert_eq!(auth::PAIRING_LASTS, Duration::from_secs(120));
        let mut trial = Trial::new("pair-opens");
        trial.on();
        let fingerprint = trial.remote.fingerprint().expect("a key fingerprint while on").to_owned();
        assert_eq!(fingerprint.len(), 32 * 3 - 1, "{fingerprint}");

        let opened = trial.pair(&[]).expect("a pairing opened");
        let code = opened.data["code"].as_str().expect("the code").to_owned();
        assert!(code.len() == 6 && code.chars().all(|c| c.is_ascii_digit()), "{code}");
        assert_eq!(opened.text, opened_words(&code, "It runs the show only.", &fingerprint));
        assert_eq!(
            opened.data,
            serde_json::json!({"code": code, "seconds_left": 120, "role": "buttons", "fingerprint": fingerprint})
        );
        assert_eq!(trial.remote.pairing_left().map(|(role, _)| role), Some(Role::Buttons));

        // With editing allowed: Control, a code of its own, and the one before closed.
        let editing = trial.pair(&["--editing"]).expect("a pairing opened");
        let second = editing.data["code"].as_str().expect("the code").to_owned();
        assert_eq!(editing.text, opened_words(&second, "It may also edit, as the phone remote does.", &fingerprint));
        assert_eq!(editing.data["role"], "control");
        assert_eq!(editing.data["seconds_left"], 120);
        assert_eq!(trial.remote.pairing_left().map(|(role, _)| role), Some(Role::Control));
        // The words are read as sp writes them: any case.
        assert_eq!(trial.pair(&["--EDITING"]).expect("opened").data["role"], "control");
        // Pairing a program as an agent isn't built: said so, and nothing is opened for it.
        let agent = trial.pair(&["--agent"]).expect("an answer");
        assert!(!agent.ok && agent.code.as_deref() == Some("failed"), "{agent:?}");
        assert!(agent.text.contains("isn't built yet") && agent.text.contains("sp mcp"), "{}", agent.text);
        assert_eq!(trial.remote.pairing_left().map(|(role, _)| role), Some(Role::Control), "the one open stays");
        let read = trial.pair(&["--read"]).expect("opened");
        assert_eq!(read.data["role"], "read");
        assert!(read.text.contains("It only reads what is on the screens"), "{}", read.text);

        // Closed: its code lets nobody in.
        let closed = trial.pair(&["off"]).expect("closed");
        assert_eq!(closed.text, "Pairing is closed.");
        assert_eq!(trial.remote.pairing_left(), None);
        // Anything else is how to say it.
        for words in [&["on"][..], &["--editing", "off"], &["off", "now"], &["--json"]] {
            assert_eq!(
                trial.pair(words).expect_err("not a pair command"),
                "remote pair [--editing | --read | --main] | remote pair off"
            );
        }
        assert_eq!(trial.remote.pairing_left(), None, "nothing opened by those");
    }

    #[test]
    fn the_pairs_words_go_back_to_english_for_sp() {
        let english =
            with_language(Language::English, || pair_reply("012345", auth::PAIRING_LASTS, Role::Buttons, "3F:A2:9C"));
        assert_eq!(english.text, opened_words("012345", "It runs the show only.", "3F:A2:9C"));
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian] {
            for role in [Role::Buttons, Role::Control] {
                let said = with_language(language, || pair_reply("012345", auth::PAIRING_LASTS, role, "3F:A2:9C"));
                let english = with_language(Language::English, || {
                    pair_reply("012345", auth::PAIRING_LASTS, role, "3F:A2:9C").text
                });
                assert_ne!(said.text, english, "{language:?} has its own words");
                assert!(said.text.contains("012345") && said.text.contains("3F:A2:9C"), "{}", said.text);
                // What `sp` writes is in English again, the code and the fingerprint whole.
                assert_eq!(english_of(&said.text), english, "{language:?}");
                assert_eq!(said.data["code"], "012345");
            }
            let refused =
                with_language(language, || t("remote.pair.switch_on", "Switch Remote Control on first: sp remote on."));
            assert!(refused.contains("sp remote on"), "{refused}");
            assert_eq!(english_of(refused), "Switch Remote Control on first: sp remote on.");
        }
        // A minute and a bit left is said as two; a code's last seconds as one.
        let later = with_language(Language::English, || {
            pair_reply("012345", Duration::from_millis(60_500), Role::Buttons, "3F").data["seconds_left"].clone()
        });
        assert_eq!(later, 61);
        let last =
            with_language(Language::English, || pair_reply("012345", Duration::from_secs(5), Role::Buttons, "3F"));
        assert!(last.text.starts_with("Pairing is open for 1 minute: type 012345 into"), "{}", last.text);
    }

    /// What `remote …` with these words after `remote` would do, as a dry run finds it.
    fn planned(trial: &Trial, words: &[&str]) -> Result<crate::commands::remote::Planned, Reply> {
        let sent: Vec<String> = ["remote"].iter().chain(words).map(|word| (*word).to_owned()).collect();
        let parsed = crate::commands::perform::planned(&sent).expect("a row on plan and apply");
        let rooms = crate::room::link::Rooms::default();
        with_language(Language::English, || crate::commands::remote::find(&trial.remote, &rooms, &parsed))
            .map_err(|refused| refused.0)
    }

    /// A dry run of a pairing, a password, a device let go: nothing is made, used up or closed.
    /// The pairing open keeps its code, which still lets its program in after; no words, data or
    /// debugging of a plan hold a code, the key's fingerprint or a password.
    #[test]
    fn a_plan_of_remote_control_makes_and_reveals_no_secret() {
        let mut trial = Trial::new("plans");
        trial.on();
        let device = trial.paired("Panel", Role::Buttons);
        let opened = trial.pair(&["--editing"]).expect("a pairing opened");
        let code = opened.data["code"].as_str().expect("the code").to_owned();
        let fingerprint = trial.remote.fingerprint().expect("on").to_owned();
        let kept = |trial: &Trial| serde_json::to_string(&trial.store().saved).expect("the store");
        let before = kept(&trial);
        for words in [
            &["pair"][..],
            &["pair", "--editing"],
            &["pair", "--read"],
            &["pair", "--main"],
            &["pair", "off"],
            &["overlays", "pair"],
            &["overlays", "pair", "off"],
            &["overlays", "logo", "off"],
            &["password", "hidden password 1234"],
            &["forget", "all"],
            &["forget", &device],
        ] {
            let plan = planned(&trial, words).unwrap_or_else(|no| panic!("{words:?}: {}", no.text));
            let said = format!("{} {} {plan:?}", plan.words(), plan.data());
            assert!(!said.contains(&code) && !said.contains(&fingerprint), "{words:?}: {said}");
            assert!(!said.contains("hidden"), "{words:?}: {said}");
        }
        for (words, refused) in [
            (&["password", "short"][..], "at least 10"),
            (&["forget", "nobody"], "No device nobody is remembered"),
            (&["disconnect", "7"], "No page 7 is connected"),
        ] {
            let no = planned(&trial, words).expect_err("refused");
            assert!(no.text.contains(refused), "{words:?}: {}", no.text);
        }
        assert_eq!(kept(&trial), before, "nothing remembered, forgotten or set");
        assert_eq!(trial.remote.pairing_left().map(|(role, _)| role), Some(Role::Control), "still open");
        let shared = trial.remote.shared().expect("on");
        let tried = shared.try_pairing(&code, IpAddr::from([192, 168, 1, 30]), Instant::now());
        assert!(matches!(tried, auth::PairTry::Right(_)), "the code still lets its program in");
    }

    #[test]
    fn remote_pair_is_refused_while_remote_control_is_off() {
        let mut trial = Trial::new("pair-refused");
        let words = "Switch Remote Control on first: sp remote on.";
        assert_eq!(trial.pair(&[]).expect_err("off"), words);
        assert_eq!(trial.pair(&["--editing"]).expect_err("off"), words);
        // Switched on and off again, the same.
        trial.on();
        trial.off();
        assert_eq!(trial.pair(&[]).expect_err("off"), words);
        assert_eq!(trial.remote.pairing_left(), None);
        // Closing while off says it is closed: none is open.
        assert_eq!(trial.pair(&["off"]).expect("closed").text, "Pairing is closed.");
    }

    #[test]
    fn switching_remote_control_off_closes_the_pairing() {
        let mut trial = Trial::new("pair-off-on");
        trial.on();
        let shared = trial.remote.shared().cloned().expect("on");
        shared.open_pairing(Role::Buttons).expect("opened");
        assert!(trial.remote.pairing_left().is_some());
        trial.off();
        // Closed as it switches off, though the server's own thread may still hold it a moment.
        assert_eq!(shared.pairing_left(), None, "the pairing outlived the switch");
        assert_eq!(trial.remote.pairing_left(), None);
        // And on again, none is open.
        trial.on();
        assert_eq!(trial.remote.pairing_left(), None);
        // The same for a new port or a new certificate, which switch off and on.
        trial.remote.shared().expect("on").open_pairing(Role::Control).expect("opened");
        trial.remote.new_certificate(unreachable_bridge).expect("a new certificate");
        assert!(trial.remote.is_on());
        assert_eq!(trial.remote.pairing_left(), None, "a pairing whose fingerprint was said outlived a new key");
    }

    #[test]
    fn a_certificate_due_to_be_made_again_waits_while_a_pairing_is_open() {
        let mut trial = Trial::new("renew-waits");
        trial.on();
        let fingerprint = trial.remote.fingerprint().expect("on").to_owned();
        let before = trial.remote.shared().cloned().expect("on");
        // Due: the note of the names it was made for is gone, as when the computer's own name
        // changes.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        let names = || cert::Names::now(cert::own_name());
        assert!(cert::needs_making(&trial.folder, &names()));
        let renew = |trial: &mut Trial| trial.remote.renew_certificate_when_due(0, unreachable_bridge);
        let same_server = |trial: &Trial| trial.remote.shared().is_some_and(|now| Arc::ptr_eq(now, &before));

        // A pairing open, its code perhaps being read out: no switching off and on.
        trial.pair(&[]).expect("a pairing opened");
        trial.remote.cert_checked = None;
        assert_eq!(renew(&mut trial), Ok(false));
        assert!(same_server(&trial), "it switched off and on with a pairing open");
        assert_eq!(trial.remote.pairing_left().map(|(role, _)| role), Some(Role::Buttons), "the pairing closed");
        // A page connected holds it back too.
        trial.pair(&["off"]).expect("closed");
        assert_eq!(trial.remote.renew_certificate_when_due(1, unreachable_bridge), Ok(false));
        assert!(same_server(&trial));

        // Once the pairing has ended, as soon as it is looked at again: made again, with the key
        // kept.
        assert_eq!(renew(&mut trial), Ok(true));
        assert!(trial.remote.is_on() && !same_server(&trial), "listening again with the new one");
        assert!(!cert::needs_making(&trial.folder, &names()));
        assert_eq!(trial.remote.fingerprint(), Some(fingerprint.as_str()), "the same key");
        // And looked at again only ten minutes later.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        assert_eq!(renew(&mut trial), Ok(false));
    }

    /// What `sp remote listen` says, as the brief has it.
    const THIS_COMPUTER: &str =
        "Remote Control listens on this computer only: a program here can connect; other devices can't.";
    const NETWORK: &str = "Remote Control listens on every network this computer is on.";
    const LISTEN_WORDS: &str = "remote listen this-computer | remote listen network";
    const HERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    const EVERY_NETWORK: IpAddr = IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED);
    /// Set for the copy of this test program that `this_computer_only_binds_to_loopback` starts.
    const UNQUIET_COPY: &str = "SP_TEST_REMOTE_UNQUIET_COPY";

    /// `bind_address` with SOFTPRESENTER_QUIET unset is asked in a copy of this test program of
    /// its own, started without it: unsetting it here would reach the tests running beside this
    /// one (cargo test runs them as threads of one program), and one of them might then listen
    /// on the network. The copy only works the addresses out; it binds nothing.
    #[test]
    fn this_computer_only_binds_to_loopback() {
        if std::env::var_os(UNQUIET_COPY).is_some() {
            assert!(!quiet(), "the copy was started without SOFTPRESENTER_QUIET");
            println!("unquiet copy: this computer only {}, every network {}", bind_address(true), bind_address(false));
            return;
        }
        assert_eq!(bind_address(true), HERE);
        // This computer only is this computer only either way; quiet wins over every network.
        assert_eq!(listen_on(true, false), HERE);
        assert_eq!(listen_on(true, true), HERE);
        assert_eq!(listen_on(false, true), HERE);
        assert_eq!(listen_on(false, false), EVERY_NETWORK);
        if quiet() {
            assert_eq!(bind_address(false), HERE, "a quiet copy listens on this computer only whatever is chosen");
        }
        let ran = std::process::Command::new(std::env::current_exe().expect("this test program"))
            .args(["remote::tests::this_computer_only_binds_to_loopback", "--exact", "--nocapture", "--test-threads=1"])
            .env_remove("SOFTPRESENTER_QUIET")
            .env(UNQUIET_COPY, "1")
            .output()
            .expect("the copy ran");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success(), "the copy failed: {said}{}", String::from_utf8_lossy(&ran.stderr));
        assert!(
            said.contains("unquiet copy: this computer only 127.0.0.1, every network 0.0.0.0"),
            "NOTHING LEARNT unless the copy ran this test and said so: {said}"
        );
    }

    #[test]
    fn remote_listen_this_computer_is_kept_and_restarts_the_server() {
        // On, for every network (on this computer only all the same: the trial is quiet).
        let mut trial = Trial::new("listen-here");
        trial.on();
        assert!(!trial.remote.this_computer_only());
        assert_eq!(trial.remote.address(), trial.here(), "a quiet copy offers its loopback address");
        assert_eq!(trial.remote.address_by_ip(), None, "no second address in a quiet copy");
        let before = trial.remote.shared().cloned().expect("on");

        assert_eq!(trial.listen(&["this-computer"]), Ok(THIS_COMPUTER.to_owned()));
        // Kept, in the store and in its file.
        assert!(trial.remote.this_computer_only());
        assert!(trial.store().saved.this_computer_only);
        assert!(auth::Store::open(&trial.folder).saved.this_computer_only, "not kept in the file");
        // Listening again at once, on this computer only, and opened by the figures it listens
        // on, which the Host check lets in.
        assert!(trial.remote.shared().is_some_and(|now| !Arc::ptr_eq(now, &before)), "the server didn't start again");
        assert_eq!(trial.local().ip(), HERE);
        assert_eq!(trial.remote.address(), trial.here());
        let host = trial.remote.address().and_then(|address| address.strip_prefix("https://").map(str::to_owned));
        assert!(host.is_some_and(|host| server::host_allowed(&host, trial.local())), "the Host check refuses it");
        assert_eq!(trial.remote.address_by_ip(), None, "no address as figures: no other device can open it");

        // Said again: nothing to change, and the server goes on as it is.
        let now = trial.remote.shared().cloned().expect("on");
        assert_eq!(trial.listen(&["This-Computer"]), Ok(THIS_COMPUTER.to_owned()));
        assert!(trial.remote.shared().is_some_and(|still| Arc::ptr_eq(still, &now)), "started again for nothing");
        // Anything else is how to say it, and changes nothing.
        for words in [&[][..], &["everywhere"], &["this-computer", "now"], &["on"]] {
            assert_eq!(trial.listen(words), Err(LISTEN_WORDS.to_owned()), "{words:?}");
        }
        assert!(trial.remote.this_computer_only());

        // In a copy that isn't quiet, chosen while off: it listens on this computer only because
        // that is chosen.
        let mut trial = Trial::unpinned("listen-here-unquiet");
        assert_eq!(trial.listen(&["this-computer"]), Ok(THIS_COMPUTER.to_owned()));
        assert!(!trial.remote.is_on(), "chosen while off: nothing listens");
        trial.on_here();
        assert_eq!(trial.local().ip(), HERE);
        assert_eq!(trial.remote.address(), trial.here());
    }

    #[test]
    fn remote_listen_network_while_on_listens_on_every_network_again() {
        let mut trial = Trial::new("listen-back");
        trial.on();
        assert_eq!(trial.listen(&["this-computer"]), Ok(THIS_COMPUTER.to_owned()));
        assert!(trial.remote.here_only);
        assert_eq!(trial.remote.address(), trial.here());
        let here = trial.remote.shared().cloned().expect("on");

        assert_eq!(trial.listen(&["network"]), Ok(THIS_COMPUTER.to_owned()));
        assert!(!trial.remote.this_computer_only());
        assert!(trial.remote.shared().is_some_and(|now| !Arc::ptr_eq(now, &here)), "the server didn't start again");
        // Started again for every network: 0.0.0.0 in a copy that isn't quiet. This trial is
        // quiet, so it listens on 127.0.0.1 all the same and never asks the system's firewall to
        // let the network in (`this_computer_only_binds_to_loopback` has the rest).
        assert!(!trial.remote.here_only);
        assert_eq!(listen_on(trial.remote.here_only, false), EVERY_NETWORK);
        assert_eq!(trial.local().ip(), listen_on(trial.remote.here_only, true));
        assert_eq!(trial.remote.address(), trial.here());
        assert_eq!(trial.remote.address_by_ip(), None, "only the bound address is offered");
        // Kept as a file from before has it: with the field left out.
        let file = std::fs::read_to_string(trial.folder.join("settings.json")).expect("the settings");
        assert!(!file.contains("this_computer_only"), "{file}");
        assert!(!auth::Store::open(&trial.folder).saved.this_computer_only);
        // And a file from before this choice reads as every network.
        let older: auth::Saved = serde_json::from_str(r#"{"on": true, "port": 4316}"#).expect("an older file");
        assert!(!older.this_computer_only);
    }

    #[test]
    fn off_then_on_keeps_where_it_listens() {
        // Not quiet: it listens on this computer only because that is chosen.
        let mut trial = Trial::unpinned("listen-kept");
        trial.listen(&["this-computer"]).expect("kept");
        let here = |trial: &Trial, after: &str| {
            assert_eq!(trial.local().ip(), HERE, "{after}");
            assert_eq!(trial.remote.address(), trial.here(), "{after}");
        };
        trial.on_here();
        here(&trial, "switched on");
        trial.off();
        trial.on_here();
        here(&trial, "switched off and on");
        // Each other way it starts again: a new port, a new certificate, one made again.
        let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
        trial.remote.set_port(port, unreachable_bridge).expect("a new port");
        assert_eq!(trial.local().port(), port);
        here(&trial, "a new port");
        trial.remote.new_certificate(unreachable_bridge).expect("a new certificate");
        here(&trial, "a new certificate");
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        trial.remote.cert_checked = None;
        assert_eq!(trial.remote.renew_certificate_when_due(0, unreachable_bridge), Ok(true));
        here(&trial, "the certificate made again");
        // And the app opened again: read from the file.
        trial.off();
        if let Some(stopping) = trial.remote.stopping.take() {
            let _ = stopping.join();
        }
        trial.remote = Remote::with_store(
            Some(Arc::new(Mutex::new(auth::Store::open(&trial.folder)))),
            crate::showstate::Engine::new(),
        );
        trial.remote.quiet = false;
        trial.on_here();
        here(&trial, "the app opened again");
    }

    /// A folder where Remote Control's settings are written first, so that writing them fails.
    fn block_saving(trial: &Trial) -> PathBuf {
        let blocker = trial.folder.join(".settings.json.partial");
        std::fs::create_dir(&blocker).expect("a folder in the way");
        blocker
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port()
    }

    #[test]
    fn where_to_listen_that_cant_be_kept_changes_nothing() {
        let mut trial = Trial::new("listen-unsaved");
        trial.on();
        let before = trial.remote.shared().cloned().expect("on");
        let blocker = block_saving(&trial);
        let refused = trial.listen(&["this-computer"]).expect_err("it can't be kept");
        assert!(refused.starts_with("Could not write "), "{refused}");
        // Nothing changed: not the choice, not the server, not what the operator is told.
        assert!(!trial.store().saved.this_computer_only, "the choice changed though it wasn't kept");
        assert!(trial.remote.shared().is_some_and(|now| Arc::ptr_eq(now, &before)), "the server started again");
        assert!(!trial.remote.here_only);
        assert!(trial.remote.listens_here(), "the quiet listener is still on loopback");
        assert_eq!(with_language(Language::English, || listening_line(trial.remote.listens_here())), THIS_COMPUTER);
        // Once it can be written, said again: kept in the file too, and listening here.
        std::fs::remove_dir(&blocker).expect("the folder taken away");
        assert_eq!(trial.listen(&["this-computer"]), Ok(THIS_COMPUTER.to_owned()));
        assert!(auth::Store::open(&trial.folder).saved.this_computer_only, "not kept in the file");
        assert!(trial.remote.here_only && trial.remote.listens_here());
    }

    #[test]
    fn a_port_that_cant_be_kept_changes_nothing() {
        let mut trial = Trial::new("port-unsaved");
        trial.on();
        let (kept, listening) = (trial.store().saved.port, trial.local().port());
        let before = trial.remote.shared().cloned().expect("on");
        let blocker = block_saving(&trial);
        let port = free_port();
        let refused = with_language(Language::English, || trial.remote.set_port(port, unreachable_bridge))
            .expect_err("it can't be kept");
        assert!(refused.starts_with("Could not write "), "{refused}");
        assert_eq!(trial.store().saved.port, kept, "the port changed though it wasn't kept");
        assert_eq!(trial.remote.port(), kept);
        assert!(trial.remote.shared().is_some_and(|now| Arc::ptr_eq(now, &before)), "the server started again");
        assert_eq!(trial.local().port(), listening);
        // Once it can be written: kept in the file, and listened on.
        std::fs::remove_dir(&blocker).expect("the folder taken away");
        trial.remote.set_port(port, unreachable_bridge).expect("kept");
        assert_eq!(auth::Store::open(&trial.folder).saved.port, port);
        assert_eq!(trial.local().port(), port);
    }

    #[test]
    fn where_it_listens_is_said_as_it_runs_while_on() {
        let mut trial = Trial::new("listen-said");
        trial.on();
        trial.remote.local_name = Some("church-mac.local".to_owned());
        assert_eq!(trial.remote.address(), trial.here());
        assert_eq!(trial.remote.address_by_ip(), None);
        assert_eq!(with_language(Language::English, || listening_line(trial.remote.listens_here())), THIS_COMPUTER);

        // Report the bound address of a normal network listener without opening one for the test.
        let port = trial.local().port();
        trial.remote.quiet = false;
        trial.remote.running.as_mut().expect("on").local = (EVERY_NETWORK, port).into();
        // Kept without starting again: while on, what runs is what is said.
        trial.store().saved.this_computer_only = true;
        assert!(!trial.remote.listens_here(), "said to listen here while it listens on every network");
        assert_eq!(with_language(Language::English, || listening_line(trial.remote.listens_here())), NETWORK);
        assert_eq!(trial.remote.address(), Some(format!("https://church-mac.local:{port}")));
        assert!(trial.remote.address_by_ip().is_some(), "a network listener also offers an IP address");
        // Off, the choice kept is said; on again, it runs.
        trial.off();
        assert!(trial.remote.listens_here());
        trial.on_here();
        assert!(trial.remote.here_only && trial.remote.listens_here());
    }

    #[test]
    fn a_restart_that_fails_says_remote_control_is_off() {
        let mut trial = Trial::new("restart-fails");
        trial.on();
        // Another program holds the port it is to listen on next.
        let held = std::net::TcpListener::bind("127.0.0.1:0").expect("a port held");
        let port = held.local_addr().expect("port").port();
        let refused = with_language(Language::English, || trial.remote.set_port(port, unreachable_bridge))
            .expect_err("the port is held");
        assert!(refused.starts_with(&format!("Port {port} is in use")), "{refused}");
        assert!(refused.ends_with("\nRemote Control is off."), "{refused}");
        assert!(!trial.remote.is_on());
        assert_eq!(trial.remote.problem.as_deref(), refused.lines().next(), "Settings isn't told");
        // On again on a port of its own, the problem is over.
        trial.store().saved.port = 0;
        trial.on();
        assert_eq!(trial.remote.problem, None);
        // The same when where it listens changes: the choice is kept, to listen there once it can.
        trial.store().saved.port = port;
        let refused = trial.listen(&["this-computer"]).expect_err("the port is held");
        assert!(refused.ends_with("\nRemote Control is off."), "{refused}");
        assert!(!trial.remote.is_on());
        assert!(trial.store().saved.this_computer_only);
        assert!(trial.remote.problem.is_some());
        drop(held);
    }

    /// The guard counts wrong pairing codes with wrong passwords, so the notice and Settings'
    /// count name both, in every language: "pairing code" is each language's own word for it, as
    /// the replies to a program pairing say it.
    #[test]
    fn wrong_pairing_codes_are_said_with_wrong_passwords() {
        let english = |words: fn() -> String| with_language(Language::English, words);
        assert_eq!(
            english(|| wrong_notice().to_owned()),
            "Wrong Remote Control passwords or pairing codes were tried several times in the last hour. See Settings \
             › Phone remote."
        );
        assert_eq!(english(|| pane::wrong_words(1)), "A wrong password or pairing code was tried in the last hour.");
        assert_eq!(english(|| pane::wrong_words(5)), "5 wrong passwords or pairing codes were tried in the last hour.");
        for (language, code) in [
            (Language::Spanish, "código"),
            (Language::Russian, "код"),
            (Language::Ukrainian, "код"),
            (Language::German, "code"),
        ] {
            for n in [1, 2, 5, 21] {
                let said = with_language(language, || pane::wrong_words(n));
                assert!(said.to_lowercase().contains(code), "{language:?} {n}: {said}");
                assert!(said.contains(&crate::i18n::count(n as u64)) || n == 1, "{language:?} {n}: {said}");
            }
            let notice = with_language(language, wrong_notice);
            assert!(notice.to_lowercase().contains(code), "{language:?}: {notice}");
            assert_eq!(english_of(notice), english(|| wrong_notice().to_owned()), "{language:?}");
        }
    }

    #[test]
    fn the_listen_words_go_back_to_english_for_sp() {
        let english = |only, pages| with_language(Language::English, || listen_said(only, pages));
        assert_eq!(english(true, 0), THIS_COMPUTER);
        assert_eq!(english(false, 0), NETWORK);
        // Every connection closes as it starts again on the new address: a page's, and a paired
        // program's too, so connections are counted, not pages.
        assert_eq!(english(true, 1), format!("{THIS_COMPUTER} 1 connection was closed."));
        assert_eq!(english(false, 2), format!("{NETWORK} 2 connections were closed."));
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            for (only, pages) in [(true, 0), (false, 0), (true, 1), (false, 3), (true, 21)] {
                let said = with_language(language, || listen_said(only, pages));
                assert_ne!(said, english(only, pages), "{language:?} has its own words");
                assert_eq!(english_of(&said), english(only, pages), "{language:?}");
            }
        }
    }

    #[test]
    fn remote_lists_each_devices_role() {
        let device = |id: &str, name: &str, role: Role| auth::Device {
            id: id.to_owned(),
            name: name.to_owned(),
            token: "ab".repeat(32),
            first_seen: 1_795_000_000,
            last_seen: 1_795_000_100,
            ip: "192.168.1.20".to_owned(),
            role,
        };
        let saved = auth::Saved {
            devices: vec![device("page1", "Safari on an iPad", Role::Control)],
            paired: vec![
                device("deck1", "Companion on studio-pc", Role::Buttons),
                device("deck2", "Stream Deck plugin on Windows", Role::Control),
            ],
            room: vec![device("room1", "Safari on an iPhone", Role::Room)],
            ..auth::Saved::default()
        };
        let (lines, json) = with_language(Language::English, || listed_devices(&saved));
        // A page signed in with the password is Control too, but only a paired device says what
        // it may do.
        assert_eq!(
            lines,
            [
                "Device page1: Safari on an iPad",
                "Device deck1: Companion on studio-pc (runs the show)",
                "Device deck2: Stream Deck plugin on Windows (may edit)",
                "Device room1: Safari on an iPhone (room phone)",
            ]
        );
        let said: Vec<(&str, &str, bool)> = json
            .iter()
            .map(|d| (d["id"].as_str().unwrap_or(""), d["role"].as_str().unwrap_or(""), d["paired"] == true))
            .collect();
        assert_eq!(
            said,
            [
                ("page1", "control", false),
                ("deck1", "buttons", true),
                ("deck2", "control", true),
                ("room1", "room", false)
            ]
        );
        assert_eq!(json[1]["name"], "Companion on studio-pc");
        assert_eq!(
            (json[1]["first_seen"].as_u64(), json[1]["last_seen"].as_u64()),
            (Some(1_795_000_000), Some(1_795_000_100))
        );
        assert_eq!(json[1]["ip"], "192.168.1.20");
        // Never a token's hash.
        assert!(!serde_json::Value::from(json.clone()).to_string().contains(&"ab".repeat(32)));
        // In another language for the window, and in English again for sp.
        let (spanish, _) = with_language(Language::Spanish, || listed_devices(&saved));
        assert_ne!(spanish, lines);
        let back: Vec<String> = spanish.iter().map(|line| english_of(line)).collect();
        assert_eq!(back, lines);
    }

    #[test]
    fn the_join_address_is_made_from_where_the_server_listens() {
        let code = "AbCdEfGhIjKlMnOpQrStUv";
        let at = |ip: &str, port| join_url("https", ip.parse().expect("an address"), port, code);
        assert_eq!(at("192.168.1.20", 4316), format!("https://192.168.1.20:4316/join/{code}"));
        assert_eq!(at("fe80::1", 4316), format!("https://[fe80::1]:4316/join/{code}"));
        assert_eq!(at("::ffff:10.0.0.5", 5000), format!("https://10.0.0.5:5000/join/{code}"));
        assert_eq!(join_url("http", IpAddr::from([10, 0, 0, 2]), 80, code), format!("http://10.0.0.2:80/join/{code}"));
    }

    #[test]
    fn the_room_phone_holds_the_room_while_connected_and_for_ten_minutes_after() {
        let t0 = Instant::now();
        let minutes = |n: u64| Duration::from_secs(60 * n);
        // Never here since the start: nobody's, though a room phone is remembered.
        assert_eq!(room_hold(false, None, t0), None);
        assert_eq!(room_hold(true, None, t0), Some(RoomHold::Connected));
        assert_eq!(room_hold(true, Some(t0), t0 + minutes(60)), Some(RoomHold::Connected));
        // Away: held for ten minutes, then not.
        assert_eq!(room_hold(false, Some(t0), t0 + minutes(4)), Some(RoomHold::Away(minutes(4))));
        assert!(room_hold(false, Some(t0), t0 + ROOM_HELD_FOR - Duration::from_secs(1)).is_some());
        assert_eq!(room_hold(false, Some(t0), t0 + ROOM_HELD_FOR), None);
        // What `sp remote room` says of each.
        let phone = || {
            let device = auth::Device {
                id: "room1".to_owned(),
                name: "Safari on an iPhone".to_owned(),
                token: "ab".repeat(32),
                first_seen: 1_795_000_000,
                last_seen: 1_795_000_100,
                ip: "192.168.1.20".to_owned(),
                role: Role::Room,
            };
            Some((device, false))
        };
        let said = |held| with_language(Language::English, || room_status_reply(false, phone(), held, 0)).text;
        assert!(said(Some(RoomHold::Connected)).starts_with("Held by Safari on an iPhone (connected)."));
        assert!(said(Some(RoomHold::Away(minutes(4)))).starts_with("Held by Safari on an iPhone, away for 4 minutes."));
        assert!(said(None).starts_with("No room code is drawn"));
    }

    #[test]
    fn remote_room_open_gives_the_address_to_join_and_asking_again_draws_nothing() {
        let mut trial = Trial::new("room-open");
        let off = with_language(Language::English, || trial.remote.open_room()).expect_err("off");
        assert_eq!(off, "Switch Remote Control on first: sp remote on.");
        assert_eq!(trial.remote.room_join_url(), None);
        trial.on();
        assert_eq!(trial.remote.room_join_url(), None, "no code drawn yet");
        assert!(!trial.remote.room_open());
        let url = trial.remote.open_room().expect("drawn");
        let port = trial.local().port();
        let code = url.strip_prefix(&format!("https://127.0.0.1:{port}/join/")).expect("where it listens").to_owned();
        assert_eq!(code.len(), 9, "{url}");
        assert!(trial.remote.room_open());
        // Asked again (the QR code drawn again), the same address: no new code is drawn.
        assert_eq!(trial.remote.room_join_url().as_deref(), Some(url.as_str()));
        assert_eq!(trial.remote.room_join_url().as_deref(), Some(url.as_str()));
        // Opened again at the computer: a new code, and the one before works no more.
        let again = trial.remote.open_room().expect("drawn");
        assert_ne!(again, url);
        assert_eq!(trial.remote.shared().expect("on").room_code().as_deref(), again.rsplit('/').next());
        // Listening on this computer only, no phone could join: it closes.
        trial.listen(&["this-computer"]).expect("kept");
        assert!(!trial.remote.room_open());
        trial.listen(&["network"]).expect("kept");
        assert!(!trial.remote.room_open(), "and stays closed when it listens on the network again");
        trial.remote.open_room().expect("drawn");
        // Switched off, it closes, and on again none is drawn.
        trial.off();
        assert_eq!(trial.remote.room_join_url(), None);
        trial.on();
        assert_eq!(trial.remote.room_join_url(), None);
        assert!(!trial.remote.room_open());
    }

    #[test]
    fn switching_off_ends_the_lookup_of_the_public_name() {
        let mut trial = Trial::new("lookup-off");
        trial.on();
        // (An address in figures, which nothing on a network is asked for.)
        trial.remote.lookup.start("127.0.0.1".to_owned(), trial.local());
        let since = Instant::now();
        while trial.remote.lookup.looked().is_none() {
            assert!(since.elapsed() < Duration::from_secs(60), "it never answers");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(trial.remote.lookup.going_on());
        trial.off();
        assert_eq!(trial.remote.lookup.looked(), None);
        // Its thread sees it at its next glance.
        let since = Instant::now();
        while trial.remote.lookup.going_on() {
            assert!(since.elapsed() < Duration::from_secs(60), "it goes on");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn no_room_code_is_drawn_while_remote_control_listens_on_this_computer_only() {
        let mut trial = Trial::unpinned("room-here");
        trial.listen(&["this-computer"]).expect("kept");
        trial.on_here();
        let refused = with_language(Language::English, || trial.remote.open_room()).expect_err("here only");
        assert_eq!(
            refused,
            "Remote Control listens on this computer only, so no phone could join: sp remote listen network."
        );
        assert!(!trial.remote.room_open());
        assert_eq!(trial.remote.room_join_url(), None);
    }

    #[test]
    fn the_rooms_code_works_on_across_a_restart_and_never_holds_up_a_certificate() {
        let mut trial = Trial::new("room-renew");
        trial.on();
        let url = trial.remote.open_room().expect("drawn");
        let code = url.rsplit('/').next().expect("the code").to_owned();
        // The code in the address the QR code shows (a trial's port is a new one each time).
        let shown =
            |trial: &Trial| trial.remote.room_join_url().and_then(|url| url.rsplit('/').next().map(str::to_owned));
        let before = trial.remote.shared().cloned().expect("on");
        // Due to be made again, as when the computer's own name changes.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        trial.remote.cert_checked = None;
        // A room code drawn (on a QR code on the wall, maybe for weeks) doesn't hold it up, as an
        // open pairing does.
        assert_eq!(trial.remote.renew_certificate_when_due(0, unreachable_bridge), Ok(true));
        let after = trial.remote.shared().cloned().expect("on again");
        assert!(!Arc::ptr_eq(&before, &after), "listening again with the new one");
        // The address the QR code shows works on: the same code, on the server started again.
        assert_eq!(shown(&trial).as_deref(), Some(code.as_str()));
        assert_eq!(before.room_code(), None, "the server switched off holds it no more");
        // The same for a new certificate asked for.
        trial.remote.new_certificate(unreachable_bridge).expect("a new certificate");
        assert_eq!(shown(&trial).as_deref(), Some(code.as_str()));
    }

    /// A certificate is made again only while no page is connected: just when the room phone has
    /// been put down locked. Its hold must go on across the restart, from when it was last here,
    /// or a box shows its code over what is on the screens, and lets anyone take the room, at
    /// once instead of ten minutes later.
    #[test]
    fn a_room_phone_put_down_a_few_minutes_ago_still_holds_the_room_across_a_restart() {
        let minutes = |n: u64| Duration::from_secs(60 * n);
        let mut trial = Trial::new("room-hold-restart");
        trial.on();
        let joined = {
            let mut store = trial.store();
            let mut code = auth::RoomCode::draw(store.wiped()).expect("drawn");
            let typed = code.code().to_owned();
            let pass = code.try_code(&typed).expect("right");
            store.remember_room("Safari on an iPhone", pass, IpAddr::from([192, 168, 1, 40])).expect("kept")
        };
        let last_here = Instant::now();
        trial.remote.shared().expect("on").room_present(&joined.id, last_here);
        let four_minutes_on = last_here + minutes(4);
        let held = |trial: &Trial| trial.remote.room_hold(four_minutes_on).map(|(phone, hold)| (phone.id, hold));
        assert_eq!(held(&trial), Some((joined.id.clone(), RoomHold::Away(minutes(4)))));
        // Due to be made again (as when the computer's own name changes), with no page connected.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        trial.remote.cert_checked = None;
        assert_eq!(trial.remote.renew_certificate_when_due(0, unreachable_bridge), Ok(true));
        // Still held on the server started again, as away for as long as before.
        assert_eq!(held(&trial), Some((joined.id.clone(), RoomHold::Away(minutes(4)))));
        // And it lapses when it would have: ten minutes after it was last here.
        assert_eq!(trial.remote.room_hold(last_here + ROOM_HELD_FOR), None);
        // Switched off for good and on again, nothing is kept: a phone not heard from since holds
        // nothing.
        trial.off();
        trial.on();
        assert_eq!(held(&trial), None);
    }

    #[test]
    fn the_room_phone_is_listed_said_and_released_at_the_computer() {
        let mut trial = Trial::new("room-release");
        trial.on();
        let now = auth::now_seconds();
        let english = |open, phone| with_language(Language::English, || room_status_reply(open, phone, None, now));
        // Nothing yet: no code, no phone.
        let none = english(trial.remote.room_open(), trial.remote.room_phone());
        assert_eq!(none.text, "No room code is drawn: sp remote room open.\nNo room phone is remembered.");
        assert_eq!(none.data, serde_json::json!({"open": false, "phone": null}));
        // A phone joined, as the server keeps it.
        trial.remote.open_room().expect("drawn");
        let joined = {
            let mut store = trial.store();
            let mut code = auth::RoomCode::draw(store.wiped()).expect("drawn");
            let typed = code.code().to_owned();
            let pass = code.try_code(&typed).expect("right");
            store.remember_room("Safari on an iPhone", pass, IpAddr::from([192, 168, 1, 40])).expect("kept")
        };
        assert_eq!(
            trial.remote.devices().last().map(|d| (d.id.clone(), d.role)),
            Some((joined.id.clone(), Role::Room))
        );
        let (phone, connected) = trial.remote.room_phone().expect("a room phone");
        assert_eq!((phone.id.as_str(), connected), (joined.id.as_str(), false));
        let said = english(true, Some((phone.clone(), false)));
        assert_eq!(
            said.text,
            format!(
                "A room code is drawn: a phone may join while nothing is on the screens.\nRoom phone {}: Safari on an \
                 iPhone, not connected; last seen 0 minutes ago.",
                joined.id
            )
        );
        assert_eq!(said.data["phone"]["connected"], false);
        assert_eq!(said.data["phone"]["name"], "Safari on an iPhone");
        // Never its token's hash, nor the code.
        assert!(!said.data.to_string().contains(&phone.token));
        let connected = english(true, Some((phone.clone(), true)));
        assert!(connected.text.ends_with(&format!("Room phone {}: Safari on an iPhone, connected.", joined.id)));
        // In each language, and in English again for sp.
        let later = |language| {
            with_language(language, || room_status_reply(true, Some((phone.clone(), false)), None, now + 300))
        };
        let in_english = later(Language::English);
        assert!(in_english.text.ends_with("last seen 5 minutes ago."), "{}", in_english.text);
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            let said = later(language);
            assert_ne!(said.text, in_english.text, "{language:?}");
            let back: Vec<String> = said.text.lines().map(english_of).collect();
            assert_eq!(back, in_english.text.lines().collect::<Vec<_>>(), "{language:?}");
        }
        // Released: forgotten, in the store and the file.
        assert_eq!(trial.remote.release_room(), Some(joined.id.clone()));
        assert!(trial.remote.room_phone().is_none());
        assert!(auth::Store::open(&trial.folder).saved.room.is_empty());
        assert_eq!(trial.remote.release_room(), None);
    }

    #[test]
    fn paired_devices_are_listed_and_forgotten_with_the_rest() {
        let mut trial = Trial::new("pair-forget");
        let page = {
            let mut store = trial.store();
            let hash = store.saved.password.clone().expect("a password");
            store.remember("Safari on an iPad", IpAddr::from([192, 168, 1, 20]), &hash).expect("kept").1
        };
        let deck = trial.paired("Companion on studio-pc", Role::Buttons);
        let listed: Vec<(String, Role)> = trial.remote.devices().into_iter().map(|d| (d.id, d.role)).collect();
        assert_eq!(listed, [(page.clone(), Role::Control), (deck.clone(), Role::Buttons)]);
        // Forget, by id, reaches a paired device, in the store and the file.
        assert_eq!(trial.remote.forget(&deck), Ok(true));
        assert_eq!(trial.remote.forget(&deck), Ok(false), "forgotten already");
        assert!(!trial.store().remembers(&deck));
        assert_eq!(auth::Store::open(&trial.folder).saved.paired, []);
        assert_eq!(trial.remote.devices().len(), 1);
        // Forget All, the pages and the programs together, with Remote Control on too.
        trial.paired("Stream Deck plugin on Windows", Role::Control);
        trial.on();
        assert_eq!(trial.remote.devices().len(), 2);
        trial.remote.forget_all().expect("saved");
        assert_eq!(trial.remote.devices(), []);
        let again = auth::Store::open(&trial.folder).saved;
        assert!(again.devices.is_empty() && again.paired.is_empty());
    }

    /// Forgotten while the settings can't be written: said once however often it is looked at,
    /// saved again by itself once they can be, and that said once too.
    #[test]
    fn a_device_forgotten_that_couldnt_be_saved_is_said_once_and_saved_later() {
        let mut trial = Trial::new("forget-unsaved");
        let deck = trial.paired("Companion on studio-pc", Role::Buttons);
        assert_eq!(trial.remote.save_narrowed().0, None);
        let in_the_way = trial.folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        assert!(trial.remote.forget(&deck).is_err());
        assert_eq!(trial.remote.devices(), []);
        let (said, again) = with_language(Language::English, || trial.remote.save_narrowed());
        let said = said.expect("said").expect_err("it couldn't be saved");
        assert!(said.starts_with("Forgotten devices are refused now, but"), "{said}");
        assert!(again.is_some(), "looked at again");
        assert_eq!(trial.remote.save_narrowed().0, None, "said once");
        std::fs::remove_dir(&in_the_way).expect("removed");
        let since = Instant::now();
        let news = loop {
            if let (Some(news), _) = trial.remote.save_narrowed() {
                break news;
            }
            assert!(since.elapsed() < std::time::Duration::from_secs(20), "never saved again");
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(news, Ok(()));
        assert_eq!(auth::Store::open(&trial.folder).saved.paired, []);
        assert_eq!(trial.remote.save_narrowed(), (None, None));
    }

    /// Switched off while the settings can't be written: off at once, an error, said once beside
    /// what is said of a device forgotten, and off in the file once it can be written. A new port,
    /// which switches it off and on, says nothing of the kind.
    #[test]
    fn switched_off_that_couldnt_be_saved_is_said_once_and_saved_later() {
        let mut trial = Trial::new("off-unsaved");
        let deck = trial.paired("Companion on studio-pc", Role::Buttons);
        trial.on();
        let in_the_way = trial.folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        trial.remote.off_and_on(unreachable_bridge).expect("on again");
        assert_eq!(trial.remote.save_narrowed(), (None, None), "on, as the file has it");
        let off = with_language(Language::English, || trial.remote.switch(false, unreachable_bridge));
        let off = off.expect_err("it couldn't be saved");
        assert!(off.starts_with("Remote Control is off now, but that couldn't be saved."), "{off}");
        assert!(!trial.remote.is_on() && !trial.remote.wanted_on());
        assert!(auth::Store::open(&trial.folder).saved.on, "the file still has it on");
        let said = |trial: &mut Trial| with_language(Language::English, || trial.remote.save_narrowed().0);
        assert_eq!(said(&mut trial), Some(Err(off)));
        assert_eq!(said(&mut trial), None, "said once");
        assert!(trial.remote.forget(&deck).is_err());
        let forgotten = said(&mut trial).expect("said too").expect_err("it couldn't be saved");
        assert!(forgotten.starts_with("Forgotten devices are refused now, but"), "{forgotten}");
        assert_eq!(said(&mut trial), None, "said once");
        std::fs::remove_dir(&in_the_way).expect("removed");
        let since = Instant::now();
        while said(&mut trial) != Some(Ok(())) {
            assert!(since.elapsed() < std::time::Duration::from_secs(20), "never saved again");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let kept = auth::Store::open(&trial.folder).saved;
        assert!(!kept.on && kept.paired.is_empty());
    }

    /// Switched on while the settings can't be written: on at once, said once that the next start may
    /// have it off, and on in the file once it can be written, which is said too.
    #[test]
    fn switched_on_that_couldnt_be_saved_is_said_once_and_saved_later() {
        let mut trial = Trial::new("on-unsaved");
        trial.on();
        trial.remote.switch(false, unreachable_bridge).expect("off");
        let in_the_way = trial.folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        trial.remote.switch(true, unreachable_bridge).expect("on all the same");
        assert!(trial.remote.is_on() && !auth::Store::open(&trial.folder).saved.on);
        let said = |trial: &mut Trial| with_language(Language::English, || trial.remote.save_narrowed().0);
        let told = said(&mut trial).expect("said").expect_err("it couldn't be saved");
        assert!(told.starts_with("Remote Control is on now, but that couldn't be saved."), "{told}");
        assert_eq!(said(&mut trial), None, "said once");
        std::fs::remove_dir(&in_the_way).expect("removed");
        let since = Instant::now();
        while said(&mut trial) != Some(Ok(())) {
            assert!(since.elapsed() < std::time::Duration::from_secs(20), "never saved again");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(auth::Store::open(&trial.folder).saved.on);
    }

    #[test]
    fn the_announcement_follows_remote_control_as_it_runs() {
        let mut trial = Trial::new("announce");
        // What a person's copy would announce, as this computer named church-mac, asked of the
        // state alone: nothing is ever announced from a test (`Daemon::start` refuses).
        // (Started with SOFTPRESENTER_REMOTE_ANNOUNCE=1, as only such a copy announces.)
        let wanted = |trial: &mut Trial| {
            trial.remote.local_name = Some("church-mac.local".to_owned());
            (trial.remote.quiet, trial.remote.announce_switched) = (false, true);
            let wanted = trial.remote.announcement();
            (trial.remote.quiet, trial.remote.announce_switched) = (true, false);
            wanted
        };
        let hex = |trial: &Trial| announce::fingerprint_hex(trial.remote.fingerprint().expect("on")).expect("a key");
        assert_eq!(wanted(&mut trial), Ok(None), "off");
        trial.on();
        // This copy is quiet: nothing is announced.
        assert_eq!(trial.remote.announcement(), Ok(None));
        assert!(trial.remote.announcer.is_none());
        let announced = wanted(&mut trial).expect("announced").expect("on for the network");
        assert_eq!(announced.instance, "church-mac");
        assert_eq!(announced.port, trial.local().port(), "the port it listens on");
        assert_eq!(announced.fingerprint_hex, hex(&trial));

        // A new port: announced on it.
        let port = free_port();
        trial.remote.set_port(port, unreachable_bridge).expect("a new port");
        assert_eq!(wanted(&mut trial).expect("announced").map(|a| a.port), Some(port));
        // A new certificate: with its new key.
        let before = announced.fingerprint_hex;
        trial.remote.new_certificate(unreachable_bridge).expect("a new certificate");
        let renewed = wanted(&mut trial).expect("announced").expect("on");
        assert_ne!(renewed.fingerprint_hex, before);
        assert_eq!(renewed.fingerprint_hex, hex(&trial));
        // Made again when due: the same key, the same port.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        trial.remote.cert_checked = None;
        assert_eq!(trial.remote.renew_certificate_when_due(0, unreachable_bridge), Ok(true));
        assert_eq!(wanted(&mut trial), Ok(Some(renewed.clone())));
        // On this computer only: nothing; on the network again: announced again.
        trial.listen(&["this-computer"]).expect("here");
        assert_eq!(wanted(&mut trial), Ok(None));
        trial.listen(&["network"]).expect("the network");
        assert_eq!(wanted(&mut trial), Ok(Some(renewed)));
        // No name on the network to be announced by: said, never made up.
        (trial.remote.quiet, trial.remote.announce_switched) = (false, true);
        trial.remote.local_name = None;
        assert!(trial.remote.announcement().is_err());
        (trial.remote.quiet, trial.remote.announce_switched) = (true, false);
        // Off: nothing.
        trial.off();
        assert_eq!(wanted(&mut trial), Ok(None));
        assert!(trial.remote.announcer.is_none());
    }

    /// What a test's stand-in responders were asked, so far.
    fn asked(asked: &Arc<Mutex<announce::Asked>>) -> announce::Asked {
        asked.lock().expect("the counts").clone()
    }

    /// The key Remote Control presents now, as the record carries it.
    fn key_announced(trial: &Trial) -> String {
        announce::fingerprint_hex(trial.remote.fingerprint().expect("on")).expect("a key")
    }

    #[test]
    fn without_its_switch_remote_control_on_for_the_network_announces_nothing() {
        let (mut trial, asked) = Trial::announcing("announce-unswitched");
        trial.remote.announce_switched = false;
        trial.on();
        let said = self::asked(&asked);
        assert_eq!((said.started, said.announced.len()), (0, 0), "no responder, nothing announced");
        assert!(trial.remote.announcer.is_none());
        // On the network still, as it was asked, and nothing logged as a failure.
        assert!(!trial.remote.announce_failure_said);
    }

    #[test]
    fn switching_on_for_the_network_announces_remote_control() {
        let (mut trial, asked) = Trial::announcing("announce-on");
        trial.on();
        let said = self::asked(&asked);
        assert_eq!(said.started, 1, "one responder started");
        let announced = announce::Announcement {
            instance: "church-mac".to_owned(),
            port: trial.local().port(),
            fingerprint_hex: key_announced(&trial),
        };
        assert_eq!(said.announced, [(1, announced)], "the port it listens on and the key it presents");
        assert!(trial.remote.announcer.is_some());
        // Switched on again while on: nothing more.
        trial.on();
        assert_eq!(self::asked(&asked).announced.len(), 1);
    }

    #[test]
    fn switching_off_takes_the_announcement_back_and_so_does_quitting() {
        // A responder of the test's own, given to Remote Control on, so this checks switching off
        // alone, whatever switching on did.
        let mut trial = Trial::new("announce-off");
        let own = Arc::new(Mutex::new(announce::Asked::default()));
        let responder = |asked: &Arc<Mutex<announce::Asked>>| {
            let mut responder = announce::Counted::start(asked);
            let record = announce::Announcement {
                instance: "church-mac".to_owned(),
                port: 4316,
                fingerprint_hex: "ab".repeat(32),
            };
            announce::Responder::announce(&mut responder, &record).expect("announced");
            Box::new(responder) as Box<dyn announce::Responder>
        };
        trial.on();
        trial.remote.announcer = Some(responder(&own));
        trial.off();
        let said = asked(&own);
        assert_eq!((said.withdrawn, said.stopped_soon, said.stopped_now), (1, 1, 0), "taken back, never waited for");
        assert!(trial.remote.announcer.is_none());
        // As the app quits: taken back and stopped, waited for.
        let quitting = Arc::new(Mutex::new(announce::Asked::default()));
        trial.on();
        trial.remote.announcer = Some(responder(&quitting));
        trial.remote.stop_announcing();
        let said = asked(&quitting);
        assert_eq!((said.withdrawn, said.stopped_soon, said.stopped_now), (1, 0, 1), "taken back, waited for");
        assert!(trial.remote.announcer.is_none());
    }

    #[test]
    fn this_computer_only_takes_the_announcement_back_and_the_network_announces_again() {
        let (mut trial, asked) = Trial::announcing("announce-listen");
        trial.on();
        trial.listen(&["this-computer"]).expect("here");
        let said = self::asked(&asked);
        assert_eq!((said.started, said.announced.len()), (1, 1));
        assert_eq!((said.withdrawn, said.stopped_soon), (1, 1), "taken back, and the responder stopped");
        assert!(trial.remote.announcer.is_none(), "nothing is announced on this computer only");
        trial.listen(&["network"]).expect("the network");
        let said = self::asked(&asked);
        assert_eq!(said.started, 2, "a responder started again");
        assert_eq!(said.announced.last().map(|(on, record)| (*on, record.port)), Some((2, trial.local().port())));
    }

    #[test]
    fn a_restart_announces_again_on_the_same_responder() {
        let (mut trial, asked) = Trial::announcing("announce-restart");
        trial.on();
        // A new port: registered over the old record, on the one responder, never taken back
        // (lists keep the computer).
        let port = free_port();
        trial.remote.set_port(port, unreachable_bridge).expect("a new port");
        let said = self::asked(&asked);
        assert_eq!((said.started, said.withdrawn, said.stopped_soon, said.stopped_now), (1, 0, 0, 0));
        assert_eq!(said.announced.len(), 2);
        assert_eq!((said.announced[1].0, said.announced[1].1.port), (1, port));
        // A new certificate: with the new key.
        let before = said.announced[1].1.clone();
        trial.remote.new_certificate(unreachable_bridge).expect("a new certificate");
        let said = self::asked(&asked);
        assert_eq!((said.started, said.withdrawn, said.announced.len()), (1, 0, 3));
        let renewed = said.announced[2].clone();
        assert_eq!(renewed.0, 1);
        assert_ne!(renewed.1.fingerprint_hex, before.fingerprint_hex);
        assert_eq!(renewed.1.fingerprint_hex, key_announced(&trial));
        assert_eq!(renewed.1.port, port);
        // Made again when due: the same key and port, announced again.
        std::fs::remove_file(trial.folder.join("cert.json")).expect("the certificate's note");
        trial.remote.cert_checked = None;
        assert_eq!(trial.remote.renew_certificate_when_due(0, unreachable_bridge), Ok(true));
        let said = self::asked(&asked);
        assert_eq!((said.started, said.withdrawn, said.stopped_soon), (1, 0, 0));
        assert_eq!(said.announced.last(), Some(&renewed));
    }

    #[test]
    fn only_stopping_takes_the_record_back_and_a_restart_registers_over_it() {
        let (mut trial, asked) = Trial::announcing("announce-in-place");
        trial.on();
        let counts = |asked: &Arc<Mutex<announce::Asked>>| {
            let said = self::asked(asked);
            (said.started, said.announced.len(), said.withdrawn)
        };
        assert_eq!(counts(&asked), (1, 1, 0));
        // A restart that goes on announcing: one record registered over the old, no take-back.
        trial.remote.set_port(free_port(), unreachable_bridge).expect("a new port");
        assert_eq!(counts(&asked), (1, 2, 0), "a restart took the record back");
        // On this computer only, announcing stops: one take-back.
        trial.listen(&["this-computer"]).expect("here");
        assert_eq!(counts(&asked), (1, 2, 1));
        // On the network again, a responder of its own; then switched off: one take-back.
        trial.listen(&["network"]).expect("the network");
        assert_eq!(counts(&asked), (2, 3, 1));
        trial.off();
        assert_eq!(counts(&asked), (2, 3, 2));
    }

    #[test]
    fn a_restart_that_fails_stops_the_announcement() {
        let (mut trial, asked) = Trial::announcing("announce-fails");
        trial.on();
        let held = std::net::TcpListener::bind("127.0.0.1:0").expect("a port held");
        let port = held.local_addr().expect("port").port();
        trial.remote.set_port(port, unreachable_bridge).expect_err("the port is held");
        assert!(!trial.remote.is_on());
        let said = self::asked(&asked);
        assert_eq!((said.withdrawn, said.stopped_soon), (1, 1), "nothing is announced while it is off");
        assert!(trial.remote.announcer.is_none());
        drop(held);
    }

    /// A Windows path written with forward slashes (as an imported song file or a typed path may
    /// give it) is cut to its file name too: the user's name in it stays on the computer.
    #[test]
    fn audit_h3_every_absolute_path_is_cut_whatever_its_slashes_or_root() {
        assert_eq!(without_paths("Can't open C:/Users/Pat/Videos/a.mp4"), "Can't open a.mp4");
        assert_eq!(without_paths("Can't open /srv/church/Videos/a.mp4"), "Can't open a.mp4");
        assert_eq!(without_paths("Can't open /data/sp/a.mp4"), "Can't open a.mp4");
        assert_eq!(without_paths("Can't open /usr/local/a.mp4"), "Can't open a.mp4");
        assert_eq!(without_paths("Can't open /etc/sp/a.mp4"), "Can't open a.mp4");
        assert_eq!(without_paths("Can't open /nix/store/a.mp4"), "Can't open a.mp4");
        assert!(is_whole_path("C:/Videos/a.mp4"));
    }

    /// The roots and the forward-slash drive letter cut only paths: an address on the web, with
    /// `/data/` or `/usr/` in it or a scheme before its colon, is left whole.
    #[test]
    fn a_web_address_is_not_taken_for_a_path() {
        for text in [
            "See https://example.com/data/feed.json",
            "Open http://192.168.1.5:8080/usr/a.mp4 (the stream)",
            "Watch at https://church.example/srv/live",
            "Stream key rtmp://a.example/etc/live",
        ] {
            assert_eq!(without_paths(text), text);
        }
        assert!(!is_whole_path("https://example.com/data/feed.json"));
        assert!(!is_whole_path("rtmp://a.example/etc/live"));
    }
}
