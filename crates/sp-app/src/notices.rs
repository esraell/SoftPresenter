//! Notices: one system for everything the window has to tell the operator (the owner's choice,
//! 22 November 2026: "it saves on real estate and has all messages in one place").
//!
//! The NOTICES key in the top bar opens the list ([`button`]). Its lamp says what is waiting,
//! the most pressing first. Five kinds of entry go in the list:
//! - **trouble**, a red lamp, counted: something went wrong (the app stopped answering, an
//!   output stopped, a file that couldn't be read or written);
//! - **warnings**, an amber lamp, counted: nothing broke, but something needs a look (wrong
//!   passwords coming again and again from a remote page);
//! - **questions**, an amber lamp with "?" until answered (today a song or theme changed
//!   outside SoftPresenter, with Reload and Keep mine); they never open the list by themselves;
//! - **updates**, a blue lamp: a newer version is out, or one is ready to go in;
//! - **information** about what happened out of sight (added to another playlist, a file read
//!   or written, a Bible installed), a white lamp.
//!
//! A **refusal** (why nothing happened: "Press Enter to put the picked verse on screen") is not an entry. It is a cue
//! under the place of action for a moment, and never kept. A confirmation of what the
//! operator just did and can see is never said at all.
//!
//! The list is plain data ([`Notice`]: kind, text, time, seen, actions), so it can be sent as it
//! is to a web page. Every entry and every refusal goes in the log as well.

pub(crate) mod keychain;

use crate::as_pictures::CameAsSlides;
use crate::i18n::{t, tf};
use crate::import_report::{Stayed, Went, WholeSong};
use crate::kit;
use crate::outside::Waiting;
use crate::quick_help::Hint;
use crate::studio::{CARE, LINE, TEXT, TEXT_DIM, TEXT_FAINT};
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use serde::Serialize;
use sp_model::Uuid;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How many entries the list keeps, besides questions waiting for an answer (which stay until
/// answered).
pub const KEPT: usize = 40;

/// How long a refusal's cue stays, in seconds, and how long it takes to come and to go.
pub const CUE_FOR: f64 = 2.4;
pub const CUE_FADE: f64 = 0.12;

/// How soon after a click a refusal counts as that click's, in seconds: its cue then goes under
/// what was clicked, else under the preview's readout (a key was pressed).
pub const CLICK_NEAR: f64 = 0.6;

/// The answers a question about a file changed outside SoftPresenter offers.
pub const RELOAD: &str = "outside:reload";
pub const KEEP_MINE: &str = "outside:keep";

/// The answers a question about a device that wants to show its screen offers.
pub const ALLOW: &str = "mirror:allow";
pub const DONT_ALLOW: &str = "mirror:deny";

/// The answers a question about an AI assistant's command offers (`mcp::confirm`).
pub const AGENT_ALLOW: &str = "agent:allow";
pub const AGENT_DENY: &str = "agent:deny";

/// The answers the one-time notice that anonymous reports are on offers.
pub const KEEP_REPORTS: &str = "reports:keep";
pub const REPORTS_OFF: &str = "reports:off";

/// The answers the question whether much is to be copied into the library offers (`library_copies`).
pub const COPY_THEM: &str = "copies:copy";
pub const LEAVE_THEM: &str = "copies:leave";

/// The answers a question about songs dropped on a playlist, held back, offers.
pub const ADD_DROPPED: &str = "drop:add";
pub const LIBRARY_ONLY: &str = "drop:library";
pub const AS_WRITTEN: &str = "import:as-written";
/// The notice that a file came in as slides, some of them to check: the file as pictures, too.
pub const AS_PICTURES: &str = "import:as-pictures";
/// The answer the notice that songs are still being read offers.
pub const STOP_IMPORT: &str = "import:stop";
/// The answers to a song pack opened: its window, and that window's two keys.
pub const LOOK: &str = "pack:look";
pub const BRING_IN: &str = "pack:bring-in";
pub const LEAVE_OUT: &str = "pack:cancel";
/// Opens the playlist a song pack brought.
pub const GO_TO: &str = "pack:go-to";
/// The notice that an import is in: the list of what came, and all of it taken back.
pub const SEE_SONGS: &str = "import:songs";
pub const TAKE_BACK: &str = "import:undo";
/// The notice that a song pack was saved: the file, in the computer's own file window.
pub const SHOW_FILE: &str = "file:show";

/// The notice that the screens are drawn in software (`slow_screens`): Settings › Screens, which
/// says what to install, and closed on this computer until other graphics draw.
pub const SCREENS_SETTINGS: &str = "slow-screens:settings";
pub const NOT_AGAIN: &str = "slow-screens:not-again";

/// What kind of entry a notice is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Something that happened out of sight, new to read: a white lamp on the key.
    Info,
    /// Something went wrong: a red lamp, counted.
    Trouble,
    /// Nothing went wrong, but something needs a look: an amber lamp, counted. Sent to a
    /// remote page as "trouble", which is how that page draws it until it has a look of its own
    /// for it.
    #[serde(rename = "trouble")]
    Warning,
    /// A newer version is out, or one is ready to go in: a blue lamp. Sent to a remote page as
    /// "info", for the same reason.
    #[serde(rename = "info")]
    Update,
    /// Something waits for an answer: amber, with "?", until answered. Sent as "ask", the
    /// design's word for it.
    #[serde(rename = "ask")]
    Question,
}

/// A button on an entry, which answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Action {
    /// What the answer is called where it is carried out ([`RELOAD`], [`KEEP_MINE`]).
    pub id: String,
    /// The words on the button.
    pub label: String,
}

/// One entry in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// Its own number, never used again in a run: what an answer names it by.
    pub id: u64,
    pub kind: Kind,
    /// The whole text, never cut short.
    pub text: String,
    /// When it was said, in seconds since 1970 (UTC).
    pub time: i64,
    /// Seen once the list it was in has been closed. A question is never seen: it waits.
    pub seen: bool,
    /// The buttons that answer it (a question's).
    pub actions: Vec<Action>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    names: Vec<keychain::SignIn>,
    /// What a question is about: the answer goes there.
    #[serde(skip)]
    pub about: Option<Waiting>,
    /// Something about security (a new certificate key, wrong passwords coming again and
    /// again): a remote page can't mark it seen or clear it; only the operator, in the app.
    #[serde(skip)]
    pub secure: bool,
    /// Its words for someone who isn't at the computer, where its buttons work only there.
    #[serde(skip)]
    away: Option<String>,
}

impl Notice {
    /// The entry for a phone's page or an assistant: one whose buttons work only at the
    /// computer says so instead of showing them.
    pub(crate) fn for_elsewhere(&self) -> Notice {
        let mut notice = self.clone();
        if let Some(words) = &self.away {
            notice.text.clone_from(words);
            notice.actions.clear();
        }
        notice
    }

    pub(crate) fn remote_entry(&self) -> serde_json::Value {
        let mut entry = serde_json::json!(self.for_elsewhere());
        if !self.names.is_empty() {
            entry["kind"] = serde_json::json!("keychain-denied");
        }
        entry
    }
}

/// A refusal's cue: a small dark chip under the place of action, for [`CUE_FOR`] seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub text: String,
    /// When it was first drawn (on the window's clock), once it has been.
    pub since: Option<f64>,
    /// What it goes under, chosen when it is first drawn.
    pub under: Option<Rect>,
}

impl Cue {
    /// A refusal said now, for [`draw_cue`]; noted in the log, as [`Notices::refuse`] notes one.
    pub fn new(text: &str) -> Cue {
        crate::applog::event("refused", text);
        Cue { text: text.to_owned(), since: None, under: None }
    }
}

/// What the NOTICES key's lamp says is waiting, the most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Nothing new: the lamp is dark.
    Quiet,
    /// Something new to read: a white lamp.
    New,
    /// An update not yet seen: a blue lamp.
    Update,
    /// Only questions: an amber lamp, with "?".
    Question,
    /// A warning not yet seen, or questions with it: an amber lamp, with how many need a look.
    Warning(usize),
    /// Trouble not yet seen: a red lamp, with how many need a look (trouble, warnings and
    /// questions together).
    Trouble(usize),
}

/// The lamp's colours that only the NOTICES key uses: red, something went wrong; blue, an
/// update is ready. Amber is the app's own ([`CARE`]), and white is the ink. Orange is never
/// used here: it means on screen.
pub const WENT_WRONG: Color32 = Color32::from_rgb(0xff, 0x3b, 0x4e);
pub const UPDATE_READY: Color32 = Color32::from_rgb(0x3d, 0x8b, 0xff);

impl Look {
    /// The lamp's colour (none: dark), which is also the colour of the number after the name.
    pub fn lamp(self) -> Option<Color32> {
        match self {
            Look::Quiet => None,
            Look::New => Some(TEXT),
            Look::Update => Some(UPDATE_READY),
            Look::Question | Look::Warning(_) => Some(CARE),
            Look::Trouble(_) => Some(WENT_WRONG),
        }
    }

    /// What follows the name: how many need a look, or "?" for questions alone. An update and
    /// something new have none.
    pub fn count(self) -> Option<String> {
        match self {
            Look::Trouble(count) | Look::Warning(count) => Some(count.min(99).to_string()),
            Look::Question => Some("?".to_owned()),
            _ => None,
        }
    }
}

/// What the window shows of the notices, as far as it tells whether to draw it again: something
/// came, went or was seen, or a refusal waits to be drawn ([`Notices::shown`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    newest: u64,
    entries: usize,
    seen: usize,
    refusal_waits: bool,
}

impl Shown {
    /// What a drawing leaves shown: what there was before it (`self`), for what came in while
    /// the window was being laid out may have come after the bar. A refusal's cue that waited
    /// before it waits on only if the drawing had no place for it (`after`).
    pub fn drawn(self, after: Shown) -> Shown {
        Shown { refusal_waits: self.refusal_waits && after.refusal_waits, ..self }
    }
}

/// What a notice that songs are in leads to.
#[derive(Debug, Default)]
struct CameIn {
    /// The playlist Go to It opens, till it did.
    playlist: Option<String>,
    /// The import's report, for See Songs and Undo.
    report: Option<Uuid>,
    /// Of one by hand, which has no report, the songs that came in, for See Songs.
    songs: Vec<(Uuid, String)>,
    /// Taken back but for some: those that stayed, each with why.
    stayed: Vec<Stayed>,
    /// Its step of the app's history, and the new songs as they came: Undo takes them back while that is
    /// the last.
    step: Option<(u64, Vec<WholeSong>)>,
}

/// What [`Notices::songs_of`] gives: the notice's words, its songs, and those that stayed.
pub type SongsOf<'a> = (String, &'a [(Uuid, String)], &'a [Stayed]);

/// The list of notices, newest first, and the cue of the last refusal.
#[derive(Debug, Default)]
pub struct Notices {
    list: Vec<Notice>,
    keychain_asked: Option<u64>,
    keychain_retrying: bool,
    keychain_retries: std::collections::VecDeque<keychain::SignIn>,
    written_versions: HashMap<u64, Vec<crate::load::WrittenVersion>>,
    /// What came in as slides and can come in as pictures too, by the notice that offers it.
    as_slides: HashMap<u64, CameAsSlides>,
    /// What came, by the notice that says so.
    came: HashMap<u64, CameIn>,
    /// The song packs saved, by the notice whose Show in Finder shows each.
    saved: HashMap<u64, std::path::PathBuf>,
    /// What was said of song packs still on their way, by their jobs ([`Notices::under_way`]).
    packs_said: Vec<(u64, String)>,
    next: u64,
    /// The list was open when last drawn: closing it marks everything seen.
    pub was_open: bool,
    /// The last refusal's cue, while it shows.
    pub cue: Option<Cue>,
    /// What the pointer last clicked (where it is, and when, on the window's clock), and where
    /// the preview's readout is this frame: where a refusal's cue goes.
    pub clicked: Option<(Rect, f64)>,
    pub readout: Option<Rect>,
    /// How many things have been said (entries and refusals alike), and the last of them, so the
    /// command line (and the setup's page) can say what came of something it asked for.
    said: u64,
    last_said: Option<String>,
    /// An AirPlay box is on the screens ([`Notices::mirror_shows_at_once`]).
    mirror_at_once: bool,
}

impl Notices {
    /// Something that happened out of sight: in the list, with a quiet dot.
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Kind::Info, text.into(), None, Vec::new());
    }

    /// Slides are being made: an entry of its own, whatever else says the same, until they are there
    /// ([`Notices::settle`] with what it gives).
    pub fn making_slides(&mut self, text: String) -> Waiting {
        let about = Waiting::MakingSlides(self.next + 1);
        self.push_entry(Kind::Info, text, Some(about), Vec::new(), false, None);
        about
    }

    /// Nothing went wrong, but something needs a look: in the list, counted, with an amber
    /// lamp.
    pub fn warning(&mut self, text: impl Into<String>) {
        self.push(Kind::Warning, text.into(), None, Vec::new());
    }

    /// The same, where the words name songs: the log says `logged` in their place.
    pub fn warning_logged_as(&mut self, text: String, logged: &str) {
        self.push_entry(Kind::Warning, text, None, Vec::new(), true, Some(logged));
    }

    /// A newer version is out, or one is ready to go in: in the list, with a blue lamp.
    pub fn update(&mut self, text: impl Into<String>) {
        self.push(Kind::Update, text.into(), None, Vec::new());
    }

    /// Something that went wrong: in the list, counted, with a red lamp.
    pub fn trouble(&mut self, text: impl Into<String>) {
        self.push(Kind::Trouble, text.into(), None, Vec::new());
    }

    /// The same, where the words name songs: the log says `logged` in their place.
    pub fn trouble_logged_as(&mut self, text: String, logged: &str) {
        self.push_entry(Kind::Trouble, text, None, Vec::new(), true, Some(logged));
    }

    /// A DeckLink transition already tracked per screen. Each transition gets its own entry
    /// even when another screen, or an earlier outage, had the same words.
    pub fn decklink_transition(&mut self, kind: Kind, text: String) {
        self.push_entry(kind, text, None, Vec::new(), false, None);
    }

    /// Trouble that lasts, said again each time it is tried (a screen's window that can't be
    /// opened is tried every frame): one entry, raised once; seen, it stays seen while it is in
    /// the list, so closing the list quiets the button.
    pub fn lasting_trouble(&mut self, text: impl Into<String>) {
        let text = crate::applog::plain_paths(&text.into()).into_owned();
        if !self.list.iter().any(|notice| notice.kind == Kind::Trouble && notice.text == text.trim()) {
            self.trouble(text);
        }
    }

    /// A lasting trouble that is over: its entry (the one with these words) leaves the list.
    pub fn withdraw(&mut self, text: &str) {
        let text = crate::applog::plain_paths(text).into_owned();
        self.list.retain(|notice| !(notice.kind == Kind::Trouble && notice.text == text.trim()));
    }

    /// Whether a trouble with these words is still in the list.
    pub fn lists_trouble(&self, text: &str) -> bool {
        let text = crate::applog::plain_paths(text).into_owned();
        self.list.iter().any(|notice| notice.kind == Kind::Trouble && notice.text == text.trim())
    }

    /// A trouble that is so in other words now (one of the files it counts is well again): its entry says
    /// that in its place, seen if it was. One that was cleared from the list isn't said again.
    pub fn reword(&mut self, text: &str, now: &str) {
        let text = crate::applog::plain_paths(text).into_owned();
        let now = crate::applog::plain_paths(now.trim()).into_owned();
        let this = |notice: &Notice, words: &str| notice.kind == Kind::Trouble && notice.text == words.trim();
        if self.list.iter().any(|notice| this(notice, &now)) {
            self.list.retain(|notice| !this(notice, &text));
        } else if let Some(notice) = self.list.iter_mut().find(|notice| this(notice, &text)) {
            notice.text = now;
        }
    }

    /// A warning that is over (an assistant's full control, taken back): its entry, the one
    /// with these words, leaves the list, so nothing there says what is no longer so.
    pub fn withdraw_warning(&mut self, text: &str) {
        let text = crate::applog::plain_paths(text).into_owned();
        self.list.retain(|notice| !(notice.kind == Kind::Warning && notice.text == text.trim()));
    }

    /// Something about security, in the list like any other, but kept from a remote page's
    /// `notices seen` and `notices clear` until the operator has seen it in the app.
    pub fn secure(&mut self, kind: Kind, text: impl Into<String>) {
        let text = crate::applog::plain_paths(&text.into()).into_owned();
        self.push(kind, text.clone(), None, Vec::new());
        if let Some(notice) = self.list.iter_mut().find(|notice| notice.kind == kind && notice.text == text.trim()) {
            notice.secure = true;
        }
    }

    /// How a piece of work went: information when it went well, trouble when it didn't.
    pub fn outcome(&mut self, result: Result<String, String>) {
        match result {
            Ok(said) => self.info(said),
            Err(problem) => self.trouble(problem),
        }
    }

    /// Says how an import went, with See Songs and Undo where it has a report, See Songs where several
    /// `songs` came in, and the original layout available if songs were paired. `logged`: what the log
    /// says in place of words that name songs. The notice, if there is a new one ([`Notices::can_undo`]).
    pub fn imported(
        &mut self,
        kind: Kind,
        text: String,
        versions: &[crate::load::WrittenVersion],
        report: Option<Uuid>,
        songs: Vec<(Uuid, String)>,
        logged: Option<&str>,
    ) -> Option<u64> {
        let came = CameIn { report, songs, ..CameIn::default() };
        let paired = match versions {
            [] => {
                let id = self.next + 1;
                let keys = came.keys();
                let about = (!keys.is_empty()).then_some(Waiting::Playlist(id));
                self.push_entry(kind, text, about, keys, true, logged);
                return self.keep_came(id, came);
            }
            [one] => {
                tf("notices.import.paired_one", "Imported in two languages: {title}", &[("title", &one.imported.title)])
            }
            many => tf(
                "notices.import.paired_many",
                "Imported in two languages: {count}",
                &[("count", &crate::i18n::count(many.len() as u64))],
            ),
        };
        self.offer_as_written(kind, format!("{text}\n{paired}"), versions.to_vec(), came, logged)
    }

    pub fn retry_as_written(&mut self, version: crate::load::WrittenVersion) {
        let text = tf(
            "notices.import.on_screen",
            "{title} is on screen. Take it off, then press Import as written again.",
            &[("title", &version.imported.title)],
        );
        self.offer_as_written(Kind::Trouble, text, vec![version], CameIn::default(), None);
    }

    fn offer_as_written(
        &mut self,
        kind: Kind,
        text: String,
        versions: Vec<crate::load::WrittenVersion>,
        came: CameIn,
        logged: Option<&str>,
    ) -> Option<u64> {
        let id = self.next + 1;
        let action =
            Action { id: AS_WRITTEN.to_owned(), label: t("notices.import.as_written", "Import as written").to_owned() };
        let mut keys = came.keys();
        keys.push(action);
        self.push_entry(kind, text, Some(Waiting::AsWritten(id)), keys, true, logged);
        self.written_versions.insert(id, versions);
        self.keep_came(id, came)
    }

    /// Keeps what a notice leads to; nothing when it wasn't put in the list, as one said already is.
    fn keep_came(&mut self, id: u64, came: CameIn) -> Option<u64> {
        self.list.iter().any(|notice| notice.id == id).then(|| {
            self.came.insert(id, came);
            id
        })
    }

    /// The import by hand a notice is about is this step of the app's history, and brought these new
    /// `songs`: Undo beside it takes them back.
    pub fn can_undo(&mut self, id: u64, step: u64, songs: Vec<WholeSong>) {
        let Some(notice) = self.list.iter_mut().find(|notice| notice.id == id) else { return };
        let Some(came) = self.came.get_mut(&id) else { return };
        came.step = Some((step, songs));
        notice.about.get_or_insert(Waiting::Playlist(id));
        let after_songs = notice.actions.iter().position(|action| action.id == SEE_SONGS).map_or(0, |at| at + 1);
        notice.actions.insert(after_songs, take_back());
    }

    /// The step of the app's history a notice's Undo stands for.
    pub fn step_of(&self, id: u64) -> Option<u64> {
        self.came.get(&id)?.step.as_ref().map(|(step, _)| *step)
    }

    /// The new songs a notice's Undo takes back, as they came.
    pub fn brought(&self, id: u64) -> Option<&[WholeSong]> {
        self.came.get(&id)?.step.as_ref().map(|(_, songs)| songs.as_slice())
    }

    /// The history's last step is this one now: a notice whose step it isn't has no Undo any more, which
    /// would take back something else. Whether a key went.
    pub fn undo_is_at(&mut self, last: Option<u64>) -> bool {
        let mut gone = Vec::new();
        for (id, came) in &mut self.came {
            if came.step.as_ref().is_some_and(|(step, _)| Some(*step) != last) {
                came.step = None;
                gone.push(*id);
            }
        }
        gone.iter().for_each(|id| self.key_used(*id, TAKE_BACK));
        !gone.is_empty()
    }

    pub fn take_written_versions(&mut self, id: u64) -> Vec<crate::load::WrittenVersion> {
        // Keep the import's outcome in the list, with its other keys, and remove its used button.
        self.key_used(id, AS_WRITTEN);
        self.written_versions.remove(&id).unwrap_or_default()
    }

    /// Says how a file came in as slides, or why there are no pictures of it yet, with a key that
    /// brings it in as pictures.
    pub fn offer_pictures(&mut self, kind: Kind, text: String, slides: CameAsSlides) {
        let id = self.next + 1;
        let label = crate::as_pictures::key_words().to_owned();
        let key = Action { id: AS_PICTURES.to_owned(), label };
        self.push(kind, text, Some(Waiting::AsPictures(id)), vec![key]);
        self.as_slides.insert(id, slides);
    }

    /// The key for pictures was pressed: gives what they are of. The key goes, and what the notice
    /// says stays.
    pub fn pictures_key_used(&mut self, id: u64) -> Option<CameAsSlides> {
        self.key_used(id, AS_PICTURES);
        self.as_slides.remove(&id)
    }

    fn drop_cleared_versions(&mut self) {
        self.written_versions.retain(|id, _| self.list.iter().any(|notice| notice.id == *id));
        self.as_slides.retain(|id, _| self.list.iter().any(|notice| notice.id == *id));
        self.came.retain(|id, _| self.list.iter().any(|notice| notice.id == *id));
        self.saved.retain(|id, _| self.list.iter().any(|notice| notice.id == *id));
    }

    /// What is said of a song pack while it is on its way (it is being opened, its songs are being
    /// copied) is true only so long: these words go from the list when it has come that far
    /// ([`Notices::came_that_far`]).
    pub fn under_way(&mut self, job: u64, words: &str) {
        self.packs_said.push((job, crate::applog::plain_paths(words.trim()).into_owned()));
    }

    /// Whether a song pack is on its way.
    pub fn pack_under_way(&self) -> bool {
        !self.packs_said.is_empty()
    }

    /// A song pack is ready, in, or given up: what was said of it on its way goes, unless another of
    /// the same name is still there. Said among other words (of songs imported with it), those stay.
    pub fn came_that_far(&mut self, job: u64) {
        let (gone, stay): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.packs_said).into_iter().partition(|said| said.0 == job);
        self.packs_said = stay;
        for (_, words) in gone {
            if self.packs_said.iter().any(|(_, others)| *others == words) {
                continue;
            }
            for notice in
                self.list.iter_mut().filter(|notice| notice.kind == Kind::Info && notice.text.contains(&words))
            {
                let around = notice.text.split(words.as_str()).map(str::trim).filter(|part| !part.is_empty());
                notice.text = around.collect::<Vec<_>>().join(" ");
            }
            self.list.retain(|notice| !notice.text.is_empty());
        }
    }

    /// Says that songs are in: with Go to It for the playlist that came, and, with the import's report,
    /// See Songs and Undo.
    pub fn came_in(&mut self, text: String, playlist: Option<String>, report: Option<Uuid>) {
        let mut keys = Vec::new();
        if playlist.is_some() {
            keys.push(Action { id: GO_TO.to_owned(), label: t("pack.go_to", "Go to It").to_owned() });
        }
        if report.is_some() {
            keys.extend(about_an_import());
        }
        self.about_songs_in(text, CameIn { playlist, report, ..CameIn::default() }, keys);
    }

    /// Says how an import was taken back. Where some of its songs `stayed` (its report), See Songs tells
    /// which, and why. `logged`: what the log says, without the import's name.
    pub fn taken_back(&mut self, said: Result<String, String>, stayed: Option<Uuid>, logged: &str) {
        let text = match said {
            Ok(text) => text,
            Err(problem) => {
                self.trouble_logged_as(problem, logged);
                return;
            }
        };
        let id = self.next + 1;
        let (about, keys) = match stayed {
            Some(_) => (Some(Waiting::Playlist(id)), vec![see_songs()]),
            None => (None, Vec::new()),
        };
        self.push_entry(Kind::Info, text, about, keys, true, Some(logged));
        if stayed.is_some() {
            self.came.insert(id, CameIn { report: stayed, ..CameIn::default() });
        }
    }

    /// Says how an import by hand was taken back, naming the songs that stay; several can be seen with why.
    pub fn taken_back_by_hand(&mut self, went: &Went) {
        let songs: Vec<_> = went.stayed.iter().map(|song| (song.id, song.title.clone())).collect();
        let came = CameIn { songs, stayed: went.stayed.clone(), ..CameIn::default() };
        let (id, keys) = (self.next + 1, came.keys());
        let about = (!keys.is_empty()).then_some(Waiting::Playlist(id));
        self.push_entry(Kind::Info, went.words_naming(), about, keys, true, Some(&went.words()));
        self.keep_came(id, came);
    }

    /// Says that a song pack was saved, with a key that shows the file.
    pub fn pack_saved(&mut self, text: String, file: std::path::PathBuf) {
        let id = self.next + 1;
        let key = Action { id: SHOW_FILE.to_owned(), label: crate::file_window::label().to_owned() };
        self.push(Kind::Info, text, Some(Waiting::SavedFile(id)), vec![key]);
        self.saved.insert(id, file);
    }

    /// The file the notice's key shows.
    pub fn saved_file(&self, id: u64) -> Option<&std::path::Path> {
        self.saved.get(&id).map(std::path::PathBuf::as_path)
    }

    fn about_songs_in(&mut self, text: String, came: CameIn, keys: Vec<Action>) {
        let id = self.next + 1;
        let about = (!keys.is_empty()).then_some(Waiting::Playlist(id));
        self.push(Kind::Info, text, about, keys);
        self.came.insert(id, came);
    }

    /// The report of the import a notice is about.
    pub fn import_in(&self, id: u64) -> Option<Uuid> {
        self.came.get(&id)?.report
    }

    /// What a notice says, the songs it has See Songs for, where the import has no report, and those of
    /// them that stayed as it was taken back.
    pub fn songs_of(&self, id: u64) -> Option<SongsOf<'_>> {
        let notice = self.list.iter().find(|notice| notice.id == id)?;
        let came = self.came.get(&id)?;
        Some((notice.text.clone(), &came.songs, &came.stayed))
    }

    /// The playlist a notice's Go to It opens. What the notice says stays, and its other keys; that one
    /// goes.
    pub fn take_playlist_in(&mut self, id: u64) -> Option<String> {
        self.key_used(id, GO_TO);
        self.came.get_mut(&id)?.playlist.take()
    }

    /// Takes a key that was pressed off its notice.
    fn key_used(&mut self, id: u64, key: &str) {
        if let Some(notice) = self.list.iter_mut().find(|notice| notice.id == id) {
            notice.actions.retain(|action| action.id != key);
            if notice.actions.is_empty() {
                notice.about = None;
            }
        }
    }

    /// The import a notice is about is being taken back: the notice goes.
    pub fn going_back(&mut self, id: u64) {
        self.settle(Waiting::Playlist(id));
        self.settle(Waiting::AsWritten(id));
    }

    /// A song pack waits for an answer: it can be given here, or in its window, which Choose
    /// Songs… opens. `rest`: part of it is damaged, and it is the rest that can come in.
    pub fn ask_about_pack(&mut self, job: u64, text: String, rest: bool) {
        let bring = if rest { t("pack.in.bring_rest", "Bring In the Rest") } else { t("pack.in.bring", "Bring It In") };
        let actions = vec![
            Action { id: BRING_IN.to_owned(), label: bring.to_owned() },
            Action { id: LOOK.to_owned(), label: t("settings.find.choose_songs", "Choose Songs\u{2026}").to_owned() },
            Action { id: LEAVE_OUT.to_owned(), label: t("dialogs.new_song.cancel", "Cancel").to_owned() },
        ];
        self.push(Kind::Question, text, Some(Waiting::Pack(job)), actions);
    }

    /// Asks whether to take a file's version of something changed outside SoftPresenter
    /// (Reload) or to write SoftPresenter's over it (Keep mine). It waits at the head of the
    /// list, and the button stays amber, until answered; it never opens the list. Asked once
    /// however often it comes up.
    pub fn ask(&mut self, about: Waiting, text: impl Into<String>) {
        if self.asks_about(about) {
            return;
        }
        let actions = vec![
            Action { id: RELOAD.to_owned(), label: t("notices.ask.reload", "Reload").to_owned() },
            Action { id: KEEP_MINE.to_owned(), label: t("notices.ask.keep_mine", "Keep mine").to_owned() },
        ];
        self.push(Kind::Question, text.into(), Some(about), actions);
    }

    /// Asks whether a device may show its screen (Allow, Don't Allow). It waits at the head of
    /// the list, and the button stays amber, until answered or until the device gives up; it is
    /// in the operator's window only, never on a screen.
    pub fn ask_to_show(&mut self, device: u64, text: impl Into<String>) {
        let about = Waiting::Mirror(device);
        if self.asks_about(about) {
            return;
        }
        let actions = vec![
            Action { id: ALLOW.to_owned(), label: t("notices.ask.allow", "Allow").to_owned() },
            Action { id: DONT_ALLOW.to_owned(), label: t("notices.ask.dont_allow", "Don\u{2019}t Allow").to_owned() },
        ];
        self.push(Kind::Question, text.into(), Some(about), actions);
    }

    /// Says whether an AirPlay box is on the screens, where a device let in would show at once:
    /// told in the window with its question. `true` when that changes what a question says.
    pub fn mirror_shows_at_once(&mut self, at_once: bool) -> bool {
        std::mem::replace(&mut self.mirror_at_once, at_once) != at_once
            && self.list.iter().any(|notice| matches!(notice.about, Some(Waiting::Mirror(_))))
    }

    /// An entry's words as the window shows them. (The remote page has its own line for the box.)
    fn words(&self, notice: &Notice) -> String {
        if self.mirror_at_once && matches!(notice.about, Some(Waiting::Mirror(_))) {
            format!("{} {}", notice.text, crate::mirror::at_once())
        } else {
            notice.text.clone()
        }
    }

    /// Asks whether an AI assistant's command may go on (Allow, Don't Allow): one that can't be
    /// undone, or a change to the screens while Live lock is on (`number`, its question's,
    /// `mcp::confirm`). It waits at the head of the list until answered, ended or out of time.
    pub fn ask_for_agent(&mut self, number: u64, text: impl Into<String>) {
        let about = Waiting::Agent(number);
        if self.asks_about(about) {
            return;
        }
        let actions = vec![
            Action { id: AGENT_ALLOW.to_owned(), label: t("notices.ask.allow", "Allow").to_owned() },
            Action { id: AGENT_DENY.to_owned(), label: t("notices.ask.dont_allow", "Don\u{2019}t Allow").to_owned() },
        ];
        self.push(Kind::Question, text.into(), Some(about), actions);
    }

    /// Says, once, that anonymous reports are on, with Turn off beside it (and Keep on). It
    /// waits at the head of the list until answered.
    pub fn ask_reports(&mut self, text: impl Into<String>) {
        let about = Waiting::Reports;
        if self.asks_about(about) {
            return;
        }
        let actions = vec![
            Action { id: REPORTS_OFF.to_owned(), label: t("reports.turn_off", "Turn off").to_owned() },
            Action { id: KEEP_REPORTS.to_owned(), label: t("reports.keep_on", "Keep on").to_owned() },
        ];
        self.push(Kind::Question, text.into(), Some(about), actions);
    }

    /// Asks whether the many pictures and videos added from a drive are copied into the library.
    pub fn ask_to_copy(&mut self, text: String) {
        let actions = vec![
            Action { id: COPY_THEM.to_owned(), label: t("notices.ask.copy", "Copy").to_owned() },
            Action { id: LEAVE_THEM.to_owned(), label: t("notices.ask.leave_there", "Leave Them There").to_owned() },
        ];
        self.push(Kind::Question, text, Some(Waiting::Copies), actions);
    }

    /// Asks whether songs dropped on a playlist, held back (`drop`, the drop's number), go into
    /// it (Add) or stay in the library only (Library Only). It waits at the head of the list
    /// until answered; asked again for the same drop (more of its songs came), it says the new
    /// words in place of the old.
    pub fn ask_to_add(&mut self, drop: u64, text: impl Into<String>) {
        let about = Waiting::Drop(drop);
        self.settle(about);
        let actions = vec![
            Action { id: ADD_DROPPED.to_owned(), label: t("notices.ask.add", "Add").to_owned() },
            Action { id: LIBRARY_ONLY.to_owned(), label: t("notices.ask.library_only", "Library Only").to_owned() },
        ];
        self.push(Kind::Question, text.into(), Some(about), actions);
    }

    /// Says that songs are still being read (`id`, the work's number), with a Stop. A page is told
    /// without the button.
    pub(crate) fn import_takes_long(&mut self, id: u64, text: String) {
        let about = Waiting::Import(id);
        let stop = Action { id: STOP_IMPORT.to_owned(), label: t("notices.import.stop", "Stop").to_owned() };
        self.push(Kind::Warning, text.clone(), Some(about), vec![stop]);
        if let Some(notice) = self.list.iter_mut().find(|notice| notice.about == Some(about)) {
            notice.away = Some(text);
        }
    }

    /// Says that the screens are drawn in software, with the way to what to do about it. A page
    /// is told without the keys, which are for whoever is at the computer.
    pub(crate) fn slow_screens(&mut self) {
        let text = t(
            "notices.slow_screens",
            "Slides may come up late: SoftPresenter isn't using this computer's graphics. Update its graphics driver. Settings › Screens says how.",
        );
        let settings = t("notices.slow_screens.settings", "Open Settings");
        let not_again = t("notices.slow_screens.not_again", "Don\u{2019}t Show Again");
        let actions = vec![
            Action { id: SCREENS_SETTINGS.to_owned(), label: settings.to_owned() },
            Action { id: NOT_AGAIN.to_owned(), label: not_again.to_owned() },
        ];
        let about = Waiting::SlowScreens;
        self.push(Kind::Warning, text.to_owned(), Some(about), actions);
        if let Some(notice) = self.list.iter_mut().find(|notice| notice.about == Some(about)) {
            notice.away = Some(text.to_owned());
        }
    }

    /// The one notice that no camera can be used: its words and buttons as they are now, put in
    /// the list when `raise` (seen before, it is new again), else only kept up to date. `away`
    /// is what a page is told in their place.
    pub(crate) fn about_camera(&mut self, raise: bool, text: String, away: &str, actions: Vec<Action>) {
        let about = Some(Waiting::Camera);
        if !self.list.iter().any(|notice| notice.about == about) {
            if !raise {
                return;
            }
            self.push(Kind::Trouble, text.clone(), about, Vec::new());
        }
        let Some(notice) = self.list.iter_mut().find(|notice| notice.about == about) else { return };
        notice.seen &= !raise;
        notice.text = text;
        notice.actions = actions;
        notice.away = Some(away.to_owned());
    }

    /// Whether a question about this waits for an answer.
    pub fn asks_about(&self, about: Waiting) -> bool {
        self.list.iter().any(|notice| notice.about == Some(about))
    }

    /// The question about this goes, with nothing said (it was settled some other way, or its
    /// answer is said by whoever carried it out).
    pub fn settle(&mut self, about: Waiting) {
        self.list.retain(|notice| notice.about != Some(about));
    }

    /// What the questions are about, after the things they name have moved (a theme before
    /// them deleted, say).
    pub fn renumber(&mut self, moved: impl Fn(Waiting) -> Waiting) {
        for notice in &mut self.list {
            notice.about = notice.about.map(&moved);
        }
    }

    /// What an answer to an entry asks for: the thing it is about, and true for Reload (or
    /// Allow, Keep on, Add). `None` when there is no such question or answer.
    pub fn answer(&self, id: u64, action: &str) -> Option<(Waiting, bool)> {
        let notice = self.list.iter().find(|notice| notice.id == id)?;
        let about = match notice.about? {
            Waiting::Pack(job) if action == LOOK => Waiting::LookInPack(job),
            Waiting::Playlist(id) | Waiting::AsWritten(id) if action == SEE_SONGS => Waiting::SeeSongs(id),
            Waiting::Playlist(id) | Waiting::AsWritten(id) if action == TAKE_BACK => Waiting::TakeBack(id),
            about => about,
        };
        notice.actions.iter().any(|offered| offered.id == action).then_some((
            about,
            action == RELOAD
                || action == ALLOW
                || action == KEEP_REPORTS
                || action == ADD_DROPPED
                || action == COPY_THEM
                || action == AS_WRITTEN
                || action == AS_PICTURES
                || action == BRING_IN
                || action == GO_TO
                || action == SEE_SONGS
                || action == TAKE_BACK
                || action == SHOW_FILE
                || action == SCREENS_SETTINGS
                || action == LOOK
                || action == AGENT_ALLOW,
        ))
    }

    /// Why nothing happened ("Look a passage up first."), said at the place of action for a
    /// moment and never kept: under what was clicked, or under the preview's readout when it was
    /// a key. Better still is a control greyed so nothing is refused.
    pub fn refuse(&mut self, text: impl Into<String>) {
        let text = text.into();
        let text = crate::applog::plain_paths(&text).into_owned();
        crate::applog::event("refused", &text);
        self.said += 1;
        self.last_said = Some(text.clone());
        self.cue = Some(Cue { text, since: None, under: None });
    }

    /// The words of the refusal showing now, if one is.
    #[cfg(test)]
    pub fn refused(&self) -> Option<&str> {
        self.cue.as_ref().map(|cue| cue.text.as_str())
    }

    /// The refusal showing now, let go of (for tests).
    #[cfg(test)]
    pub fn take_refused(&mut self) -> Option<String> {
        self.cue.take().map(|cue| cue.text)
    }

    /// The newest entry's words, not a question's.
    #[cfg(test)]
    pub fn newest(&self) -> Option<&str> {
        self.list.iter().find(|notice| notice.kind != Kind::Question).map(|notice| notice.text.as_str())
    }

    /// The newest entry, not a question, taken out of the list (for tests).
    #[cfg(test)]
    pub fn take_newest(&mut self) -> Option<String> {
        let at = self.list.iter().position(|notice| notice.kind != Kind::Question)?;
        Some(self.list.remove(at).text)
    }

    /// What the window shows of them now. The loop compares it at each pass with what was last
    /// drawn (`main.rs`), so a notice raised or taken back anywhere shows at once, whoever raised
    /// it and whether or not they asked for a drawing.
    pub fn shown(&self) -> Shown {
        Shown {
            newest: self.next,
            entries: self.list.len(),
            seen: self.list.iter().filter(|notice| notice.seen).count(),
            refusal_waits: self.cue.as_ref().is_some_and(|cue| cue.since.is_none()),
        }
    }

    /// A mark to ask [`Notices::said_since`] about later.
    pub fn mark(&self) -> u64 {
        self.said
    }

    /// The last thing said (an entry or a refusal) since `mark`, if anything was.
    pub fn said_since(&self, mark: u64) -> Option<&str> {
        (self.said > mark).then_some(self.last_said.as_deref()).flatten()
    }

    /// Clear All: the list empties, except for questions, which stay until answered.
    pub fn clear_all(&mut self) {
        self.list.retain(|notice| notice.kind == Kind::Question);
        self.drop_cleared_versions();
    }

    /// What a remote page's `notices clear` does: as Clear All, but what is about security stays
    /// until the operator has seen it in the app.
    pub fn clear_all_for_page(&mut self) {
        self.list.retain(|notice| notice.kind == Kind::Question || (notice.secure && !notice.seen));
        self.drop_cleared_versions();
    }

    /// What a remote page's `notices seen` does: as closing the list, but what is about security
    /// is left unseen.
    pub fn mark_seen_for_page(&mut self) {
        for notice in &mut self.list {
            notice.seen = notice.seen || (notice.kind != Kind::Question && !notice.secure);
        }
    }

    /// Whether Clear All has anything to take away.
    pub fn clearable(&self) -> bool {
        self.list.iter().any(|notice| notice.kind != Kind::Question)
    }

    /// Everything in the list has been seen (it was closed).
    pub fn mark_seen(&mut self) {
        for notice in &mut self.list {
            notice.seen = notice.kind != Kind::Question;
        }
    }

    /// The entries as the list shows them: questions first, then the rest, newest first.
    pub fn entries(&self) -> impl Iterator<Item = &Notice> {
        let questions = self.list.iter().filter(|notice| notice.kind == Kind::Question);
        questions.chain(self.list.iter().filter(|notice| notice.kind != Kind::Question))
    }

    /// The whole list as it is shown, to send as it is (to a web page, say).
    pub fn to_vec(&self) -> Vec<Notice> {
        self.entries().cloned().collect()
    }

    /// What the NOTICES key's lamp says now: the most pressing of what is waiting.
    pub fn look(&self) -> Look {
        let unseen = |kind: Kind| self.list.iter().filter(|notice| !notice.seen && notice.kind == kind).count();
        let questions = self.list.iter().filter(|notice| notice.kind == Kind::Question).count();
        let (trouble, warnings) = (unseen(Kind::Trouble), unseen(Kind::Warning));
        let need_a_look = questions + trouble + warnings;
        if trouble > 0 {
            Look::Trouble(need_a_look)
        } else if warnings > 0 {
            Look::Warning(need_a_look)
        } else if questions > 0 {
            Look::Question
        } else if unseen(Kind::Update) > 0 {
            Look::Update
        } else if unseen(Kind::Info) > 0 {
            Look::New
        } else {
            Look::Quiet
        }
    }

    /// Puts an entry at the head of the list. The same words as an entry not yet seen add
    /// nothing (so something said again and again, as a file that can't be opened may be, is one
    /// entry and one line in the log); seen, they come back as new, at the head. Past [`KEPT`],
    /// the oldest go (never a question).
    fn push(&mut self, kind: Kind, text: String, about: Option<Waiting>, actions: Vec<Action>) {
        self.push_entry(kind, text, about, actions, true, None);
    }

    fn push_entry(
        &mut self,
        kind: Kind,
        text: String,
        about: Option<Waiting>,
        actions: Vec<Action>,
        deduplicate: bool,
        logged: Option<&str>,
    ) {
        let text = crate::applog::plain_paths(text.trim()).into_owned();
        if text.is_empty() {
            return;
        }
        let time = crate::when::unix_now();
        self.said += 1;
        self.last_said = Some(text.clone());
        if deduplicate
            && kind != Kind::Question
            && about.is_none()
            && let Some(at) =
                self.list.iter().position(|notice| notice.about.is_none() && notice.kind == kind && notice.text == text)
        {
            if !self.list[at].seen {
                return;
            }
            self.list.remove(at);
        }
        crate::applog::event(if kind == Kind::Question { "question" } else { "notice" }, logged.unwrap_or(&text));
        // A warning counts with trouble there, as it did when it was said as trouble.
        crate::reports::stats::notice(matches!(kind, Kind::Trouble | Kind::Warning));
        self.next += 1;
        crate::showstate::emit("notice.added", serde_json::json!({"id": self.next, "kind": kind, "text": text}));
        self.list.insert(
            0,
            Notice {
                id: self.next,
                kind,
                text,
                time,
                seen: false,
                actions,
                names: Vec::new(),
                about,
                secure: false,
                away: None,
            },
        );
        let mut kept = 0;
        self.list.retain(|notice| {
            // (That the screens are slow stays too: gone from the list, it counts as closed.)
            if notice.kind == Kind::Question || notice.about == Some(Waiting::SlowScreens) {
                return true;
            }
            kept += 1;
            kept <= KEPT
        });
        self.drop_cleared_versions();
    }
}

/// How long a service the app keeps asking (VoxLive's screens, TimelyChurch's services) may stay
/// out of reach before the notices say so: a network that drops for a moment (a Wi-Fi change, a
/// move between networks) is nothing to tell the operator about.
pub const OUTAGE_GRACE: Duration = Duration::from_secs(120);

/// A gap between two failed answers longer than this (and than twice the time between asks)
/// starts an outage's clock again from the later one: the computer slept between them, and the
/// one before says nothing of how long the service has been out of reach.
pub const OUTAGE_GAP: Duration = Duration::from_secs(5 * 60);

/// What was last heard from a service the app keeps asking, for [`Outage::follow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It couldn't be reached, or answered with a problem: its last failed answer came then.
    Failed(Instant),
    /// It answered, or refused what it was given, or it isn't asked any more (disconnected): an
    /// outage is over.
    Ended,
    /// Nothing to go by yet (a new key or code being tried): an outage stands as it is.
    Nothing,
}

/// What the notices say of a service the app keeps asking while it can't be reached. Its card in
/// Settings says so at once; the notices say it once an outage (from its first failed answer
/// until it answers or refuses, or is disconnected): when a failed answer comes
/// [`OUTAGE_GRACE`] or more after the first, or at once while what the service does is on screen.
/// When the outage ends, the entry goes.
#[derive(Debug)]
pub struct Outage {
    /// When this outage's clock started: its first failed answer, or the first after a gap.
    since: Option<Instant>,
    /// When its last failed answer came.
    last: Option<Instant>,
    /// A longer gap between failed answers starts the clock again.
    gap: Duration,
    /// The entry said for this outage, once it has been: its words, to take it away by.
    said: Option<String>,
}

impl Outage {
    /// For a service asked every `every` while it fails.
    pub fn asked_every(every: Duration) -> Outage {
        Outage { since: None, last: None, gap: OUTAGE_GAP.max(every * 2), said: None }
    }

    /// Follows the service, each time the app wakes: `heard` is what was last heard from it;
    /// `in_use` is true while what it does is on screen; `words` are the entry's. True when the
    /// list changed.
    pub fn follow(
        &mut self,
        heard: Heard,
        in_use: bool,
        words: impl FnOnce() -> String,
        notices: &mut Notices,
    ) -> bool {
        let at = match heard {
            Heard::Failed(at) => at,
            Heard::Nothing => return false,
            Heard::Ended => {
                self.since = None;
                self.last = None;
                let said = self.said.take();
                if let Some(said) = &said {
                    notices.withdraw(said);
                }
                return said.is_some();
            }
        };
        let slept = self.last.is_some_and(|last| at.saturating_duration_since(last) > self.gap);
        if self.since.is_none() || slept {
            self.since = Some(at);
        }
        self.last = Some(at);
        let since = self.since.unwrap_or(at);
        if self.said.is_some() || !(in_use || at.saturating_duration_since(since) >= OUTAGE_GRACE) {
            return false;
        }
        let words = words();
        notices.trouble(words.clone());
        self.said = Some(words);
        true
    }
}

/// What a service's card and the notices say while the app can't reach it and keeps asking. Why
/// (a lookup that failed, a timeout) goes in the log only.
pub fn unreachable(service: &str) -> String {
    crate::i18n::tf(
        "notices.unreachable",
        "{service} can't be reached. SoftPresenter keeps trying. Check this computer's internet connection.",
        &[("service", service)],
    )
}

/// What the window says when something the operator asked of a service (saving, connecting)
/// couldn't reach it. Why goes in the log only.
pub fn unreachable_try_again(service: &str) -> String {
    crate::i18n::tf(
        "notices.unreachable_try_again",
        "{service} can't be reached. Check this computer's internet connection and try again.",
        &[("service", service)],
    )
}

/// When a notice was said, for the list: hours and minutes on the window's clock (12-hour or
/// 24-hour as the computer is set).
pub fn time_of_day(time: i64, form: &crate::clock::TimeForm) -> String {
    let Some(local) = crate::when::local_at(time) else { return String::new() };
    let [hour, minute, _] = crate::when::hms(local.time());
    form.hours_minutes(hour, minute)
}

/// Why a file couldn't be written, for the end of a notice: the usual reasons in plain words in
/// the language set (a full disk, a place SoftPresenter may not write in, a disk that can only be
/// read, a file another program has open), and any other as the system gives it, without the
/// error's number ("(os error 32)"), which the log keeps.
pub fn write_problem(error: &std::io::Error) -> String {
    use std::io::ErrorKind;
    // Windows' "The process cannot access the file because it is being used by another process"
    // (32) and "another process has locked a portion of the file" (33).
    let in_use = cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33));
    match error.kind() {
        _ if in_use => t("notices.reason.in_use", "another program has the file open").to_owned(),
        ErrorKind::ResourceBusy => t("notices.reason.in_use", "another program has the file open").to_owned(),
        ErrorKind::StorageFull => t("notices.reason.disk_full", "the disk is full").to_owned(),
        ErrorKind::PermissionDenied => {
            t("notices.reason.not_allowed", "SoftPresenter isn't allowed to write there").to_owned()
        }
        ErrorKind::ReadOnlyFilesystem => t("notices.reason.read_only", "the disk can only be read").to_owned(),
        _ => without_error_number(&error.to_string()).to_owned(),
    }
}

/// A system's error sentence without the number Rust adds at its end: "Access is denied." for
/// "Access is denied. (os error 5)".
fn without_error_number(said: &str) -> &str {
    match said.rfind(" (os error ") {
        Some(at) if said.ends_with(')') => said[..at].trim_end(),
        _ => said,
    }
}

/// The key's parts: the room at its left, its lamp, the room between its parts, and the room
/// at its right.
const KEY_LEFT: f32 = 11.0;
const KEY_LAMP: f32 = 7.0;
const KEY_BETWEEN: f32 = 8.0;
const KEY_RIGHT: f32 = 12.0;

/// The face of the key's name and its number: as large on the screen in a window drawn
/// smaller as the names on the keys beside it (`small_window::key_text`).
fn key_font(ui: &egui::Ui) -> egui::FontId {
    crate::studio::fixed_bold(crate::small_window::key_text(ui.ctx(), 11.0))
}

/// The key's name, as it is set: capitals in the fixed-width face.
fn key_name(ui: &egui::Ui, ink: Color32) -> std::sync::Arc<egui::Galley> {
    let name = t("notices.title", "Notices").to_uppercase();
    crate::studio::spaced(ui, &name, key_font(ui), ink, 0.66)
}

/// The room kept after the name for the number: two figures' worth, always, so the key never
/// changes width.
fn key_count_room(ui: &egui::Ui) -> f32 {
    crate::studio::spaced(ui, "00", key_font(ui), TEXT, 0.0).size().x
}

/// How wide the NOTICES key is in the language set: the same whatever it shows.
pub fn key_width(ui: &egui::Ui) -> f32 {
    KEY_LEFT + KEY_LAMP + KEY_BETWEEN + key_name(ui, TEXT).size().x + KEY_BETWEEN + key_count_room(ui) + KEY_RIGHT
}

/// How wide the list is, and how tall it grows before it scrolls.
const LIST_WIDE: f32 = 380.0;
const LIST_HIGH: f32 = 460.0;
/// The list's own grey, a step above the columns.
const LIST_FILL: Color32 = Color32::from_rgb(0x1f, 0x1f, 0x1f);
/// The line between two entries.
const ROW_LINE: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
/// The amber mixed 9% into the list's grey (a question's row).
const AMBER_ROW: Color32 = Color32::from_rgb(0x33, 0x2e, 0x1c);
/// The dark words on amber, and the grey of an information mark.
const ON_AMBER: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
const INFO_MARK: Color32 = Color32::from_rgb(0x5a, 0x5a, 0x56);

/// The status button's id.
pub fn button_id() -> egui::Id {
    egui::Id::unique("notices button")
}

/// The list's id: it is a pop-up kept open in egui's memory, so Escape closes it (and only it)
/// as it closes any pop-up, before it can clear the screens.
pub fn list_id() -> egui::Id {
    button_id().with("list")
}

/// Whether the list is open.
pub fn list_open(ctx: &egui::Context) -> bool {
    egui::Popup::is_id_open(ctx, list_id())
}

/// Opens the list, where the operator asked for something and only the list says why it wasn't done
/// (a quit that was stopped).
pub fn open_list(ctx: &egui::Context) {
    egui::Popup::open_id(ctx, list_id());
}

/// The NOTICES key in the top bar, in `rect` ([`key_width`] wide, as tall as the bar's pieces), and the list it
/// opens under it. A named key with a lamp: dark with nothing new, white with something new
/// to read, blue with an update, amber with a warning or a question, red when something went
/// wrong. With red, amber or blue the key's face takes a faint tint and inner glow of that
/// colour, and a number (or ?) in that colour follows the name; the number's room is always
/// kept, so the key never changes width. Drawn with the painter only, it takes no room in any
/// layout. Closing the list (the key again, a click elsewhere, or Escape) marks everything
/// seen.
pub fn button(ui: &mut egui::Ui, state: &mut crate::home::HomeState, rect: Rect, form: &crate::clock::TimeForm) {
    let response = ui.interact(rect, button_id(), Sense::click());
    // Testing aid: SOFTPRESENTER_CAPTURE_NOTICES=1 keeps the list open once there is a notice, for
    // a capture.
    if !state.notices.list.is_empty() && crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_NOTICES").is_some() {
        open_list(ui.ctx());
    }
    // Escape closes the list, and it is taken here, so nothing drawn after (the playlist
    // chooser, the Reflow editor) closes on the same press.
    if list_open(ui.ctx()) && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        egui::Popup::close_id(ui.ctx(), list_id());
    }
    let open = list_open(ui.ctx());
    let look = state.notices.look();
    // The lamp lights and dies away as every lamp does, and the tint of the face with it. What
    // is new to read lights the lamp alone: white is not a colour the face takes.
    let lit = look.lamp();
    let tinted = lit.filter(|_| look != Look::New);
    let tint_id = button_id().with("tint");
    let amount = kit::lit_amount(ui.ctx(), tint_id, tinted.is_some(), kit::Pace::Lamp);
    if let Some(colour) = tinted {
        ui.data_mut(|data| data.insert_temp(tint_id, colour));
    }
    let tint = ui.data(|data| data.get_temp::<Color32>(tint_id)).map(|colour| (colour, 0.09, amount));
    let (hovered, down) = (response.hovered(), response.is_pointer_button_down_on());
    kit::paint_bar_key(ui.painter(), rect, 9.0, open, tint, hovered, down);
    let y = rect.center().y;
    let lamp_at = pos2(rect.min.x + KEY_LEFT + KEY_LAMP / 2.0, y);
    kit::lamp(ui, lamp_at, KEY_LAMP, button_id().with("lamp"), lit, kit::Pace::Lamp);
    let ink = if open || hovered || lit.is_some() { TEXT } else { TEXT_DIM };
    let name = key_name(ui, ink);
    let name_at = pos2(lamp_at.x + KEY_LAMP / 2.0 + KEY_BETWEEN, y - name.size().y / 2.0);
    let name_ends = name_at.x + name.size().x;
    ui.painter().galley(name_at, name, ink);
    if let (Some(count), Some(colour)) = (look.count(), lit) {
        ui.painter().text(pos2(name_ends + KEY_BETWEEN, y), Align2::LEFT_CENTER, count, key_font(ui), colour);
    }
    let hint = match look {
        Look::Question => t("notices.button.question", "A question is waiting: click to answer it"),
        Look::Trouble(_) => t("notices.button.trouble", "Something went wrong: click to see"),
        Look::Warning(_) => t("dash.notices.warning", "A warning: click to see"),
        Look::Update => t("dash.notices.update", "An update is ready: click to see"),
        Look::New => t("notices.button.new", "New notices"),
        Look::Quiet => t("notices.title", "Notices"),
    };
    let response = if open { response } else { response.hint(hint) };
    let frame = egui::Frame::new()
        .fill(LIST_FILL)
        .corner_radius(14.0)
        .stroke(Stroke::new(1.0, LINE))
        .shadow(egui::Shadow { offset: [0, 24], blur: 60, spread: 0, color: Color32::from_black_alpha(150) });
    egui::Popup::from_toggle_button_response(&response)
        .id(list_id())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM)
        .gap(8.0)
        .width(LIST_WIDE)
        .frame(frame)
        .show(|ui| list(ui, state, form));
    let open = list_open(ui.ctx());
    if state.notices.was_open && !open {
        state.notices.mark_seen();
    }
    state.notices.was_open = open;
}

/// The list: "Notices" and Clear All, then every entry, questions first, then newest first,
/// each with its mark, its whole text, its time and its buttons.
fn list(ui: &mut egui::Ui, state: &mut crate::home::HomeState, form: &crate::clock::TimeForm) {
    ui.set_width(LIST_WIDE);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let (head, _) = ui.allocate_exact_size(vec2(LIST_WIDE, 46.0), Sense::hover());
    ui.painter().text(
        pos2(head.min.x + 14.0, head.center().y),
        Align2::LEFT_CENTER,
        t("notices.title", "Notices"),
        crate::studio::semibold(14.0),
        TEXT,
    );
    let font = FontId::proportional(12.0);
    let clear_all = t("notices.clear_all", "Clear All");
    let wide = crate::studio::flat_button_width(ui, &[clear_all], &font, 10.0);
    let clear = Rect::from_min_size(pos2(head.max.x - 14.0 - wide, head.center().y - 12.0), vec2(wide, 24.0));
    let clearable = state.notices.clearable();
    let flat = crate::studio::Flat::Plain;
    if crate::studio::flat_button(ui, clear, list_id().with("clear"), clear_all, font, flat, clearable)
        .hint(t("notices.clear_all.hint", "Empty the list (a question stays until it is answered)"))
        .clicked()
    {
        state.notices.clear_all();
    }
    ui.painter().hline(head.x_range(), head.max.y - 0.5, Stroke::new(1.0, LINE));
    let shown = |notice: &Notice| Notice { text: state.notices.words(notice), ..notice.clone() };
    let entries: Vec<Notice> = state.notices.entries().map(shown).collect();
    let mut answered = None;
    // (A popup gives its content the height it had last: without the least height, a list left open
    // stays as tall as it was and cuts off a longer notice.)
    let high = LIST_HIGH - head.height();
    let area = egui::ScrollArea::vertical().max_height(high).min_scrolled_height(high).auto_shrink([false, true]);
    area.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if entries.is_empty() {
            let words = t(
                "notices.empty",
                "Nothing to tell you. Trouble, questions, and what happens out of sight (added to another playlist, a file read or written) come here.",
            );
            let galley =
                ui.painter().layout(words.to_owned(), FontId::proportional(12.5), TEXT_FAINT, LIST_WIDE - 28.0);
            let (room, _) = ui.allocate_exact_size(vec2(LIST_WIDE, galley.size().y + 28.0), Sense::hover());
            ui.painter().galley(room.min + vec2(14.0, 14.0), galley, TEXT_FAINT);
        }
        for (place, notice) in entries.iter().enumerate() {
            if let Some(action) = row(ui, notice, place > 0, form) {
                answered = Some((notice.id, action));
            }
        }
        ui.add_space(4.0);
    });
    if let Some((id, action)) = answered {
        if action == keychain::RETRY {
            state.notices.keychain_asked = Some(id);
        } else if let Some(act) = crate::camera_access::Act::of(&action) {
            state.camera.press(act, &mut state.clear_all_asked);
        } else if let Some(choice) = state.notices.answer(id, &action) {
            if leads_away(&action) {
                egui::Popup::close_id(ui.ctx(), list_id());
            }
            state.waiting_choice = Some(choice);
        }
    }
}

/// Whether a notice's key opens something in the window (a window over the page, or a playlist in the
/// left column): the list then closes, as it would be in front of it. Every other key is answered in the
/// list, which stays for the next.
fn leads_away(action: &str) -> bool {
    action == LOOK || action == GO_TO || action == SEE_SONGS || action == SCREENS_SETTINGS
}

/// The keys of an import that is in: its songs, and all of it taken back.
fn about_an_import() -> Vec<Action> {
    vec![see_songs(), take_back()]
}

fn take_back() -> Action {
    Action { id: TAKE_BACK.to_owned(), label: t("inspector.undo", "Undo").to_owned() }
}

impl CameIn {
    /// See Songs and Undo of an import with a report; See Songs of one without, from two songs on.
    fn keys(&self) -> Vec<Action> {
        match (self.report, self.songs.len()) {
            (Some(_), _) => about_an_import(),
            (None, 0 | 1) => Vec::new(),
            (None, _) => vec![see_songs()],
        }
    }
}

fn see_songs() -> Action {
    Action { id: SEE_SONGS.to_owned(), label: t("import.see_songs", "See Songs").to_owned() }
}

/// How long, in seconds, an assistant's question is on show where it is before its Allow takes a
/// press: an assistant can ask another at any moment, or end one, and the list moves under the
/// pointer. A press meant for the question just read never allows one that took its place.
const ALLOW_WAIT: f64 = 1.0;

/// Whether the key `id` has been drawn at `at`, pass after pass, for [`ALLOW_WAIT`]: moved, new, or
/// back in a list opened again, it waits anew.
fn settled(ui: &egui::Ui, id: egui::Id, at: Rect) -> bool {
    let ctx = ui.ctx();
    let (now, pass) = (ctx.input(|input| input.time), ctx.cumulative_pass_nr());
    let key = id.with("settled");
    let was: Option<(egui::Pos2, f64, u64)> = ctx.data(|data| data.get_temp(key));
    let since = match was {
        Some((place, since, last)) if place.distance(at.min) < 1.0 && pass <= last + 1 => since,
        _ => now,
    };
    ctx.data_mut(|data| data.insert_temp(key, (at.min, since, pass)));
    let left = ALLOW_WAIT - (now - since);
    if left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left <= 0.0
}

/// One entry of the list. Returns the answer clicked, if one was.
fn row(ui: &mut egui::Ui, notice: &Notice, line_above: bool, form: &crate::clock::TimeForm) -> Option<String> {
    const SIDE: f32 = 14.0;
    const MARK: f32 = 16.0;
    const BETWEEN: f32 = 10.0;
    const BUTTON_HIGH: f32 = 24.0;
    let time_font = crate::studio::fixed(11.0);
    let time = time_of_day(notice.time, form);
    let time_wide = ui.painter().layout_no_wrap("00:00".to_owned(), time_font.clone(), TEXT_FAINT).size().x;
    let text_wide = LIST_WIDE - 2.0 * SIDE - MARK - 2.0 * BETWEEN - time_wide;
    let ink = match (notice.kind, notice.seen) {
        (_, true) => TEXT_FAINT,
        (Kind::Info, false) => TEXT_DIM,
        _ => TEXT,
    };
    let mut job = egui::text::LayoutJob::simple(notice.text.clone(), FontId::proportional(13.0), ink, text_wide);
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(13.0 * 1.45);
    }
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let retry;
    let actions = if notice.names.is_empty() {
        notice.actions.as_slice()
    } else {
        retry = Action { id: keychain::RETRY.to_owned(), label: keychain::try_again().to_owned() };
        std::slice::from_ref(&retry)
    };
    let buttons = if actions.is_empty() { 0.0 } else { 8.0 + BUTTON_HIGH };
    let high = 10.0 + galley.size().y.max(MARK) + buttons + 10.0;
    let (rect, _) = ui.allocate_exact_size(vec2(LIST_WIDE, high), Sense::hover());
    let painter = ui.painter();
    if notice.kind == Kind::Question {
        painter.rect_filled(rect, 0.0, AMBER_ROW);
    }
    if line_above {
        painter.hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, ROW_LINE));
    }
    let top = rect.min.y + 10.0;
    let mark_x = rect.min.x + SIDE + MARK / 2.0;
    paint_mark(painter, pos2(mark_x, top + 9.5), notice.kind);
    let text_at = pos2(rect.min.x + SIDE + MARK + BETWEEN, top);
    let text_high = galley.size().y;
    painter.galley(text_at, galley, ink);
    painter.text(pos2(rect.max.x - SIDE, top + 2.0), Align2::RIGHT_TOP, time, time_font, TEXT_FAINT);
    let mut clicked = None;
    let mut x = text_at.x;
    let y = top + text_high.max(MARK) + 8.0;
    for (place, action) in actions.iter().enumerate() {
        let font = FontId::proportional(12.0);
        let wide = crate::studio::flat_button_width(ui, &[action.label.as_str()], &font, 10.0);
        let at = Rect::from_min_size(pos2(x, y), vec2(wide, BUTTON_HIGH));
        // The first answer is the main one (Reload): the ink, with dark words.
        let look = if place == 0 { crate::studio::Flat::Main } else { crate::studio::Flat::Plain };
        let id = list_id().with((notice.id, place));
        let enabled = action.id != AGENT_ALLOW || settled(ui, id, at);
        let button = crate::studio::flat_button(ui, at, id, &action.label, font, look, enabled);
        let button = match action.id.as_str() {
            keychain::RETRY => button.hint(keychain::retry_hint()),
            AS_PICTURES => button.hint(t(
                "notices.as_pictures.hint",
                "Have an app on this computer draw the file\u{2019}s slides, for a second presentation that looks exactly like it. These slides stay as they are.",
            )),
            _ => button,
        };
        if button.clicked() {
            clicked = Some(action.id.clone());
        }
        x += wide + 8.0;
    }
    clicked
}

/// What a song changed outside SoftPresenter asks under its title bar, with room for all of it.
pub fn changed_outside() -> &'static str {
    t(
        "notices.changed_outside",
        "This presentation was changed outside SoftPresenter. Read it again from its file, or keep SoftPresenter's version?",
    )
}

/// The strip asking under a song's title bar: the room above and below it, its padding, and
/// its fill (the amber mixed 12% into a card's grey).
const STRIP_ABOVE: f32 = 6.0;
const STRIP_BELOW: f32 = 10.0;
const STRIP_PAD: egui::Vec2 = egui::vec2(12.0, 9.0);
const STRIP_FILL: Color32 = Color32::from_rgb(0x3d, 0x36, 0x1f);
const STRIP_BUTTON_HIGH: f32 = 24.0;

/// The strip's words, laid out to wrap in what its buttons leave of `width`, and the buttons'
/// widths (Reload, Keep mine).
fn strip_layout(ui: &egui::Ui, width: f32) -> (std::sync::Arc<egui::Galley>, [f32; 2]) {
    let font = FontId::proportional(12.0);
    let buttons = [t("notices.ask.reload", "Reload"), t("notices.ask.keep_mine", "Keep mine")]
        .map(|words| crate::studio::flat_button_width(ui, &[words], &font, 10.0));
    let text_wide = (width - 2.0 * STRIP_PAD.x - 16.0 - 10.0 - buttons[0] - buttons[1] - 2.0 * 10.0).max(120.0);
    let mut job = egui::text::LayoutJob::simple(
        changed_outside().to_owned(),
        FontId::proportional(13.0),
        Color32::PLACEHOLDER,
        text_wide,
    );
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(13.0 * 1.4);
    }
    (ui.fonts_mut(|fonts| fonts.layout_job(job)), buttons)
}

/// How tall the strip asking under a song's title bar is, `width` wide (the same at every
/// width the song's slides are laid out in, so the slides under it never overlap it).
pub fn ask_strip_height(ui: &egui::Ui, width: f32) -> f32 {
    let (galley, _) = strip_layout(ui, width);
    STRIP_ABOVE + galley.size().y.max(STRIP_BUTTON_HIGH) + 2.0 * STRIP_PAD.y + STRIP_BELOW
}

/// The strip asking about a song changed outside SoftPresenter, under its title bar, in `band`
/// ([`ask_strip_height`] tall): the question whole, with Reload (the ink) and Keep mine. The
/// answer is carried out as one given in the list is.
pub fn ask_strip(ui: &egui::Ui, state: &mut crate::home::HomeState, band: Rect, about: Waiting) {
    let (galley, [reload_wide, keep_wide]) = strip_layout(ui, band.width());
    let strip = Rect::from_min_max(band.min + vec2(0.0, STRIP_ABOVE), band.max - vec2(0.0, STRIP_BELOW));
    let painter = ui.painter();
    painter.rect_filled(strip, 11.0, STRIP_FILL);
    let middle = strip.center().y;
    paint_mark(painter, pos2(strip.min.x + STRIP_PAD.x + 8.0, middle), Kind::Question);
    let text_at = pos2(strip.min.x + STRIP_PAD.x + 16.0 + 10.0, middle - galley.size().y / 2.0);
    painter.galley(text_at, galley, TEXT);
    let font = FontId::proportional(12.0);
    let keep = Rect::from_min_size(
        pos2(strip.max.x - STRIP_PAD.x - keep_wide, middle - STRIP_BUTTON_HIGH / 2.0),
        vec2(keep_wide, STRIP_BUTTON_HIGH),
    );
    let reload =
        Rect::from_min_size(pos2(keep.min.x - 10.0 - reload_wide, keep.min.y), vec2(reload_wide, STRIP_BUTTON_HIGH));
    let main = crate::studio::Flat::Main;
    if crate::studio::flat_button(
        ui,
        reload,
        strip_answer_id(about, RELOAD),
        t("notices.ask.reload", "Reload"),
        font.clone(),
        main,
        true,
    )
    .hint(t("notices.ask.reload.hint", "Take the file's version (SoftPresenter's changes to it go)"))
    .clicked()
    {
        state.waiting_choice = Some((about, true));
    }
    let plain = crate::studio::Flat::Plain;
    if crate::studio::flat_button(
        ui,
        keep,
        strip_answer_id(about, KEEP_MINE),
        t("notices.ask.keep_mine", "Keep mine"),
        font,
        plain,
        true,
    )
    .hint(t("notices.ask.keep_mine.hint", "Save SoftPresenter's version over the file"))
    .clicked()
    {
        state.waiting_choice = Some((about, false));
    }
}

/// The id of one of the strip's answers ([`RELOAD`] or [`KEEP_MINE`]) for what it asks about.
pub fn strip_answer_id(about: Waiting, answer: &str) -> egui::Id {
    button_id().with(("strip", about, answer))
}

/// At the end of every frame of the main window: notes what was clicked (or where something was
/// dropped), then draws the last refusal's cue, a small dark chip under the place of action:
/// under what was clicked when the refusal came within [`CLICK_NEAR`] of the click, else under
/// the preview's readout (a key was pressed), else under the top bar. It shows for [`CUE_FOR`]
/// seconds; the window is drawn again only while it comes and goes, and once when it is to fade.
pub fn paint_cue(ctx: &egui::Context, notices: &mut Notices) {
    let now = ctx.input(|input| input.time);
    let (clicked, dropped) = ctx.interaction_snapshot(|snapshot| (snapshot.clicked, snapshot.drag_stopped));
    if let Some(rect) = clicked.and_then(|id| ctx.read_response(id)).map(|response| response.rect) {
        notices.clicked = Some((rect, now));
    } else if dropped.is_some()
        && let Some(at) = ctx.input(|input| input.pointer.latest_pos())
    {
        notices.clicked = Some((Rect::from_center_size(at, vec2(1.0, 18.0)), now));
    }
    let readout = notices.readout.take();
    let clicked = notices.clicked;
    draw_cue(ctx, &mut notices.cue, || {
        let recent = clicked.filter(|(_, at)| now - at <= CLICK_NEAR).map(|(rect, _)| rect);
        recent.or(readout).unwrap_or_else(|| {
            let screen = ctx.content_rect();
            Rect::from_center_size(pos2(screen.center().x, crate::studio::TOP_BAR), vec2(0.0, 0.0))
        })
    });
}

/// A refusal's cue for a window of its own (a sheet in the Settings window, where the main
/// window's [`paint_cue`] doesn't draw): `Cue::new` it when the refusal comes, and draw it here
/// every frame, under what `under` gives the first time it is drawn.
pub fn draw_cue(ctx: &egui::Context, cue: &mut Option<Cue>, under: impl FnOnce() -> Rect) {
    let now = ctx.input(|input| input.time);
    let Some(shown_cue) = cue.as_mut() else { return };
    let since = *shown_cue.since.get_or_insert(now);
    let under = *shown_cue.under.get_or_insert_with(under);
    let age = now - since;
    if age >= CUE_FOR {
        *cue = None;
        return;
    }
    let Some(cue) = cue.as_ref() else { return };
    let shown = (age / CUE_FADE).min((CUE_FOR - age) / CUE_FADE).clamp(0.0, 1.0) as f32;
    if shown < 1.0 {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(CUE_FOR - CUE_FADE - age));
    }
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("refusal cue")));
    let wide = 360.0_f32.min(screen.width() - 20.0);
    let galley = painter.layout(cue.text.clone(), FontId::proportional(12.5), Color32::PLACEHOLDER, wide - 24.0);
    let size = galley.size() + vec2(24.0, 14.0);
    let left = if under.width() < 1.0 { under.center().x - size.x / 2.0 } else { under.min.x };
    let left = left.clamp(screen.min.x + 10.0, (screen.max.x - size.x - 10.0).max(screen.min.x + 10.0));
    // It slides down a little as it comes.
    let top = (under.max.y + 6.0).min(screen.max.y - size.y - 10.0) - 4.0 * (1.0 - shown);
    let chip = Rect::from_min_size(pos2(left, top), size);
    painter.rect_filled(
        chip.expand(6.0).translate(vec2(0.0, 6.0)),
        15.0,
        Color32::from_black_alpha(60).gamma_multiply(shown),
    );
    painter.rect_filled(chip, 9.0, CUE_FILL.gamma_multiply(shown));
    painter.rect_stroke(chip, 9.0, Stroke::new(1.0, CUE_EDGE.gamma_multiply(shown)), egui::StrokeKind::Inside);
    painter.galley(chip.min + vec2(12.0, 7.0), galley, TEXT.gamma_multiply(shown));
}

/// A refusal's chip, and its edge.
const CUE_FILL: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
const CUE_EDGE: Color32 = Color32::from_rgb(0x3a, 0x3a, 0x3a);

/// An entry's mark, centred on `at`, in the colours of the key's lamp: a red dot for trouble, an
/// amber one for a warning, a blue one for an update, a grey one for information, and an amber
/// disc with "?" for a question.
fn paint_mark(painter: &egui::Painter, at: egui::Pos2, kind: Kind) {
    match kind {
        Kind::Question => {
            painter.circle_filled(at, 8.0, CARE);
            painter.text(at, Align2::CENTER_CENTER, "?", crate::studio::fixed_semibold(10.0), ON_AMBER);
        }
        Kind::Trouble => {
            painter.circle_filled(at, 5.0, WENT_WRONG);
        }
        Kind::Warning => {
            painter.circle_filled(at, 5.0, CARE);
        }
        Kind::Update => {
            painter.circle_filled(at, 5.0, UPDATE_READY);
        }
        Kind::Info => {
            painter.circle_filled(at, 5.0, INFO_MARK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the loop draws the window for: a notice raised, taken back or seen, and a refusal, by
    /// whoever; not the same said again, and never the same thing twice.
    #[test]
    fn whatever_changes_the_notices_is_something_to_draw() {
        let mut notices = Notices::default();
        let mut last = notices.shown();
        let mut changed = |notices: &Notices| std::mem::replace(&mut last, notices.shown()) != notices.shown();
        assert!(!changed(&notices));
        notices.trouble("The disk is full.");
        assert!(changed(&notices) && !changed(&notices));
        notices.trouble("The disk is full.");
        assert!(!changed(&notices), "said again, unseen: nothing new to show");
        notices.mark_seen();
        assert!(changed(&notices));
        notices.withdraw("The disk is full.");
        assert!(changed(&notices));
        notices.refuse("Look a passage up first.");
        assert!(changed(&notices) && !changed(&notices));

        // A drawing shows what there was before it, and the refusal's cue once it is drawn.
        let before = notices.shown();
        if let Some(cue) = notices.cue.as_mut() {
            cue.since = Some(1.0);
        }
        assert_eq!(before.drawn(notices.shown()), notices.shown());
        // One raised while the window was being laid out is still to be drawn.
        let before = notices.shown();
        notices.refuse("Look a passage up first.");
        notices.info("Saved.");
        assert_ne!(before.drawn(notices.shown()), notices.shown());
    }

    /// Two imports of files of one name each say that slides are being made, and one that is done
    /// takes its own notice with it, seen or not.
    #[test]
    fn slides_being_made_have_a_notice_each_which_goes_with_them() {
        let mut notices = Notices::default();
        let words = "Making slides from Harvest\u{2026}";
        notices.info(words);
        let made = [(); 2].map(|()| notices.making_slides(words.to_owned()));
        notices.info("Saved.");
        let listed = |notices: &Notices| -> Vec<Option<Waiting>> {
            notices.list.iter().filter(|notice| notice.text == words).map(|notice| notice.about).collect()
        };
        assert_eq!(listed(&notices), [Some(made[1]), Some(made[0]), None]);
        notices.mark_seen();
        notices.settle(made[0]);
        assert_eq!(listed(&notices), [Some(made[1]), None]);
        notices.settle(made[1]);
        assert_eq!((listed(&notices), notices.list.len()), (vec![None], 2));
    }

    #[test]
    fn a_warning_that_is_over_leaves_the_list_and_nothing_else_does() {
        let mut notices = Notices::default();
        notices.secure(Kind::Warning, "An assistant has full control.");
        notices.warning("The disk is nearly full.");
        notices.info("An assistant has full control.");
        notices.clear_all_for_page();
        assert_eq!(notices.list.len(), 1, "a page clears all but the secure one");
        notices.warning("The disk is nearly full.");
        notices.withdraw_warning(" An assistant has full control. ");
        let left: Vec<&str> = notices.list.iter().map(|notice| notice.text.as_str()).collect();
        assert_eq!(left, ["The disk is nearly full."]);
    }

    #[test]
    fn a_file_not_written_says_why_in_the_language_set() {
        use crate::i18n::{Language, with_language};
        use std::io::{Error, ErrorKind};
        let full = Error::from(ErrorKind::StorageFull);
        with_language(Language::English, || {
            assert_eq!(crate::service::not_saved(&full), "Could not save the playlists: the disk is full");
        });
        with_language(Language::Spanish, || {
            assert_eq!(crate::service::not_saved(&full), "No se pudieron guardar las listas: el disco está lleno");
            assert_eq!(
                write_problem(&Error::from(ErrorKind::PermissionDenied)),
                "SoftPresenter no tiene permiso para escribir ahí"
            );
            assert_eq!(write_problem(&Error::from(ErrorKind::ReadOnlyFilesystem)), "el disco es de solo lectura");
        });
        // Any other reason is the system's own.
        let other = Error::other("the cable came out");
        assert_eq!(write_problem(&other), "the cable came out");
    }

    #[test]
    fn a_file_another_program_holds_is_said_in_plain_words_and_no_error_number_is_shown() {
        use crate::i18n::{Language, with_language};
        use std::io::{Error, ErrorKind};
        // A file another program has open: on Windows a sharing or lock violation (the system's
        // own words end "(os error 32)"), elsewhere a busy file.
        let mut held = vec![Error::from(ErrorKind::ResourceBusy)];
        if cfg!(windows) {
            held.extend([Error::from_raw_os_error(32), Error::from_raw_os_error(33)]);
        }
        for error in &held {
            with_language(Language::English, || {
                assert_eq!(write_problem(error), "another program has the file open", "{error}");
            });
            with_language(Language::Russian, || assert_eq!(write_problem(error), "файл открыт в другой программе"));
        }
        // Any other system sentence is kept, without the number Rust adds to it.
        let numbered = Error::from_raw_os_error(if cfg!(windows) { 1117 } else { 5 });
        assert!(numbered.to_string().contains("(os error"), "{numbered}");
        let said = write_problem(&numbered);
        assert!(!said.contains("os error") && !said.is_empty(), "{said}");
        assert_eq!(without_error_number("Access is denied. (os error 5)"), "Access is denied.");
        assert_eq!(without_error_number("no number (here)"), "no number (here)");
    }

    #[test]
    fn the_button_is_quiet_then_dotted_then_amber_then_asks() {
        let mut notices = Notices::default();
        assert_eq!(notices.look(), Look::Quiet, "nothing new: a quiet list icon");
        notices.info("Reading Ukrainian.xml\u{2026}");
        assert_eq!(notices.look(), Look::New, "new information: a small grey dot");
        notices.trouble("Couldn't save the playlists.");
        notices.trouble("The output has stopped.");
        assert_eq!(notices.look(), Look::Trouble(2), "trouble: amber, counted");
        notices.mark_seen();
        assert_eq!(notices.look(), Look::Quiet, "all seen: quiet again");
        notices.ask(Waiting::Song(1), "Harbour Lights was changed outside SoftPresenter.");
        assert_eq!(notices.look(), Look::Question, "a question alone: ?");
        notices.mark_seen();
        assert_eq!(notices.look(), Look::Question, "a question is never seen: it waits for its answer");
        notices.trouble("Couldn't read Hymns.xml.");
        assert_eq!(notices.look(), Look::Trouble(2), "with trouble too, both are counted");
    }

    #[test]
    fn the_lamp_says_the_most_pressing_of_what_waits() {
        let mut notices = Notices::default();
        assert_eq!((notices.look().lamp(), notices.look().count()), (None, None), "nothing new: dark");
        notices.info("Added One to Evening.");
        assert_eq!(notices.look(), Look::New);
        assert_eq!((notices.look().lamp(), notices.look().count()), (Some(TEXT), None), "white, no number");
        notices.update("Version 0.9.1 is ready.");
        assert_eq!(notices.look(), Look::Update, "an update comes before what is only new");
        assert_eq!((notices.look().lamp(), notices.look().count()), (Some(UPDATE_READY), None), "blue, no number");
        notices.warning("Wrong passwords keep coming.");
        assert_eq!(notices.look(), Look::Warning(1), "a warning before an update: amber, counted");
        assert_eq!((notices.look().lamp(), notices.look().count()), (Some(CARE), Some("1".to_owned())));
        notices.ask(Waiting::Song(1), "One was changed outside SoftPresenter.");
        assert_eq!(notices.look(), Look::Warning(2), "a question is counted with it");
        notices.trouble("Couldn't save the timers.");
        assert_eq!(notices.look(), Look::Trouble(3), "trouble first: red, and all three need a look");
        assert_eq!((notices.look().lamp(), notices.look().count()), (Some(WENT_WRONG), Some("3".to_owned())));
        // Closing the list marks all but the question seen: amber with "?" is left.
        notices.mark_seen();
        assert_eq!(notices.look(), Look::Question);
        assert_eq!((notices.look().lamp(), notices.look().count()), (Some(CARE), Some("?".to_owned())));
        // Orange means on screen, and is never a notice's colour.
        for look in [Look::New, Look::Update, Look::Question, Look::Warning(1), Look::Trouble(1)] {
            assert_ne!(look.lamp(), Some(crate::studio::TALLY), "{look:?}");
        }
    }

    #[test]
    fn a_remote_page_is_sent_the_kinds_it_knows() {
        // The phone page draws three kinds. Until it has a look for the other two, a warning
        // goes to it as trouble and an update as information, which is what they were.
        let sent = |kind: Kind| serde_json::to_string(&kind).unwrap();
        assert_eq!(sent(Kind::Info), "\"info\"");
        assert_eq!(sent(Kind::Trouble), "\"trouble\"");
        assert_eq!(sent(Kind::Question), "\"ask\"");
        assert_eq!(sent(Kind::Warning), "\"trouble\"");
        assert_eq!(sent(Kind::Update), "\"info\"");
    }

    /// With an AirPlay box on the screens, Allow shows the device at once: said before the click,
    /// also when the box comes up while the question already stands.
    #[test]
    fn a_devices_question_says_when_allow_would_show_it_at_once() {
        let mut notices = Notices::default();
        notices.info("Something else.");
        assert!(!notices.mirror_shows_at_once(false));
        notices.ask_to_show(7, "Anna's iPhone wants to show its screen.");
        let words = |notices: &Notices| notices.entries().map(|notice| notices.words(notice)).collect::<Vec<_>>();
        assert_eq!(words(&notices), ["Anna's iPhone wants to show its screen.", "Something else."]);
        assert!(notices.mirror_shows_at_once(true), "drawn again");
        assert!(!notices.mirror_shows_at_once(true));
        let warned = "Anna's iPhone wants to show its screen. An AirPlay box is on the screens now, so its picture will show at once, with its sound if the box has Sound on.";
        assert_eq!(words(&notices), [warned, "Something else."]);
        assert!(notices.mirror_shows_at_once(false));
        assert_eq!(words(&notices)[0], "Anna's iPhone wants to show its screen.");
    }

    #[test]
    fn a_song_pack_is_looked_into_or_answered_from_its_notice() {
        let mut notices = Notices::default();
        notices.ask_about_pack(4, "Sunday.sppack is ready. Bring it in?".to_owned(), false);
        let question = notices.entries().next().unwrap().clone();
        assert_eq!(question.actions.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), [BRING_IN, LOOK, LEAVE_OUT]);
        assert_eq!(notices.answer(question.id, LOOK), Some((Waiting::LookInPack(4), true)));
        assert_eq!(notices.answer(question.id, BRING_IN), Some((Waiting::Pack(4), true)));
        assert_eq!(notices.answer(question.id, LEAVE_OUT), Some((Waiting::Pack(4), false)));
        // Looked into, it still waits for its answer.
        assert!(notices.asks_about(Waiting::Pack(4)));
    }

    /// A file with slides to check offers pictures of them once: the key gives the notice's slides,
    /// and goes when they are being made, while what the notice says stays.
    #[test]
    fn a_file_with_slides_to_check_offers_pictures_of_them() {
        let slides = |title: &str| {
            let song = sp_model::parse_song_text(title, "One\n");
            CameAsSlides { file: std::path::PathBuf::from("Sermon.pptx"), song: song.id }
        };
        let mut notices = Notices::default();
        notices.offer_pictures(Kind::Info, "Check slide 3.".to_owned(), slides("Sermon"));
        notices.offer_pictures(Kind::Info, "Check slide 3.".to_owned(), slides("Another"));
        let both: [Notice; 2] = notices.to_vec().try_into().expect("two files are two notices, whatever they say");
        let [second, first] = both;
        assert_eq!((first.kind, first.actions.len()), (Kind::Info, 1));
        assert_eq!(first.actions[0].label, "Bring In as Pictures");
        assert_eq!(notices.answer(first.id, AS_PICTURES), Some((Waiting::AsPictures(first.id), true)));
        assert!(notices.pictures_key_used(first.id).is_some());
        assert_eq!(notices.answer(first.id, AS_PICTURES), None);
        assert!(notices.pictures_key_used(first.id).is_none(), "a second press asks for nothing");
        assert!(notices.as_slides.contains_key(&second.id));
        assert_eq!(notices.entries().count(), 2);
        notices.clear_all();
        assert!(notices.as_slides.is_empty(), "cleared, nothing of it is kept");
    }

    /// The key is whole in the list, under the notice's words, in every language.
    #[test]
    fn the_key_for_pictures_is_whole_in_the_list_in_every_language() {
        use crate::i18n::{Language, with_language};
        let form = crate::clock::TimeForm::default();
        let bar_key = Rect::from_min_size(pos2(420.0, 10.0), vec2(120.0, 32.0));
        for language in Language::ALL {
            with_language(language, || {
                let ctx = egui::Context::default();
                crate::studio::apply_style(&ctx);
                let mut state = crate::home::HomeState::default();
                let text = "Sermon came in as 12 slides. Check slides 3 and 7: a chart couldn't come in.";
                let slides =
                    CameAsSlides { file: std::path::PathBuf::from("Sermon.pptx"), song: sp_model::Uuid::nil() };
                state.notices.offer_pictures(Kind::Info, text.to_owned(), slides);
                let id = state.notices.list[0].id;
                let mut drawn = Vec::new();
                for step in 0..6_u32 {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))),
                        time: Some(f64::from(step) * 0.1),
                        ..egui::RawInput::default()
                    };
                    let output = ctx.run_ui(input, |ui| {
                        if step == 1 {
                            egui::Popup::open_id(ui.ctx(), list_id());
                        }
                        button(ui, &mut state, bar_key, &form);
                    });
                    drawn = output.shapes.iter().flat_map(|clipped| words_in(&clipped.shape)).collect::<Vec<_>>();
                    output.drop_without_applying_deltas();
                }
                let list = ctx.memory(|memory| memory.area_rect(list_id())).expect("the list is drawn");
                let key = ctx.read_response(list_id().with((id, 0_usize))).expect("the key").rect;
                assert!(list.contains_rect(key), "{language:?}: {key:?} in {list:?}");
                let find = |words: &str| drawn.iter().find(|(said, _)| said == words).expect("drawn").1;
                let (label, said) = (find(crate::as_pictures::key_words()), find(text));
                assert!(key.contains_rect(label), "{language:?}: the words {label:?} in the key {key:?}");
                assert!(said.max.y <= key.min.y, "{language:?}: the key is under what the notice says");
            });
        }
    }

    /// Every run of words in a shape, and where it is.
    fn words_in(shape: &egui::Shape) -> Vec<(String, Rect)> {
        match shape {
            egui::Shape::Text(text) => {
                vec![(text.galley.text().to_owned(), Rect::from_min_size(text.pos, text.galley.size()))]
            }
            egui::Shape::Vec(shapes) => shapes.iter().flat_map(words_in).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_device_that_wants_to_show_its_screen_is_a_question_with_allow_and_dont_allow() {
        let mut notices = Notices::default();
        notices.ask_to_show(7, "Anna's iPhone wants to show its screen.");
        // Asked once, however often the device says it.
        notices.ask_to_show(7, "Anna's iPhone wants to show its screen.");
        assert_eq!(notices.entries().count(), 1);
        let question = notices.entries().next().unwrap().clone();
        assert_eq!(question.kind, Kind::Question);
        assert_eq!(
            question.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
            ["Allow", "Don\u{2019}t Allow"]
        );
        assert_eq!(notices.answer(question.id, ALLOW), Some((Waiting::Mirror(7), true)));
        assert_eq!(notices.answer(question.id, DONT_ALLOW), Some((Waiting::Mirror(7), false)));
        // Not the answers of a file changed outside the app.
        assert_eq!(notices.answer(question.id, RELOAD), None);
        // Another device is another question; each goes by itself, and Clear All leaves them.
        notices.ask_to_show(8, "Tom's iPad wants to show its screen.");
        notices.clear_all();
        assert_eq!(notices.entries().count(), 2);
        notices.settle(Waiting::Mirror(7));
        assert!(!notices.asks_about(Waiting::Mirror(7)) && notices.asks_about(Waiting::Mirror(8)));
    }

    /// An AI assistant's command waiting on a yes is a question with Allow and Don't Allow, which
    /// takes only its own answers (`agent:allow`, `agent:deny`), and Clear All leaves it.
    #[test]
    fn an_assistants_command_waiting_on_a_yes_is_a_question_with_allow_and_dont_allow() {
        let mut notices = Notices::default();
        notices.ask_for_agent(3, "\u{201c}Claude Code\u{201d} asks: Delete \u{201c}Old Hymn\u{201d}?");
        notices.ask_for_agent(3, "the same question again");
        assert_eq!(notices.entries().count(), 1);
        let question = notices.entries().next().unwrap().clone();
        assert_eq!(question.kind, Kind::Question);
        assert_eq!(
            question.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(),
            ["Allow", "Don\u{2019}t Allow"]
        );
        assert_eq!(notices.answer(question.id, AGENT_ALLOW), Some((Waiting::Agent(3), true)));
        assert_eq!(notices.answer(question.id, AGENT_DENY), Some((Waiting::Agent(3), false)));
        // Not a device's answers, nor a file's.
        assert_eq!(notices.answer(question.id, ALLOW), None);
        assert_eq!(notices.answer(question.id, RELOAD), None);
        notices.clear_all();
        assert!(notices.asks_about(Waiting::Agent(3)));
        notices.settle(Waiting::Agent(3));
        assert_eq!(notices.entries().count(), 0);
    }

    /// Allow under the pointer takes no press until its question has been where it is for a moment:
    /// one asked in place of the one being read, or moved under the pointer, isn't allowed by the
    /// click meant for the other. Don't Allow is never held back.
    #[test]
    fn allow_waits_until_its_question_has_been_on_show_where_it_is() {
        let ctx = egui::Context::default();
        let form = crate::clock::TimeForm::default();
        let asked = |number: u64| {
            let mut notices = Notices { next: number * 10, ..Notices::default() };
            notices.ask_for_agent(number, "\u{201c}Claude Code\u{201d} asks: Delete \u{201c}Old Hymn\u{201d}?");
            notices.entries().next().unwrap().clone()
        };
        let (one, other) = (asked(1), asked(2));
        assert_ne!(one.id, other.id);
        // One frame at `time`, the pointer at `at`, pressed or let go or neither; the answer clicked.
        let frame = |notice: &Notice, down: f32, time: f64, at: egui::Pos2, press: Option<bool>| {
            let mut events = vec![egui::Event::PointerMoved(at)];
            events.extend(press.map(|pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }));
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 600.0))),
                time: Some(time),
                events,
                ..egui::RawInput::default()
            };
            let mut clicked = None;
            ctx.run_ui(input, |ui| {
                ui.add_space(down);
                clicked = row(ui, notice, false, &form).or(clicked.take());
            })
            .drop_without_applying_deltas();
            clicked
        };
        let place = |notice: &Notice, which: usize| {
            ctx.read_response(list_id().with((notice.id, which))).expect("drawn").rect.center()
        };
        let click = |notice: &Notice, down: f32, time: f64, at: egui::Pos2| {
            frame(notice, down, time, at, Some(true));
            frame(notice, down, time + 0.02, at, Some(false))
        };
        let away = pos2(590.0, 590.0);
        frame(&one, 0.0, 0.0, away, None);
        frame(&one, 0.0, 0.05, away, None);
        let (allow, deny) = (place(&one, 0), place(&one, 1));
        assert_eq!(click(&one, 0.0, 0.5, allow), None, "just asked");
        frame(&one, 0.0, 1.2, away, None);
        assert_eq!(click(&one, 0.0, 1.3, allow).as_deref(), Some(AGENT_ALLOW), "read");
        // Another in its place, as the click comes.
        frame(&other, 0.0, 1.5, allow, None);
        assert_eq!(click(&other, 0.0, 1.6, allow), None, "the question that took its place");
        assert_eq!(click(&other, 0.0, 1.8, deny).as_deref(), Some(AGENT_DENY), "no is never held back");
        frame(&other, 0.0, 2.6, allow, None);
        assert_eq!(click(&other, 0.0, 2.7, allow).as_deref(), Some(AGENT_ALLOW));
        // The same question moved down the list: it waits where it is now.
        frame(&other, 60.0, 3.0, away, None);
        assert_eq!(click(&other, 60.0, 3.1, allow + vec2(0.0, 60.0)), None, "moved under the pointer");
    }

    /// A key that opens something closes the list over it; one that is answered in place doesn't.
    #[test]
    fn a_key_that_opens_something_closes_the_list() {
        let form = crate::clock::TimeForm::default();
        let key = Rect::from_min_size(pos2(420.0, 10.0), vec2(120.0, 32.0));
        // The notice, the place of the key pressed, and whether the list is open after it.
        let open_after = |raise: fn(&mut Notices), which: usize| {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let mut state = crate::home::HomeState::default();
            raise(&mut state.notices);
            let id = state.notices.entries().next().expect("a notice").id;
            let mut frame = |step: u32, events: Vec<egui::Event>| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))),
                    time: Some(f64::from(step) * 0.1),
                    events,
                    ..egui::RawInput::default()
                };
                ctx.run_ui(input, |ui| {
                    if step == 1 {
                        egui::Popup::open_id(ui.ctx(), list_id());
                    }
                    button(ui, &mut state, key, &form);
                })
                .drop_without_applying_deltas();
            };
            (0..4).for_each(|step| frame(step, Vec::new()));
            assert!(list_open(&ctx));
            let at = ctx.read_response(list_id().with((id, which))).expect("the key").rect.center();
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            };
            frame(4, vec![egui::Event::PointerMoved(at), press(true)]);
            frame(5, vec![press(false)]);
            let open = list_open(&ctx);
            assert!(state.waiting_choice.is_some(), "the key was pressed");
            open
        };
        let go_to = |notices: &mut Notices| notices.came_in("In.".to_owned(), Some("Sunday".to_owned()), None);
        assert!(!open_after(go_to, 0), "Go to It");
        let see = |notices: &mut Notices| notices.came_in("In.".to_owned(), None, Some(Uuid::nil()));
        assert!(!open_after(see, 0), "See Songs");
        let pack = |notices: &mut Notices| notices.ask_about_pack(1, "Sunday.sppack is ready.".to_owned(), false);
        assert!(open_after(pack, 0), "Bring It In: answered in place");
        assert!(!open_after(pack, 1), "Choose Songs");
        assert!(open_after(pack, 2), "Cancel: the next can be answered");
        assert!(open_after(|notices| notices.ask(Waiting::Theme(0), "Changed."), 0), "Reload");
    }

    /// What is said of a song pack on its way goes once it is there; what else was said stays.
    #[test]
    fn a_pack_on_its_way_is_not_said_any_more_once_it_is_there() {
        let texts = |notices: &Notices| notices.entries().map(|notice| notice.text.clone()).collect::<Vec<_>>();
        let mut notices = Notices::default();
        let (sunday, evening) = ("Opening Sunday.sppack.", "Opening Evening.sppack.");
        for (job, words) in [(1, sunday), (2, sunday), (3, evening)] {
            notices.under_way(job, words);
        }
        notices.info(sunday);
        notices.info(format!("Imported 2 songs. {evening} Added to the playlist Service."));
        notices.came_that_far(1);
        assert_eq!(texts(&notices).len(), 2, "another of that name is still being opened");
        notices.came_that_far(2);
        assert_eq!(texts(&notices).len(), 1);
        notices.came_that_far(3);
        assert_eq!(texts(&notices), ["Imported 2 songs. Added to the playlist Service."]);
        // Nothing was said of it: nothing goes.
        notices.info(sunday);
        notices.came_that_far(4);
        assert_eq!(texts(&notices).len(), 2);
    }

    /// A list left open grows for a longer notice that comes, as tall as one opened then.
    #[test]
    fn an_open_list_shows_all_of_a_longer_notice() {
        let key = Rect::from_min_size(pos2(420.0, 10.0), vec2(120.0, 32.0));
        let form = crate::clock::TimeForm::default();
        let long = "Baptism.mp4: ".to_owned() + &"this computer doesn't keep up with this video. ".repeat(8);
        let high = |told_from: u32| {
            let ctx = egui::Context::default();
            crate::studio::apply_style(&ctx);
            let mut state = crate::home::HomeState::default();
            for step in 0..12_u32 {
                if step == told_from {
                    state.notices.trouble(long.clone());
                }
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))),
                    time: Some(f64::from(step) * 0.1),
                    ..egui::RawInput::default()
                };
                ctx.run_ui(input, |ui| {
                    if step == 1 {
                        egui::Popup::open_id(ui.ctx(), list_id());
                    }
                    button(ui, &mut state, key, &form);
                })
                .drop_without_applying_deltas();
            }
            ctx.memory(|memory| memory.area_rect(list_id())).expect("the list is drawn").height()
        };
        let (opened_after, left_open) = (high(0), high(6));
        assert!(opened_after > 150.0, "{opened_after}");
        assert!((left_open - opened_after).abs() < 1.0, "left open: {left_open}, opened after: {opened_after}");
    }

    #[test]
    fn the_list_is_newest_first_with_questions_at_its_head() {
        let mut notices = Notices::default();
        notices.info("first");
        notices.ask(Waiting::Theme(0), "a question");
        notices.trouble("second");
        notices.info("third");
        let texts: Vec<&str> = notices.entries().map(|notice| notice.text.as_str()).collect();
        assert_eq!(texts, ["a question", "third", "second", "first"]);
        let question = notices.entries().next().unwrap();
        assert_eq!(question.actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Reload", "Keep mine"]);
        assert_eq!(notices.answer(question.id, RELOAD), Some((Waiting::Theme(0), true)));
        assert_eq!(notices.answer(question.id, KEEP_MINE), Some((Waiting::Theme(0), false)));
        assert_eq!(notices.answer(question.id, "other"), None);
    }

    #[test]
    fn closing_marks_all_seen_and_clear_all_keeps_questions() {
        let mut notices = Notices::default();
        notices.info("Added Harbour Lights to Evening.");
        notices.trouble("Couldn't save the timers.");
        notices.ask(Waiting::Song(3), "Steady Ground was changed outside SoftPresenter.");
        notices.mark_seen();
        assert!(notices.entries().filter(|n| n.kind != Kind::Question).all(|n| n.seen));
        assert!(notices.entries().filter(|n| n.kind == Kind::Question).all(|n| !n.seen));
        assert!(notices.clearable());
        notices.clear_all();
        assert_eq!(notices.entries().count(), 1, "only the question stays");
        assert!(notices.asks_about(Waiting::Song(3)));
        assert!(!notices.clearable(), "Clear All has nothing more to take");
        notices.settle(Waiting::Song(3));
        assert!(notices.entries().next().is_none() && notices.look() == Look::Quiet);
    }

    #[test]
    fn a_remote_page_cannot_see_off_or_clear_what_is_about_security() {
        let mut notices = Notices::default();
        notices.info("Added Harbour Lights to Evening.");
        notices.secure(Kind::Info, "A new certificate key.");
        notices.secure(Kind::Trouble, "Wrong passwords keep coming.");
        notices.mark_seen_for_page();
        let seen = |notices: &Notices, text: &str| notices.entries().find(|n| n.text == text).map(|n| n.seen);
        assert_eq!(seen(&notices, "Added Harbour Lights to Evening."), Some(true));
        assert_eq!(seen(&notices, "A new certificate key."), Some(false));
        assert_eq!(seen(&notices, "Wrong passwords keep coming."), Some(false));
        notices.clear_all_for_page();
        assert_eq!(notices.entries().count(), 2, "the ordinary one went, the two about security stay");
        // The operator closes the list in the app: seen, and now a page may clear them.
        notices.mark_seen();
        notices.clear_all_for_page();
        assert_eq!(notices.entries().count(), 0);
        // Said again while unseen, it is not doubled, and is still about security.
        notices.secure(Kind::Info, "A new certificate key.");
        notices.secure(Kind::Info, "A new certificate key.");
        assert_eq!(notices.entries().count(), 1);
        assert!(notices.entries().all(|n| n.secure));
    }

    #[test]
    fn the_list_keeps_the_last_forty_and_every_question() {
        let mut notices = Notices::default();
        notices.ask(Waiting::Song(0), "an old question");
        for n in 0..45 {
            notices.info(format!("notice {n}"));
        }
        let kept: Vec<&Notice> = notices.entries().collect();
        assert_eq!(kept.len(), KEPT + 1, "forty entries and the question");
        assert_eq!(kept[0].text, "an old question", "the question outlives the cap");
        assert_eq!(kept[1].text, "notice 44");
        assert_eq!(kept[KEPT].text, "notice 5", "the oldest five went");
    }

    #[test]
    fn a_question_is_asked_once_and_the_same_words_twice_are_one_entry() {
        let mut notices = Notices::default();
        notices.ask(Waiting::Song(2), "changed");
        notices.ask(Waiting::Song(2), "changed");
        notices.trouble("Couldn't save the screens.");
        notices.trouble("Couldn't save the screens.");
        assert_eq!(notices.entries().count(), 2);
        assert!(notices.asks_about(Waiting::Song(2)) && !notices.asks_about(Waiting::Song(1)));
        // Seen, the same trouble again is new again.
        notices.mark_seen();
        notices.trouble("Couldn't save the screens.");
        assert_eq!(notices.entries().count(), 2);
        assert_eq!(notices.look(), Look::Trouble(2));
    }

    #[test]
    fn a_refusal_makes_no_entry_but_the_command_line_can_say_it() {
        let mut notices = Notices::default();
        let mark = notices.mark();
        notices.refuse("Look a passage up first.");
        assert_eq!(notices.entries().count(), 0, "a refusal is a cue, never an entry");
        assert_eq!(notices.look(), Look::Quiet);
        assert_eq!(notices.refused(), Some("Look a passage up first."));
        assert_eq!(notices.said_since(mark), Some("Look a passage up first."));
        let mark = notices.mark();
        assert_eq!(notices.said_since(mark), None, "nothing since");
        notices.trouble("That media playlist has nothing in it.");
        assert_eq!(notices.said_since(mark), Some("That media playlist has nothing in it."));
    }

    #[test]
    fn lasting_trouble_tried_every_frame_stays_quiet_once_seen() {
        let mut notices = Notices::default();
        for _ in 0..60 {
            notices.lasting_trouble("Could not open a window for \u{201c}Left\u{201d}.");
        }
        assert_eq!(notices.look(), Look::Trouble(1));
        notices.mark_seen();
        for _ in 0..60 {
            notices.lasting_trouble("Could not open a window for \u{201c}Left\u{201d}.");
        }
        assert_eq!(notices.look(), Look::Quiet, "closing the list quiets the button");
        assert_eq!(notices.entries().count(), 1);
    }

    #[test]
    fn a_question_follows_the_theme_it_is_about() {
        let mut notices = Notices::default();
        notices.ask(Waiting::Theme(2), "The theme Evening was changed outside SoftPresenter.");
        notices.ask(Waiting::Song(2), "Two was changed outside SoftPresenter.");
        // The theme before it is deleted: it is the second theme now; the song's stays.
        notices.renumber(|about| match about {
            Waiting::Theme(at) => Waiting::Theme(at - 1),
            song => song,
        });
        assert!(notices.asks_about(Waiting::Theme(1)) && !notices.asks_about(Waiting::Theme(2)));
        assert!(notices.asks_about(Waiting::Song(2)));
    }

    #[test]
    fn something_said_again_and_again_is_one_entry_until_seen() {
        let mut notices = Notices::default();
        for _ in 0..100 {
            notices.trouble("Could not open a window for \u{201c}Left\u{201d}.");
            notices.trouble("Could not draw to \u{201c}Right\u{201d}.");
        }
        assert_eq!(notices.entries().count(), 2, "said every frame, still two entries");
        notices.mark_seen();
        notices.trouble("Could not open a window for \u{201c}Left\u{201d}.");
        let texts: Vec<&str> = notices.entries().map(|notice| notice.text.as_str()).collect();
        assert_eq!(texts.len(), 2, "seen and said again: back at the head, not twice");
        assert!(texts[0].starts_with("Could not open"));
        assert_eq!(notices.look(), Look::Trouble(1));
    }

    #[test]
    fn the_list_is_plain_data_to_send_as_it_is() {
        let mut notices = Notices::default();
        notices.ask(Waiting::Song(0), "Harbour Lights was changed outside SoftPresenter.");
        notices.info("Installed Ukrainian Ogienko");
        let sent = serde_json::to_value(notices.to_vec()).unwrap();
        assert_eq!(sent[0]["kind"], "ask");
        assert_eq!(sent[0]["actions"][0]["id"], "outside:reload");
        assert_eq!(sent[0]["actions"][0]["label"], "Reload");
        assert_eq!(sent[1]["kind"], "info");
        assert_eq!(sent[1]["text"], "Installed Ukrainian Ogienko");
        assert_eq!(sent[1]["seen"], false);
        assert!(sent[1]["time"].as_i64().is_some_and(|time| time > 0));
        assert!(sent[0].get("about").is_none());
    }

    /// The words of the trouble entries in the list, newest first.
    fn troubles(notices: &Notices) -> Vec<String> {
        notices.to_vec().into_iter().filter(|notice| notice.kind == Kind::Trouble).map(|notice| notice.text).collect()
    }

    /// A service asked every 30 seconds while it fails, as VoxLive is.
    fn outage() -> Outage {
        Outage::asked_every(Duration::from_secs(30))
    }

    #[test]
    fn a_service_out_of_reach_is_said_once_an_outage_after_two_minutes() {
        let (mut notices, mut outage) = (Notices::default(), outage());
        let start = Instant::now();
        let at = |seconds: u64| Heard::Failed(start + Duration::from_secs(seconds));
        let words = || "Choir Hub can't be reached.".to_owned();
        // Failed answers over 90 seconds, each with other words: nothing.
        for (seconds, said) in [(0, "timed out"), (45, "no address"), (90, "no route")] {
            assert!(!outage.follow(at(seconds), false, || said.to_owned(), &mut notices));
        }
        assert!(troubles(&notices).is_empty(), "a short outage says nothing");
        // Still failing two minutes after the first: said, once, whatever comes after.
        assert!(outage.follow(at(120), false, words, &mut notices));
        for seconds in [120, 150, 400] {
            assert!(!outage.follow(at(seconds), true, || "other words".to_owned(), &mut notices));
        }
        assert_eq!(troubles(&notices), [words()]);
        // It answers: the entry goes by itself, with nothing said.
        assert!(outage.follow(Heard::Ended, false, words, &mut notices));
        assert!(notices.to_vec().is_empty());
        assert!(!outage.follow(Heard::Ended, false, words, &mut notices));
        // Out of reach again: a new outage, said after its own two minutes.
        assert!(!outage.follow(at(500), false, words, &mut notices));
        assert!(!outage.follow(at(560), false, words, &mut notices));
        assert!(outage.follow(at(620), false, words, &mut notices));
        assert_eq!(troubles(&notices), [words()]);
    }

    #[test]
    fn nothing_new_heard_leaves_an_outage_as_it_stands() {
        let (mut notices, mut outage) = (Notices::default(), outage());
        let start = Instant::now();
        let at = |seconds: u64| Heard::Failed(start + Duration::from_secs(seconds));
        let words = || "Choir Hub can't be reached.".to_owned();
        // Said at once while on screen; then a new key is tried, and none is given for a while.
        assert!(outage.follow(at(0), true, words, &mut notices));
        for _ in 0..3 {
            assert!(!outage.follow(Heard::Nothing, true, words, &mut notices));
        }
        assert_eq!(troubles(&notices), [words()], "the entry stays");
        // Still out of reach with the new key: the same outage, nothing said again.
        assert!(!outage.follow(at(10), true, words, &mut notices));
        assert_eq!(troubles(&notices).len(), 1);
        // A clock that counted on across a key: not on screen, said two minutes after the first.
        let (mut notices, mut outage) = (Notices::default(), self::outage());
        assert!(!outage.follow(at(0), false, words, &mut notices));
        assert!(!outage.follow(Heard::Nothing, false, words, &mut notices));
        assert!(outage.follow(at(120), false, words, &mut notices));
    }

    #[test]
    fn a_long_gap_between_failures_starts_the_clock_again() {
        let (mut notices, mut outage) = (Notices::default(), outage());
        let start = Instant::now();
        let at = |seconds: u64| Heard::Failed(start + Duration::from_secs(seconds));
        let words = || "Choir Hub can't be reached.".to_owned();
        // One failure, then the computer sleeps for six minutes: waking fails again, said nothing.
        assert!(!outage.follow(at(0), false, words, &mut notices));
        assert!(!outage.follow(at(360), false, words, &mut notices));
        assert!(!outage.follow(at(420), false, words, &mut notices));
        assert!(troubles(&notices).is_empty(), "the clock started again at 6:00");
        assert!(outage.follow(at(480), false, words, &mut notices), "two minutes after waking");
        // A service asked every five minutes: a gap of five and a half is no sleep.
        let (mut notices, mut outage) = (Notices::default(), Outage::asked_every(Duration::from_secs(300)));
        assert!(!outage.follow(at(0), false, words, &mut notices));
        assert!(outage.follow(at(330), false, words, &mut notices));
    }

    #[test]
    fn a_service_on_screen_is_said_out_of_reach_at_once_and_once() {
        let (mut notices, mut outage) = (Notices::default(), outage());
        let start = Instant::now();
        let at = |seconds: u64| Heard::Failed(start + Duration::from_secs(seconds));
        let words = || "Choir Hub can't be reached.".to_owned();
        assert!(!outage.follow(at(0), false, words, &mut notices), "not on screen: it waits");
        // What it does goes on screen while the outage lasts: said then.
        assert!(outage.follow(at(30), true, words, &mut notices));
        assert!(!outage.follow(at(60), true, words, &mut notices));
        assert_eq!(troubles(&notices).len(), 1);
        // Cleared by the operator meanwhile: not said again in the same outage.
        notices.clear_all();
        assert!(!outage.follow(at(200), true, words, &mut notices));
        assert!(troubles(&notices).is_empty());
    }

    #[test]
    fn a_service_out_of_reach_is_said_in_plain_words() {
        use crate::i18n::{Language, with_language};
        for language in Language::ALL {
            let words = with_language(language, || unreachable("VoxLive"));
            assert!(words.starts_with("VoxLive") || words.contains(" VoxLive"), "{words}");
            assert!(words.contains("SoftPresenter") && !words.contains('{'), "{words}");
        }
        assert_eq!(
            with_language(Language::English, || unreachable("VoxLive")),
            "VoxLive can't be reached. SoftPresenter keeps trying. Check this computer's internet connection."
        );
        for language in Language::ALL {
            let words = with_language(language, || unreachable_try_again("TimelyChurch"));
            assert!(words.contains("TimelyChurch") && !words.contains('{'), "{words}");
        }
    }

    #[test]
    fn the_time_is_hours_and_minutes_on_the_window_clock() {
        let time = jiff::civil::date(2026, 11, 22)
            .at(15, 4, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .unwrap()
            .timestamp()
            .as_second();
        let mut form = crate::clock::TimeForm::default();
        assert_eq!(time_of_day(time, &form), "15:04");
        form.twelve = true;
        form.pad_hour = false;
        assert_eq!(time_of_day(time, &form), "3:04");
    }

    #[test]
    fn a_hand_imports_undo_goes_once_something_else_was_done() {
        let songs = |many: usize| (0..many).map(|n| (Uuid::new_v4(), format!("Song {n}"))).collect::<Vec<_>>();
        let keys = |notices: &Notices, id: u64| -> Vec<String> {
            let notice = notices.list.iter().find(|notice| notice.id == id).expect("the notice");
            notice.actions.iter().map(|action| action.id.clone()).collect()
        };
        let mut notices = Notices::default();
        let one = notices.imported(Kind::Info, "One.".into(), &[], None, songs(1), None).unwrap();
        let two = notices.imported(Kind::Info, "Two.".into(), &[], None, songs(2), None).unwrap();
        assert_eq!((keys(&notices, one), keys(&notices, two)), (Vec::new(), vec![SEE_SONGS.to_owned()]));
        notices.can_undo(one, 7, Vec::new());
        assert!(!notices.undo_is_at(Some(7)));
        assert!(matches!(notices.answer(one, TAKE_BACK), Some((Waiting::TakeBack(id), true)) if id == one));
        notices.can_undo(two, 8, Vec::new());
        assert!(notices.undo_is_at(Some(8)), "the first is no longer the last step");
        assert_eq!((keys(&notices, one), notices.answer(one, TAKE_BACK)), (Vec::new(), None));
        assert_eq!(keys(&notices, two), [SEE_SONGS, TAKE_BACK]);
        assert!(notices.undo_is_at(None));
        assert_eq!(keys(&notices, two), [SEE_SONGS], "its songs can still be seen");
    }

    /// An import by hand taken back but for some songs names each with why; more than three it counts,
    /// and See Songs has them. The log never has a title.
    #[test]
    fn the_songs_an_undo_leaves_are_named_with_why() {
        use crate::import_report::Stays;
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let stay = |title: &str, why| Stayed { id: Uuid::new_v4(), title: title.to_owned(), why };
            let mut went = Went { songs: 2, off_its_list: true, ..Went::default() };
            let mut notices = Notices::default();
            notices.taken_back_by_hand(&went);
            assert_eq!(notices.newest(), Some("2 songs of the import were taken back."));
            went.stayed = vec![stay("Harbour", Stays::OnScreen)];
            notices.taken_back_by_hand(&went);
            let said = "2 songs of the import were taken back. Harbour stays in your library: on the screens.";
            assert_eq!(notices.newest(), Some(said));
            assert!(!went.words().contains("Harbour"), "what the log has");
            went.stayed = ["Lantern", "Morning", "River", "Valley"].map(|title| stay(title, Stays::Changed)).to_vec();
            notices.taken_back_by_hand(&went);
            assert!(notices.newest().is_some_and(|said| said.contains("4 songs stay") && !said.contains("Lantern")));
            let id = notices.list[0].id;
            assert_eq!(notices.list[0].actions, vec![see_songs()]);
            let (_, songs, stayed) = notices.songs_of(id).expect("the songs that stay");
            assert_eq!((songs.len(), stayed), (4, went.stayed.as_slice()));
            // Only songs that were here already: they are off their list, and none is gone.
            let off = Went { off_its_list: true, ..Went::default() };
            assert_eq!(off.words_naming(), "Undid the import.");
        });
    }
}
