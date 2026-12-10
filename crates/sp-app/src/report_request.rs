//! Report a Problem or Ask for Something: the window that Settings' Report or Request… key,
//! Settings › About's row and the last card of Settings › Integrations open, where someone tells
//! the SoftPresenter project what isn't working, an idea, or which app or device their church
//! would connect, and sends it.
//!
//! **What is sent:** the kind (`problem`, `idea` or `integration`), what was typed in the three
//! fields (the third may be empty), SoftPresenter's version and the system's name (macOS,
//! Windows or Linux); and, while "Include this computer's details and its recent log" is ticked
//! (it is unless unticked), the computer's details and the recent log cleaned as the anonymous
//! reports clean theirs ([`attachment`]). See What's Sent shows that whole, in words, in the
//! fields' place, and what it shows is what goes: it is gathered once each time the window
//! opens, and Send sends that very gathering. One HTTPS POST of gzip JSON to the project's own
//! server (the one the anonymous reports go to, with the app's usual TLS and no redirects), from
//! a thread of its own. No name, no email, no install id, no cookie. Nobody writes back.
//!
//! **What is typed stays,** with its kind, until it is sent (or the app quits: it is never
//! written down), however the window is left (Cancel, ✕, Esc, a failure), and the window opens
//! again as it was. Choosing another kind changes the fields' questions and nothing else. Once
//! sent, the window opens empty.
//!
//! **Another part of the program may send something with a report of something that isn't
//! working** ([`Companion`]); See What's Sent then says so first. A build that sets none sends the
//! request alone.
//!
//! **A test copy sends nowhere** (quiet, with a data folder of its own, or saving a picture):
//! Send says so instead. The one exception is the testing aid in [`target`].
//!
//! The design's measures: 520 × 530 in every state, the keys' row keeping its height while it is
//! sending; the three kinds share the top row on one line where their names fit (evenly unless one
//! needs more), and in even thirds on two lines where a language's names need it, never in
//! smaller letters.

pub mod attachment;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::time::Duration;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use serde::Serialize;

pub use attachment::{Attachment, Seen};

use crate::i18n::{t, tf};
use crate::quick_help::Hint;
use crate::studio::{
    CARD, CARE, Flat, ON_EDGE, PANEL, RADIUS, SELECTED, TEXT, TEXT_DIM, TEXT_FAINT, flat_button, semibold,
};

/// The server's route, after the reports server's address.
const ROUTE: &str = "/v1/request";
/// The most characters each field takes, as the design's fields do. The server takes more (100
/// and 2000).
pub const NAME_MOST: usize = 80;
pub const TEXT_MOST: usize = 600;
/// What the server takes at the most: as sent (gzip), and uncompressed. The attachment is made
/// to leave room for the most that can be typed (`attachment`), so a request never passes them.
const MOST_SENT: usize = 64 * 1024;
const MOST_RAW: usize = 128 * 1024;
/// How long a send waits for the details that are still being gathered.
const GATHER_WAIT: Duration = Duration::from_secs(30);

/// The window's size in every state, as the design's.
pub const SIZE: Vec2 = vec2(520.0, 530.0);
const SIDE: f32 = 18.0;
/// The title's row.
const HEAD: f32 = 58.0;
/// The keys' row.
const KEY: f32 = 30.0;
/// The body, in every state: what is left between the title's row and the keys, with 14 above
/// the keys.
const BODY: f32 = 410.0;
/// Between a field and the label of the next, and under a label.
const GAP: f32 = 10.0;
const UNDER_LABEL: f32 = 5.0;
/// The first field.
const FIELD: f32 = 32.0;
/// Under the kinds' row.
const KINDS_GAP: f32 = 12.0;
/// The tick's row, at least; its words may take two lines where a language needs them.
const TICK_ROW: f32 = 26.0;
/// The tick's box, and the room between it and its words.
const TICK_BOX: f32 = 16.0;
const TICK_GAP: f32 = 8.0;
/// The kinds' row on one line, and the room round its pills.
const KINDS_ROW: f32 = 30.0;
const KINDS_INSET: f32 = 3.0;
const KINDS_BETWEEN: f32 = 2.0;
const KINDS_PAD: f32 = 8.0;

/// What is told: something isn't working, an idea, or an app or device to connect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Problem,
    Idea,
    Integration,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Problem, Kind::Idea, Kind::Integration];

    /// As it is sent.
    pub fn code(self) -> &'static str {
        match self {
            Kind::Problem => "problem",
            Kind::Idea => "idea",
            Kind::Integration => "integration",
        }
    }

    /// Its name, on its key at the top.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Problem => t("integrations.ask.kind.problem", "Something Isn\u{2019}t Working"),
            Kind::Idea => t("integrations.ask.kind.idea", "An Idea"),
            Kind::Integration => t("integrations.ask.kind.integration", "Connect an App or Device"),
        }
    }

    /// The three fields' questions, and the example in the second.
    fn questions(self) -> [&'static str; 4] {
        match self {
            Kind::Problem => [
                t("integrations.ask.problem.name", "What isn\u{2019}t working, in a few words"),
                t("integrations.ask.problem.what", "What happens, and what should happen instead?"),
                t("integrations.ask.problem.how", "What were you doing just before?"),
                t("integrations.ask.problem.what.hint", "For example: the video froze on the second song"),
            ],
            Kind::Idea => [
                t("integrations.ask.idea.name", "The idea, in a few words"),
                t("integrations.ask.idea.what", "What should SoftPresenter do?"),
                t("integrations.ask.idea.how", "How would your church use it?"),
                t("integrations.ask.idea.what.hint", "For example: a countdown that starts by itself at 9:55"),
            ],
            Kind::Integration => [
                t("integrations.ask.name", "App, service or device"),
                t("integrations.ask.what", "What should it do in SoftPresenter?"),
                t("integrations.ask.how", "How does your church use it?"),
                t("integrations.ask.what.hint", "For example: bring this week\u{2019}s set list in as a playlist"),
            ],
        }
    }

    /// What its key at the top does, for Quick Help.
    fn hint(self) -> &'static str {
        match self {
            Kind::Problem => {
                t("quickhelp.request.kind.problem", "Tell the SoftPresenter project something isn\u{2019}t working.")
            }
            Kind::Idea => t("quickhelp.request.kind.idea", "Suggest something SoftPresenter could do."),
            Kind::Integration => t(
                "quickhelp.request.kind.integration",
                "Ask for an app or device your church uses to work with SoftPresenter.",
            ),
        }
    }

    /// What Send says under it when a field needed is empty.
    fn refused(self) -> &'static str {
        match self {
            Kind::Integration => t("integrations.ask.refused", "Say which app or device, and what it should do"),
            Kind::Problem | Kind::Idea => {
                t("integrations.ask.refused.other", "Say what it is in a few words, and a little more below")
            }
        }
    }

    /// The repository's form for this kind, with nothing typed in it: a bug for a problem, an idea
    /// for the others.
    pub fn issue_url(self) -> &'static str {
        match self {
            Kind::Problem => "https://github.com/esraell/SoftPresenter/issues/new?template=bug.yml",
            Kind::Idea | Kind::Integration => "https://github.com/esraell/SoftPresenter/issues/new?template=idea.yml",
        }
    }
}

/// Why a request couldn't be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The server couldn't be reached at all.
    Offline,
    /// It was reached and gave no answer in time (or the send's thread went away).
    NoAnswer,
    /// It answered, and didn't take the request (400, 413, 503 and the like).
    NotTaken,
    /// It answered that too many came from this network just now (429): a minute later it will.
    TooMany,
    /// This is a test copy, which sends nothing.
    TestCopy,
}

/// Where the window is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The fields, to fill in.
    Form,
    /// Sent, waiting for the answer.
    Sending,
    /// It couldn't be sent; what was typed is kept.
    Failed(Why),
    /// It was taken.
    Sent,
}

/// Where requests go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub url: String,
    /// A test copy pointed at a server on this computer, which may use plain http.
    pub local: bool,
}

/// How a request goes out, given the gzip body: [`post`], or a stand-in in the tests.
type Post = fn(&Target, &[u8]) -> Result<(), Why>;

/// Which window the report window is drawn over: Settings (its key under the list, About's row,
/// the Integrations card), or the operator's window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Settings,
    Home,
}

/// Something else another part of the program sends with a report of something that isn't
/// working, while the tick is on: what See What's Sent says of it, and how it goes. Set once, as
/// the app starts ([`set_companion`]); a build that sets none sends the request alone.
pub struct Companion {
    /// What See What's Sent says also goes, in the window's language, first, above the rest; or
    /// nothing, when nothing more goes now (then nothing more is said or sent). Asked on the
    /// window's thread, as it draws: it must not wait.
    pub words: fn() -> Option<String>,
    /// Sends it, given what was typed (the three fields, a blank line between them). Called once
    /// for each report (again only when the words or the kind change), on the send's own thread,
    /// as the request goes; never on the window's.
    pub send: fn(&str),
}

static COMPANION: OnceLock<Companion> = OnceLock::new();

/// Sets what goes with a report of something that isn't working ([`Companion`]), once. A build
/// that sends nothing more never calls it.
#[allow(dead_code)]
pub fn set_companion(companion: Companion) {
    let _ = COMPANION.set(companion);
}

/// The attachment of one opening of the window: gathered on a thread of its own, waited for by
/// a send that comes before it is ready.
#[derive(Default)]
struct Gathering {
    done: Mutex<Option<Arc<Attachment>>>,
    ready: Condvar,
}

impl Gathering {
    fn put(&self, attachment: Attachment) {
        *self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(attachment));
        self.ready.notify_all();
    }

    /// The attachment, if it is ready.
    fn get(&self) -> Option<Arc<Attachment>> {
        self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// The attachment, waiting for it at the most `wait`.
    fn wait(&self, wait: Duration) -> Option<Arc<Attachment>> {
        let done = self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (done, _) = self
            .ready
            .wait_timeout_while(done, wait, |done| done.is_none())
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        done.clone()
    }
}

/// The window, what is typed in it, and the request on its way.
pub struct ReportRequest {
    pub shown: bool,
    pub kind: Kind,
    pub name: String,
    pub what: String,
    pub how: String,
    /// Include this computer's details and its recent log: on unless unticked.
    pub include: bool,
    /// See What's Sent is shown in the fields' place.
    pub seeing: bool,
    pub phase: Phase,
    /// The answer of the request on its way.
    waiting: Option<mpsc::Receiver<Result<(), Why>>>,
    /// The window has opened and wants what the window knows of the computer (`App` gives it
    /// at the next turn of the event loop: [`ReportRequest::give_seen`]).
    seen_wanted: bool,
    /// This opening's attachment, once its gathering has begun.
    gathering: Option<Arc<Gathering>>,
    /// Send refused (a field needed is empty), under Send for a moment.
    refusal: Option<crate::notices::Cue>,
    /// The first field takes the keyboard at the next drawing.
    focus: bool,
    /// Where requests go, once asked; `None` inside in a test copy.
    target: Option<Option<Target>>,
    /// Where the log is read from, once asked; the app's own log's folder.
    log_folder: Option<Option<PathBuf>>,
    post: Post,
    /// Which window it is drawn over.
    place: Place,
    /// What goes with a report of something that isn't working ([`Companion`]), if anything does.
    companion: Option<&'static Companion>,
    /// The kind and words the companion went with last (Try Again with the same ones doesn't send
    /// it again; other words or another kind do).
    companion_sent: Option<[String; 4]>,
    /// Testing aid: Send as soon as the gathering is in (`demo("live-send")`).
    send_once_gathered: bool,
}

impl Default for ReportRequest {
    fn default() -> Self {
        ReportRequest {
            shown: false,
            kind: Kind::Problem,
            name: String::new(),
            what: String::new(),
            how: String::new(),
            include: true,
            seeing: false,
            phase: Phase::Form,
            waiting: None,
            seen_wanted: false,
            gathering: None,
            refusal: None,
            focus: false,
            target: None,
            log_folder: None,
            post,
            place: Place::Settings,
            companion: COMPANION.get(),
            companion_sent: None,
            send_once_gathered: false,
        }
    }
}

/// The system's name, as the window's line says it and as it is sent.
pub fn system_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(windows) {
        "Windows"
    } else {
        "Linux"
    }
}

/// Where this copy sends requests, or nowhere. A test copy never sends: one with
/// `SOFTPRESENTER_QUIET`, with a data folder of its own (`SOFTPRESENTER_DATA`), or saving a
/// picture (`capture`). The one exception is the testing aid below.
fn target(capture: bool, var: impl Fn(&str) -> Option<String>) -> Option<Target> {
    let set = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    // Testing aid: SOFTPRESENTER_REQUEST_TEST_URL=http://127.0.0.1:<port> sends a test copy's
    // reports and requests to a server on this computer (the reports Worker run locally).
    // Honoured only together with SOFTPRESENTER_DATA, and only for 127.0.0.1 or localhost, with
    // a port at most and no path; with any other address the copy sends nowhere.
    if let Some(address) = var("SOFTPRESENTER_REQUEST_TEST_URL").filter(|address| !address.is_empty()) {
        let address = address.trim().trim_end_matches('/').to_owned();
        let local = crate::reports::is_local_test_address(&address);
        return (set("SOFTPRESENTER_DATA") && local).then(|| Target { url: format!("{address}{ROUTE}"), local: true });
    }
    if capture || set("SOFTPRESENTER_QUIET") || set("SOFTPRESENTER_DATA") {
        return None;
    }
    Some(Target { url: format!("{}{ROUTE}", crate::reports::SERVER), local: false })
}

/// Whether this run only saves a picture.
fn capture_run() -> bool {
    std::env::vars_os().any(|(name, _)| name.to_string_lossy().starts_with("SOFTPRESENTER_CAPTURE"))
        || std::env::args().any(|word| word == "--capture-home")
}

/// What is sent: these fields, as JSON, and nothing else.
#[derive(Serialize)]
struct Body<'a> {
    kind: &'static str,
    name: &'a str,
    what: &'a str,
    how: &'a str,
    version: &'a str,
    system: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<&'a attachment::Details>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<&'a [String]>,
}

/// The JSON sent for these words, with this copy's version and system and, when there is one,
/// the attachment (the log only with the details, as the server takes it).
pub fn body(kind: Kind, name: &str, what: &str, how: &str, attachment: Option<&Attachment>) -> Vec<u8> {
    let attachment = attachment.filter(|attachment| !attachment.is_empty());
    let body = Body {
        kind: kind.code(),
        name,
        what,
        how,
        version: crate::updates::VERSION,
        system: system_name(),
        details: attachment.map(|attachment| &attachment.details),
        log: attachment.map(|attachment| attachment.log.as_slice()).filter(|log| !log.is_empty()),
    };
    serde_json::to_vec(&body).unwrap_or_default()
}

/// The words as they are sent: the ends trimmed; a carriage return (pasted from Windows) made a
/// new line; the characters the server refuses or nobody types left out (control characters,
/// and those that reorder text on screen), keeping new lines and tabs in the texts; and at most
/// `most` characters, whatever the field let in.
fn cleaned(text: &str, one_line: bool, most: usize) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = text
        .chars()
        .filter(|&c| {
            let reorders = matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            let allowed_control = !one_line && matches!(c, '\n' | '\t');
            !reorders && (!c.is_control() || allowed_control)
        })
        .collect();
    let cut: String = kept.trim().chars().take(most).collect();
    cut.trim_end().to_owned()
}

/// What the server's answer means: taken (2xx), too many just now (429), or not taken.
fn answer_of(status: u16) -> Result<(), Why> {
    match status {
        200..=299 => Ok(()),
        429 => Err(Why::TooMany),
        _ => Err(Why::NotTaken),
    }
}

/// Sends one request, already compressed: the gzip and the headers saying so, and nothing else
/// (no key, no cookie, no install id). The app's usual TLS; no redirects; connecting may take
/// five seconds and the whole exchange twenty.
pub fn post(target: &Target, gzip: &[u8]) -> Result<(), Why> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(20)))
        .https_only(!target.local)
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("SoftPresenter")
        .build()
        .into();
    let sent = agent
        .post(&target.url)
        .header("Content-Type", "application/json")
        .header("Content-Encoding", "gzip")
        .send(gzip);
    match sent {
        // The server's words are never shown, only what its answer means.
        Ok(response) => answer_of(response.status().as_u16()),
        Err(ureq::Error::Timeout(_)) => Err(Why::NoAnswer),
        Err(_) => Err(Why::Offline),
    }
}

/// The JSON compressed as it goes, or nothing when it would pass the server's limits (which
/// nothing typed in the window and gathered can).
fn compressed(json: &[u8]) -> Option<Vec<u8>> {
    let gzip = crate::reports::format::gzip(json);
    (json.len() <= MOST_RAW && !gzip.is_empty() && gzip.len() <= MOST_SENT).then_some(gzip)
}

impl ReportRequest {
    /// Shows the window as it was left (or with the answer that came while it was shut). `kind`
    /// chooses a kind (the Integrations card: Connect an App or Device); without one it opens
    /// at Something Isn't Working unless words are typed under another. A window that was shut
    /// begins a new gathering of what goes with it (it wants what the window knows of the
    /// computer); one already shown keeps its own, so Send still sends what See What's Sent
    /// showed, and so does a request on its way.
    pub fn open(&mut self, kind: Option<Kind>) {
        self.open_in(Place::Settings, kind);
    }

    /// As [`ReportRequest::open`], over the window `place` names; a window shown over the other
    /// comes over this one, unless a request is on its way.
    pub fn open_in(&mut self, place: Place, kind: Option<Kind>) {
        // Shown over the other window (which may have been closed since), it comes over this one,
        // unless a request is on its way from there.
        if self.waiting.is_none() {
            self.place = place;
        }
        self.poll();
        if self.phase == Phase::Sent {
            self.phase = Phase::Form;
        }
        match kind {
            Some(kind) => self.kind = kind,
            None if self.name.trim().is_empty() && self.what.trim().is_empty() && self.how.trim().is_empty() => {
                self.kind = Kind::Problem;
            }
            None => {}
        }
        let was_shown = self.shown;
        self.shown = true;
        self.focus = matches!(self.phase, Phase::Form | Phase::Failed(_));
        if self.waiting.is_none() && !was_shown {
            self.seen_wanted = true;
            self.gathering = None;
        }
    }

    pub fn shown_in(&self, place: Place) -> bool {
        self.shown && self.place == place
    }

    /// Puts the window away, keeping what is typed; once sent, it opens empty next time.
    pub fn close(&mut self) {
        self.shown = false;
        self.refusal = None;
        self.seeing = false;
        if self.phase == Phase::Sent {
            self.phase = Phase::Form;
        }
    }

    /// Whether the window waits for what the window knows of the computer.
    pub fn wants_seen(&self) -> bool {
        self.seen_wanted
    }

    /// What the window knows of the computer (kinds, counts and sizes), from the event loop
    /// after the window opened: the gathering begins, on a thread of its own.
    pub fn give_seen(&mut self, seen: Seen) {
        self.seen_wanted = false;
        let folder = self.log_folder.get_or_insert_with(crate::applog::folder).clone();
        let gathering = Arc::new(Gathering::default());
        let filling = gathering.clone();
        let started = std::thread::Builder::new().name("report details".to_owned()).spawn(move || {
            let scrubber = crate::log_scrub::Scrubber::from_env();
            filling.put(Attachment::gather(&seen, folder.as_deref(), &scrubber));
        });
        if started.is_ok() {
            self.gathering = Some(gathering);
        }
    }

    /// The attachment, once gathered.
    fn attachment(&self) -> Option<Arc<Attachment>> {
        self.gathering.as_ref().and_then(|gathering| gathering.get())
    }

    /// What See What's Sent shows: everything that goes with the words, in words, once it is
    /// gathered; exactly what Send sends.
    pub fn sent_text(&self) -> Option<String> {
        let text = self.attachment()?.text();
        Some(match self.companion_words() {
            Some(words) => format!("{words}\n\n{text}"),
            None => text,
        })
    }

    /// What the companion says goes with this report, when something does: for something that
    /// isn't working, and only while the companion says something goes now.
    fn companion_words(&self) -> Option<String> {
        self.companion.filter(|_| self.kind == Kind::Problem).and_then(|companion| (companion.words)())
    }

    /// The JSON Send would send now, for these words and this gathering (the tests read it).
    #[cfg(test)]
    pub fn sent_json(&self) -> Vec<u8> {
        let attachment = if self.include { self.attachment() } else { None };
        body(
            self.kind,
            &cleaned(&self.name, true, NAME_MOST),
            &cleaned(&self.what, false, TEXT_MOST),
            &cleaned(&self.how, false, TEXT_MOST),
            attachment.as_deref(),
        )
    }

    /// Takes the answer of the request on its way, if it has come.
    pub fn poll(&mut self) {
        let Some(waiting) = &self.waiting else { return };
        let answer = match waiting.try_recv() {
            Ok(answer) => answer,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(Why::NoAnswer),
        };
        self.waiting = None;
        self.phase = match answer {
            Ok(()) => {
                self.name.clear();
                self.what.clear();
                self.how.clear();
                self.include = true;
                self.seeing = false;
                self.companion_sent = None;
                Phase::Sent
            }
            Err(why) => Phase::Failed(why),
        };
    }

    /// Chooses a kind: the fields' questions change, and nothing typed.
    pub fn choose(&mut self, kind: Kind) {
        if matches!(self.phase, Phase::Form | Phase::Failed(_)) {
            self.kind = kind;
        }
    }

    /// The tick: unticked, nothing goes with the words, and See What's Sent is put away.
    pub fn set_include(&mut self, include: bool) {
        self.include = include;
        if !include {
            self.seeing = false;
        }
    }

    /// See What's Sent, or Back to the Form.
    pub fn toggle_seeing(&mut self) {
        self.seeing = self.include && !self.seeing;
    }

    /// Where requests go, asked once.
    fn target(&mut self) -> Option<Target> {
        self.target.get_or_insert_with(|| target(capture_run(), |name| std::env::var(name).ok())).clone()
    }

    /// Send (or Try Again): refused while the first field or the second is empty; in a test copy,
    /// says it sends nothing; otherwise sends from a thread of its own, with this opening's
    /// gathering when the tick is on (waiting for it if it isn't ready yet), and calls `wake` when
    /// the answer is in (the window also looks for it while it waits).
    pub fn send(&mut self, wake: impl Fn() + Send + 'static) {
        if self.waiting.is_some() || matches!(self.phase, Phase::Sending | Phase::Sent) {
            return;
        }
        let (name, what, how) = (
            cleaned(&self.name, true, NAME_MOST),
            cleaned(&self.what, false, TEXT_MOST),
            cleaned(&self.how, false, TEXT_MOST),
        );
        if name.is_empty() || what.is_empty() {
            self.refusal = Some(crate::notices::Cue::new(self.kind.refused()));
            return;
        }
        self.refusal = None;
        self.seeing = false;
        let Some(target) = self.target() else {
            crate::applog::event("request", "Not sent: a test copy sends nothing");
            self.phase = Phase::Failed(Why::TestCopy);
            return;
        };
        let gathering = if self.include { self.gathering.clone() } else { None };
        let kind = self.kind;
        // What goes with a report of something that isn't working, while the tick is on and the
        // companion says something goes now: once for this kind and these words, not again with
        // Try Again; other words or another kind send it again.
        let sent_with = [kind.code(), name.as_str(), what.as_str(), how.as_str()].map(str::to_owned);
        let companion = self
            .companion
            .filter(|_| self.include && self.companion_words().is_some())
            .filter(|_| self.companion_sent.as_ref() != Some(&sent_with))
            .map(|companion| (companion.send, [name.as_str(), what.as_str(), how.as_str()].map(str::to_owned)));
        if companion.is_some() {
            self.companion_sent = Some(sent_with);
        }
        let (tx, rx) = mpsc::channel();
        let post = self.post;
        let started = std::thread::Builder::new().name("report request".to_owned()).spawn(move || {
            if let Some((send, typed)) = companion {
                let typed: Vec<&str> = typed.iter().map(String::as_str).filter(|words| !words.is_empty()).collect();
                send(&typed.join("\n\n"));
            }
            let attachment = gathering.and_then(|gathering| gathering.wait(GATHER_WAIT));
            let json = body(kind, &name, &what, &how, attachment.as_deref());
            let answer = match compressed(&json) {
                Some(gzip) => post(&target, &gzip),
                None => Err(Why::NotTaken),
            };
            match answer {
                Ok(()) => crate::applog::event("request", &format!("Report or request sent ({})", kind.code())),
                Err(why) => crate::applog::event("request", &format!("Report or request not sent: {why:?}")),
            }
            let _ = tx.send(answer);
            wake();
        });
        match started {
            Ok(_) => {
                self.waiting = Some(rx);
                self.phase = Phase::Sending;
            }
            Err(_) => self.phase = Phase::Failed(Why::NoAnswer),
        }
    }

    /// Testing aid: `SOFTPRESENTER_CAPTURE_PREFERENCES=report` (`-idea`, `-integration`, `-see`,
    /// `-bare`, `-filled`, `-sending`, `-sent`, `-failed`, `-refused`) opens the window in that
    /// state with made-up words and a made-up computer, to see it in a picture. Nothing is sent
    /// and nothing of this computer's is read. `-live` opens it the way a click does instead, with
    /// See What's Sent showing what the event loop and the gathering thread find of this computer
    /// and this copy's log (a capture run still sends nothing). `-live-send` opens it so, with
    /// made-up words at Something Isn't Working, and presses Send once the gathering is in: it goes
    /// only where `SOFTPRESENTER_REQUEST_TEST_URL` points (a server on this computer), with
    /// whatever companion the build has, which sends wherever it sends: never in a build whose
    /// companion is pointed at a real server.
    pub fn demo(&mut self, state: &str) {
        if state == "live" || state == "live-send" {
            *self = ReportRequest::default();
            self.open(None);
            self.seeing = state == "live";
            if state == "live-send" {
                self.name = "A live run".to_owned();
                self.what = "Sent by a test copy, once it had gathered this computer\u{2019}s details.".to_owned();
                self.send_once_gathered = true;
            }
            return;
        }
        *self = ReportRequest::default();
        self.target = Some(None);
        self.shown = true;
        self.kind = match state {
            "idea" => Kind::Idea,
            "integration" => Kind::Integration,
            _ => Kind::Problem,
        };
        let attachment = Attachment::made(attachment::demo_details(), attachment::demo_log());
        let gathering = Arc::new(Gathering::default());
        gathering.put(attachment);
        self.gathering = Some(gathering);
        if state.is_empty() || state == "idea" || state == "integration" {
            return;
        }
        self.name = "The video froze".to_owned();
        self.what = "The video froze on the second song and the screens stayed on its last picture.".to_owned();
        self.how = "We had just gone from the welcome slides to the first song.".to_owned();
        match state {
            "see" => self.seeing = true,
            "bare" => self.include = false,
            "sending" => self.phase = Phase::Sending,
            "sent" => self.phase = Phase::Sent,
            "failed" => self.phase = Phase::Failed(Why::Offline),
            "refused" => {
                self.what.clear();
                self.refusal = Some(crate::notices::Cue::new(self.kind.refused()));
            }
            _ => {}
        }
    }
}

impl crate::App {
    /// Called as the event loop is about to wait: when the Report a Problem window has opened,
    /// hands it what the window knows of the computer (kinds, counts and sizes: the anonymous
    /// reports' facts, taken whether or not those reports are on, and counting nothing).
    pub(crate) fn report_request_tick(&mut self) {
        if !self.running.as_ref().is_some_and(|running| running.home_state.report_request.wants_seen()) {
            return;
        }
        // The graphics, from the reporter's state without waiting for its lock: when its thread
        // holds it this moment, the next turn of the loop asks again.
        let Some(gpu) = crate::reports::gpu_facts() else { return };
        let seen = Seen { facts: self.reports_facts(), gpu, uptime_s: crate::applog::since_start().as_secs() };
        // The window looks for the gathering itself while it waits (`window`).
        if let Some(running) = self.running.as_mut() {
            running.home_state.report_request.give_seen(seen);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The window

/// The line under the tick: what goes with the words, with this copy's version and system.
fn note_words(include: bool) -> String {
    if include {
        t(
            "integrations.ask.note.with",
            "They tell us which system you mean. No name, no email. Nobody writes back: fixes and new things show in What\u{2019}s new.",
        )
        .to_owned()
    } else {
        tf(
            "integrations.ask.note.without",
            "Only what you typed is sent, with SoftPresenter {version} and {system}. No name, no email. Nobody writes back: fixes and new things show in What\u{2019}s new.",
            &[("version", crate::updates::VERSION), ("system", system_name())],
        )
    }
}

/// The line for what is happening: nothing, Sending…, or why it couldn't be sent, in amber.
fn say_words(phase: Phase) -> Option<(&'static str, Color32)> {
    match phase {
        Phase::Sending => Some((t("integrations.ask.sending", "Sending\u{2026}"), TEXT_DIM)),
        Phase::Failed(Why::Offline) => Some((
            t(
                "integrations.ask.failed.offline",
                "It couldn\u{2019}t be sent: there is no internet connection. What you typed is kept.",
            ),
            CARE,
        )),
        Phase::Failed(Why::NoAnswer) => Some((
            t(
                "integrations.ask.failed.server",
                "It couldn\u{2019}t be sent: the server didn\u{2019}t answer. What you typed is kept.",
            ),
            CARE,
        )),
        Phase::Failed(Why::NotTaken) => Some((
            t(
                "integrations.ask.failed.refused",
                "It couldn\u{2019}t be sent: the server didn\u{2019}t take it. What you typed is kept.",
            ),
            CARE,
        )),
        Phase::Failed(Why::TooMany) => Some((
            t(
                "integrations.ask.failed.busy",
                "It couldn\u{2019}t be sent: the server didn\u{2019}t take it just now. Try again in a minute. What you typed is kept.",
            ),
            CARE,
        )),
        Phase::Failed(Why::TestCopy) => Some((
            t(
                "integrations.ask.failed.test",
                "It wasn\u{2019}t sent: a test copy sends nothing. What you typed is kept.",
            ),
            CARE,
        )),
        Phase::Form | Phase::Sent => None,
    }
}

/// What a key of the window asks for, done once the drawing is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Issue,
    Cancel,
    Send,
    Done,
}

/// What a key of the window's foot does, for Quick Help.
fn foot_hint(asks: Asked) -> &'static str {
    match asks {
        Asked::Issue => t(
            "quickhelp.request.github",
            "Open GitHub\u{2019}s form for a new issue in your browser, with nothing typed in it.",
        ),
        Asked::Cancel => t("quickhelp.request.cancel", "Close this window without sending."),
        Asked::Send => t("quickhelp.request.send", "Send the request to the SoftPresenter project."),
        Asked::Done => t("quickhelp.sheet.close", "Close this window."),
    }
}

/// A key of the window's foot: its words, whether it is the white one, what it asks for.
struct FootKey {
    words: &'static str,
    main: bool,
    asks: Asked,
}

/// The keys at the left of the foot, and those at the right, left to right.
fn foot_keys(phase: Phase) -> (Vec<FootKey>, Vec<FootKey>) {
    let issue = FootKey {
        words: t("integrations.ask.issue", "Open an Issue on GitHub \u{2197}"),
        main: false,
        asks: Asked::Issue,
    };
    let cancel = FootKey { words: t("integrations.ask.cancel", "Cancel"), main: false, asks: Asked::Cancel };
    match phase {
        Phase::Form => (
            vec![issue],
            vec![cancel, FootKey { words: t("integrations.ask.send", "Send"), main: true, asks: Asked::Send }],
        ),
        Phase::Failed(_) => (
            vec![issue],
            vec![cancel, FootKey { words: t("integrations.ask.again", "Try Again"), main: true, asks: Asked::Send }],
        ),
        Phase::Sending => (Vec::new(), Vec::new()),
        Phase::Sent => {
            (Vec::new(), vec![FootKey { words: t("integrations.ask.done", "Done"), main: true, asks: Asked::Done }])
        }
    }
}

/// How wide a key of the foot is.
fn key_width(ui: &egui::Ui, words: &str) -> f32 {
    crate::studio::widest(ui, &[words], &FontId::proportional(12.5)) + 26.0
}

/// The window, over the window of `ctx` (the one `place` names), while it is shown there.
pub fn window(ctx: &egui::Context, ask: &mut ReportRequest, place: Place) {
    ask.poll();
    if !ask.shown_in(place) {
        return;
    }
    // Testing aid: `demo("live-send")` presses Send once the gathering is in.
    if ask.send_once_gathered && ask.attachment().is_some() {
        ask.send_once_gathered = false;
        let ctx = ctx.clone();
        ask.send(move || ctx.request_repaint());
    }
    let screen = ctx.content_rect();
    let sheet = Rect::from_center_size(screen.center(), SIZE);
    let (left_keys, right_keys) = foot_keys(ask.phase);
    let mut asked = None;
    // Esc puts the window away, keeping what is typed. Enter is a new line in the texts, and
    // never sends.
    let mut hide = ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let mut send_key = None;
    let area = egui::Area::new(egui::Id::unique("report or request"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false);
    area.show(ctx, |ui| {
        ui.set_clip_rect(screen);
        // The window under it takes the pointer, so nothing there is clicked.
        ui.allocate_rect(screen, Sense::click()).no_hint();
        let painter = ui.painter().clone();
        crate::studio::paint_sheet(&painter, screen, sheet);
        let title = t("integrations.ask.title", "Report a Problem or Ask for Something");
        painter.text(pos2(sheet.min.x + SIDE, sheet.min.y + 29.0), Align2::LEFT_CENTER, title, semibold(15.0), TEXT);
        let cross = Rect::from_min_size(pos2(sheet.max.x - 42.0, sheet.min.y + 14.0), vec2(30.0, 30.0));
        let cross_response = ui.interact(cross, ui.scope_id().with("close request"), Sense::click());
        if cross_response.hovered() {
            painter.rect_filled(cross, 7.0, CARD);
        }
        crate::icons::paint(
            &painter,
            crate::icons::Icon::Close,
            Rect::from_center_size(cross.center(), vec2(14.0, 14.0)),
            TEXT_DIM,
        );
        if cross_response.hint(t("integrations.ask.close", "Close (Esc)")).clicked() {
            hide = true;
        }
        let inner = Rect::from_min_max(
            pos2(sheet.min.x + SIDE, sheet.min.y + HEAD),
            pos2(sheet.max.x - SIDE, sheet.max.y - SIDE),
        );
        let body = Rect::from_min_size(inner.min, vec2(inner.width(), BODY));
        if ask.phase == Phase::Sent {
            sent_body(ui, body, ask.kind);
        } else {
            form_body(ui, body, ask);
        }
        // The foot: one key at the left, the others at the right; the row kept while sending.
        let top = inner.max.y - KEY;
        let font = FontId::proportional(12.5);
        let mut x = inner.min.x;
        for (index, key) in left_keys.iter().enumerate() {
            let at = Rect::from_min_size(pos2(x, top), vec2(key_width(ui, key.words), KEY));
            let look = if key.main { Flat::Main } else { Flat::Plain };
            let id = ui.scope_id().with(("request key left", index));
            if flat_button(ui, at, id, key.words, font.clone(), look, true).hint(foot_hint(key.asks)).clicked() {
                asked = Some(key.asks);
            }
            x = at.max.x + 8.0;
        }
        let mut right = inner.max.x;
        for (index, key) in right_keys.iter().enumerate().rev() {
            let at =
                Rect::from_min_size(pos2(right - key_width(ui, key.words), top), vec2(key_width(ui, key.words), KEY));
            let look = if key.main { Flat::Main } else { Flat::Plain };
            let id = ui.scope_id().with(("request key right", index));
            if flat_button(ui, at, id, key.words, font.clone(), look, true).hint(foot_hint(key.asks)).clicked() {
                asked = Some(key.asks);
            }
            if key.asks == Asked::Send {
                send_key = Some(at);
            }
            right = at.min.x - 8.0;
        }
    });
    let wake = {
        let ctx = ctx.clone();
        move || ctx.request_repaint()
    };
    match asked {
        Some(Asked::Issue) => ctx.open_url(egui::OpenUrl::new_tab(ask.kind.issue_url())),
        Some(Asked::Cancel | Asked::Done) => ask.close(),
        Some(Asked::Send) => ask.send(wake),
        None if hide => ask.close(),
        None => {}
    }
    // Send refused: said under it for a moment, the usual way.
    let under = send_key.unwrap_or_else(|| Rect::from_center_size(sheet.center_bottom(), Vec2::ZERO));
    crate::notices::draw_cue(ctx, &mut ask.refusal, || under);
    // The Settings window draws only when asked to, and the threads can't wake it: while the
    // answer is awaited, or what goes with it is gathered, it looks again five times a second.
    let gathering = ask.include && (ask.wants_seen() || ask.gathering.as_ref().is_some_and(|g| g.get().is_none()));
    if ask.waiting.is_some() || gathering {
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

/// How the kinds share a row `width` wide: each pill's width, and how many lines their names
/// take. On one line where every name fits, the row shared evenly unless a name needs more than
/// its share (as the app's other switches share theirs, `studio::shared_widths`); where they
/// don't all fit, in even thirds, each name on as many lines as it needs (two in the languages
/// the app has), never in smaller letters.
fn kinds_layout(ui: &egui::Ui, width: f32) -> (Vec<f32>, usize) {
    let room = width - 2.0 * KINDS_INSET - 2.0 * KINDS_BETWEEN;
    let font = FontId::proportional(12.5);
    let names: Vec<&str> = Kind::ALL.iter().map(|kind| kind.name()).collect();
    let needs: Vec<f32> =
        names.iter().map(|name| crate::studio::widest(ui, &[*name], &font) + 2.0 * KINDS_PAD).collect();
    if needs.iter().sum::<f32>() <= room {
        return (crate::studio::shared_widths(room, &needs), 1);
    }
    let third = room / 3.0;
    let lines = names
        .iter()
        .map(|name| ui.painter().layout((*name).to_owned(), font.clone(), TEXT, third - 2.0 * KINDS_PAD).rows.len())
        .max()
        .unwrap_or(1);
    (vec![third; 3], lines)
}

/// How many lines the kinds' names take in a row `width` wide.
fn kinds_lines(ui: &egui::Ui, width: f32) -> usize {
    kinds_layout(ui, width).1
}

/// The kinds' row's height: one line, or as many as the longest name needs.
fn kinds_height(ui: &egui::Ui, width: f32) -> f32 {
    let lines = kinds_lines(ui, width);
    let row = ui.fonts_mut(|fonts| fonts.row_height(&FontId::proportional(12.5)));
    KINDS_ROW + (lines.saturating_sub(1)) as f32 * row
}

/// The three kinds across the top, sharing it as [`kinds_layout`] says, the chosen one lit; a
/// name on two lines is centred. Returns the kind chosen.
fn kinds_row(ui: &egui::Ui, track: Rect, chosen: Kind, open: bool) -> Option<Kind> {
    let one_line = track.height() <= KINDS_ROW + 0.5;
    let round = if one_line { track.height() / 2.0 } else { 10.0 };
    ui.painter().rect_filled(track, round, CARD);
    let (widths, _) = kinds_layout(ui, track.width());
    let mut clicked = None;
    let mut left = track.min.x + KINDS_INSET;
    for (index, kind) in Kind::ALL.into_iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(left, track.min.y + KINDS_INSET),
            vec2(widths[index], track.height() - 2.0 * KINDS_INSET),
        );
        left = cell.max.x + KINDS_BETWEEN;
        let sense = if open { Sense::click() } else { Sense::hover() };
        let response = ui.interact(cell, ui.scope_id().with(("report kind", index)), sense).hint(kind.hint());
        let on = kind == chosen;
        if on {
            let corner = if one_line { cell.height() / 2.0 } else { 8.0 };
            ui.painter().rect_filled(cell, corner, SELECTED);
            ui.painter().rect_stroke(cell, corner, Stroke::new(1.0, ON_EDGE), StrokeKind::Inside);
        }
        let ink = if on || (open && response.hovered()) { TEXT } else { TEXT_DIM };
        let ink = if open { ink } else { ink.gamma_multiply(0.5) };
        let mut job =
            LayoutJob::simple(kind.name().to_owned(), FontId::proportional(12.5), ink, cell.width() - 2.0 * KINDS_PAD);
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        let top = cell.center().y - galley.size().y / 2.0;
        ui.painter().galley(pos2(cell.center().x, top), galley, ink);
        if open && response.clicked() {
            clicked = Some(kind);
        }
    }
    clicked
}

/// A field's label, with "Optional" after it in the fainter grey where it is.
fn label(ui: &egui::Ui, words: &str, optional: bool, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    let format = |ink| TextFormat { font_id: FontId::proportional(12.5), color: ink, ..TextFormat::default() };
    job.append(words, 0.0, format(TEXT_DIM));
    if optional {
        job.append(t("integrations.ask.optional", "Optional"), 6.0, format(TEXT_FAINT));
    }
    job.wrap.max_width = width;
    ui.painter().layout_job(job)
}

/// How the form's parts stand in the body: the kinds, each label's top, the first field, the two
/// text boxes, the tick's row, the note and the line for what is happening. See What's Sent
/// takes the place from the first label to the second box's foot (`fields`).
struct FormPlan {
    kinds: Rect,
    labels: [(f32, std::sync::Arc<egui::Galley>); 3],
    name: Rect,
    what: Rect,
    how: Rect,
    fields: Rect,
    tick: Rect,
    note: (f32, std::sync::Arc<egui::Galley>),
    say: Rect,
}

/// Lays the form out in `body` for `kind`: the kinds' row as tall as its names need, the labels,
/// the first field, the tick's row and the note as tall as they need, the line for what is
/// happening two lines tall at the foot, and the two text boxes sharing what is left (the
/// first a little more). The note's room is the longer of its two wordings, so ticking moves
/// nothing.
fn plan_form(ui: &egui::Ui, body: Rect, kind: Kind, include: bool) -> FormPlan {
    let width = body.width();
    let [first, second, third, _] = kind.questions();
    let labels = [label(ui, first, false, width), label(ui, second, false, width), label(ui, third, true, width)];
    let note = ui.painter().layout(note_words(include), FontId::proportional(12.0), TEXT_FAINT, width);
    let note_room = [true, false]
        .map(|with| ui.painter().layout(note_words(with), FontId::proportional(12.0), TEXT_FAINT, width).size().y)
        .into_iter()
        .fold(0.0, f32::max);
    let say_height = 2.0 * ui.fonts_mut(|fonts| fonts.row_height(&FontId::proportional(13.0))) + 4.0;
    let kinds_height = kinds_height(ui, width);
    let tick_height = (tick_words(ui, width).size().y + 6.0).max(TICK_ROW);
    let fixed: f32 = kinds_height
        + KINDS_GAP
        + labels.iter().map(|label| label.size().y + UNDER_LABEL).sum::<f32>()
        + FIELD
        + 5.0 * GAP
        + tick_height
        + note_room
        + say_height;
    let boxes = (body.height() - fixed).max(60.0);
    let what_height = (boxes * 0.58).round();
    let how_height = boxes - what_height;
    let kinds = Rect::from_min_size(body.min, vec2(width, kinds_height));
    let mut y = kinds.max.y + KINDS_GAP;
    let fields_top = y;
    let place_label = |y: &mut f32, galley: &std::sync::Arc<egui::Galley>| {
        let top = *y;
        *y += galley.size().y + UNDER_LABEL;
        top
    };
    let name_label = place_label(&mut y, &labels[0]);
    let name = Rect::from_min_size(pos2(body.min.x, y), vec2(width, FIELD));
    y = name.max.y + GAP;
    let what_label = place_label(&mut y, &labels[1]);
    let what = Rect::from_min_size(pos2(body.min.x, y), vec2(width, what_height));
    y = what.max.y + GAP;
    let how_label = place_label(&mut y, &labels[2]);
    let how = Rect::from_min_size(pos2(body.min.x, y), vec2(width, how_height));
    let fields = Rect::from_min_max(pos2(body.min.x, fields_top), pos2(body.max.x, how.max.y));
    y = how.max.y + GAP;
    let tick = Rect::from_min_size(pos2(body.min.x, y), vec2(width, tick_height));
    y = tick.max.y + GAP;
    let note_top = y;
    y += note_room + GAP;
    let say = Rect::from_min_size(pos2(body.min.x, y), vec2(width, say_height));
    let [first, second, third] = labels;
    FormPlan {
        kinds,
        labels: [(name_label, first), (what_label, second), (how_label, third)],
        name,
        what,
        how,
        fields,
        tick,
        note: (note_top, note),
        say,
    }
}

/// The kinds, the fields (or See What's Sent in their place), the tick, the line saying what
/// goes, and the line for what is happening. While it is sending all of it is greyed and takes
/// nothing.
fn form_body(ui: &mut egui::Ui, body: Rect, ask: &mut ReportRequest) {
    let plan = plan_form(ui, body, ask.kind, ask.include);
    let open = ask.phase != Phase::Sending;
    if let Some(kind) = kinds_row(ui, plan.kinds, ask.kind, open) {
        ask.choose(kind);
    }
    if ask.seeing && ask.include {
        see_whats_sent(ui, plan.fields, ask);
    } else {
        let [_, _, _, hint] = ask.kind.questions();
        for (top, galley) in &plan.labels {
            ui.painter().galley(pos2(body.min.x, *top), galley.clone(), TEXT_DIM);
        }
        let focus = std::mem::take(&mut ask.focus);
        line_field(ui, plan.name, &mut ask.name, open, focus);
        text_box(ui, plan.what, &mut ask.what, hint, "request what", open);
        text_box(ui, plan.how, &mut ask.how, "", "request how", open);
    }
    tick_row(ui, plan.tick, ask, open);
    let (note_top, note) = plan.note;
    ui.painter().galley(pos2(body.min.x, note_top), note, TEXT_FAINT);
    if let Some((words, ink)) = say_words(ask.phase) {
        let line = ui.painter().layout(words.to_owned(), FontId::proportional(13.0), ink, plan.say.width());
        ui.painter().with_clip_rect(plan.say).galley(plan.say.min, line, ink);
    }
}

/// How wide See What's Sent is: the longer of its two wordings, so it keeps one width.
fn see_key_width(ui: &egui::Ui) -> f32 {
    let wordings =
        [t("integrations.ask.see", "See What\u{2019}s Sent"), t("integrations.ask.back", "Back to the Form")];
    crate::studio::flat_button_width(ui, &wordings, &FontId::proportional(12.5), 12.0)
}

/// The tick's words, laid out in the room the row leaves them (on two lines where a language's
/// words need it).
fn tick_words(ui: &egui::Ui, width: f32) -> std::sync::Arc<egui::Galley> {
    let room = width - see_key_width(ui) - 10.0 - TICK_BOX - TICK_GAP;
    ui.painter().layout(
        t("integrations.ask.include", "Include this computer\u{2019}s details and its recent log").to_owned(),
        FontId::proportional(13.0),
        TEXT,
        room,
    )
}

/// The tick, "Include this computer's details and its recent log" (its words take the tick too),
/// and at the right See What's Sent (Back to the Form while it is shown), greyed while the tick
/// is off, keeping one width.
fn tick_row(ui: &mut egui::Ui, row: Rect, ask: &mut ReportRequest, open: bool) {
    let font = FontId::proportional(12.5);
    let key_wide = see_key_width(ui);
    let key =
        Rect::from_min_size(pos2(row.max.x - key_wide, row.center().y - TICK_ROW / 2.0), vec2(key_wide, TICK_ROW));
    let words = if ask.seeing {
        t("integrations.ask.back", "Back to the Form")
    } else {
        t("integrations.ask.see", "See What\u{2019}s Sent")
    };
    let greyed = (!ask.include)
        .then(|| t("quickhelp.request.see.greyed", "Nothing goes with what you typed while the tick is off."));
    let see = t(
        "quickhelp.request.see",
        "Show everything that goes with what you typed, in the fields\u{2019} place, or go back to them.",
    );
    if flat_button(ui, key, ui.scope_id().with("report see"), words, font, Flat::Plain, open && ask.include)
        .hint_or_greyed(see, greyed)
        .clicked()
    {
        ask.toggle_seeing();
    }
    let galley = tick_words(ui, row.width());
    let tick = Rect::from_min_size(pos2(row.min.x, row.center().y - TICK_BOX / 2.0), Vec2::splat(TICK_BOX));
    let words_at = pos2(tick.max.x + TICK_GAP, row.center().y - galley.size().y / 2.0);
    let reach = Rect::from_min_max(row.min, pos2(words_at.x + galley.size().x, row.max.y));
    let sense = if open { Sense::click() } else { Sense::hover() };
    let include_hint = t(
        "quickhelp.request.include",
        "Send this computer\u{2019}s details and its recent log with what you typed. Untick it to send only what you typed.",
    );
    let response = ui.interact(reach, ui.scope_id().with("report include"), sense).hint(include_hint);
    let mut include = ask.include;
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(tick));
    let ticked = place.add_enabled(open, egui::Checkbox::without_text(&mut include)).hint(include_hint).changed();
    if ticked || (open && response.clicked()) {
        ask.set_include(if include == ask.include { !include } else { include });
    }
    let ink = if open { TEXT } else { TEXT.gamma_multiply(0.5) };
    ui.painter().galley(words_at, galley, ink);
}

/// See What's Sent, in the fields' place: a line saying what it is, then the whole of it in the
/// fixed-width face, to scroll; "Gathering…" until it is ready.
fn see_whats_sent(ui: &mut egui::Ui, place: Rect, ask: &ReportRequest) {
    // With a companion, its words come first and are its own: the anonymous reports' cleaning is
    // said of the details and the log after them only.
    let about = if ask.companion_words().is_some() {
        t(
            "integrations.ask.see.about.also",
            "This is all that goes with what you typed. The first part says what else goes; this computer\u{2019}s details and its recent log after it are cleaned as the anonymous reports are: no song words, no Bible text, no file names.",
        )
    } else {
        t(
            "integrations.ask.see.about",
            "This is all that goes with what you typed. It is cleaned as the anonymous reports are: no song words, no Bible text, no file names.",
        )
    };
    let about = ui.painter().layout(about.to_owned(), FontId::proportional(12.0), TEXT_FAINT, place.width());
    let about_height = about.size().y;
    ui.painter().galley(place.min, about, TEXT_FAINT);
    let well = Rect::from_min_max(pos2(place.min.x, place.min.y + about_height + GAP), place.max);
    ui.painter().rect_filled(well, 9.0, PANEL);
    let inside = well.shrink2(vec2(12.0, 10.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    child.set_clip_rect(inside.intersect(ui.clip_rect()));
    let text = ask.sent_text().unwrap_or_else(|| {
        t("integrations.ask.see.gathering", "Gathering this computer\u{2019}s details\u{2026}").to_owned()
    });
    egui::ScrollArea::vertical()
        .id_salt("report sent text")
        .auto_shrink([false, false])
        .max_height(inside.height())
        .show(&mut child, |ui| {
            ui.add(
                egui::Label::new(egui::RichText::new(text).font(crate::studio::fixed(11.5)).color(TEXT_DIM))
                    .wrap()
                    .selectable(true),
            )
            .hint(t(
                "quickhelp.request.sent",
                "Everything that goes with what you typed. It can be selected and copied.",
            ));
        });
}

/// The ring a field shows while it has the keyboard.
fn ring(ui: &egui::Ui, rect: Rect) {
    ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.5, TEXT_FAINT), StrokeKind::Inside);
}

/// The first field: one line in the panel's dark.
fn line_field(ui: &mut egui::Ui, rect: Rect, text: &mut String, open: bool, focus: bool) {
    ui.painter().rect_filled(rect, RADIUS, PANEL);
    let font = FontId::proportional(13.5);
    let inside =
        Rect::from_center_size(rect.center(), vec2(rect.width() - 20.0, ui.fonts_mut(|f| f.row_height(&font))));
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    if !open {
        place.set_opacity(0.5);
    }
    let edit = egui::TextEdit::singleline(text)
        .id_salt("request name")
        .frame(egui::Frame::NONE)
        .font(font)
        .text_color(TEXT)
        .margin(egui::Margin::ZERO)
        .desired_width(inside.width())
        .char_limit(NAME_MOST)
        .interactive(open);
    let field = place.put(inside, edit).hint(t("quickhelp.request.first", "A few words saying what it is."));
    if focus && open {
        field.request_focus();
    }
    if field.has_focus() {
        ring(ui, rect);
    }
}

/// A box for several lines, filling `rect`: Enter starts a new line, and what doesn't fit
/// scrolls inside it.
fn text_box(ui: &mut egui::Ui, rect: Rect, text: &mut String, hint: &str, salt: &str, open: bool) {
    ui.painter().rect_filled(rect, RADIUS, PANEL);
    let inside = rect.shrink2(vec2(10.0, 7.0));
    let mut place = ui.new_child(egui::UiBuilder::new().max_rect(inside));
    place.set_clip_rect(inside.intersect(ui.clip_rect()));
    if !open {
        place.set_opacity(0.5);
    }
    let mut focused = false;
    egui::ScrollArea::vertical()
        .id_salt((salt, "scroll"))
        .auto_shrink([false, false])
        .max_height(inside.height())
        .show(&mut place, |ui| {
            let mut edit = egui::TextEdit::multiline(text)
                .id_salt(salt)
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(13.5))
                .text_color(TEXT)
                .margin(egui::Margin::ZERO)
                .desired_width(inside.width())
                .min_size(inside.size())
                .char_limit(TEXT_MOST)
                .interactive(open);
            if !hint.is_empty() {
                edit = edit.hint_text(egui::RichText::new(hint).color(TEXT_FAINT));
            }
            let what = if salt == "request what" {
                t("quickhelp.request.more", "Say more: what happens, or what it should do.")
            } else {
                t(
                    "quickhelp.request.last",
                    "Anything else that would help: what you were doing just before, or how your church would use it.",
                )
            };
            focused = ui.add(edit).hint(what).has_focus();
        });
    if focused {
        ring(ui, rect);
    }
}

/// Once it is sent: a round tick, "Sent. Thank you.", what happens to it, and a box saying
/// what happens next, for a problem or for an idea or an app.
fn sent_body(ui: &mut egui::Ui, body: Rect, kind: Kind) {
    let mut inside =
        ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
    inside.set_clip_rect(body);
    inside.spacing_mut().item_spacing.y = 6.0;
    inside.add_space(8.0);
    crate::ndi_download::window::done_tick(&mut inside);
    inside.add_space(6.0);
    inside.add(
        egui::Label::new(
            egui::RichText::new(t("integrations.ask.sent", "Sent. Thank you.")).font(semibold(16.0)).color(TEXT),
        )
        .wrap(),
    );
    let (about, next) = match kind {
        Kind::Problem => (
            t(
                "integrations.ask.sent.fixed",
                "We read every one. When it\u{2019}s fixed, What\u{2019}s new will say so.",
            ),
            t("integrations.ask.next.problem", "Problems that stop a service come first."),
        ),
        Kind::Idea | Kind::Integration => (
            t("integrations.ask.sent.built", "We read every one. If it\u{2019}s built, What\u{2019}s new will say so."),
            t(
                "integrations.ask.next.about",
                "Requests are weighed together: the more churches ask for one, the sooner it comes.",
            ),
        ),
    };
    inside.add(egui::Label::new(egui::RichText::new(about).size(13.0).color(TEXT_DIM)).wrap());
    inside.add_space(8.0);
    let room = inside.available_width() - 24.0;
    let name =
        inside.painter().layout(t("integrations.ask.next", "What happens next").to_owned(), semibold(13.5), TEXT, room);
    let how = inside.painter().layout(next.to_owned(), FontId::proportional(12.5), TEXT_DIM, room);
    let (place, _) = inside
        .allocate_exact_size(vec2(inside.available_width(), name.size().y + 2.0 + how.size().y + 20.0), Sense::hover());
    inside.painter().rect_filled(place, 9.0, PANEL);
    let name_height = name.size().y;
    inside.painter().galley(pos2(place.min.x + 12.0, place.min.y + 10.0), name, TEXT);
    inside.painter().galley(pos2(place.min.x + 12.0, place.min.y + 10.0 + name_height + 2.0), how, TEXT_DIM);
}

#[cfg(test)]
mod tests;
