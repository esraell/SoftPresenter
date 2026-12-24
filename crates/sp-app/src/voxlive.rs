//! VoxLive: live translation of the sermon, shown as captions. SoftPresenter talks to a church's
//! VoxLive account through its church API (`https://voxlive.app/api/v1`), with an API key the
//! church makes in VoxLive and pastes into Settings › Integrations.
//!
//! - The key is kept in the system's store for secrets (`secrets`: the Keychain on a Mac,
//!   Credential Manager on Windows, the keyring on Linux), and is never written to a settings
//!   file, the log, a reply on the command line, a song pack, or anywhere else. A test copy of
//!   the app (one started with `SOFTPRESENTER_DATA`) keeps its own key in its own folder
//!   instead, so it never reads, changes or asks for the owner's.
//! - The key is sent only to VoxLive's address (or, for tests, to a stand-in on this computer),
//!   with redirects off, so it never follows one elsewhere.
//! - Every request runs on a thread of its own, never on the thread that draws.
//! - A key kept that couldn't be read (the operator said no when macOS asked whether the app
//!   may have it, a keyring stayed locked) is said once, apart from no key at all, and read
//!   again only when the operator asks (a click on VoxLive's card, or its Try Again): never by
//!   itself, as each read may have the computer ask again, over whatever is on the screens.
//! - The screens are asked for every 30 seconds while connected. A key VoxLive refuses stops
//!   the asking until another is given (VoxLive locks out an address that keeps trying a bad
//!   key, which would stop the church's other devices too); "wait" answers are waited out.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::i18n::{t, tf};
use crate::notices::{Heard, Notices, Outage};
use crate::secrets::Access;

/// VoxLive's church API.
pub const LIVE_API: &str = "https://voxlive.app/api/v1";

/// How often the screens are asked for while connected.
const POLL_EVERY: Duration = Duration::from_secs(30);

/// The most a reply may be, in bytes.
const LARGEST_REPLY: u64 = 2 * 1024 * 1024;

/// The API's address. Testing aid: `SOFTPRESENTER_VOXLIVE_API` points at a stand-in for it on
/// this computer (plain http to 127.0.0.1 or localhost only, so a key can't be sent elsewhere).
pub fn api_base() -> String {
    if let Some(base) = crate::testing_aids::var("SOFTPRESENTER_VOXLIVE_API") {
        let base = base.trim().trim_end_matches('/');
        let on_this_computer = ["http://127.0.0.1:", "http://localhost:", "http://127.0.0.1/", "http://localhost/"]
            .iter()
            .any(|start| base.starts_with(start) || format!("{base}/").starts_with(start));
        if on_this_computer {
            return base.to_owned();
        }
    }
    LIVE_API.to_owned()
}

/// One of the church's VoxLive screens: a caption display, in one language.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Screen {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub language: String,
    /// `captions` (the sermon as it is spoken or translated) or `reference` (a Bible passage).
    #[serde(default)]
    pub mode: String,
    /// The live display: it joins the captions and can start a paid translation, so it is
    /// opened only on a real screen.
    #[serde(default)]
    pub url: String,
    /// The test pattern: sample text in the screen's look, free, for previews.
    #[serde(default)]
    pub demo_url: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub style: serde_json::Value,
}

impl Screen {
    /// Captions or Scripture, in words; another mode as VoxLive names it.
    pub fn kind(&self) -> &str {
        match self.mode.as_str() {
            "reference" => "Scripture",
            "captions" | "" => "captions",
            other => other,
        }
    }

    /// What it is called.
    pub fn name(&self) -> &str {
        if self.name.trim().is_empty() { "VoxLive screen" } else { self.name.trim() }
    }

    /// What it is called, with its language.
    pub fn label(&self) -> String {
        let name = self.name();
        if self.language.is_empty() { name.to_owned() } else { format!("{name} · {}", self.language.to_uppercase()) }
    }

    /// Cleans what VoxLive sent: no control characters in the names, and only addresses at
    /// VoxLive's own display (or the test stand-in's) kept.
    fn cleaned(mut self, base: &str) -> Screen {
        for text in [&mut self.id, &mut self.name, &mut self.language, &mut self.mode, &mut self.version] {
            text.retain(|c| !c.is_control());
        }
        let display = display_prefix(base);
        for address in [&mut self.url, &mut self.demo_url] {
            if !address.starts_with(&display) || address.chars().any(char::is_control) {
                address.clear();
            }
        }
        self
    }
}

/// Where VoxLive's caption displays are: `https://voxlive.app/listen/`, or the test stand-in's.
pub(crate) fn display_prefix(base: &str) -> String {
    match base.strip_suffix("/api/v1") {
        Some(site) if site.starts_with("http://") => format!("{site}/listen/"),
        _ => "https://voxlive.app/listen/".to_owned(),
    }
}

/// What the Integrations pane shows (a copy of the connection's state, made each frame it
/// changes) and asks for. The key typed is never kept here past Connect.
#[derive(Default)]
pub struct View {
    /// VoxLive's page is open (otherwise the list of services).
    pub open: bool,
    pub typed: String,
    pub status: Status,
    pub key_hint: Option<String>,
    pub screens: Vec<Screen>,
    /// Why the key given wasn't taken.
    pub problem: Option<String>,
    pub request: Option<crate::integrations::Request>,
    /// Every look setting, as VoxLive describes it.
    pub schema: Vec<(String, serde_json::Value)>,
    /// A screen's look being changed, if one is open.
    pub look: Option<LookEdit>,
}

impl View {
    /// True while VoxLive is connected and has screens to show (the VoxLive item has slides):
    /// each audience screen's switch for VoxLive's captions is offered then. A moment out of
    /// reach keeps the screens last found, so the switch doesn't come and go with the Wi-Fi.
    pub fn captions_offered(&self) -> bool {
        self.screens.iter().any(|screen| !screen.url.is_empty())
    }
}

/// A VoxLive screen's look, open to change: what VoxLive has, what is being made of it, and a
/// preview of it drawn by VoxLive's own display page in its preview mode (no connection, free).
pub struct LookEdit {
    pub screen: String,
    pub label: String,
    pub language: String,
    /// The look as VoxLive has it (when opened, or last saved).
    pub base: serde_json::Map<String, serde_json::Value>,
    /// The look as it is being changed.
    pub style: serde_json::Map<String, serde_json::Value>,
    /// VoxLive's version of the screen the changes were made from.
    pub version: String,
    /// The preview's newest picture, and whether it is still to be shown.
    pub preview: Option<sp_video::Frame>,
    pub preview_problem: Option<String>,
    pub fresh: bool,
    pub texture: Option<egui::TextureHandle>,
    pub saving: bool,
    /// How the last save went, in words.
    pub outcome: Option<String>,
    /// The screen as VoxLive has it now, when it changed there since the look was opened.
    pub changed_there: Option<Screen>,
}

impl LookEdit {
    /// Opens a screen's look.
    pub fn of(screen: &Screen) -> LookEdit {
        let style = screen.style.as_object().cloned().unwrap_or_default();
        LookEdit {
            screen: screen.id.clone(),
            label: screen.label(),
            language: screen.language.clone(),
            base: style.clone(),
            style,
            version: screen.version.clone(),
            preview: None,
            preview_problem: None,
            fresh: false,
            texture: None,
            saving: false,
            outcome: None,
            changed_there: None,
        }
    }

    /// The settings changed from what VoxLive has.
    pub fn changes(&self) -> serde_json::Map<String, serde_json::Value> {
        self.style
            .iter()
            .filter(|(key, value)| self.base.get(*key) != Some(value))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Takes the screen as VoxLive stored it (after a save, or to start again from its look).
    pub fn take(&mut self, screen: &Screen) {
        self.base = screen.style.as_object().cloned().unwrap_or_default();
        self.style = self.base.clone();
        self.version = screen.version.clone();
        self.changed_there = None;
    }
}

/// The address of a screen's preview: its display page in the preview mode for an app, which
/// connects to nothing (so it costs nothing) and draws whatever look it is given.
pub fn preview_address(url: &str) -> String {
    format!("{url}{}preview=1&host=app", if url.contains('?') { '&' } else { '?' })
}

/// The script that paints a look in the preview page: its own `vxApplyStyle`, given the whole
/// look and the screen's language (as JSON, so nothing in them can break out of the script).
pub fn apply_script(style: &serde_json::Map<String, serde_json::Value>, language: &str) -> String {
    let look = serde_json::json!({ "style": style, "lang": language });
    format!("(function(){{try{{window.vxApplyStyle({look});return 'painted'}}catch(e){{return 'not yet'}}}})()")
}

/// How a playlist names the VoxLive item.
pub const ITEM_KEY: &str = "voxlive";

/// The VoxLive item's id: always the same, so a playlist, a thumbnail or a slide on screen
/// keeps finding it as its screens change.
pub const ITEM_ID: sp_model::Uuid = sp_model::Uuid::from_u128(0x5f1d_0c0e_7a1b_4c55_9e3d_7f0a_b0c1_d2e3);

/// VoxLive's colour, for the item's groups.
pub const COLOUR: sp_model::Rgba = sp_model::Rgba { r: 44, g: 93, b: 124, a: 255 };

/// The VoxLive item: the church's VoxLive screens, a group of one slide each, named after the
/// screen. Each slide is a web page box filling the slide with the screen's live display, which
/// the screens open when the slide is shown (thumbnails show its free test pattern instead).
pub fn item(screens: &[Screen]) -> sp_model::Presentation {
    let groups = screens
        .iter()
        .filter(|screen| !screen.url.is_empty())
        .map(|screen| {
            let mut web = sp_model::Object::web(screen.url.clone());
            web.id = stable_id("object", &screen.id);
            web.name = screen.label();
            let mut slide = sp_model::Slide::new(vec![web]);
            slide.id = stable_id("slide", &screen.id);
            sp_model::Group {
                id: stable_id("group", &screen.id),
                name: screen.label(),
                color: COLOUR,
                slides: vec![slide],
            }
        })
        .collect();
    sp_model::Presentation {
        id: ITEM_ID,
        title: "VoxLive".to_owned(),
        groups,
        copyright: sp_model::Copyright::default(),
        theme: None,
        arrangements: Vec::new(),
        arrangement: None,
        loops: false,
        transition: None,
        catalog: None,
    }
}

/// What put a VoxLive screen's captions on screen, for the log (`[voxlive] on screen: …, by …`):
/// a pointer's click on its card in the VoxLive tab (never Return or Space on a card or button
/// that has the keyboard), its card's number, or `sp voxlive show`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutOnBy {
    Click,
    Number,
    Sp,
}

impl PutOnBy {
    /// How the log says it.
    pub fn words(self) -> &'static str {
        match self {
            PutOnBy::Click => "a click",
            PutOnBy::Number => "its number",
            PutOnBy::Sp => "sp",
        }
    }
}

/// The VoxLive screen one of the item's slides shows, by the slide's group (its id is made from
/// the screen's), among `screens`.
pub fn screen_of<'a>(screens: &'a [Screen], group: &sp_model::Group) -> Option<&'a Screen> {
    screens.iter().find(|screen| stable_id("group", &screen.id) == group.id)
}

/// A key's first characters, to show which key it is.
fn hint_of(key: &str) -> String {
    format!("{}…", key.chars().take(12).collect::<String>())
}

/// True when `shown` is the hint of `key` (both none, or `hint_of` the key).
fn hint_is(key: Option<&str>, shown: Option<&str>) -> bool {
    match (key, shown) {
        (None, None) => true,
        (Some(key), Some(shown)) => shown.strip_suffix('…').is_some_and(|start| start.chars().eq(key.chars().take(12))),
        _ => false,
    }
}

/// An id made from a screen's id, the same each time, so the item's slides keep their ids.
fn stable_id(part: &str, screen: &str) -> sp_model::Uuid {
    // FNV-1a, 128 bits: not for secrecy, only to be the same every time.
    let mut hash: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for byte in part.bytes().chain([0]).chain(screen.bytes()) {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
    sp_model::Uuid::from_u128(hash)
}

/// How the connection stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// No key given.
    #[default]
    NoKey,
    /// A key may be kept on this computer, but it couldn't be read: the operator said no when
    /// the computer asked whether SoftPresenter may have it, or a keyring stayed locked (why is
    /// in the log). Nothing is asked of VoxLive, and the key is read again only when the
    /// operator asks ([`Client::read_key_again`]).
    Unread,
    /// A key given, its first answer awaited.
    Checking,
    Connected,
    /// VoxLive refused the key; the words say why. Nothing more is asked until another key.
    Refused(String),
    /// VoxLive couldn't be reached, or answered with a problem; it is tried again.
    Trouble(String),
}

impl Status {
    /// In a few words, for the window and the command line.
    pub fn words(&self) -> String {
        match self {
            Status::NoKey => "Not connected".to_owned(),
            Status::Unread => "Not connected; the key kept on this computer couldn't be read".to_owned(),
            Status::Checking => "Connecting…".to_owned(),
            Status::Connected => "Connected".to_owned(),
            Status::Refused(why) | Status::Trouble(why) => why.clone(),
        }
    }
}

/// What went wrong with a request.
enum Problem {
    /// The key: missing, unknown, revoked, expired, or without the permission.
    Refused(String),
    /// Asked to wait (too many requests, or VoxLive busy) for this long.
    Wait(Duration, String),
    /// VoxLive couldn't be reached: the network is down, or it is. The words say why (a lookup
    /// that failed, a timeout), for the log.
    Unreachable(String),
    Other(String),
}

/// What a finished request found.
enum Answer {
    /// The screens, for the connection numbered so (an answer for an earlier key is let go).
    Screens(u64, Result<Vec<Screen>, Problem>),
    /// The style schema: every look setting, as VoxLive describes it.
    Schema(u64, Result<Vec<(String, serde_json::Value)>, Problem>),
    /// A look saved (the screen as VoxLive stored it), or why not.
    Saved(String, Result<Screen, Saving>),
    /// The key kept in the system's store, read at start-up or when asked again (for the
    /// connection numbered so).
    KeyRead(u64, store::Kept),
}

/// Why a look wasn't saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Saving {
    /// The screen changed in VoxLive since its look was opened: nothing was written; this is
    /// the screen as it is now.
    Changed(Box<Screen>),
    /// VoxLive couldn't be reached: nothing was written, and it can be tried again once VoxLive
    /// answers (why it couldn't is in the log).
    Unreachable,
    Failed(String),
}

impl Saving {
    /// Why, in words, for the look's page.
    pub fn words(&self) -> String {
        match self {
            Saving::Changed(_) => {
                t("integrations.voxlive.changed_there", "The screen changed in VoxLive since it was opened.").to_owned()
            }
            Saving::Unreachable => crate::notices::unreachable_try_again("VoxLive"),
            Saving::Failed(why) => why.clone(),
        }
    }
}

/// How the last save went, in words for `sp voxlive`.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// The screen whose look it was.
    pub screen: String,
    pub words: String,
    /// VoxLive couldn't be reached: so no longer once it answers.
    out_of_reach: bool,
}

/// The order look settings are offered in; any VoxLive adds later come after, by name.
const SETTING_ORDER: [&str; 22] = [
    "mode",
    "bg",
    "transparent",
    "text",
    "font",
    "size",
    "weight",
    "align",
    "valign",
    "padding",
    "maxLines",
    "lineHeight",
    "maxWidth",
    "letterSpacing",
    "uppercase",
    "shadow",
    "edgeSize",
    "boxOpacity",
    "fade",
    "refPosition",
    "fitHeight",
    "passage",
];

/// Reads the key kept on this computer: `store::load`, or a test's stand-in.
type Reader = std::sync::Arc<dyn Fn(Access) -> store::Kept + Send + Sync>;
type Wake = std::sync::Arc<dyn Fn() + Send + Sync>;

/// The connection to VoxLive: the key, the screens last found, and requests under way.
pub struct Client {
    key: Option<String>,
    pub status: Status,
    pub screens: Vec<Screen>,
    /// When the screens were last found.
    pub found_at: Option<Instant>,
    /// When the last request for the screens failed (it counts while the status is trouble),
    /// and what the notices have said of it (`tell`): of VoxLive out of reach, and of a key
    /// refused while it stays refused.
    failed_at: Option<Instant>,
    outage: Outage,
    refusal_told: bool,
    /// When to ask again.
    next: Option<Instant>,
    busy: bool,
    /// Every look setting, as VoxLive describes it (asked for once, when first connected).
    pub schema: Vec<(String, serde_json::Value)>,
    /// A request for the look settings under way, and when to ask (again) once connected.
    schema_asking: bool,
    schema_next: Option<Instant>,
    /// Counts connections (each key given or forgotten), so an answer that comes back after
    /// its key was replaced or forgotten is let go.
    generation: u64,
    /// The kept key is still being read from the system's store.
    key_reading: bool,
    #[cfg(target_os = "macos")]
    key_save: Option<Receiver<Result<String, String>>>,
    pub(crate) connection_problem: Option<String>,
    #[cfg(target_os = "macos")]
    pub(crate) key_save_failed: bool,
    pub(crate) keychain: crate::notices::keychain::ReadDenial,
    /// What reads it.
    read: Reader,
    wake: Wake,
    /// What the notices were told when it couldn't be read, while that stands.
    unread_told: Option<String>,
    /// A look being saved, by its screen.
    pub saving: Option<String>,
    /// The last look saved or refused: its screen, and how it went.
    pub saved: Option<(String, Result<Screen, Saving>)>,
    /// How the last save went, for `sp voxlive`: until the key is given or forgotten, or that
    /// screen's look is closed, or (for a save VoxLive couldn't be reached for) VoxLive answers.
    pub said: Option<Said>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl Client {
    /// The connection as it was left: with the key kept, if there is one, being checked.
    pub fn new(wake: Wake) -> Client {
        Client::reading_with(std::sync::Arc::new(store::load), wake)
    }

    /// The connection as it was left, its key read with `read`.
    fn reading_with(read: Reader, wake: Wake) -> Client {
        let mut client = Client::blank(read, wake);
        client.start_reading(Access::Silent);
        client
    }

    /// One with this key and nothing asked with it, for a test.
    #[cfg(test)]
    pub(crate) fn for_test(key: Option<&str>) -> Client {
        let mut client = Client::blank(std::sync::Arc::new(|_| store::Kept::Nothing), std::sync::Arc::new(|| ()));
        client.key = key.map(str::to_owned);
        client
    }

    /// The connection with no key, and none being read; `read` reads the one kept, when asked.
    fn blank(read: Reader, wake: Wake) -> Client {
        let (tx, rx) = channel();
        Client {
            key: None,
            status: Status::NoKey,
            key_reading: false,
            #[cfg(target_os = "macos")]
            key_save: None,
            connection_problem: None,
            #[cfg(target_os = "macos")]
            key_save_failed: false,
            keychain: Default::default(),
            read,
            wake,
            unread_told: None,
            screens: Vec::new(),
            found_at: None,
            failed_at: None,
            outage: Outage::asked_every(POLL_EVERY),
            refusal_told: false,
            next: None,
            busy: false,
            schema: Vec::new(),
            schema_asking: false,
            schema_next: Some(Instant::now()),
            generation: 0,
            saving: None,
            saved: None,
            said: None,
            tx,
            rx,
        }
    }

    /// The worker queues its reply before waking the app to take it in.
    fn reply(&self) -> impl FnOnce(Answer) + Send + use<> {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        move |answer| {
            if tx.send(answer).is_ok() {
                wake();
            }
        }
    }

    /// Reads the key on a thread of its own. macOS can ask after an operator request;
    /// on Linux the keyring may ask to be unlocked. An answer that comes after a key was given or forgotten is let go.
    fn start_reading(&mut self, access: Access) {
        let (reply, read, generation) = (self.reply(), self.read.clone(), self.generation);
        let started = std::thread::Builder::new().name("voxlive key".to_owned()).spawn(move || {
            reply(Answer::KeyRead(generation, read(access)));
        });
        if started.is_ok() {
            self.key_reading = true;
            self.status = Status::Checking;
        }
    }

    /// Reads the key kept again, when it couldn't be read: only when the operator asks (a click
    /// on VoxLive's card in Settings › Integrations, or its Try Again), never by itself, as each
    /// read may have the computer ask the operator again. True when a read was started.
    pub fn read_key_again(&mut self) -> bool {
        if self.status != Status::Unread || self.key_reading {
            return false;
        }
        self.start_reading(Access::UserRequested);
        self.key_reading
    }

    pub(crate) fn reading_key(&self) -> bool {
        self.key_reading
    }

    /// What the notices say of the connection, each time the app wakes. A key kept that
    /// couldn't be read is said once (`tell_unread`). A key refused is said
    /// at once, once while it stays refused. Trouble (VoxLive out of reach, or answering with a
    /// problem) is said once an outage, in the card's words (`notices::Outage`): after a while,
    /// or at once while a VoxLive screen is `on_screen`; a new key tried meanwhile goes on with
    /// the same outage, and it ends, its entry taken away, when VoxLive answers or refuses the
    /// key, or the key is forgotten (nothing is asked then). True when the notices changed.
    pub fn tell(&mut self, on_screen: bool, notices: &mut Notices) -> bool {
        let unread = self.tell_unread(notices);
        let refused = matches!(self.status, Status::Refused(_));
        let tell_refusal = refused && !self.refusal_told;
        self.refusal_told = refused;
        if tell_refusal {
            notices.trouble(self.status.words());
        }
        let heard = match self.status {
            Status::Trouble(_) => self.failed_at.map_or(Heard::Nothing, Heard::Failed),
            Status::Connected | Status::Refused(_) | Status::NoKey | Status::Unread => Heard::Ended,
            Status::Checking => Heard::Nothing,
        };
        self.outage.follow(heard, on_screen, || self.status.words(), notices) || tell_refusal || unread
    }

    /// A key kept that couldn't be read is trouble in the notices, in plain words, said once
    /// however often it is tried again and still can't be; the entry is taken back once a read
    /// gets the key (or finds none kept), or a key is given or forgotten. True when the notices
    /// changed.
    fn tell_unread(&mut self, notices: &mut Notices) -> bool {
        match self.status {
            Status::Unread if self.keychain.denied => self.unread_told.take().is_some_and(|text| {
                notices.withdraw(&text);
                true
            }),
            Status::Unread if self.unread_told.is_none() => {
                let text = unread_words().to_owned();
                notices.trouble(text.clone());
                self.unread_told = Some(text);
                true
            }
            // Read again, or the key read being checked: what was said stands until it is known.
            Status::Unread | Status::Checking => false,
            Status::NoKey | Status::Connected | Status::Refused(_) | Status::Trouble(_) => {
                self.unread_told.take().is_some_and(|text| {
                    notices.withdraw(&text);
                    true
                })
            }
        }
    }

    /// The look of this screen was closed: how its last save went no longer applies.
    pub fn look_closed(&mut self, screen: &str) {
        if self.said.as_ref().is_some_and(|said| said.screen == screen) {
            self.said = None;
        }
    }

    /// True when a key is kept.
    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    /// The key's first characters (VoxLive's own handle for it), to show which key it is.
    pub fn key_hint(&self) -> Option<String> {
        self.key.as_deref().map(hint_of)
    }

    /// True when `shown` is what `key_hint` gives now, found without making a new string (it
    /// is asked each time the app wakes).
    pub fn key_hint_is(&self, shown: Option<&str>) -> bool {
        hint_is(self.key.as_deref(), shown)
    }

    /// Takes a key: keeps it, and checks it by asking for the screens. The error is a sentence.
    pub fn connect(&mut self, key: &str) -> Result<(), String> {
        let key = key.trim();
        if !looks_like_key(key) {
            return Err(t(
                "integrations.voxlive.not_a_key",
                "That isn't a VoxLive API key: a key starts with vxk_ (make one in VoxLive, Settings › API keys).",
            )
            .to_owned());
        }
        self.connection_problem = None;
        #[cfg(target_os = "macos")]
        if crate::secrets::Store::for_app() == crate::secrets::Store::System {
            if self.key_save.is_some() {
                return Err(Status::Checking.words());
            }
            let (tx, rx) = channel();
            let (key, wake) = (key.to_owned(), self.wake.clone());
            std::thread::Builder::new()
                .name("voxlive key save".to_owned())
                .spawn(move || {
                    let saved = store::save(&key).map(|()| key);
                    let _ = tx.send(saved);
                    wake();
                })
                .map_err(|error| error.to_string())?;
            self.key_save = Some(rx);
            return Ok(());
        }
        store::save(key)?;
        self.connected_with(key.to_owned());
        Ok(())
    }

    fn connected_with(&mut self, key: String) {
        self.key = Some(key);
        self.status = Status::Checking;
        self.screens.clear();
        self.found_at = None;
        self.next = Some(Instant::now());
        self.new_connection();
        crate::applog::event("voxlive", "a key was given; checking it");
    }

    /// Forgets the key (here, not in VoxLive) and the screens.
    pub fn disconnect(&mut self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            self.take_key_save();
            if self.key_save.is_some() {
                return Err(Status::Checking.words());
            }
        }
        self.disconnect_with(store::forget)
    }

    fn disconnect_with(&mut self, forget: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        forget()?;
        self.connection_problem = None;
        self.key = None;
        self.status = Status::NoKey;
        self.screens.clear();
        self.found_at = None;
        self.next = None;
        self.new_connection();
        crate::applog::event("voxlive", "the key was forgotten on this computer");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn take_key_save(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(save) = &self.key_save else { return };
        let saved = match save.try_recv() {
            Ok(saved) => saved,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(Status::Unread.words()),
        };
        self.key_save = None;
        match saved {
            Ok(key) => self.connected_with(key),
            Err(problem) => {
                self.connection_problem = Some(problem);
                self.key_save_failed = true;
            }
        }
    }

    /// Starts afresh: requests still under way for the key before are let go when they answer.
    fn new_connection(&mut self) {
        self.generation += 1;
        // A key given or forgotten meanwhile wins over the one still being read.
        self.key_reading = false;
        self.keychain.record(false);
        self.busy = false;
        self.schema_asking = false;
        self.schema_next = self.schema.is_empty().then(Instant::now);
        // How a save went with the key before no longer applies.
        self.said = None;
    }

    /// Asks for the screens now (unless a key was refused, or a request is under way).
    pub fn refresh(&mut self) {
        if self.key.is_some() && !matches!(self.status, Status::Refused(_)) {
            self.next = Some(Instant::now());
        }
    }

    /// Whether a screen's look may be saved now, or why not; nothing is sent.
    pub fn may_save_look(&self, screen: &str) -> Result<(), String> {
        if self.key.is_none() {
            return Err(t("integrations.voxlive.not_connected", "VoxLive isn't connected.").to_owned());
        }
        if !screen.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') || screen.is_empty() {
            return Err(t("integrations.voxlive.not_a_screen", "That isn't a VoxLive screen.").to_owned());
        }
        if self.saving.is_some() {
            return Err(t("integrations.voxlive.saving_already", "A look is being saved already.").to_owned());
        }
        Ok(())
    }

    /// Saves changes to a screen's look in VoxLive (live at once, wherever the screen shows):
    /// only the settings changed, merged into what VoxLive has. With `version`, only if the
    /// screen hasn't changed since (otherwise it is handed back as it is now); without, whatever
    /// changed. The outcome comes in `saved`. The error is a sentence.
    pub fn save_look(
        &mut self,
        screen: &str,
        version: Option<String>,
        changes: serde_json::Map<String, serde_json::Value>,
    ) -> Result<(), String> {
        self.may_save_look(screen)?;
        let key = self.key.clone().ok_or(t("integrations.voxlive.not_connected", "VoxLive isn't connected."))?;
        self.saving = Some(screen.to_owned());
        self.saved = None;
        let (reply, base, screen) = (self.reply(), api_base(), screen.to_owned());
        std::thread::spawn(move || {
            let outcome = patch_look(&base, &key, &screen, version.as_deref(), changes);
            reply(Answer::Saved(screen, outcome));
        });
        Ok(())
    }

    /// Takes in finished requests and starts those due. Says when to look again.
    pub fn tick(&mut self) -> Option<Instant> {
        #[cfg(target_os = "macos")]
        self.take_key_save();
        while let Ok(answer) = self.rx.try_recv() {
            // An answer for a key since replaced or forgotten changes nothing.
            if let Answer::Screens(generation, _) | Answer::Schema(generation, _) | Answer::KeyRead(generation, _) =
                &answer
                && *generation != self.generation
            {
                continue;
            }
            if let Answer::KeyRead(_, kept) = answer {
                self.key_reading = false;
                self.keychain.record(matches!(kept, store::Kept::Denied));
                match kept {
                    store::Kept::Key(key) => {
                        self.key = Some(key);
                        self.status = Status::Checking;
                        self.next = Some(Instant::now());
                    }
                    store::Kept::Nothing => self.status = Status::NoKey,
                    store::Kept::Unread | store::Kept::Denied => self.status = Status::Unread,
                }
                continue;
            }
            match answer {
                Answer::Schema(_, Ok(schema)) => {
                    self.schema = schema;
                    self.schema_asking = false;
                    self.schema_next = None;
                    continue;
                }
                Answer::Schema(_, Err(_)) => {
                    // Asked again after a while, as the screens are; the editor waits meanwhile.
                    self.schema_asking = false;
                    self.schema_next = Some(Instant::now() + POLL_EVERY);
                    continue;
                }
                Answer::Saved(screen, outcome) => {
                    self.saving = None;
                    self.said = Some(Said {
                        screen: screen.clone(),
                        words: saved_words(&outcome),
                        out_of_reach: matches!(outcome, Err(Saving::Unreachable)),
                    });
                    match &outcome {
                        Ok(saved) => {
                            crate::applog::event("voxlive", &format!("saved the look of {}", saved.label()));
                            if let Some(have) = self.screens.iter_mut().find(|have| have.id == saved.id) {
                                *have = saved.clone();
                            }
                        }
                        // The refusal carries the screen as VoxLive has it now: take it, so its
                        // look shows what is really there and a second save goes over it.
                        Err(Saving::Changed(now)) => {
                            crate::applog::event("voxlive", "a look wasn't saved: the screen changed in VoxLive");
                            if let Some(have) = self.screens.iter_mut().find(|have| have.id == now.id) {
                                *have = (**now).clone();
                            }
                        }
                        Err(Saving::Failed(why)) => crate::applog::problem("voxlive", why),
                        // Why is in the log already (`unsaved`).
                        Err(Saving::Unreachable) => {}
                    }
                    self.saved = Some((screen, outcome));
                    continue;
                }
                Answer::Screens(..) => self.busy = false,
                // Taken in above.
                Answer::KeyRead(..) => continue,
            }
            match answer {
                Answer::Screens(_, Ok(screens)) => {
                    // VoxLive answers again: a save it couldn't be reached for can be tried.
                    if self.said.as_ref().is_some_and(|said| said.out_of_reach) {
                        self.said = None;
                    }
                    self.screens = screens;
                    self.found_at = Some(Instant::now());
                    self.status = Status::Connected;
                    self.next = Some(Instant::now() + POLL_EVERY);
                }
                Answer::Screens(_, Err(problem)) => {
                    let (status, again) = after_failure(problem);
                    if matches!(status, Status::Trouble(_)) {
                        self.failed_at = Some(Instant::now());
                    }
                    self.status = status;
                    self.next = again.map(|wait| Instant::now() + wait);
                }
                Answer::Schema(..) | Answer::Saved(..) | Answer::KeyRead(..) => {}
            }
        }
        // The look settings, once connected.
        if self.status == Status::Connected
            && !self.schema_asking
            && self.schema_next.is_some_and(|at| at <= Instant::now())
            && let Some(key) = self.key.clone()
        {
            self.schema_asking = true;
            self.schema_next = None;
            let (reply, base, generation) = (self.reply(), api_base(), self.generation);
            std::thread::spawn(move || {
                reply(Answer::Schema(generation, get_schema(&base, &key)));
            });
        }
        let due = self.next.is_some_and(|at| at <= Instant::now());
        if due
            && !self.busy
            && let Some(key) = self.key.clone()
        {
            self.busy = true;
            self.next = None;
            let (reply, base, generation) = (self.reply(), api_base(), self.generation);
            std::thread::spawn(move || {
                reply(Answer::Screens(generation, get_screens(&base, &key)));
            });
        }
        // Replies wake the loop. Only requests we can actually start need a clock.
        let next = self.next.filter(|_| self.key.is_some() && !self.busy);
        let schema =
            self.schema_next.filter(|_| self.key.is_some() && self.status == Status::Connected && !self.schema_asking);
        [next, schema].into_iter().flatten().min()
    }
}

/// What the notices say of a key kept that couldn't be read: plain words, and where to try
/// again (why it couldn't is in the log).
fn unread_words() -> &'static str {
    t(
        "notices.voxlive.key_unread",
        "VoxLive isn't connected: its key, kept on this computer, couldn't be read. Try again in Settings › Integrations › VoxLive.",
    )
}

/// How the connection stands after the screens couldn't be had, and how soon to ask again (never,
/// for a refused key). What went wrong goes in the log; why VoxLive couldn't be reached (a lookup
/// that failed, a timeout) goes there only, and the card and the notices say it plainly.
fn after_failure(problem: Problem) -> (Status, Option<Duration>) {
    match problem {
        Problem::Refused(why) => {
            crate::applog::problem("voxlive", &why);
            (Status::Refused(why), None)
        }
        Problem::Wait(wait, why) => (Status::Trouble(why), Some(wait)),
        Problem::Unreachable(why) => {
            crate::applog::problem("voxlive", &why);
            (Status::Trouble(crate::notices::unreachable("VoxLive")), Some(POLL_EVERY))
        }
        Problem::Other(why) => {
            crate::applog::problem("voxlive", &why);
            (Status::Trouble(why), Some(POLL_EVERY))
        }
    }
}

/// How a save went, in words for `sp voxlive`.
fn saved_words(outcome: &Result<Screen, Saving>) -> String {
    match outcome {
        Ok(saved) => format!("Saved the look of {} to VoxLive.", saved.label()),
        Err(Saving::Changed(now)) => {
            format!("The look of {} wasn't saved: it changed in VoxLive since it was opened.", now.label())
        }
        Err(why @ (Saving::Unreachable | Saving::Failed(_))) => format!("The look wasn't saved: {}", why.words()),
    }
}

/// A look not saved because VoxLive couldn't be reached: why (a lookup that failed, a timeout)
/// in the log, plain words for the window and `sp`.
fn unsaved(why: String) -> Saving {
    crate::applog::problem("voxlive", &why);
    Saving::Unreachable
}

/// True for something shaped like a VoxLive API key: `vxk_`, then letters, digits, `_` or `-`.
pub fn looks_like_key(key: &str) -> bool {
    key.strip_prefix("vxk_").is_some_and(|rest| {
        rest.len() >= 16 && rest.len() <= 128 && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// A request to VoxLive's API with the key: its status, its answer as JSON, and how long it
/// asked to wait (on a 429 or 503). Redirects are off, so the key never follows one elsewhere.
fn call(
    base: &str,
    key: &str,
    method: &str,
    path: &str,
    body: Option<serde_json::Value>,
    if_match: Option<&str>,
) -> Result<(u16, serde_json::Value, Option<Duration>), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .https_only(base.starts_with("https://"))
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let url = format!("{base}{path}");
    let auth = format!("Bearer {key}");
    let sent = match (method, body) {
        ("PATCH", Some(body)) => {
            let mut request =
                agent.patch(&url).header("Authorization", &auth).header("Content-Type", "application/json");
            if let Some(version) = if_match {
                request = request.header("If-Match", version);
            }
            request.send(body.to_string())
        }
        _ => agent.get(&url).header("Authorization", &auth).header("Accept", "application/json").call(),
    };
    let mut response = sent.map_err(|e| {
        tf("integrations.voxlive.unreachable", "VoxLive couldn't be reached ({error}).", &[("error", &e.to_string())])
    })?;
    let status = response.status().as_u16();
    let wait = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|seconds| Duration::from_secs(seconds.clamp(2, 3600)));
    let body = response.body_mut().with_config().limit(LARGEST_REPLY).read_to_string().unwrap_or_default();
    Ok((status, serde_json::from_str(&body).unwrap_or_default(), wait))
}

/// The church's screens, as `GET /screens` gives them.
fn get_screens(base: &str, key: &str) -> Result<Vec<Screen>, Problem> {
    let (status, reply, wait) = call(base, key, "GET", "/screens", None, None).map_err(Problem::Unreachable)?;
    screens_from(base, status, &reply, wait)
}

/// The screens in VoxLive's answer to `GET /screens`, or what went wrong.
fn screens_from(
    base: &str,
    status: u16,
    reply: &serde_json::Value,
    wait: Option<Duration>,
) -> Result<Vec<Screen>, Problem> {
    let error = reply.get("error").and_then(serde_json::Value::as_str).unwrap_or("");
    match status {
        200 => {
            let screens: Vec<Screen> = reply
                .get("screens")
                .and_then(|screens| serde_json::from_value(screens.clone()).ok())
                .ok_or_else(|| {
                    Problem::Other(
                        t("integrations.voxlive.no_screens_listed", "VoxLive's answer didn't list screens.").to_owned(),
                    )
                })?;
            Ok(screens.into_iter().map(|screen| screen.cleaned(base)).filter(|screen| !screen.id.is_empty()).collect())
        }
        401 | 403 => Err(Problem::Refused(refused_words(error))),
        429 if error == "too_many_attempts" => Err(Problem::Refused(refused_words(error))),
        429 | 503 => Err(Problem::Wait(
            wait.unwrap_or(Duration::from_secs(60)),
            t("integrations.voxlive.wait", "VoxLive asked to wait a moment.").to_owned(),
        )),
        other => Err(Problem::Other(tf(
            "integrations.voxlive.problem",
            "VoxLive answered with a problem ({code}).",
            &[("code", &other.to_string())],
        ))),
    }
}

/// Every look setting, as `GET /screen-style` describes them, in the order they are offered.
fn get_schema(base: &str, key: &str) -> Result<Vec<(String, serde_json::Value)>, Problem> {
    let (status, reply, _) = call(base, key, "GET", "/screen-style", None, None).map_err(Problem::Other)?;
    if status != 200 {
        return Err(Problem::Other(tf(
            "integrations.voxlive.no_schema",
            "VoxLive didn't describe the look settings ({code}).",
            &[("code", &status.to_string())],
        )));
    }
    let fields = reply.get("fields").and_then(serde_json::Value::as_object).cloned().unwrap_or_default();
    Ok(ordered(fields))
}

/// Look settings in the order they are offered: the known ones first, then any others by name.
fn ordered(fields: serde_json::Map<String, serde_json::Value>) -> Vec<(String, serde_json::Value)> {
    let mut out: Vec<(String, serde_json::Value)> = SETTING_ORDER
        .iter()
        .filter_map(|name| fields.get(*name).map(|field| ((*name).to_owned(), field.clone())))
        .collect();
    let mut rest: Vec<(String, serde_json::Value)> =
        fields.into_iter().filter(|(name, _)| !SETTING_ORDER.contains(&name.as_str())).collect();
    rest.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(rest.into_iter().filter(|(name, _)| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')));
    out
}

/// Saves changed look settings with `PATCH /screens/:id` (the style merges field by field).
fn patch_look(
    base: &str,
    key: &str,
    screen: &str,
    version: Option<&str>,
    changes: serde_json::Map<String, serde_json::Value>,
) -> Result<Screen, Saving> {
    let body = serde_json::json!({ "style": changes });
    let (status, reply, _) =
        call(base, key, "PATCH", &format!("/screens/{screen}"), Some(body), version).map_err(unsaved)?;
    let screen_in = |reply: &serde_json::Value| {
        reply
            .get("screen")
            .and_then(|screen| serde_json::from_value::<Screen>(screen.clone()).ok())
            .map(|s| s.cleaned(base))
    };
    let error = reply.get("error").and_then(serde_json::Value::as_str).unwrap_or("");
    match status {
        200 => screen_in(&reply).ok_or_else(|| {
            Saving::Failed(
                t("integrations.voxlive.no_screen_back", "VoxLive's answer didn't have the screen.").to_owned(),
            )
        }),
        412 => screen_in(&reply)
            .map(|now| Saving::Changed(Box::new(now)))
            .ok_or_else(|| {
                Saving::Failed(
                    t("integrations.voxlive.changed_there", "The screen changed in VoxLive since it was opened.")
                        .to_owned(),
                )
            })
            .and_then(Err),
        400 => {
            let field = reply
                .get("field")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(t("integrations.voxlive.a_setting", "a setting"));
            Err(Saving::Failed(tf(
                "integrations.voxlive.not_taken",
                "VoxLive didn't take {field} ({error}).",
                &[("field", field), ("error", error)],
            )))
        }
        401 | 403 => Err(Saving::Failed(refused_words(error))),
        404 => Err(Saving::Failed(
            t("integrations.voxlive.screen_gone", "That screen is no longer in VoxLive.").to_owned(),
        )),
        429 | 503 => Err(Saving::Failed(
            t("integrations.voxlive.wait_again", "VoxLive asked to wait a moment; try again.").to_owned(),
        )),
        other => Err(Saving::Failed(tf(
            "integrations.voxlive.problem",
            "VoxLive answered with a problem ({code}).",
            &[("code", &other.to_string())],
        ))),
    }
}

/// Why VoxLive refused the key, in words.
fn refused_words(error: &str) -> String {
    match error {
        "key_revoked" => t(
            "integrations.voxlive.refused.revoked",
            "VoxLive says that key was revoked: make a new one in VoxLive, Settings › API keys.",
        ),
        "key_expired" => t(
            "integrations.voxlive.refused.expired",
            "VoxLive says that key has expired: make a new one in VoxLive, Settings › API keys.",
        ),
        "insufficient_scope" => t(
            "integrations.voxlive.refused.scope",
            "That key can't read screens: make one in VoxLive with the screens permissions (read and write).",
        ),
        "too_many_attempts" => t(
            "integrations.voxlive.refused.paused",
            "VoxLive has paused requests from this network after too many wrong keys; it lifts within the hour.",
        ),
        _ => t(
            "integrations.voxlive.refused.unknown",
            "VoxLive doesn't know that key: check it in VoxLive, Settings › API keys.",
        ),
    }
    .to_owned()
}

/// Where the key is kept: the system's store for secrets (`secrets`), under these names, which
/// are the ones the Keychain item has always had.
mod store {
    use crate::secrets;

    const SERVICE: &str = "SoftPresenter VoxLive";
    const ACCOUNT: &str = "church API key";

    /// What reading the key kept found.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Kept {
        Key(String),
        /// None is kept, or there is no store to ask in this session.
        Nothing,
        /// One may be kept, but it couldn't be read.
        Unread,
        Denied,
    }

    /// The key kept, if one is and it can be read. Why it couldn't be read goes in the log
    /// (never the key).
    pub fn load(access: super::Access) -> Kept {
        classify(secrets::read(SERVICE, ACCOUNT, access))
    }

    pub(super) fn classify(read: Result<Option<String>, secrets::Unread>) -> Kept {
        match read {
            Ok(key) => {
                key.map(|key| key.trim().to_owned()).filter(|key| !key.is_empty()).map_or(Kept::Nothing, Kept::Key)
            }
            // There is no keyring to ask in this session. VoxLive stays disconnected without
            // a notice, as for a church that never set it up.
            Err(secrets::Unread::NoStore(why)) => {
                crate::applog::event("voxlive", &format!("no keyring is available: {why}"));
                Kept::Nothing
            }
            Err(unread) => {
                let denied = unread.denied();
                let why = unread.words();
                crate::applog::event("voxlive", &format!("the key kept could not be read: {why}"));
                if denied { Kept::Denied } else { Kept::Unread }
            }
        }
    }

    pub fn save(key: &str) -> Result<(), String> {
        secrets::set(SERVICE, ACCOUNT, key)
    }

    pub fn forget() -> Result<(), String> {
        secrets::delete(SERVICE, ACCOUNT)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_failed_voxlive_disconnect_keeps_the_connection() {
        let mut client = Client::blank(std::sync::Arc::new(|_| store::Kept::Nothing), std::sync::Arc::new(|| {}));
        client.key = Some("vxk_test_key".to_owned());
        client.status = Status::Connected;
        client.screens.push(Screen::default());
        let generation = client.generation;
        let problem = "the operation timed out".to_owned();
        assert_eq!(client.disconnect_with(|| Err(problem.clone())), Err(problem));
        assert!(client.has_key());
        assert_eq!(client.status, Status::Connected);
        assert_eq!(client.screens.len(), 1);
        assert_eq!(client.generation, generation);

        client.disconnect_with(|| Ok(())).unwrap();
        assert!(!client.has_key());
        assert_eq!(client.status, Status::NoKey);
        assert!(client.screens.is_empty());
    }

    #[test]
    fn a_keys_hint_is_recognised_without_being_made_again() {
        for key in ["vxk_abcdefghijklmnopqrstuvwx", "vxk_short", "", "ключ_абвгдежзийклмн"] {
            assert!(hint_is(Some(key), Some(&hint_of(key))), "{key}");
            assert!(!hint_is(Some(key), Some(&hint_of("vxk_another_key_entirely"))), "{key}");
            assert!(!hint_is(Some(key), None));
            assert!(!hint_is(None, Some(&hint_of(key))));
        }
        assert!(hint_is(None, None));
    }

    #[test]
    fn a_key_is_shaped_like_voxlives_and_nothing_else_is_taken() {
        assert!(looks_like_key("vxk_live_0123456789abcdefABCDEF-_xyz"));
        assert!(looks_like_key("vxk_test_dummydummydummy"));
        for bad in [
            "",
            "vxk_",
            "vxk_short",
            "sk_live_0123456789abcdef",
            "vxk_live_0123456789abc def",
            "vxk_live_ünï0123456789",
        ] {
            assert!(!looks_like_key(bad), "{bad}");
        }
    }

    #[test]
    fn only_voxlives_own_display_addresses_are_kept_from_a_reply() {
        let screen = Screen {
            id: "abc2345".to_owned(),
            name: "Main\u{1b}[31m".to_owned(),
            url: "https://voxlive.app/listen/grace/screen/abc2345".to_owned(),
            demo_url: "https://evil.example/listen/grace/screen/abc2345?demo=1".to_owned(),
            ..Screen::default()
        }
        .cleaned(LIVE_API);
        assert_eq!(screen.name, "Main[31m", "no control characters");
        assert_eq!(screen.url, "https://voxlive.app/listen/grace/screen/abc2345");
        assert!(screen.demo_url.is_empty(), "an address elsewhere is dropped");
        let test = Screen {
            id: "x".to_owned(),
            url: "http://127.0.0.1:9100/listen/t/screen/x".to_owned(),
            ..Screen::default()
        }
        .cleaned("http://127.0.0.1:9100/api/v1");
        assert_eq!(test.url, "http://127.0.0.1:9100/listen/t/screen/x", "the test stand-in's own display");
    }

    #[test]
    fn the_item_has_a_slide_for_each_screen_and_keeps_its_ids() {
        let screens = vec![
            Screen {
                id: "abc2345".to_owned(),
                name: "Spanish".to_owned(),
                language: "es".to_owned(),
                url: "https://voxlive.app/listen/g/screen/abc2345".to_owned(),
                ..Screen::default()
            },
            Screen { id: "nourl00".to_owned(), name: "No display".to_owned(), ..Screen::default() },
        ];
        let first = item(&screens);
        let again = item(&screens);
        assert_eq!(first.id, ITEM_ID);
        assert_eq!(first.groups.len(), 1, "a screen with no display address has no slide");
        assert_eq!(first.groups[0].name, "Spanish · ES");
        assert_eq!(first, again, "the same screens make the same item, ids and all");
        let object = &first.groups[0].slides[0].objects[0];
        assert!(matches!(&object.kind, sp_model::ObjectKind::Web { url } if url.ends_with("/screen/abc2345")));
    }

    #[test]
    fn the_api_is_voxlives_unless_a_stand_in_on_this_computer_is_named() {
        assert_eq!(LIVE_API, "https://voxlive.app/api/v1");
        assert_eq!(display_prefix(LIVE_API), "https://voxlive.app/listen/");
    }

    #[test]
    fn a_look_previews_free_and_sends_only_what_changed() {
        assert_eq!(preview_address("https://voxlive.app/listen/x"), "https://voxlive.app/listen/x?preview=1&host=app");
        assert_eq!(preview_address("https://voxlive.app/s/x?a=1"), "https://voxlive.app/s/x?a=1&preview=1&host=app");
        let screen = Screen {
            id: "abc".into(),
            version: "v3".into(),
            language: "es".into(),
            style: serde_json::json!({"size": 64, "text": "#FFFFFF"}),
            ..Screen::default()
        };
        let mut look = LookEdit::of(&screen);
        assert!(look.changes().is_empty());
        look.style.insert("size".into(), serde_json::json!(72));
        look.style.insert("shadow".into(), serde_json::json!("soft"));
        let changes = look.changes();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes.get("size"), Some(&serde_json::json!(72)));
        // The look goes into the page as JSON, so a quote in it can't end the script.
        look.style.insert("font".into(), serde_json::json!("x'});alert(1);({'"));
        let script = apply_script(&look.style, "es\"");
        assert!(script.contains(r#""x'});alert(1);({'""#) && script.contains(r#""lang":"es\"""#));
    }

    /// A connection with no key, as if connected (nothing here reads the system's store for
    /// secrets or asks the network), and an empty list of notices.
    fn connected() -> (Client, Notices) {
        let mut client = Client::blank(std::sync::Arc::new(|_| store::Kept::Nothing), std::sync::Arc::new(|| {}));
        client.status = Status::Connected;
        (client, Notices::default())
    }

    #[test]
    fn workers_wake_the_loop_and_only_due_requests_set_a_deadline() {
        let (waking, woken) = channel();
        let mut client = Client::blank(
            std::sync::Arc::new(|_| store::Kept::Nothing),
            std::sync::Arc::new(move || waking.send(()).expect("wake the loop")),
        );
        client.key = Some("vxk_test_0123456789abcdef".to_owned());
        client.status = Status::Connected;
        client.schema_next = None;
        client.next = Some(Instant::now());
        client.busy = true;
        assert_eq!(client.tick(), None, "a request already under way sets no deadline");

        client.reply()(Answer::Screens(client.generation, Ok(Vec::new())));
        woken.try_recv().expect("the reply woke the loop");
        let began = Instant::now();
        let due = client.tick().expect("the next screen-list refresh");
        assert!(due >= began + POLL_EVERY && due <= Instant::now() + POLL_EVERY);

        client.saving = Some("test-screen".to_owned());
        assert_eq!(client.tick(), Some(due), "a save in flight leaves the refresh deadline alone");
    }

    /// A request for the screens comes back so, as the connection's thread sends it; the
    /// connection takes it in as if at `at`, then the app wakes and tells the notices.
    fn answer(
        client: &mut Client,
        outcome: Result<Vec<Screen>, Problem>,
        at: Instant,
        on_screen: bool,
        notices: &mut Notices,
    ) {
        client.busy = true;
        client.failed_at = None;
        client.tx.send(Answer::Screens(client.generation, outcome)).expect("sent");
        client.tick();
        if let (Status::Trouble(_), Some(_)) = (&client.status, client.failed_at) {
            client.failed_at = Some(at);
        }
        client.tell(on_screen, notices);
    }

    /// VoxLive out of reach, as `call` says it: the reasons the owner's log had.
    fn unreachable(reason: &str) -> Problem {
        Problem::Unreachable(format!("VoxLive couldn't be reached ({reason})."))
    }

    const TIMEOUT: &str = "timeout: global";
    const LOOKUP: &str = "io: failed to lookup address information: nodename nor servname provided, or not known";
    const NO_ROUTE: &str = "io: No route to host (os error 65)";

    /// The trouble entries in the list.
    fn troubles(notices: &Notices) -> Vec<String> {
        notices
            .to_vec()
            .into_iter()
            .filter(|notice| notice.kind == crate::notices::Kind::Trouble)
            .map(|notice| notice.text)
            .collect()
    }

    /// Plain words: no system's reason (in brackets, those read "io: …", "timeout: global").
    fn assert_plain(words: &str) {
        for technical in ["io:", "os error", "timeout", "lookup", "nodename", "route"] {
            assert!(!words.contains(technical), "{words}");
        }
        for bracketed in words.split('(').skip(1) {
            assert!(!bracketed.split(')').next().unwrap_or("").contains(':'), "{words}");
        }
    }

    #[test]
    fn a_network_that_drops_for_a_moment_says_nothing_and_a_long_outage_is_said_once() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        // Timeout, then lookup, then no route, over 90 seconds: the wording changes, nothing said.
        for (reason, seconds) in [(TIMEOUT, 0), (LOOKUP, 45), (NO_ROUTE, 90)] {
            answer(&mut client, Err(unreachable(reason)), at(seconds), false, &mut notices);
            assert!(matches!(client.status, Status::Trouble(_)), "the card says so at once");
            assert_plain(&client.status.words());
        }
        assert!(troubles(&notices).is_empty(), "a short outage says nothing: {:?}", troubles(&notices));
        // Still out of reach two minutes after the first failure: one entry, and no more after.
        answer(&mut client, Err(unreachable(TIMEOUT)), at(120), false, &mut notices);
        assert_eq!(troubles(&notices).len(), 1);
        for (reason, seconds) in [(LOOKUP, 150), (NO_ROUTE, 180), (TIMEOUT, 400)] {
            answer(&mut client, Err(unreachable(reason)), at(seconds), false, &mut notices);
        }
        assert_eq!(troubles(&notices), [client.status.words()], "once an outage, in the card's words");
        assert_plain(&troubles(&notices)[0]);
        // Connected again: the entry goes by itself, and nothing is said of it.
        answer(&mut client, Ok(Vec::new()), at(430), false, &mut notices);
        assert_eq!(client.status, Status::Connected);
        assert!(notices.to_vec().is_empty(), "{:?}", notices.to_vec());
        // Out of reach again for two minutes: one new entry.
        for (reason, seconds) in [(TIMEOUT, 500), (LOOKUP, 560)] {
            answer(&mut client, Err(unreachable(reason)), at(seconds), false, &mut notices);
        }
        assert!(troubles(&notices).is_empty());
        answer(&mut client, Err(unreachable(NO_ROUTE)), at(620), false, &mut notices);
        assert_eq!(troubles(&notices).len(), 1);
    }

    #[test]
    fn out_of_reach_with_a_voxlive_screen_on_screen_is_said_at_once_and_once() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        answer(&mut client, Err(unreachable(LOOKUP)), start, true, &mut notices);
        assert_eq!(troubles(&notices), [client.status.words()], "said at once");
        answer(&mut client, Err(unreachable(NO_ROUTE)), start + Duration::from_secs(30), true, &mut notices);
        answer(&mut client, Err(unreachable(TIMEOUT)), start + Duration::from_secs(150), true, &mut notices);
        assert_eq!(troubles(&notices).len(), 1, "once an outage: {:?}", troubles(&notices));
        assert_plain(&troubles(&notices)[0]);
    }

    #[test]
    fn a_new_key_while_out_of_reach_goes_on_with_the_same_outage() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        answer(&mut client, Err(unreachable(LOOKUP)), start, true, &mut notices);
        assert_eq!(troubles(&notices).len(), 1);
        // A new key given, as `connect` leaves it (not through it: it writes to the system's
        // store for secrets).
        client.new_connection();
        client.status = Status::Checking;
        assert!(!client.tell(true, &mut notices));
        assert_eq!(troubles(&notices).len(), 1, "the entry stays");
        // Still out of reach with the new key: the same outage, nothing said again.
        answer(&mut client, Err(unreachable(NO_ROUTE)), start + Duration::from_secs(10), true, &mut notices);
        assert_eq!(troubles(&notices).len(), 1, "{:?}", troubles(&notices));
        // A refusal ends it: the outage's entry goes, the refusal is said.
        answer(
            &mut client,
            Err(Problem::Refused(refused_words("key_revoked"))),
            start + Duration::from_secs(40),
            true,
            &mut notices,
        );
        assert_eq!(troubles(&notices), [client.status.words()]);
    }

    #[test]
    fn a_disconnect_while_out_of_reach_ends_the_outage() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        for seconds in [0, 30, 60, 90, 120] {
            answer(&mut client, Err(unreachable(LOOKUP)), at(seconds), false, &mut notices);
        }
        assert_eq!(troubles(&notices).len(), 1);
        // Disconnect, as `disconnect` leaves it (not through it: it writes to the system's
        // store for secrets). Nothing is asked any more: the entry goes, the button is quiet.
        client.new_connection();
        client.status = Status::NoKey;
        assert!(client.tell(false, &mut notices));
        assert!(notices.to_vec().is_empty(), "{:?}", notices.to_vec());
        assert_eq!(notices.look(), crate::notices::Look::Quiet);
        // A key again, into a new outage: told again, two minutes after its own first failure.
        client.status = Status::Checking;
        assert!(!client.tell(false, &mut notices));
        for seconds in [200, 230, 260, 290] {
            answer(&mut client, Err(unreachable(NO_ROUTE)), at(seconds), false, &mut notices);
        }
        assert!(troubles(&notices).is_empty(), "a new outage waits its own two minutes");
        answer(&mut client, Err(unreachable(TIMEOUT)), at(320), false, &mut notices);
        assert_eq!(troubles(&notices).len(), 1);
        // Cleared by the operator, then disconnected and connected into another outage: told.
        notices.clear_all();
        client.status = Status::NoKey;
        client.tell(false, &mut notices);
        client.status = Status::Checking;
        for seconds in [400, 430, 460, 490, 520] {
            answer(&mut client, Err(unreachable(LOOKUP)), at(seconds), false, &mut notices);
        }
        assert_eq!(troubles(&notices).len(), 1, "the new outage is told: {:?}", troubles(&notices));
    }

    #[test]
    fn a_refused_key_is_said_at_once_and_once() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        answer(&mut client, Err(Problem::Refused(refused_words("key_revoked"))), start, false, &mut notices);
        assert!(matches!(client.status, Status::Refused(_)));
        assert_eq!(troubles(&notices), [client.status.words()], "said at once, in the card's words");
        // Nothing more is asked, and the status stays: nothing more said.
        for _ in 0..3 {
            assert!(!client.tell(false, &mut notices));
        }
        assert_eq!(troubles(&notices).len(), 1);
    }

    #[test]
    fn every_kind_of_failure_is_said_in_plain_words() {
        let reply = |error: &str| serde_json::json!({ "error": error });
        let mut problems: Vec<Problem> = [TIMEOUT, LOOKUP, NO_ROUTE].into_iter().map(unreachable).collect();
        for (status, error) in [
            (401, "key_revoked"),
            (401, "key_expired"),
            (403, "insufficient_scope"),
            (401, ""),
            (429, "too_many_attempts"),
            (429, ""),
            (503, ""),
            (500, ""),
            (502, ""),
            (404, ""),
            (200, ""),
        ] {
            problems.push(screens_from(LIVE_API, status, &reply(error), None).expect_err("a failure"));
        }
        for problem in problems {
            let (status, _) = after_failure(problem);
            assert!(!matches!(status, Status::Connected | Status::Checking | Status::NoKey));
            assert_plain(&status.words());
        }
    }

    #[test]
    fn a_problem_answer_that_lasts_is_said_in_its_own_words() {
        let (mut client, mut notices) = connected();
        let start = Instant::now();
        let problem = || screens_from(LIVE_API, 502, &serde_json::json!({}), None).expect_err("a failure");
        for seconds in [0, 45, 90] {
            answer(&mut client, Err(problem()), start + Duration::from_secs(seconds), false, &mut notices);
        }
        assert!(troubles(&notices).is_empty());
        answer(&mut client, Err(problem()), start + Duration::from_secs(135), false, &mut notices);
        assert_eq!(troubles(&notices), ["VoxLive answered with a problem (502)."]);
    }

    #[test]
    fn a_look_not_saved_is_said_plainly_until_it_no_longer_applies() {
        let (mut client, mut notices) = connected();
        let not_saved = |client: &mut Client, screen: &str, outcome: Saving| {
            client.saving = Some(screen.to_owned());
            client.tx.send(Answer::Saved(screen.to_owned(), Err(outcome))).expect("sent");
            client.tick();
        };
        let out_of_reach = || unsaved(format!("VoxLive couldn't be reached ({NO_ROUTE})."));
        not_saved(&mut client, "abc2345", out_of_reach());
        let Some((_, Err(why))) = &client.saved else { panic!("not saved: {:?}", client.saved) };
        assert_eq!(*why, Saving::Unreachable);
        assert_plain(&why.words());
        let said = client.said.clone().expect("said for sp voxlive");
        assert_eq!(said.screen, "abc2345");
        assert!(said.words.starts_with("The look wasn't saved: VoxLive"), "{}", said.words);
        assert_plain(&said.words);
        // Another screen's look closed: still said. Its own look closed: no longer.
        client.look_closed("other00");
        assert!(client.said.is_some());
        client.look_closed("abc2345");
        assert_eq!(client.said, None);
        // A key given or forgotten: no longer either.
        not_saved(&mut client, "abc2345", out_of_reach());
        client.new_connection();
        assert_eq!(client.said, None);
        // Saved from sp, with no look open: no longer once VoxLive answers again.
        not_saved(&mut client, "abc2345", out_of_reach());
        answer(&mut client, Err(unreachable(TIMEOUT)), Instant::now(), false, &mut notices);
        assert!(client.said.is_some(), "still out of reach: still so");
        answer(&mut client, Ok(Vec::new()), Instant::now(), false, &mut notices);
        assert_eq!(client.said, None);
        // A save VoxLive refused stays said when it answers: it would be refused again.
        not_saved(&mut client, "abc2345", Saving::Failed("VoxLive didn't take size (out_of_range).".to_owned()));
        answer(&mut client, Ok(Vec::new()), Instant::now(), false, &mut notices);
        assert!(client.said.is_some_and(|said| said.words.contains("didn't take size")));
    }

    /// A connection whose key kept is read with a stand-in for the system's store, which answers
    /// as listed (then "nothing kept"); and how many times it was read.
    fn reading(answers: Vec<store::Kept>) -> (Client, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let answers = std::sync::Mutex::new(std::collections::VecDeque::from(answers));
        let counted = reads.clone();
        let client = Client::reading_with(
            std::sync::Arc::new(move |_| {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                answers.lock().unwrap().pop_front().unwrap_or(store::Kept::Nothing)
            }),
            std::sync::Arc::new(|| {}),
        );
        (client, reads)
    }

    pub(crate) fn reading_for_keychain_test(read: impl Fn() -> bool + Send + Sync + 'static) -> Client {
        Client::reading_with(
            std::sync::Arc::new(move |_| {
                store::classify(if read() {
                    Err(crate::secrets::Unread::Denied("turned down".to_owned()))
                } else {
                    Ok(None)
                })
            }),
            std::sync::Arc::new(|| {}),
        )
    }

    /// Ticks until the read under way (on a thread of its own) has been taken in.
    fn read_in(client: &mut Client) {
        let began = Instant::now();
        while client.key_reading {
            assert!(began.elapsed() < Duration::from_secs(10), "the key was never read");
            client.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A failed store read is said once, apart from no key, and read again only when the
    /// operator asks, however long something is on screen.
    #[test]
    fn a_key_that_couldnt_be_read_is_said_once_and_read_again_only_when_asked() {
        use std::sync::atomic::Ordering::SeqCst;
        let key = "vxk_test_0123456789abcdef".to_owned();
        let failed = || store::classify(Err(crate::secrets::Unread::Failed("the store is locked".to_owned())));
        let (mut client, reads) = reading(vec![failed(), failed(), store::Kept::Key(key)]);
        let mut notices = Notices::default();
        read_in(&mut client);
        assert_eq!(client.status, Status::Unread, "not the same as no key");
        assert_ne!(client.status.words(), Status::NoKey.words());
        assert!(client.tell(true, &mut notices));
        assert_eq!(troubles(&notices), [unread_words()]);
        assert_plain(unread_words());
        // Never read again by itself, with VoxLive's captions on screen or not.
        for on_screen in [true, false, true] {
            for _ in 0..50 {
                client.tick();
                client.tell(on_screen, &mut notices);
            }
        }
        assert_eq!(reads.load(SeqCst), 1);
        assert_eq!(troubles(&notices).len(), 1, "said once");
        // Try Again: read again, once however often it is asked meanwhile. Still not read:
        // nothing more is said.
        assert!(client.read_key_again());
        assert!(!client.read_key_again(), "one read at a time");
        read_in(&mut client);
        assert_eq!(client.status, Status::Unread);
        assert!(!client.tell(true, &mut notices));
        assert_eq!(reads.load(SeqCst), 2);
        assert_eq!(troubles(&notices).len(), 1, "not said twice");
        // Read at last: the key is checked with VoxLive (its answer given here: nothing is
        // asked of the network), and once connected the entry is taken back.
        client.busy = true;
        client.schema_next = None;
        assert!(client.read_key_again());
        read_in(&mut client);
        assert_eq!((client.status.clone(), client.has_key()), (Status::Checking, true));
        assert!(!client.tell(true, &mut notices));
        assert_eq!(troubles(&notices).len(), 1, "kept while the key is checked");
        answer(&mut client, Ok(Vec::new()), Instant::now(), true, &mut notices);
        assert_eq!(client.status, Status::Connected);
        assert!(troubles(&notices).is_empty(), "{:?}", troubles(&notices));
        assert_eq!(reads.load(SeqCst), 3);
        assert!(!client.read_key_again(), "connected: nothing to read again");
    }

    /// No key kept, or no store for one on this computer: not connected, and nothing said.
    #[test]
    fn no_key_kept_says_nothing() {
        let (mut client, reads) = reading(vec![store::Kept::Nothing]);
        let mut notices = Notices::default();
        read_in(&mut client);
        assert_eq!(client.status, Status::NoKey);
        assert!(!client.tell(true, &mut notices));
        assert!(notices.to_vec().is_empty());
        assert!(!client.read_key_again());
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn look_settings_come_in_a_steady_order_with_odd_names_left_out() {
        let fields = serde_json::json!({"zeta": {}, "size": {}, "mode": {}, "alpha": {}, "bad name": {}});
        let names: Vec<String> =
            ordered(fields.as_object().cloned().unwrap()).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["mode", "size", "alpha", "zeta"]);
    }
}
