//! "Ready for the service?": one look at everything the open playlist needs, for a volunteer ten
//! minutes before the service. It says "All good", or lists what to fix, the worst first.
//!
//! - **It changes nothing on the screens.** No picture, sound or test pattern is shown or played,
//!   no video is opened to play, no camera or web page is opened, and nothing is written to the
//!   sound desk or the switcher: what the app already knows of them is read.
//! - **It is honest, by one rule** ([`Report::verdict`]). Each [`Area`] is good only with something
//!   that was seen of it, else wrong with what to do ([`Fault`]), else not checked with why
//!   ([`Unchecked`]); one that nothing was said of is not checked. "All good" is said only when
//!   every area is good.
//! - **It is of a moment.** The report has its time, and is taken back when the screens, the sound,
//!   the playlist or anything else it stands on changes ([`Basis`]).
//! - **Off the window's thread.** The app's own state is taken in at once ([`gather`]); the files,
//!   the disk, the sound and the words are looked at on a thread of its own, which rests as long
//!   as it works while something is on the screens, stops when told to, and has a time limit: a
//!   drive that doesn't answer leaves the files unchecked, never the window waiting.
//! - One place for the window's key ([`crate::home::ReadySheet`]) and `ready` on the command line.

mod gather;
mod last_row;
mod sound;
mod words;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sp_capture::Access;
use sp_model::{Presentation, Theme, Uuid};

use crate::control::Reply;
use crate::i18n::{Language, english_of, t, tf, tn, with_language};
use crate::media_check::Stamp;
use crate::passage_split::Asking;
use crate::picture_reading::Wanted;
pub use sound::Sound;
pub use words::{Cure, Fault, Level, Reader, TooSmall, Unchecked};

/// How long a check may take, and with something on the screens, when it rests half the time:
/// less than a command waits for its answer.
const LIMIT: Duration = Duration::from_secs(8);
const LIMIT_WHILE_LIVE: Duration = Duration::from_secs(12);
/// How long it rests at most after one step.
const LONGEST_REST: Duration = Duration::from_secs(1);
/// Under this much room on the disk, it is almost full; under the second, getting there.
const ALMOST_FULL: u64 = 1 << 30;
const GETTING_FULL: u64 = 5 << 30;
/// Up to this many faults of one kind are each a line of the window's list; more are one line.
const EACH_SAID: usize = 2;

/// Lists the areas once, so that none can be left out of [`Area::ALL`], which "All good" goes by.
macro_rules! areas {
    ($($area:ident),*) => {
        /// What the check covers.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Area {
            $($area),*
        }

        impl Area {
            pub const ALL: &'static [Area] = &[$(Area::$area),*];
        }
    };
}

areas!(Playlist, Screens, Sound, Files, Words, Saving, Notices);

/// What a check says of an area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Wrong,
    NotChecked,
}

impl Verdict {
    fn word(self) -> &'static str {
        match self {
            Verdict::Good => "good",
            Verdict::Wrong => "wrong",
            Verdict::NotChecked => "not_checked",
        }
    }
}

impl Area {
    pub fn name(self) -> &'static str {
        match self {
            Area::Playlist => t("ready.area.playlist", "The playlist"),
            Area::Screens => t("ready.area.screens", "The screens"),
            Area::Sound => t("ready.area.sound", "The sound"),
            Area::Files => t("ready.area.files", "The files"),
            Area::Words => t("ready.area.words", "The words on the slides"),
            Area::Saving => t("ready.area.saving", "Saving"),
            Area::Notices => t("ready.area.notices", "The notices"),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Area::Playlist => "playlist",
            Area::Screens => "screens",
            Area::Sound => "sound",
            Area::Files => "files",
            Area::Words => "words",
            Area::Saving => "saving",
            Area::Notices => "notices",
        }
    }
}

/// Where a fault is put right: every one has a place. Going there is the person's press alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    /// An item of the playlist checked, and a slide of it.
    Item(usize, Option<usize>),
    Settings(crate::home::Pane),
    /// One screen's own settings.
    Screen(Uuid),
    Audio,
    /// The Stage tab, where each stage screen's layout is chosen and changed.
    Stage,
    Notices,
    /// A theme, in the Theme Editor.
    Theme(Uuid),
    /// The computer's own settings of who may use the camera.
    CameraSettings,
    /// The computer asks the person about the camera, now.
    AskForCamera,
    /// The playlist checked, with no item of it.
    Playlist,
    /// A control of the window under the check, ringed for a moment once the check is closed.
    Window(Control),
    /// The computer's own settings of its sound.
    SoundSettings,
    /// SoftPresenter's folder, on the disk that is full or can't be written.
    Folder,
    /// Nowhere here: it is put right at the box in the other room, or ends by itself, and then is
    /// looked at again.
    Again,
}

/// A control that is in sight in the window itself ([`crate::home::HomeState::pointed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The top bar's Audience key.
    Audience,
    ClearAll,
    /// The key at the right that takes the test pattern or the screens' names off.
    Playing,
}

impl Goto {
    /// The key's words and what it does. No fault is without one.
    pub fn key(self) -> (&'static str, &'static str) {
        match self {
            Goto::AskForCamera => (
                t("ready.ask_camera", "Ask Now"),
                t("ready.ask_camera.hint", "Have the computer ask you about the camera now"),
            ),
            Goto::SoundSettings => (
                t("ready.sound_settings", "Sound Settings"),
                t("ready.sound_settings.hint", "Open this computer's own sound settings. This list stays open."),
            ),
            Goto::Folder => (
                t("ready.open_folder", "Open Folder"),
                t("ready.open_folder.hint", "Open SoftPresenter's folder on this computer. This list stays open."),
            ),
            Goto::Again => (t("ready.again", "Check Again"), t("ready.again.hint", "Look at everything again")),
            Goto::Item(..)
            | Goto::Settings(_)
            | Goto::Screen(_)
            | Goto::Audio
            | Goto::Stage
            | Goto::Notices
            | Goto::Theme(_)
            | Goto::CameraSettings
            | Goto::Playlist
            | Goto::Window(_) => (
                t("ready.go", "Go to It"),
                t("ready.go.hint", "Close this and go where it is put right. Nothing changes on the screens."),
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub fault: Fault,
    pub goto: Goto,
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The playlist's name, and how many items it has.
    pub playlist: String,
    pub items: usize,
    /// The worst first.
    pub findings: Vec<Finding>,
    /// What was seen, in words: an area is good only with one of these.
    pub checked: Vec<(Area, String)>,
    /// What was found not checked; [`Report::not_checked`] has the areas nothing was said of too.
    pub unchecked: Vec<Unchecked>,
    /// When what it stands on was taken in.
    pub at: Option<jiff::ZonedDateTime>,
    pub took: Duration,
    /// How the sound output was, to see when it changes.
    pub sound: Option<Sound>,
}

/// One line of the window's list: a fault, or several of one kind in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub level: Level,
    pub text: String,
    pub goto: Goto,
}

impl Report {
    fn sort(&mut self) {
        self.findings.sort_by_key(|finding| finding.fault.level());
    }

    /// What the check says of an area: the one place where anything is called good.
    pub fn verdict(&self, area: Area) -> Verdict {
        if self.findings.iter().any(|finding| finding.fault.area() == area) {
            Verdict::Wrong
        } else if self.unchecked.iter().any(|unchecked| unchecked.area() == area) {
            Verdict::NotChecked
        } else if self.checked.iter().any(|(seen, _)| *seen == area) {
            Verdict::Good
        } else {
            Verdict::NotChecked
        }
    }

    pub fn all_good(&self) -> bool {
        Area::ALL.iter().all(|area| self.verdict(*area) == Verdict::Good)
    }

    /// Everything that wasn't checked, with the areas nothing was said of.
    pub fn not_checked(&self) -> Vec<Unchecked> {
        let said = |area: &Area| {
            self.verdict(*area) != Verdict::NotChecked || self.unchecked.iter().any(|one| one.area() == *area)
        };
        let silent = Area::ALL.iter().filter(|area| !said(area)).map(|area| Unchecked::NotLooked { area: *area });
        self.unchecked.iter().cloned().chain(silent).collect()
    }

    /// The findings as the window lists them.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut said = HashSet::new();
        for finding in &self.findings {
            let kind = std::mem::discriminant(&finding.fault);
            let alike = self.findings.iter().map(|other| &other.fault);
            let alike: Vec<&Fault> = alike.filter(|other| std::mem::discriminant(*other) == kind).collect();
            let folded = (alike.len() > EACH_SAID).then(|| finding.fault.text_of_many(&alike)).flatten();
            let text = match folded {
                Some(_) if !said.insert(finding.fault.code()) => continue,
                Some(text) => text,
                None => finding.fault.text(),
            };
            lines.push(Line { level: finding.fault.level(), text, goto: finding.goto });
        }
        lines
    }

    /// The first line: "All good" only when every area is good.
    pub fn headline(&self) -> String {
        let fix = self.findings.iter().filter(|finding| finding.fault.level() == Level::Fix).count() as u64;
        let found = self.findings.len() as u64;
        if fix > 0 {
            tn("ready.head.fix", fix, "{n} thing to fix", "{n} things to fix", &[])
        } else if found > 0 {
            tn("ready.head.look", found, "{n} thing to look at", "{n} things to look at", &[])
        } else if self.all_good() {
            t("ready.head.good", "All good").to_owned()
        } else {
            tn(
                "ready.head.nothing_wrong",
                self.not_checked().len() as u64,
                "Nothing wrong found, but {n} thing couldn't be checked",
                "Nothing wrong found, but {n} things couldn't be checked",
                &[],
            )
        }
    }

    /// The report as a command's reply. For `sp` its data is in English whatever the app speaks,
    /// as every command's is (the text is put back into English as it is written); a page has
    /// it in the app's language. It says nothing that the reader's other commands are kept from.
    pub fn reply(&self, reader: Reader) -> Reply {
        let told = self.told_to(reader);
        let text = told.reply_text();
        let data = if matches!(reader, Reader::Page | Reader::Program) {
            told.data(&|text| text)
        } else {
            with_language(Language::English, || told.data(&|text| english_of(&text)))
        };
        Reply::with(text, data)
    }

    /// The report as this reader is told it: as many areas wrong or not checked, with no name or
    /// state it may not ask for itself. What an assistant or a program isn't told of is one line,
    /// however much it is.
    fn told_to(&self, reader: Reader) -> Report {
        let mut told = self.clone();
        for finding in &mut told.findings {
            finding.fault = finding.fault.clone().told_to(reader);
        }
        told.unchecked = told.unchecked.into_iter().map(|one| one.told_to(reader)).collect();
        let mut first = true;
        told.findings.retain(|one| one.fault != Fault::AtTheComputer || std::mem::take(&mut first));
        first = true;
        told.unchecked.retain(|one| *one != Unchecked::AtTheComputer || std::mem::take(&mut first));
        told.sort();
        told
    }

    fn reply_text(&self) -> String {
        let mut text = format!("{}: {}", self.playlist, self.headline());
        for finding in &self.findings {
            text.push_str(&format!("\n- {}", finding.fault.text()));
        }
        let not_checked = self.not_checked();
        if !not_checked.is_empty() {
            text.push_str(&format!("\n{}:", unchecked_heading()));
            for unchecked in &not_checked {
                text.push_str(&format!("\n- {}", unchecked.text()));
            }
        }
        text.push_str(&format!("\n{}", look_yourself()));
        text
    }

    fn data(&self, say: &dyn Fn(String) -> String) -> serde_json::Value {
        let findings: Vec<_> = self
            .findings
            .iter()
            .map(|finding| {
                let mut entry = serde_json::json!({
                    "code": finding.fault.code(),
                    "level": finding.fault.level().word(),
                    "text": say(finding.fault.text()),
                });
                if let Fault::Screen { reason, .. } = &finding.fault {
                    entry["reason"] = serde_json::json!(reason);
                }
                if let Goto::Item(item, slide) = finding.goto {
                    entry["item"] = serde_json::json!(item + 1);
                    if let Some(slide) = slide {
                        entry["slide"] = serde_json::json!(slide + 1);
                    }
                }
                entry
            })
            .collect();
        let checked: Vec<_> = self
            .checked
            .iter()
            .map(|(area, text)| serde_json::json!({"code": area.code(), "text": say(text.clone())}))
            .collect();
        let unchecked: Vec<_> = self
            .not_checked()
            .iter()
            .map(|one| serde_json::json!({"code": one.code(), "text": say(one.text())}))
            .collect();
        let areas: serde_json::Map<_, _> =
            Area::ALL.iter().map(|area| (area.code().to_owned(), self.verdict(*area).word().into())).collect();
        serde_json::json!({
            "playlist": self.playlist,
            "items": self.items,
            "all_good": self.all_good(),
            "all_checked": unchecked.is_empty(),
            "areas": areas,
            "checked_at": self.at.as_ref().map(crate::when::rfc3339_seconds),
            "findings": findings,
            "checked": checked,
            "not_checked": unchecked,
            "took_ms": self.took.as_millis() as u64,
        })
    }
}

pub fn unchecked_heading() -> &'static str {
    t("ready.unchecked", "Couldn't be checked")
}

/// What no check can say, whatever it found: a display may be switched off or on another input.
pub fn look_yourself() -> &'static str {
    t("ready.look_yourself", "Look at the screens and listen to the sound yourself: this check can't.")
}

/// What the app knew of a file before it was looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Known {
    #[default]
    Nothing,
    /// The media bin read it and couldn't.
    Unreadable,
    /// The media bin last found it gone. (The check looks for itself; this tells of the change.)
    Missing,
    /// It is still being copied, as the media bin's look at it says.
    Copying,
    /// A video: whether this computer can play it.
    Video(Plays),
}

/// Whether this computer plays a video, as the check at import found ([`gather::plays`]), with
/// the whole line to say of one that doesn't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plays {
    /// Not looked at (yet): never taken for good.
    #[default]
    Unknown,
    Yes,
    No(String),
    /// It plays, but slowly or with no sound.
    Poorly(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Picture,
    Video,
    Sound,
    /// A track of an audio playlist that isn't shown: only that it is there and can be opened.
    OtherSound,
}

/// A file the playlist uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileUse {
    pub path: PathBuf,
    pub name: String,
    pub kind: FileKind,
    pub known: Known,
    /// The file as it was when the media bin found what is `known` of it, for one it has looked at.
    pub looked: Option<Stamp>,
    pub goto: Goto,
    /// The audio playlist it is in, of one that isn't shown.
    pub list: Option<String>,
}

/// How a file is, looked at without playing or showing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Good,
    Missing,
    Broken,
    /// A picture whose file ends too early: it is shown, as far as it goes.
    Cut,
    InCloud,
}

pub enum Deck {
    Song(Arc<Presentation>),
    Passage(Box<crate::bible::PassageToMake>),
    /// What a slide starts over the slides.
    Prop(Box<sp_model::Slide>),
    Message {
        words: String,
        look: crate::messages::Look,
    },
}

/// Slides whose words are to be measured.
pub struct DeckUse {
    pub goto: Goto,
    /// The playlist's own item, so that a finding goes to its slide; not what a slide starts.
    pub own: bool,
    pub name: String,
    pub deck: Deck,
    pub theme: Arc<Theme>,
    /// The theme version it is shown in.
    pub version: Option<Uuid>,
    /// The audience screen whose own theme this is; `None` for the look the others have.
    pub screen: Option<String>,
    /// How high a song's small letters must be for the last row to read them, in slide units
    /// ([`crate::screens::letters_needed`]); a passage has it in what it is split by.
    pub last_row: Option<f32>,
}

/// What the check begins with: the app's state, taken in on the window's thread.
#[derive(Default)]
pub struct Facts {
    /// What that state said already, with the playlist's name.
    pub report: Report,
    pub files: Vec<FileUse>,
    pub decks: Vec<DeckUse>,
    /// The layouts of the stage screens, each with a screen it is on.
    pub stages: Vec<(String, sp_model::ThemeTemplate)>,
    pub timers: Vec<crate::timers::Timer>,
    /// The fonts on this computer; none while their list is still being read.
    pub fonts: Arc<Vec<String>>,
    /// The first camera or capture card the playlist shows, and where.
    pub camera: Option<(String, Goto)>,
    /// What the window last heard of the cameras' permission.
    pub access: Access,
    /// Something is on the screens: the check rests half the time.
    pub live: bool,
}

impl Facts {
    fn basis(&self) -> Basis {
        let slides = |deck: &DeckUse| match &deck.deck {
            Deck::Song(song) => Slides::Song(song.clone(), deck.last_row),
            Deck::Passage(passage) => {
                let letters = passage.splitting_by.as_ref().and_then(|by| by.letters);
                Slides::Passage(passage.saved.clone(), passage.missing.clone(), letters)
            }
            Deck::Prop(slide) => Slides::Prop(slide.clone()),
            Deck::Message { words, look } => Slides::Message(words.clone(), *look),
        };
        let decks = self.decks.iter().map(|deck| (slides(deck), deck.theme.clone(), deck.version));
        Basis {
            report: self.report.clone(),
            files: self.files.clone(),
            decks: decks.collect(),
            stages: self.stages.clone(),
            fonts: self.fonts.clone(),
            access: self.access,
        }
    }
}

/// Slides to measure, the theme they are measured in, and its version.
type Measured = (Slides, Arc<Theme>, Option<Uuid>);

/// What a report stands on in the app's own state. When it is another now, the report is taken
/// back: a screen's cable was pulled, the playlist or a song in it changed, a camera was allowed.
pub struct Basis {
    report: Report,
    files: Vec<FileUse>,
    decks: Vec<Measured>,
    stages: Vec<(String, sp_model::ThemeTemplate)>,
    fonts: Arc<Vec<String>>,
    access: Access,
}

enum Slides {
    /// With how high the last row needs its small letters.
    Song(Arc<Presentation>, Option<f32>),
    /// With the translations missing, and how high the last row needs its small letters.
    Passage(crate::service::SavedPassage, Vec<String>, Option<f32>),
    Prop(Box<sp_model::Slide>),
    Message(String, crate::messages::Look),
}

impl PartialEq for Slides {
    fn eq(&self, other: &Slides) -> bool {
        match (self, other) {
            (Slides::Song(one, letters), Slides::Song(other, needed)) => {
                letters == needed && (Arc::ptr_eq(one, other) || one == other)
            }
            (Slides::Passage(one, missing, letters), Slides::Passage(other, lacks, needed)) => {
                one == other && missing == lacks && letters == needed
            }
            (Slides::Prop(one), Slides::Prop(other)) => one == other,
            (Slides::Message(one, look), Slides::Message(other, looks)) => one == other && look == looks,
            _ => false,
        }
    }
}

impl PartialEq for Basis {
    fn eq(&self, other: &Basis) -> bool {
        let same = |one: &Measured, other: &Measured| {
            (Arc::ptr_eq(&one.1, &other.1) || one.1 == other.1) && one.0 == other.0 && one.2 == other.2
        };
        self.report == other.report
            && self.files == other.files
            && self.access == other.access
            && self.stages == other.stages
            && (Arc::ptr_eq(&self.fonts, &other.fonts) || self.fonts == other.fonts)
            && self.decks.len() == other.decks.len()
            && self.decks.iter().zip(&other.decks).all(|(one, other)| same(one, other))
    }
}

/// How a file is; reading a picture ends once it is no longer wanted.
type LookAtFile = Box<dyn Fn(&Path, FileKind, &Wanted) -> FileState + Send>;

/// Asks for the fonts among the first that aren't among the second, the ones listed.
type MissingFonts = Box<dyn Fn(&[String], &[String]) -> Option<Vec<String>> + Send>;

/// What the thread asks of the computer: the real thing, or a test's.
pub struct Tools {
    pub file: LookAtFile,
    /// Whether a file may still be being copied: it changed a moment ago, or another program has
    /// it to itself. The media bin's own rule (`media_check`).
    pub copying: Box<dyn Fn(&Path) -> bool + Send>,
    /// Whether a video needs FFmpeg that isn't here. It looks for it on the disk.
    pub needs_ffmpeg: Box<dyn Fn(&Path) -> bool + Send>,
    pub sound: Box<dyn Fn() -> Sound + Send>,
    /// Free room where the library is.
    pub free: Box<dyn Fn() -> Option<u64> + Send>,
    pub save: Box<dyn Fn() -> Result<(), String> + Send>,
    pub fonts: Box<dyn Fn() -> sp_render::Fonts + Send>,
    /// Which of these fonts aren't among those listed nor on the computer, or that it can't be said yet.
    pub missing_fonts: MissingFonts,
    /// Whether the app may use the cameras: read, never asked of the person.
    pub camera: Box<dyn Fn() -> Access + Send>,
}

impl Tools {
    fn real() -> Tools {
        Tools {
            file: Box::new(look_at_file),
            copying: Box::new(crate::media_check::may_be_copied),
            needs_ffmpeg: Box::new(crate::media::needs_missing_ffmpeg),
            sound: Box::new(sound::look),
            free: Box::new(|| crate::pack::free_space(&crate::bible_store::data_dir()?)),
            save: Box::new(|| crate::room_in_not_saved(0).map_err(|error| crate::notices::write_problem(&error))),
            fonts: Box::new(sp_render::Fonts::new),
            missing_fonts: Box::new(sp_render::missing_fonts),
            camera: Box::new(|| sp_capture::access(false, false)),
        }
    }
}

/// What the thread has found so far, for the app to take when its time is up.
#[derive(Default)]
struct Progress {
    report: Report,
    /// The areas still to do, the one being done first.
    left: Vec<Area>,
    /// The file being looked at.
    file: Option<String>,
    /// Videos that are other files now than those the media bin looked at, for it to look again.
    saved_again: Vec<PathBuf>,
    done: bool,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread's own look, step by step, telling `shared` as it goes.
struct Look {
    shared: Shared,
    wanted: Wanted,
    live: bool,
    worked_since: Instant,
}

impl Look {
    /// Between two pieces of work: rests as long as it worked while something is on the screens,
    /// and says whether to go on.
    fn on(&mut self) -> bool {
        let worked = self.worked_since.elapsed();
        if self.live && worked >= Duration::from_millis(2) {
            std::thread::sleep(worked.min(LONGEST_REST));
        }
        if worked >= Duration::from_millis(2) {
            self.worked_since = Instant::now();
        }
        self.wanted.still()
    }

    fn found(&self, fault: Fault, goto: Goto) {
        lock(&self.shared).report.findings.push(Finding { fault, goto });
    }

    fn unchecked(&self, unchecked: Unchecked) {
        lock(&self.shared).report.unchecked.push(unchecked);
    }

    /// An area is done: what was looked at, in words, if anything was.
    fn did(&self, area: Area, words: Option<String>) {
        let mut progress = lock(&self.shared);
        progress.left.retain(|left| *left != area);
        progress.report.checked.extend(words.map(|words| (area, words)));
    }
}

/// The areas the thread does, in their order: the files last, as a drive may never answer.
const ON_THE_THREAD: [Area; 4] = [Area::Saving, Area::Sound, Area::Words, Area::Files];

/// The drives the files are on, held by the check that looks at them, however that ends.
struct Drives<'a>(&'a AtomicBool);

impl<'a> Drives<'a> {
    /// `None` while an earlier check still holds them.
    fn hold(drive: &'a AtomicBool) -> Option<Drives<'a>> {
        (!drive.swap(true, Ordering::AcqRel)).then(|| Drives(drive))
    }
}

impl Drop for Drives<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Looks at everything that isn't the app's own state. `drive` is held by the check that looks at
/// the files, and stays held by one a drive keeps waiting.
fn look(facts: Facts, tools: &Tools, shared: &Shared, wanted: &Wanted, drive: &AtomicBool) {
    let (shared, wanted) = (shared.clone(), wanted.clone());
    let mut look = Look { shared, wanted, live: facts.live, worked_since: Instant::now() };
    look_at_saving(&look, tools);
    if !look.on() {
        return;
    }
    look_at_sound(&look, tools);
    if !look.on() {
        return;
    }
    let Facts { files, camera, .. } = &facts;
    look_at_camera(&look, tools, camera.as_ref());
    if !look.on() || !look_at_words(&mut look, tools, &facts) {
        return;
    }
    if files.is_empty() {
        look_at_files(&mut look, tools, files);
    } else if let Some(_held) = Drives::hold(drive) {
        look_at_files(&mut look, tools, files);
    } else {
        look.unchecked(Unchecked::FilesWaiting);
        look.did(Area::Files, None);
    }
}

/// What the system says of the cameras' permission, when the playlist shows a camera.
fn look_at_camera(look: &Look, tools: &Tools, camera: Option<&(String, Goto)>) {
    let Some((name, goto)) = camera else { return };
    let name = name.clone();
    match (tools.camera)() {
        Access::Allowed => {}
        Access::Refused => look.found(Fault::CameraRefused { name }, Goto::CameraSettings),
        Access::Restricted => look.found(Fault::CameraRestricted { name }, *goto),
        Access::NotAsked => look.found(Fault::CameraNotAsked { name }, Goto::AskForCamera),
        Access::Asking => look.unchecked(Unchecked::CameraAsking),
        Access::Unknown => look.unchecked(Unchecked::Camera),
    }
}

fn look_at_saving(look: &Look, tools: &Tools) {
    match (tools.save)() {
        Err(why) => look.found(Fault::CantSave { why }, Goto::Folder),
        Ok(()) => match (tools.free)() {
            Some(free) if free < ALMOST_FULL => {
                look.found(Fault::DiskFull { free: crate::pack::size_words(free) }, Goto::Folder);
            }
            Some(free) if free < GETTING_FULL => {
                look.found(Fault::DiskLow { free: crate::pack::size_words(free) }, Goto::Folder);
            }
            Some(_) => {}
            None => look.unchecked(Unchecked::Room),
        },
    }
    look.did(Area::Saving, Some(t("ready.checked.saving", "Saving, and room on the disk").to_owned()));
}

fn look_at_sound(look: &Look, tools: &Tools) {
    let sound = (tools.sound)();
    lock(&look.shared).report.sound = Some(sound.clone());
    let seen = match sound {
        Sound::On { output: Some(output) } => Some(tf(
            "ready.checked.sound_named",
            "The sound goes to {name} and is turned up",
            &[("name", &crate::i18n::quoted(&output))],
        )),
        Sound::On { output: None } => Some(t("ready.checked.sound", "The sound output is turned up").to_owned()),
        Sound::None => {
            look.found(Fault::NoSound, Goto::SoundSettings);
            None
        }
        Sound::Muted { output } => {
            look.found(Fault::SoundMuted { output }, Goto::SoundSettings);
            None
        }
        Sound::Down { output } => {
            look.found(Fault::SoundDown { output }, Goto::SoundSettings);
            None
        }
        Sound::Low { output, percent } => {
            look.found(Fault::SoundLow { output, percent }, Goto::SoundSettings);
            None
        }
        // Such an output never tells it, this week or the next, and so it doesn't keep the rest
        // from being good: said with what was seen, for somebody to listen.
        Sound::Untold { output: Some(output) } => Some(tf(
            "ready.checked.sound_untold_named",
            "The sound goes to {name}, which doesn't tell how loud it is: play something and listen",
            &[("name", &crate::i18n::quoted(&output))],
        )),
        Sound::Untold { output: None } => Some(
            t(
                "ready.checked.sound_untold",
                "There is a sound output, which doesn't tell how loud it is: play something and listen",
            )
            .to_owned(),
        ),
        Sound::Unknown(why) => {
            look.unchecked(Unchecked::Sound { why });
            None
        }
    };
    look.did(Area::Sound, seen);
}

/// The passages made so far, for the screens with a theme of their own, which show the same
/// slides; and the Bibles read for them.
#[derive(Default)]
struct Passages {
    bibles: HashMap<String, Result<Arc<sp_bible::Bible>, String>>,
    made: Vec<(crate::service::SavedPassage, Arc<Presentation>)>,
}

/// The slides of a deck, made if they have to be; `None` when that failed, which is said. A long
/// passage is split as the window splits it, so its slides are those the audience will see.
fn slides_of(
    look: &mut Look,
    deck: &DeckUse,
    fonts: &mut sp_render::Fonts,
    passages: &mut Passages,
) -> Option<Arc<Presentation>> {
    let layer = |slide: sp_model::Slide| {
        let mut one = sp_model::parse_song_text(&deck.name, "Verse 1\n-");
        one.groups.truncate(1);
        one.groups.iter_mut().for_each(|group| group.slides = vec![slide.clone()]);
        Some(Arc::new(one))
    };
    match &deck.deck {
        Deck::Song(song) => Some(song.clone()),
        Deck::Prop(slide) => layer((**slide).clone()),
        Deck::Message { words, look } => layer(crate::messages::slide(words, *look)),
        Deck::Passage(passage) => {
            // Said once, by the look the most screens have.
            let first = deck.screen.is_none();
            if first && !passage.missing.is_empty() {
                let bible = passage.missing.join(", ");
                look.found(Fault::BibleGone { name: deck.name.clone(), bible }, deck.goto);
            }
            if let Some((_, made)) = passages.made.iter().find(|(saved, _)| *saved == passage.saved) {
                return Some(made.clone());
            }
            let mut go_on = || look.on();
            let mut asking = match &passage.splitting_by {
                Some(by) => Asking::measuring_while(fonts, by, &mut go_on),
                None => Asking::nothing(),
            };
            match passage.make(&mut passages.bibles, &mut asking) {
                Ok(made) => {
                    let made = Arc::new(made);
                    passages.made.push((passage.saved.clone(), made.clone()));
                    Some(made)
                }
                Err(why) => {
                    if first {
                        look.found(Fault::PassageNotMade { name: deck.name.clone(), why }, deck.goto);
                    }
                    None
                }
            }
        }
    }
}

/// Measures the words of every slide that is shown, in the look its tile has, in that of each
/// audience screen with a theme of its own, and on the stage screens; and whether their fonts
/// are here. False when stopped.
fn look_at_words(look: &mut Look, tools: &Tools, facts: &Facts) -> bool {
    let mut fonts = None;
    let mut passages = Passages::default();
    let mut seen = HashSet::new();
    let mut slides_seen = HashSet::new();
    let mut fonts_said: HashSet<String> = HashSet::new();
    let mut small_in_themes: Vec<(&Theme, TooSmall)> = Vec::new();
    let stages: Vec<(&String, &sp_model::ThemeTemplate, Theme)> =
        facts.stages.iter().map(|(screen, layout)| (screen, layout, crate::stage::theme_for(layout))).collect();
    let overlay = crate::output::Overlay::default();
    let mut fonts_unsure = facts.fonts.is_empty() && !facts.decks.is_empty();
    if fonts_unsure {
        look.unchecked(Unchecked::Fonts);
    }
    for deck in &facts.decks {
        if !look.on() {
            return false;
        }
        let DeckUse { goto, own, name, theme, version, screen, .. } = deck;
        // The same song twice in a playlist, in the same look, is measured once.
        if let Deck::Song(song) = &deck.deck
            && !seen.insert((song.id, theme.id, *version))
        {
            continue;
        }
        let Some(made) = slides_of(look, deck, fonts.get_or_insert_with(&tools.fonts), &mut passages) else { continue };
        if !facts.fonts.is_empty() {
            let missing = (tools.missing_fonts)(&sp_model::fonts_used(&made, theme), &facts.fonts);
            if missing.is_none() && !fonts_unsure {
                fonts_unsure = true;
                look.unchecked(Unchecked::Fonts);
            }
            for font in missing.into_iter().flatten() {
                if fonts_said.insert(font.to_lowercase()) {
                    look.found(Fault::FontMissing { name: name.clone(), font }, *goto);
                }
            }
        }
        let mut order = made.order();
        order.sort_unstable();
        order.dedup();
        let shown: Vec<(usize, &sp_model::Slide)> = order
            .into_iter()
            .filter_map(|at| Some((at, made.slide(at)?.1)))
            .filter(|(_, slide)| slide.enabled)
            .collect();
        // The stage shows the slides as they are, whatever the audience's theme; a prop and a
        // message aren't on it.
        let on_stage = screen.is_none() && matches!(deck.deck, Deck::Song(_) | Deck::Passage(_));
        let last_row = last_row::Asked::of(deck);
        let mut hard = last_row::Hard::default();
        let mut long = Vec::new();
        let mut long_on_stage: Vec<Vec<usize>> = vec![Vec::new(); stages.len()];
        for (nth, (at, slide)) in shown.iter().enumerate() {
            if !look.on() {
                return false;
            }
            let slide = crate::links::at_rest(slide, &facts.timers);
            let fonts = fonts.get_or_insert_with(&tools.fonts);
            let versioned = version.and_then(|version| theme.slide_in_version(&slide, version));
            slides_seen.insert((made.id, *at));
            let drawn = versioned.as_ref().unwrap_or(&slide);
            if sp_render::words_overflow(fonts, drawn, theme) {
                long.push(*at);
            } else if let Some(asked) = &last_row {
                hard.look_at(fonts, asked, drawn, theme, *at);
            }
            if on_stage {
                let next = shown.get(nth + 1).map(|(_, next)| *next);
                let about = crate::stage::About { title: Some(made.title.clone()), group: None };
                for ((_, layout, theme), long) in stages.iter().zip(&mut long_on_stage) {
                    let stage = crate::stage::slide(Some(&slide), next, &overlay, &about, layout);
                    if sp_render::words_overflow(fonts, &stage, theme) {
                        long.push(*at);
                    }
                }
            }
        }
        let go = |first: usize| {
            if let (true, Goto::Item(item, _)) = (own, goto) { Goto::Item(*item, Some(first)) } else { *goto }
        };
        // As on the tiles: in the order sung, under an arrangement.
        let sung = made.sung().map(|(sung, _)| sung);
        let number = |at: usize| {
            let step = sung.as_ref().and_then(|sung| sung.iter().find(|one| one.slide == at)).map(|one| one.step);
            step.unwrap_or(at) + 1
        };
        let numbered = |long: &[usize]| long.iter().map(|at| number(*at)).collect::<Vec<_>>();
        let name = || name.clone();
        // The Bible's words aren't shortened, and are split already: their box is what is changed.
        let passage = matches!(deck.deck, Deck::Passage(_));
        if let Some(first) = long.first() {
            let slides = numbered(&long);
            let fault = match screen.clone() {
                Some(screen) if passage => Fault::PassageTooLongOn { name: name(), screen, stage: false, slides },
                Some(screen) => Fault::WordsTooLongOn { name: name(), screen, slides },
                None if passage => Fault::PassageTooLong { name: name(), slides },
                None => Fault::WordsTooLong { name: name(), slides },
            };
            look.found(fault, if passage { Goto::Theme(theme.id) } else { go(*first) });
        }
        if let (Some(lowest), Some(cure)) = (hard.slides.iter().min_by_key(|at| number(**at)), hard.cure) {
            let mut slides = numbered(&hard.slides);
            slides.sort_unstable();
            look.found(Fault::HardToRead { name: name(), slides, cure }, go(*lowest));
        }
        for what in hard.in_theme {
            if !small_in_themes.iter().any(|(said, of_it)| said.id == theme.id && *of_it == what) {
                small_in_themes.push((theme, what));
            }
        }
        for ((screen, ..), long) in stages.iter().zip(&long_on_stage) {
            if let Some(first) = long.first() {
                let (screen, slides) = ((*screen).clone(), numbered(long));
                if passage {
                    let fault = Fault::PassageTooLongOn { name: name(), screen, stage: true, slides };
                    look.found(fault, Goto::Stage);
                } else {
                    look.found(Fault::WordsTooLongOn { name: name(), screen, slides }, go(*first));
                }
            }
        }
    }
    // Named only where there is more than one to tell apart.
    let several = small_in_themes.iter().any(|(theme, _)| theme.id != small_in_themes[0].0.id);
    for (theme, what) in small_in_themes {
        let theme_name = several.then(|| theme.name.clone());
        look.found(Fault::ThemeTooSmall { what, theme: theme_name }, Goto::Theme(theme.id));
    }
    let measured = slides_seen.len() as u64;
    let words = if measured == 0 {
        t("ready.checked.no_words", "No slides with words").to_owned()
    } else {
        tn("ready.checked.words", measured, "The words on {n} slide", "The words on {n} slides", &[])
    };
    look.did(Area::Words, Some(words));
    true
}

fn look_at_files(look: &mut Look, tools: &Tools, files: &[FileUse]) {
    let mut seen = HashSet::new();
    let (mut unknown, mut sounding) = (0, 0);
    let mut needs_ffmpeg: HashMap<String, bool> = HashMap::new();
    let mut needs = |path: &Path| {
        let ending = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
        *needs_ffmpeg.entry(ending).or_insert_with(|| (tools.needs_ffmpeg)(path))
    };
    let not_looked_at = Known::Video(Plays::Unknown);
    // Those that change while they are looked at, and how the others were before.
    let (mut copying, mut stamps) = (Vec::new(), Vec::new());
    for file in files {
        if !seen.insert(&file.path) {
            continue;
        }
        if !look.on() {
            return;
        }
        lock(&look.shared).file = Some(file.name.clone());
        let name = file.name.clone();
        let stamp = Stamp::of(&file.path);
        let state = (tools.file)(&file.path, file.kind, &look.wanted);
        // One only in the cloud isn't opened, not even to see whether another program has it.
        let changing = !matches!(state, FileState::Missing | FileState::InCloud)
            && (file.known == Known::Copying || (tools.copying)(&file.path));
        // Its reading may have ended because nobody waits for it any more: that says nothing of it.
        if !look.wanted.still() {
            return;
        }
        // What is said of half a file is said of no whole one: neither good nor "add a good copy".
        if changing {
            lock(&look.shared).file = None;
            copying.push(name);
            continue;
        }
        stamps.push((file, stamp));
        let video = file.kind == FileKind::Video;
        // Saved again under its name since the media bin looked: what it found was of another file.
        let again = video && file.looked.is_some() && stamp.is_some() && file.looked != stamp;
        if again {
            lock(&look.shared).saved_again.push(file.path.clone());
        }
        let fault = match (state, if again { &not_looked_at } else { &file.known }) {
            (FileState::Missing | FileState::Broken | FileState::InCloud, _) if file.kind == FileKind::OtherSound => {
                Some(Fault::OtherMusic { name, list: file.list.clone().unwrap_or_default() })
            }
            (FileState::Missing, _) => Some(Fault::FileMissing { name }),
            (FileState::InCloud, _) => Some(Fault::FileInCloud { name }),
            (FileState::Broken, _) if file.kind == FileKind::Sound => Some(Fault::SoundCantPlay { name }),
            (FileState::Broken, _) => Some(Fault::FileBroken { name }),
            (FileState::Good, Known::Video(Plays::No(said))) => Some(Fault::VideoCantPlay { name, said: said.clone() }),
            (FileState::Good, Known::Video(Plays::Poorly(said))) => Some(Fault::VideoPoor { name, said: said.clone() }),
            // Before what the media bin couldn't read: without FFmpeg it couldn't read a good one.
            (FileState::Good, _) if video && needs(&file.path) => {
                Some(Fault::VideoCantPlay { said: gather::needs_ffmpeg(&name), name })
            }
            (FileState::Good | FileState::Cut, Known::Unreadable) => Some(Fault::FileBroken { name }),
            (FileState::Cut, _) => Some(Fault::PictureCut { name }),
            // One the media bin had lost and that is back has not been looked at again either.
            (FileState::Good, Known::Video(Plays::Unknown) | Known::Missing) if video => {
                unknown += 1;
                None
            }
            (FileState::Good, _) => {
                sounding += u64::from(file.kind == FileKind::Sound);
                None
            }
        };
        lock(&look.shared).file = None;
        if let Some(fault) = fault {
            look.found(fault, file.goto);
        }
    }
    // One that another program went on writing meanwhile was looked at before it was whole.
    for (file, stamp) in stamps {
        if !look.on() {
            return;
        }
        lock(&look.shared).file = Some(file.name.clone());
        if Stamp::of(&file.path) != stamp {
            copying.push(file.name.clone());
        }
        lock(&look.shared).file = None;
    }
    if let Some(name) = copying.first() {
        look.unchecked(Unchecked::Copying { name: name.clone(), count: copying.len() as u64 });
    }
    if unknown > 0 {
        look.unchecked(Unchecked::Videos { count: unknown });
    }
    if sounding > 0 {
        // Its end may be missing for good, which only playing it all would tell.
        let words = tn(
            "ready.checked.sounds",
            sounding,
            "The beginning of {n} sound file, which plays",
            "The beginnings of {n} sound files, which play",
            &[],
        );
        lock(&look.shared).report.checked.push((Area::Files, words));
    }
    let n = seen.len() as u64;
    let words = if n == 0 {
        t("ready.checked.no_files", "No picture, video or sound files").to_owned()
    } else {
        tn("ready.checked.files", n, "{n} picture, video or sound file", "{n} picture, video and sound files", &[])
    };
    look.did(Area::Files, Some(words));
}

/// Whether a file is there and can be used: its record, its first and last bytes, of a picture
/// its head (one whose end says nothing is read whole), and of a sound its first piece, decoded.
/// A file only in the cloud is never opened, which would fetch it.
fn look_at_file(path: &Path, kind: FileKind, wanted: &Wanted) -> FileState {
    use std::io::{Read, Seek, SeekFrom};
    let meta = match std::fs::metadata(path) {
        Ok(meta) => meta,
        Err(_) => return FileState::Missing,
    };
    if !meta.is_file() || meta.len() == 0 {
        return FileState::Broken;
    }
    if crate::find_songs::only_in_cloud(path) {
        return FileState::InCloud;
    }
    let ends = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let mut first = [0_u8; 16];
        file.read_exact(&mut first[..meta.len().min(16) as usize])?;
        let tail = meta.len().min(64 * 1024);
        file.seek(SeekFrom::End(-(tail as i64)))?;
        let mut last = Vec::new();
        file.take(tail).read_to_end(&mut last)?;
        Ok(last)
    };
    let Ok(last) = ends() else { return FileState::Broken };
    match kind {
        FileKind::Picture => {}
        FileKind::Video | FileKind::OtherSound => return FileState::Good,
        FileKind::Sound if crate::audio::sounds(path) => return FileState::Good,
        FileKind::Sound => return FileState::Broken,
    }
    // The end of a picture cut short (a copy that stopped) isn't there: then it is read whole, as
    // some programs leave the end out of a good one.
    let ending = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
    let holds = |mark: &[u8]| last.windows(mark.len()).any(|part| part == mark);
    let whole = match ending.as_str() {
        "png" => holds(b"IEND"),
        "jpg" | "jpeg" => holds(&[0xff, 0xd9]),
        "webp" | "bmp" | "gif" => true,
        // HEIC, TIFF and the like: read whole too.
        _ => false,
    };
    let opens = crate::media::picture_size(path).is_ok()
        && (whole || crate::media::read_picture(path, 64, false, wanted).is_ok())
        && !crate::picture_reading::holds_nothing(path);
    match crate::picture_reading::cut_short(path) {
        _ if !opens => FileState::Broken,
        Ok(true) => FileState::Cut,
        _ => FileState::Good,
    }
}

/// Who asked for a check.
enum Asker {
    Window,
    /// Its reply, and who reads it.
    Command(Box<dyn FnOnce(Reply)>, Reader),
}

impl Asker {
    fn is_window(&self) -> bool {
        matches!(self, Asker::Window)
    }

    /// Its reply, if it is a command.
    fn answer(self, reply: Reply) {
        if let Asker::Command(send, _) = self {
            send(reply);
        }
    }
}

struct Running {
    place: Place,
    /// What the check began with.
    basis: Basis,
    shared: Shared,
    wanted: Wanted,
    began: Instant,
    limit: Duration,
    /// All who are given its report.
    askers: Vec<Asker>,
}

/// How many checks may wait for the one running, and how many commands for any.
const MOST_WAITING: usize = 8;
const MOST_ASKING: usize = 32;
/// A question joins a check that began no longer ago than this: one that has gone on for longer
/// may have looked at a file before somebody put it right.
const JUST_BEGUN: Duration = Duration::from_secs(1);
/// After a check the next one a command asks for waits as long as that one took, and at most
/// this: whoever asks again and again has the computer at work half the time at most. A person
/// at the window never waits for it.
const REST_BETWEEN: Duration = Duration::from_secs(2);

/// The playlist to check: its place, and its name, by which it is found if the playlists were
/// put in another order while the check waited.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    at: usize,
    name: String,
}

/// How often what a report in the window stands on is compared with what is so now, and how
/// often the computer is asked about its sound for that. (On Linux each time starts four programs.)
const LOOK_AGAIN: Duration = Duration::from_secs(1);
const LISTEN_AGAIN: Duration = Duration::from_secs(if cfg!(target_os = "linux") { 15 } else { 3 });

/// The report the window shows, watched until something it stands on changes.
struct Watch {
    at: Place,
    basis: Basis,
    sound: Option<Sound>,
    /// How the sound is now, as a thread of its own heard.
    heard: Arc<Mutex<Option<Sound>>>,
    listening: Arc<AtomicBool>,
    next: Instant,
    listen: Instant,
}

/// The checks asked for: one at a time.
#[derive(Default)]
pub struct Checks {
    /// The report the window shows.
    watch: Option<Watch>,
    running: Option<Running>,
    /// Those that wait for the one running, the window's first.
    waiting: VecDeque<(Place, Vec<Asker>)>,
    /// No check for a command begins before this.
    rest: Option<Instant>,
    /// Held while the files are looked at, by a check that a drive may keep waiting for ever.
    drive: Arc<AtomicBool>,
}

impl Checks {
    fn begin(
        &mut self,
        place: Place,
        mut facts: Facts,
        tools: Tools,
        askers: Vec<Asker>,
        wake: impl FnOnce() + Send + 'static,
    ) {
        let basis = facts.basis();
        facts.report.at = Some(crate::when::now());
        let wanted = Wanted::default();
        let shared: Shared = Arc::new(Mutex::new(Progress {
            report: facts.report.clone(),
            left: ON_THE_THREAD.to_vec(),
            ..Progress::default()
        }));
        let limit = if facts.live { LIMIT_WHILE_LIVE } else { LIMIT };
        let (own, still, drive) = (shared.clone(), wanted.clone(), self.drive.clone());
        let started = std::thread::Builder::new().name("ready check".to_owned()).spawn(move || {
            look(facts, &tools, &own, &still, &drive);
            lock(&own).done = true;
            wake();
        });
        if started.is_err() {
            lock(&shared).done = true;
        }
        self.running = Some(Running { place, basis, shared, wanted, began: Instant::now(), limit, askers });
    }

    /// The report of the check running, once it is done or its time is up, with the
    /// check itself: who asked, and what it began with. When to look again otherwise.
    fn take(&mut self, now: Instant) -> Result<(Report, Running), Option<Instant>> {
        let Some(running) = &self.running else { return Err(None) };
        let until = running.began + running.limit;
        if !lock(&running.shared).done && now < until {
            return Err(Some(until));
        }
        let Some(running) = self.running.take() else { return Err(None) };
        // A thread still at work ends at its next step; what it finds then is nobody's.
        running.wanted.let_go();
        let mut report = {
            let progress = lock(&running.shared);
            let mut report = progress.report.clone();
            for area in &progress.left {
                report.unchecked.push(match (&progress.file, area) {
                    (Some(name), Area::Files) => Unchecked::FileSlow { name: name.clone() },
                    _ => Unchecked::TooLong { area: *area },
                });
            }
            report
        };
        report.took = now.duration_since(running.began);
        report.sort();
        self.rest = Some(now + report.took.min(REST_BETWEEN));
        Ok((report, running))
    }

    /// Puts a command's question to a check. It is given the report of the one running, when `same`
    /// says that this one has only just begun with everything as it is now; else that of the one
    /// waiting for this playlist, which is the next to begin after them. Hands it back when too
    /// many wait.
    fn ask(&mut self, place: Place, asker: Asker, same: bool) -> Result<(), Asker> {
        let all =
            self.running.iter().map(|running| &running.askers).chain(self.waiting.iter().map(|(_, askers)| askers));
        if all.map(Vec::len).sum::<usize>() >= MOST_ASKING {
            return Err(asker);
        }
        if same && let Some(running) = &mut self.running {
            running.askers.push(asker);
        } else if let Some((_, askers)) = self.waiting.iter_mut().find(|(at, _)| *at == place) {
            askers.push(asker);
        } else if self.waiting.len() >= MOST_WAITING {
            return Err(asker);
        } else {
            self.waiting.push_back((place, vec![asker]));
        }
        Ok(())
    }

    /// Whether a check of this playlist has only just begun.
    fn just_begun(&self, place: &Place, now: Instant) -> Option<&Basis> {
        let running = self.running.as_ref()?;
        (running.place == *place && now.duration_since(running.began) < JUST_BEGUN).then_some(&running.basis)
    }

    /// The next check to begin now, if there is one.
    fn next_up(&mut self, now: Instant) -> Option<(Place, Vec<Asker>)> {
        if self.running.is_some() || self.resting(now).is_some() {
            return None;
        }
        self.waiting.pop_front()
    }

    /// Until when the check that waits is held back. (The window's is always the first.)
    fn resting(&self, now: Instant) -> Option<Instant> {
        let (_, askers) = self.waiting.front()?;
        self.rest.filter(|rest| now < *rest && !askers.iter().any(Asker::is_window))
    }

    /// Whether the window waits for a check.
    #[cfg(test)]
    fn for_window(&self) -> bool {
        let running = self.running.iter().map(|running| &running.askers);
        running.chain(self.waiting.iter().map(|(_, askers)| askers)).flatten().any(Asker::is_window)
    }

    /// The window no longer waits: its check stops. One a command waits for too goes on.
    fn stop_window(&mut self) {
        self.watch = None;
        for askers in self.running.iter_mut().map(|running| &mut running.askers) {
            askers.retain(|asker| !asker.is_window());
        }
        for (_, askers) in &mut self.waiting {
            askers.retain(|asker| !asker.is_window());
        }
        self.waiting.retain(|(_, askers)| !askers.is_empty());
        if let Some(running) = self.running.take_if(|running| running.askers.is_empty()) {
            running.wanted.let_go();
        }
    }

    /// Everybody who waits, as the app quits. Nothing runs any more.
    fn end(&mut self) -> Vec<Asker> {
        let running = self.running.take().map(|running| {
            running.wanted.let_go();
            running.askers
        });
        let waiting = std::mem::take(&mut self.waiting).into_iter().map(|(_, askers)| askers);
        running.into_iter().chain(waiting).flatten().collect()
    }
}

impl crate::App {
    /// `ready [PLAYLIST]`: the reply comes when the check is done (`tick_ready`). It opens
    /// nothing in the window and leaves the playlist open there as it is. `args` are the words
    /// after `ready`.
    pub(crate) fn ctl_ready(&mut self, args: &[String]) -> Result<Reply, String> {
        let typed = args.join(" ");
        let list = (!typed.trim().is_empty()).then_some(typed.as_str());
        let reader = Reader::of(self.mcp_call, self.remote_call.then(|| self.remote_from.unwrap_or_default()));
        self.ready_reply_due = Some((self.playlist_at_for_cli(list)?, reader));
        Ok(Reply::done(""))
    }

    /// Holds a command's reply until the check it asked for is done.
    pub(crate) fn hold_ready_reply(&mut self, (list, reader): (usize, Reader), send: impl FnOnce(Reply) + 'static) {
        let asker = Asker::Command(Box::new(send), reader);
        let Some(place) = self.ready_place(list) else { return asker.answer(not_ready()) };
        // (Everything is only gathered again when a check has just begun.)
        let same = self
            .ready_checks
            .just_begun(&place, Instant::now())
            .is_some_and(|basis| self.ready_facts_of(&place).is_some_and(|facts| facts.basis() == *basis));
        if let Err(asker) = self.ready_checks.ask(place, asker, same) {
            let busy = t("ready.busy", "Other checks are waiting already. Ask again in a moment.");
            asker.answer(Reply::refused(crate::commands::codes::Code::Busy, busy).retry_after(Duration::from_secs(2)));
            return;
        }
        self.next_ready();
    }

    fn ready_place(&self, at: usize) -> Option<Place> {
        let name = self.running.as_ref()?.home_state.services.list.get(at)?.name.clone();
        Some(Place { at, name })
    }

    /// Everything the check of a playlist begins with, as it is now.
    fn ready_facts_of(&self, place: &Place) -> Option<Facts> {
        let list = &self.running.as_ref()?.home_state.services.list;
        let there = list.get(place.at).is_some_and(|playlist| playlist.name == place.name);
        let at = if there { place.at } else { list.iter().position(|playlist| playlist.name == place.name)? };
        self.ready_facts(at)
    }

    /// Begins the next check that waits, when none runs: with everything as it is now, not as it
    /// was when it was asked for.
    fn next_ready(&mut self) {
        while let Some((place, askers)) = self.ready_checks.next_up(Instant::now()) {
            let window = askers.iter().any(Asker::is_window);
            let Some(facts) = self.ready_facts_of(&place) else {
                askers.into_iter().for_each(|asker| asker.answer(not_ready()));
                if window && let Some(sheet) = self.running.as_mut().and_then(|now| now.home_state.ready_sheet.as_mut())
                {
                    sheet.stopped();
                }
                continue;
            };
            if window {
                self.ready_checks.watch = None;
            }
            let waker = self.waker.clone();
            self.ready_checks.begin(place, facts, Tools::real(), askers, move || {
                if let Some(waker) = waker {
                    let _ = waker.send_event(crate::AppEvent::ReadyChecked);
                }
            });
        }
    }

    /// Takes the report in the window back once something it stands on has changed: the screens,
    /// the sound, the playlist, or anything else the app knows of. Says when to look again.
    fn watch_ready(&mut self, now: Instant) -> Option<Instant> {
        let mut watch = self.ready_checks.watch.take()?;
        let heard = watch.heard.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mut changed = heard.is_some_and(|heard| Some(heard) != watch.sound);
        if now >= watch.next {
            watch.next = now + LOOK_AGAIN;
            changed |= self.ready_facts_of(&watch.at).is_none_or(|facts| facts.basis() != watch.basis);
        }
        if changed {
            if let Some(running) = self.running.as_mut() {
                if let Some(sheet) = running.home_state.ready_sheet.as_mut() {
                    sheet.changed();
                }
                running.home_window.request_redraw();
            }
            return None;
        }
        if now >= watch.listen && !watch.listening.swap(true, Ordering::AcqRel) {
            watch.listen = now + LISTEN_AGAIN;
            let (heard, listening, waker) = (watch.heard.clone(), watch.listening.clone(), self.waker.clone());
            let started = std::thread::Builder::new().name("ready sound".to_owned()).spawn(move || {
                *heard.lock().unwrap_or_else(PoisonError::into_inner) = Some(sound::look());
                listening.store(false, Ordering::Release);
                if let Some(waker) = waker {
                    let _ = waker.send_event(crate::AppEvent::ReadyChecked);
                }
            });
            if started.is_err() {
                watch.listening.store(false, Ordering::Release);
            }
        }
        let next = watch.next;
        self.ready_checks.watch = Some(watch);
        Some(next)
    }

    /// Opens something of the computer's own, at a person's press. A test copy never does.
    fn open_for_ready(&mut self, what: &str, open: impl FnOnce() -> std::io::Result<()>) {
        let quiet = self.quiet() || crate::testing_aids::test_copy();
        crate::applog::event("ready", &format!("{} {what}", if quiet { "would open" } else { "opening" }));
        if quiet {
            return;
        }
        if let (Err(error), Some(running)) = (open(), self.running.as_mut()) {
            running.home_state.notices.trouble(tf(
                "ready.not_opened",
                "That couldn't be opened on this computer: {error}",
                &[("error", &error.to_string())],
            ));
        }
    }

    /// Takes what the window asked, and hands over the report of a check that is done or whose
    /// time is up. Says when to look again.
    pub(crate) fn tick_ready(&mut self, quitting: bool) -> Option<Instant> {
        if quitting {
            for asker in self.ready_checks.end() {
                asker.answer(Reply::failed(t("ready.quit", "The check was stopped: SoftPresenter is quitting.")));
            }
            return None;
        }
        let asked = self.running.as_mut().map(|running| {
            let state = &mut running.home_state;
            state.ready_sheet.as_mut().map(|sheet| sheet.take_ask(&state.services))
        });
        match asked.flatten() {
            Some(Some(crate::home::ReadyAsk::Check(list))) => {
                self.ready_checks.stop_window();
                if let Some(place) = self.ready_place(list) {
                    self.ready_checks.waiting.push_front((place, vec![Asker::Window]));
                }
            }
            // The person's own press; the answer changes what the report stands on.
            Some(Some(crate::home::ReadyAsk::Camera)) => self.look_at_camera(true, false),
            Some(Some(crate::home::ReadyAsk::SoundSettings)) => self.open_for_ready("sound", sound::open_settings),
            Some(Some(crate::home::ReadyAsk::Folder)) => self.open_for_ready("folder", || {
                let folder = crate::bible_store::data_dir().ok_or(std::io::ErrorKind::NotFound)?;
                crate::file_window::open_folder(&folder)
            }),
            Some(Some(crate::home::ReadyAsk::Stop)) => self.ready_checks.stop_window(),
            Some(None) => {}
            // The sheet was closed: nobody waits for its check.
            None => self.ready_checks.stop_window(),
        }
        match self.ready_checks.take(Instant::now()) {
            // (A command's check, with the window's own report still watched.)
            Err(Some(again)) => return self.watch_ready(Instant::now()).into_iter().chain([again]).min(),
            Err(None) => {}
            Ok((report, Running { place: at, basis, askers, shared, .. })) => {
                let saved_again = std::mem::take(&mut lock(&shared).saved_again);
                for video in saved_again {
                    self.media_check.again(&video);
                }
                let (found, unchecked) = (report.findings.len(), report.not_checked().len());
                crate::applog::event(
                    "ready",
                    &format!(
                        "checked {} items in {} ms: {found} found, {unchecked} not checked",
                        report.items,
                        report.took.as_millis()
                    ),
                );
                let mut window = false;
                for asker in askers {
                    match asker {
                        Asker::Command(send, reader) => send(report.reply(reader)),
                        Asker::Window => window = true,
                    }
                }
                if window {
                    let now = Instant::now();
                    let (heard, listening) = Default::default();
                    let (next, listen, sound) = (now, now + LISTEN_AGAIN, report.sound.clone());
                    self.ready_checks.watch = Some(Watch { at, basis, sound, heard, listening, next, listen });
                    if let Some(running) = self.running.as_mut() {
                        let state = &mut running.home_state;
                        let time = report.at.as_ref().map_or_else(String::new, |at| {
                            let [hour, minute, _] = crate::when::hms(at.time()).map(|n| n as u8);
                            state.clock.known().time_of_day(hour, minute, 0)
                        });
                        if let Some(sheet) = state.ready_sheet.as_mut() {
                            sheet.done(report, time);
                        }
                        running.home_window.request_redraw();
                    }
                }
            }
        }
        self.next_ready();
        let until = self.ready_checks.running.as_ref().map(|running| running.began + running.limit);
        let rested = self.ready_checks.resting(Instant::now());
        self.watch_ready(Instant::now()).into_iter().chain(until).chain(rested).min()
    }
}

fn not_ready() -> Reply {
    Reply::refused(crate::commands::codes::Code::NotReady, "The app isn't ready.").retry_after(Duration::from_secs(1))
}

/// How many items a playlist has, in words, for the check's own list.
fn items_words(items: usize) -> String {
    tn("ready.checked.items", items as u64, "The playlist's {n} item", "The playlist's {n} items", &[])
}

/// Made-up reports for the testing aid that shows the sheet (`home::ready_sheet`).
pub fn made_up(word: &str) -> Option<Report> {
    let item = |at| Goto::Item(at, None);
    let named = |name: &str| name.to_owned();
    let found = |fault, goto| Finding { fault, goto };
    let on = |screen: &str, place: &str| {
        let (screen, place) = (crate::i18n::quoted(screen), crate::i18n::quoted(place));
        tf("ready.seen.display", "{screen} on {place}", &[("screen", &screen), ("place", &place)])
    };
    let checked = vec![
        (Area::Playlist, items_words(12)),
        (Area::Screens, on("Screen 1", "EPSON PJ")),
        (Area::Screens, on("Stage Screen 1", "LG TV")),
        (Area::Saving, t("ready.checked.saving", "Saving, and room on the disk").to_owned()),
        (
            Area::Sound,
            tf(
                "ready.checked.sound_named",
                "The sound goes to {name} and is turned up",
                &[("name", &crate::i18n::quoted("MacBook Pro Speakers"))],
            ),
        ),
        (Area::Words, tn("ready.checked.words", 64, "The words on {n} slide", "The words on {n} slides", &[])),
        (
            Area::Files,
            tn("ready.checked.files", 8, "{n} picture, video or sound file", "{n} picture, video and sound files", &[]),
        ),
        (Area::Notices, Area::Notices.name().to_owned()),
    ];
    let few = vec![
        found(
            Fault::Screen { name: named("Stage"), reason: "display_disconnected" },
            Goto::Settings(crate::home::Pane::Screens),
        ),
        found(Fault::SoundMuted { output: Some(named("MacBook Pro Speakers")) }, Goto::SoundSettings),
        found(Fault::CameraNotAsked { name: named("Camera 1") }, Goto::AskForCamera),
        found(Fault::WordsTooLong { name: named("Holy, Holy, Holy"), slides: vec![3] }, Goto::Item(2, Some(2))),
    ];
    let mut report = Report { playlist: named("Sunday"), items: 12, checked, ..Report::default() };
    match word {
        "good" => {}
        "good-untold" => {
            let untold = tf(
                "ready.checked.sound_untold_named",
                "The sound goes to {name}, which doesn't tell how loud it is: play something and listen",
                &[("name", &crate::i18n::quoted("HDMI"))],
            );
            for (area, words) in &mut report.checked {
                if *area == Area::Sound {
                    words.clone_from(&untold);
                }
            }
        }
        "good-but" => report.unchecked = vec![Unchecked::Videos { count: 2 }, Unchecked::WebPages { count: 1 }],
        "few" | "changed" => report.findings = few,
        "newest" => {
            let wall = Goto::Screen(Uuid::nil());
            report.findings = vec![
                found(Fault::TestPictureOn { name: named("Wall") }, wall),
                found(Fault::PartDoesntFit { name: named("Wall") }, wall),
                found(Fault::AirPlayOff, Goto::Settings(crate::home::Pane::PhoneScreens)),
                found(Fault::ComingIn, Goto::Again),
                found(Fault::AboutToRestart, Goto::Again),
            ];
            report.unchecked = vec![Unchecked::AirPlayWaiting];
        }
        "many" => {
            report.findings = few;
            for at in 1..=5 {
                report.findings.push(found(Fault::FileMissing { name: format!("Announcement {at}.png") }, item(at)));
            }
            for name in ["Amazing Grace", "Be Thou My Vision", "Crown Him with Many Crowns"] {
                report
                    .findings
                    .push(found(Fault::WordsTooLong { name: named(name), slides: vec![2, 4] }, Goto::Item(4, Some(1))));
            }
            report.findings.extend([
                found(Fault::RoomNotConnected { name: named("Overflow") }, Goto::Again),
                found(Fault::SongGone { name: named("Abide with Me") }, item(6)),
                found(Fault::InputGone { name: named("STREAM-PC") }, item(7)),
                found(Fault::BibleGone { name: named("John 3:16"), bible: named("ASV") }, item(8)),
                found(
                    Fault::VideoCantPlay { name: named("Countdown.mov"), said: gather::needs_ffmpeg("Countdown.mov") },
                    item(9),
                ),
                found(Fault::DiskFull { free: named("640 MB") }, Goto::Folder),
                found(
                    Fault::StillOn {
                        what: crate::on_screen::OnScreen::NOTHING.with(crate::on_screen::Up::Picture).words(),
                    },
                    Goto::Window(Control::ClearAll),
                ),
                found(Fault::PlaceLeft { name: named("Sermon slides") }, item(10)),
                found(Fault::Notices { count: 2 }, Goto::Notices),
            ]);
            report.unchecked = vec![Unchecked::Videos { count: 2 }, Unchecked::WebPages { count: 1 }];
        }
        _ => return None,
    }
    report.sort();
    Some(report)
}

#[cfg(test)]
mod tests;
