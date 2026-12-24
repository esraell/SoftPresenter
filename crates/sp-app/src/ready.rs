//! "Ready for the service?": one look at everything the open playlist needs, for a volunteer ten
//! minutes before the service. It says "All good", or lists what to fix, the worst first.
//!
//! - **It changes nothing on the screens.** No picture, sound or test pattern is shown or played,
//!   no video is opened to play, no camera or web page is opened, and nothing is written to the
//!   sound desk or the switcher: what the app already knows of them is read.
//! - **It is honest.** What couldn't be checked is said ([`Unchecked`]), also beside "All good".
//! - **Off the window's thread.** The app's own state is taken in at once ([`gather`]); the files,
//!   the disk, the sound and the words are looked at on a thread of its own, which rests as long
//!   as it works while something is on the screens, stops when told to, and has a time limit: a
//!   drive that doesn't answer leaves the files unchecked, never the window waiting.
//! - One place for the window's key ([`crate::home::ReadySheet`]) and `ready` on the command line.

mod gather;
mod sound;
mod words;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sp_model::{Presentation, Theme, Uuid};

use crate::control::Reply;
use crate::i18n::{Language, english_of, t, tn, with_language};
pub use sound::Sound;
pub use words::{Fault, Level, Unchecked};

/// How long a check may take, and with something on the screens, when it rests half the time:
/// less than a command waits for its answer.
const LIMIT: Duration = Duration::from_secs(8);
const LIMIT_WHILE_LIVE: Duration = Duration::from_secs(12);
/// Under this much room on the disk, it is almost full; under the second, getting there.
const ALMOST_FULL: u64 = 1 << 30;
const GETTING_FULL: u64 = 5 << 30;
/// Up to this many faults of one kind are each a line of the window's list; more are one line.
const EACH_SAID: usize = 2;

/// What the check covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    Playlist,
    Screens,
    Sound,
    Files,
    Words,
    Saving,
    Notices,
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

/// The place in the window where a fault is put right. Going there is the person's press alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    /// An item of the playlist checked, and a slide of it.
    Item(usize, Option<usize>),
    Settings(crate::home::Pane),
    Audio,
    Notices,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub fault: Fault,
    pub goto: Option<Goto>,
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The playlist's name, and how many items it has.
    pub playlist: String,
    pub items: usize,
    /// The worst first.
    pub findings: Vec<Finding>,
    /// What was looked at, in words.
    pub checked: Vec<(Area, String)>,
    pub unchecked: Vec<Unchecked>,
    pub took: Duration,
}

/// One line of the window's list: a fault, or several of one kind in one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub level: Level,
    pub text: String,
    pub goto: Option<Goto>,
}

impl Report {
    fn sort(&mut self) {
        self.findings.sort_by_key(|finding| finding.fault.level());
    }

    /// The findings as the window lists them.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut said = HashSet::new();
        for finding in &self.findings {
            let kind = std::mem::discriminant(&finding.fault);
            let many = self.findings.iter().filter(|other| std::mem::discriminant(&other.fault) == kind).count();
            let folded = (many > EACH_SAID).then(|| finding.fault.text_of_many(many as u64)).flatten();
            let text = match folded {
                Some(_) if !said.insert(finding.fault.code()) => continue,
                Some(text) => text,
                None => finding.fault.text(),
            };
            lines.push(Line { level: finding.fault.level(), text, goto: finding.goto });
        }
        lines
    }

    /// The first line: never "All good" alone when something couldn't be checked.
    pub fn headline(&self) -> String {
        let fix = self.findings.iter().filter(|finding| finding.fault.level() == Level::Fix).count() as u64;
        let found = self.findings.len() as u64;
        let unchecked = self.unchecked.len() as u64;
        if fix > 0 {
            tn("ready.head.fix", fix, "{n} thing to fix", "{n} things to fix", &[])
        } else if found > 0 {
            tn("ready.head.look", found, "{n} thing to look at", "{n} things to look at", &[])
        } else if unchecked > 0 {
            tn(
                "ready.head.good_but",
                unchecked,
                "All good, {n} thing couldn't be checked",
                "All good, {n} things couldn't be checked",
                &[],
            )
        } else {
            t("ready.head.good", "All good").to_owned()
        }
    }

    /// The report as a command's reply. For `sp` its data is in English whatever the app speaks,
    /// as every command's is (the text is put back into English as it is written); a `page` has
    /// it in the app's language.
    pub fn reply(&self, page: bool) -> Reply {
        let text = self.reply_text();
        let data = if page {
            self.data(&|text| text)
        } else {
            with_language(Language::English, || self.data(&|text| english_of(&text)))
        };
        Reply::with(text, data)
    }

    fn reply_text(&self) -> String {
        let mut text = format!("{}: {}", self.playlist, self.headline());
        for finding in &self.findings {
            text.push_str(&format!("\n- {}", finding.fault.text()));
        }
        if !self.unchecked.is_empty() {
            text.push_str(&format!("\n{}:", unchecked_heading()));
            for unchecked in &self.unchecked {
                text.push_str(&format!("\n- {}", unchecked.text()));
            }
        }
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
                if let Some(Goto::Item(item, slide)) = finding.goto {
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
        let unchecked: Vec<_> =
            self.unchecked.iter().map(|one| serde_json::json!({"code": one.code(), "text": say(one.text())})).collect();
        serde_json::json!({
            "playlist": self.playlist,
            "items": self.items,
            "all_good": self.findings.is_empty(),
            "all_checked": self.unchecked.is_empty(),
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

/// What the app knew of a file before it was looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Known {
    #[default]
    Nothing,
    /// The media bin read it and couldn't.
    Unreadable,
    /// A video: whether this computer can play it.
    Video(Plays),
}

/// Whether this computer plays a video, as the check at import found ([`gather::plays`]), with
/// the whole line to say of one that doesn't.
// `Yes` and `Poorly` are made in tests alone until the check of videos as they are added is joined to this.
#[cfg_attr(not(test), allow(dead_code))]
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
}

/// A file the playlist uses.
#[derive(Clone, Debug)]
pub struct FileUse {
    pub path: PathBuf,
    pub name: String,
    pub kind: FileKind,
    pub known: Known,
    pub goto: Option<Goto>,
}

/// How a file is, looked at without playing or showing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileState {
    Good,
    Missing,
    Broken,
    InCloud,
}

pub enum Deck {
    Song(Arc<Presentation>),
    Passage(Box<crate::bible::PassageToMake>),
}

/// Slides whose words are to be measured.
pub struct DeckUse {
    pub item: usize,
    pub name: String,
    pub deck: Deck,
    pub theme: Arc<Theme>,
    /// The theme version it is shown in.
    pub version: Option<Uuid>,
}

/// What the check begins with: the app's state, taken in on the window's thread.
#[derive(Default)]
pub struct Facts {
    /// What that state said already, with the playlist's name.
    pub report: Report,
    pub files: Vec<FileUse>,
    pub decks: Vec<DeckUse>,
    pub timers: Vec<crate::timers::Timer>,
    /// Something is on the screens: the check rests half the time.
    pub live: bool,
}

/// What the thread asks of the computer: the real thing, or a test's.
pub struct Tools {
    pub file: Box<dyn Fn(&Path, FileKind) -> FileState + Send>,
    pub sound: Box<dyn Fn() -> Sound + Send>,
    /// Free room where the library is.
    pub free: Box<dyn Fn() -> Option<u64> + Send>,
    pub save: Box<dyn Fn() -> Result<(), String> + Send>,
    pub fonts: Box<dyn Fn() -> sp_render::Fonts + Send>,
}

impl Tools {
    fn real() -> Tools {
        Tools {
            file: Box::new(look_at_file),
            sound: Box::new(sound::look),
            free: Box::new(|| crate::pack::free_space(&crate::bible_store::data_dir()?)),
            save: Box::new(|| crate::room_in_not_saved().map_err(|error| crate::notices::write_problem(&error))),
            fonts: Box::new(sp_render::Fonts::new),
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
    done: bool,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Progress> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The thread's own look, step by step, telling `shared` as it goes.
struct Look {
    shared: Shared,
    stop: Arc<AtomicBool>,
    live: bool,
    worked_since: Instant,
}

impl Look {
    /// Between two pieces of work: rests as long as it worked while something is on the screens,
    /// and says whether to go on.
    fn on(&mut self) -> bool {
        let worked = self.worked_since.elapsed();
        if self.live && worked >= Duration::from_millis(2) {
            std::thread::sleep(worked.min(Duration::from_millis(100)));
        }
        if worked >= Duration::from_millis(2) {
            self.worked_since = Instant::now();
        }
        !self.stop.load(Ordering::Relaxed)
    }

    fn found(&self, fault: Fault, goto: Option<Goto>) {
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

/// Looks at everything that isn't the app's own state. `drive` is held by the check that looks at
/// the files, and stays held by one a drive keeps waiting.
fn look(facts: Facts, tools: &Tools, shared: &Shared, stop: &Arc<AtomicBool>, drive: &AtomicBool) {
    let Facts { files, decks, timers, live, .. } = facts;
    let mut look = Look { shared: shared.clone(), stop: stop.clone(), live, worked_since: Instant::now() };
    look_at_saving(&look, tools);
    if !look.on() {
        return;
    }
    look_at_sound(&look, tools);
    if !look.on() || !look_at_words(&mut look, tools, decks, &timers) {
        return;
    }
    if drive.swap(true, Ordering::AcqRel) {
        if !files.is_empty() {
            look.unchecked(Unchecked::FilesWaiting);
        }
        look.did(Area::Files, None);
        return;
    }
    look_at_files(&mut look, tools, &files);
    drive.store(false, Ordering::Release);
}

fn look_at_saving(look: &Look, tools: &Tools) {
    match (tools.save)() {
        Err(why) => look.found(Fault::CantSave { why }, None),
        Ok(()) => match (tools.free)() {
            Some(free) if free < ALMOST_FULL => {
                look.found(Fault::DiskFull { free: crate::pack::size_words(free) }, None);
            }
            Some(free) if free < GETTING_FULL => {
                look.found(Fault::DiskLow { free: crate::pack::size_words(free) }, None);
            }
            _ => {}
        },
    }
    look.did(Area::Saving, Some(t("ready.checked.saving", "Saving, and room on the disk").to_owned()));
}

fn look_at_sound(look: &Look, tools: &Tools) {
    let said = |output: &Option<String>| match output {
        Some(output) => crate::i18n::tf(
            "ready.checked.sound_named",
            "The sound, out of {name}",
            &[("name", &crate::i18n::quoted(output))],
        ),
        None => t("ready.checked.sound", "The sound output").to_owned(),
    };
    let words = match (tools.sound)() {
        Sound::On { output } => Some(said(&output)),
        Sound::None => {
            look.found(Fault::NoSound, None);
            Some(said(&None))
        }
        Sound::Muted { output } => {
            let words = said(&output);
            look.found(Fault::SoundMuted { output }, None);
            Some(words)
        }
        Sound::Down { output } => {
            let words = said(&output);
            look.found(Fault::SoundDown { output }, None);
            Some(words)
        }
        Sound::Unknown(why) => {
            look.unchecked(Unchecked::Sound { why });
            None
        }
    };
    look.did(Area::Sound, words);
}

/// Measures the words of every slide that is shown, in the look its tile has. False when stopped.
fn look_at_words(look: &mut Look, tools: &Tools, decks: Vec<DeckUse>, timers: &[crate::timers::Timer]) -> bool {
    let mut fonts = None;
    let mut bibles = HashMap::new();
    let mut seen = HashSet::new();
    let mut measured = 0_u64;
    for DeckUse { item, name, deck, theme, version } in decks {
        if !look.on() {
            return false;
        }
        let deck = match deck {
            // The same song twice in a playlist, in the same look, is measured once.
            Deck::Song(song) if !seen.insert((song.id, theme.id, version)) => continue,
            Deck::Song(song) => song,
            Deck::Passage(passage) => {
                if !passage.missing.is_empty() {
                    let bible = passage.missing.join(", ");
                    look.found(Fault::BibleGone { name: name.clone(), bible }, Some(Goto::Item(item, None)));
                }
                match passage.make(&mut bibles) {
                    Ok(made) => Arc::new(made),
                    Err(why) => {
                        look.found(Fault::PassageNotMade { name, why }, Some(Goto::Item(item, None)));
                        continue;
                    }
                }
            }
        };
        let mut order = deck.order();
        order.sort_unstable();
        order.dedup();
        let mut long = Vec::new();
        for at in order {
            let Some((_, slide)) = deck.slide(at).filter(|(_, slide)| slide.enabled) else { continue };
            if !look.on() {
                return false;
            }
            let slide = crate::links::at_rest(slide, timers);
            let shown = version.and_then(|version| theme.slide_in_version(&slide, version));
            let fonts = fonts.get_or_insert_with(&tools.fonts);
            measured += 1;
            if sp_render::words_overflow(fonts, shown.as_ref().unwrap_or(&slide), &theme) {
                long.push(at);
            }
        }
        if let Some(first) = long.first().copied() {
            let slides = long.iter().map(|at| at + 1).collect();
            look.found(Fault::WordsTooLong { name, slides }, Some(Goto::Item(item, Some(first))));
        }
    }
    let words = tn("ready.checked.words", measured, "The words on {n} slide", "The words on {n} slides", &[]);
    look.did(Area::Words, (measured > 0).then_some(words));
    true
}

fn look_at_files(look: &mut Look, tools: &Tools, files: &[FileUse]) {
    let mut seen = HashSet::new();
    let mut unknown = 0;
    for file in files {
        if !seen.insert(&file.path) {
            continue;
        }
        if !look.on() {
            return;
        }
        lock(&look.shared).file = Some(file.name.clone());
        let name = file.name.clone();
        let fault = match ((tools.file)(&file.path, file.kind), &file.known) {
            (FileState::Missing, _) => Some(Fault::FileMissing { name }),
            (FileState::InCloud, _) => Some(Fault::FileInCloud { name }),
            (FileState::Broken, _) | (FileState::Good, Known::Unreadable) => Some(Fault::FileBroken { name }),
            (FileState::Good, Known::Video(Plays::No(said))) => Some(Fault::VideoCantPlay { name, said: said.clone() }),
            (FileState::Good, Known::Video(Plays::Poorly(said))) => Some(Fault::VideoPoor { name, said: said.clone() }),
            (FileState::Good, Known::Video(Plays::Unknown)) => {
                unknown += 1;
                None
            }
            (FileState::Good, Known::Nothing | Known::Video(Plays::Yes)) => None,
        };
        lock(&look.shared).file = None;
        if let Some(fault) = fault {
            look.found(fault, file.goto);
        }
    }
    if unknown > 0 {
        look.unchecked(Unchecked::Videos { count: unknown });
    }
    let n = seen.len() as u64;
    let words =
        tn("ready.checked.files", n, "{n} picture, video or sound file", "{n} picture, video and sound files", &[]);
    look.did(Area::Files, (n > 0).then_some(words));
}

/// Whether a file is there and can be opened: its record, its first and last bytes, and of a
/// picture its head. A file only in the cloud is never opened, which would fetch it.
fn look_at_file(path: &Path, kind: FileKind) -> FileState {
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
    if kind != FileKind::Picture {
        return FileState::Good;
    }
    // The end of a picture cut short (a copy that stopped) isn't there: then it is read whole, as
    // some programs leave the end out of a good one.
    let ending = path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
    let holds = |mark: &[u8]| last.windows(mark.len()).any(|part| part == mark);
    let whole = match ending.as_str() {
        "png" => holds(b"IEND"),
        "jpg" | "jpeg" => holds(&[0xff, 0xd9]),
        "webp" | "bmp" | "gif" => true,
        // Read by the system, and by the media bin when the app started.
        _ => return FileState::Good,
    };
    let opens =
        if whole { crate::media::picture_size(path).is_ok() } else { crate::media::load_picture_at(path, 64).is_ok() };
    if opens { FileState::Good } else { FileState::Broken }
}

/// Who asked for a check.
enum Asker {
    Window,
    /// Its reply, and whether it goes to a page.
    Command(Box<dyn FnOnce(Reply)>, bool),
}

struct Running {
    shared: Shared,
    stop: Arc<AtomicBool>,
    began: Instant,
    limit: Duration,
    asker: Asker,
}

/// How many checks may wait for the one running.
const MOST_WAITING: usize = 8;

/// The checks asked for: one at a time.
#[derive(Default)]
pub struct Checks {
    running: Option<Running>,
    /// Those that wait for the one running, the window's first.
    waiting: VecDeque<(Facts, Asker)>,
    /// Held while the files are looked at, by a check that a drive may keep waiting for ever.
    drive: Arc<AtomicBool>,
}

impl Checks {
    fn begin(&mut self, facts: Facts, tools: Tools, asker: Asker, wake: impl FnOnce() + Send + 'static) {
        let stop = Arc::new(AtomicBool::new(false));
        let shared: Shared = Arc::new(Mutex::new(Progress {
            report: facts.report.clone(),
            left: ON_THE_THREAD.to_vec(),
            ..Progress::default()
        }));
        let limit = if facts.live { LIMIT_WHILE_LIVE } else { LIMIT };
        let (own, stopped, drive) = (shared.clone(), stop.clone(), self.drive.clone());
        let started = std::thread::Builder::new().name("ready check".to_owned()).spawn(move || {
            look(facts, &tools, &own, &stopped, &drive);
            lock(&own).done = true;
            wake();
        });
        if started.is_err() {
            lock(&shared).done = true;
        }
        self.running = Some(Running { shared, stop, began: Instant::now(), limit, asker });
    }

    /// The report of the check running, once it is done or its time is up, with who asked; and
    /// when to look again otherwise.
    fn take(&mut self, now: Instant) -> Result<(Report, Asker), Option<Instant>> {
        let Some(running) = &self.running else { return Err(None) };
        let until = running.began + running.limit;
        if !lock(&running.shared).done && now < until {
            return Err(Some(until));
        }
        let Some(running) = self.running.take() else { return Err(None) };
        // A thread still at work ends at its next step; what it finds then is nobody's.
        running.stop.store(true, Ordering::Relaxed);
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
        Ok((report, running.asker))
    }

    /// Whether the window waits for a check.
    fn for_window(&self) -> bool {
        let running = self.running.iter().map(|running| &running.asker);
        running.chain(self.waiting.iter().map(|(_, asker)| asker)).any(|asker| matches!(asker, Asker::Window))
    }

    /// The window no longer waits: its check stops. One a command asked for goes on.
    fn stop_window(&mut self) {
        self.waiting.retain(|(_, asker)| !matches!(asker, Asker::Window));
        if let Some(running) = self.running.take_if(|running| matches!(running.asker, Asker::Window)) {
            running.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Every command that waits, as the app quits. Nothing runs any more.
    fn end(&mut self) -> Vec<Asker> {
        let running = self.running.take().map(|running| {
            running.stop.store(true, Ordering::Relaxed);
            running.asker
        });
        running.into_iter().chain(std::mem::take(&mut self.waiting).into_iter().map(|(_, asker)| asker)).collect()
    }
}

impl crate::App {
    /// `ready [PLAYLIST]`: the reply comes when the check is done (`tick_ready`). It opens
    /// nothing in the window and leaves the playlist open there as it is. `args` are the words
    /// after `ready`.
    pub(crate) fn ctl_ready(&mut self, args: &[String]) -> Result<Reply, String> {
        let typed = args.join(" ");
        let list = (!typed.trim().is_empty()).then_some(typed.as_str());
        self.ready_reply_due = Some((self.playlist_at_for_cli(list)?, self.remote_call));
        Ok(Reply::done(""))
    }

    /// Holds a command's reply until the check it asked for is done.
    pub(crate) fn hold_ready_reply(&mut self, (list, page): (usize, bool), send: impl FnOnce(Reply) + 'static) {
        if self.ready_checks.waiting.len() >= MOST_WAITING {
            let busy = t("ready.busy", "Other checks are waiting already. Ask again in a moment.");
            send(Reply::refused(crate::commands::codes::Code::Busy, busy).retry_after(Duration::from_secs(2)));
            return;
        }
        match self.ready_facts(list) {
            Some(facts) => self.ready_checks.waiting.push_back((facts, Asker::Command(Box::new(send), page))),
            None => send(
                Reply::refused(crate::commands::codes::Code::NotReady, "The app isn't ready.")
                    .retry_after(Duration::from_secs(1)),
            ),
        }
        self.next_ready();
    }

    /// Begins the next check that waits, when none runs.
    fn next_ready(&mut self) {
        if self.ready_checks.running.is_some() {
            return;
        }
        let Some((facts, asker)) = self.ready_checks.waiting.pop_front() else { return };
        let waker = self.waker.clone();
        self.ready_checks.begin(facts, Tools::real(), asker, move || {
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::ReadyChecked);
            }
        });
    }

    /// Takes what the window asked, and hands over the report of a check that is done or whose
    /// time is up. Says when to look again.
    pub(crate) fn tick_ready(&mut self, quitting: bool) -> Option<Instant> {
        if quitting {
            for asker in self.ready_checks.end() {
                if let Asker::Command(send, _) = asker {
                    send(Reply::failed(t("ready.quit", "The check was stopped: SoftPresenter is quitting.")));
                }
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
                if let Some(facts) = self.ready_facts(list) {
                    self.ready_checks.waiting.push_front((facts, Asker::Window));
                }
            }
            Some(Some(crate::home::ReadyAsk::Stop)) => self.ready_checks.stop_window(),
            Some(None) => {}
            // The sheet was closed: nobody waits for its check.
            None if self.ready_checks.for_window() => self.ready_checks.stop_window(),
            None => {}
        }
        match self.ready_checks.take(Instant::now()) {
            Err(Some(again)) => return Some(again),
            Err(None) => {}
            Ok((report, asker)) => {
                let (found, unchecked) = (report.findings.len(), report.unchecked.len());
                crate::applog::event(
                    "ready",
                    &format!(
                        "checked {} items in {} ms: {found} found, {unchecked} not checked",
                        report.items,
                        report.took.as_millis()
                    ),
                );
                match asker {
                    Asker::Command(send, page) => send(report.reply(page)),
                    Asker::Window => {
                        if let Some(running) = self.running.as_mut() {
                            if let Some(sheet) = running.home_state.ready_sheet.as_mut() {
                                sheet.done(report);
                            }
                            running.home_window.request_redraw();
                        }
                    }
                }
            }
        }
        self.next_ready();
        self.ready_checks.running.as_ref().map(|running| running.began + running.limit)
    }
}

/// How many items a playlist has, in words, for the check's own list.
fn items_words(items: usize) -> String {
    tn("ready.checked.items", items as u64, "The playlist's {n} item", "The playlist's {n} items", &[])
}

/// Made-up reports for the testing aid that shows the sheet (`home::ready_sheet`).
pub fn made_up(word: &str) -> Option<Report> {
    let item = |at| Some(Goto::Item(at, None));
    let named = |name: &str| name.to_owned();
    let found = |fault, goto| Finding { fault, goto };
    let checked = vec![
        (Area::Playlist, items_words(12)),
        (Area::Screens, tn("ready.checked.screens", 3, "{n} screen", "{n} screens", &[])),
        (Area::Saving, t("ready.checked.saving", "Saving, and room on the disk").to_owned()),
        (Area::Sound, t("ready.checked.sound", "The sound output").to_owned()),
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
            Some(Goto::Settings(crate::home::Pane::Screens)),
        ),
        found(Fault::SoundMuted { output: Some(named("MacBook Pro Speakers")) }, None),
        found(Fault::WordsTooLong { name: named("Holy, Holy, Holy"), slides: vec![3] }, Some(Goto::Item(2, Some(2)))),
    ];
    let mut report = Report { playlist: named("Sunday"), items: 12, checked, ..Report::default() };
    match word {
        "good" => {}
        "good-but" => report.unchecked = vec![Unchecked::Videos { count: 2 }, Unchecked::WebPages { count: 1 }],
        "few" => report.findings = few,
        "many" => {
            report.findings = few;
            for at in 1..=5 {
                report.findings.push(found(Fault::FileMissing { name: format!("Announcement {at}.png") }, item(at)));
            }
            for name in ["Amazing Grace", "Be Thou My Vision", "Crown Him with Many Crowns"] {
                report.findings.push(found(
                    Fault::WordsTooLong { name: named(name), slides: vec![2, 4] },
                    Some(Goto::Item(4, Some(1))),
                ));
            }
            report.findings.extend([
                found(Fault::SongGone { name: named("Abide with Me") }, item(6)),
                found(Fault::InputGone { name: named("Camera 1") }, item(7)),
                found(Fault::BibleGone { name: named("John 3:16"), bible: named("ASV") }, item(8)),
                found(
                    Fault::VideoCantPlay { name: named("Countdown.mov"), said: gather::needs_ffmpeg("Countdown.mov") },
                    item(9),
                ),
                found(Fault::DiskFull { free: named("640 MB") }, None),
                found(
                    Fault::StillOn {
                        what: crate::on_screen::OnScreen::NOTHING.with(crate::on_screen::Up::Picture).words(),
                    },
                    None,
                ),
                found(Fault::PlaceLeft { name: named("Sermon slides") }, item(10)),
                found(Fault::Notices { count: 2 }, Some(Goto::Notices)),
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
