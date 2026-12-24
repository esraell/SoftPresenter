//! The copies' part of the running app: the copy before a newer version goes in, going back to
//! the version before, putting a copy back, what the window shows of them, and `sp update
//! copies|put-back|go-back`.
//!
//! Every copy is made on a thread of its own, after what was changed is saved, and stops when
//! something goes on the screens. The window's loop looks how far it is each time it comes round
//! (`updates_tick`); the thread wakes it when it is done.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::leave::Leaving;
use super::{Ask, Copy, Failed, Problem, Said, Step, Why};
use crate::i18n::{t, tf};
use crate::on_screen::OnScreen;
use crate::updates::fetch::{self, Stop};
use crate::updates::previous::{self, Program};
use crate::updates::{Copying, Trouble, VERSION, install};

/// The longest a copy may take before the person is asked instead.
const COPY_WITHIN: Duration = Duration::from_secs(120);
/// The longest what was changed may take to be saved before it.
const SAVE_WITHIN: Duration = Duration::from_secs(60);
/// The longest a quit is held up for the copy of a version that goes in with it.
const QUIT_WAITS: Duration = Duration::from_secs(30);
/// How long after that a disk that doesn't answer at all is given up.
const NO_ANSWER: Duration = Duration::from_secs(3);

// ---------------------------------------------------------------------------------------------
// What the window shows

/// How the version before can be gone back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// By the app itself; `kept`: its program is on this computer, else it is downloaded first.
    Itself { kept: bool },
    /// With the system's own tool: the command to type (never translated).
    System(String),
    /// From its download page.
    Page(String),
}

/// What there is to go back to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// The whole copies, newest first.
    pub copies: Vec<Copy>,
    pub before: Option<(String, Way)>,
    /// The bytes the programs kept to go back with take ([`previous::kept_bytes`]).
    pub kept: u64,
    /// The bytes the copies take ([`super::room_taken`]).
    pub room: u64,
}

/// What is under way, or how it ended, for the window over About.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doing {
    Nothing,
    /// The version before is coming down: bytes of so many.
    Downloading {
        done: u64,
        total: u64,
    },
    /// It is being checked.
    Checking,
    Copying,
    /// The app is about to end and start again.
    Leaving,
    /// Going back stopped: why, in a few words. Nothing was changed.
    NoProgram(String),
    /// No copy could be made first.
    NotCopied(Problem),
}

static INFO: Mutex<Option<Arc<Info>>> = Mutex::new(None);
static DOING: Mutex<Doing> = Mutex::new(Doing::Nothing);
/// The Updates row's part ([`copying`]).
static ROW: Mutex<Copying> = Mutex::new(Copying::No);
/// Update Anyway was pressed: the next version goes in without a copy.
static WITHOUT: AtomicBool = AtomicBool::new(false);
/// The list is being read.
static READING: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where the copy made before a version goes in has got to, for the Updates row.
pub fn copying() -> Copying {
    *lock(&ROW)
}

/// Update Anyway: the version goes in without a copy, once.
pub fn go_without() {
    WITHOUT.store(true, Relaxed);
    *lock(&ROW) = Copying::No;
}

/// What the window over About is to show under way.
pub fn doing() -> Doing {
    match window_shown() {
        Some(shown) => shown.doing.clone(),
        None => lock(&DOING).clone(),
    }
}

pub(super) fn set_doing(doing: Doing) {
    let changed = std::mem::replace(&mut *lock(&DOING), doing.clone()) != doing;
    if changed {
        crate::updates::wake();
    }
}

/// A failure read: the window goes back to what it asked. What is still under way stays said.
pub fn seen() {
    let failed = matches!(*lock(&DOING), Doing::NoProgram(_) | Doing::NotCopied(_));
    if failed {
        set_doing(Doing::Nothing);
    }
}

/// What there is to go back to, as it was last read; the first time asked, and after
/// [`read_again`], it is read on a thread and the window woken.
pub fn info() -> Option<Arc<Info>> {
    if let Some(shown) = window_shown() {
        return Some(shown.info.clone());
    }
    // A test never reads the library of the computer it runs on.
    #[cfg(test)]
    if let Some(shown) = made_up("some") {
        return Some(shown.info);
    }
    let have = lock(&INFO).clone();
    if have.is_none() {
        read_again();
    }
    have
}

/// Reads the copies again, on a thread of its own.
pub fn read_again() {
    if READING.swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("safety copies".to_owned()).spawn(|| {
        let read = Arc::new(read());
        *lock(&INFO) = Some(read);
        READING.store(false, Relaxed);
        crate::updates::wake();
    });
    if spawned.is_err() {
        READING.store(false, Relaxed);
    }
}

fn read() -> Info {
    let Some(library) = crate::bible_store::data_dir() else { return Info::default() };
    let folder = fetch::folder();
    let kept_bytes = folder.as_deref().map_or(0, previous::kept_bytes);
    let before = folder
        .as_deref()
        .and_then(|folder| previous::before(folder, VERSION))
        .or_else(|| super::version_before(&library, VERSION))
        .filter(|before| previous::may_go_back(before, VERSION))
        .and_then(|before| {
            let kept = folder.is_some_and(|folder| previous::is_kept(&folder, &before));
            way_back(&before, fetch::on(), fetch::itself().err(), kept).map(|way| (before, way))
        });
    Info { copies: super::list_checked(&library), before, kept: kept_bytes, room: super::room_taken(&library) }
}

/// How `version` is gone back to in a copy that can replace itself (`on`), or can't for the
/// reason given. `None`: a development build or one built from the source, which has no version
/// before to fetch.
fn way_back(version: &str, on: bool, cant: Option<install::Cant>, kept: bool) -> Option<Way> {
    use install::Cant;
    match cant {
        _ if on => Some(Way::Itself { kept }),
        // The package's version has `~` where a pre-release has its first `-`.
        Some(Cant::SystemPackage | Cant::PackageOff) => Some(Way::System(format!(
            "sudo apt install --allow-downgrades softpresenter={}",
            version.replacen('-', "~", 1)
        ))),
        Some(Cant::DiskImage | Cant::Translocated | Cant::Downloads | Cant::NotWritable) => {
            Some(Way::Page(crate::updates::page_of(version)))
        }
        Some(Cant::NotAnApp | Cant::SourceBuild) | None => None,
    }
}

/// A made-up state for a picture ([`window_shown`]).
pub struct Shown {
    pub info: Arc<Info>,
    pub doing: Doing,
    pub up: OnScreen,
    /// The notices of a copy put back, and of one made as the app quits, are said.
    pub said: bool,
    /// The app is as while a quit waits for the copy, though it doesn't quit.
    pub quitting: bool,
}

/// What is on the screens, as the window over About goes by it.
pub fn on_screen() -> OnScreen {
    window_shown().map_or_else(crate::updates::on_screen_now, |shown| shown.up)
}

/// Testing aid: SOFTPRESENTER_SAFETY_SHOW=<state> shows made-up copies in a test copy (one with
/// `SOFTPRESENTER_DATA`) only, for pictures: `some` (three copies, and 1.1.0 before this version),
/// `live` (a song on the screens), `none`, `downloading`, `copying`, `not-copied`, `failed`,
/// `system` (Linux's command), `page` (a copy that can't replace itself), `said` (the notices
/// after a copy was put back, and while one is made at quit), and `quitting` (as while a quit waits
/// for the copy, until Quit is chosen: that notice alone, and nothing can be changed). The keys then
/// do nothing.
pub fn window_shown() -> Option<&'static Shown> {
    static SHOWN: std::sync::OnceLock<Option<Shown>> = std::sync::OnceLock::new();
    SHOWN.get_or_init(|| made_up(&crate::testing_aids::var("SOFTPRESENTER_SAFETY_SHOW")?)).as_ref()
}

pub(super) fn made_up(word: &str) -> Option<Shown> {
    let doing = match word {
        "some" | "live" | "none" | "system" | "page" | "said" | "quitting" => Doing::Nothing,
        "downloading" => Doing::Downloading { done: 41_000_000, total: 105_000_000 },
        "copying" => Doing::Copying,
        "not-copied" => Doing::NotCopied(Problem::Full),
        "failed" => {
            Doing::NoProgram(t("settings.updates.why.no_network", "there is no internet connection").to_owned())
        }
        _ => return None,
    };
    let at = |day: i8, hour: i8, minute: i8| {
        jiff::civil::date(2026, 12, day)
            .at(hour, minute, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .map_or(0, |time| time.timestamp().as_second())
    };
    let copy = |made: i64, why: Why, from: &str, to: &str, songs: u64, bytes: u64| Copy {
        name: format!("{made}"),
        record: super::Record {
            format: 1,
            made,
            why,
            from: from.to_owned(),
            to: to.to_owned(),
            songs,
            files: songs + 20,
            bytes,
            sha256: String::new(),
            state: String::new(),
        },
    };
    let copies = vec![
        copy(at(23, 14, 5), Why::Update, "1.1.0", VERSION, 412, 3_100_000),
        copy(at(20, 9, 12), Why::PutBack, "1.1.0", "1.0.1", 409, 3_000_000),
        copy(at(16, 18, 40), Why::Update, "1.0.1", "1.1.0", 405, 2_900_000),
        copy(at(2, 11, 30), Why::Update, "1.0.0", "1.0.1", 398, 2_900_000),
    ];
    let before = "1.1.0".to_owned();
    let way = |cant: install::Cant| way_back(&before, false, Some(cant), false);
    let (way, kept) = match word {
        "system" => (way(install::Cant::SystemPackage)?, 0),
        "page" => (way(install::Cant::NotWritable)?, 0),
        "downloading" => (Way::Itself { kept: false }, 105_000_000),
        _ => (Way::Itself { kept: true }, 210_000_000),
    };
    let info = if word == "none" {
        Info::default()
    } else {
        Info { copies, before: Some((before, way)), kept, room: 11_900_000 }
    };
    let up = if word == "live" { OnScreen::NOTHING.with(crate::on_screen::Up::Song) } else { OnScreen::NOTHING };
    Some(Shown { info: Arc::new(info), doing, up, said: word == "said", quitting: word == "quitting" })
}

// ---------------------------------------------------------------------------------------------
// The work

/// What the window or `sp` asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Put this copy back (its folder's name), and start again.
    PutBack(String),
    /// Go back to the version before; `with_data`: its copy put back too; `anyway`: although no
    /// copy could be made first.
    GoBack { with_data: Option<String>, anyway: bool },
    /// Stop what is under way.
    Stop,
}

/// What follows the copy being made.
enum Next {
    /// The version ready goes in, and the app starts again.
    Install,
    /// The version before goes in, with this copy put back too.
    GoBack { program: Program, with_data: Option<String> },
}

enum Work {
    /// What was changed is being saved, since then.
    Saving {
        next: Next,
        since: Instant,
    },
    Copying {
        next: Next,
        stop: Arc<AtomicBool>,
        made: Receiver<Result<Copy, Failed>>,
    },
    Fetching {
        with_data: Option<String>,
        anyway: bool,
        stop: Arc<AtomicBool>,
        got: Receiver<Result<Program, Stop>>,
        /// Something was on the screens since it began, gone again or not: nothing restarts when it
        /// is done.
        came_on: bool,
    },
}

impl Work {
    /// Whether anything is on the screens now (`live`), kept while the version before is fetched.
    fn screens(&mut self, live: bool) {
        if let Work::Fetching { came_on, .. } = self {
            *came_on |= live;
        }
    }
}

/// The copy made as the app quits with a version to go in.
#[derive(Default)]
enum AtQuit {
    #[default]
    NotBegun,
    /// Since then; how to stop it; what comes of it.
    Making(Instant, Arc<AtomicBool>, Receiver<Result<Copy, Failed>>),
    Made,
    Not,
}

/// What a quit does about the copy it waits for.
#[derive(Debug, PartialEq, Eq)]
enum QuitStep {
    Wait,
    /// The version may go in.
    GoesIn,
    /// The app quits, and the version waits for another quit: why.
    Without(Problem),
}

/// After `waited`, with what the copy's thread has answered.
fn quit_step(answer: Option<Result<Copy, Failed>>, waited: Duration) -> QuitStep {
    match answer {
        Some(Ok(_)) => QuitStep::GoesIn,
        Some(Err(failed)) => QuitStep::Without(failed.why),
        // The thread stops by itself in time; a disk that never answers must not keep the app from
        // ending.
        None if waited > QUIT_WAITS + NO_ANSWER => QuitStep::Without(Problem::TooLong),
        None => QuitStep::Wait,
    }
}

/// Whether a command is refused while that copy is made: any that may change something, but Quit.
pub(crate) fn closing_refuses(args: &[String]) -> bool {
    let quit = matches!(args, [menu, item] if menu.eq_ignore_ascii_case("menu") && item.eq_ignore_ascii_case("quit"));
    !quit && !crate::control::only_reads(args)
}

/// Whether an event is the operator's hand on a window: keys, the pointer, files dropped.
pub(crate) fn by_hand(event: &winit::event::WindowEvent) -> bool {
    use winit::event::WindowEvent as E;
    matches!(
        event,
        E::KeyboardInput { .. }
            | E::Ime(_)
            | E::MouseInput { .. }
            | E::MouseWheel { .. }
            | E::CursorMoved { .. }
            | E::Touch(_)
            | E::PinchGesture { .. }
            | E::HoveredFile(_)
            | E::DroppedFile(_)
    )
}

/// The copies' work in hand (`App::safety`).
#[derive(Default)]
pub struct Safety {
    work: Option<Work>,
    at_quit: AtQuit,
    /// The app quits to start again, for something else than an update, and a version the person said
    /// yes to is to go in on the way.
    pub open_again: bool,
    /// What is done once the app has ended ([`super::leave`]).
    pub leaving: Option<Leaving>,
    /// What the start did has been said.
    said: bool,
    /// That the app closes once the copy is made has been said.
    quit_said: bool,
}

impl Safety {
    /// Whether a version the person said yes to may go in as the app quits: its copy is made.
    pub fn may_install_at_quit(&self) -> bool {
        self.leaving.is_none() && !matches!(self.at_quit, AtQuit::Not)
    }

    /// Whether the copy a quit waits for is being made: nothing is changed any more, or it would be older
    /// than the library.
    pub fn copying_at_quit(&self) -> bool {
        matches!(self.at_quit, AtQuit::Making(..))
    }

    /// Whether the app is about to close for another version: the copy before it is being made, or
    /// it is made.
    pub fn about_to_leave(&self) -> bool {
        self.work.is_some() || self.leaving.is_some()
    }
}

/// Makes a copy on a thread of its own, stopped by `stop` or after `allowed`.
fn copy_on_a_thread(why: Why, to: String, stop: Arc<AtomicBool>, allowed: Duration) -> Receiver<Result<Copy, Failed>> {
    let (tell, made) = channel();
    let until = Instant::now() + allowed;
    let failed = tell.clone();
    let spawned = std::thread::Builder::new().name("safety copy".to_owned()).spawn(move || {
        let in_time = super::within(until);
        let gate = |step: Step| {
            if stop.load(Relaxed) { Err(std::io::ErrorKind::Interrupted.into()) } else { in_time(step) }
        };
        let began = Instant::now();
        let ask = Ask { why, from: VERSION, to: &to, now: crate::when::unix_now() };
        let copied = match crate::bible_store::data_dir() {
            Some(library) => super::make(&library, &ask, &gate),
            None => Err(Failed { why: Problem::Other, detail: "there is no library".to_owned() }),
        };
        match &copied {
            Ok(copy) => crate::applog::event(
                "safety copy",
                &format!(
                    "{} files copied to \u{201c}{}\u{201d} ({:.1} s)",
                    copy.record.files,
                    copy.name,
                    began.elapsed().as_secs_f64()
                ),
            ),
            Err(failed) => crate::applog::problem("safety copy", &format!("no copy was made: {}", failed.detail)),
        }
        let _ = tell.send(copied);
        crate::updates::wake();
    });
    if let Err(e) = spawned {
        let _ = failed.send(Err(Failed::at("no thread could be started", &e)));
    }
    made
}

/// What a channel says now: `None` while the thread still works.
fn answered<T>(from: &Receiver<Result<T, Failed>>) -> Option<Result<T, Failed>> {
    match from.try_recv() {
        Ok(answer) => Some(answer),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            Some(Err(Failed { why: Problem::Other, detail: "the copy's thread ended".to_owned() }))
        }
    }
}

/// The notice when a version waits because no copy could be made.
fn waits_words(why: Problem) -> String {
    tf(
        "settings.updates.not_copied_notice",
        "The update waits: your songs and settings couldn\u{2019}t be copied first ({why}). In Settings \u{203a} About you can try again, or update without a copy.",
        &[("why", why.words())],
    )
}

/// The file in the updates folder that says an update waited at a quit.
const WAITED: &str = "not-copied.json";

impl crate::App {
    /// Update and Restart, the screens clear: whether the version waits for a copy, which is then
    /// begun. `false`: it goes in now (the copy is made, or the person goes without).
    pub(crate) fn safety_copy_first(&mut self) -> bool {
        if WITHOUT.swap(false, Relaxed) {
            crate::applog::event("safety copy", "Update Anyway: the version goes in without a copy");
            return false;
        }
        if fetch::ready_version().is_none() || fetch::started() {
            return false;
        }
        if self.safety.work.is_none() {
            *lock(&ROW) = Copying::Now;
            self.save_first(Next::Install);
        }
        true
    }

    fn save_first(&mut self, next: Next) {
        self.hand_over_all();
        self.safety.work = Some(Work::Saving { next, since: Instant::now() });
        crate::updates::wake();
    }

    /// What the window or `sp` asked for.
    pub(crate) fn safety_wish(&mut self, wish: Wish) {
        if window_shown().is_some() || self.safety.leaving.is_some() || self.quitting.is_some() {
            return;
        }
        match wish {
            Wish::Stop => {
                match self.safety.work.take() {
                    // An update's copy isn't this window's to stop.
                    Some(
                        work @ (Work::Saving { next: Next::Install, .. } | Work::Copying { next: Next::Install, .. }),
                    ) => {
                        self.safety.work = Some(work);
                    }
                    Some(Work::Copying { stop, .. } | Work::Fetching { stop, .. }) => stop.store(true, Relaxed),
                    Some(Work::Saving { .. }) | None => {}
                }
                set_doing(Doing::Nothing);
            }
            _ if self.safety.work.is_some() || fetch::started() || !self.on_screen().is_empty() => {}
            Wish::PutBack(name) => {
                // The library as it is is copied as the app ends, when nothing changes it any more.
                self.safety.leaving = Some(Leaving { put_back: Some(name), program: None });
                set_doing(Doing::Leaving);
            }
            Wish::GoBack { with_data, anyway } => {
                let Some((version, Way::Itself { kept })) = info().and_then(|info| info.before.clone()) else { return };
                set_doing(if kept { Doing::Checking } else { Doing::Downloading { done: 0, total: 0 } });
                let (tell, got) = channel();
                let stop = Arc::new(AtomicBool::new(false));
                let stopped = stop.clone();
                let spawned = std::thread::Builder::new().name("version before".to_owned()).spawn(move || {
                    let ready = previous::ready(&version, &|| stopped.load(Relaxed), &mut |done, total| {
                        if !stopped.load(Relaxed) {
                            // To the megabyte, so the window isn't drawn for every piece.
                            set_doing(if done >= total {
                                Doing::Checking
                            } else {
                                Doing::Downloading { done: done / 1_000_000 * 1_000_000, total }
                            });
                        }
                    });
                    let _ = tell.send(ready);
                    crate::updates::wake();
                });
                if spawned.is_ok() {
                    self.safety.work = Some(Work::Fetching { with_data, anyway, stop, got, came_on: false });
                } else {
                    set_doing(Doing::NoProgram(
                        t("safety.why.other", "a file couldn\u{2019}t be read or written").to_owned(),
                    ));
                }
            }
        }
    }

    /// Each time the window's loop comes round (`updates_tick`): what was asked for in the window,
    /// and how far the work is. Nothing starts, ends or restarts while anything is on the
    /// screens (`live`).
    pub(crate) fn safety_tick(&mut self, el: &dyn crate::host::Host, live: bool) {
        if self.running.is_some() && !std::mem::replace(&mut self.safety.said, true) {
            let mut said = std::mem::take(&mut *lock(&AT_START));
            if let Some(shown) = window_shown().filter(|shown| shown.said) {
                let made = |at: usize| shown.info.copies.get(at).map_or(0, |copy| copy.record.made);
                said.push(Said::PutBack { made: made(2), before: made(0) });
                self.say_copying_before_quit(VERSION);
            }
            if window_shown().is_some_and(|shown| shown.quitting) {
                self.say_copying_before_quit(VERSION);
                self.safety.at_quit = AtQuit::Making(Instant::now(), Arc::default(), channel().1);
            }
            self.safety_said(said);
        }
        if let Some(wish) = self.running.as_mut().and_then(|running| running.home_state.safety.wish.take()) {
            self.safety_wish(wish);
        }
        if let Some(leaving) = self.safety.leaving.as_ref().filter(|_| self.quitting.is_none()) {
            if live {
                let program = leaving.program.is_some();
                self.safety.leaving = None;
                self.screens_came_on(program);
            } else {
                self.quit(el);
            }
            return;
        }
        let Some(mut work) = self.safety.work.take() else { return };
        work.screens(live);
        if live && !matches!(work, Work::Fetching { .. }) {
            let next = match work {
                Work::Copying { stop, next, .. } => {
                    stop.store(true, Relaxed);
                    next
                }
                Work::Saving { next, .. } => next,
                Work::Fetching { .. } => return,
            };
            self.screens_came_on(!matches!(next, Next::Install));
            return;
        }
        match work {
            Work::Saving { next, since } => {
                if self.writer.is_idle() {
                    let (why, to) = match &next {
                        Next::Install => (Why::Update, fetch::ready_version()),
                        Next::GoBack { program, .. } => (Why::GoingBack, Some(program.version.clone())),
                    };
                    let Some(to) = to else {
                        *lock(&ROW) = Copying::No;
                        return;
                    };
                    if matches!(next, Next::GoBack { .. }) {
                        set_doing(Doing::Copying);
                    }
                    let stop = Arc::new(AtomicBool::new(false));
                    let made = copy_on_a_thread(why, to, stop.clone(), COPY_WITHIN);
                    self.safety.work = Some(Work::Copying { next, stop, made });
                } else if since.elapsed() > SAVE_WITHIN {
                    let failed =
                        Failed { why: Problem::TooLong, detail: "the last changes weren't saved in time".to_owned() };
                    self.copied(el, next, Err(failed));
                } else {
                    self.safety.work = Some(Work::Saving { next, since });
                }
            }
            Work::Copying { next, stop, made } => match answered(&made) {
                None => self.safety.work = Some(Work::Copying { next, stop, made }),
                Some(copied) => {
                    read_again();
                    self.copied(el, next, copied);
                }
            },
            Work::Fetching { with_data, anyway, stop, got, came_on } => match got.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.safety.work = Some(Work::Fetching { with_data, anyway, stop, got, came_on });
                }
                Ok(Ok(_)) | Ok(Err(Stop::Cancelled)) if stop.load(Relaxed) => set_doing(Doing::Nothing),
                Ok(Ok(_)) if came_on => self.screens_came_on(true),
                Ok(Ok(program)) if anyway => {
                    self.safety.leaving = Some(Leaving { put_back: with_data, program: Some((program, None)) });
                    set_doing(Doing::Leaving);
                }
                Ok(Ok(program)) => {
                    set_doing(Doing::Copying);
                    self.save_first(Next::GoBack { program, with_data });
                }
                Ok(Err(Stop::Cancelled)) => set_doing(Doing::Nothing),
                Ok(Err(Stop::Trouble(why))) => {
                    crate::applog::problem("update", &format!("the version before couldn't be fetched: {why:?}"));
                    set_doing(Doing::NoProgram(why.why(false)));
                }
                Err(TryRecvError::Disconnected) => set_doing(Doing::NoProgram(Trouble::Unreached.why(false))),
            },
        }
    }

    /// Something went on the screens while a copy was made: nothing restarts, and it is said.
    fn screens_came_on(&mut self, going_back: bool) {
        *lock(&ROW) = Copying::No;
        set_doing(Doing::Nothing);
        let words = if going_back {
            t(
                "safety.screens_came_on",
                "Something went on the screens, so SoftPresenter didn\u{2019}t restart. Nothing was changed.",
            )
        } else {
            t("settings.updates.clear_first", "Clear the screens first, then press Update and Restart again.")
        };
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.trouble(words);
        }
    }

    /// The copy is made, or couldn't be.
    fn copied(&mut self, el: &dyn crate::host::Host, next: Next, copied: Result<Copy, Failed>) {
        match (next, copied) {
            (Next::Install, Ok(_)) => {
                *lock(&ROW) = Copying::No;
                let words = match fetch::start_install(install::Then::StartAgain, true) {
                    Ok(true) => return self.quit(el),
                    Ok(false) => return,
                    Err(why) => {
                        crate::applog::problem("update", &format!("the update could not be started: {why}"));
                        t("settings.updates.not_started", "The update couldn\u{2019}t be started. Nothing was changed.")
                    }
                };
                if let Some(running) = self.running.as_mut() {
                    running.home_state.notices.trouble(words);
                }
            }
            (Next::Install, Err(failed)) => {
                *lock(&ROW) = Copying::Failed(failed.why);
                if let Some(running) = self.running.as_mut() {
                    running.home_state.notices.trouble(waits_words(failed.why));
                    running.home_window.request_redraw();
                }
            }
            (Next::GoBack { program, with_data }, Ok(copy)) => {
                self.safety.leaving = Some(Leaving { put_back: with_data, program: Some((program, Some(copy))) });
                set_doing(Doing::Leaving);
                crate::updates::wake();
            }
            (Next::GoBack { .. }, Err(failed)) => set_doing(Doing::NotCopied(failed.why)),
        }
    }

    /// As the app quits, everything saved: whether it may go on. With a version the person said yes
    /// to (in this run or an earlier one, at Quit or on the way of another restart), the copy is made
    /// first, on a thread, the window still
    /// answering; when it can't be, or not in [`QUIT_WAITS`], the app quits all the same, the
    /// version doesn't go in, its yes stays for the next quit, and the next start says so.
    pub(crate) fn safety_copy_before_quit(&mut self) -> bool {
        // A copy being made as the quit began: the one for the update is this one; any other is
        // stopped.
        match self.safety.work.take() {
            Some(Work::Copying { next: Next::Install, made, stop }) => {
                self.safety.at_quit = AtQuit::Making(Instant::now(), stop, made);
            }
            Some(Work::Copying { stop, .. } | Work::Fetching { stop, .. }) => stop.store(true, Relaxed),
            Some(Work::Saving { .. }) | None => {}
        }
        let Some(version) = fetch::agreed().filter(|_| {
            self.safety.leaving.is_none() && !fetch::started() && crate::updates::on_screen_now().is_empty()
        }) else {
            return true;
        };
        let failed = match &self.safety.at_quit {
            AtQuit::NotBegun => {
                crate::applog::event(
                    "safety copy",
                    &format!("copying the songs and settings before {version} goes in"),
                );
                let stop = Arc::new(AtomicBool::new(false));
                let made = copy_on_a_thread(Why::Update, version, stop.clone(), QUIT_WAITS);
                self.safety.at_quit = AtQuit::Making(Instant::now(), stop, made);
                return false;
            }
            AtQuit::Making(since, stop, made) => match quit_step(answered(made), since.elapsed()) {
                QuitStep::GoesIn => {
                    self.safety.at_quit = AtQuit::Made;
                    return true;
                }
                QuitStep::Without(why) => {
                    stop.store(true, Relaxed);
                    why
                }
                QuitStep::Wait => {
                    // Said once, after a moment, as the saving before a quit is.
                    if since.elapsed() >= Duration::from_secs(1) && !std::mem::replace(&mut self.safety.quit_said, true)
                    {
                        self.say_copying_before_quit(&version);
                    }
                    return false;
                }
            },
            AtQuit::Made | AtQuit::Not => return true,
        };
        self.safety.at_quit = AtQuit::Not;
        if let Some(folder) = fetch::folder() {
            let _ = std::fs::create_dir_all(&folder);
            let _ = std::fs::write(folder.join(WAITED), serde_json::to_vec(&failed).unwrap_or_default());
        }
        true
    }

    fn say_copying_before_quit(&mut self, version: &str) {
        let Some(running) = self.running.as_mut() else { return };
        running.home_state.notices.info(tf(
            "safety.said.quitting",
            "Copying your songs and settings before version {version} goes in\u{2026} SoftPresenter closes as soon as they are copied.",
            &[("version", version)],
        ));
        running.home_window.request_redraw();
    }

    /// Once the window is open: what the start did with the copies ([`super::at_start`]), and an
    /// update that waited at the last quit, are said.
    pub(crate) fn safety_said(&mut self, said: Vec<Said>) {
        let waited = fetch::folder().and_then(|folder| {
            let file = folder.join(WAITED);
            let why = serde_json::from_slice::<Problem>(&std::fs::read(&file).ok()?).ok();
            let _ = std::fs::remove_file(&file);
            why
        });
        let Some(running) = self.running.as_mut() else { return };
        let form = running.home_state.clock.known().clone();
        let notices = &mut running.home_state.notices;
        if let Some(why) = waited {
            notices.trouble(waits_words(why));
        }
        for said in said {
            let trouble = !matches!(said, Said::PutBack { .. } | Said::Finished | Said::BroughtBack);
            let words = words_of(&said, &form);
            if trouble { notices.trouble(words) } else { notices.info(words) }
        }
    }

    /// `update copies|put-back N --yes|go-back --yes` (`words`: those after `update`).
    pub(crate) fn ctl_safety(&mut self, words: &[String]) -> Result<crate::control::Reply, String> {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let word = |at: usize| words.get(at).map(String::as_str);
        let form = self.running.as_ref().map(|r| r.home_state.clock.known().clone()).unwrap_or_default();
        let read = window_shown().map_or_else(read, |shown| (*shown.info).clone());
        let may = |app: &crate::App| -> Result<(), String> {
            if window_shown().is_some() {
                return Err(
                    "A testing aid shows made-up copies (SOFTPRESENTER_SAFETY_SHOW): nothing was done.".to_owned()
                );
            }
            if !app.on_screen().is_empty() {
                return Err(on_screen_words());
            }
            if app.safety.work.is_some() || app.safety.leaving.is_some() || fetch::started() {
                return Err("SoftPresenter is already copying, updating or going back.".to_owned());
            }
            Ok(())
        };
        match (word(0), word(1), word(2)) {
            (Some("copies"), None, None) => {
                let lines: Vec<String> = read
                    .copies
                    .iter()
                    .enumerate()
                    .map(|(at, copy)| {
                        format!("{}. {} ({})", at + 1, when_words(copy.record.made, &form), what_words(copy))
                    })
                    .collect();
                let said = if lines.is_empty() { none_words().to_owned() } else { lines.join("\n") };
                let copies: Vec<serde_json::Value> = read
                    .copies
                    .iter()
                    .map(|copy| {
                        let r = &copy.record;
                        serde_json::json!({"name": copy.name, "made": r.made, "why": r.why, "from": r.from, "to": r.to, "songs": r.songs, "files": r.files, "bytes": r.bytes})
                    })
                    .collect();
                let before = read.before.as_ref().map(|(version, _)| version);
                Ok(crate::control::Reply::with(said, serde_json::json!({"copies": copies, "before": before})))
            }
            (Some("put-back"), Some(number), yes) => {
                let copy = number
                    .parse::<usize>()
                    .ok()
                    .and_then(|number| read.copies.get(number.checked_sub(1)?))
                    .ok_or("There is no such copy. `sp update copies` lists them.")?;
                may(self)?;
                if yes != Some("--yes") {
                    return Err(format!("{} Add --yes to do it.", put_back_words(copy, &form).join(" ")));
                }
                self.safety_wish(Wish::PutBack(copy.name.clone()));
                Ok(crate::control::Reply::done("SoftPresenter closes, puts the copy back and starts again."))
            }
            (Some("go-back"), yes, None) => {
                let Some((version, way)) = &read.before else { return Err(nothing_before_words().to_owned()) };
                match way {
                    Way::Itself { .. } => {}
                    Way::System(command) => return Err(command.clone()),
                    Way::Page(page) => return Err(page.clone()),
                }
                may(self)?;
                if yes != Some("--yes") {
                    return Err(format!("{} Add --yes to do it.", go_back_words(version).join(" ")));
                }
                *lock(&INFO) = Some(Arc::new(read.clone()));
                self.safety_wish(Wish::GoBack { with_data: None, anyway: false });
                Ok(crate::control::Reply::done(format!(
                    "SoftPresenter fetches and checks {version}, copies the songs and settings, then starts again as {version}. If anything fails, nothing is changed."
                )))
            }
            _ => Err("update copies | update put-back N --yes | update go-back --yes".to_owned()),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The words

/// Something is on the screens: nothing restarts.
pub fn on_screen_words() -> String {
    format!("{} {}", on_screen().words(), t("safety.clear_first", "Clear the screens first: SoftPresenter restarts."))
        .trim()
        .to_owned()
}

pub fn none_words() -> &'static str {
    t("safety.none", "No copies yet. The first is made before the next update.")
}

pub fn nothing_before_words() -> &'static str {
    t("safety.nothing_before", "There is no earlier version to go back to yet.")
}

/// When a copy was made: the day in words, and the time.
pub fn when_words(made: i64, form: &crate::clock::TimeForm) -> String {
    let Some(at) = crate::when::local_at(made) else { return String::new() };
    tf(
        "safety.when",
        "{date}, {time}",
        &[
            ("date", &crate::whats_new::day_words(i64::from(at.day()), at.month() as usize, i64::from(at.year()))),
            ("time", &crate::notices::time_of_day(made, form)),
        ],
    )
}

/// What a copy is: before what it was made, and how many songs it has.
pub fn what_words(copy: &Copy) -> String {
    let r = &copy.record;
    let before = match r.why {
        Why::Update => tf("safety.before_update", "Before the update to {version}", &[("version", &r.to)]),
        Why::PutBack => t("safety.before_put_back", "Before another copy was put back").to_owned(),
        Why::GoingBack => tf("safety.before_going_back", "Before going back to {version}", &[("version", &r.to)]),
    };
    let songs = crate::i18n::tn("notices.pack.songs", r.songs, "{n} song", "{n} songs", &[]);
    format!("{before} \u{b7} {songs}")
}

/// What putting a copy back does, said before it is done.
pub fn put_back_words(copy: &Copy, form: &crate::clock::TimeForm) -> Vec<String> {
    vec![
        tf(
            "safety.put_back.what",
            "Songs, playlists, themes, settings and the screens\u{2019} setup go back to how they were on {when}.",
            &[("when", &when_words(copy.record.made, form))],
        ),
        t(
            "safety.put_back.since",
            "What you did since is not lost: everything as it is now is copied first, and that copy is in this list.",
        )
        .to_owned(),
        stays_words().to_owned(),
        t(
            "safety.put_back.media",
            "Pictures, videos and Bibles stay as they are. SoftPresenter closes and opens again.",
        )
        .to_owned(),
    ]
}

/// That a copy gives nobody and nothing a permission or a connection back.
pub fn stays_words() -> &'static str {
    t(
        "safety.put_back.allowed",
        "Phones, paired programs, AI assistants, rooms, Stream Decks, AirPlay, the sound desk, the video switcher and other connections stay as they are now: any you removed since must be connected and allowed again.",
    )
}

/// What going back to `version` does, said before it is done.
pub fn go_back_words(version: &str) -> Vec<String> {
    let version = [("version", version)];
    vec![
        tf("safety.go_back.what", "SoftPresenter closes and opens again as version {version}.", &version),
        tf(
            "safety.go_back.stays",
            "Your songs, playlists, themes and settings stay, with everything you did since the update. Pictures, videos and Bibles stay too.",
            &version,
        ),
        tf(
            "safety.go_back.not",
            "Settings that {version} doesn\u{2019}t know aren\u{2019}t used there. They come back when you update again.",
            &version,
        ),
    ]
}

fn words_of(said: &Said, form: &crate::clock::TimeForm) -> String {
    match said {
        Said::NotCopied { to, why } => tf(
            "safety.said.not_copied",
            "SoftPresenter {version} is here, but your songs and settings couldn\u{2019}t be copied first ({why}). They work as before; there is just no copy to go back to.",
            &[("version", to), ("why", why.words())],
        ),
        Said::PutBack { made, before } => {
            let back = tf(
                "safety.said.put_back",
                "The songs and settings of {when} are back. Everything as it was before is kept in Settings \u{203a} About \u{203a} Safety copies ({before}).",
                &[("when", &when_words(*made, form)), ("before", &when_words(*before, form))],
            );
            format!("{back} {}", stays_words())
        }
        Said::NotPutBack(why) => tf(
            "safety.said.not_put_back",
            "The copy couldn\u{2019}t be put back: {why}. Your songs and settings are as they were.",
            &[("why", why.words())],
        ),
        Said::Finished => {
            t("safety.said.finished", "SoftPresenter was stopped while a copy was put back, and finished it now.")
                .to_owned()
        }
        Said::NotFinished(why) => tf(
            "safety.said.not_finished",
            "SoftPresenter was stopped while a copy was put back, and couldn\u{2019}t finish it: {why}. Both copies are in Settings \u{203a} About \u{203a} Safety copies.",
            &[("why", why.words())],
        ),
        Said::BroughtBack => {
            t("safety.said.brought_back", "The settings the earlier version didn\u{2019}t know are back.").to_owned()
        }
        Said::NotBroughtBack(why) => tf(
            "safety.said.not_brought_back",
            "The settings the earlier version didn\u{2019}t know couldn\u{2019}t be brought back: {why}. They are in Settings \u{203a} About \u{203a} Safety copies.",
            &[("why", why.words())],
        ),
    }
}

/// What the start did, for the window to say once it is open.
static AT_START: Mutex<Vec<Said>> = Mutex::new(Vec::new());

/// At the start, before anything reads the library: [`super::at_start`], for a build with a
/// version of its own (one built from the source has none, and copies nothing), and which version
/// was before this one is noted. A copy that takes more than a moment has a sign on the screen
/// ([`super::sign`]), unless this run is `quiet`. What was done, for the log.
pub fn at_start(quiet: bool) -> Vec<String> {
    let Some(this) = crate::updates::DEV_VERSION.or(crate::updates::RELEASE_VERSION) else { return Vec::new() };
    let Some(library) = crate::bible_store::data_dir() else { return Vec::new() };
    let last = std::fs::read_to_string(library.join(crate::went_back::LAST_USED_BY)).ok();
    let last = last.as_deref().map(str::trim);
    if let Some(folder) = fetch::folder() {
        previous::note_versions(&folder, this, last);
    }
    let in_time = super::within(Instant::now() + super::START_WAITS);
    let sign = std::cell::RefCell::new(None);
    let gate = |step: Step| {
        if step == Step::Folder {
            *sign.borrow_mut() = super::sign::soon(quiet);
        }
        in_time(step)
    };
    let (said, log) = super::at_start(&library, this, last, crate::when::unix_now(), &gate);
    drop(sign);
    lock(&AT_START).extend(said);
    log
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Update When I Quit, and the disk is full, or never answers: the app quits, soon, and the
    /// version doesn't go in. (That the yes stays: `updates::fetch`'s tests.)
    #[test]
    fn a_quit_goes_on_without_the_version_when_no_copy_can_be_made() {
        let full = Failed { why: Problem::Full, detail: String::new() };
        assert_eq!(quit_step(Some(Err(full)), Duration::ZERO), QuitStep::Without(Problem::Full));
        assert_eq!(quit_step(None, Duration::from_secs(20)), QuitStep::Wait);
        // Nothing may be changed from when it is begun until it is made.
        let (_tell, made) = channel();
        let mut safety = Safety::default();
        assert!(!safety.copying_at_quit());
        safety.at_quit = AtQuit::Making(Instant::now(), Arc::default(), made);
        assert!(safety.copying_at_quit());
        assert!(closing_refuses(&["slide".to_owned(), "text".to_owned()]));
        assert!(!closing_refuses(&["status".to_owned()]) && !closing_refuses(&["menu".to_owned(), "Quit".to_owned()]));
        assert_eq!(quit_step(None, Duration::from_secs(34)), QuitStep::Without(Problem::TooLong));
        // (That moment made up, for a picture.)
        assert!(made_up("quitting").unwrap().quitting && !made_up("said").unwrap().quitting);
        let copy = made_up("some").unwrap().info.copies[0].clone();
        assert_eq!(quit_step(Some(Ok(copy)), Duration::from_secs(34)), QuitStep::GoesIn);
        // The copy's thread ended without a word.
        let (tell, made) = channel::<Result<Copy, Failed>>();
        assert!(answered(&made).is_none());
        drop(tell);
        assert_eq!(quit_step(answered(&made), Duration::ZERO), QuitStep::Without(Problem::Other));

        let may = |at_quit| Safety { at_quit, ..Safety::default() }.may_install_at_quit();
        assert!(!may(AtQuit::Not));
        assert!(may(AtQuit::Made));
    }

    /// A song shown and cleared again while the version before comes down: it doesn't restart after.
    #[test]
    fn a_song_shown_during_the_download_is_remembered_once_cleared() {
        let (_tell, got) = channel();
        let mut work = Work::Fetching { with_data: None, anyway: false, stop: Arc::default(), got, came_on: false };
        let came_on = |work: &Work| matches!(work, Work::Fetching { came_on: true, .. });
        work.screens(false);
        assert!(!came_on(&work));
        work.screens(true);
        work.screens(false);
        assert!(came_on(&work));
    }
}
