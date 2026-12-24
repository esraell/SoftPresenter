//! Whether the library's videos can be played on this computer, checked before anyone shows them.
//!
//! Every video the app keeps is looked at, whichever way it came in (added, dropped, a followed
//! folder, a song pack, `sp`, a box on a slide): the window compares what the library names with
//! what was asked about ([`Checks::look`]), so a new way in needs nothing here. A thread of its
//! own ([`Worker`]) takes one file at a time:
//! - whether it plays at all, by decoding a first picture and the start of its sound
//!   ([`sp_video::check`]): at once for a video just added, and for the library's own a while
//!   after the start, while nothing is on the screens;
//! - whether it decodes fast enough ([`sp_video::check::decode_speed`]): only while nothing is on
//!   the screens, and given up the moment something goes up.
//!
//! What was found is kept by file (its path, length and time of change) in this computer's own
//! place, never in the library: another computer decodes other things. It is found anew after the
//! app, its FFmpeg or the graphics change.
//!
//! A video that can't play stays in the library, as another computer may play it. It is told in
//! the notices once, and its tile says so for as long as it is true. "Can't tell" (the file away,
//! or still being copied) is never told: it is looked at again.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use sp_model::Uuid;
use sp_video::check::{Check, Sound, Why};

use crate::i18n::{t, tf, tn};

/// A video that decodes slower than it plays can't keep up. Only that is said, and only on its tile:
/// the same file reads twice as fast one minute as the next while other programs work, so nothing
/// between is sure. What really fell behind is told of when it did, while playing.
pub const SLOW_BELOW: f64 = 1.0;
/// How long after a slow reading the video is measured once more, before its tile says anything.
const SURE_AFTER: Duration = Duration::from_secs(30);
/// A reading counts only with at most so many programs' work waiting for each processor before it,
/// and after it (when the measuring's own work is in that number too).
const CALM_BEFORE: f64 = 0.5;
const CALM_AFTER: f64 = 0.75;
/// How much of a video is decoded to measure its speed, in seconds.
const MEASURED: f64 = 6.0;
/// A file changed this lately may still be being copied.
const FRESH: Duration = Duration::from_secs(10);
/// How long apart the looks at a file that may be being copied are: the same at two of them, it
/// has stopped changing.
const SETTLE: Duration = Duration::from_secs(3);
/// When a file that couldn't be looked at is looked for again, the first time (twice as long each
/// time after), and how many times.
const AGAIN: Duration = Duration::from_secs(10);
const AGAIN_AT_MOST: Duration = Duration::from_secs(300);
const TRIES: u32 = 12;
/// How many of the looks at a file that is being copied are [`SETTLE`] apart; those after are [`AGAIN`]
/// apart, for as long as it goes on changing.
const SETTLES: u32 = 4;

/// At which look after a file was found damaged, unchanged since, it is no longer taken for one that is
/// still being copied: the third, some 70 s after. Looks are counted and not time, so none is given
/// up that wasn't looked at.
const WHOLE_BY: u32 = 3;
/// How long after the start the library's own videos wait to be checked.
const AFTER_START: Duration = Duration::from_secs(5);
/// How often the window compares the library with what was asked about, at most.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How many files are remembered.
const REMEMBERED: usize = 5000;

/// Why a video can't be played on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cant {
    NoFfmpeg,
    /// Nothing here decodes this format.
    NoDecoder(String),
    /// The app may not open the file: it is in another program's own folder, or its permissions or
    /// the system's say no.
    NotAllowed {
        other_app: bool,
    },
    Protected,
    OnlySound,
    Unreadable,
}

impl Cant {
    /// From what the check says of the file at `path`; nothing for "can't tell".
    pub(crate) fn of(why: &Why, path: &Path) -> Option<Cant> {
        Some(match why {
            Why::NotAllowed => Cant::NotAllowed {
                other_app: cfg!(target_os = "macos") && crate::cant_open::other_apps_folder_here(path).is_some(),
            },
            Why::Away | Why::Unfinished => return None,
            Why::NoFfmpeg => Cant::NoFfmpeg,
            Why::NoDecoder(format) => Cant::NoDecoder(format.clone()),
            Why::Protected => Cant::Protected,
            Why::OnlySound => Cant::OnlySound,
            Why::Unreadable => Cant::Unreadable,
        })
    }

    /// The notice, and what is said when the video is asked to go on screen.
    pub fn said(&self, name: &str) -> String {
        let name = &[("name", name)];
        match self {
            Cant::NoFfmpeg => tf(
                "notices.video.no_ffmpeg",
                "{name}: this computer can't play it without FFmpeg, which isn't on it.",
                name,
            ),
            Cant::NoDecoder(format) => tf(
                "notices.video.no_decoder",
                "{name}: this computer can't play {format} video. Save it as H.264 (.mp4) and add it again.",
                &[name[0], ("format", format)],
            ),
            // In the words the app has for any file the system won't let it open.
            Cant::NotAllowed { other_app: true } => crate::cant_open::in_another_apps_folder(name[0].1),
            Cant::NotAllowed { other_app: false } => crate::cant_open::not_permitted(name[0].1),
            Cant::Protected => tf(
                "notices.video.protected",
                "{name}: it can't be played here, as it is locked to the shop it came from.",
                name,
            ),
            Cant::OnlySound => tf(
                "notices.video.only_sound",
                "{name}: it has sound and no picture, so there is nothing to show.",
                name,
            ),
            Cant::Unreadable => tf(
                "notices.video.unreadable",
                "{name}: it can't be played. It is damaged, wasn't copied whole, or isn't a video. Try copying it again.",
                name,
            ),
        }
    }
}

/// What a tile says of a video, and what is said when it is shown: only for one with something
/// wrong. Of a picture, that it is cut short; it is shown all the same.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub cant: Option<Cant>,
    pub slow: bool,
    /// For a slow one, the copy this computer would play more easily.
    pub easier: Option<sp_video::Easier>,
    pub silent: bool,
    /// A picture's file ends before the picture does ([`crate::picture_reading::cut_short`]).
    pub cut: bool,
    /// It can't be played, and was changed just before that was found: its copying may only stand still.
    pub not_whole: bool,
}

impl Marks {
    /// The words on its tile.
    pub fn word(&self) -> &'static str {
        match &self.cant {
            Some(Cant::NoFfmpeg) => t("media.check.needs_ffmpeg", "Needs FFmpeg"),
            Some(Cant::OnlySound) => t("media.check.no_picture", "No picture in it"),
            Some(Cant::NotAllowed { .. }) => t("inputs.badge.refused", "Not allowed"),
            Some(_) => t("media.check.cant", "Can't play here"),
            None if self.cut => t("media.check.cut", "Looks cut off"),
            None if self.slow => t("media.check.slow", "May stutter"),
            None => t("media.check.silent", "No sound here"),
        }
    }

    /// All that is wrong with it, in sentences, under the pointer on its tile.
    pub fn said(&self, name: &str) -> String {
        match &self.cant {
            Some(cant) => cant.said(name),
            None => [
                self.slow.then(|| slow_said(name, self.easier.unwrap_or(sp_video::Easier::Smaller))),
                self.silent.then(|| What::Silent.said(name)),
                self.cut.then(|| What::Cut.said(name)),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        }
    }
}

/// One thing told of a video, or of a picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    Cant(Cant),
    Silent,
    Cut,
}

/// What is said of a video this computer is slow for, where its tile is pointed at: as it is said when
/// one falls behind (`video_wait::behind`), with the copy to make.
fn slow_said(name: &str, easier: sp_video::Easier) -> String {
    let name = &[("name", name)];
    match easier {
        sp_video::Easier::At1080p => tf(
            "media.check.slow_large",
            "{name}: it may stutter, as this computer can't keep up with it. Save it at 1080p and add it again.",
            name,
        ),
        sp_video::Easier::AsH264 => tf(
            "media.check.slow_format",
            "{name}: it may stutter, as this computer can't keep up with it. Save it as H.264 (.mp4) and add it again.",
            name,
        ),
        sp_video::Easier::Smaller => tf(
            "media.check.slow_smaller",
            "{name}: it may stutter, as this computer can't keep up with it. Close other programs, or use a smaller video.",
            name,
        ),
    }
}

/// The words on the tile of a video whose picture couldn't be read, until its check has answered.
pub fn checking() -> &'static str {
    t("media.check.checking", "Checking\u{2026}")
}

impl What {
    fn said(&self, name: &str) -> String {
        match self {
            What::Cant(cant) => cant.said(name),
            What::Silent => tf(
                "notices.video.silent",
                "{name}: this computer can't play its sound. Save it as H.264 (.mp4) and add it again to hear it.",
                &[("name", name)],
            ),
            What::Cut => tf(
                "notices.picture.cut",
                "{name}: this picture looks cut off, as when it wasn't copied whole. Try copying it again.",
                &[("name", name)],
            ),
        }
    }

    /// Which count it goes into when several are told at once.
    fn kind(&self) -> usize {
        match self {
            What::Cant(_) => 0,
            What::Silent => 1,
            What::Cut => 2,
        }
    }

    /// The one notice for several videos, or pictures.
    fn said_of(kind: usize, n: u64) -> String {
        match kind {
            0 => tn(
                "notices.video.many_cant",
                n,
                "{n} video can't be played on this computer. Point at its tile in the media bin to see why.",
                "{n} videos can't be played on this computer. Point at their tiles in the media bin to see why.",
                &[],
            ),
            2 => tn(
                "notices.picture.many_cut",
                n,
                "{n} picture looks cut off, as when it wasn't copied whole. Its tile in the media bin is marked.",
                "{n} pictures look cut off, as when they weren't copied whole. Their tiles in the media bin are marked.",
                &[],
            ),
            _ => tn(
                "notices.video.many_silent",
                n,
                "{n} video plays without its sound on this computer.",
                "{n} videos play without their sound on this computer.",
                &[],
            ),
        }
    }
}

/// A file as it was when it was looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    len: u64,
    /// Its time of change, in nanoseconds since 1970.
    changed: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Stamp> {
        let meta = std::fs::metadata(path).ok()?;
        let changed = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        Some(Stamp { len: meta.len(), changed: u64::try_from(changed.as_nanos()).unwrap_or(u64::MAX) })
    }
}

/// Whether the file was changed, or put where it is, a moment ago. A copy may carry the time of
/// change of what it is a copy of, so the time it was made (and, on Unix, when anything about it
/// changed) counts too.
fn fresh(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return true };
    let lately = |at: SystemTime| at.elapsed().map_or(true, |ago| ago < FRESH);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let touched = u64::try_from(meta.ctime()).unwrap_or(0);
        if lately(SystemTime::UNIX_EPOCH + Duration::from_secs(touched)) {
            return true;
        }
    }
    [meta.modified(), meta.created()].into_iter().flatten().any(lately)
}

/// What is kept of a file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    path: PathBuf,
    stamp: Stamp,
    #[serde(default)]
    cant: Option<Cant>,
    #[serde(default)]
    silent: bool,
    #[serde(default)]
    cut: bool,
    /// How fast it decodes, once measured; `measured` with none is one that can't be.
    #[serde(default)]
    speed: Option<f64>,
    #[serde(default)]
    measured: bool,
    /// Whether the screens fell behind on it the last time it was shown for a while, which counts
    /// for more than any measuring.
    #[serde(default)]
    behind: Option<bool>,
    /// What was told of it, never told again while the file is the same.
    #[serde(default)]
    told: Vec<What>,
    /// What was found is dropped, and the video is to be looked at anew: kept, as the app may be
    /// quit before that.
    #[serde(default)]
    anew: bool,
    /// Found in this run, or in one with the same app, FFmpeg and graphics.
    #[serde(skip)]
    holds: bool,
    /// The FFmpeg it was found with, for one that can't play.
    #[serde(skip)]
    ffmpeg: String,
    /// Asked about in this run.
    #[serde(skip)]
    used: bool,
    /// [`Marks::not_whole`].
    #[serde(skip)]
    not_whole: bool,
}

impl Kept {
    fn marks(&self) -> Marks {
        Marks {
            cant: self.cant.clone(),
            slow: self.cant.is_none() && self.behind.unwrap_or(self.speed.is_some_and(|speed| speed < SLOW_BELOW)),
            easier: None,
            silent: self.cant.is_none() && self.silent,
            cut: self.cut,
            not_whole: self.cant.is_some() && self.not_whole,
        }
    }

    fn wrong(&self) -> Vec<What> {
        let marks = self.marks();
        let cant = marks.cant.map(What::Cant);
        let silent = marks.silent.then_some(What::Silent);
        cant.into_iter().chain(silent).chain(marks.cut.then_some(What::Cut)).collect()
    }
}

/// The file the verdicts are kept in.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// The computer: its system, processor and graphics.
    computer: String,
    /// The app's version and the FFmpeg it found.
    with: String,
    videos: Vec<Kept>,
}

impl Saved {
    /// What is kept, for this computer and app. Another computer's is let go; found with another
    /// version, it is found anew, and only what was told holds.
    fn for_this(mut self, computer: &str, with: &str) -> Vec<Kept> {
        if self.computer != computer {
            return Vec::new();
        }
        for kept in &mut self.videos {
            // One with something wrong is always tried again: the system may have learnt to play it
            // since, and an earlier version may have blamed it for a bad moment of the computer's.
            kept.anew |= self.with != with || kept.cant.is_some() || kept.silent || kept.cut;
            kept.holds = !kept.anew;
            (kept.cant, kept.silent, kept.cut) = (None, false, false);
            // And a slow one is measured again.
            kept.measured &= kept.speed.is_none_or(|speed| speed >= SLOW_BELOW);
        }
        self.videos
    }
}

/// Where the verdicts are kept: a place of this computer's own, never the library's folder.
fn file() -> Option<PathBuf> {
    const NAME: &str = "video-checks.json";
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some(data) = set("SOFTPRESENTER_DATA") {
        return Some(data.join(NAME));
    }
    let folder = if cfg!(target_os = "macos") {
        crate::applog::folder()?
    } else if cfg!(windows) {
        set("LOCALAPPDATA")?.join("SoftPresenter")
    } else {
        set("XDG_CACHE_HOME").or_else(|| set("HOME").map(|home| home.join(".cache")))?.join("softpresenter")
    };
    Some(folder.join(NAME))
}

/// The FFmpeg the app would run: another (fetched, or put in with a newer build) may decode what
/// the one before couldn't.
fn ffmpeg_now() -> String {
    sp_video::ffmpeg_program().map_or("none".to_owned(), |path| {
        let stamp = Stamp::of(&path).map_or((0, 0), |stamp| (stamp.len, stamp.changed));
        format!("{} {stamp:?}", path.display())
    })
}

/// How many programs' work ran or waited over the last minute, for each processor: what the system
/// says of itself. Windows says nothing of the kind, so no reading counts there.
fn load_now() -> Option<f64> {
    let said = if cfg!(target_os = "macos") {
        let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "vm.loadavg"]).output().ok()?;
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        std::fs::read_to_string("/proc/loadavg").ok()?
    };
    let minute: f64 = said.split_whitespace().find(|word| *word != "{")?.replace(',', ".").parse().ok()?;
    Some(minute / std::thread::available_parallelism().ok()?.get() as f64)
}

/// Something that reads a video, until its flag is set.
type Looks<T> = Arc<dyn Fn(&Path, &AtomicBool) -> T + Send + Sync>;

/// What does the looking: the real thing, or a test's.
#[derive(Clone)]
struct Tools {
    check: Looks<Check>,
    speed: Looks<Option<f64>>,
    easier: Arc<dyn Fn(&Path) -> sp_video::Easier + Send + Sync>,
    /// Which FFmpeg is on this computer ([`ffmpeg_now`]), and whether the app is fetching it now.
    ffmpeg: Arc<dyn Fn() -> String + Send + Sync>,
    fetching: Arc<dyn Fn() -> bool + Send + Sync>,
    /// How much work waits for each of the computer's processors ([`load_now`]).
    load: Arc<dyn Fn() -> Option<f64> + Send + Sync>,
}

impl Tools {
    fn real() -> Tools {
        Tools {
            check: Arc::new(sp_video::check::check),
            speed: Arc::new(|path, stop| sp_video::check::decode_speed(path, MEASURED, stop)),
            easier: Arc::new(sp_video::check::easier_copy),
            ffmpeg: Arc::new(ffmpeg_now),
            fetching: Arc::new(crate::ffmpeg_fetch::under_way),
            // A made-up speed is as good on a busy computer.
            load: Arc::new(|| match crate::testing_aids::var("SOFTPRESENTER_DECODE_SPEED") {
                Some(_) => Some(0.0),
                None => load_now(),
            }),
        }
    }
}

/// Whether the computer is to be left to the screens: a video plays, something of this app's own
/// show is on them (`in_use`), or this is a Room box whose screens show its main computer's
/// picture (`following`), of which its own show knows nothing.
fn busy(plays: bool, in_use: bool, following: bool) -> bool {
    plays || in_use || following
}

/// What the window asks of the worker.
enum Ask {
    /// Videos just added, or whose files were read anew: looked at at once.
    New(Vec<PathBuf>),
    /// The videos the library had at the start: looked at when nothing is on the screens.
    Library(Vec<PathBuf>),
    /// The screens are free again, or no video plays any more.
    Free,
    /// Someone tried to show it before it was looked at: that comes before anything else, whatever
    /// plays.
    Now(PathBuf),
    /// Its tile has no picture, as it couldn't be read: only what is found of it brings one, so it is
    /// looked at whatever plays, in its turn.
    NoPicture(PathBuf),
    /// It was put on a slide, and only this check says whether it can go in without a still, or has come
    /// whole: someone asked for it, so it too is looked at whatever plays.
    Placed(PathBuf),
    /// A video was on the screens for a while: whether they fell behind on it.
    Played(PathBuf, bool),
}

/// What the worker tells the window.
#[derive(Debug, PartialEq)]
enum Found {
    /// Nothing can be said of a video: it is marked with nothing, and nobody waits for its check.
    Unknown(PathBuf),
    /// One said to be damaged is being written again: its copying had only stood still.
    Anew(PathBuf),
    /// What is so of a video, or a picture, now.
    Video { path: PathBuf, marks: Marks },
    /// A picture's file is quiet, and as this says: one read before it was so is read again.
    Quiet(PathBuf, Stamp),
    /// What is to be told now, of all that was waiting: several are told together.
    Tell(Vec<(PathBuf, What)>),
}

/// What the window's thread sets for the worker to see at once.
#[derive(Default)]
struct Flags {
    /// Something is on the screens, or a video plays.
    busy: AtomicBool,
    /// A video plays on the screens, or an NDI source does: another isn't even looked at then, as
    /// that takes the same chip.
    plays: AtomicBool,
    /// Ends the measurement under way (or the look at one of the library's own videos).
    stop: AtomicBool,
    /// The app is quitting.
    quit: AtomicBool,
}

/// A file waiting to be looked at.
#[derive(Debug)]
struct Job {
    path: PathBuf,
    library: bool,
    /// Someone waits for the answer ([`Ask::Now`]), at this look or the next.
    asked: bool,
    /// A look at it came to nothing for the computer's sake, not the file's. It gets one more.
    unsure: bool,
    tries: u32,
    /// How it was at the last look, when that look couldn't tell.
    was: Option<Stamp>,
}

struct Worker {
    tools: Tools,
    flags: Arc<Flags>,
    asks: Receiver<Ask>,
    found: Sender<Found>,
    wake: Box<dyn Fn() + Send>,
    kept: HashMap<PathBuf, Kept>,
    file: Option<PathBuf>,
    computer: String,
    with: String,
    changed: bool,
    new: VecDeque<Job>,
    /// The videos asked about by [`Ask::NoPicture`] and [`Ask::Placed`], until they turn out to play.
    no_picture: HashSet<PathBuf>,
    library: VecDeque<Job>,
    measure_new: VecDeque<PathBuf>,
    measure_library: VecDeque<PathBuf>,
    later: Vec<(Instant, Job)>,
    /// The videos one reading found slow: when each is measured again, whether it is one of the
    /// library's own, and that reading.
    doubted: BTreeMap<PathBuf, (Instant, bool, f64)>,
    sure_after: Duration,
    /// What was found and isn't yet told, of the new and of the library's own.
    untold: [Vec<(PathBuf, What)>; 2],
    /// The library's own videos rest for as long as each took.
    rest: Option<Instant>,
}

/// When a file is looked at again after `tries` looks, and how many that makes; `None` when it is let be.
/// One that is being copied never is: that can take minutes, and it is over only when the file stays as
/// it is.
fn next_look(tries: u32, copied: bool) -> Option<(Duration, u32)> {
    match copied {
        true if tries < SETTLES => Some((SETTLE, tries + 1)),
        true => Some((AGAIN, tries)),
        false if tries < TRIES => Some(((AGAIN * 2u32.saturating_pow(tries)).min(AGAIN_AT_MOST), tries + 1)),
        false => None,
    }
}

impl Worker {
    fn run(mut self) {
        self.read_file();
        while !self.quitting() {
            // Set down before what is asked is read: whatever is asked after this sets it again.
            self.flags.stop.store(false, Ordering::SeqCst);
            while let Ok(ask) = self.asks.try_recv() {
                self.take(ask);
            }
            self.take_due();
            if self.step() {
                continue;
            }
            self.save();
            let doubted = self.doubted.values().map(|(at, ..)| *at).filter(|at| *at > Instant::now());
            let due = self.later.iter().map(|(at, _)| *at).chain(self.rest).chain(doubted).min();
            let ask = match due {
                Some(at) => self.asks.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => self.asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match ask {
                Ok(ask) => self.take(ask),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.save();
    }

    fn quitting(&self) -> bool {
        self.flags.quit.load(Ordering::SeqCst)
    }

    fn take(&mut self, ask: Ask) {
        let job = |library| move |path| Job { path, library, asked: false, unsure: false, tries: 0, was: None };
        match ask {
            Ask::New(paths) => {
                for path in paths {
                    // One that waited for later, or with the library's own, is looked at now.
                    self.later.retain(|(_, job)| job.path != path);
                    self.library.retain(|job| job.path != path);
                    if !self.new.iter().any(|job| job.path == path) {
                        self.new.push_back(job(false)(path));
                    }
                }
            }
            Ask::Library(paths) => self.library.extend(paths.into_iter().map(job(true))),
            Ask::Free => {}
            Ask::Now(path) => {
                self.later.retain(|(_, job)| job.path != path);
                self.library.retain(|job| job.path != path);
                self.new.retain(|job| job.path != path);
                self.new.push_front(Job { asked: true, ..job(false)(path) });
            }
            Ask::NoPicture(path) => {
                self.no_picture.insert(path);
            }
            Ask::Placed(path) => {
                self.no_picture.insert(path.clone());
                // One just added is looked at sooner than this: only the library's own are taken over.
                let later = self.later.iter().map(|(_, job)| job);
                if self.new.iter().chain(later).any(|job| job.path == path && !job.library) {
                    return;
                }
                self.later.retain(|(_, job)| job.path != path);
                self.library.retain(|job| job.path != path);
                self.new.retain(|job| job.path != path);
                self.new.push_back(job(false)(path));
            }
            Ask::Played(path, behind) => {
                let Some(stamp) = Stamp::of(&path) else { return };
                if self.kept.get(&path).is_none_or(|kept| kept.stamp != stamp) {
                    // Shown before it was looked at, which its own playing put off. Its tile says how it
                    // went now, and the look, still to come, keeps that.
                    let played = Kept {
                        path,
                        stamp,
                        cant: None,
                        silent: false,
                        cut: false,
                        speed: None,
                        measured: false,
                        behind: Some(behind),
                        told: Vec::new(),
                        anew: true,
                        holds: false,
                        ffmpeg: String::new(),
                        used: true,
                        not_whole: false,
                    };
                    self.found_of(&played, false);
                    return;
                }
                // Said though it is what was known already: the window may not have been told that since
                // the start.
                if let Some(mut kept) = self.kept.get(&path).cloned() {
                    // It played, whatever the check made of it.
                    kept.cant = None;
                    kept.told.retain(|what| !matches!(what, What::Cant(_)));
                    self.found_of(&Kept { behind: Some(behind), ..kept }, false);
                }
            }
        }
    }

    /// Puts the files whose time to be looked at again has come in line.
    fn take_due(&mut self) {
        let now = Instant::now();
        if self.rest.is_some_and(|at| at <= now) {
            self.rest = None;
        }
        let (due, later): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.later).into_iter().partition(|(at, _)| *at <= now);
        self.later = later;
        self.new.extend(due.into_iter().map(|(_, job)| job));
        for (path, (at, library, _)) in &self.doubted {
            let line = if *library { &mut self.measure_library } else { &mut self.measure_new };
            if *at <= now && !line.contains(path) {
                line.push_back(path.clone());
            }
        }
    }

    /// The first of the new files that may be looked at now: while a video plays, only one that
    /// someone waits for, or whose tile does.
    fn next_new(&self) -> Option<usize> {
        let plays = self.flags.plays.load(Ordering::SeqCst);
        self.new.iter().position(|job| !plays || self.whatever_plays(job))
    }

    /// Whether a file is looked at though a video plays. (A picture's costs nothing: a few bytes.)
    fn whatever_plays(&self, job: &Job) -> bool {
        job.asked || (!job.library && (self.no_picture.contains(&job.path) || !crate::media::is_video(&job.path)))
    }

    /// Does the most pressing thing there is to do; false when there is nothing now.
    fn step(&mut self) -> bool {
        if let Some(job) = self.next_new().and_then(|at| self.new.remove(at)) {
            self.look(job);
            return true;
        }
        self.tell(false);
        if self.flags.busy.load(Ordering::SeqCst) {
            return false;
        }
        if let Some(path) = self.measure_new.pop_front() {
            self.measure(path, false);
            return true;
        }
        if self.rest.is_some() {
            return false;
        }
        self.tell(true);
        let began = Instant::now();
        if let Some(job) = self.library.pop_front() {
            self.look(job);
        } else if let Some(path) = self.measure_library.pop_front() {
            self.measure(path, true);
        } else {
            return false;
        }
        self.rest = Some(Instant::now() + began.elapsed());
        true
    }

    /// Has the window tell what is still to be told, several together, once no file waits to be
    /// looked at (but for those a playing video holds up). It counts as told only then, so one the
    /// app was quit before is told at the next start. One of the library's own that may still be being
    /// copied is waited for too, for as long as its looks are [`SETTLE`] apart: those copied in just
    /// before the start would each be told of alone.
    fn tell(&mut self, library: bool) {
        let settles = |job: &Job| job.library && job.was.is_some() && job.tries < SETTLES;
        let waiting = if library {
            !self.library.is_empty() || self.later.iter().any(|(_, job)| settles(job))
        } else {
            self.next_new().is_some()
        };
        let of = &mut self.untold[usize::from(library)];
        if waiting || of.is_empty() {
            return;
        }
        let now = std::mem::take(of);
        for (path, what) in &now {
            if let Some(kept) = self.kept.get_mut(path) {
                kept.told.push(what.clone());
            }
        }
        self.changed = true;
        self.say(Found::Tell(now));
    }

    fn say(&self, found: Found) {
        if self.found.send(found).is_ok() {
            (self.wake)();
        }
    }

    /// Whether this look is the one at which a file whose copying may only have stood still is given up,
    /// where the look itself can't tell: the file has gone, or can't be opened.
    fn never_came_whole(&mut self, job: &Job) -> bool {
        let kept = self.kept.get_mut(&job.path).filter(|_| job.tries >= WHOLE_BY);
        kept.is_some_and(|kept| std::mem::take(&mut kept.not_whole))
    }

    /// Looks whether a video plays.
    fn look(&mut self, job: Job) {
        let Some(stamp) = Stamp::of(&job.path) else {
            // It has gone: whoever waits for its check (a slide, a tile with no picture) doesn't past the
            // second look. What was said of it before stays.
            let waited = self.no_picture.contains(&job.path);
            let answered = self.kept.get(&job.path).is_some_and(|kept| kept.used);
            if self.never_came_whole(&job) || waited && !answered && job.tries >= 1 {
                self.say(Found::Unknown(job.path.clone()));
            }
            return self.look_again(job, None);
        };
        if let Some(kept) = self.kept.get_mut(&job.path)
            && kept.holds
            && kept.stamp == stamp
            && (kept.cant.is_none() || kept.ffmpeg == (self.tools.ffmpeg)())
            // The app may be let in with nothing about the file changed.
            && !matches!(kept.cant, Some(Cant::NotAllowed { .. }))
        {
            kept.used = true;
            kept.not_whole &= job.tries < WHOLE_BY;
            let kept = kept.clone();
            self.found_of(&kept, job.library);
            self.watch(&kept, job);
            return;
        }
        if !crate::media::is_video(&job.path) {
            return self.look_at_picture(job, stamp);
        }
        let stop = match (job.library, self.whatever_plays(&job)) {
            (true, _) => &self.flags.stop,
            (false, true) => &self.flags.quit,
            (false, false) => &self.flags.plays,
        };
        let began = Instant::now();
        let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.tools.check)(&job.path, stop)))
            .unwrap_or(Check { picture: Err(Why::Unfinished), sound: Sound::None });
        if self.quitting() {
            return;
        }
        let same = Stamp::of(&job.path) == Some(stamp);
        let cant = match &check.picture {
            Err(Why::Unfinished) if stop.load(Ordering::SeqCst) => {
                let line = if job.library { &mut self.library } else { &mut self.new };
                line.push_front(job);
                return;
            }
            // Nothing the file is to blame for: it is tried once more later, and then let be until the
            // next start, with nothing wrong said of it.
            Err(Why::Unfinished) if job.unsure => {
                crate::applog::event("video check", &format!("nothing can be said of {}", job.path.display()));
                self.say(Found::Unknown(job.path));
                return;
            }
            Err(Why::Unfinished) => return self.look_again(Job { unsure: true, ..job }, None),
            // The app is fetching FFmpeg: it may play in a moment.
            Err(Why::NoFfmpeg) if (self.tools.fetching)() => return self.look_again(job, None),
            Err(why) if !why.is_sure() => {
                // There, and not to be opened for now (another program has it to itself, say): the
                // window doesn't wait for an answer past the second look.
                // (The copying of one may go on, by a program that lets no other read it.)
                let copied = self.kept.get(&job.path).is_some_and(|kept| kept.not_whole);
                if same && (self.never_came_whole(&job) || !copied && job.tries == 1) {
                    self.say(Found::Unknown(job.path.clone()));
                }
                return self.look_again(job, None);
            }
            // A file still being copied looks damaged. It counts only once the file is as it was
            // at the look before.
            Err(why) if why.may_be_half_copied() && job.was != Some(stamp) && (!same || fresh(&job.path)) => {
                if self.kept.get(&job.path).is_some_and(|kept| kept.used && kept.cant.is_some() && kept.stamp != stamp)
                {
                    self.kept.remove(&job.path);
                    for untold in &mut self.untold {
                        untold.retain(|(path, _)| *path != job.path);
                    }
                    self.changed = true;
                    self.say(Found::Anew(job.path.clone()));
                    return self.look_again(Job { tries: 0, ..job }, Some(stamp));
                }
                return self.look_again(job, Some(stamp));
            }
            Err(why) => Cant::of(why, &job.path),
            Ok(_) => None,
        };
        let not_whole = job.was.is_some() && matches!(cant, Some(Cant::Unreadable | Cant::OnlySound));
        // (Looked at again soon, however many looks it took to find it standing still.)
        let job = if not_whole { Job { tries: 0, ..job } } else { job };
        let silent = check.sound == Sound::CantDecode;
        let said = match &cant {
            Some(cant) => format!("{} can't be played here: {cant:?}", job.path.display()),
            None => format!("{} plays{}", job.path.display(), if silent { ", without its sound" } else { "" }),
        };
        crate::applog::event("video check", &format!("{said} ({:?})", began.elapsed()));
        if cant.is_none() {
            self.no_picture.remove(&job.path);
        }
        let before = self.kept.remove(&job.path).filter(|kept| kept.stamp == stamp);
        let kept = Kept {
            path: job.path.clone(),
            stamp,
            cant,
            silent,
            cut: false,
            speed: None,
            measured: false,
            behind: before.as_ref().and_then(|kept| kept.behind),
            told: before.map(|kept| kept.told).unwrap_or_default(),
            anew: false,
            holds: true,
            ffmpeg: (self.tools.ffmpeg)(),
            used: true,
            not_whole,
        };
        self.found_of(&kept, job.library);
        if same {
            self.watch(&kept, job);
        } else {
            // It plays, and is still being written: looked at again when it is whole.
            self.look_again(job, None);
        }
    }

    /// Waits until a picture's file has stopped changing, says how it is then, and looks whether it is
    /// cut short, which one still being copied is as well. One that can't be read for now (its drive or
    /// share went, or another program has it to itself) is looked at again, and what was said of it stays.
    fn look_at_picture(&mut self, job: Job, stamp: Stamp) {
        if job.was != Some(stamp) && fresh(&job.path) {
            return self.look_again(job, Some(stamp));
        }
        let cut = match crate::media::says_if_cut(&job.path) {
            true => crate::picture_reading::cut_short(&job.path),
            false => Ok(false),
        };
        let Ok(cut) = cut else { return self.look_again(job, None) };
        self.say(Found::Quiet(job.path.clone(), stamp));
        let before = self.kept.remove(&job.path);
        if !cut {
            self.changed |= before.is_some();
            for untold in &mut self.untold {
                untold.retain(|(path, _)| *path != job.path);
            }
            if before.is_some() {
                self.say(Found::Video { path: job.path, marks: Marks::default() });
            }
            return;
        }
        crate::applog::event("video check", &format!("{} is cut short", job.path.display()));
        let kept = Kept {
            path: job.path.clone(),
            stamp,
            cant: None,
            silent: false,
            cut,
            speed: None,
            measured: true,
            behind: None,
            told: before.filter(|kept| kept.stamp == stamp).map(|kept| kept.told).unwrap_or_default(),
            anew: false,
            holds: true,
            ffmpeg: String::new(),
            used: true,
            not_whole: false,
        };
        self.found_of(&kept, job.library);
        self.watch(&kept, job);
    }

    /// Keeps what was found of a video, and tells the window: what is so, and what is new to tell.
    fn found_of(&mut self, kept: &Kept, library: bool) {
        for untold in &mut self.untold {
            untold.retain(|(path, _)| *path != kept.path);
        }
        let new = kept.wrong().into_iter().filter(|what| !kept.told.contains(what));
        self.untold[usize::from(library)].extend(new.map(|what| (kept.path.clone(), what)));
        self.changed |= self.kept.get(&kept.path) != Some(kept);
        let mut marks = kept.marks();
        marks.easier = marks.slow.then(|| (self.tools.easier)(&kept.path));
        self.say(Found::Video { path: kept.path.clone(), marks });
        if kept.cant.is_none() && !kept.measured {
            let line = if library { &mut self.measure_library } else { &mut self.measure_new };
            if !line.contains(&kept.path) {
                line.push_back(kept.path.clone());
            }
        }
        self.kept.insert(kept.path.clone(), kept.clone());
    }

    /// Looks again later at a file nothing could be said of; `was` is how it was, for one that may
    /// be being copied.
    fn look_again(&mut self, job: Job, was: Option<Stamp>) {
        let Some((wait, tries)) = next_look(job.tries, was.is_some()) else { return };
        let asked = job.asked && job.tries == 0;
        self.later.push((Instant::now() + wait, Job { tries, asked, was, ..job }));
    }

    /// Goes on looking whether a file that seemed damaged has changed (a copy over a network can
    /// stand still for longer than it was waited for), or the app is let open one it wasn't.
    fn watch(&mut self, kept: &Kept, job: Job) {
        if kept.cut || matches!(kept.cant, Some(Cant::Unreadable | Cant::OnlySound | Cant::NotAllowed { .. })) {
            self.look_again(Job { asked: false, ..job }, None);
        }
    }

    /// Measures how fast a video decodes.
    fn measure(&mut self, path: PathBuf, library: bool) {
        let Some(kept) = self.kept.get(&path).filter(|kept| Stamp::of(&path) == Some(kept.stamp)).cloned() else {
            self.doubted.remove(&path);
            return;
        };
        let calm = |most| (self.tools.load)().is_some_and(|load| load <= most);
        if !calm(CALM_BEFORE) {
            // It would say more of the other programs than of the video.
            self.doubted.remove(&path);
            return;
        }
        let speed =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.tools.speed)(&path, &self.flags.stop)))
                .unwrap_or(None);
        if self.quitting() {
            return;
        }
        if speed.is_none() && self.flags.stop.load(Ordering::SeqCst) {
            crate::applog::event(
                "video check",
                &format!("stopped measuring {}: the screens come first", path.display()),
            );
            let line = if library { &mut self.measure_library } else { &mut self.measure_new };
            line.push_front(path);
            return;
        }
        let words = speed.map_or("can't be measured".to_owned(), |speed| format!("decodes {speed:.1} times as fast"));
        crate::applog::event("video check", &format!("{} {words}", path.display()));
        let before = self.doubted.remove(&path).map(|(_, _, speed)| speed);
        let slow = speed.filter(|speed| *speed < SLOW_BELOW);
        if slow.is_some() && !calm(CALM_AFTER) {
            return;
        }
        if let (Some(slow), None) = (slow, before) {
            self.doubted.insert(path, (Instant::now() + self.sure_after, library, slow));
            return;
        }
        let speed = speed.map(|speed| before.map_or(speed, |before| speed.max(before)));
        self.found_of(&Kept { speed, measured: true, ..kept }, library);
    }

    fn read_file(&mut self) {
        let saved = self.file.as_ref().and_then(|file| std::fs::read(file).ok());
        let saved: Saved = saved.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        self.kept =
            saved.for_this(&self.computer, &self.with).into_iter().map(|kept| (kept.path.clone(), kept)).collect();
    }

    /// Writes what is kept. Lost, it is only found again, so a failure is a line in the log.
    fn save(&mut self) {
        let Some(file) = self.file.as_ref().filter(|_| std::mem::take(&mut self.changed)) else { return };
        if self.kept.len() > REMEMBERED {
            self.kept.retain(|_, kept| kept.used);
        }
        let mut videos: Vec<Kept> = self.kept.values().cloned().collect();
        videos.sort_by(|a, b| a.path.cmp(&b.path));
        let saved = Saved { computer: self.computer.clone(), with: self.with.clone(), videos };
        let written = serde_json::to_vec_pretty(&saved).map_err(std::io::Error::other).and_then(|bytes| {
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
            crate::whole_file::replace_note(file, &bytes)
        });
        if let Err(problem) = written {
            crate::applog::event("video check", &format!("what was found couldn't be kept: {problem}"));
        }
    }
}

/// A notice that says what is wrong with one file, or with several of a kind.
struct Said {
    kind: usize,
    words: String,
    of: Vec<(PathBuf, What)>,
}

/// What is said of these, all of a kind: one by its name, several as how many.
fn words_for(kind: usize, of: &[(PathBuf, What)]) -> String {
    match of {
        [(path, what)] => what.said(&name_of(path)),
        many => What::said_of(kind, many.len() as u64),
    }
}

/// A song as it was when it was looked through, and the videos in its boxes.
type SongVideos = (Weak<sp_model::Presentation>, Vec<PathBuf>);

/// The checks as the window has them.
#[derive(Default)]
pub struct Checks {
    /// The graphics' name, as the window found them.
    pub graphics: String,
    flags: Arc<Flags>,
    asks: Option<Sender<Ask>>,
    found: Option<Receiver<Found>>,
    /// Every video asked about.
    asked: HashSet<PathBuf>,
    /// The videos the library had at the start, until they are asked about.
    at_start: Option<(Instant, Vec<PathBuf>)>,
    begun: bool,
    looked: Option<Instant>,
    /// The songs' version ([`sp_engine::Show::version`]) when the videos in boxes on their slides
    /// were last looked for, and what was found in each. A song is looked through again only when
    /// it is another than the one kept here, which holds nothing of it.
    songs: (u64, HashMap<Uuid, SongVideos>),
    /// The notices that say that files can't be played, or are cut short, to take back what is no longer so.
    said: Vec<Said>,
    /// The videos whose tiles' pictures were read again because they turned out to play.
    read_again: HashSet<PathBuf>,
    /// The videos whose tiles had no picture at the last look, and wait for their check.
    no_picture: HashSet<PathBuf>,
}

impl Checks {
    /// Starts the thread, if it isn't.
    fn start(&mut self, wake: impl Fn() + Send + 'static) {
        if self.asks.is_some() || self.begun {
            return;
        }
        let (asks, asked) = channel();
        let (found, taken) = channel();
        let (flags, graphics) = (Arc::clone(&self.flags), self.graphics.clone());
        let started = std::thread::Builder::new().name("video check".to_owned()).spawn(move || {
            let processors = std::thread::available_parallelism().map_or(0, usize::from);
            let (system, chip) = (std::env::consts::OS, std::env::consts::ARCH);
            Worker {
                tools: Tools::real(),
                flags,
                asks: asked,
                found,
                wake: Box::new(wake),
                kept: HashMap::new(),
                file: file(),
                computer: format!("{system} {chip}, {processors} processors, {graphics}"),
                with: format!("{}, FFmpeg {}", crate::updates::VERSION, ffmpeg_now()),
                changed: false,
                new: VecDeque::new(),
                no_picture: HashSet::new(),
                library: VecDeque::new(),
                measure_new: VecDeque::new(),
                measure_library: VecDeque::new(),
                later: Vec::new(),
                doubted: BTreeMap::new(),
                sure_after: SURE_AFTER,
                untold: Default::default(),
                rest: None,
            }
            .run();
        });
        match started {
            Ok(_) => (self.asks, self.found) = (Some(asks), Some(taken)),
            Err(problem) => crate::applog::event("video check", &format!("couldn't start: {problem}")),
        }
        self.begun = true;
    }

    /// The app is quitting: the thread ends, and so does what it runs.
    pub fn quit(&mut self) {
        self.flags.quit.store(true, Ordering::SeqCst);
        self.flags.stop.store(true, Ordering::SeqCst);
        self.flags.plays.store(true, Ordering::SeqCst);
        self.asks = None;
    }

    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            let _ = asks.send(ask);
        }
        // After it is sent, so the worker, which sets this down before it reads, never misses it.
        self.flags.stop.store(true, Ordering::SeqCst);
    }

    /// Has a video's file looked at again: it was read anew, so it may have changed. Nothing is
    /// done for one that hasn't.
    pub fn again(&self, path: &Path) {
        if self.asked.contains(path) && self.at_start.is_none() {
            self.ask(Ask::New(vec![path.to_owned()]));
        }
    }

    /// Someone tried to show a video whose answer isn't there yet, or can be another by now
    /// ([`crate::file_facts::FileFacts::to_look_at`]): it is looked at now, whatever plays.
    pub fn now(&mut self, path: &Path) {
        // Its tile's picture is read once more too, if it plays.
        self.read_again.remove(path);
        self.ask(Ask::Now(path.to_owned()));
    }

    /// A video put on a slide waits for its check: it is looked at whatever plays.
    pub fn placed(&self, path: &Path) {
        self.ask(Ask::Placed(path.to_owned()));
    }

    /// A video was on the screens for a while: whether they fell behind on it. Its tile says so,
    /// until it is shown again and they keep up.
    pub fn played(&self, path: &Path, behind: bool) {
        if let Some(asks) = &self.asks {
            let _ = asks.send(Ask::Played(path.to_owned(), behind));
        }
    }

    /// Whether something is on the screens, or a video plays: nothing is measured then, and no video
    /// just added is looked at while another `plays` (but for those of [`Worker::whatever_plays`]).
    fn set_busy(&self, busy: bool, plays: bool) {
        if self.flags.quit.load(Ordering::SeqCst) {
            return;
        }
        let was_plays = self.flags.plays.swap(plays, Ordering::SeqCst);
        let was_busy = self.flags.busy.swap(busy, Ordering::SeqCst);
        if busy && !was_busy {
            self.flags.stop.store(true, Ordering::SeqCst);
        }
        if ((was_busy && !busy) || (was_plays && !plays))
            && let Some(asks) = &self.asks
        {
            let _ = asks.send(Ask::Free);
        }
    }

    /// Asks about the videos not asked about yet, of all there are now.
    fn ask_new(&mut self, now: Vec<PathBuf>) {
        let there: HashSet<&PathBuf> = now.iter().collect();
        self.asked.retain(|path| there.contains(path));
        let new: Vec<PathBuf> = now.into_iter().filter(|path| self.asked.insert(path.clone())).collect();
        if !new.is_empty() {
            self.ask(Ask::New(new));
        }
    }

    /// Asks for the check of those that have no picture on their tiles and wait for it, though a video
    /// plays: in a service a background does all the time, and a file that was still being copied would
    /// say that it is being checked until the end of it.
    fn ask_without_picture(&mut self, now: HashSet<PathBuf>) {
        for path in now.difference(&self.no_picture) {
            self.ask(Ask::NoPicture(path.clone()));
        }
        self.no_picture = now;
    }

    /// Says what is to be told: one video by its name, several of a kind as one notice with how
    /// many.
    fn tell(&mut self, telling: &[(PathBuf, What)], notices: &mut crate::notices::Notices) {
        for kind in 0..3 {
            let mut of: Vec<(PathBuf, What)> =
                telling.iter().filter(|(_, what)| what.kind() == kind).cloned().collect();
            if of.is_empty() {
                continue;
            }
            if kind == 1 {
                notices.warning(words_for(kind, &of));
                continue;
            }
            // Never in two notices.
            for (path, _) in &of {
                self.take_back(path, notices);
            }
            // As many as another notice counts would be the same words, and not be said: it is one of them all.
            let words = words_for(kind, &of);
            let same = self.said.iter().position(|said| said.words == words).map(|at| self.said.remove(at));
            if let Some(before) = same.filter(|_| notices.lists_trouble(&words)) {
                notices.withdraw(&words);
                of.extend(before.of);
            }
            let words = words_for(kind, &of);
            notices.trouble(words.clone());
            self.said.push(Said { kind, words, of });
        }
    }

    /// What was said to be wrong with a file no longer is: the notice goes, or says it of the others it
    /// was said of. One that was cleared from the list is forgotten.
    fn take_back(&mut self, path: &Path, notices: &mut crate::notices::Notices) {
        let Some(at) = self.said.iter().position(|said| said.of.iter().any(|(of, _)| of == path)) else { return };
        let Said { kind, words: old, mut of } = self.said.remove(at);
        of.retain(|(of, _)| of != path);
        if of.is_empty() || !notices.lists_trouble(&old) {
            notices.withdraw(&old);
            return;
        }
        let mut words = words_for(kind, &of);
        // Another that says the same by now is one with it.
        while let Some(at) = self.said.iter().position(|said| said.words == words) {
            let other = self.said.remove(at);
            if notices.lists_trouble(&words) {
                notices.withdraw(&words);
                of.extend(other.of);
                words = words_for(kind, &of);
            }
        }
        notices.reword(&old, &words);
        self.said.push(Said { kind, words, of });
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Testing aid: SOFTPRESENTER_NOTICES=`video` (one video that can't play), `videos` (one of each
/// kind, with the list open) or `videos-many` (several of each) tells of the media bin's videos,
/// in their order, as if the thread had found it of them, for pictures of the notices and tiles.
/// Every sentence is made where the app makes it.
pub fn made_up(look: &str, videos: Vec<PathBuf>, state: &mut crate::home::HomeState) {
    let av1 = Marks { cant: Some(Cant::NoDecoder("AV1".to_owned())), ..Marks::default() };
    let kinds = [
        av1,
        Marks { slow: true, easier: Some(sp_video::Easier::At1080p), ..Marks::default() },
        Marks { silent: true, ..Marks::default() },
        Marks { cant: Some(Cant::Unreadable), ..Marks::default() },
    ];
    let most = match look {
        "video" => 1,
        "videos" => kinds.len(),
        _ => videos.len(),
    };
    let mut told = Vec::new();
    for (path, marks) in videos.into_iter().zip(kinds.iter().cycle()).take(most) {
        let cant = marks.cant.clone().map(What::Cant);
        told.extend(cant.or(marks.silent.then_some(What::Silent)).map(|what| (path.clone(), what)));
        state.files.checked(&path, marks.clone());
    }
    let mut checks = Checks::default();
    for some in told.chunks(if look == "videos-many" { told.len().max(1) } else { 1 }) {
        checks.tell(some, &mut state.notices);
    }
}

/// The videos in the boxes of some objects.
fn in_boxes<'a>(objects: impl IntoIterator<Item = &'a sp_model::Object>) -> impl Iterator<Item = PathBuf> {
    objects.into_iter().filter_map(|object| match &object.kind {
        sp_model::ObjectKind::Image { file, .. } if crate::media::is_video(Path::new(file)) => {
            crate::images::resolve(file)
        }
        _ => None,
    })
}

impl crate::App {
    /// Every video the library names: the media bin's, and those in boxes on slides, themes,
    /// props and stage layouts. One whose file is known to be away is left out until it is back. And the
    /// bin's pictures, for whether they were read whole, once they have been read or refused: at a start
    /// all together, when the last has been, so what is wrong with them is told as one.
    fn videos_named(&mut self) -> Vec<PathBuf> {
        let Some(running) = self.running.as_ref() else { return Vec::new() };
        let state = &running.home_state;
        let away = |path: &Path| state.files.unavailable(path) == Some(crate::media::Unavailable::Missing);
        let mut all: Vec<PathBuf> = self
            .show
            .media()
            .iter()
            .filter(|item| {
                let picture = || {
                    let refused = state.files.unavailable(&item.path) == Some(crate::media::Unavailable::Unreadable);
                    self.bin_pictures.small(item.id).is_some() || refused
                };
                let read = self.bin_started.is_none();
                item.ndi.is_none() && (crate::media::is_video(&item.path) && !away(&item.path) || read && picture())
            })
            .map(|item| item.path.clone())
            .collect();
        let (version, songs) = &mut self.media_check.songs;
        if std::mem::replace(version, self.show.version()) != self.show.version() {
            let mut before = std::mem::take(songs);
            for song in self.show.presentations() {
                let known =
                    before.remove(&song.id).filter(|(known, _)| std::ptr::eq(known.as_ptr(), Arc::as_ptr(song)));
                let look = || song.slides().flat_map(|(_, slide)| in_boxes(&slide.objects)).collect();
                songs.insert(song.id, known.unwrap_or_else(|| (Arc::downgrade(song), look())));
            }
        }
        all.extend(songs.values().flat_map(|(_, boxes)| boxes.iter().cloned()));
        for theme in &self.themes {
            let templates = theme.templates.iter().chain(theme.versions.iter().flat_map(|version| &version.templates));
            all.extend(templates.flat_map(|template| in_boxes(&template.objects)));
        }
        all.extend(state.props.iter().flat_map(|prop| in_boxes(&prop.slide.objects)));
        all.extend(state.stage_layouts.iter().flat_map(|layout| in_boxes(&layout.objects)));
        let mut seen = HashSet::new();
        all.retain(|path| seen.insert(path.clone()));
        all
    }

    /// Keeps the checks going: has videos new to the library looked at, takes in what was found,
    /// and tells it. Says when to come back, if there is something to come back for.
    pub(crate) fn tick_media_check(&mut self) -> Option<Instant> {
        self.running.as_ref()?;
        let live = self.show.live_media().and_then(|at| self.show.media().get(at));
        let plays = self.video.is_some()
            || self.video_leaving.is_some()
            || !self.slide_videos.is_empty()
            || self.announcing.as_ref().is_some_and(|on| on.video.is_some())
            || live.is_some_and(|item| item.ndi.is_some());
        self.media_check.set_busy(busy(plays, self.screens_in_use(), self.room_following()), plays);
        self.take_checked();
        if let Some(path) = self.running.as_mut().and_then(|running| running.home_state.look_again.take()) {
            self.look_at_refused_again(&path);
        }
        let now = Instant::now();
        // Not at every pass of the loop: a look asked for too soon is made when its time comes.
        if let Some(due) = self.media_check.looked.map(|at| at + LOOK_EVERY).filter(|due| *due > now) {
            return Some(due);
        }
        self.media_check.looked = Some(now);
        let videos = self.videos_named();
        if !self.media_check.begun {
            let waker = self.waker.clone();
            self.media_check.start(move || {
                if let Some(waker) = &waker {
                    let _ = waker.send_event(crate::AppEvent::MediaRead);
                }
            });
            self.media_check.asked = videos.iter().cloned().collect();
            self.media_check.at_start = Some((now + AFTER_START, videos));
            return self.media_check.at_start.as_ref().map(|(at, _)| *at);
        }
        // The library's own, once the bin's pictures are read and the start is over.
        if self.media_check.at_start.as_ref().is_some_and(|(at, _)| *at <= now)
            && self.bin_started.is_none()
            && let Some((_, theirs)) = self.media_check.at_start.take()
        {
            // Those found to be away meanwhile are asked about when they are back.
            let theirs: Vec<PathBuf> = theirs.into_iter().filter(|path| videos.contains(path)).collect();
            if !theirs.is_empty() {
                self.media_check.ask(Ask::Library(theirs));
            }
        }
        self.media_check.ask_new(videos);
        let waits = |item: &&sp_model::MediaItem| {
            self.running.as_ref().is_some_and(|running| running.home_state.files.unchecked(&item.path))
        };
        let waiting = self.show.media().iter().filter(waits).map(|item| item.path.clone()).collect();
        self.media_check.ask_without_picture(waiting);
        self.media_check.at_start.as_ref().map(|(at, _)| (*at).max(now + LOOK_EVERY))
    }

    /// Lets go of a video's failure to play, to have it tried anew where it is up. It is checked anew
    /// too: it may be another file by now, and its check may have marked the one that failed. True when
    /// there was a failure.
    pub(crate) fn let_failure_go(&mut self, path: &Path) -> bool {
        let Some(running) = self.running.as_mut() else { return false };
        let failed = running.home_state.files.forget_failure(path);
        if failed {
            // (Its tile loses the mark.)
            running.home_window.request_redraw();
            self.media_check.now(path);
        }
        failed
    }

    /// Someone asked for a file that is refused: whatever was wrong with it, it is looked at again, as
    /// it may be another by now under the same name. Its tile, and what `media show` says, follow once
    /// that is done; one that failed as it played, and is still up, is opened again at once.
    fn look_at_refused_again(&mut self, path: &Path) {
        let Some(running) = self.running.as_ref() else { return };
        let unreadable = running.home_state.files.unavailable(path) == Some(crate::media::Unavailable::Unreadable);
        let failed = self.let_failure_go(path);
        if unreadable {
            if crate::media::is_video(path) {
                self.media_check.now(path);
            } else if let Some(item) = self.show.media().iter().find(|item| item.path == path)
                && !self.bin_pictures.reading(item.id)
            {
                self.bin_pictures.read(item.id, path);
            }
        }
        if failed {
            self.refresh_output();
        }
    }

    /// Takes in what the thread found.
    fn take_checked(&mut self) {
        let Some(found) = self.media_check.found.as_ref() else { return };
        let found: Vec<Found> = found.try_iter().collect();
        if found.is_empty() {
            return;
        }
        for found in found {
            let Some(running) = self.running.as_mut() else { return };
            let state = &mut running.home_state;
            match found {
                Found::Video { path, marks } => {
                    if marks.cant.is_none() && !marks.cut {
                        // It plays: a notice that said it can't goes, and a tile that couldn't
                        // show its picture (the file was still being copied) tries again.
                        self.media_check.take_back(&path, &mut state.notices);
                        let unread = crate::media::is_video(&path) && state.files.picture_refused(&path);
                        let unread = self.show.media().iter().find(|item| unread && item.path == path);
                        // Once: read and refused again, it is let be.
                        if let Some(item) = unread
                            && self.media_check.read_again.insert(path.clone())
                        {
                            self.bin_pictures.read(item.id, &path);
                        }
                    } else {
                        self.media_check.read_again.remove(&path);
                    }
                    state.files.checked(&path, marks);
                }
                Found::Unknown(path) => {
                    self.media_check.take_back(&path, &mut state.notices);
                    state.files.check_gave_up(&path);
                }
                Found::Anew(path) => {
                    self.media_check.take_back(&path, &mut state.notices);
                    state.files.check_anew(&path);
                }
                Found::Quiet(path, now) => {
                    if let Some(item) = self.show.media().iter().find(|item| item.path == path) {
                        self.bin_pictures.read_if_changed(item.id, &path, now);
                    }
                }
                Found::Tell(mut told) => {
                    // A picture of which nothing can be drawn has a notice of its own: it can't be read.
                    told.retain(|(path, what)| *what != What::Cut || state.files.unavailable(path).is_none());
                    self.media_check.tell(&told, &mut state.notices);
                }
            }
        }
        // A video asked for on a slide may have waited to hear that it plays without a still.
        if !self.bringing.stills.is_empty()
            && let Some(waker) = &self.waker
        {
            let _ = waker.send_event(crate::AppEvent::MediaRead);
        }
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sp-media-check-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    /// A file that was last changed long ago.
    fn old_file(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, name).expect("a file");
        path
    }

    fn plays() -> Check {
        Check { picture: Ok(sp_video::check::Player::Ffmpeg), sound: Sound::Plays }
    }

    fn cant(why: Why) -> Check {
        Check { picture: Err(why), sound: Sound::None }
    }

    fn no_decoder() -> Why {
        Why::NoDecoder("AV1".to_owned())
    }

    fn tools(check: impl Fn(&Path, &AtomicBool) -> Check + Send + Sync + 'static, speed: f64) -> Tools {
        Tools {
            check: Arc::new(check),
            speed: Arc::new(move |_, stop| (!stop.load(Ordering::SeqCst)).then_some(speed)),
            ffmpeg: Arc::new(|| "one".to_owned()),
            easier: Arc::new(|_| sp_video::Easier::Smaller),
            fetching: Arc::new(|| false),
            load: Arc::new(|| Some(0.1)),
        }
    }

    struct Run {
        flags: Arc<Flags>,
        asks: Sender<Ask>,
        found: Receiver<Found>,
        thread: std::thread::JoinHandle<()>,
    }

    impl Run {
        fn new(tools: Tools, file: Option<PathBuf>) -> Run {
            let (asks, asked) = channel();
            let (found, taken) = channel();
            let flags = Arc::<Flags>::default();
            let worker = Worker {
                tools,
                flags: Arc::clone(&flags),
                asks: asked,
                found,
                wake: Box::new(|| {}),
                kept: HashMap::new(),
                file,
                computer: "this".to_owned(),
                with: "1".to_owned(),
                changed: false,
                new: VecDeque::new(),
                no_picture: HashSet::new(),
                library: VecDeque::new(),
                measure_new: VecDeque::new(),
                measure_library: VecDeque::new(),
                later: Vec::new(),
                doubted: BTreeMap::new(),
                sure_after: Duration::from_millis(300),
                untold: Default::default(),
                rest: None,
            };
            Run { flags, asks, found: taken, thread: std::thread::spawn(move || worker.run()) }
        }

        fn new_file(&self, path: &Path) {
            self.asks.send(Ask::New(vec![path.to_owned()])).expect("asked");
        }

        /// All that is found until nothing has been for `quiet`.
        fn all(&self, quiet: Duration) -> Vec<Found> {
            std::iter::from_fn(|| self.found.recv_timeout(quiet).ok()).collect()
        }

        fn end(self) {
            self.flags.quit.store(true, Ordering::SeqCst);
            self.flags.stop.store(true, Ordering::SeqCst);
            self.flags.plays.store(true, Ordering::SeqCst);
            drop(self.asks);
            self.thread.join().expect("it ends");
        }
    }

    /// Longer than a busy computer keeps the thread waiting between two answers.
    const QUIET: Duration = Duration::from_secs(2);

    /// What the last word on a video says of it.
    fn last_marks(found: &[Found]) -> Marks {
        let of = |found: &Found| match found {
            Found::Video { marks, .. } => Some(marks.clone()),
            Found::Tell(_) | Found::Unknown(_) | Found::Anew(_) | Found::Quiet(..) => None,
        };
        found.iter().rev().find_map(of).unwrap_or_default()
    }

    fn told(found: &[Found]) -> Vec<What> {
        found
            .iter()
            .flat_map(|found| match found {
                Found::Tell(told) => told.iter().map(|(_, what)| what.clone()).collect(),
                Found::Video { .. } | Found::Unknown(_) | Found::Anew(_) | Found::Quiet(..) => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_good_video_is_not_told_of_and_a_bad_one_is_once() {
        let dir = folder("once");
        let (good, bad) = (old_file(&dir, "good.mp4"), old_file(&dir, "bad.mp4"));
        let check = |path: &Path, _: &AtomicBool| if name_of(path) == "bad.mp4" { cant(no_decoder()) } else { plays() };
        let kept = dir.join("kept.json");
        let run = Run::new(tools(check, 9.0), Some(kept.clone()));
        run.new_file(&good);
        let found = run.all(QUIET);
        assert!(!found.is_empty() && told(&found).is_empty(), "{found:?}");
        run.new_file(&bad);
        let found = run.all(QUIET);
        assert_eq!(told(&found), [What::Cant(Cant::NoDecoder("AV1".to_owned()))]);
        run.end();
        // Started again: its tile is told, and the notice isn't said again.
        let run = Run::new(tools(check, 9.0), Some(kept));
        run.asks.send(Ask::Library(vec![good, bad.clone()])).expect("asked");
        let found = run.all(QUIET);
        assert!(told(&found).is_empty(), "{found:?}");
        let marked =
            |found: &Found| matches!(found, Found::Video { path, marks, .. } if *path == bad && marks.cant.is_some());
        assert!(found.iter().any(marked), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_slow_video_is_marked_once_the_screens_are_free_and_never_told_of() {
        let dir = folder("slow");
        let slow = old_file(&dir, "slow.mp4");
        let run = Run::new(tools(|_, _| plays(), 0.7), None);
        run.flags.busy.store(true, Ordering::SeqCst);
        run.new_file(&slow);
        assert!(!last_marks(&run.all(QUIET)).slow, "measured while something is on the screens");
        run.flags.busy.store(false, Ordering::SeqCst);
        run.asks.send(Ask::Free).expect("asked");
        let found = run.all(QUIET);
        assert!(last_marks(&found).slow && told(&found).is_empty(), "{found:?}");
        // Shown, it kept up: that counts for more. Then it didn't.
        run.asks.send(Ask::Played(slow.clone(), false)).expect("asked");
        assert!(!last_marks(&run.all(QUIET)).slow);
        run.asks.send(Ask::Played(slow, true)).expect("asked");
        let found = run.all(QUIET);
        assert!(last_marks(&found).slow && told(&found).is_empty(), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A Room box that shows its main computer's picture has nothing of its own on the screens:
    /// no video is measured there meanwhile.
    #[test]
    fn nothing_is_measured_while_a_box_shows_its_main_computers_picture() {
        assert!(busy(false, false, true));
        assert!(busy(true, false, false) && busy(false, true, false));
        assert!(!busy(false, false, false));
    }

    #[test]
    fn one_slow_reading_alone_is_not_told_of() {
        let dir = folder("doubted");
        let video = old_file(&dir, "video.mp4");
        let readings = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&readings);
        let mut tools = tools(|_, _| plays(), 9.0);
        tools.speed = Arc::new(move |_, _| Some(if counted.fetch_add(1, Ordering::SeqCst) == 0 { 0.7 } else { 1.8 }));
        let run = Run::new(tools, None);
        run.new_file(&video);
        let found = run.all(QUIET);
        assert!(told(&found).is_empty(), "{found:?}");
        assert_eq!(readings.load(Ordering::SeqCst), 2);
        assert!(matches!(found.last(), Some(Found::Video { marks, .. }) if *marks == Marks::default()), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_measurement_is_given_up_when_something_goes_on_the_screens_and_made_after() {
        let dir = folder("given-up");
        let video = old_file(&dir, "video.mp4");
        let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&made);
        let mut tools = tools(|_, _| plays(), 9.0);
        // The first measurement goes on until it is stopped.
        tools.speed = Arc::new(move |_, stop| {
            if counted.fetch_add(1, Ordering::SeqCst) > 0 {
                return Some(0.5);
            }
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            None
        });
        let run = Run::new(tools, None);
        run.new_file(&video);
        while made.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.stop.store(true, Ordering::SeqCst);
        assert!(told(&run.all(QUIET)).is_empty());
        assert_eq!(made.load(Ordering::SeqCst), 1, "not begun again while the screens are in use");
        run.flags.busy.store(false, Ordering::SeqCst);
        run.asks.send(Ask::Free).expect("asked");
        assert!(last_marks(&run.all(QUIET)).slow);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nothing_is_said_of_speed_on_a_busy_computer_or_one_that_cant_say() {
        let dir = folder("load");
        let video = old_file(&dir, "video.mp4");
        for load in [Some(2.5), None] {
            let mut tools = tools(|_, _| plays(), 0.3);
            tools.load = Arc::new(move || load);
            let run = Run::new(tools, None);
            run.new_file(&video);
            assert_eq!(last_marks(&run.all(QUIET)), Marks::default(), "{load:?}");
            run.end();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A deck key, a loop or a playlist may ask for the same broken video again and again.
    #[test]
    fn a_broken_video_asked_for_many_times_is_read_once() {
        let dir = folder("asked again");
        let bad = old_file(&dir, "bad.mp4");
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // The first look waits, as on a drive that doesn't answer.
        let (answer, answered) = channel::<()>();
        let answered = std::sync::Mutex::new(answered);
        let counted = Arc::clone(&reads);
        let check = move |_: &Path, _: &AtomicBool| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                let _ = answered.lock().expect("the answer").recv();
            }
            cant(no_decoder())
        };
        let run = Run::new(tools(check, 9.0), None);
        let ask = || run.asks.send(Ask::Now(bad.clone())).expect("asked");
        for _ in 0..50 {
            ask();
        }
        assert!(run.all(QUIET).is_empty(), "nothing is known of it yet");
        assert_eq!(reads.load(Ordering::SeqCst), 1, "one look waits for the drive");
        answer.send(()).expect("the drive answers");
        assert_eq!(told(&run.all(QUIET)).len(), 1);
        for _ in 0..50 {
            ask();
        }
        assert!(told(&run.all(QUIET)).is_empty(), "told of once");
        assert_eq!(reads.load(Ordering::SeqCst), 1, "the same file isn't read again");
        // Another file under its name is.
        std::fs::write(&bad, "another one").expect("a file");
        ask();
        run.all(QUIET);
        assert_eq!(reads.load(Ordering::SeqCst), 2);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_still_being_copied_is_not_told_of_and_a_damaged_one_is() {
        let dir = folder("copied");
        let check = |path: &Path, _: &AtomicBool| {
            let whole = std::fs::read(path).is_ok_and(|bytes| bytes.ends_with(b"end"));
            if whole { plays() } else { cant(Why::Unreadable) }
        };
        let run = Run::new(tools(check, 9.0), None);
        let copied = dir.join("copied.mp4");
        std::fs::write(&copied, "some").expect("the start of it");
        run.new_file(&copied);
        std::thread::sleep(Duration::from_secs(1));
        std::fs::write(&copied, "some more").expect("more of it");
        std::thread::sleep(SETTLE);
        std::fs::write(&copied, "some more, and the end").expect("all of it");
        let found = run.all(SETTLE + QUIET);
        assert!(told(&found).is_empty(), "{found:?}");
        assert!(matches!(found.first(), Some(Found::Video { marks, .. }) if marks.cant.is_none()), "{found:?}");
        // One that stays as it is, cut short, is told of at the second look.
        let short = dir.join("short.mp4");
        std::fs::write(&short, "some").expect("a cut short one");
        run.new_file(&short);
        let found = run.all(SETTLE + QUIET);
        assert_eq!(told(&found), [What::Cant(Cant::Unreadable)]);
        assert!(last_marks(&found).not_whole, "{found:?}");
        // Its copying had only stood still: that is said once it goes on, and it is looked at till the end.
        std::thread::sleep(AGAIN - (SETTLE + QUIET) - QUIET);
        std::fs::write(&short, "some more").expect("more of it");
        assert_eq!(run.found.recv_timeout(AGAIN), Ok(Found::Anew(short.clone())));
        std::fs::write(&short, "some more, and the end").expect("all of it");
        let found = run.all(SETTLE + QUIET);
        assert!(matches!(found.first(), Some(Found::Video { marks, .. }) if marks.cant.is_none()), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_is_away_is_not_told_of() {
        let run = Run::new(tools(|_, _| cant(Why::Away), 9.0), None);
        run.new_file(Path::new("/nowhere/at all.mp4"));
        assert!(run.all(QUIET).is_empty());
        run.end();
    }

    #[test]
    fn what_wasnt_told_before_the_app_quit_is_told_at_the_next_start() {
        let dir = folder("untold");
        let videos = vec![old_file(&dir, "silent.mp4"), old_file(&dir, "long.mp4")];
        let kept = dir.join("kept.json");
        let silent = || Check { sound: Sound::CantDecode, ..plays() };
        let blocked = Arc::new(AtomicBool::new(false));
        let say = Arc::clone(&blocked);
        // The second is being looked at when the app quits.
        let first = move |path: &Path, stop: &AtomicBool| {
            if name_of(path) == "silent.mp4" {
                return silent();
            }
            say.store(true, Ordering::SeqCst);
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            cant(Why::Unfinished)
        };
        let run = Run::new(tools(first, 9.0), Some(kept.clone()));
        run.asks.send(Ask::Library(videos.clone())).expect("asked");
        while !blocked.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let found = run.all(QUIET);
        assert!(last_marks(&found).silent && told(&found).is_empty(), "found, and not told: {found:?}");
        run.end();
        let second = move |path: &Path, _: &AtomicBool| if name_of(path) == "silent.mp4" { silent() } else { plays() };
        let run = Run::new(tools(second, 9.0), Some(kept));
        run.asks.send(Ask::Library(videos)).expect("asked");
        assert_eq!(told(&run.all(QUIET)), [What::Silent]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quitting_ends_a_check_under_way() {
        let dir = folder("quit");
        let video = old_file(&dir, "video.mp4");
        let begun = Arc::new(AtomicBool::new(false));
        let say = Arc::clone(&begun);
        let check = move |_: &Path, stop: &AtomicBool| {
            say.store(true, Ordering::SeqCst);
            while !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            cant(Why::Unfinished)
        };
        let run = Run::new(tools(check, 9.0), None);
        run.new_file(&video);
        while !begun.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let asked = Instant::now();
        run.end();
        assert!(asked.elapsed() < Duration::from_secs(1), "it took {:?}", asked.elapsed());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_librarys_bad_videos_are_told_of_together_at_the_end() {
        let dir = folder("many");
        let videos: Vec<PathBuf> = (0..60).map(|n| old_file(&dir, &format!("{n}.mp4"))).collect();
        let check = |path: &Path, _: &AtomicBool| {
            if name_of(path).starts_with('1') { cant(no_decoder()) } else { plays() }
        };
        let run = Run::new(tools(check, 9.0), None);
        run.asks.send(Ask::Library(videos)).expect("asked");
        let found = run.all(QUIET);
        assert_eq!(told(&found).len(), 11);
        assert_eq!(found.iter().filter(|found| matches!(found, Found::Tell(_))).count(), 1);
        run.end();
        let mut checks = Checks::default();
        let all: Vec<(PathBuf, What)> = told(&found).into_iter().map(|what| (PathBuf::from("/a.mp4"), what)).collect();
        with_language(Language::English, || {
            let mut notices = crate::notices::Notices::default();
            checks.tell(&all, &mut notices);
            let said: Vec<String> = notices.entries().map(|notice| notice.text.clone()).collect();
            assert_eq!(
                said,
                ["11 videos can't be played on this computer. Point at their tiles in the media bin to see why."]
            );
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Those copied in just before the start are looked at twice, as they may not be whole yet, each in
    /// its turn: they are told of together all the same.
    #[test]
    fn the_librarys_bad_videos_just_copied_in_are_told_of_together_too() {
        let dir = folder("many-fresh");
        let videos: Vec<PathBuf> = (0..4).map(|n| old_file(&dir, &format!("{n}.mp4"))).collect();
        let check = |_: &Path, _: &AtomicBool| {
            // (So that their second looks come one after the other.)
            std::thread::sleep(Duration::from_millis(100));
            cant(Why::Unreadable)
        };
        let run = Run::new(tools(check, 9.0), None);
        run.asks.send(Ask::Library(videos)).expect("asked");
        let found = run.all(SETTLE + QUIET);
        assert_eq!(told(&found).len(), 4, "{found:?}");
        assert_eq!(found.iter().filter(|found| matches!(found, Found::Tell(_))).count(), 1, "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Four told of together, and one of them comes whole: the notice says it of the three others, and then
    /// of those left, by its name once it is one. One that is damaged again is told of once more, alone.
    #[test]
    fn a_video_that_comes_whole_is_no_longer_counted_with_the_bad_ones() {
        let dir = folder("one-of-many");
        let videos: Vec<PathBuf> = (0..4).map(|n| old_file(&dir, &format!("{n}.mp4"))).collect();
        let check = |path: &Path, _: &AtomicBool| {
            let whole = std::fs::read(path).is_ok_and(|bytes| bytes.ends_with(b"end"));
            if whole { plays() } else { cant(Why::Unreadable) }
        };
        let run = Run::new(tools(check, 9.0), None);
        run.asks.send(Ask::Library(videos.clone())).expect("asked");
        let (mut checks, mut notices) = (Checks::default(), crate::notices::Notices::default());
        // As the window does (`take_checked`).
        let take = |found: Vec<Found>, checks: &mut Checks, notices: &mut crate::notices::Notices| {
            for found in found {
                match found {
                    Found::Tell(told) => checks.tell(&told, notices),
                    Found::Anew(path) => checks.take_back(&path, notices),
                    Found::Video { path, marks } if marks.cant.is_none() => checks.take_back(&path, notices),
                    _ => {}
                }
            }
        };
        let said = |notices: &crate::notices::Notices| -> Vec<String> {
            notices.entries().map(|notice| notice.text.clone()).collect()
        };
        let many = |n| {
            format!("{n} videos can't be played on this computer. Point at their tiles in the media bin to see why.")
        };
        with_language(Language::English, || {
            take(run.all(SETTLE + QUIET), &mut checks, &mut notices);
            assert_eq!(said(&notices), [many(4)]);
            std::fs::write(&videos[0], "all of it, and the end").expect("all of it");
            take(run.all(AGAIN + QUIET), &mut checks, &mut notices);
            assert_eq!(said(&notices), [many(3)]);
            let damaged = What::Cant(Cant::Unreadable);
            checks.take_back(&videos[1], &mut notices);
            checks.tell(&[(videos[1].clone(), damaged.clone())], &mut notices);
            assert_eq!(said(&notices), [damaged.said("1.mp4"), many(2)]);
            checks.take_back(&videos[2], &mut notices);
            assert_eq!(said(&notices), [damaged.said("1.mp4"), damaged.said("3.mp4")]);
            checks.take_back(&videos[1], &mut notices);
            // One cleared from the list isn't said again.
            checks.tell(&[(videos[0].clone(), damaged.clone()), (videos[1].clone(), damaged.clone())], &mut notices);
            notices.withdraw(&many(2));
            checks.take_back(&videos[0], &mut notices);
            assert_eq!(said(&notices), [damaged.said("3.mp4")]);
            checks.take_back(&videos[3], &mut notices);
            assert!(said(&notices).is_empty());
            // As many again are counted with those before.
            let two = |from: usize| [0, 1].map(|n| (PathBuf::from(format!("/{}.mp4", from + n)), damaged.clone()));
            checks.tell(&two(10), &mut notices);
            checks.tell(&two(20), &mut notices);
            assert_eq!(said(&notices), [many(4)]);
            // Nor do two that come to the same count become one that says half of it.
            checks.tell(&[30, 31, 32].map(|n| (PathBuf::from(format!("/{n}.mp4")), damaged.clone())), &mut notices);
            assert_eq!(said(&notices), [many(3), many(4)]);
            checks.take_back(Path::new("/10.mp4"), &mut notices);
            assert_eq!(said(&notices), [many(6)]);
        });
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One put on a slide, found damaged as its copying stood still, is found to be whole though a background
    /// plays all the while: also when it was still being copied at one of the looks in between.
    #[test]
    fn a_video_put_on_a_slide_comes_whole_though_another_plays() {
        let dir = folder("beside");
        let video = dir.join("copied.mp4");
        std::fs::write(&video, "some").expect("the start of it");
        let check = |path: &Path, _: &AtomicBool| {
            let whole = std::fs::read(path).is_ok_and(|bytes| bytes.ends_with(b"end"));
            if whole { plays() } else { cant(Why::Unreadable) }
        };
        let run = Run::new(tools(check, 9.0), None);
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.plays.store(true, Ordering::SeqCst);
        run.asks.send(Ask::Library(vec![video.clone()])).expect("asked");
        run.asks.send(Ask::Placed(video.clone())).expect("asked");
        assert!(last_marks(&run.all(SETTLE + QUIET)).not_whole);
        std::fs::write(&video, "some more").expect("more of it");
        assert_eq!(run.found.recv_timeout(AGAIN), Ok(Found::Anew(video.clone())));
        std::fs::write(&video, "some more, and the end").expect("all of it");
        let found = run.all(SETTLE + QUIET);
        assert!(matches!(found.first(), Some(Found::Video { marks, .. }) if marks.cant.is_none()), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One found damaged while it was new goes away (its copying was cancelled): what waits for it has its
    /// answer at the third look, and not before, as a file being replaced is away for a moment.
    #[test]
    fn a_video_that_goes_away_before_it_came_whole_is_given_up_at_the_third_look() {
        let dir = folder("cancelled");
        let video = dir.join("copied.mp4");
        std::fs::write(&video, "some").expect("the start of it");
        let run = Run::new(tools(|_, _| cant(Why::Unreadable), 9.0), None);
        run.new_file(&video);
        assert!(last_marks(&run.all(SETTLE + QUIET)).not_whole);
        let gone = Instant::now();
        std::fs::remove_file(&video).expect("the file");
        assert_eq!(run.found.recv_timeout(AGAIN * 8), Ok(Found::Unknown(video)));
        assert!(gone.elapsed() > AGAIN * 3, "after {:?}", gone.elapsed());
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A picture cut short is marked and told of once its file is quiet; whole again, it is read again.
    #[test]
    fn a_picture_cut_short_is_marked_until_it_is_whole() {
        let dir = folder("cut-picture");
        let picture = dir.join("photo.png");
        image::RgbImage::from_fn(200, 100, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8]))
            .save(&picture)
            .unwrap();
        let whole = std::fs::read(&picture).unwrap();
        std::fs::write(&picture, &whole[..whole.len() / 2]).unwrap();
        let checked = |_: &Path, _: &AtomicBool| -> Check { panic!("a picture isn't checked as a video") };
        let run = Run::new(tools(checked, 9.0), None);
        run.new_file(&picture);
        // The rest is on its way, for all anyone can tell: nothing is said of it yet.
        assert!(run.all(QUIET).is_empty());
        let found = run.all(SETTLE + QUIET);
        assert!(last_marks(&found).cut, "{found:?}");
        assert_eq!(last_marks(&found).cant, None, "it is shown all the same");
        assert_eq!(told(&found), [What::Cut]);
        // Changed, and not to be read for now: that says nothing of it, and it stays marked.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let allowed = |mode| std::fs::set_permissions(&picture, std::fs::Permissions::from_mode(mode)).unwrap();
            std::fs::write(&picture, &whole[..whole.len() / 3]).unwrap();
            allowed(0o000);
            assert!(std::fs::File::open(&picture).is_err(), "this test can't run as root");
            run.asks.send(Ask::Now(picture.clone())).expect("asked");
            let found = run.all(SETTLE + QUIET);
            assert!(found.is_empty(), "{found:?}");
            allowed(0o644);
        }
        std::fs::write(&picture, &whole).unwrap();
        run.asks.send(Ask::Now(picture.clone())).expect("asked");
        let found = run.all(SETTLE + QUIET);
        let quiet = Found::Quiet(picture.clone(), Stamp::of(&picture).unwrap());
        assert_eq!(found, [quiet, Found::Video { path: picture, marks: Marks::default() }]);
        // Any other kind says when it is quiet, and nothing else.
        let photo = old_file(&dir, "photo.jpg");
        run.new_file(&photo);
        let quiet = Found::Quiet(photo.clone(), Stamp::of(&photo).unwrap());
        assert_eq!(run.all(SETTLE + QUIET), [quiet]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_was_found_holds_for_this_computer_and_this_app_only() {
        let kept = |cant| Kept {
            path: PathBuf::from("/a.mp4"),
            stamp: Stamp { len: 1, changed: 2 },
            cant,
            silent: false,
            cut: false,
            speed: Some(4.0),
            measured: true,
            behind: None,
            told: vec![What::Silent],
            anew: false,
            holds: false,
            ffmpeg: String::new(),
            used: false,
            not_whole: false,
        };
        let saved = |cant| Saved { computer: "this".into(), with: "1".into(), videos: vec![kept(cant)] };
        assert!(saved(None).for_this("another", "1").is_empty(), "a library moved to another computer");
        assert!(saved(None).for_this("this", "1")[0].holds);
        let newer = saved(None).for_this("this", "2");
        assert!(!newer[0].holds, "looked at again with another app or FFmpeg");
        assert_eq!(newer[0].told, [What::Silent], "and not told of again");
        let tried_again = saved(Some(Cant::Unreadable)).for_this("this", "1");
        assert!(!tried_again[0].holds, "one that couldn't play is tried again");
        assert_eq!(tried_again[0].cant, None, "and isn't said not to play before that");
        let mut silent = saved(None);
        silent.videos[0].silent = true;
        let silent = silent.for_this("this", "1");
        assert!(!silent[0].holds && !silent[0].silent, "nor is one without its sound");
        // Quit before it was looked at again.
        let after = Saved { computer: "this".into(), with: "1".into(), videos: silent }.for_this("this", "1");
        assert!(!after[0].holds, "it is still to be looked at");
    }

    /// A look that failed for the computer's sake is tried once more, and nothing is said of the video
    /// either way; at the next start it is looked at anew.
    #[test]
    fn a_look_that_came_to_nothing_marks_nothing_and_is_tried_once_more() {
        let dir = folder("unsure");
        let video = old_file(&dir, "video.mp4");
        for (then, looks) in [(plays(), 2), (cant(Why::Unfinished), 2)] {
            let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let counted = Arc::clone(&made);
            let check = move |_: &Path, _: &AtomicBool| {
                if counted.fetch_add(1, Ordering::SeqCst) == 0 { cant(Why::Unfinished) } else { then.clone() }
            };
            let run = Run::new(tools(check, 9.0), None);
            run.new_file(&video);
            let found = run.all(AGAIN + QUIET);
            assert_eq!(made.load(Ordering::SeqCst), looks, "{found:?}");
            assert_eq!(last_marks(&found), Marks::default());
            assert!(!found.is_empty() && told(&found).is_empty(), "answered, with nothing told: {found:?}");
            run.end();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video the app may not open is said to be that, on its tile and once in the notices; asked for
    /// again, it is looked at again, though nothing about the file has changed.
    #[test]
    fn a_video_the_app_may_not_open_says_so_and_is_looked_at_again_when_asked_for() {
        let dir = folder("not-allowed");
        let video = old_file(&dir, "video.mp4");
        let allowed = Arc::new(AtomicBool::new(false));
        let by = Arc::clone(&allowed);
        let check = move |_: &Path, _: &AtomicBool| {
            if by.load(Ordering::SeqCst) { plays() } else { cant(Why::NotAllowed) }
        };
        let run = Run::new(tools(check, 9.0), None);
        run.new_file(&video);
        let found = run.all(SETTLE + QUIET);
        let why = Cant::NotAllowed { other_app: false };
        assert_eq!(told(&found), [What::Cant(why.clone())]);
        with_language(Language::English, || {
            assert_eq!(last_marks(&found).word(), "Not allowed");
            assert_eq!(why.said("video.mp4"), "video.mp4 couldn't be opened: permission denied");
        });
        run.asks.send(Ask::Now(video.clone())).expect("asked");
        assert!(told(&run.all(SETTLE + QUIET)).is_empty(), "not told of again");
        allowed.store(true, Ordering::SeqCst);
        run.asks.send(Ask::Now(video)).expect("asked");
        assert_eq!(last_marks(&run.all(QUIET)), Marks::default());
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file that is there and can't be opened for another reason: nothing is told, and its tile doesn't
    /// wait for an answer for ever.
    #[test]
    fn a_file_that_is_there_and_cant_be_opened_has_an_answer_at_the_second_look() {
        let dir = folder("busy");
        let video = old_file(&dir, "video.mp4");
        let run = Run::new(tools(|_, _| cant(Why::Away), 9.0), None);
        run.new_file(&video);
        assert!(run.all(QUIET).is_empty());
        let found = run.all(AGAIN + QUIET);
        assert_eq!(found, [Found::Unknown(video)]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video marked as one that can't play, and then played, isn't marked any more, nor is it after
    /// another look at the same file.
    #[test]
    fn playing_a_video_takes_away_that_it_cant_play() {
        let dir = folder("played");
        let video = old_file(&dir, "video.mp4");
        let run = Run::new(tools(|_, _| cant(no_decoder()), 9.0), None);
        run.new_file(&video);
        assert!(last_marks(&run.all(QUIET)).cant.is_some());
        run.asks.send(Ask::Played(video.clone(), false)).expect("asked");
        let found = run.all(QUIET);
        assert!(!found.is_empty() && last_marks(&found) == Marks::default(), "{found:?}");
        run.new_file(&video);
        let found = run.all(QUIET);
        assert!(last_marks(&found) == Marks::default() && told(&found).is_empty(), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// While a video plays, no other is looked at but the one someone asks to show; a look under way
    /// is given up, and all are made once it is over.
    #[test]
    fn added_videos_wait_while_one_plays_but_for_the_one_asked_for() {
        let dir = folder("waits");
        let videos: Vec<PathBuf> = ["a.mp4", "b.mp4", "c.mp4"].map(|name| old_file(&dir, name)).to_vec();
        let looked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (seen, first) = (Arc::clone(&looked), Arc::new(AtomicBool::new(true)));
        // The first look goes on until it is given up.
        let check = move |path: &Path, stop: &AtomicBool| {
            seen.lock().expect("the list").push(name_of(path));
            while first.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            if first.swap(false, Ordering::SeqCst) { cant(Why::Unfinished) } else { cant(no_decoder()) }
        };
        let run = Run::new(tools(check, 9.0), None);
        let looks = || looked.lock().expect("the list").clone();
        run.new_file(&videos[0]);
        while looks().is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        run.flags.plays.store(true, Ordering::SeqCst);
        run.new_file(&videos[1]);
        run.new_file(&videos[2]);
        assert!(run.all(QUIET).is_empty());
        assert_eq!(looks(), ["a.mp4"], "given up, and nothing else begun");
        run.asks.send(Ask::Now(videos[2].clone())).expect("asked");
        assert_eq!(told(&run.all(QUIET)).len(), 1, "told at once, though others wait");
        assert_eq!(looks(), ["a.mp4", "c.mp4"]);
        run.flags.plays.store(false, Ordering::SeqCst);
        run.asks.send(Ask::Free).expect("asked");
        assert_eq!(told(&run.all(QUIET)).len(), 2);
        assert_eq!(looks(), ["a.mp4", "c.mp4", "a.mp4", "b.mp4"]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video shown as soon as it is added is looked at only after it, as it plays itself. That it fell
    /// behind is on its tile at once, and stays there with what the look finds; at the next start too,
    /// though the app was quit before the look.
    #[test]
    fn a_video_that_fell_behind_before_it_was_looked_at_is_marked() {
        let dir = folder("behind-first");
        let video = old_file(&dir, "video.mp4");
        let kept = dir.join("kept.json");
        let silent = |_: &Path, _: &AtomicBool| Check { sound: Sound::CantDecode, ..plays() };
        let run = Run::new(tools(silent, 9.0), Some(kept.clone()));
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.plays.store(true, Ordering::SeqCst);
        run.new_file(&video);
        run.asks.send(Ask::Played(video.clone(), true)).expect("asked");
        let marks = last_marks(&run.all(QUIET));
        assert!(marks.slow && !marks.silent, "before the look: {marks:?}");
        run.end();
        // It falls behind again at the next start, before it is looked at: the same answer is said again.
        let run = Run::new(tools(silent, 9.0), Some(kept.clone()));
        run.asks.send(Ask::Played(video.clone(), true)).expect("asked");
        assert!(last_marks(&run.all(QUIET)).slow, "the same answer as in the run before");
        run.end();
        let run = Run::new(tools(silent, 9.0), Some(kept));
        run.asks.send(Ask::Library(vec![video])).expect("asked");
        let marks = last_marks(&run.all(QUIET));
        assert!(marks.slow && marks.silent, "and with what the look finds: {marks:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A new video whose tile has no picture is looked at though another plays, as nothing else gives it
    /// one; the others wait.
    #[test]
    fn an_added_video_with_no_picture_is_looked_at_while_another_plays() {
        let dir = folder("no-picture");
        let videos: Vec<PathBuf> = ["a.mp4", "b.mp4"].map(|name| old_file(&dir, name)).to_vec();
        let looked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = Arc::clone(&looked);
        let check = move |path: &Path, stop: &AtomicBool| {
            seen.lock().expect("the list").push(name_of(path));
            if stop.load(Ordering::SeqCst) { cant(Why::Unfinished) } else { plays() }
        };
        let run = Run::new(tools(check, 9.0), None);
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.plays.store(true, Ordering::SeqCst);
        run.asks.send(Ask::New(videos.clone())).expect("asked");
        assert!(run.all(QUIET).is_empty());
        run.asks.send(Ask::NoPicture(videos[1].clone())).expect("asked");
        let found = run.all(QUIET);
        assert_eq!(found, [Found::Video { path: videos[1].clone(), marks: Marks::default() }]);
        assert_eq!(*looked.lock().expect("the list"), ["b.mp4"]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One of the library's own is looked at once the screens are free. Put on a slide it is asked for, and is
    /// looked at though a video plays, as one just added is. When its file has gone, that is an answer.
    #[test]
    fn a_video_put_on_a_slide_is_looked_at_though_another_plays() {
        let dir = folder("placed");
        let (video, gone) = (old_file(&dir, "a.mp4"), dir.join("gone.mp4"));
        let looks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::clone(&looks);
        let check = move |_: &Path, _: &AtomicBool| {
            seen.fetch_add(1, Ordering::SeqCst);
            plays()
        };
        let run = Run::new(tools(check, 9.0), None);
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.plays.store(true, Ordering::SeqCst);
        run.asks.send(Ask::Library(vec![video.clone(), gone.clone()])).expect("asked");
        run.asks.send(Ask::NoPicture(video.clone())).expect("asked");
        assert!(run.all(QUIET).is_empty());
        assert_eq!(looks.load(Ordering::SeqCst), 0, "nobody asked for it");
        run.asks.send(Ask::Placed(video.clone())).expect("asked");
        assert_eq!(run.all(QUIET), [Found::Video { path: video, marks: Marks::default() }], "beside the other");
        assert_eq!(looks.load(Ordering::SeqCst), 1);
        run.asks.send(Ask::Placed(gone.clone())).expect("asked");
        assert_eq!(run.all(AGAIN + QUIET), [Found::Unknown(gone)]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video just added that goes away while it is being copied, with no picture on its tile: that is an
    /// answer, however often it was looked at before. One that has its answer keeps it.
    #[test]
    fn a_video_that_goes_away_before_its_check_says_so_and_a_checked_one_keeps_its_mark() {
        let dir = folder("went");
        let (copied, bad) = (dir.join("copied.mp4"), old_file(&dir, "bad.mp4"));
        let looks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::clone(&looks);
        // The one being copied is longer at each look, until it goes at the third.
        let check = move |path: &Path, _: &AtomicBool| {
            if name_of(path) == "copied.mp4" {
                let look = seen.fetch_add(1, Ordering::SeqCst);
                let done =
                    if look < 2 { std::fs::write(path, vec![7u8; 100 + look]) } else { std::fs::remove_file(path) };
                done.expect("the file");
            }
            cant(Why::Unreadable)
        };
        std::fs::write(&copied, "the start of it").expect("a file");
        let run = Run::new(tools(check, 9.0), None);
        for path in [&copied, &bad] {
            run.asks.send(Ask::NoPicture(path.clone())).expect("asked");
            run.new_file(path);
        }
        while looks.load(Ordering::SeqCst) < 3 {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut found = run.all(AGAIN + QUIET);
        assert!(found.contains(&Found::Unknown(copied)), "{found:?}");
        std::fs::remove_file(&bad).expect("the file");
        found.extend(run.all(AGAIN + QUIET));
        assert!(!found.contains(&Found::Unknown(bad)), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A copy that takes longer than all the looks at a damaged file is still looked at when it is over.
    #[test]
    fn a_file_is_looked_at_for_as_long_as_it_is_being_copied() {
        let mut tries = 0;
        let mut waited = Duration::ZERO;
        while waited < Duration::from_secs(1800) {
            let (wait, after) = next_look(tries, true).expect("it goes on");
            assert!(wait <= AGAIN);
            (waited, tries) = (waited + wait, after);
        }
        assert!(next_look(tries, false).is_some(), "and is watched after, should the copy only have stood still");
        assert_eq!(next_look(TRIES, false), None, "a file that stays damaged is let be");
    }

    #[test]
    fn another_ffmpeg_has_a_video_that_couldnt_play_looked_at_again() {
        let dir = folder("ffmpeg");
        let video = old_file(&dir, "video.mp4");
        let newer = Arc::new(AtomicBool::new(false));
        let (with, by) = (Arc::clone(&newer), Arc::clone(&newer));
        let mut tools = tools(move |_, _| if with.load(Ordering::SeqCst) { plays() } else { cant(no_decoder()) }, 9.0);
        tools.ffmpeg = Arc::new(move || if by.load(Ordering::SeqCst) { "two" } else { "one" }.to_owned());
        let run = Run::new(tools, None);
        run.new_file(&video);
        assert_eq!(told(&run.all(QUIET)).len(), 1);
        newer.store(true, Ordering::SeqCst);
        run.new_file(&video);
        let found = run.all(QUIET);
        assert!(matches!(found.first(), Some(Found::Video { marks, .. }) if marks.cant.is_none()), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }
}
