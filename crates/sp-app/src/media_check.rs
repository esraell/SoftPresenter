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
//! say) is never told: it is looked at again.
//!
//! Nor is a file still being copied called damaged, though it looks so. It is one while another
//! program has it to itself, while it goes on changing, and until it has been still for a while
//! ([`FRESH`]). (One whose copy stands still for longer is called damaged, until it goes on.) Its tile says that it is being copied ([`Found::Copying`]), and it is looked at every
//! few seconds, by its size and time alone: whether it plays is looked at once it stands still, and
//! what comes of that ends it.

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
/// A file changed this lately may still be being copied: a copy stands still for seconds at a time.
const FRESH: Duration = Duration::from_secs(10);
/// How long apart the looks at a file that is being copied are: the same at two of them, it is worth
/// looking whether it plays. Those at a long copy are further apart, by [`SETTLE_PART`] of how long it
/// has been going on, to [`SETTLE_AT_MOST`], so a file that is never finished costs next to nothing.
const SETTLE: Duration = Duration::from_secs(2);
const SETTLE_PART: u32 = 60;
const SETTLE_AT_MOST: Duration = Duration::from_secs(5);
/// How long a picture's file has been still when it is said to be cut short.
const PICTURE_STILL: Duration = Duration::from_secs(3);
/// When a file that couldn't be looked at is looked for again, the first time (twice as long each
/// time after), and how many times.
const AGAIN: Duration = Duration::from_secs(10);
const AGAIN_AT_MOST: Duration = Duration::from_secs(300);
const TRIES: u32 = 12;

/// At which look after a file was found damaged, unchanged since, it is no longer taken for one whose
/// copying only stands still: the third, some 70 s after. Looks are counted and not time, so none is
/// given up that wasn't looked at.
const WHOLE_BY: u32 = 3;
/// How long after the start the library's own videos wait to be checked.
const AFTER_START: Duration = Duration::from_secs(5);
/// How often the window sees whether the library changed, at most; it is compared with what was
/// asked about only then ([`Sources`]).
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
            Why::Away | Why::Held | Why::Unfinished => return None,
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

/// What is said of such a video when it is asked to go on screen.
pub fn still_checked(name: &str) -> String {
    tf(
        "notices.video.checking",
        "{name} is still being checked, so it can't be shown yet.",
        &[("name", &crate::i18n::quoted(name))],
    )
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

    /// Whether this is the same file, or a copy of it that kept its time. A disk may keep times less exactly
    /// than the other (Windows to 100 ns, exFAT to a hundredth of a second, some to a second, FAT to two): then
    /// one of the two is on such a step, and the other less than a step away.
    pub(crate) fn same_file(self, other: Stamp) -> bool {
        const STEPS: [u64; 4] = [100, 10_000_000, 1_000_000_000, 2_000_000_000];
        let apart = self.changed.abs_diff(other.changed);
        let on = |step: u64| self.changed.is_multiple_of(step) || other.changed.is_multiple_of(step);
        self.len == other.len && (apart == 0 || STEPS.into_iter().any(|step| apart < step && on(step)))
    }
}

/// Whether the file was changed, or put where it is, a moment ago. A copy may carry the time of
/// change of what it is a copy of, so the time it was made (and, on Unix, when anything about it
/// changed) counts too.
fn fresh(path: &Path) -> bool {
    changed(path, |at| at.elapsed().map_or(true, |ago| ago < FRESH))
}

/// Whether any of a file's times is `lately`; so for one that can't be asked.
fn changed(path: &Path, lately: impl Fn(SystemTime) -> bool) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return true };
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

/// Whether a time is within [`FRESH`] of now, either way.
fn lately(at: SystemTime) -> bool {
    at.elapsed().unwrap_or_else(|ahead| ahead.duration()) < FRESH
}

/// Whether a file may still be being copied, for all that one look at it tells: for the log's words. What
/// is so of a video is found by the looks at it ([`Worker::look`]). One dated far ahead of now, by a camera
/// whose clock was wrong, would be new for ever by [`fresh`], which only the looks after it can put right.
pub fn may_be_copied(path: &Path) -> bool {
    changed(path, lately) || sp_video::check::held(path)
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
    /// Whether another program has a file to itself ([`sp_video::check::held`]).
    held: Arc<dyn Fn(&Path) -> bool + Send + Sync>,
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
            held: Arc::new(sp_video::check::held),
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
    /// A video's file is still being copied. It is over with whatever is found of the video next.
    Copying(PathBuf),
    /// That is over, and nothing was found of the video: its file has gone, say.
    NotCopying(PathBuf),
    /// What is so of a video, or a picture, now, and of which file it was found.
    Video { path: PathBuf, stamp: Stamp, marks: Marks },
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
    /// It was in the library as the app started, and is told of with the library's others. It stays so when
    /// its file may still be being copied, and it is looked at like one just added from then on.
    at_start: bool,
    /// Someone waits for the answer ([`Ask::Now`]): at this look or the next, or for as long as the file
    /// may still be being copied.
    asked: bool,
    /// The window has an answer for the file, if only that nothing can be said of it: that is said once.
    answered: bool,
    /// A look at it came to nothing for the computer's sake, not the file's. It gets one more.
    unsure: bool,
    tries: u32,
    /// Set while the file is being copied, or may be.
    copied: Option<Copied>,
}

/// A file that is being copied, or may be.
#[derive(Clone, Copy, Debug)]
struct Copied {
    /// How the file was at the last look, and since when it has been so.
    stamp: Stamp,
    since: Instant,
    /// When it was first seen to be copied.
    began: Instant,
    /// It was looked at as it is now, and seemed damaged: that is believed once it has been still for
    /// so long.
    damaged: Option<Duration>,
    /// Whether the window has been told, which it is each time the file has changed.
    said: bool,
}

impl Copied {
    /// Whether the file has been as it is for so long.
    fn still_for(&self, time: Duration) -> bool {
        self.since.elapsed() >= time
    }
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
    /// The pictures whose files don't say that they are whole, as they were when they were looked at.
    maybe_part: HashMap<PathBuf, Stamp>,
    /// What was found and isn't yet told, of the new and of the library's own.
    untold: [Vec<(PathBuf, What)>; 2],
    /// The library's own videos rest for as long as each took.
    rest: Option<Instant>,
}

/// When a file nothing could be said of is looked at again after `tries` looks; `None` when it is let be.
fn next_look(tries: u32) -> Option<Duration> {
    (tries < TRIES).then(|| (AGAIN * 2u32.saturating_pow(tries)).min(AGAIN_AT_MOST))
}

/// When a file that has been being copied for so long is looked at again. It always is: a copy can take
/// hours, and is over only when the file stays as it is.
fn next_look_at_a_copy(copied_for: Duration) -> Duration {
    (copied_for / SETTLE_PART).clamp(SETTLE, SETTLE_AT_MOST)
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
        let job = |library| {
            move |path| Job {
                path,
                library,
                at_start: library,
                asked: false,
                answered: false,
                unsure: false,
                tries: 0,
                copied: None,
            }
        };
        match ask {
            Ask::New(paths) => {
                for path in paths {
                    // One that waited for later, or with the library's own, is looked at now.
                    // Whoever asked for it still waits.
                    let (copied, asked) = self.no_later(&path);
                    self.library.retain(|job| job.path != path);
                    if !self.new.iter().any(|job| job.path == path) {
                        self.new.push_back(Job { copied, asked, ..job(false)(path) });
                    }
                }
            }
            Ask::Library(paths) => self.library.extend(paths.into_iter().map(job(true))),
            Ask::Free => {}
            Ask::Now(path) => {
                let (copied, _) = self.no_later(&path);
                let waiting = self.new.iter().find(|job| job.path == path).and_then(|job| job.copied);
                self.library.retain(|job| job.path != path);
                self.new.retain(|job| job.path != path);
                self.new.push_front(Job { asked: true, copied: copied.or(waiting), ..job(false)(path) });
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

    /// Takes a file out of those that wait for later. That it was being copied is kept, to be said anew
    /// (its tile may have been read, and refused, since), and so is whether someone waits for the answer.
    fn no_later(&mut self, path: &Path) -> (Option<Copied>, bool) {
        let Some(at) = self.later.iter().position(|(_, job)| job.path == path) else { return (None, false) };
        let job = self.later.swap_remove(at).1;
        (job.copied.map(|copied| Copied { said: false, ..copied }), job.asked)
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
    /// looked at (but for those a playing video holds up) or for its last look. It counts as told
    /// only then, so one the app was quit before is told at the next start.
    fn tell(&mut self, library: bool) {
        let waiting = if library { !self.library.is_empty() } else { self.next_new().is_some() };
        // Several damaged files added together are each looked at again once they have been still for a
        // while, and settled one after the other. One that is changing is being copied, which can take
        // minutes: that isn't waited for.
        let seems_damaged = |job: &Job| job.copied.is_some_and(|copied| copied.damaged.is_some());
        let settling = self.later.iter().any(|(_, job)| job.at_start == library && seems_damaged(job));
        let of = &mut self.untold[usize::from(library)];
        if waiting || settling || of.is_empty() {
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
    fn look(&mut self, mut job: Job) {
        let Some(stamp) = Stamp::of(&job.path) else {
            // It has gone: whoever waits for its check (a slide, a tile with no picture) doesn't past the
            // second look. What was said of it before stays.
            let waited = self.no_picture.contains(&job.path);
            let answered = job.answered || self.kept.get(&job.path).is_some_and(|kept| kept.used);
            if self.never_came_whole(&job) || waited && !answered && job.tries >= 1 {
                self.say(Found::Unknown(job.path.clone()));
                job.answered = true;
            }
            return self.look_again(job);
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
            if kept.cant.is_none() {
                self.no_picture.remove(&job.path);
            }
            self.found_of(&kept, job.at_start);
            self.watch(&kept, job);
            return;
        }
        if !crate::media::is_video(&job.path) {
            return self.look_at_picture(job, stamp);
        }
        // While it is being copied only its size and time are looked at, and whether it is let go.
        if let Some(copied) = job.copied {
            let damaged = copied.damaged.filter(|_| copied.stamp == stamp);
            let still = copied.stamp == stamp && copied.still_for(damaged.unwrap_or(SETTLE));
            let held = (self.tools.held)(&job.path);
            if !still || held {
                // One that only waits for its second look isn't said to be copied.
                return self.still_copied(job, stamp, damaged, held || damaged != Some(SETTLE));
            }
        }
        let stop = match (job.library, self.whatever_plays(&job)) {
            (true, _) => &self.flags.stop,
            (false, true) => &self.flags.quit,
            (false, false) => &self.flags.plays,
        };
        let began = Instant::now();
        // Asked before the check: a new FFmpeg may come in meanwhile, and what the older one couldn't
        // play is then looked at again.
        let ffmpeg = (self.tools.ffmpeg)();
        let check = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.tools.check)(&job.path, stop)))
            .unwrap_or(Check { picture: Err(Why::Unfinished), sound: Sound::None });
        if self.quitting() {
            return;
        }
        let same = Stamp::of(&job.path) == Some(stamp);
        let known = self.kept.get(&job.path).filter(|kept| kept.used);
        let went_on = known.is_some_and(|kept| kept.stamp != stamp);
        let blamed = known.is_some_and(|kept| kept.stamp == stamp && kept.cant.is_some());
        let cant = match &check.picture {
            Err(Why::Unfinished) if stop.load(Ordering::SeqCst) => {
                let line = if job.library { &mut self.library } else { &mut self.new };
                line.push_front(job);
                return;
            }
            // Another FFmpeg came in meanwhile, and the app has told of it already: this refusal is the older
            // one's, and the new one is asked at once.
            Err(_) if (self.tools.ffmpeg)() != ffmpeg => {
                let line = if job.library { &mut self.library } else { &mut self.new };
                line.push_front(job);
                return;
            }
            // Nothing the file is to blame for: it is tried once more later, and then let be until the
            // next start, with nothing wrong said of it.
            // Written to meanwhile, which may be why.
            Err(Why::Unfinished) if !same => return self.still_copied(job, stamp, None, true),
            Err(Why::Unfinished) if job.unsure => {
                crate::applog::event("video check", &format!("nothing can be said of {}", job.path.display()));
                self.say(Found::Unknown(job.path));
                return;
            }
            Err(Why::Unfinished) => return self.look_again(Job { unsure: true, ..job }),
            // The app is fetching FFmpeg: it may play in a moment.
            Err(Why::NoFfmpeg) if (self.tools.fetching)() => return self.look_again(job),
            // As Windows says of one that is being copied into its place.
            Err(Why::Held) => return self.still_copied(job, stamp, None, true),
            Err(why) if !why.is_sure() => {
                // There, and not to be opened for now: the window doesn't wait for an answer past the
                // second look, or past the third for one that may yet come whole. A look during which the
                // file changed says nothing: the next one does. An answer it has already stays.
                let may_come_whole = self.kept.get(&job.path).is_some_and(|kept| kept.not_whole);
                if same && (self.never_came_whole(&job) || !may_come_whole && !job.answered && job.tries >= 1) {
                    self.say(Found::Unknown(job.path.clone()));
                    job.answered = true;
                }
                return self.look_again(job);
            }
            // A file still being copied looks damaged. It counts only once the file has been still for
            // a while.
            Err(why) if why.may_be_half_copied() => {
                let still = match job.copied {
                    Some(copied) => copied.damaged.unwrap_or(FRESH),
                    // Blamed as it is now already: that holds, and the looks at it go on getting rarer.
                    None if blamed => Duration::ZERO,
                    None if !same || went_on || fresh(&job.path) => FRESH,
                    None if job.library => Duration::ZERO,
                    // Old by its own times, which a share's clock may have wrong: seen twice.
                    None => SETTLE,
                };
                if !same || !still.is_zero() && job.copied.is_none_or(|copied| !copied.still_for(still)) {
                    return self.still_copied(job, stamp, same.then_some(still), still == FRESH);
                }
                Cant::of(why, &job.path)
            }
            Err(why) => Cant::of(why, &job.path),
            Ok(_) => None,
        };
        // One that was being copied may only stand still for longer. (Not one that was only looked at twice.)
        let copied = job.copied.is_some_and(|copied| copied.damaged != Some(SETTLE));
        let not_whole = copied && matches!(cant, Some(Cant::Unreadable | Cant::OnlySound));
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
            ffmpeg,
            used: true,
            not_whole,
        };
        self.found_of(&kept, job.at_start);
        if same {
            self.watch(&kept, job);
        } else {
            // It plays, and is still being written: looked at again when it is whole.
            self.still_copied(job, stamp, None, false);
        }
    }

    /// Waits until a picture's file has stopped changing, says how it is then, and looks whether it is
    /// cut short, which one still being copied is as well. One that can't be read for now (its drive or
    /// share went, or another program has it to itself) is looked at again, and what was said of it stays.
    ///
    /// Of one that doesn't say it is whole, nothing is marked, as it may be: but its copying may only
    /// stand still, so its size and time are looked at again, ever less often ([`next_look`]).
    fn look_at_picture(&mut self, job: Job, stamp: Stamp) {
        if self.maybe_part.get(&job.path) == Some(&stamp) {
            // (It was read anew: whoever read it hears how the file is.)
            if job.tries == 0 {
                self.say(Found::Quiet(job.path.clone(), stamp));
            }
            return self.look_again(job);
        }
        let still = job.copied.is_some_and(|copied| copied.stamp == stamp && copied.still_for(PICTURE_STILL));
        if !still && fresh(&job.path) {
            return self.still_copied(job, stamp, None, false);
        }
        let cut = match crate::media::says_if_cut(&job.path) {
            true => crate::picture_reading::cut_short(&job.path),
            false => Ok(false),
        };
        let looked = match cut {
            Ok(true) => Ok((true, true)),
            Ok(false) => crate::picture_reading::surely_whole(&job.path).map(|whole| (false, whole)),
            Err(error) => Err(error),
        };
        let Ok((cut, says)) = looked else { return self.look_again(job) };
        self.say(Found::Quiet(job.path.clone(), stamp));
        if says {
            self.maybe_part.remove(&job.path);
        } else {
            self.maybe_part.insert(job.path.clone(), stamp);
            // (Not one of the library's own any more, which wait for a playing video: it costs nothing.)
            let (path, copied) = (job.path.clone(), None);
            self.look_again(Job {
                path,
                library: false,
                at_start: job.at_start,
                asked: false,
                answered: true,
                unsure: false,
                tries: 0,
                copied,
            });
        }
        let before = self.kept.remove(&job.path);
        if !cut {
            self.changed |= before.is_some();
            for untold in &mut self.untold {
                untold.retain(|(path, _)| *path != job.path);
            }
            if before.is_some() {
                self.say(Found::Video { path: job.path, stamp, marks: Marks::default() });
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
        self.found_of(&kept, job.at_start);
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
        self.say(Found::Video { path: kept.path.clone(), stamp: kept.stamp, marks });
        if kept.cant.is_none() && !kept.measured {
            let line = if library { &mut self.measure_library } else { &mut self.measure_new };
            if !line.contains(&kept.path) {
                line.push_back(kept.path.clone());
            }
        }
        self.kept.insert(kept.path.clone(), kept.clone());
    }

    /// Looks again later at a file nothing could be said of. If it was being copied, that is over.
    fn look_again(&mut self, job: Job) {
        if job.copied.is_some() && crate::media::is_video(&job.path) {
            self.say(Found::NotCopying(job.path.clone()));
        }
        let Some(wait) = next_look(job.tries) else { return };
        let asked = job.asked && job.tries == 0;
        self.later.push((Instant::now() + wait, Job { tries: job.tries + 1, asked, copied: None, ..job }));
    }

    /// Looks again soon at a file that is being copied, or may be; `stamp` is how it is now, `damaged`
    /// is [`Copied::damaged`]. The window is told, if it is to be, once for each
    /// change of the file. It is new to the app then, not one of the library's own that can wait.
    fn still_copied(&mut self, job: Job, stamp: Stamp, damaged: Option<Duration>, tell: bool) {
        let now = Instant::now();
        let before = job.copied;
        let same = before.filter(|copied| copied.stamp == stamp);
        let mut copied = Copied {
            stamp,
            since: same.map_or(now, |copied| copied.since),
            began: before.map_or(now, |copied| copied.began),
            damaged,
            said: same.is_some_and(|copied| copied.said),
        };
        if tell && !copied.said {
            if before.is_none_or(|copied| copied.damaged == Some(SETTLE)) {
                crate::applog::event("video check", &format!("{} is still being copied", job.path.display()));
            }
            for untold in &mut self.untold {
                untold.retain(|(path, _)| *path != job.path);
            }
            copied.said = true;
            self.say(Found::Copying(job.path.clone()));
        }
        let still = if crate::media::is_video(&job.path) { SETTLE } else { PICTURE_STILL };
        let wait = next_look_at_a_copy(now - copied.began).max(still);
        let copied = Some(copied);
        self.later.push((now + wait, Job { library: false, answered: false, tries: 0, unsure: false, copied, ..job }));
    }

    /// Goes on looking whether a file that seemed damaged has changed (a copy over a network can
    /// stand still for longer than it was waited for), or the app is let open one it wasn't.
    fn watch(&mut self, kept: &Kept, job: Job) {
        if kept.cut || matches!(kept.cant, Some(Cant::Unreadable | Cant::OnlySound | Cant::NotAllowed { .. })) {
            self.look_again(Job { asked: false, answered: true, copied: None, ..job });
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

/// What the library's videos, and what is known of their files, are read from. While all of it is
/// as it was, so are they, and nothing of the library is gone through.
///
/// A file that vanishes, or comes back, without a change of the app's is not seen here but by the
/// bin, which reads it when it is used and looks for the missing ones every few seconds
/// (`App::tick_missing_media`): it writes what it finds into the files' facts, and so moves `files`.
#[derive(PartialEq)]
struct Sources {
    /// The bin's items ([`sp_engine::Show::media_version`]), and the songs.
    items: u64,
    songs: u64,
    /// The bin's small copies, and whether those of the start have all been read.
    pictures: u64,
    bin_read: bool,
    /// What is known of the files ([`crate::file_facts::FileFacts::changes`]).
    files: u64,
    /// The videos in the boxes of themes, props and stage layouts: few, and they have no number that
    /// says they changed.
    boxes: Vec<PathBuf>,
}

impl Sources {
    fn of(
        show: &sp_engine::Show,
        pictures: &crate::bin_pictures::BinPictures,
        bin_read: bool,
        files: &crate::file_facts::FileFacts,
        boxes: Vec<PathBuf>,
    ) -> Sources {
        let (items, songs) = (show.media_version(), show.version());
        Sources { items, songs, pictures: pictures.small_changes(), bin_read, files: files.changes(), boxes }
    }
}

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
    /// What the library was read from at the last look.
    sources: Option<Sources>,
    /// The songs' version ([`sp_engine::Show::version`]) when the videos in boxes on their slides
    /// were last looked for, and what was found in each. A song is looked through again only when
    /// it is another than the one kept here, which holds nothing of it.
    songs: (u64, HashMap<Uuid, SongVideos>),
    /// The notices that say that files can't be played, or are cut short, to take back what is no longer so.
    said: Vec<Said>,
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
                maybe_part: HashMap::new(),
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

    /// The videos asked about that are said not to play on this computer.
    fn refused(&self, files: &crate::file_facts::FileFacts) -> Vec<PathBuf> {
        let mut refused: Vec<PathBuf> = self.asked.iter().filter(|path| files.cant(path).is_some()).cloned().collect();
        refused.sort();
        refused
    }

    /// Someone tried to show a video whose answer isn't there yet, or can be another by now
    /// ([`crate::file_facts::FileFacts::to_look_at`]): it is looked at now, whatever plays.
    pub fn now(&self, path: &Path) {
        self.ask(Ask::Now(path.to_owned()));
    }

    /// A video put on a slide waits for its check, or one that is up needs it: it is looked at whatever plays.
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

    /// Whether anything the library's videos are read from is another than at the last look.
    fn changed(&mut self, now: Sources) -> bool {
        let changed = self.sources.as_ref() != Some(&now);
        self.sources = Some(now);
        changed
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

/// Those that are still among the ones there are `now`, in their order.
fn still_in<T: Eq + std::hash::Hash>(those: Vec<T>, now: &[T]) -> Vec<T> {
    let now: HashSet<&T> = now.iter().collect();
    those.into_iter().filter(|one| now.contains(one)).collect()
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
    ///
    /// Everything it reads has its place in [`Sources`].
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
        all.extend(self.media_check.sources.iter().flat_map(|sources| sources.boxes.iter().cloned()));
        let mut seen = HashSet::new();
        all.retain(|path| seen.insert(path.clone()));
        all
    }

    /// The videos in the boxes of themes, props and stage layouts.
    fn videos_in_boxes(&self, state: &crate::home::HomeState) -> Vec<PathBuf> {
        let mut all = Vec::new();
        for theme in &self.themes {
            let templates = theme.templates.iter().chain(theme.versions.iter().flat_map(|version| &version.templates));
            all.extend(templates.flat_map(|template| in_boxes(&template.objects)));
        }
        all.extend(state.props.iter().flat_map(|prop| in_boxes(&prop.slide.objects)));
        all.extend(state.stage_layouts.iter().flat_map(|layout| in_boxes(&layout.objects)));
        all
    }

    /// Whether a video is on the Media layer, the Announcements layer or in a box on a slide, or a live input
    /// is on the Media layer.
    pub(crate) fn a_video_plays(&self) -> bool {
        let live = self.show.live_media().and_then(|at| self.show.media().get(at));
        self.video.is_some()
            || self.video_leaving.is_some()
            || !self.slide_videos.is_empty()
            || self.announcing.as_ref().is_some_and(|on| on.video.is_some())
            || live.is_some_and(|item| item.ndi.is_some())
    }

    /// Keeps the checks going: has videos new to the library looked at, takes in what was found,
    /// and tells it. Says when to come back, if there is something to come back for.
    pub(crate) fn tick_media_check(&mut self) -> Option<Instant> {
        self.running.as_ref()?;
        let plays = self.a_video_plays();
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
        let state = &self.running.as_ref()?.home_state;
        let boxes = self.videos_in_boxes(state);
        let sources = Sources::of(&self.show, &self.bin_pictures, self.bin_started.is_none(), &state.files, boxes);
        let start_over =
            self.bin_started.is_none() && self.media_check.at_start.as_ref().is_some_and(|(at, _)| *at <= now);
        if !self.media_check.changed(sources) && !start_over {
            return self.media_check.at_start.as_ref().map(|(at, _)| (*at).max(now + LOOK_EVERY));
        }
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
        if start_over && let Some((_, theirs)) = self.media_check.at_start.take() {
            // Those found to be away meanwhile are asked about when they are back.
            let theirs = still_in(theirs, &videos);
            if !theirs.is_empty() {
                self.media_check.ask(Ask::Library(theirs));
            }
        }
        self.media_check.ask_new(videos);
        let waits = |item: &&sp_model::MediaItem| {
            let files = self.running.as_ref().map(|running| &running.home_state.files);
            files.is_some_and(|files| files.unchecked(&item.path) || files.copying(&item.path))
        };
        let waiting = self.show.media().iter().filter(waits).map(|item| item.path.clone()).collect();
        self.media_check.ask_without_picture(waiting);
        self.media_check.at_start.as_ref().map(|(at, _)| (*at).max(now + LOOK_EVERY))
    }

    /// A bin item's file was read anew, so it may be another than the one that was checked: it is looked at
    /// again. One that is on the screens now is looked at though a video plays: in a service one does all the
    /// time, and what is wrong with the new file would be said when nobody can mend it any more. (One added
    /// just now and shown at once isn't looked at while it plays: `known` is whether the file couldn't be
    /// read, or its tile had a picture before, as after a start in a service, when no check has answered yet.)
    pub(crate) fn check_read_anew(&mut self, path: &Path, known: bool) {
        self.media_check.again(path);
        let checked = self.running.as_ref().is_some_and(|running| running.home_state.files.checked_before(path));
        if crate::media::is_video(path) && (known || checked) && self.files_up().iter().any(|up| up == path) {
            self.media_check.placed(path);
        }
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

    /// Another FFmpeg is on this computer: the videos said not to play here are looked at again, one after
    /// the other, as new ones are (not while a video plays). Each keeps its mark until its answer is there.
    pub(crate) fn look_at_refused_videos_again(&mut self) {
        if self.running.is_none() {
            return;
        }
        // A refusal the one before gave may still wait to be taken in.
        self.take_checked();
        let Some(running) = self.running.as_ref() else { return };
        let refused = self.media_check.refused(&running.home_state.files);
        if !refused.is_empty() {
            self.media_check.ask(Ask::New(refused));
        }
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
            // The media bin's item with this video.
            let tile = |path: &Path| {
                let item = self.show.media().iter().find(|item| item.path == path && crate::media::is_video(path))?;
                Some(item.id)
            };
            match found {
                Found::Copying(path) => {
                    // What was said of the file as it was is over.
                    self.media_check.take_back(&path, &mut state.notices);
                    state.files.being_copied(&path);
                }
                Found::NotCopying(path) => {
                    // Its tile is read once more, which says whether the file is there at all.
                    if state.files.copying_is_over(&path)
                        && let Some(id) = tile(&path)
                    {
                        self.bin_pictures.read(id, &path);
                    }
                }
                Found::Video { path, stamp, marks } => {
                    let refused = state.files.checked(&path, marks.clone());
                    state.files.looked_at(&path, stamp);
                    if marks.cant.is_none() && !marks.cut {
                        // It plays: a notice that said it can't goes, and a tile that couldn't
                        // show its picture (the file was still being copied) tries again.
                        self.media_check.take_back(&path, &mut state.notices);
                        if let Some(id) = tile(&path).filter(|_| refused) {
                            self.bin_pictures.read(id, &path);
                        }
                    }
                }
                Found::Unknown(path) => {
                    self.media_check.take_back(&path, &mut state.notices);
                    state.files.check_gave_up(&path);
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
        let dir = crate::test_folder::folder().join(format!("sp-media-check-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    /// A big library's videos are looked up at the end of the start, not each compared with all the
    /// others: 5,000 of them were 12 million comparisons in one pass of the window's loop.
    #[test]
    fn the_starts_videos_are_looked_up_not_compared_with_each_other() {
        use std::cell::Cell;
        thread_local!(static COMPARED: Cell<usize> = const { Cell::new(0) });
        #[derive(Debug, Eq)]
        struct Video(usize);
        impl PartialEq for Video {
            fn eq(&self, other: &Video) -> bool {
                COMPARED.set(COMPARED.get() + 1);
                self.0 == other.0
            }
        }
        impl std::hash::Hash for Video {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                self.0.hash(state);
            }
        }
        let at_start: Vec<Video> = (0..5_000).map(Video).collect();
        let now: Vec<Video> = (0..5_001).filter(|n| *n != 4_000).map(Video).collect();
        let still = still_in(at_start, &now);
        let compared = COMPARED.get();
        assert!(compared < 50_000, "{compared} comparisons");
        assert!(still.iter().map(|video| video.0).eq((0..5_000).filter(|n| *n != 4_000)), "in their order");
    }

    /// The library is gone through when something of it, or what is known of its files, has changed,
    /// and not at each look: at rest that was twice a second, all day. A file that vanished with no
    /// change of the app's is among them, once the bin has found it gone.
    #[test]
    fn the_library_is_gone_through_only_when_it_or_its_files_changed() {
        let mut show = sp_engine::Show::new(Vec::new());
        let mut pictures = crate::bin_pictures::BinPictures::new(|| {});
        let mut files = crate::file_facts::FileFacts::default();
        let mut checks = Checks::default();
        let sky = PathBuf::from("/bin/Sky.mp4");
        let item = sp_model::MediaItem::new("Sky".to_owned(), sky.clone());
        let id = item.id;
        // How often it is gone through in fifty looks.
        let mut walks = |show: &sp_engine::Show, pictures: &_, bin_read, files: &_, boxes: &[&str]| {
            let boxes: Vec<PathBuf> = boxes.iter().map(PathBuf::from).collect();
            (0..50).filter(|_| checks.changed(Sources::of(show, pictures, bin_read, files, boxes.clone()))).count()
        };
        assert_eq!(walks(&show, &pictures, false, &files, &[]), 1, "the first look");
        assert_eq!(walks(&show, &pictures, false, &files, &[]), 0, "nothing happened");
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "the bin's pictures have been read");
        show.add_media(item);
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "a video added");
        let picture = sp_render::Picture::from_rgba(1, 1, vec![0; 4]).expect("a picture");
        pictures.set_small(id, picture, true);
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "its picture read");
        files.no_picture(&sky, crate::media::Unavailable::Missing);
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "its file found gone");
        files.no_picture(&sky, crate::media::Unavailable::Missing);
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 0, "still gone");
        files.has_picture(&sky);
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "there again");
        show.add_presentation(Arc::new(sp_model::parse_song_text("One", "A\n")));
        assert_eq!(walks(&show, &pictures, true, &files, &[]), 1, "a song added");
        assert_eq!(walks(&show, &pictures, true, &files, &["/bin/Loop.mp4"]), 1, "a video in a theme's box");
        assert_eq!(walks(&show, &pictures, true, &files, &["/bin/Loop.mp4"]), 0);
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
            held: Arc::new(|_| false),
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
            let (worker, flags, asks, found) = Run::worker(tools, file);
            Run { flags, asks, found, thread: std::thread::spawn(move || worker.run()) }
        }

        /// The worker with no thread of its own.
        fn worker(tools: Tools, file: Option<PathBuf>) -> (Worker, Arc<Flags>, Sender<Ask>, Receiver<Found>) {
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
                maybe_part: HashMap::new(),
                untold: Default::default(),
                rest: None,
            };
            (worker, flags, asks, taken)
        }

        fn new_file(&self, path: &Path) {
            self.asks.send(Ask::New(vec![path.to_owned()])).expect("asked");
        }

        /// All that is found until nothing has been for `quiet`.
        fn all(&self, quiet: Duration) -> Vec<Found> {
            std::iter::from_fn(|| self.found.recv_timeout(quiet).ok()).collect()
        }

        /// What is found up to the one waited for, however busy the computer is.
        fn until(&self, last: impl Fn(&Found) -> bool) -> Vec<Found> {
            let mut found = Vec::new();
            while !found.last().is_some_and(&last) {
                match self.found.recv_timeout(Duration::from_secs(60)) {
                    Ok(one) => found.push(one),
                    Err(_) => panic!("it never came: {found:?}"),
                }
            }
            found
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

    /// What is said of a file, as it is now, with nothing wrong.
    fn found_good(path: &Path) -> Found {
        Found::Video { path: path.to_owned(), stamp: Stamp::of(path).expect("it is there"), marks: Marks::default() }
    }

    /// A file dated ahead of now (a camera's clock was wrong) isn't being copied for ever; one only a little
    /// ahead, as a share's clock may be, or changed just now, may be.
    #[test]
    fn a_file_dated_in_the_future_is_not_said_to_be_copied_for_ever() {
        let dir = folder("tomorrow");
        let photo = dir.join("photo.jpg");
        std::fs::write(&photo, "a photo").unwrap();
        let dated = |at: SystemTime| {
            std::fs::File::options().write(true).open(&photo).unwrap().set_modified(at).unwrap();
        };
        dated(SystemTime::now() + Duration::from_secs(24 * 60 * 60));
        assert!(may_be_copied(&photo), "it was put there just now");
        // (When it was put there can't be made earlier.)
        std::thread::sleep(FRESH + Duration::from_secs(1));
        assert!(!may_be_copied(&photo));
        assert!(fresh(&photo), "the bin goes on watching it, and says nothing by this alone");
        assert!(lately(SystemTime::now() + FRESH / 2) && !lately(SystemTime::now() + FRESH * 2));
        assert!(lately(SystemTime::now()) && !lately(SystemTime::now() - FRESH));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn is_whole(found: &Found) -> bool {
        matches!(found, Found::Video { marks, .. } if marks.cant.is_none())
    }

    /// What the last word on a video says of it.
    fn last_marks(found: &[Found]) -> Marks {
        let of = |found: &Found| match found {
            Found::Video { marks, .. } => Some(marks.clone()),
            _ => None,
        };
        found.iter().rev().find_map(of).unwrap_or_default()
    }

    fn told(found: &[Found]) -> Vec<What> {
        found
            .iter()
            .flat_map(|found| match found {
                Found::Tell(told) => told.iter().map(|(_, what)| what.clone()).collect(),
                _ => Vec::new(),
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
    fn damaged_files_settled_one_after_the_other_are_told_of_together() {
        let dir = folder("together");
        let names = ["bad 1.mp4", "good.mp4", "bad 2.mp4"];
        let files: Vec<PathBuf> = names.iter().map(|name| old_file(&dir, name)).collect();
        for library in [false, true] {
            // The good one keeps the looks at the two damaged ones apart.
            let check = |path: &Path, _: &AtomicBool| {
                if name_of(path) == "good.mp4" {
                    std::thread::sleep(Duration::from_millis(600));
                    return plays();
                }
                cant(Why::Unreadable)
            };
            // Just made, as files being copied are.
            for (path, name) in files.iter().zip(names) {
                std::fs::write(path, name).expect("a file");
            }
            let run = Run::new(tools(check, 9.0), None);
            let ask = if library { Ask::Library(files.clone()) } else { Ask::New(files.clone()) };
            run.asks.send(ask).expect("asked");
            let found = run.all(FRESH + QUIET);
            let notices: Vec<usize> = found
                .iter()
                .filter_map(|found| if let Found::Tell(told) = found { Some(told.len()) } else { None })
                .collect();
            assert_eq!(notices, [2], "library: {library}: {found:?}");
            run.end();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One of the library's own whose file was just copied in is looked at again like one just added: it is
    /// told of with the library's others all the same, which wait for it.
    #[test]
    fn a_librarys_bad_video_just_copied_in_is_told_of_with_the_others() {
        let dir = folder("with-the-others");
        let files: Vec<PathBuf> = ["just copied.mp4", "other.mp4"].iter().map(|name| old_file(&dir, name)).collect();
        // The other is sure at once, whatever its file's age.
        let check = |path: &Path, _: &AtomicBool| {
            cant(if name_of(path) == "other.mp4" { no_decoder() } else { Why::Unreadable })
        };
        std::fs::write(&files[0], "copied in just now").expect("a file");
        let run = Run::new(tools(check, 9.0), None);
        run.asks.send(Ask::Library(files)).expect("asked");
        let found = run.all(FRESH + QUIET);
        let notices: Vec<usize> = found
            .iter()
            .filter_map(|found| if let Found::Tell(told) = found { Some(told.len()) } else { None })
            .collect();
        assert_eq!(notices, [2], "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_old_damaged_file_is_told_of_at_its_second_look() {
        let dir = folder("old");
        let bad = old_file(&dir, "bad.mp4");
        std::thread::sleep(FRESH + Duration::from_secs(1));
        let run = Run::new(tools(|_: &Path, _: &AtomicBool| cant(Why::Unreadable), 9.0), None);
        run.new_file(&bad);
        // It is watched from then on, in case it is put right, and that isn't waited for.
        assert_eq!(told(&run.all(SETTLE + QUIET)), [What::Cant(Cant::Unreadable)]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Says that a video plays once its file ends as a whole one does, and how often it was looked at.
    fn plays_when_whole(looks: &Arc<std::sync::atomic::AtomicUsize>) -> Tools {
        let looks = Arc::clone(looks);
        let check = move |path: &Path, _: &AtomicBool| {
            looks.fetch_add(1, Ordering::SeqCst);
            let whole = std::fs::read(path).is_ok_and(|bytes| bytes.ends_with(b"end"));
            if whole { plays() } else { cant(Why::Unreadable) }
        };
        tools(check, 9.0)
    }

    /// A file that grows for longer than one is waited for to stand still is said to be being copied, and
    /// nothing else, without being decoded over and over; soon after its end it is found to play.
    #[test]
    fn a_file_that_grows_is_said_to_be_being_copied_and_plays_soon_after_its_end() {
        let dir = folder("grows");
        let looks = Arc::default();
        let run = Run::new(plays_when_whole(&looks), None);
        let copied = dir.join("copied.mp4");
        let began = Instant::now();
        let mut some = "some".to_owned();
        std::fs::write(&copied, &some).expect("the start of it");
        run.new_file(&copied);
        while began.elapsed() < FRESH + SETTLE {
            std::thread::sleep(Duration::from_millis(300));
            some.push_str(" more");
            std::fs::write(&copied, &some).expect("more of it");
        }
        let found: Vec<Found> = run.found.try_iter().collect();
        assert!(found.iter().all(|found| *found == Found::Copying(copied.clone())), "{found:?}");
        assert!(!found.is_empty());
        assert!(looks.load(Ordering::SeqCst) <= 2, "decoded {} times", looks.load(Ordering::SeqCst));
        std::fs::write(&copied, some + " and the end").expect("all of it");
        let ended = Instant::now();
        let plays = found_good(&copied);
        while run.found.recv_timeout(SETTLE * 4).expect("an answer") != plays {}
        assert!(ended.elapsed() < FRESH, "{:?} after its end", ended.elapsed());
        assert!(told(&run.all(QUIET)).is_empty());
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A copy broken off is told of as damaged, once it has been still for a while; going on after that, it
    /// is being copied again, and plays once it is whole.
    #[test]
    fn a_copy_broken_off_is_damaged_in_the_end_and_may_still_go_on() {
        let dir = folder("broken-off");
        let looks = Arc::default();
        let run = Run::new(plays_when_whole(&looks), None);
        let short = dir.join("short.mp4");
        std::fs::write(&short, "some").expect("a cut short one");
        let began = Instant::now();
        run.new_file(&short);
        assert_eq!(run.found.recv_timeout(QUIET).expect("said"), Found::Copying(short.clone()));
        let next = run.found.recv_timeout(FRESH + QUIET).expect("an answer");
        let damaged = |marks: &Marks| marks.cant == Some(Cant::Unreadable) && marks.not_whole;
        assert!(matches!(&next, Found::Video { marks, .. } if damaged(marks)), "{next:?}");
        assert!(began.elapsed() >= FRESH, "after {:?}", began.elapsed());
        assert_eq!(told(&run.all(QUIET)), [What::Cant(Cant::Unreadable)]);
        std::fs::write(&short, "some more").expect("more of it");
        run.new_file(&short);
        assert_eq!(run.found.recv_timeout(QUIET).expect("said"), Found::Copying(short.clone()));
        std::fs::write(&short, "some more, and the end").expect("all of it");
        let found = run.all(SETTLE + QUIET);
        assert_eq!(last_marks(&found), Marks::default());
        assert!(matches!(found.last(), Some(Found::Video { .. })) && told(&found).is_empty(), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file another program has to itself is said to be being copied for as long as it has, however old
    /// the file says it is, and is looked at as soon as it is let go. While a video plays too.
    #[test]
    fn a_file_another_program_holds_is_said_to_be_being_copied_until_it_is_let_go() {
        let dir = folder("held");
        let video = old_file(&dir, "video.mp4");
        let holds = Arc::new(AtomicBool::new(true));
        let (by, too) = (Arc::clone(&holds), Arc::clone(&holds));
        let check = move |_: &Path, _: &AtomicBool| if by.load(Ordering::SeqCst) { cant(Why::Held) } else { plays() };
        let tools = Tools { held: Arc::new(move |_| too.load(Ordering::SeqCst)), ..tools(check, 9.0) };
        let run = Run::new(tools, None);
        run.flags.busy.store(true, Ordering::SeqCst);
        run.flags.plays.store(true, Ordering::SeqCst);
        run.asks.send(Ask::NoPicture(video.clone())).expect("asked");
        run.new_file(&video);
        assert_eq!(run.all(SETTLE * 3), [Found::Copying(video.clone())], "said once");
        // Its tile was read once more, and refused: it is said anew.
        run.new_file(&video);
        assert_eq!(run.all(QUIET), [Found::Copying(video.clone())]);
        holds.store(false, Ordering::SeqCst);
        assert_eq!(run.all(SETTLE + QUIET), [found_good(&video)]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same when its tile is read again, or someone tries to show it, after the file went and before
    /// the next look.
    #[test]
    fn a_copy_called_off_is_over_however_it_is_found_out() {
        let dir = folder("called-off-asked");
        for now in [true, false] {
            let run = Run::new(plays_when_whole(&Arc::default()), None);
            let video = dir.join("video.mp4");
            std::fs::write(&video, "some").expect("the start of it");
            run.new_file(&video);
            assert_eq!(run.found.recv_timeout(QUIET).expect("said"), Found::Copying(video.clone()));
            std::fs::remove_file(&video).expect("called off");
            let ask = if now { Ask::Now(video.clone()) } else { Ask::New(vec![video.clone()]) };
            run.asks.send(ask).expect("asked");
            assert_eq!(run.all(SETTLE + QUIET), [Found::NotCopying(video)], "asked for: {now}");
            run.end();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A look that came to nothing for the computer's sake counts for nothing once the file is seen to be
    /// copied: at the copy's end it has its two looks again.
    #[test]
    fn a_look_that_came_to_nothing_isnt_counted_against_a_file_being_copied() {
        let dir = folder("unsure-copied");
        let video = old_file(&dir, "video.mp4");
        let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&made);
        let check = move |_: &Path, _: &AtomicBool| match counted.fetch_add(1, Ordering::SeqCst) {
            0 | 2 => cant(Why::Unfinished),
            1 => cant(Why::Held),
            _ => plays(),
        };
        let run = Run::new(tools(check, 9.0), None);
        run.new_file(&video);
        let found = run.all(AGAIN + QUIET);
        let plays = found_good(&video);
        assert_eq!(found[..3], [Found::Copying(video.clone()), Found::NotCopying(video), plays]);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file whose own times say it is old, as a share's clock may, is looked at twice before it is called
    /// damaged; one that has changed by then is being copied.
    #[test]
    fn a_file_said_to_be_old_is_looked_at_twice_before_it_is_called_damaged() {
        let dir = folder("clock");
        let run = Run::new(plays_when_whole(&Arc::default()), None);
        let video = old_file(&dir, "video.mp4");
        std::thread::sleep(FRESH + Duration::from_secs(1));
        run.new_file(&video);
        // Its tile was read, and refused.
        std::thread::sleep(Duration::from_millis(300));
        run.new_file(&video);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(run.found.try_iter().collect::<Vec<_>>(), [], "nothing is said yet");
        std::fs::write(&video, "more of it").expect("more of it");
        assert_eq!(run.found.recv_timeout(SETTLE + QUIET).expect("said"), Found::Copying(video));
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A copy called off, whose file goes, isn't said to go on.
    #[test]
    fn a_file_that_goes_while_it_is_being_copied_is_not_being_copied_any_more() {
        let dir = folder("called-off");
        let run = Run::new(plays_when_whole(&Arc::default()), None);
        let video = dir.join("video.mp4");
        std::fs::write(&video, "some").expect("the start of it");
        run.new_file(&video);
        assert_eq!(run.found.recv_timeout(QUIET).expect("said"), Found::Copying(video.clone()));
        std::fs::remove_file(&video).expect("called off");
        assert_eq!(run.all(SETTLE + QUIET), [Found::NotCopying(video)]);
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
                    Found::Copying(path) => checks.take_back(&path, notices),
                    Found::Video { path, marks, .. } if marks.cant.is_none() => checks.take_back(&path, notices),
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
            take(run.until(|found| matches!(found, Found::Tell(_))), &mut checks, &mut notices);
            assert_eq!(said(&notices), [many(4)]);
            std::fs::write(&videos[0], "all of it, and the end").expect("all of it");
            take(run.until(is_whole), &mut checks, &mut notices);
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
        assert!(last_marks(&run.until(|found| matches!(found, Found::Tell(_)))).not_whole);
        std::fs::write(&video, "some more").expect("more of it");
        run.until(|found| *found == Found::Copying(video.clone()));
        std::fs::write(&video, "some more, and the end").expect("all of it");
        run.until(is_whole);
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
        assert!(last_marks(&run.until(|found| matches!(found, Found::Tell(_)))).not_whole);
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
        let found = run.until(|found| matches!(found, Found::Tell(_)));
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
            let found = run.all(PICTURE_STILL + QUIET);
            assert!(found.is_empty(), "{found:?}");
            allowed(0o644);
        }
        std::fs::write(&picture, &whole).unwrap();
        run.asks.send(Ask::Now(picture.clone())).expect("asked");
        let found = run.until(|found| matches!(found, Found::Video { .. }));
        let quiet = Found::Quiet(picture.clone(), Stamp::of(&picture).unwrap());
        assert_eq!(found, [quiet, found_good(&picture)]);
        // Any other kind says when it is quiet, and nothing else, whatever is in it.
        let photo = old_file(&dir, "photo.jpg");
        run.new_file(&photo);
        let quiet = Found::Quiet(photo.clone(), Stamp::of(&photo).unwrap());
        assert_eq!(run.until(|found| matches!(found, Found::Quiet(..))), [quiet]);
        assert_eq!(run.all(QUIET), []);
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// It is looked at as soon as it has been still for long enough, not at a video's next look after that.
    #[test]
    fn a_new_picture_is_read_as_soon_as_its_file_is_quiet() {
        let dir = folder("quiet-picture");
        let photo = dir.join("photo.jpg");
        std::fs::write(&photo, a_jpeg()).unwrap();
        let (mut worker, _flags, _asks, found) = Run::worker(tools(|_, _| plays(), 9.0), None);
        worker.take(Ask::New(vec![photo.clone()]));
        let before = Instant::now();
        assert!(worker.step());
        let (at, mut job) = worker.later.pop().expect("it waits");
        assert!(at >= before + PICTURE_STILL && at <= Instant::now() + PICTURE_STILL);
        job.copied.as_mut().expect("it may be being copied").since -= PICTURE_STILL;
        worker.look(job);
        let quiet = Found::Quiet(photo.clone(), Stamp::of(&photo).unwrap());
        assert_eq!(found.try_iter().collect::<Vec<_>>(), [quiet]);
        assert!(worker.later.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn a_jpeg() -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let colours = |x: u32, y: u32| image::Rgb([x as u8, y as u8, (x * y) as u8]);
        image::RgbImage::from_fn(200, 100, colours).write_to(&mut bytes, image::ImageFormat::Jpeg).unwrap();
        bytes.into_inner()
    }

    /// The looks at a picture's file until it is quiet, and no further, each made at once.
    fn quiet_at_last(worker: &mut Worker, found: &Receiver<Found>) -> Vec<Found> {
        for _ in 0..4 {
            let job = worker.new.pop_front().or_else(|| worker.later.pop().map(|(_, job)| job));
            let mut job = job.expect("it is looked at again");
            if let Some(copied) = &mut job.copied {
                copied.since -= PICTURE_STILL;
            }
            worker.look(job);
            let said: Vec<Found> = found.try_iter().collect();
            if !said.is_empty() {
                return said;
            }
        }
        panic!("it never is");
    }

    /// Half a JPEG whose copying stood still, and then went on: it is said to be quiet each time, so it is
    /// read again, and is looked at no more once it is whole.
    #[test]
    fn a_jpeg_whose_copying_stood_still_is_read_again_when_it_went_on() {
        let dir = folder("half-jpeg");
        let photo = dir.join("photo.jpg");
        let whole = a_jpeg();
        std::fs::write(&photo, &whole[..whole.len() / 2]).unwrap();
        let (mut worker, _flags, _asks, found) = Run::worker(tools(|_, _| plays(), 9.0), None);
        worker.take(Ask::New(vec![photo.clone()]));
        let quiet = |photo: &Path| [Found::Quiet(photo.to_owned(), Stamp::of(photo).unwrap())];
        assert_eq!(quiet_at_last(&mut worker, &found), quiet(&photo), "and nothing else is said of it");
        // Nothing has changed: nothing is said.
        let (_, job) = worker.later.pop().expect("it is looked at again");
        worker.look(job);
        assert_eq!(found.try_iter().count(), 0);
        std::fs::write(&photo, &whole).unwrap();
        assert_eq!(quiet_at_last(&mut worker, &found), quiet(&photo));
        assert!(worker.later.is_empty() && worker.maybe_part.is_empty(), "whole: it is let be");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same of a PNG given its full length first, which has no sign of being cut short.
    #[test]
    fn a_png_not_filled_yet_is_read_again_when_it_is() {
        let dir = folder("unfilled-png");
        let photo = dir.join("photo.png");
        image::RgbImage::from_fn(200, 100, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8])).save(&photo).unwrap();
        let whole = std::fs::read(&photo).unwrap();
        let mut unfilled = whole.clone();
        unfilled[whole.len() / 2..].fill(0);
        std::fs::write(&photo, &unfilled).unwrap();
        // (Its length stays the same: only its time says that it changed.)
        let before = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&photo).unwrap().set_modified(before).unwrap();
        let (mut worker, _flags, _asks, found) = Run::worker(tools(|_, _| plays(), 9.0), None);
        worker.take(Ask::New(vec![photo.clone()]));
        assert_eq!(quiet_at_last(&mut worker, &found).len(), 1);
        assert_eq!(worker.later.len(), 1, "it is looked at again");
        std::fs::write(&photo, &whole).unwrap();
        let quiet = Found::Quiet(photo.clone(), Stamp::of(&photo).unwrap());
        assert_eq!(quiet_at_last(&mut worker, &found), [quiet]);
        assert!(worker.later.is_empty() && worker.maybe_part.is_empty(), "whole: it is let be");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One that stays broken is said to be quiet once, so it isn't read again, and is let be in the end,
    /// though its own time is ahead of now, as that of a file from a computer with a wrong clock.
    #[test]
    fn a_broken_jpeg_is_not_read_again_and_is_let_be() {
        let dir = folder("broken-jpeg");
        let photo = dir.join("photo.jpg");
        let whole = a_jpeg();
        std::fs::write(&photo, &whole[..whole.len() / 2]).unwrap();
        let ahead = SystemTime::now() + Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&photo).unwrap().set_modified(ahead).unwrap();
        let (mut worker, _flags, _asks, found) = Run::worker(tools(|_, _| plays(), 9.0), None);
        worker.take(Ask::New(vec![photo.clone()]));
        assert_eq!(quiet_at_last(&mut worker, &found).len(), 1);
        let mut looks = 0;
        while let Some((_, job)) = worker.later.pop() {
            worker.look(job);
            looks += 1;
            assert!(looks <= TRIES, "it never ends");
        }
        assert_eq!((looks, found.try_iter().count()), (TRIES, 0));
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
        assert_eq!(run.all(QUIET), [Found::Copying(video.clone())], "a new file, for all anyone can tell");
        let found = run.all(FRESH + QUIET);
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

    /// Nobody asking for it, it is looked at ever less often, and let be in the end; though its own times say
    /// that it is new at every look, as those of a file from a computer with a wrong clock do.
    #[test]
    fn a_video_the_app_may_not_open_is_looked_at_ever_less_often_and_let_be() {
        let dir = folder("let-be");
        let video = old_file(&dir, "video.mp4");
        let ahead = SystemTime::now() + Duration::from_secs(3600);
        std::fs::File::options().write(true).open(&video).unwrap().set_modified(ahead).unwrap();
        let (mut worker, _flags, _asks, found) = Run::worker(tools(|_, _| cant(Why::NotAllowed), 9.0), None);
        worker.take(Ask::New(vec![video.clone()]));
        let mut waits = Vec::new();
        while let Some(mut job) = worker.new.pop_front().or_else(|| worker.later.pop().map(|(_, job)| job)) {
            // Its time has come.
            if let Some(copied) = &mut job.copied {
                copied.since -= FRESH;
            }
            worker.look(job);
            waits.extend(worker.later.first().map(|(at, _)| at.saturating_duration_since(Instant::now())));
            assert!(waits.len() < 40, "it never ends: {waits:?}");
        }
        // The first is for it to stand still.
        let waits = &waits[1..];
        assert_eq!(waits.len(), TRIES as usize, "{waits:?}");
        let rarer = |two: &[Duration]| two[1] + Duration::from_secs(1) >= two[0];
        assert!(waits.windows(2).all(rarer) && waits[0] < AGAIN * 2 && waits[4] > AGAIN * 10, "{waits:?}");
        let copying = found.try_iter().filter(|found| *found == Found::Copying(video.clone())).count();
        assert_eq!(copying, 1);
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

    /// All that is found of a new file in every look there is, each made at once, and at which look (from 0).
    fn at_each_look(video: &Path, check: impl Fn(usize) -> Check + Send + Sync + 'static) -> Vec<(usize, Found)> {
        let looks = std::sync::atomic::AtomicUsize::new(0);
        let check = move |_: &Path, _: &AtomicBool| check(looks.fetch_add(1, Ordering::SeqCst));
        let (mut worker, _flags, _asks, found) = Run::worker(tools(check, 9.0), None);
        worker.take(Ask::New(vec![video.to_owned()]));
        let mut all = Vec::new();
        for look in 0..40 {
            let Some(mut job) = worker.new.pop_front().or_else(|| worker.later.pop().map(|(_, job)| job)) else {
                return all;
            };
            // Its time has come.
            if let Some(copied) = &mut job.copied {
                copied.since -= FRESH;
            }
            worker.look(job);
            all.extend(found.try_iter().map(|found| (look, found)));
        }
        panic!("it never ends: {all:?}");
    }

    /// The same when the file changes during just the look that would say so: the next look does, and none
    /// after it says it again.
    #[test]
    fn a_file_that_changes_during_its_second_look_has_an_answer_at_the_third_and_once() {
        let dir = folder("busy-changing");
        let video = old_file(&dir, "video.mp4");
        let changing = video.clone();
        let found = at_each_look(&video, move |look| {
            if look == 1 {
                std::fs::write(&changing, "longer than it was before").expect("the file");
            }
            cant(Why::Away)
        });
        assert_eq!(found, [(2, Found::Unknown(video))]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A video marked as one the app may not open, and then not to be opened for another reason, stays marked.
    #[test]
    fn an_answer_stays_when_a_later_look_can_say_nothing() {
        let dir = folder("answered");
        let video = old_file(&dir, "video.mp4");
        // (The first look is for it to stand still.)
        let found = at_each_look(&video, |look| cant(if look < 2 { Why::NotAllowed } else { Why::Away }));
        assert!(found.iter().any(|(_, found)| matches!(found, Found::Video { .. })), "{found:?}");
        assert!(!found.iter().any(|(_, found)| *found == Found::Unknown(video.clone())), "{found:?}");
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

    /// A good video's file is replaced by a damaged one while another plays. Whoever asked for it has the
    /// answer once the file is still for long enough, also when its tile is read anew between the looks, as
    /// in a followed folder; and one that is up has it though nobody asked.
    #[test]
    fn a_replaced_video_someone_waits_for_has_its_answer_though_another_plays() {
        let dir = folder("replaced");
        let check = |path: &Path, _: &AtomicBool| {
            let whole = std::fs::read(path).is_ok_and(|bytes| bytes.ends_with(b"end"));
            if whole { plays() } else { cant(Why::Unreadable) }
        };
        for what in ["asked", "asked, and read anew", "read anew, and up"] {
            let video = dir.join(format!("{what}.mp4"));
            std::fs::write(&video, "to the end").expect("a video");
            let run = Run::new(tools(check, 9.0), None);
            run.new_file(&video);
            run.until(is_whole);
            run.flags.busy.store(true, Ordering::SeqCst);
            run.flags.plays.store(true, Ordering::SeqCst);
            std::fs::write(&video, "not a video").expect("a damaged one");
            let ask = |ask| run.asks.send(ask).expect("asked");
            match what {
                "asked" => ask(Ask::Now(video.clone())),
                "asked, and read anew" => {
                    ask(Ask::Now(video.clone()));
                    // Its first look is over, and the next still to come.
                    run.until(|found| *found == Found::Copying(video.clone()));
                    ask(Ask::New(vec![video.clone()]));
                }
                _ => {
                    ask(Ask::New(vec![video.clone()]));
                    ask(Ask::Placed(video.clone()));
                }
            }
            let found = run.until(|found| matches!(found, Found::Video { marks, .. } if marks.cant.is_some()));
            assert_eq!(last_marks(&found).cant, Some(Cant::Unreadable), "{what}: {found:?}");
            run.end();
        }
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
        assert_eq!(found, [found_good(&videos[1])]);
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
        assert_eq!(run.all(QUIET), [found_good(&video)], "beside the other");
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

    /// A copy is looked at for as long as it goes on, often enough that its end is seen soon and seldom
    /// enough to cost nothing; a file that stays damaged is let be.
    #[test]
    fn a_long_copy_is_looked_at_every_few_seconds() {
        assert_eq!(next_look_at_a_copy(Duration::ZERO), SETTLE);
        assert_eq!(next_look_at_a_copy(Duration::from_secs(100)), SETTLE);
        assert_eq!(next_look_at_a_copy(Duration::from_secs(12 * 3600)), SETTLE_AT_MOST);
        assert!(next_look(TRIES - 1).is_some() && next_look(TRIES).is_none());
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

    /// The window asks again once, as the new one comes in; a refusal the older one gives after that would
    /// stay until the next start.
    #[test]
    fn a_refusal_by_an_ffmpeg_replaced_meanwhile_isnt_told() {
        let dir = folder("ffmpeg-meanwhile");
        let video = old_file(&dir, "video.mp4");
        let newer = Arc::new(AtomicBool::new(false));
        let (with, by) = (Arc::clone(&newer), Arc::clone(&newer));
        // The new one comes in while the older one looks at the video.
        let mut tools =
            tools(move |_, _| if with.swap(true, Ordering::SeqCst) { plays() } else { cant(no_decoder()) }, 9.0);
        tools.ffmpeg = Arc::new(move || if by.load(Ordering::SeqCst) { "two" } else { "one" }.to_owned());
        let run = Run::new(tools, None);
        run.new_file(&video);
        let found = run.all(QUIET);
        assert!(told(&found).is_empty(), "{found:?}");
        assert!(last_marks(&found).cant.is_none(), "{found:?}");
        run.end();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Only the videos asked about that can't play are looked at again with another FFmpeg.
    #[test]
    fn the_videos_looked_at_again_with_another_ffmpeg_are_the_refused_ones() {
        let mut files = crate::file_facts::FileFacts::default();
        let paths = ["plays.mp4", "refused.mp4", "of-no-song-any-more.mp4"].map(PathBuf::from);
        let av1 = Marks { cant: Some(Cant::NoDecoder("AV1".to_owned())), ..Marks::default() };
        files.checked(&paths[0], Marks::default());
        files.checked(&paths[1], av1.clone());
        files.checked(&paths[2], av1);
        let checks = Checks { asked: paths[..2].iter().cloned().collect(), ..Checks::default() };
        assert_eq!(checks.refused(&files), [paths[1].clone()]);
    }
}
