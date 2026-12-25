//! Loading pictures and videos for the media bin.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use crate::i18n::{t, tf};
use crate::picture_reading::{self, Bounds, Refused, Wanted};
use sp_model::Uuid;
use sp_render::Picture;

/// Pictures larger than this on their longer side are scaled down when loaded, however large
/// the screens are. A phone photo kept at full size costs tens of megabytes.
pub const MAX_SIDE: u32 = 2560;

/// The largest a full picture is loaded, for a screen of 4K: a picture across a 3840 pixel wide
/// output needs that many. Larger screens are shown a picture scaled up from this.
const MOST_SIDE: u32 = 3840;

/// The longer side of the largest output opened so far, at most [`MOST_SIDE`]; never below
/// [`MAX_SIDE`], so a picture is never softer than before there was a 4K output to think of.
static SCREEN_SIDE: AtomicU32 = AtomicU32::new(MAX_SIDE);

/// Says how many pixels an output is, so pictures loaded from now on are sharp on it (up to
/// 4K). Pictures already kept stay as they are until they are read again.
pub fn note_screen(width: u32, height: u32) {
    raise(&SCREEN_SIDE, width, height);
}

fn raise(side: &AtomicU32, width: u32, height: u32) {
    side.fetch_max(width.max(height).min(MOST_SIDE), Ordering::Relaxed);
}

/// How large a picture for a screen is loaded: the longer side of the largest output so far.
pub fn screen_side() -> u32 {
    SCREEN_SIDE.load(Ordering::Relaxed)
}

/// A video's still is shown only until its first picture comes (and in thumbnails), so it is
/// kept smaller.
const VIDEO_STILL_SIDE: u32 = 1280;

/// How big the copy of a picture kept for thumbnails and the Program preview is. The media bin
/// keeps this copy of each item; the full-size picture is read when the item goes on screen
/// (see `bin_pictures`).
pub const SMALL_SIDE: u32 = 960;

/// Pictures decoded here.
const OWN_PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "bmp", "gif"];

/// Pictures the computer's own system reads: iPhone photos, TIFF, Photoshop and others.
const SYSTEM_PICTURES: [&str; 7] = ["heic", "heif", "tif", "tiff", "psd", "avif", "jp2"];

/// Every picture's file ending, as the file chooser lists them.
pub const PICTURES: [&str; 13] =
    ["png", "jpg", "jpeg", "webp", "bmp", "gif", "heic", "heif", "tif", "tiff", "psd", "avif", "jp2"];

/// The file endings of everything the media bin takes, as the file chooser lists them.
pub const PICTURE_ENDINGS: [&str; 30] = [
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "heic", "heif", "tif", "tiff", "psd", "avif", "jp2", "mp4", "mov",
    "m4v", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "m2ts", "mts", "ts", "ogv", "3gp", "vob", "divx",
];

fn list_file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("media.json"))
}

/// A file in the media bin and how it is shown.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// Kept between runs, so slide actions that show the item find it again.
    #[serde(default = "sp_model::Uuid::new_v4")]
    pub id: sp_model::Uuid,
    pub path: PathBuf,
    #[serde(default = "filled")]
    pub fit: sp_model::ImageFit,
    /// A video's `MediaItem::fit_by_shape`: whether it is new and its size wasn't known yet. Missing
    /// from a picture, and from a video saved by 1.0.1 or before (see [`from_before`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_by_shape: Option<bool>,
    #[serde(default = "yes")]
    pub looping: bool,
    #[serde(flatten)]
    pub video: sp_model::VideoSettings,
    /// Brought into the bin by a media playlist following a folder (not added by hand): it
    /// leaves the bin when its file leaves the folder, unless something else uses it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
    /// Which of the sample backgrounds it is, by its file name when it came ("Olive.jpg"); a
    /// file renamed later is still that sample. Missing from every other item, and from a list
    /// written before the samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    /// Its name, where that isn't its file's: a copy in the library may need another ("Sky 2.mp4").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its file is still to be copied into the library, and why (`library_copies`): a quit, or a drive
    /// taken out, came first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_library: Option<crate::library_copies::ToCome>,
    /// Its file is a copy in the library, made of this one: the same added again is in the bin already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied_from: Option<crate::library_copies::CopiedFrom>,
}

impl Entry {
    /// Its copy in the library is gone, and its original is at `file`: it shows that again, by the name it has.
    /// Whether it is copied anew is seen as for one just added.
    pub fn shows_again(&mut self, file: &Path, playlists: &mut [Playlist]) {
        let old = std::mem::replace(&mut self.path, file.to_owned());
        self.name.get_or_insert_with(|| name_of(&old));
        relocated_in_playlists(playlists, &old, file);
        self.copied_from = None;
        self.to_library =
            Some(crate::library_copies::ToCome { wish: crate::library_copies::Wish::DriveNotKnown, file: None });
    }
}

/// What an item is called by its file.
pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| "Picture".to_owned(), |name| name.to_string_lossy().into_owned())
}

fn filled() -> sp_model::ImageFit {
    sp_model::ImageFit::Fill
}

fn yes() -> bool {
    true
}

/// How long a media playlist shows each picture when nothing says otherwise, in seconds.
pub const PICTURE_SECONDS: u32 = 8;

/// The times offered for a picture of a media playlist, in seconds (the same as a slide's Go to
/// Next).
pub const PICTURE_TIMES: [u32; 9] = [3, 5, 8, 10, 15, 20, 30, 45, 60];

/// The longest a picture can be asked to stay, in seconds (an hour).
pub const LONGEST_PICTURE: u32 = 3600;

/// A named group of the media bin's files, such as "Backgrounds" or "Announcements". A file
/// can be in any number of them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Playlist {
    pub id: sp_model::Uuid,
    pub name: String,
    pub files: Vec<PathBuf>,
    /// A folder the playlist follows: the pictures and videos in it are its files, kept up to
    /// date as files come, go and change (such as an announcements video exported from Canva).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
    /// The one that gathers the sample backgrounds (see `samples`); adding them again puts the
    /// missing ones back into it, whatever it has been renamed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sample: bool,
    /// How long it shows each picture, in seconds, when it plays; [`PICTURE_SECONDS`] without.
    /// Missing from a playlist left as it was, so a build from before it reads the file as ever.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    /// What it keeps of single files of its own: one switched off (passed over when it plays,
    /// and still listed), a picture or video with a time of its own. Only files with something
    /// to say are here; missing from a playlist with none, and a build from before it takes no
    /// notice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<Own>,
    /// However it is started (a click on it, or on a picture or video in it; Play This Playlist;
    /// `media-playlist play`), it plays on the Announcements layer, not behind the words
    /// (`announcements::always_announced`, `announcements::in_the_strip`).
    /// Missing from a playlist left as it was; a build from before it takes no notice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub announce: bool,
}

/// What a media playlist keeps of one of its files (see [`Playlist::own`]).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Own {
    pub file: PathBuf,
    /// Switched off: the playlist passes over it when it plays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// How long this picture is shown, in seconds, instead of the playlist's time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    /// How long this video is shown, in seconds, when the playlist has something to go on to:
    /// it gives way after that time, or at its end if that comes first. Without, it plays to
    /// its end. A word of its own in the file, so a build from before it (which knows
    /// `seconds` as a picture's) reads the file as ever and plays the video to its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_seconds: Option<u32>,
}

impl Playlist {
    pub fn new(name: String) -> Playlist {
        Playlist {
            id: sp_model::Uuid::new_v4(),
            name,
            files: Vec::new(),
            folder: None,
            sample: false,
            seconds: None,
            own: Vec::new(),
            announce: false,
        }
    }

    pub fn has(&self, path: &Path) -> bool {
        self.files.iter().any(|have| have == path)
    }

    /// Its order can be changed and files taken out of it here: not while it follows a folder,
    /// whose files (in name order) are what it holds.
    pub fn arranged_by_hand(&self) -> bool {
        self.folder.is_none()
    }

    /// Puts a file in, or takes it out if it is in. Either way it is as any file put in is: on,
    /// for the playlist's time.
    pub fn toggle(&mut self, path: &Path) {
        if self.has(path) {
            self.files.retain(|have| have != path);
        } else {
            self.files.push(path.to_owned());
        }
        self.own.retain(|own| own.file != path);
    }

    /// Whether a file of it is switched off: passed over when the playlist plays.
    pub fn is_off(&self, path: &Path) -> bool {
        self.own.iter().any(|own| own.off && own.file == path)
    }

    /// The time a picture or video of it has of its own, in seconds. A video without one
    /// plays to its end.
    pub fn own_seconds(&self, path: &Path) -> Option<u32> {
        let own = self.own.iter().find(|own| own.file == path)?;
        if is_video(path) { own.video_seconds } else { own.seconds }
    }

    /// How long it shows a picture, in seconds: the picture's own time, or else the
    /// playlist's, or else [`PICTURE_SECONDS`].
    pub fn picture_seconds(&self, path: &Path) -> u32 {
        self.own_seconds(path).or(self.seconds).unwrap_or(PICTURE_SECONDS).clamp(1, LONGEST_PICTURE)
    }

    /// Switches a file of it off or on again; whether that changed anything.
    pub fn set_off(&mut self, path: &Path, off: bool) -> bool {
        self.set_own(path, |own| own.off = off)
    }

    /// Gives a picture or video of it a time of its own, or (`None`) takes it back: a picture
    /// then has the playlist's time again, and a video plays to its end. Whether that changed
    /// anything.
    pub fn set_own_seconds(&mut self, path: &Path, seconds: Option<u32>) -> bool {
        let seconds = seconds.map(|seconds| seconds.clamp(1, LONGEST_PICTURE));
        let video = is_video(path);
        self.set_own(path, |own| if video { own.video_seconds = seconds } else { own.seconds = seconds })
    }

    /// Changes what it keeps of one of its files (nothing, for a file not in it), and keeps
    /// nothing of a file that is as usual. Whether anything changed.
    fn set_own(&mut self, path: &Path, change: impl FnOnce(&mut Own)) -> bool {
        if !self.has(path) {
            return false;
        }
        let was = self.own.clone();
        let at = self.own.iter().position(|own| own.file == path).unwrap_or_else(|| {
            self.own.push(Own { file: path.to_owned(), off: false, seconds: None, video_seconds: None });
            self.own.len() - 1
        });
        change(&mut self.own[at]);
        self.own.retain(|own| own.off || own.seconds.is_some() || own.video_seconds.is_some());
        self.own != was
    }

    /// Its files that are on, in its order: what it plays.
    pub fn files_on(&self) -> impl Iterator<Item = &PathBuf> {
        self.files.iter().filter(|file| !self.is_off(file))
    }
}

/// Where a media playlist going round goes from the item it shows, and when (on the media
/// layer and the Announcements layer alike). `items` are the bin places it plays, in its order
/// (those switched off, missing or unreadable left out) and `all` every bin place in it, in
/// its order; `shown` is the bin place on screen and `at` the place among `items` it had when
/// it went on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Round<'a> {
    pub items: &'a [usize],
    pub all: &'a [usize],
    pub at: usize,
    pub shown: usize,
}

impl Round<'_> {
    /// Whether the item shown is still in the playlist (switched off or not).
    pub fn listed(&self) -> bool {
        self.all.contains(&self.shown)
    }

    /// Whether the playlist has anything to go on to from the item shown; without, a picture
    /// stays and a video loops. From one of its items that is on: another that is on. From one
    /// switched off meanwhile: any that is on. (From one taken out of it, as before items could
    /// be switched off: more than one left; what each layer does then is its own.)
    pub fn others(&self) -> bool {
        let switched_off = self.listed() && !self.items.contains(&self.shown);
        if switched_off { !self.items.is_empty() } else { self.items.len() > 1 }
    }

    /// The place among `items` that follows the one shown: the next one that is on, round to
    /// the first. After one switched off meanwhile, the next that is on in the playlist's
    /// order; after one taken out, the one that took its place.
    pub fn next(&self) -> usize {
        let after_off = || {
            let here = self.all.iter().position(|item| *item == self.shown)?;
            let mut later = self.all[here + 1..].iter().chain(&self.all[..here]);
            later.find_map(|item| self.items.iter().position(|on| on == item))
        };
        let usual = || next_in_cycle(self.items, self.at, self.shown);
        if self.items.contains(&self.shown) { usual() } else { after_off().unwrap_or_else(usual) }
    }

    /// The bin place of the next item, if the playlist can advance.
    pub fn next_item<'a>(&self, bin: &'a [sp_model::MediaItem]) -> Option<&'a sp_model::MediaItem> {
        self.others().then(|| bin.get(self.items[self.next()])).flatten()
    }

    /// Whether the item shown, a video that won't play, counts toward a whole round of the
    /// playlist that wouldn't play: only while it is on in the playlist. One switched off (or
    /// taken out) while it is up is no longer in the round, so the playlist goes on to those
    /// that are on rather than stopping on it.
    pub fn counts_toward_round(&self) -> bool {
        self.items.contains(&self.shown)
    }

    /// Whether a picture that has been up for `up`, and is shown for `seconds`, gives way now:
    /// once it has had its time, if there is another to go on to. One switched off while it is
    /// on screen has its time first, so the change shows at the next step.
    pub fn picture_done(&self, up: Duration, seconds: u32) -> bool {
        self.others() && up >= Duration::from_secs(u64::from(seconds))
    }
}

/// The media bin places of a media playlist's files, in the playlist's order: the order it plays
/// in, and the order its own view in the media strip shows. Files no longer in the bin are left
/// out.
pub fn playlist_places(files: &[PathBuf], bin: &[sp_model::MediaItem]) -> Vec<usize> {
    files.iter().filter_map(|file| bin.iter().position(|item| &item.path == file)).collect()
}

/// A media playlist's files once `moving` (some of `shown`, the files its view shows, in order)
/// have been dragged to `slot` among `shown` (how many shown files are before the ink line).
/// They go there together, in the order they had; files not shown stay at the end.
pub fn moved_files(files: &[PathBuf], shown: &[PathBuf], moving: &[PathBuf], slot: usize) -> Vec<PathBuf> {
    let slot = slot.min(shown.len());
    let before = shown[..slot].iter().filter(|file| moving.contains(file)).count();
    let mut order: Vec<PathBuf> = shown.iter().filter(|file| !moving.contains(file)).cloned().collect();
    let carried: Vec<PathBuf> = shown.iter().filter(|file| moving.contains(file)).cloned().collect();
    let at = slot - before;
    order.splice(at..at, carried);
    order.extend(files.iter().filter(|file| !shown.contains(file)).cloned());
    order
}

/// The media bin's order once `moving` (bin places) have been dragged to `slot` in All Media
/// (how many of the bin's items are before the ink line): each place the bin has now, in the
/// order they are to have. They go there together, in the order they had.
pub fn moved_order(len: usize, moving: &[usize], slot: usize) -> Vec<usize> {
    let slot = slot.min(len);
    let before = (0..slot).filter(|at| moving.contains(at)).count();
    let mut order: Vec<usize> = (0..len).filter(|at| !moving.contains(at)).collect();
    let carried: Vec<usize> = (0..len).filter(|at| moving.contains(at)).collect();
    let at = slot - before;
    order.splice(at..at, carried);
    order
}

/// Where the media bin item at `at` is once the bin has been put in `order` (see
/// [`moved_order`]).
pub fn place_after_move(at: usize, order: &[usize]) -> Option<usize> {
    order.iter().position(|was| *was == at)
}

/// Where a playing media playlist goes next, as a place among `items` (its bin places in its
/// order): after `shown`, the one on screen, wherever it is now; if it has been taken out, the
/// one that took its place (`at`, where it was).
pub fn next_in_cycle(items: &[usize], at: usize, shown: usize) -> usize {
    if items.is_empty() {
        return 0;
    }
    match items.iter().position(|item| *item == shown) {
        Some(now) => (now + 1) % items.len(),
        None => at % items.len(),
    }
}

/// Whether a playing media playlist is done with the video it shows, and goes on to its next
/// item: once the video has played to its end, or has been up for the time it has of its own
/// in the playlist (`timed`, see [`video_timed`]), whichever comes first; or, for one that
/// won't play (no picture of it came within the most a video's first picture is waited for,
/// `video_wait`, or it is known it can't play), once it has been up as long as a picture is
/// (`dwelt`), its still or nothing shown meanwhile, so a playlist of videos that won't play
/// never races round. Only with `others` to go on to: one alone loops, and is never done.
pub fn video_done(others: bool, ended: bool, timed: bool, wont_play: bool, dwelt: bool) -> bool {
    others && (ended || timed || (wont_play && dwelt))
}

/// Files, each as it was when it was looked at (none: it wasn't there).
type Stamped = Vec<(PathBuf, Option<crate::outside::Stamp>)>;

/// The videos a media playlist going round on a layer has gone on from, one after the other, as they
/// wouldn't play. A whole round of them stops it, on the last of them. Where the layer keeps the
/// playlist then (the Announcements), it goes on again once the playlist or one of its files has
/// changed ([`FailedRound::look`]).
#[derive(Debug, Default)]
pub struct FailedRound {
    in_a_row: usize,
    stopped: bool,
    /// Its files, each as it was when last looked at.
    files: Stamped,
    /// The look under way. A drive that doesn't answer can keep it waiting for minutes, so nothing lets
    /// go of it but its answer: there is never more than one for each layer.
    look: Option<FilesLook>,
    looked: Option<Instant>,
}

#[derive(Debug)]
struct FilesLook {
    answer: std::sync::mpsc::Receiver<Stamped>,
    /// Asked for a playlist started before the one on the layer now: its answer tells nothing.
    of_another: bool,
}

/// What [`FailedRound::done`] answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterItem {
    GoesOn,
    /// It stops on this item: to be said.
    Stops,
    /// It stopped before, and has nothing new to go on to.
    Stopped,
}

impl FailedRound {
    /// A playlist is started on the layer: nothing is counted yet, nor known of its files.
    pub fn start_over(&mut self) {
        (self.in_a_row, self.stopped, self.looked) = (0, false, None);
        self.files.clear();
        if let Some(look) = &mut self.look {
            look.of_another = true;
        }
    }

    /// The item shown is done with; `wont_play` when it is a video, on in the playlist, that wouldn't
    /// play. The playlist has `items` that are on.
    pub fn done(&mut self, wont_play: bool, items: usize) -> AfterItem {
        if !wont_play {
            (self.in_a_row, self.stopped) = (0, false);
            return AfterItem::GoesOn;
        }
        if self.stopped {
            return AfterItem::Stopped;
        }
        if !self.would_go_on(items) {
            self.stopped = true;
            return AfterItem::Stops;
        }
        self.in_a_row += 1;
        AfterItem::GoesOn
    }

    /// Whether the playlist would go on from one more that won't play.
    pub fn would_go_on(&self, items: usize) -> bool {
        !self.stopped && self.in_a_row + 1 < items
    }

    pub fn has_stopped(&self) -> bool {
        self.stopped
    }

    /// Looks every few seconds, on a thread of its own (a drive or share can keep a look waiting a
    /// long time), whether the playlist's files that are on are still those that wouldn't play. Says
    /// when to look again, and which files are others than they were.
    pub fn look(&mut self, files: impl FnOnce() -> Vec<PathBuf>) -> (Instant, Vec<PathBuf>) {
        self.look_with(files, crate::outside::stamp)
    }

    /// The same, with what says how a file is now.
    fn look_with(
        &mut self,
        files: impl FnOnce() -> Vec<PathBuf>,
        stamp: impl Fn(&Path) -> Option<crate::outside::Stamp> + Send + 'static,
    ) -> (Instant, Vec<PathBuf>) {
        use std::sync::mpsc::TryRecvError;
        let now = Instant::now();
        let soon = now + Duration::from_secs(1);
        let changed = match self.look.as_ref().map(|look| (look.answer.try_recv(), look.of_another)) {
            Some((Err(TryRecvError::Empty), _)) => return (soon, Vec::new()),
            Some((Ok(found), false)) => self.found(found),
            Some((Ok(_), true) | (Err(TryRecvError::Disconnected), _)) | None => Vec::new(),
        };
        self.look = None;
        if let Some(due) = self.looked.map(|at| at + MISSING_LOOK_EVERY).filter(|due| now < *due) {
            return (due, changed);
        }
        self.looked = Some(now);
        let files = files();
        let (tx, answer) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new().name("videos that won't play".to_owned()).spawn(move || {
            let stamped = |path: PathBuf| {
                let stamp = stamp(&path);
                (path, stamp)
            };
            let _ = tx.send(files.into_iter().map(stamped).collect());
        });
        self.look = started.is_ok().then_some(FilesLook { answer, of_another: false });
        (soon, changed)
    }

    /// The files as a look found them: counted anew when they aren't as they were. Returns those that
    /// are others than they were.
    fn found(&mut self, files: Stamped) -> Vec<PathBuf> {
        let before = std::mem::replace(&mut self.files, files);
        if before.is_empty() || before == self.files {
            return Vec::new();
        }
        (self.in_a_row, self.stopped) = (0, false);
        self.files.iter().filter(|file| !before.contains(file)).map(|(path, _)| path.clone()).collect()
    }
}

/// Whether a video that has played for `played` (see [`VideoTime`]) has had the time it has
/// of its own in its playlist (`seconds`; none: it plays to its end, and is never timed out).
pub fn video_timed(played: Duration, seconds: Option<u32>) -> bool {
    seconds.is_some_and(|seconds| played >= Duration::from_secs(u64::from(seconds)))
}

/// The time a playing media playlist expects to move on from the item on screen.
#[derive(Clone, Copy, Debug)]
pub struct Countdown(pub Instant);

impl Countdown {
    pub fn picture(since: Instant, seconds: u32) -> Self {
        Self(since + Duration::from_secs(u64::from(seconds)))
    }

    pub fn video(now: Instant, played: Duration, seconds: Option<u32>, to_end: Option<f64>) -> Option<Self> {
        let show_for = seconds.map(|seconds| Duration::from_secs(u64::from(seconds)).saturating_sub(played));
        let to_end = to_end
            .filter(|seconds| seconds.is_finite())
            .and_then(|seconds| Duration::try_from_secs_f64(seconds.max(0.0)).ok());
        let left = show_for.into_iter().chain(to_end).min()?;
        now.checked_add(left).map(Self)
    }

    /// The whole seconds still showing and the instant that number next changes.
    pub fn reading(self, now: Instant) -> Option<(u64, Instant)> {
        let left = self.0.checked_duration_since(now).filter(|left| !left.is_zero())?;
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() != 0);
        Some((seconds, self.0 - Duration::from_secs(seconds - 1)))
    }
}

/// How long the video a playing media playlist shows has played toward the time it has of its
/// own there. Only time it is seen playing counts: from its first picture on the screens (a
/// video slow to open loses none of its time, and one that never gives a picture has none, so
/// it is never gone on from as if it had played), not while it is paused, and only while the
/// playlist has another item to go on to (one alone loops; when another is switched on, its
/// time starts then, so it is never cut the moment that happens). Start Over starts it again.
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoTime {
    played: Duration,
    /// When it was last looked at, if it counted then.
    counted: Option<Instant>,
}

impl VideoTime {
    /// Looked at `now`: the time since the last look counts if the video counted at both
    /// (`counts`: its pictures are on the screens, it plays, and there is another item to go on
    /// to). Returns how long it has played.
    pub fn look(&mut self, now: Instant, counts: bool) -> Duration {
        if let Some(before) = self.counted.filter(|_| counts) {
            self.played += now.saturating_duration_since(before);
        }
        self.counted = counts.then_some(now);
        self.played
    }

    /// The video starts over: so does its time.
    pub fn start_over(&mut self) {
        *self = VideoTime::default();
    }
}

/// A name no media playlist has: "New Media Playlist", "New Media Playlist 2", and so on
/// ("Playlist" alone is the running order).
pub fn new_playlist_name(playlists: &[Playlist]) -> String {
    let taken = |name: &str| playlists.iter().any(|playlist| playlist.name == name);
    let base = t("media.new_playlist.name", "New Media Playlist");
    std::iter::once(base.to_owned())
        .chain((2..).map(|n| format!("{base} {n}")))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// The name a media item goes by where it is named in the media strip, a playlist's row and the
/// heading over it: the file's name without its ending ("Evening Hills"; the VIDEO badge or the
/// row's mark says what kind it is). Two files in the bin with the same name in two formats
/// ("Logo.png" and "Logo.jpg", compared ignoring case) keep their endings, to be told apart.
/// Menus and sheets, where a file is chosen, show the whole name.
pub fn label(name: &str, bin: &[sp_model::MediaItem]) -> String {
    let stem = |name: &str| -> String {
        match Path::new(name).file_stem() {
            Some(stem) => stem.to_string_lossy().into_owned(),
            None => name.to_owned(),
        }
    };
    let mine = stem(name).to_lowercase();
    let shared =
        bin.iter().any(|other| !other.name.eq_ignore_ascii_case(name) && stem(&other.name).to_lowercase() == mine);
    if shared { name.to_owned() } else { stem(name) }
}

/// `text` as it is if it fits (as `fits` says), else cut to what leaves room for "…" at the end:
/// one line, never cut more than it must.
pub fn ellipsize(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    for (end, _) in text.char_indices().rev() {
        let cut = format!("{}\u{2026}", text[..end].trim_end());
        if fits(&cut) {
            return cut;
        }
    }
    "\u{2026}".to_owned()
}

/// Where the media bin item at `at` is once the one at `removed` has been taken out: one place
/// up if it was after it, nowhere if it was that one.
pub fn place_after_removal(at: usize, removed: usize) -> Option<usize> {
    match at.cmp(&removed) {
        std::cmp::Ordering::Less => Some(at),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(at - 1),
    }
}

/// The order of a followed folder's files: by name, numbers by their value ("IMG_2" before "IMG_10").
pub fn in_folder_order(a: &Path, b: &Path) -> std::cmp::Ordering {
    crate::deck::natural_order(&a.to_string_lossy(), &b.to_string_lossy()).then_with(|| a.cmp(b))
}

/// The pictures and videos in a folder, by name, with when each last changed. Hidden files
/// (such as one still being downloaded) are left out. `None` when the folder can't be read (a
/// drive not plugged in, a share not connected, or one that drops while it is read), which is not
/// the same as an empty folder.
pub fn folder_files(folder: &Path) -> Option<Vec<(PathBuf, SystemTime)>> {
    let entries = std::fs::read_dir(folder).ok()?;
    files_listed(
        entries.map(|entry| entry.map(|entry| entry.path())),
        |path| std::fs::metadata(path).and_then(|meta| meta.modified()),
        || std::fs::read_dir(folder).is_ok(),
    )
}

/// [`folder_files`] from the folder's `entries` as they are read, when each file last `changed`, and
/// whether the folder is `still_there`. A file is left out only for a reason of its own: it went
/// while the folder was read (which is then still there), it may not be read, or it is a link to
/// something that can't be. Any other failure is the folder's, and the files not read are not gone.
fn files_listed(
    entries: impl Iterator<Item = std::io::Result<PathBuf>>,
    changed: impl Fn(&Path) -> std::io::Result<SystemTime>,
    still_there: impl FnOnce() -> bool,
) -> Option<Vec<(PathBuf, SystemTime)>> {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    let mut files = Vec::new();
    let mut left_out = false;
    for path in entries {
        let path = path.ok()?;
        let hidden = path.file_name().is_none_or(|name| name.to_string_lossy().starts_with('.'));
        if hidden || !is_media(&path) {
            continue;
        }
        match changed(&path) {
            Ok(changed) => files.push((path, changed)),
            Err(e) if matches!(e.kind(), NotFound | PermissionDenied) || path.is_symlink() => left_out = true,
            Err(_) => return None,
        }
    }
    if left_out && !still_there() {
        return None;
    }
    files.sort_by(|a, b| in_folder_order(&a.0, &b.0));
    Some(files)
}

/// A look at a followed folder: the media playlist following it, the folder, and the files in
/// it (`None` when it couldn't be read).
pub type Listing = (Uuid, PathBuf, Option<Vec<(PathBuf, SystemTime)>>);

/// The files of the `bin` in a followed folder that couldn't be read (its drive has gone): none of them
/// can be had until it is back.
pub fn away(listings: &[Listing], bin: &[(Uuid, PathBuf)]) -> Vec<PathBuf> {
    let folders: Vec<&Path> =
        listings.iter().filter(|(.., files)| files.is_none()).map(|(_, folder, _)| folder.as_path()).collect();
    let in_one = |path: &Path| path.parent().is_some_and(|folder| folders.contains(&folder));
    bin.iter().map(|(_, path)| path).filter(|path| in_one(path)).cloned().collect()
}

/// What a look at the followed folders asks for.
#[derive(Debug, Default, PartialEq)]
pub struct FolderChanges {
    /// Files new to the bin, to read before they go in, with when each last changed.
    pub read_new: Vec<(PathBuf, SystemTime)>,
    /// Bin items whose file was written over, to read again.
    pub read_again: Vec<Uuid>,
    /// Followed playlists whose files are now these.
    pub playlists: Vec<(Uuid, Vec<PathBuf>)>,
    /// Items a folder brought in whose file has left it, which nothing else uses: they leave the
    /// bin.
    pub leave: Vec<Uuid>,
}

/// What the app knows of the files in followed folders between looks.
#[derive(Debug, Default)]
pub struct FolderNotes {
    /// Each file in the bin with when it last changed, as last seen.
    pub seen: HashMap<PathBuf, SystemTime>,
    /// Files that couldn't be read, as they were then: tried again only once they change (a file
    /// still being written changes as it grows), never every few seconds.
    pub refused: HashMap<PathBuf, SystemTime>,
    /// Files new to the bin being read, by the id they will have, with when each last changed.
    pub coming: HashMap<Uuid, (PathBuf, SystemTime)>,
    /// Those of them this computer hadn't the memory for yet, which the operator was told.
    pub short: HashSet<Uuid>,
    /// What the operator is told of the pictures that couldn't be read ([`FolderNotes::left_out`]).
    pub told: Option<String>,
}

impl FolderNotes {
    /// Whether a file of a playlist is being read and will be there in a moment. (One there is no
    /// memory for yet may never come: nothing is held up for it.)
    pub fn brings_soon(&self, playlist: &Playlist) -> bool {
        self.coming.iter().any(|(id, (path, _))| !self.short.contains(id) && playlist.has(path))
    }

    /// The pictures in followed folders that couldn't be read, by name, once none is still being read:
    /// they aren't in the bin, where they would be marked. One changed a moment ago may still be being
    /// copied, and isn't among them yet. (A video that can't be played goes in, marked.)
    pub fn left_out(&self, playlists: &[Playlist], now: SystemTime) -> Vec<String> {
        if !self.coming.is_empty() || self.refused.is_empty() {
            return Vec::new();
        }
        let quiet = |changed: &SystemTime| now.duration_since(*changed).is_ok_and(|ago| ago >= SHORT_LOOK_EVERY);
        let left_out: std::collections::BTreeSet<&PathBuf> = playlists
            .iter()
            .filter(|playlist| playlist.folder.is_some())
            .flat_map(|playlist| &playlist.files)
            .filter(|path| !is_video(path) && self.refused.get(*path).is_some_and(quiet))
            .collect();
        let mut left_out: Vec<&PathBuf> = left_out.into_iter().collect();
        left_out.sort_by(|a, b| in_folder_order(a, b));
        left_out.into_iter().map(|path| shown_name(path)).collect()
    }

    /// Works out what a look at the followed folders changes. `bin` is the media bin's items,
    /// `brought` those a folder brought in, and `in_use` those used other than by a playlist (on
    /// a slide, in a playlist of the service, in a macro, or on screen). A folder that couldn't be
    /// read changes nothing, so a drive not plugged in doesn't empty its playlist or the bin.
    pub fn look(
        &mut self,
        listings: &[Listing],
        bin: &[(Uuid, PathBuf)],
        playlists: &[Playlist],
        brought: &HashSet<Uuid>,
        in_use: &HashSet<Uuid>,
    ) -> FolderChanges {
        let mut changes = FolderChanges::default();
        let coming: HashSet<&Path> = self.coming.values().map(|(path, _)| path.as_path()).collect();
        for (playlist, _, files) in listings {
            let Some(files) = files else { continue };
            for (path, changed) in files {
                match bin.iter().find(|(_, have)| have == path) {
                    Some((item, _)) => {
                        if self.seen.get(path).is_some_and(|seen| seen != changed) && !changes.read_again.contains(item)
                        {
                            changes.read_again.push(*item);
                        }
                        self.seen.insert(path.clone(), *changed);
                    }
                    None if self.refused.get(path) == Some(changed)
                        || coming.contains(path.as_path())
                        || changes.read_new.iter().any(|(new, _)| new == path) => {}
                    None => changes.read_new.push((path.clone(), *changed)),
                }
            }
            let now: Vec<PathBuf> = files.iter().map(|(path, _)| path.clone()).collect();
            if playlists.iter().any(|p| p.id == *playlist && p.files != now)
                && !changes.playlists.iter().any(|(id, _)| id == playlist)
            {
                changes.playlists.push((*playlist, now));
            }
        }
        // The playlists as they will be.
        let files_of = |playlist: &Playlist| {
            changes
                .playlists
                .iter()
                .find(|(id, _)| *id == playlist.id)
                .map_or(&playlist.files, |(_, files)| files)
                .clone()
        };
        let listed: Vec<Vec<PathBuf>> = playlists.iter().map(files_of).collect();
        // The files of each folder read just now.
        let folder_of = |path: &Path| {
            let parent = path.parent()?;
            listings.iter().find_map(|(_, folder, files)| files.as_ref().filter(|_| folder == parent))
        };
        for (item, path) in bin {
            if !brought.contains(item) || in_use.contains(item) {
                continue;
            }
            let Some(files) = folder_of(path) else { continue };
            if files.iter().any(|(have, _)| have == path) || listed.iter().any(|files| files.contains(path)) {
                continue;
            }
            changes.leave.push(*item);
        }
        // Notes of files gone from the folders read are let go; a folder that couldn't be read
        // keeps its notes until it can be.
        let gone = |path: &PathBuf| folder_of(path).is_some_and(|files| !files.iter().any(|(have, _)| have == path));
        self.seen.retain(|path, _| !gone(path));
        self.refused.retain(|path, _| !gone(path));
        changes
    }
}

/// An NDI item has a position in the bin and no file to open.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NdiEntry {
    pub id: Uuid,
    #[serde(default)]
    pub position: usize,
    #[serde(flatten)]
    pub settings: sp_model::NdiMedia,
    #[serde(default = "filled")]
    pub fit: sp_model::ImageFit,
    /// The name typed for its tile (Rename); without one it goes by its input's own name.
    /// Older builds ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl NdiEntry {
    /// The name an input's tile has when none was typed for it: its source's own name, or,
    /// with no input chosen, "NDI Source".
    pub fn usual_name(settings: &sp_model::NdiMedia) -> String {
        settings.source.as_deref().filter(|name| !name.is_empty()).map_or_else(
            || crate::video_inputs::unset_name().to_owned(),
            |source| crate::video_inputs::name_of(source).to_owned(),
        )
    }

    /// Whether `name` is the name its tile has when none was typed for it: with no input chosen,
    /// "NDI Source" as any of the app's languages words it, since the app may have been in
    /// another when the item was loaded.
    pub fn has_usual_name(name: &str, settings: &sp_model::NdiMedia) -> bool {
        match settings.source.as_deref().filter(|source| !source.is_empty()) {
            Some(source) => name == crate::video_inputs::name_of(source),
            None => crate::video_inputs::is_unset_name(name),
        }
    }

    pub fn item(self) -> sp_model::MediaItem {
        let name = self.name.filter(|name| !name.trim().is_empty()).unwrap_or_else(|| Self::usual_name(&self.settings));
        sp_model::MediaItem { fit: self.fit, ..sp_model::MediaItem::ndi(self.id, name, self.settings) }
    }
}

/// What `media.json` keeps: the files in the media bin with how each is shown, and the
/// media playlists.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct List {
    pub entries: Vec<Entry>,
    /// Older builds read the file entries and ignore this field.
    #[serde(default, deserialize_with = "read_ndi_entries", skip_serializing_if = "Vec::is_empty")]
    pub ndi: Vec<NdiEntry>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
}

fn read_ndi_entries<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<NdiEntry>, D::Error> {
    let entries = <Vec<serde_json::Value> as serde::Deserialize>::deserialize(deserializer)?;
    Ok(entries.into_iter().filter_map(|entry| serde_json::from_value(entry).ok()).collect())
}

impl List {
    pub fn from_bin(bin: &[sp_model::MediaItem], playlists: Vec<Playlist>, followed: &HashSet<Uuid>) -> Self {
        let mut list = Self { playlists, ..Self::default() };
        for (position, item) in bin.iter().enumerate() {
            if let Some(settings) = &item.ndi {
                let name = (!NdiEntry::has_usual_name(&item.name, settings)).then(|| item.name.clone());
                list.ndi.push(NdiEntry { id: item.id, position, fit: item.fit, settings: settings.clone(), name });
            } else {
                list.entries.push(Entry {
                    id: item.id,
                    path: item.path.clone(),
                    fit: item.fit,
                    fit_by_shape: is_video(&item.path).then_some(item.fit_by_shape),
                    looping: item.looping,
                    video: item.video,
                    followed: followed.contains(&item.id),
                    sample: item.sample.clone(),
                    name: (item.name != name_of(&item.path)).then(|| item.name.clone()),
                    // (These two are kept by the app: `App::media_list`.)
                    to_library: None,
                    copied_from: None,
                });
            }
        }
        list
    }

    /// Reads the file's words. A file from before media settings is a plain list of files. The
    /// error, for the log, says why it isn't a media list.
    pub fn from_json(text: &str) -> Result<List, String> {
        if let Ok(paths) = serde_json::from_str::<Vec<PathBuf>>(text) {
            let entries = paths
                .into_iter()
                .map(|path| Entry {
                    id: sp_model::Uuid::new_v4(),
                    path,
                    fit: filled(),
                    fit_by_shape: None,
                    looping: true,
                    video: Default::default(),
                    followed: false,
                    sample: None,
                    name: None,
                    to_library: None,
                    copied_from: None,
                })
                .collect();
            return Ok(List { entries, ..List::default() });
        }
        serde_json::from_str(text)
            .map(|list: List| list.named_usually(crate::convert::plain))
            .map_err(|e| e.to_string())
    }

    /// Its files by the names `usual` gives them. On Windows 1.0.2 and before kept a file added by a
    /// command by a longer name than one added in the window: the same file was two to the bin and its
    /// playlists.
    fn named_usually(mut self, usual: impl Fn(&Path) -> PathBuf) -> List {
        for entry in &mut self.entries {
            entry.path = usual(&entry.path);
            if let Some(from) = &mut entry.copied_from {
                from.path = usual(&from.path);
            }
        }
        for playlist in &mut self.playlists {
            let mut seen = HashSet::new();
            playlist.files = playlist.files.iter().map(|file| usual(file)).collect();
            playlist.files.retain(|file| seen.insert(file.clone()));
            playlist.folder = playlist.folder.as_deref().map(&usual);
            for own in &mut playlist.own {
                own.file = usual(&own.file);
            }
        }
        self
    }
}

/// The media bin as it was when the app last closed; and a file there that couldn't be read,
/// kept aside (`whole_file`).
pub fn load_list() -> (List, Option<crate::whole_file::Unread>) {
    list_file().map_or_else(|| (List::default(), None), |path| load_list_from(&path))
}

/// The files the media bin's list names, for a start that needs them before it has the bin. A
/// list that can't be read names none here, and is left as it is for [`load_list`] to tell of.
pub fn listed() -> Vec<PathBuf> {
    let text =
        list_file().and_then(|path| crate::whole_file::read_text_most(&path, crate::whole_file::LARGEST_OWN).ok());
    let list = text.and_then(|text| List::from_json(&text).ok()).unwrap_or_default();
    list.entries.into_iter().map(|entry| entry.path).collect()
}

fn load_list_from(path: &Path) -> (List, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::MediaList, List::from_json)
}

/// The media bin's file and what goes in it, for the library's writer to write (`writer`), so
/// the bin is as it was at the next start.
pub fn list_to_save(list: &List) -> Result<crate::writer::Save, String> {
    let path = list_file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(list_to_save_at(path, list))
}

fn list_to_save_at(path: PathBuf, list: &List) -> crate::writer::Save {
    let text = serde_json::to_string_pretty(list).unwrap_or_default();
    let mut save =
        crate::writer::Save::new(path, crate::writer::Kind::MediaList, crate::writer::Guard::Any, move || {
            text.into_bytes()
        });
    save.make_folder = true;
    save
}

/// Whether an item was last saved by 1.0.1 or before with the scaling every item had, and hasn't had
/// one decided or chosen since (`settled`: 1.0.1 leaves out what it doesn't know as it saves).
pub fn from_before(entry: &Entry, settled: &HashSet<sp_model::Uuid>) -> bool {
    entry.fit_by_shape.is_none() && entry.fit == filled() && is_video(&entry.path) && !settled.contains(&entry.id)
}

/// Whether a video is upright as it is shown and all of it was on the screens with 1.0.1 and before, which
/// drew a video as it is stored, whatever its file says of turning it: one filmed upright was squashed on
/// Windows and Linux, and lay on its side on a Mac.
/// One stored upright too was cropped there as here, and could be fitted: it keeps what it has.
/// `None` for an upright one whose stored size isn't known: it can't be said yet.
pub fn squashed_upright(shown: (u32, u32), stored: Option<(u32, u32)>) -> Option<bool> {
    if shown.1 <= shown.0 {
        return Some(false);
    }
    stored.map(|(width, height)| width >= height)
}

/// The videos whose scaling was decided or chosen, by id. In a file of its own, which 1.0.1 leaves
/// alone, so that going back to it and forward again changes none of them.
fn settled_file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("media-scaling.json"))
}

pub fn load_settled() -> HashSet<sp_model::Uuid> {
    let text = settled_file().and_then(|path| std::fs::read_to_string(path).ok());
    text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// The ids for that file: every video in the list but those still undecided.
pub fn settled_in(list: &List) -> HashSet<sp_model::Uuid> {
    list.entries.iter().filter(|entry| entry.fit_by_shape == Some(false)).map(|entry| entry.id).collect()
}

pub fn settled_to_save(settled: &HashSet<sp_model::Uuid>) -> Option<crate::writer::Save> {
    let text = serde_json::to_string(settled).ok()?;
    let kind = crate::writer::Kind::MediaScaling;
    let mut save =
        crate::writer::Save::new(settled_file()?, kind, crate::writer::Guard::Any, move || text.into_bytes());
    save.make_folder = true;
    Some(save)
}

/// What the window says when the media bin couldn't be written.
pub fn list_not_saved(error: &std::io::Error) -> String {
    crate::whole_file::What::MediaList.not_saved(error)
}

/// The same for which videos' scaling was decided or chosen.
pub fn scaling_not_saved(error: &std::io::Error) -> String {
    let error = crate::notices::write_problem(error);
    crate::i18n::tf("media.scaling_not_saved", "Could not save the videos' scaling: {error}", &[("error", &error)])
}

/// Videos by their names. macOS's own player plays MP4 and MOV; FFmpeg plays the rest (and any
/// MP4 or MOV the system's player can't).
pub(crate) const VIDEOS: [&str; 17] = [
    "mp4", "mov", "m4v", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "m2ts", "mts", "ts", "ogv", "3gp", "vob",
    "divx",
];

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The folder in the library's Media folder that pictures and videos sent from a page (Remote
/// Control) are kept in. Only they are: nothing else the app brings in goes there (song packs,
/// bundles, imported presentations and the samples put theirs in Media itself, where slides and
/// themes may name them), and a picture put on a slide from the bin is copied (`images`), so a
/// file there is the media bin's alone, and deleting its item from the bin deletes the file (see
/// `App::delete_from_bin`). The one exception, a video placed on a slide, a theme, a prop or a
/// stage layout, which is named where it is, keeps its file (`App::placed_somewhere`).
pub const UPLOADS: &str = "Uploads";

/// Where pictures and videos sent from a page are kept ([`UPLOADS`]), if there is a library.
pub fn uploads_folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|data| data.join("Media").join(UPLOADS))
}

/// The files in `uploads` that nothing uses: left by an earlier build, which kept the file of a
/// video it couldn't read, or by a stop between placing a file and adding it. Plain files only,
/// never a link nor a folder.
pub fn left_in(uploads: &Path, used: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(uploads) else { return Vec::new() };
    let mut left: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|path| is_media(path) && !used(path))
        .collect();
    left.sort();
    left
}

/// Whether a bin item's file is one sent from a page: right in `uploads` ([`uploads_folder`]).
pub fn is_sent(path: &Path, uploads: &Path) -> bool {
    path.parent() == Some(uploads)
}

/// [`is_sent`], in this copy's own library.
pub fn sent_here(path: &Path) -> bool {
    uploads_folder().is_some_and(|folder| is_sent(path, &folder))
}

/// True for a file whose name says it is a picture or a video, so it belongs in the media bin
/// and is not a song.
pub fn is_media(path: &Path) -> bool {
    let ext = extension(path);
    PICTURES.contains(&ext.as_str()) || VIDEOS.contains(&ext.as_str())
}

/// True for a picture whose file can say that it is cut short ([`picture_reading::cut_short`]), by its
/// name.
pub fn says_if_cut(path: &Path) -> bool {
    extension(path) == "png"
}

/// True for a video, which plays when it goes on screen.
pub fn is_video(path: &Path) -> bool {
    VIDEOS.contains(&extension(path).as_str())
}

/// How long a video is, in seconds, for its tile; `None` for a picture, or a video whose length
/// can't be read. It reads the file, so it is for the media bin's readers, not the window.
#[track_caller]
pub fn video_length(path: &Path) -> Option<f64> {
    crate::bringing::window_reads("a video's length read");
    is_video(path).then(|| sp_video::length(path)).flatten()
}

/// A video's length as its tile shows it: "0:36", "12:05", or "1:02:09" from an hour on. A
/// video of under a second counts as one.
pub fn length_words(seconds: f64) -> String {
    let all = (seconds.round() as u64).max(1);
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// Why an item the media bin had when the app last closed can't be shown now. It is never taken
/// out of the bin for it: its tile says so, with Locate…. Worked out at each start, never saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// Its file isn't there: gone, or on a drive or share not plugged in or not reachable. It is
    /// looked for again every few seconds, and comes back as soon as it is there.
    Missing,
    /// Its file is there but can't be read: not a picture or video any more, or a video while
    /// FFmpeg isn't on this computer (read again once FFmpeg is ready). Of a video this is what its
    /// tile's picture came to: what is the matter with it, if anything, its check says (`media_check`).
    Unreadable,
    /// A video whose file is still being copied. Only its check says so, and says when it is over.
    Copying,
}

impl Unavailable {
    /// The word on its tile.
    pub fn word(self) -> &'static str {
        match self {
            Unavailable::Missing => t("media.missing", "Missing"),
            Unavailable::Unreadable => t("media.unreadable", "Can't be read"),
            Unavailable::Copying => t("media.copying", "Still being copied"),
        }
    }

    /// What is said when it is asked to go on screen (a click, a slide, `sp`, the phone): it
    /// doesn't, and nothing on the screens changes.
    pub fn refusal(self, name: &str) -> String {
        let name = crate::i18n::quoted(name);
        match self {
            Unavailable::Missing => tf(
                "notices.media.missing_refused",
                "{name} isn't on this computer (on a drive not plugged in, or moved), so it can't be shown. Locate… finds it.",
                &[("name", &name)],
            ),
            Unavailable::Unreadable => tf(
                "notices.media.unreadable_refused",
                "{name} can't be read, so it can't be shown. Locate… chooses another file for it.",
                &[("name", &name)],
            ),
            Unavailable::Copying => tf(
                "notices.video.copying",
                "{name} is still being copied, so it can't be shown yet.",
                &[("name", &name)],
            ),
        }
    }
}

/// How long the media bin waits between looks for the files of items that are missing.
pub const MISSING_LOOK_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// When the bin is next to be gone through for its missing items' files; `None` while none is known to
/// be `missing`. `looked` is when that was last done, and `out` says that that look hasn't answered (a
/// drive or share that keeps it waiting past its time): it is asked about again a second from now, never
/// at once over and over.
pub fn missing_due(
    missing: bool,
    out: bool,
    looked: std::time::Instant,
    now: std::time::Instant,
) -> Option<std::time::Instant> {
    let due = looked + MISSING_LOOK_EVERY;
    missing.then(|| if out { due.max(now + std::time::Duration::from_secs(1)) } else { due })
}

/// The notice for the media bin's items that can't be shown now: how many. Nothing for none.
pub fn unavailable_told(count: usize) -> Option<String> {
    (count > 0).then(|| {
        crate::i18n::tn(
            "notices.media.unavailable",
            count as u64,
            "{n} picture or video in the media bin isn't on this computer or can't be read. It stays in the bin, marked, with Locate… to find it.",
            "{n} pictures or videos in the media bin aren't on this computer or can't be read. They stay in the bin, marked, with Locate… to find them.",
            &[],
        )
    })
}

/// The notice for pictures that came with songs and can't be read, by their names.
pub fn unread_with_songs_told(names: &[String]) -> String {
    crate::i18n::tn(
        "notices.media.unread_with_songs",
        names.len() as u64,
        "Can't be read: {list}. It came with the songs and stays in the media bin, marked, with Locate… to choose another file for it.",
        "Can't be read: {list}. They came with the songs and stay in the media bin, marked, with Locate… to choose other files for them.",
        &[("list", &crate::pro_media::named(names))],
    )
}

/// The notice for the pictures of followed folders that can't be read here, by their names. Nothing for
/// none.
pub fn followed_unread_told(names: &[String]) -> Option<String> {
    (!names.is_empty()).then(|| {
        crate::i18n::tn(
            "notices.media.followed_unread",
            names.len() as u64,
            "{n} picture in a folder a media playlist follows can't be opened on this computer, so it isn't shown: {list}. Save it as a JPEG or PNG to show it.",
            "{n} pictures in folders media playlists follow can't be opened on this computer, so they aren't shown: {list}. Save them as JPEG or PNG to show them.",
            &[("list", &crate::pro_media::named(names))],
        )
    })
}

/// The media playlists' files with one file's path changed to where it is now (an item located):
/// each playlist that names the old path names the new one instead, once, in the same place.
pub fn relocated_in_playlists(playlists: &mut [Playlist], old: &Path, new: &Path) -> bool {
    let mut changed = false;
    for playlist in playlists {
        let had_new = playlist.files.iter().any(|file| file == new);
        if let Some(at) = playlist.files.iter().position(|file| file == old) {
            if had_new {
                playlist.files.remove(at);
                playlist.own.retain(|own| own.file != old);
            } else {
                playlist.files[at] = new.to_owned();
                // What the playlist keeps of the file (off, its time) goes with it.
                for own in playlist.own.iter_mut().filter(|own| own.file == old) {
                    own.file = new.to_owned();
                }
            }
            changed = true;
        }
    }
    changed
}

/// Takes a file whose item is deleted from the media bin out of every media playlist arranged by hand,
/// with what each keeps of it, so that another file of the same name isn't in them by itself. One that
/// follows a folder holds what its folder does. Which it left (by their ids), and the place it had in each.
pub fn leave_playlists(playlists: &mut [Playlist], file: &Path) -> HashMap<Uuid, usize> {
    let mut left = HashMap::new();
    for playlist in playlists.iter_mut().filter(|playlist| playlist.arranged_by_hand()) {
        if let Some(at) = playlist.files.iter().position(|have| have == file) {
            playlist.toggle(file);
            left.insert(playlist.id, at);
        }
    }
    left
}

/// True for a video this computer can't play because FFmpeg isn't here: any video, except on a
/// Mac, where the system's own player plays MP4 and MOV.
pub fn needs_missing_ffmpeg(path: &Path) -> bool {
    let system = cfg!(target_os = "macos") && ["mp4", "mov", "m4v", "3gp"].contains(&extension(path).as_str());
    is_video(path) && !system && !sp_video::ffmpeg_found()
}

/// What a player says is wrong with a video, in the operator's language where the app has the words:
/// the check's own, so that a video told of by both is told of once.
pub(crate) fn player_problem(problem: String) -> String {
    match problem.strip_suffix(sp_video::NO_AV1).and_then(|start| start.strip_suffix(": ")) {
        Some(name) => crate::media_check::Cant::NoDecoder("AV1".to_owned()).said(name),
        None => problem,
    }
}

/// How to get FFmpeg on this system, for the end of a sentence about a video that needs it;
/// while the app is fetching its own (Windows, `ffmpeg_fetch`), that it is.
pub fn ffmpeg_advice() -> String {
    if crate::ffmpeg_fetch::under_way() {
        tf(
            "media.ffmpeg.fetching",
            "SoftPresenter is getting it now ({size}).",
            &[("size", &crate::ffmpeg_fetch::planned_size())],
        )
    } else if cfg!(target_os = "macos") {
        t("media.ffmpeg.mac", "Most MP4 and MOV videos play without it.").to_owned()
    } else if cfg!(windows) {
        t("media.ffmpeg.windows", "Put ffmpeg.exe in the same folder as the program.").to_owned()
    } else {
        t("media.ffmpeg.linux", "Install FFmpeg (for example: sudo apt install ffmpeg).").to_owned()
    }
}

/// The end of the sentence about a video the operator added while FFmpeg was missing, kept to be
/// added once the app has fetched it.
pub fn ffmpeg_advice_kept() -> String {
    tf(
        "media.ffmpeg.fetching_add",
        "SoftPresenter is getting it now ({size}), and puts the video in the media bin once it is ready.",
        &[("size", &crate::ffmpeg_fetch::planned_size())],
    )
}

/// Reads and decodes a picture file for the screens (no larger than [`screen_side`]); for a
/// video, a still from it. The error is a plain sentence for the operator. Never on the window's
/// thread, as none of the readers below (`bringing`).
#[track_caller]
pub fn load_picture(path: &Path) -> Result<Picture, String> {
    read_for_screens(path, &Wanted::default()).map_err(|unread| unread.said)
}

/// Why a picture wasn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    /// The sentence for the operator.
    pub said: String,
    /// Nothing is wrong with it: this computer hadn't the memory just then. It is tried again.
    pub passing: bool,
}

impl From<String> for Unread {
    fn from(said: String) -> Unread {
        Unread { said, passing: false }
    }
}

/// How long after a picture couldn't be read for want of memory it is tried again.
pub const SHORT_LOOK_EVERY: Duration = Duration::from_secs(10);

/// Reads a picture as [`load_picture`] does, before those that aren't for the screens, while it
/// is `wanted`.
#[track_caller]
pub fn read_for_screens(path: &Path, wanted: &Wanted) -> Result<Picture, Unread> {
    crate::bin_pictures::slow_for_a_test("SOFTPRESENTER_SLOW_FULL_PICTURES", path);
    read_picture(path, screen_side(), true, wanted)
}

/// Reads a picture file no larger than `max_side` on its longer side, turned the way the camera
/// held it; for a video, a still from it. On a Mac the picture is decoded straight to that size
/// (a 6000 pixel photo is never held whole), and a smaller one is never enlarged. A large one
/// waits for its turn, `first` before those that aren't (`picture_reading::turn`). One no longer
/// `wanted` is given up, with an error for nobody.
#[track_caller]
pub fn read_picture(path: &Path, max_side: u32, first: bool, wanted: &Wanted) -> Result<Picture, Unread> {
    crate::bringing::window_reads("a picture or a video's still read");
    let bounds = Bounds { first, wanted: wanted.clone(), ..bounds_of(path, uploads_folder().as_deref()) };
    let name = shown_name(path);
    let ext = extension(path);
    let from_system = |frame: Result<sp_video::Frame, String>| {
        let frame = frame?;
        Picture::from_rgba(frame.width, frame.height, frame.rgba)
            .ok_or_else(|| tf("media.picture_empty", "{name}: the picture is empty.", &[("name", &name)]))
    };
    if VIDEOS.contains(&ext.as_str()) {
        picture_reading::read_start(path);
        return from_system(sp_video::still(path, max_side.min(VIDEO_STILL_SIDE))).map_err(Unread::from);
    }
    let system = SYSTEM_PICTURES.contains(&ext.as_str());
    if !system && !OWN_PICTURES.contains(&ext.as_str()) {
        return Err(not_media(path).into());
    }
    // The Mac's system first; the decoders here are the way on other systems, and the way left
    // when the system can't read a file. What it will take is reckoned first.
    if cfg!(target_os = "macos") {
        let read = system_need(path, &bounds).and_then(|needs| {
            if picture_reading::holds_nothing(path) {
                return Err(Refused::Damaged.said(&name));
            }
            picture_reading::read_through(path, wanted).map_err(|refused| refused.said(&name))?;
            // (A Mac makes room for it: nothing is refused for what is free now.)
            let _turn = picture_reading::turn(needs, &bounds);
            if !wanted.still() {
                return Err(Refused::LetGo.said(&name));
            }
            from_system(sp_video::picture(path, max_side))
        });
        if system || read.is_ok() || !wanted.still() {
            return read.map_err(Unread::from);
        }
    } else if system {
        return Err(only_on_a_mac(&name).into());
    }
    decode_here(path, max_side, &bounds)
}

/// An iPhone's own kind of photo and others the computer's system reads, on one where none does.
fn only_on_a_mac(name: &str) -> String {
    tf(
        "media.mac_only",
        "{name}: this kind of picture opens on a Mac only, for now. Save it as a JPEG or PNG and add that.",
        &[("name", name)],
    )
}

/// What is said of a file that is neither a picture nor a video, by its name.
pub fn not_media(path: &Path) -> String {
    tf(
        "media.not_media",
        "{name}: not a picture or video SoftPresenter can open (such as PNG, JPEG, HEIC, TIFF, MP4 or MOV).",
        &[("name", &shown_name(path))],
    )
}

/// Whether a picture that comes with a song may go in the bin: its start says that it is one, and
/// not too large. Quick: it is unpacked later, by the bin's readers.
#[track_caller]
pub fn picture_opens_here(path: &Path) -> bool {
    picture_size(path).is_ok()
}

fn shown_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// What a picture may be: one sent from a page (into `uploads`) no more than a phone makes, since
/// whoever sends it isn't at the computer that would work on it.
fn bounds_of(path: &Path, uploads: Option<&Path>) -> Bounds {
    let sent = uploads.is_some_and(|folder| is_sent(path, folder));
    let pixels = if sent { picture_reading::MOST_SENT } else { picture_reading::MOST_PIXELS };
    Bounds { pixels, ..Bounds::default() }
}

/// Reads a picture with the decoders here (`picture_reading`), scaled to no more than `max_side`
/// and turned as its metadata says.
fn decode_here(path: &Path, max_side: u32, bounds: &Bounds) -> Result<Picture, Unread> {
    picture_reading::decode_file(path, max_side, bounds).map_err(|refused| Unread {
        said: refused.said(&shown_name(path)),
        passing: matches!(refused, Refused::NoMemory { .. }),
    })
}

/// What a Mac's own reader will take for a picture, or why it may not be asked for it.
fn system_need(path: &Path, bounds: &Bounds) -> Result<u64, String> {
    let need = match picture_reading::system_need(path, bounds) {
        // Another kind than those read here: the system says how large it is.
        Err(refused @ (Refused::Unknown | Refused::Damaged)) => {
            systems_own(path, sp_video::picture_size(path)?, refused == Refused::Damaged, bounds)
        }
        // The system reads the file for itself, and may find another size in it than was reckoned with.
        Ok(needs) => {
            let system = sp_video::picture_size(path).ok();
            match system.and_then(|size| picture_reading::sized_otherwise(path, size)) {
                Some(size) => systems_own(path, size, true, bounds).map(|need| need.max(needs)),
                None => Ok(needs),
            }
        }
        refused => refused,
    };
    need.map_err(|refused| refused.said(&shown_name(path)))
}

/// What a Mac's own reader will take for a picture of a kind only it reads, or one `misread` here, by what
/// it says of it itself.
fn systems_own(path: &Path, size: (u32, u32), misread: bool, bounds: &Bounds) -> Result<u64, Refused> {
    let whole = picture_reading::whole_pixel(sp_video::picture_depth(path), misread);
    picture_reading::system_need_for(size, picture_reading::strips_of(path, size), whole, bounds)
}

/// How big a picture is on screen, in pixels, the way up the camera held it: read from the
/// file's start, by the decoders here or, on a Mac, the system. One too large to be shown is an
/// error, which says so.
#[track_caller]
pub fn picture_size(path: &Path) -> Result<(u32, u32), String> {
    crate::bringing::window_reads("a picture measured");
    let name = shown_name(path);
    let bounds = bounds_of(path, uploads_folder().as_deref());
    let refused = match picture_reading::size_of_file(path, &bounds) {
        Ok(size) => return Ok(size),
        Err(refused) => refused,
    };
    if matches!(refused, Refused::TooLarge { .. } | Refused::TooLargeToSend { .. }) || !cfg!(target_os = "macos") {
        return Err(match refused {
            Refused::Unknown if SYSTEM_PICTURES.contains(&extension(path).as_str()) => only_on_a_mac(&name),
            refused => refused.said(&name),
        });
    }
    let size = sp_video::picture_size(path)?;
    systems_own(path, size, refused == Refused::Damaged, &bounds).map_err(|refused| refused.said(&name))?;
    Ok(size)
}

/// Reads a picture file, or a video's still, as the small copy the media bin keeps. True with
/// it when the copy is the whole picture (it was no larger), or a video's still (shown on the
/// screens only until the video's first picture comes), so the screens can show it as it is.
/// One asked for on the screens takes its turn `first`.
#[track_caller]
pub fn read_small(path: &Path, first: bool, wanted: &Wanted) -> Result<(Picture, bool), Unread> {
    let picture = read_picture(path, SMALL_SIDE, first, wanted)?;
    // A video's still is shown on the screens only until its first picture comes, so it counts
    // as whole; a picture smaller than the copy asked for is whole too.
    let whole = is_video(path) || picture.width().max(picture.height()) < SMALL_SIDE;
    Ok((picture, whole))
}

#[cfg(test)]
mod tests {

    use super::*;

    /// The bin is gone through for its missing items once in five seconds while there are any, and never
    /// while there are none, however often the window's loop passes (25 times a second with a mixer on).
    #[test]
    fn the_bin_is_gone_through_for_missing_files_only_when_some_are_and_its_time_has_come() {
        let start = std::time::Instant::now();
        let walks = |missing: bool, out: bool| {
            let mut looked = start;
            let passes = (1..=500).map(|pass| start + std::time::Duration::from_millis(40 * pass));
            passes
                .filter(|now| {
                    let walk = missing_due(missing, out, looked, *now).is_some_and(|due| due <= *now);
                    if walk {
                        looked = *now;
                    }
                    walk
                })
                .count()
        };
        assert_eq!(walks(false, false), 0, "none missing: 20 seconds, 500 passes");
        assert_eq!(walks(true, false), 4);
        assert_eq!(walks(true, true), 0, "a look that hasn't answered isn't begun again");
    }

    /// Files sent from pages that nothing uses are found, and nothing else is: no other kind of
    /// file, no folder, and no link, which would name a file somewhere else.
    #[test]
    fn files_left_in_uploads_are_found() {
        let folder = crate::test_folder::folder().join(format!("sp-left-{}", Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("Folder.mp4")).expect("a folder");
        for name in ["Broken.mp4", "Used.mp4", "Notes.txt"] {
            std::fs::write(folder.join(name), b"x").expect("a file");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("Notes.txt"), folder.join("Link.mp4")).expect("a link");
        let left = left_in(&folder, |path| path.ends_with("Used.mp4"));
        assert_eq!(left, [folder.join("Broken.mp4")]);
        assert!(left_in(&folder.join("Nowhere"), |_| false).is_empty());
        std::fs::remove_dir_all(&folder).expect("cleared");
    }

    #[test]
    fn picture_countdown_uses_the_playlists_time_or_its_own_show_for() {
        let path = Path::new("notices.png");
        let mut playlist = Playlist {
            files: vec![path.to_owned(), PathBuf::from("welcome.png")],
            seconds: Some(14),
            ..Playlist::new("Notices".to_owned())
        };
        let start = Instant::now();
        let now = start + Duration::from_millis(2250);
        let seconds_left = |playlist: &Playlist| {
            Countdown::picture(start, playlist.picture_seconds(path)).reading(now).map(|(seconds, _)| seconds)
        };
        assert_eq!(seconds_left(&playlist), Some(12));
        assert!(playlist.set_own_seconds(path, Some(5)));
        assert_eq!(seconds_left(&playlist), Some(3));
    }

    #[test]
    fn video_countdown_uses_the_earlier_of_show_for_and_the_end() {
        let now = Instant::now();
        let played = Duration::from_secs(3);
        let left = |show_for, to_end| {
            Countdown::video(now, played, show_for, to_end)?.reading(now).map(|(seconds, _)| seconds)
        };
        assert_eq!(left(Some(8), Some(10.5)), Some(5));
        assert_eq!(left(Some(20), Some(10.5)), Some(11));
        assert_eq!(left(None, Some(10.5)), Some(11));
        assert_eq!(left(None, None), None);
    }

    #[test]
    fn countdown_wakes_at_the_next_whole_second() {
        let start = Instant::now();
        let countdown = Countdown::picture(start, 12);
        let first = start + Duration::from_secs(1);
        let second = start + Duration::from_secs(2);
        assert_eq!(countdown.reading(start), Some((12, first)));
        assert_eq!(countdown.reading(first - Duration::from_millis(1)), Some((12, first)));
        assert_eq!(countdown.reading(first), Some((11, second)));
        assert_eq!(countdown.reading(countdown.0), None);
    }

    #[test]
    fn old_media_settings_load_and_new_video_points_round_trip() {
        use sp_model::{VideoEnd, VideoSettings};
        let mut list = List::from_json(r#"{"entries":[{"path":"video.mp4","looping":false}]}"#).unwrap();
        assert!(!list.entries[0].looping);
        assert_eq!(list.entries[0].video, VideoSettings::default());
        let points = VideoSettings { end_action: Some(VideoEnd::Next), starts_at: Some(1.5), ends_at: Some(9.25) };
        list.entries[0].video = points;
        let text = serde_json::to_string(&list).unwrap();
        assert!(text.contains(r#""end_action":"next""#));
        assert_eq!(List::from_json(&text).unwrap().entries[0].video, points);
    }

    /// A level kept with a video by a list from before there was one level for all video is
    /// passed over: the list loads with the video's other settings, and is saved without it.
    #[test]
    fn a_level_kept_with_a_video_before_is_passed_over() {
        use sp_model::{VideoEnd, VideoSettings};
        let old =
            r#"{"entries":[{"path":"video.mp4","looping":false,"end_action":"clear","starts_at":2.0,"volume":43}]}"#;
        let list = List::from_json(old).unwrap();
        assert_eq!(
            list.entries[0].video,
            VideoSettings { end_action: Some(VideoEnd::Clear), starts_at: Some(2.0), ends_at: None }
        );
        assert!(!serde_json::to_string(&list).unwrap().contains("volume"));
    }

    #[test]
    fn a_round_of_videos_that_wont_play_stops_until_one_of_them_has_changed() {
        let mut round = FailedRound::default();
        assert_eq!(round.done(true, 3), AfterItem::GoesOn);
        assert_eq!(round.done(true, 3), AfterItem::GoesOn);
        assert_eq!(round.done(false, 3), AfterItem::GoesOn, "one that plays: counted anew");
        assert_eq!(round.done(true, 2), AfterItem::GoesOn);
        assert_eq!(round.done(true, 2), AfterItem::Stops);
        assert_eq!(round.done(true, 2), AfterItem::Stopped, "said once");
        let file =
            |name: &str, size| (PathBuf::from(name), Some(crate::outside::Stamp::new(SystemTime::UNIX_EPOCH, size)));
        round.found(vec![file("a.mp4", 1), file("b.mp4", 1)]);
        round.found(vec![file("a.mp4", 1), file("b.mp4", 1)]);
        assert!(round.has_stopped(), "nothing has changed");
        assert_eq!(round.found(vec![file("a.mp4", 1), file("b.mp4", 2)]), [PathBuf::from("b.mp4")]);
        assert_eq!(round.done(true, 2), AfterItem::GoesOn, "one was put in place of another: it is tried");
        assert_eq!(round.done(true, 2), AfterItem::Stops);
        round.found(vec![file("a.mp4", 1), file("c.mp4", 2)]);
        assert!(!round.has_stopped(), "another file, as many as before");
    }

    /// A drive that doesn't answer has one look waiting for it, however many items that play come in
    /// between and however often a playlist is started; and what it answers in the end says nothing of
    /// the playlist started since.
    #[test]
    fn a_drive_that_doesnt_answer_has_one_look_waiting_for_it() {
        use std::sync::{Arc, Mutex, mpsc::channel};
        let (let_go, held) = channel::<()>();
        let held = Arc::new(Mutex::new(held));
        let asked = std::cell::Cell::new(0);
        let mut round = FailedRound::default();
        let look = |round: &mut FailedRound, file: &str| {
            let held = held.clone();
            let files = || {
                asked.set(asked.get() + 1);
                vec![PathBuf::from(file)]
            };
            // Each file takes until it is let go, or the test is over (a minute at most).
            let stamp = move |_: &Path| {
                let _ = held.lock().ok()?.recv_timeout(Duration::from_secs(60));
                Some(crate::outside::Stamp::new(SystemTime::UNIX_EPOCH, 1))
            };
            round.look_with(files, stamp).1
        };
        look(&mut round, "a.mp4");
        assert_eq!(round.done(true, 3), AfterItem::GoesOn);
        assert_eq!(round.done(false, 3), AfterItem::GoesOn, "one that plays");
        look(&mut round, "a.mp4");
        assert_eq!(asked.get(), 1, "the look under way is waited for");
        round.start_over();
        look(&mut round, "b.mp4");
        assert_eq!(asked.get(), 1, "for another playlist too");
        assert!(!round.has_stopped() && round.would_go_on(2), "counted anew");

        let_go.send(()).expect("the look under way");
        let began = Instant::now();
        while asked.get() == 1 {
            assert!(began.elapsed() < Duration::from_secs(60), "the look never ended");
            std::thread::sleep(Duration::from_millis(10));
            assert_eq!(look(&mut round, "b.mp4"), Vec::<PathBuf>::new());
        }
        assert!(round.files.is_empty(), "nothing was taken from the other playlist's");
        assert_eq!(asked.get(), 2, "once it has ended, the next is made");
    }

    /// A playlist goes on from a video that ended at once, and from one that won't play (never
    /// gave a picture in time, or can't play) only once it has been up as long as a picture;
    /// never from one still playing or still within its wait, and never from the only item,
    /// which loops.
    #[test]
    fn a_playlist_goes_on_from_a_video_that_ends_never_starts_or_cant_play() {
        assert!(video_done(true, true, false, false, false), "played to its end");
        assert!(!video_done(true, false, false, true, false), "won't play, but not up a picture's time yet");
        assert!(video_done(true, false, false, true, true), "won't play, and up a picture's time");
        assert!(!video_done(true, false, false, false, true), "playing, or still within its wait");
        assert!(!video_done(false, true, true, true, true), "alone, it loops");
        // A time of its own: it gives way then, or at its end if that comes first.
        assert!(video_done(true, false, true, false, false), "its time is up before its end");
        assert!(video_done(true, true, false, false, false), "its end comes before its time");
        assert!(!video_done(false, false, true, false, false), "alone, it loops past its time");
        // Its time is the time it is seen playing: none before its first picture or while it is
        // paused or alone, and it starts again with Start Over.
        let (start, second) = (Instant::now(), Duration::from_secs(1));
        let mut time = VideoTime::default();
        assert_eq!(time.look(start, false), Duration::ZERO, "opening");
        assert_eq!(time.look(start + 4 * second, false), Duration::ZERO, "four seconds to open count for nothing");
        assert_eq!(time.look(start + 5 * second, true), Duration::ZERO, "its first picture: counted from here");
        assert_eq!(time.look(start + 7 * second, true), 2 * second);
        assert_eq!(time.look(start + 8 * second, false), 2 * second, "found paused: only what it was seen playing");
        assert_eq!(time.look(start + 60 * second, false), 2 * second, "paused, it has no more");
        assert_eq!(time.look(start + 61 * second, true), 2 * second, "playing again from here");
        assert_eq!(time.look(start + 62 * second, true), 3 * second);
        time.start_over();
        assert_eq!(time.look(start + 63 * second, true), Duration::ZERO, "started over");
        assert_eq!(time.look(start + 64 * second, true), second);
        let (five, six) = (Duration::from_secs(5), Duration::from_secs(6));
        assert!(!video_timed(five - Duration::from_millis(1), Some(5)) && video_timed(five, Some(5)));
        assert!(video_timed(six, Some(5)) && !video_timed(Duration::from_secs(3600), None), "none: to its end");
    }

    fn temp(name: &str) -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("softpresenter-media-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn write_png(path: &Path, width: u32, height: u32) {
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 200, 30, 255])).save(path).unwrap();
    }

    #[test]
    fn a_file_kept_by_two_names_is_one_file_again() {
        let id = Uuid::new_v4();
        let json = serde_json::json!({
            "entries": [{ "path": "long:/m/a.png" }, { "path": "/m/b.png" }],
            "playlists": [{
                "id": id, "name": "Loop", "folder": "long:/m",
                "files": ["/m/a.png", "/m/b.png", "long:/m/a.png"],
                "own": [{ "file": "long:/m/a.png", "seconds": 5 }],
            }],
        });
        let list = List::from_json(&json.to_string()).unwrap().named_usually(|path| {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix("long:").unwrap_or(&text))
        });
        assert_eq!(list.entries[0].path, Path::new("/m/a.png"));
        let playlist = &list.playlists[0];
        assert_eq!(playlist.files, [PathBuf::from("/m/a.png"), "/m/b.png".into()], "in its first place");
        assert_eq!(playlist.folder.as_deref(), Some(Path::new("/m")));
        assert_eq!(playlist.own_seconds(Path::new("/m/a.png")), Some(5));
    }

    /// An item located: each media playlist that named its old file names the new one in the
    /// same place, and one that had both keeps one.
    #[test]
    fn a_file_kept_by_two_names_is_one_file_again() {
        let id = Uuid::new_v4();
        let json = serde_json::json!({
            "entries": [{ "path": "long:/m/a.png" }, { "path": "/m/b.png" }],
            "playlists": [{
                "id": id, "name": "Loop", "folder": "long:/m",
                "files": ["/m/a.png", "/m/b.png", "long:/m/a.png"],
                "own": [{ "file": "long:/m/a.png", "seconds": 5 }],
            }],
        });
        let list = List::from_json(&json.to_string()).unwrap().named_usually(|path| {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix("long:").unwrap_or(&text))
        });
        assert_eq!(list.entries[0].path, Path::new("/m/a.png"));
        let playlist = &list.playlists[0];
        assert_eq!(playlist.files, [PathBuf::from("/m/a.png"), "/m/b.png".into()], "in its first place");
        assert_eq!(playlist.folder.as_deref(), Some(Path::new("/m")));
        assert_eq!(playlist.own_seconds(Path::new("/m/a.png")), Some(5));
    }

    #[test]
    fn an_item_located_is_renamed_in_the_media_playlists_in_its_place() {
        let playlist = |files: &[&str]| Playlist {
            id: sp_model::Uuid::new_v4(),
            name: "Loop".to_owned(),
            files: files.iter().map(PathBuf::from).collect(),
            ..Playlist::new(String::new())
        };
        let (old, new) = (Path::new("/Volumes/USB/Welcome.mp4"), Path::new("/Users/a/Movies/Welcome.mp4"));
        let mut playlists = vec![
            playlist(&["/a.png", "/Volumes/USB/Welcome.mp4", "/b.png"]),
            playlist(&["/a.png"]),
            playlist(&["/Volumes/USB/Welcome.mp4", "/Users/a/Movies/Welcome.mp4"]),
        ];
        assert!(relocated_in_playlists(&mut playlists, old, new));
        let files =
            |at: usize| playlists[at].files.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(files(0), ["/a.png", "/Users/a/Movies/Welcome.mp4", "/b.png"]);
        assert_eq!(files(1), ["/a.png"]);
        assert_eq!(files(2), ["/Users/a/Movies/Welcome.mp4"]);
        assert!(!relocated_in_playlists(&mut playlists, old, new), "nothing more to change");
        // Off, and its time, go with the file to where it is now.
        let mut loop_ = playlist(&["/a.png", "/Volumes/USB/Notice.png"]);
        let (old, new) = (Path::new("/Volumes/USB/Notice.png"), Path::new("/Users/a/Notice.png"));
        assert!(loop_.set_off(old, true) && loop_.set_own_seconds(old, Some(5)));
        let mut playlists = vec![loop_];
        assert!(relocated_in_playlists(&mut playlists, old, new));
        assert!(playlists[0].is_off(new) && playlists[0].own_seconds(new) == Some(5));
        assert_eq!(playlists[0].own.len(), 1);
    }

    /// An item deleted from the bin leaves every playlist arranged by hand, with its settings there, and a
    /// round playing goes on: the same item is shown and the right one is next, wherever the one deleted
    /// was. A playlist that follows a folder keeps its files.
    #[test]
    fn an_item_deleted_from_the_bin_leaves_the_media_playlists_and_the_round_goes_on() {
        let playlist = |files: &[&str], folder: Option<&str>| Playlist {
            files: files.iter().map(PathBuf::from).collect(),
            folder: folder.map(PathBuf::from),
            ..Playlist::new("Loop".to_owned())
        };
        let gone = Path::new("/u/b.png");
        let mut playlists = vec![
            playlist(&["/a.png", "/u/b.png", "/c.png"], None),
            playlist(&["/u/b.png"], None),
            playlist(&["/a.png"], None),
            playlist(&["/u/b.png"], Some("/u")),
        ];
        assert!(playlists[0].set_off(gone, true));
        let left = leave_playlists(&mut playlists, gone);
        assert_eq!(left, HashMap::from([(playlists[0].id, 1), (playlists[1].id, 0)]));
        assert_eq!(playlists[0].files, [PathBuf::from("/a.png"), "/c.png".into()]);
        assert!(playlists[0].own.is_empty() && playlists[1].files.is_empty());
        assert_eq!(playlists[2].files, [PathBuf::from("/a.png")]);
        assert_eq!(playlists[3].files, [gone.to_owned()], "the folder says what is in it");
        // Another file of that name, sent later, is in none of them.
        let bin = ["/a.png", "/c.png", "/u/b.png"].map(|path| sp_model::MediaItem::new(path.to_owned(), path.into()));
        let items = playlist_places(&playlists[0].files, &bin);
        assert_eq!(items, [0, 1]);
        assert!(playlist_places(&playlists[1].files, &bin).is_empty());
        // The last is shown, which was the third: round to the first, and counted. One alone stays up.
        let round = Round { items: &items, all: &items, at: 2, shown: 1 };
        assert!(round.others() && round.counts_toward_round());
        assert_eq!(round.next(), 0);
        assert!(leave_playlists(&mut playlists, Path::new("/c.png")).contains_key(&playlists[0].id));
        let items = playlist_places(&playlists[0].files, &bin);
        assert!(!Round { items: &items, all: &items, at: 0, shown: 0 }.others());
    }

    /// Canva Sync's new video takes the old one's place in each media playlist as an item
    /// located does (`App::canva_finished` calls `relocated_in_playlists`): one switched off
    /// stays off, and isn't switched back on by the sync.
    #[test]
    fn a_canva_syncs_new_video_stays_off_where_the_old_one_was_off() {
        let (old, new) = (Path::new("/Canva/Announcements 1.mp4"), Path::new("/Canva/Announcements 2.mp4"));
        let mut loop_ = Playlist {
            files: vec![PathBuf::from("/m/Welcome.png"), old.to_owned()],
            folder: Some(PathBuf::from("/Canva")),
            ..Playlist::new("Announcements".into())
        };
        assert!(loop_.set_off(old, true));
        let mut playlists = vec![loop_];
        assert!(relocated_in_playlists(&mut playlists, old, new));
        assert_eq!(playlists[0].files, [PathBuf::from("/m/Welcome.png"), new.to_owned()], "in the old one's place");
        assert!(playlists[0].is_off(new), "still off after the sync");
        assert_eq!(playlists[0].files_on().collect::<Vec<_>>(), [Path::new("/m/Welcome.png")]);
    }

    /// A media playlist of three pictures, by name.
    fn three() -> Playlist {
        Playlist {
            files: vec!["/m/a.png".into(), "/m/b.png".into(), "/m/c.png".into()],
            ..Playlist::new("Loop".into())
        }
    }

    #[test]
    fn a_media_playlists_item_is_switched_off_and_on_and_a_picture_given_its_time() {
        let mut playlist = three();
        let (a, b, c) = (Path::new("/m/a.png"), Path::new("/m/b.png"), Path::new("/m/c.png"));
        // As it comes: all on, eight seconds each, and nothing kept of any file.
        assert!(!playlist.is_off(b) && playlist.picture_seconds(b) == PICTURE_SECONDS && playlist.own.is_empty());
        assert_eq!(playlist.files_on().count(), 3);
        // One off: passed over, still listed.
        assert!(playlist.set_off(b, true));
        assert!(!playlist.set_off(b, true), "off already");
        assert_eq!(playlist.files_on().collect::<Vec<_>>(), [a, c]);
        assert_eq!(playlist.files.len(), 3, "it stays in the playlist");
        // A time for the whole playlist, and one picture's own.
        playlist.seconds = Some(5);
        assert!(playlist.set_own_seconds(a, Some(3)));
        assert_eq!((playlist.picture_seconds(a), playlist.picture_seconds(b), playlist.picture_seconds(c)), (3, 5, 5));
        assert!(playlist.set_own_seconds(a, None));
        assert_eq!(playlist.picture_seconds(a), 5);
        // On again: nothing is kept of a file that is as usual.
        assert!(playlist.set_off(b, false));
        assert!(playlist.own.is_empty() && playlist.files_on().count() == 3);
        // Nothing is kept of a file that isn't in it; a time out of range is brought into it.
        assert!(!playlist.set_off(Path::new("/m/other.png"), true) && playlist.own.is_empty());
        assert!(playlist.set_own_seconds(c, Some(0)) && playlist.picture_seconds(c) == 1);
        assert!(playlist.set_own_seconds(c, Some(99_999)) && playlist.picture_seconds(c) == LONGEST_PICTURE);
        // Taken out and put in again, a file is as any file put in is.
        assert!(playlist.set_off(c, true));
        playlist.toggle(c);
        playlist.toggle(c);
        assert!(!playlist.is_off(c) && playlist.own.is_empty());
    }

    /// A video of a media playlist takes a time of its own as a picture does, kept apart from a
    /// picture's (a build from before reads `seconds` as a picture's): the playlist's time for
    /// pictures never applies to it, and without one it plays to its end.
    #[test]
    fn a_video_of_a_media_playlist_is_given_a_time_of_its_own() {
        let (video, picture) = (Path::new("/m/a.mp4"), Path::new("/m/b.png"));
        let mut playlist =
            Playlist { files: vec![video.to_owned(), picture.to_owned()], ..Playlist::new("Loop".into()) };
        playlist.seconds = Some(5);
        assert_eq!(playlist.own_seconds(video), None, "to its end, whatever the pictures' time");
        assert!(playlist.set_own_seconds(video, Some(30)));
        assert!(!playlist.set_own_seconds(video, Some(30)), "nothing changed");
        assert_eq!((playlist.own_seconds(video), playlist.own_seconds(picture)), (Some(30), None));
        assert_eq!(playlist.own, [Own { file: video.to_owned(), off: false, seconds: None, video_seconds: Some(30) }]);
        // A picture's time is its own word, and both are kept with a file switched off.
        assert!(playlist.set_own_seconds(picture, Some(3)) && playlist.set_off(video, true));
        assert_eq!((playlist.own_seconds(video), playlist.own_seconds(picture)), (Some(30), Some(3)));
        assert!(
            playlist.set_off(video, false) && playlist.own_seconds(video) == Some(30),
            "on again, it keeps its time"
        );
        // Out of range is brought into it; taken back, nothing is kept of the video.
        assert!(playlist.set_own_seconds(video, Some(0)) && playlist.own_seconds(video) == Some(1));
        assert!(playlist.set_own_seconds(video, None) && playlist.own_seconds(video).is_none());
        assert_eq!(playlist.own.len(), 1, "only the picture's is left: {:?}", playlist.own);
        // Written and read back; a build from before reads the file and knows no time for it.
        playlist.set_own_seconds(video, Some(30));
        let list = List { playlists: vec![playlist.clone()], ..List::default() };
        let text = serde_json::to_string(&list).unwrap();
        assert!(text.contains(r#""video_seconds":30"#), "{text}");
        assert_eq!(List::from_json(&text), Ok(list));
        #[derive(serde::Deserialize)]
        struct OwnBefore {
            file: PathBuf,
            #[serde(default)]
            off: bool,
            #[serde(default)]
            seconds: Option<u32>,
        }
        let written = serde_json::to_value(&playlist.own).unwrap();
        let before: Vec<OwnBefore> = serde_json::from_value(written).expect("a build from before reads it");
        let of = |path: &Path| before.iter().find(|own| own.file == path).map(|own| (own.off, own.seconds));
        assert_eq!(of(video), Some((false, None)), "the video plays to its end there");
        assert_eq!(of(picture), Some((false, Some(3))));
        // A file from before has no time for a video.
        let old = r#"{"entries":[],"playlists":[{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","name":"Loop","files":["/m/a.mp4"],"own":[{"file":"/m/a.mp4","off":true}]}]}"#;
        let read = List::from_json(old).unwrap();
        assert!(read.playlists[0].is_off(video) && read.playlists[0].own_seconds(video).is_none());
    }

    /// The loop, with the clock in the test's hands: what is on screen `seconds` after the
    /// playlist started, each picture staying its time and giving way as [`Round`] says. The
    /// playlist may be changed between two looks; `shown` and `at` are where the loop is.
    struct Loop {
        bin: Vec<sp_model::MediaItem>,
        at: usize,
        shown: usize,
        up: Duration,
    }

    impl Loop {
        fn start(playlist: &Playlist) -> Loop {
            let bin = bin(&["a.png", "b.png", "c.png"]);
            let shown = playlist_places(&playlist.files_on().cloned().collect::<Vec<_>>(), &bin)[0];
            Loop { bin, at: 0, shown, up: Duration::ZERO }
        }

        /// Lets `time` pass, a tenth of a second at a time, and says each item that went on.
        fn pass(&mut self, playlist: &Playlist, time: Duration) -> Vec<&'static str> {
            let mut went_on = Vec::new();
            let step = Duration::from_millis(100);
            for _ in 0..time.as_millis() / step.as_millis() {
                self.up += step;
                let items = playlist_places(&playlist.files_on().cloned().collect::<Vec<_>>(), &self.bin);
                let all = playlist_places(&playlist.files, &self.bin);
                let round = Round { items: &items, all: &all, at: self.at, shown: self.shown };
                // As the Announcements layer has it: one taken out gives way at once.
                let seconds = playlist.picture_seconds(&self.bin[self.shown].path);
                if !round.listed() || round.picture_done(self.up, seconds) {
                    self.at = round.next();
                    self.shown = items[self.at];
                    self.up = Duration::ZERO;
                    went_on.push(["a", "b", "c"][self.shown]);
                }
            }
            went_on
        }
    }

    #[test]
    fn a_media_playlist_going_round_passes_over_an_item_that_is_off() {
        let mut playlist = three();
        playlist.set_off(Path::new("/m/b.png"), true);
        let mut round = Loop::start(&playlist);
        assert_eq!(round.pass(&playlist, Duration::from_secs(33)), ["c", "a", "c", "a"], "b never goes on");
        // With the first one off, it starts on the second.
        let mut playlist = three();
        playlist.set_off(Path::new("/m/a.png"), true);
        assert_eq!(Loop::start(&playlist).shown, 1);
    }

    #[test]
    fn a_picture_set_to_three_seconds_gives_way_after_three_not_eight() {
        let mut playlist = three();
        playlist.set_own_seconds(Path::new("/m/a.png"), Some(3));
        let mut round = Loop::start(&playlist);
        assert!(round.pass(&playlist, Duration::from_millis(2900)).is_empty(), "not before its three seconds");
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["b"], "at three seconds, not eight");
        // The next has the playlist's time: eight seconds without one, five once it is set.
        assert!(round.pass(&playlist, Duration::from_millis(7900)).is_empty());
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["c"]);
        playlist.seconds = Some(5);
        assert!(round.pass(&playlist, Duration::from_millis(4900)).is_empty());
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["a"]);
    }

    /// A time typed while the picture is up counts from when it went up: a shorter one that is over
    /// already has it give way at once, a longer one has it stay.
    #[test]
    fn a_time_changed_while_the_picture_is_up_counts_from_when_it_went_up() {
        let mut playlist = three();
        playlist.set_own_seconds(Path::new("/m/a.png"), Some(60));
        let mut round = Loop::start(&playlist);
        assert!(round.pass(&playlist, Duration::from_secs(10)).is_empty());
        playlist.set_own_seconds(Path::new("/m/a.png"), Some(5));
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["b"], "from 60 to 5 after 10: at once");
        playlist.set_own_seconds(Path::new("/m/b.png"), Some(5));
        assert!(round.pass(&playlist, Duration::from_secs(4)).is_empty());
        playlist.set_own_seconds(Path::new("/m/b.png"), Some(60));
        assert!(round.pass(&playlist, Duration::from_millis(55_900)).is_empty(), "from 5 to 60: it stays");
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["c"], "60 seconds in all");
    }

    #[test]
    fn an_item_switched_off_while_the_playlist_goes_round_is_passed_over_from_the_next_step() {
        let mut playlist = three();
        let mut round = Loop::start(&playlist);
        // The next one is switched off while the first is up: the step after goes past it.
        round.pass(&playlist, Duration::from_secs(4));
        playlist.set_off(Path::new("/m/b.png"), true);
        assert_eq!(round.pass(&playlist, Duration::from_secs(4)), ["c"]);
        // The one on screen is switched off: it has its time, then the one after it goes on,
        // and it isn't come back to.
        round.pass(&playlist, Duration::from_secs(2));
        playlist.set_off(Path::new("/m/c.png"), true);
        playlist.set_off(Path::new("/m/b.png"), false);
        assert!(round.pass(&playlist, Duration::from_millis(5900)).is_empty(), "it stays for its time");
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["a"]);
        assert_eq!(round.pass(&playlist, Duration::from_secs(16)), ["b", "a"]);
        // The last one left on stays up, with nothing to go on to; switched on again, the
        // others follow it.
        playlist.set_off(Path::new("/m/b.png"), true);
        assert!(round.pass(&playlist, Duration::from_secs(60)).is_empty());
        playlist.set_off(Path::new("/m/b.png"), false);
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["b"]);
        // One taken out of the playlist while it is on screen gives way at once, as before.
        playlist.files.retain(|file| file != Path::new("/m/b.png"));
        assert_eq!(round.pass(&playlist, Duration::from_millis(100)), ["a"]);
    }

    /// A video that won't play counts toward a whole round that wouldn't play only while it is
    /// on: a video that hangs, switched off while it is up in a playlist with a picture, is not
    /// counted, so the playlist goes on to the picture rather than stopping on the video.
    #[test]
    fn a_video_switched_off_while_it_is_up_never_counts_toward_a_round_that_wouldnt_play() {
        let (video, picture) = (Path::new("/m/a.mp4"), Path::new("/m/b.png"));
        let mut playlist =
            Playlist { files: vec![video.to_owned(), picture.to_owned()], ..Playlist::new("Loop".into()) };
        let bin = bin(&["a.mp4", "b.png"]);
        let round_of = |playlist: &Playlist| {
            let items = playlist_places(&playlist.files_on().cloned().collect::<Vec<_>>(), &bin);
            (items, playlist_places(&playlist.files, &bin))
        };
        let (items, all) = round_of(&playlist);
        let on = Round { items: &items, all: &all, at: 0, shown: 0 };
        assert!(on.counts_toward_round() && on.others());
        playlist.set_off(video, true);
        let (items, all) = round_of(&playlist);
        let off = Round { items: &items, all: &all, at: 0, shown: 0 };
        assert_eq!(items, [1], "the picture alone is on");
        assert!(!off.counts_toward_round(), "the video switched off is out of the round");
        assert!(off.others() && items[off.next()] == 1, "it goes on to the picture");
        // Taken out of the playlist while it is up, it isn't counted either.
        let (items, all) = (vec![1], vec![1]);
        assert!(!Round { items: &items, all: &all, at: 0, shown: 0 }.counts_toward_round());
    }

    /// `media.json`'s playlist as the builds before a playlist's items could be switched off
    /// read it (0.9.0-dev.32, and the church's test build of 0.9.0-dev.33): copied from them.
    #[derive(Debug, serde::Deserialize)]
    struct PlaylistBefore {
        #[allow(dead_code)]
        id: sp_model::Uuid,
        name: String,
        files: Vec<PathBuf>,
        #[serde(default)]
        folder: Option<PathBuf>,
        #[serde(default)]
        sample: bool,
    }

    #[derive(Debug, serde::Deserialize)]
    struct ListBefore {
        #[allow(dead_code)]
        entries: Vec<Entry>,
        #[serde(default)]
        playlists: Vec<PlaylistBefore>,
    }

    #[test]
    fn a_build_from_before_reads_a_playlist_with_items_off_and_times_and_the_new_one_reads_its() {
        let mut playlist = three();
        // Left as it was, a playlist is written exactly as before: none of the new words.
        let plain = serde_json::to_string(&List { playlists: vec![playlist.clone()], ..List::default() }).unwrap();
        assert!(!plain.contains("seconds") && !plain.contains("own") && !plain.contains("off"), "{plain}");
        assert!(!plain.contains("announce"), "{plain}");
        playlist.seconds = Some(5);
        playlist.announce = true;
        playlist.set_off(Path::new("/m/b.png"), true);
        playlist.set_own_seconds(Path::new("/m/c.png"), Some(3));
        let list = List { playlists: vec![playlist.clone()], ..List::default() };
        let text = serde_json::to_string(&list).unwrap();
        assert!(text.contains(r#""seconds":5"#) && text.contains(r#""off":true"#), "{text}");
        assert!(text.contains(r#""announce":true"#), "{text}");
        // This build reads back all of it.
        assert_eq!(List::from_json(&text), Ok(list));
        // An older build reads the file, with every item in the playlist, and takes no notice
        // of what it doesn't know.
        let before: ListBefore = serde_json::from_str(&text).expect("an older build reads the file");
        assert_eq!(before.playlists.len(), 1);
        assert_eq!((before.playlists[0].name.as_str(), &before.playlists[0].files), ("Loop", &playlist.files));
        assert!(before.playlists[0].folder.is_none() && !before.playlists[0].sample);
        // And a file an older build wrote reads as a playlist with everything on, for 8 seconds.
        let old = r#"{"entries":[],"playlists":[{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","name":"Loop","files":["/m/a.png"]}]}"#;
        let read = List::from_json(old).unwrap();
        assert!(read.playlists[0].own.is_empty() && read.playlists[0].seconds.is_none());
        assert!(!read.playlists[0].announce, "its clicks go behind the words, as before");
        assert_eq!(read.playlists[0].picture_seconds(Path::new("/m/a.png")), PICTURE_SECONDS);
    }

    #[test]
    fn a_media_item_that_cant_be_shown_says_why_and_what_finds_it() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(Unavailable::Missing.word(), "Missing");
            assert_eq!(Unavailable::Unreadable.word(), "Can't be read");
            assert_eq!(
                Unavailable::Missing.refusal("Welcome.mp4"),
                "\u{201c}Welcome.mp4\u{201d} isn't on this computer (on a drive not plugged in, or moved), so it can't be shown. Locate… finds it."
            );
            assert_eq!(unavailable_told(0), None);
            assert!(
                unavailable_told(1).is_some_and(|told| told.starts_with("1 picture or video in the media bin isn't"))
            );
            assert!(
                unavailable_told(3)
                    .is_some_and(|told| told.starts_with("3 pictures or videos in the media bin aren't"))
            );
        });
    }

    #[test]
    fn a_videos_tile_shows_its_length_in_minutes_and_seconds_and_hours_from_an_hour_on() {
        assert_eq!(length_words(36.4), "0:36");
        assert_eq!(length_words(35.6), "0:36");
        assert_eq!(length_words(0.3), "0:01", "never 0:00");
        assert_eq!(length_words(725.0), "12:05");
        assert_eq!(length_words(3599.4), "59:59");
        assert_eq!(length_words(3599.6), "1:00:00");
        assert_eq!(length_words(3729.0), "1:02:09");
        assert_eq!(video_length(Path::new("Welcome.png")), None, "a picture has none");
    }

    /// The system's player reads a video's length on a Mac (elsewhere ffprobe, if it is there).
    #[cfg(target_os = "macos")]
    #[test]
    fn the_sample_videos_length_is_read_for_its_tile() {
        let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/backgrounds/Drifting Light.mp4");
        let length = video_length(&video).expect("its length");
        assert_eq!(length_words(length), "0:16", "{length}");
    }

    #[test]
    fn a_media_playlist_is_shown_and_played_in_its_own_order_and_dragged_to_another() {
        let bin: Vec<sp_model::MediaItem> = ["/a/one.png", "/a/two.png", "/a/three.png", "/a/four.png"]
            .iter()
            .map(|path| sp_model::MediaItem::new(path.to_string(), PathBuf::from(path)))
            .collect();
        let path = |name: &str| PathBuf::from(format!("/a/{name}.png"));
        // Added three, then one, with a file the bin no longer has between them.
        let files = vec![path("three"), path("gone"), path("one"), path("four")];
        assert_eq!(playlist_places(&files, &bin), [2, 0, 3], "in the order added, not the bin's");
        let shown = vec![path("three"), path("one"), path("four")];
        // Four dragged to the front; three and one dragged after four.
        let moved = moved_files(&files, &shown, &[path("four")], 0);
        assert_eq!(moved, [path("four"), path("three"), path("one"), path("gone")]);
        let moved = moved_files(&files, &shown, &[path("three"), path("one")], 3);
        assert_eq!(moved, [path("four"), path("three"), path("one"), path("gone")]);
        // Let go where it was: nothing moves (but the missing file goes to the end).
        assert_eq!(
            moved_files(&files, &shown, &[path("one")], 1),
            [path("three"), path("one"), path("four"), path("gone")]
        );
    }

    #[test]
    fn all_medias_order_after_a_drag() {
        // The third dragged to the front; the first two dragged to the end.
        assert_eq!(moved_order(4, &[2], 0), [2, 0, 1, 3]);
        assert_eq!(moved_order(4, &[1, 0], 4), [2, 3, 0, 1]);
        // Let go on either side of where it was: nothing moves.
        assert_eq!(moved_order(4, &[1], 1), [0, 1, 2, 3]);
        assert_eq!(moved_order(4, &[1], 2), [0, 1, 2, 3]);
        // One place right is the far side of its neighbour.
        assert_eq!(moved_order(4, &[1], 3), [0, 2, 1, 3]);
        assert_eq!(moved_order(4, &[9], 7), [0, 1, 2, 3], "no such item, and a place past the end");
        assert_eq!(place_after_move(1, &[0, 2, 1, 3]), Some(2));
    }

    #[test]
    fn a_playing_media_playlist_goes_on_from_the_one_on_screen_after_a_change() {
        // Playing bin item 2, the first of [2, 0, 3].
        assert_eq!(next_in_cycle(&[2, 0, 3], 0, 2), 1, "the next as it was");
        // Reordered to [0, 3, 2] while 2 is on screen: round to the first.
        assert_eq!(next_in_cycle(&[0, 3, 2], 0, 2), 0);
        // 2 taken out of [2, 0, 3]: the one that took its place, 0, is next.
        assert_eq!(next_in_cycle(&[0, 3], 0, 2), 0);
        assert_eq!(next_in_cycle(&[], 0, 2), 0);
    }

    /// An item whose copy is gone shows its original again: it keeps its id, its name and its place in the
    /// media playlists, and is looked at for copying as one just added.
    #[test]
    fn an_entry_whose_copy_is_gone_shows_its_original_again() {
        let text = r#"{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","path":"/library/Media/Sky 2.png","looping":true,
            "copied_from":{"path":"/stick/Sky.png","file":{"size":7,"changed":8}}}"#;
        let mut entry: Entry = serde_json::from_str(text).unwrap();
        let mut playlist = Playlist::new("Loop".to_owned());
        playlist.files = vec!["/library/Media/Sky 2.png".into(), "/a/sea.png".into()];
        let (id, file) = (entry.id, Path::new("/stick/Sky.png"));
        entry.shows_again(file, std::slice::from_mut(&mut playlist));
        assert_eq!((entry.id, entry.path.as_path(), entry.name.as_deref()), (id, file, Some("Sky 2.png")));
        assert_eq!(playlist.files, [file, Path::new("/a/sea.png")]);
        assert!(entry.copied_from.is_none());
        assert_eq!(entry.to_library.map(|to_come| to_come.wish), Some(crate::library_copies::Wish::DriveNotKnown));
    }

    #[test]
    fn a_media_list_that_cant_be_read_is_kept_aside_and_never_saved_over() {
        let mut list = List::default();
        list.entries.push(Entry {
            id: sp_model::Uuid::new_v4(),
            path: "/media/Sky.png".into(),
            fit: sp_model::ImageFit::Fill,
            fit_by_shape: None,
            looping: true,
            video: Default::default(),
            followed: false,
            sample: None,
            name: None,
            to_library: None,
            copied_from: None,
        });
        list.playlists.push(Playlist::new("Loop".to_owned()));
        let good = serde_json::to_string_pretty(&list).unwrap();
        crate::whole_file::tests::check_loader(
            "media.json",
            crate::whole_file::What::MediaList,
            good.as_bytes(),
            |path| load_list_from(path).1,
            |path| {
                let writer = crate::writer::Writer::start(|| {});
                writer.write(list_to_save_at(path.to_owned(), &List::default()));
                writer.drain();
            },
        );
    }

    #[test]
    fn a_media_playlist_wants_its_next_ndi_source_ahead_at_full_quality() {
        let source = "PC (Lectern)";
        let bin = [
            sp_model::MediaItem::new("Welcome".into(), "Welcome.png".into()),
            sp_model::MediaItem::new("Off".into(), "Off.png".into()),
            sp_model::MediaItem::ndi(
                Uuid::new_v4(),
                "Lectern".into(),
                sp_model::NdiMedia { source: Some(source.into()), ..Default::default() },
            ),
        ];
        let mut wanted = Vec::new();
        let round = Round { items: &[0, 2], all: &[0, 1, 2], at: 0, shown: 0 };
        crate::ndi_in::want_media(round.next_item(&bin).and_then(sp_model::MediaItem::ndi_source), &mut wanted);
        assert_eq!(wanted, [(source.to_owned(), false)]);
        assert!(Round { items: &[0], ..round }.next_item(&bin).is_none());
    }

    #[test]
    fn a_bad_ndi_entry_leaves_the_rest_of_the_media_list_readable() {
        let id = Uuid::new_v4();
        let last = Uuid::new_v4();
        let file = Uuid::new_v4();
        let playlist = Playlist::new("Loop".to_owned());
        let json = serde_json::json!({
            "entries": [{"id": file, "path": "Sky.png"}],
            "ndi": [
                {"id": id, "source": "PC (Lectern)"},
                {"id": "bad", "position": 1, "source": "PC (Bad)"},
                {"id": last, "position": 2, "source": "PC (Wide)"}
            ],
            "playlists": [playlist]
        });
        let list = List::from_json(&json.to_string()).unwrap();
        assert_eq!(list.entries[0].id, file);
        assert_eq!(list.playlists, [playlist]);
        assert_eq!(list.ndi.iter().map(|entry| (entry.id, entry.position)).collect::<Vec<_>>(), [(id, 0), (last, 2)]);
    }

    #[test]
    fn ndi_media_sound_defaults_on_and_a_saved_mute_survives_a_reload() {
        let id = Uuid::new_v4();
        let text = serde_json::json!({"entries": [], "ndi": [{"id": id, "source": "PC (Lectern)"}]}).to_string();
        let mut old = List::from_json(&text).unwrap();
        assert!(!sp_model::NdiMedia::default().muted);
        assert!(!old.ndi[0].settings.muted);
        old.ndi[0].settings.muted = true;
        let saved = List::from_json(&serde_json::to_string(&old).unwrap()).unwrap();
        assert!(saved.ndi[0].settings.muted);
    }

    /// A new AirPlay tile is shown whole, but one in the list already is shown as it was saved.
    #[test]
    fn a_saved_airplay_tile_keeps_its_fit() {
        use sp_model::ImageFit::{Fill, Fit, Stretch};
        for fit in [Fill, Fit, Stretch] {
            let settings = sp_model::NdiMedia { source: Some(sp_model::AIRPLAY_SOURCE.to_owned()), muted: false };
            let new = sp_model::MediaItem::ndi(Uuid::new_v4(), "AirPlay".into(), settings);
            assert_eq!(new.fit, Fit);
            let list = List::from_bin(&[new.with_fit(fit)], Vec::new(), &HashSet::new());
            let loaded = List::from_json(&serde_json::to_string(&list).unwrap()).unwrap();
            assert_eq!(loaded.ndi[0].clone().item().fit, fit);
        }
    }

    #[test]
    fn two_ndi_media_items_round_trip_and_an_older_reader_skips_them() {
        #[derive(serde::Deserialize)]
        struct OlderList {
            entries: Vec<Entry>,
            playlists: Vec<Playlist>,
        }

        let mut show = sp_engine::Show::new(Vec::new());
        let mut pictures = Playlist::new("Loop".into());
        for (source, short) in [("PC (Lectern)", "Lectern"), ("PC (Wide)", "Wide")] {
            let id = Uuid::new_v4();
            let at = show.add_media(sp_model::MediaItem::ndi(id, "NDI Source".into(), sp_model::NdiMedia::default()));
            show.set_media_ndi_source(at, source.into(), short.into());
            pictures.toggle(&show.media()[at].path);
        }
        show.add_media(sp_model::MediaItem::new("Sky.png".into(), "Sky.png".into()));
        let list = List::from_bin(show.media(), vec![pictures], &HashSet::new());
        let text = serde_json::to_string(&list).unwrap();
        let loaded = List::from_json(&text).unwrap();
        assert_eq!(loaded, list);
        let items: Vec<_> = loaded.ndi.into_iter().map(NdiEntry::item).collect();
        assert_eq!(items.as_slice(), &show.media()[..2]);
        assert!(items.iter().all(|item| item.ndi.as_ref().is_some_and(|ndi| !ndi.muted)));
        assert_eq!(playlist_places(&loaded.playlists[0].files, &items), [0, 1]);

        let old: OlderList = serde_json::from_str(&text).unwrap();
        assert_eq!(old.entries, list.entries);
        assert_eq!(old.playlists, list.playlists);
        let files = [sp_model::MediaItem::new("Sky.png".into(), old.entries[0].path.clone())];
        assert!(playlist_places(&old.playlists[0].files, &files).is_empty());
    }

    #[test]
    fn an_old_media_list_still_loads_and_a_new_one_keeps_settings_and_playlists() {
        let old = List::from_json(r#"["/a/sky.png", "/a/loop.mp4"]"#).unwrap();
        assert_eq!(old.entries.len(), 2);
        assert!(old.entries.iter().all(|entry| entry.fit == sp_model::ImageFit::Fill && entry.looping));
        let mut backgrounds = Playlist::new(new_playlist_name(&[]));
        backgrounds.toggle(Path::new("/a/sky.png"));
        assert_eq!(new_playlist_name(std::slice::from_ref(&backgrounds)), "New Media Playlist 2");
        let list = List {
            ndi: Vec::new(),
            entries: vec![
                Entry {
                    id: sp_model::Uuid::new_v4(),
                    path: "/a/sky.png".into(),
                    fit: sp_model::ImageFit::Fit,
                    fit_by_shape: None,
                    looping: false,
                    video: Default::default(),
                    followed: false,
                    sample: None,
                    name: Some("Sky.png".to_owned()),
                    to_library: Some(crate::library_copies::ToCome {
                        wish: crate::library_copies::Wish::OnceAllowed,
                        file: Some(crate::bundle::FileMark { size: 7, changed: 8 }),
                    }),
                    copied_from: Some(crate::library_copies::CopiedFrom {
                        path: "/stick/sky.png".into(),
                        file: crate::bundle::FileMark { size: 7, changed: 8 },
                    }),
                },
                Entry {
                    id: sp_model::Uuid::new_v4(),
                    path: "/notices/week.png".into(),
                    fit: sp_model::ImageFit::Fill,
                    fit_by_shape: None,
                    looping: true,
                    video: Default::default(),
                    followed: true,
                    sample: None,
                    name: None,
                    to_library: None,
                    copied_from: None,
                },
            ],
            playlists: vec![backgrounds],
        };
        let text = serde_json::to_string(&list).unwrap();
        assert_eq!(text.matches("followed").count(), 1, "only an item a folder brought in says so");
        assert_eq!(text.matches("to_library").count(), 1, "only one still to be copied into the library says so");
        assert_eq!(text.matches("copied_from").count(), 1, "only a copy says what it was made of");
        assert_eq!(List::from_json(&text), Ok(list));
        // A list saved before items said where they came from: every item was added by hand.
        let before = r#"{"entries":[{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","path":"/a/sky.png","fit":"fill","looping":true}]}"#;
        assert!(List::from_json(before).is_ok_and(|list| !list.entries[0].followed));
        // ...and before the sample backgrounds: no item is a sample, no playlist is theirs.
        let list = List::from_json(before).unwrap();
        assert_eq!((list.entries[0].sample.as_deref(), list.playlists.len()), (None, 0));
        let old_playlist = r#"{"entries":[],"playlists":[{"id":"6f9619ff-8b86-d011-b42d-00c04fc964ff","name":"Loop","files":["/a/sky.png"]}]}"#;
        assert!(List::from_json(old_playlist).is_ok_and(|list| !list.playlists[0].sample));
    }

    /// A new video whose size isn't known yet is saved as that, and read back so; one saved without it, by an
    /// earlier version, has the fit it was saved with, or fills the screen.
    #[test]
    fn a_video_whose_size_is_not_known_yet_is_saved_as_that() {
        let mut show = sp_engine::Show::new(Vec::new());
        for file in ["New.mp4", "Set.mp4", "Sky.png"] {
            show.add_media(sp_model::MediaItem::new(file.into(), file.into()));
        }
        show.set_media_look(1, Some(sp_model::ImageFit::Fill), true);
        let list = List::from_bin(show.media(), Vec::new(), &HashSet::new());
        let text = serde_json::to_string(&list).unwrap();
        let back = List::from_json(&text).unwrap();
        assert_eq!(back, list);
        assert_eq!(
            back.entries.iter().map(|entry| entry.fit_by_shape).collect::<Vec<_>>(),
            [Some(true), Some(false), None]
        );
        let old = List::from_json(r#"{"entries":[{"path":"Old.mp4"}]}"#).unwrap();
        assert_eq!((old.entries[0].fit, old.entries[0].fit_by_shape), (sp_model::ImageFit::Fill, None));
    }

    /// Only a video 1.0.1 left with the usual scaling is looked at again, once: not one whose scaling was
    /// chosen or decided since, also when 1.0.1 has saved the list again and left that out.
    #[test]
    fn a_video_from_before_is_known_from_one_whose_scaling_was_chosen_since() {
        let saved = |text: &str| List::from_json(text).unwrap();
        let old = saved(
            r#"{"entries":[{"path":"Old.mp4","fit":"fill"},{"path":"Fitted.mp4","fit":"fit"},
                {"path":"Stretched.mp4","fit":"stretch"},{"path":"Sky.png","fit":"fill"}]}"#,
        );
        let before = |list: &List, settled: &HashSet<_>| -> Vec<bool> {
            list.entries.iter().map(|entry| from_before(entry, settled)).collect()
        };
        assert_eq!(before(&old, &HashSet::new()), [true, false, false, false]);
        let mut show = sp_engine::Show::new(Vec::new());
        for file in ["Chosen.mp4", "New.mp4"] {
            show.add_media(sp_model::MediaItem::new(file.into(), file.into()));
        }
        show.set_media_look(0, Some(sp_model::ImageFit::Fill), true);
        let list = List::from_bin(show.media(), Vec::new(), &HashSet::new());
        let settled = settled_in(&list);
        assert_eq!(settled, HashSet::from([show.media()[0].id]));
        assert_eq!(before(&list, &HashSet::new()), [false, false], "the list says so itself");
        // As 1.0.1 saves it.
        let mut again = list;
        again.entries.iter_mut().for_each(|entry| entry.fit_by_shape = None);
        assert_eq!(before(&again, &settled), [false, true]);
    }

    #[test]
    fn only_an_upright_video_that_was_squashed_changes() {
        let (upright, lying) = ((1080, 1920), (1920, 1080));
        assert_eq!(squashed_upright(upright, Some(lying)), Some(true), "filmed upright on a phone");
        assert_eq!(squashed_upright(upright, Some(upright)), Some(false), "stored upright: cropped before too");
        assert_eq!(squashed_upright(lying, Some(upright)), Some(false), "lying");
        assert_eq!(squashed_upright(lying, None), Some(false), "lying, however it is stored");
        assert_eq!(squashed_upright(upright, None), None, "not decided until its stored size is known");
    }

    #[test]
    fn which_sample_an_item_is_and_which_playlist_is_theirs_are_saved_and_read_back() {
        let mut theirs = Playlist::new("Sample Backgrounds".to_owned());
        theirs.sample = true;
        theirs.files = vec!["/media/Olive.jpg".into()];
        let sample = Entry {
            id: sp_model::Uuid::new_v4(),
            path: "/media/Chapel.jpg".into(),
            fit: sp_model::ImageFit::Fill,
            fit_by_shape: None,
            looping: true,
            video: Default::default(),
            followed: false,
            sample: Some("Olive.jpg".to_owned()),
            name: None,
            to_library: None,
            copied_from: None,
        };
        let other = Entry { sample: None, path: "/media/Sky.png".into(), ..sample.clone() };
        let list = List {
            entries: vec![sample, other],
            playlists: vec![theirs, Playlist::new("Loop".to_owned())],
            ..List::default()
        };
        let text = serde_json::to_string(&list).unwrap();
        assert_eq!(text.matches("\"sample\"").count(), 2, "only a sample item and their playlist say so");
        let back = List::from_json(&text).unwrap();
        assert_eq!(back, list);
        assert_eq!(back.entries[0].sample.as_deref(), Some("Olive.jpg"), "still that sample under another name");
        assert!(back.playlists[0].sample && !back.playlists[1].sample);
    }

    fn bin(names: &[&str]) -> Vec<sp_model::MediaItem> {
        names.iter().map(|name| sp_model::MediaItem::new((*name).to_owned(), PathBuf::from("/m").join(name))).collect()
    }

    #[test]
    fn a_media_name_drops_its_ending_unless_another_file_has_the_same_name_in_another_format() {
        let samples = bin(&["Evening Hills.jpg", "Drifting Light.mp4", "Still.jpg"]);
        assert_eq!(label("Evening Hills.jpg", &samples), "Evening Hills");
        assert_eq!(label("Drifting Light.mp4", &samples), "Drifting Light");
        assert_eq!(label("Countdown.mp4", &[]), "Countdown", "a playlist row's name, its file not in the bin");
        assert_eq!(label("No ending", &samples), "No ending");
        assert_eq!(label("Version 1.2 final.png", &samples), "Version 1.2 final");
        // The same name in two formats, whatever the case: both keep their endings.
        let pair = bin(&["Logo.png", "LOGO.jpg", "Sky.png"]);
        assert_eq!(label("Logo.png", &pair), "Logo.png");
        assert_eq!(label("LOGO.jpg", &pair), "LOGO.jpg");
        assert_eq!(label("Sky.png", &pair), "Sky");
        let video = bin(&["Welcome.png", "Welcome.mp4"]);
        assert_eq!(label("Welcome.png", &video), "Welcome.png");
        assert_eq!(label("Welcome.mp4", &video), "Welcome.mp4");
    }

    #[test]
    fn a_name_too_long_ends_in_an_ellipsis_and_one_that_fits_is_left_alone() {
        let ten = |text: &str| text.chars().count() <= 10;
        assert_eq!(ellipsize("Olive", ten), "Olive");
        assert_eq!(ellipsize("Room Out of Focus", ten), "Room Out\u{2026}");
        assert_eq!(ellipsize("Evening Hills.jpg", ten), "Evening H\u{2026}");
        assert_eq!(ellipsize("abcdefghijkl", |text| text.chars().count() <= 1), "\u{2026}");
    }

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds)
    }

    #[test]
    fn a_followed_folder_brings_files_in_reads_changed_ones_again_and_takes_gone_ones_out() {
        let (notices, hand) = (Uuid::new_v4(), Uuid::new_v4());
        let folder = PathBuf::from("/notices");
        let file = |name: &str| folder.join(name);
        let mut followed = Playlist::new("Notices".to_owned());
        followed.id = notices;
        followed.folder = Some(folder.clone());
        followed.files = vec![file("a.png"), file("b.png"), file("c.png"), file("d.png")];
        let mut by_hand = Playlist::new("Backgrounds".to_owned());
        by_hand.id = hand;
        by_hand.files = vec![file("c.png")];
        let playlists = [followed, by_hand];
        // In the bin: a and b, c and d came with the folder; e was added by hand from it.
        let ids: Vec<Uuid> = (0..5).map(|_| Uuid::new_v4()).collect();
        let bin: Vec<(Uuid, PathBuf)> = ["a.png", "b.png", "c.png", "d.png", "e.png"]
            .iter()
            .zip(&ids)
            .map(|(name, id)| (*id, file(name)))
            .collect();
        let brought: HashSet<Uuid> = ids[..4].iter().copied().collect();
        let mut notes = FolderNotes::default();
        for (_, path) in &bin {
            notes.seen.insert(path.clone(), at(1));
        }
        notes.refused.insert(file("broken.png"), at(1));
        notes.refused.insert(file("gone.png"), at(1));
        // Now the folder has a (written over), b, a new file f, and broken.png as it was. c, d and
        // e have gone: c is still in another playlist, d nothing uses, e was added by hand.
        let listing: Vec<(PathBuf, SystemTime)> =
            vec![(file("a.png"), at(2)), (file("b.png"), at(1)), (file("broken.png"), at(1)), (file("f.png"), at(2))];
        let listings = vec![(notices, folder.clone(), Some(listing.clone()))];
        let changes = notes.look(&listings, &bin, &playlists, &brought, &HashSet::new());
        assert_eq!(changes.read_new, vec![(file("f.png"), at(2))]);
        assert_eq!(changes.read_again, vec![ids[0]]);
        assert_eq!(changes.playlists, vec![(notices, listing.iter().map(|(path, _)| path.clone()).collect())]);
        assert_eq!(changes.leave, vec![ids[3]], "only d leaves the bin");
        assert!(notes.refused.contains_key(&file("broken.png")) && !notes.refused.contains_key(&file("gone.png")));
        assert!(!notes.seen.contains_key(&file("d.png")) && notes.seen[&file("a.png")] == at(2));
        // Used on a slide (or on screen), d stays too.
        let used: HashSet<Uuid> = [ids[3]].into();
        let mut again = FolderNotes::default();
        assert!(again.look(&listings, &bin, &playlists, &brought, &used).leave.is_empty());
        // A file being read isn't asked for twice.
        notes.coming.insert(Uuid::new_v4(), (file("f.png"), at(2)));
        assert!(notes.look(&listings, &bin, &playlists, &brought, &HashSet::new()).read_new.is_empty());
    }

    #[test]
    fn a_picture_there_is_no_memory_for_isnt_waited_for_in_a_followed_folder() {
        let mut playlist = Playlist::new("Notices".to_owned());
        playlist.files = vec![PathBuf::from("/notices/large.png")];
        let (id, mut notes) = (Uuid::new_v4(), FolderNotes::default());
        notes.coming.insert(id, (playlist.files[0].clone(), SystemTime::UNIX_EPOCH));
        assert!(notes.brings_soon(&playlist), "being read");
        notes.short.insert(id);
        assert!(!notes.brings_soon(&playlist), "refused for now");
    }

    /// The pictures of a followed folder this computer can't read are named, those only a folder that is
    /// followed lists, once they have had time to be copied whole.
    #[test]
    fn a_followed_folders_pictures_that_cant_be_read_are_named_once_they_are_whole() {
        let folder = PathBuf::from("/hall");
        let file = |name: &str| folder.join(name);
        let mut hall = Playlist::new("Hall".to_owned());
        hall.folder = Some(folder.clone());
        hall.files = ["IMG_2.heic", "IMG_10.heic", "Good.png", "New.heic", "Film.mp4"].map(file).to_vec();
        let mut by_hand = Playlist::new("Before".to_owned());
        by_hand.files = vec![PathBuf::from("/before/Old.heic")];
        let mut notes = FolderNotes::default();
        for path in [file("IMG_10.heic"), file("IMG_2.heic"), file("Film.mp4"), by_hand.files[0].clone()] {
            notes.refused.insert(path, at(1));
        }
        notes.refused.insert(file("New.heic"), at(60));
        let lists = [hall.clone(), by_hand, hall];
        assert_eq!(notes.left_out(&lists, at(61)), ["IMG_2.heic", "IMG_10.heic"]);
        assert_eq!(notes.left_out(&lists, at(90)), ["IMG_2.heic", "IMG_10.heic", "New.heic"]);
        let told = followed_unread_told(&notes.left_out(&lists, at(61))).unwrap();
        assert!(told.starts_with("2 pictures") && told.contains("IMG_2.heic, IMG_10.heic"), "{told}");
        assert_eq!(followed_unread_told(&[]), None);
        // While others are still being read, nothing is said yet.
        notes.coming.insert(Uuid::new_v4(), (file("Good.png"), at(1)));
        assert!(notes.left_out(&lists, at(90)).is_empty());
    }

    #[test]
    fn a_folder_that_cant_be_read_changes_nothing() {
        let notices = Uuid::new_v4();
        let folder = PathBuf::from("/Volumes/Unplugged/notices");
        let mut followed = Playlist::new("Notices".to_owned());
        followed.id = notices;
        followed.folder = Some(folder.clone());
        followed.files = vec![folder.join("a.png")];
        let item = Uuid::new_v4();
        let bin = vec![(item, folder.join("a.png"))];
        let mut notes = FolderNotes::default();
        notes.seen.insert(folder.join("a.png"), at(1));
        let changes =
            notes.look(&[(notices, folder.clone(), None)], &bin, &[followed], &[item].into(), &HashSet::new());
        assert_eq!(changes, FolderChanges::default());
        assert!(notes.seen.contains_key(&folder.join("a.png")));
        // A real folder that can't be read is told from an empty one.
        assert!(folder_files(&folder).is_none());
        // Its files in the bin are away with it, and no others.
        let bin = [folder.join("Hall.jpg"), PathBuf::from("/elsewhere/Sea.jpg")].map(|path| (Uuid::new_v4(), path));
        let look = |files| [(Uuid::new_v4(), folder.clone(), files)];
        assert_eq!(away(&look(None), &bin), [folder.join("Hall.jpg")]);
        assert!(away(&look(Some(Vec::new())), &bin).is_empty(), "emptied is not away");
    }

    /// A share that drops while its folder is read: the files not read are not gone from it.
    #[test]
    fn a_folder_lost_while_it_is_read_is_not_one_whose_files_are_gone() {
        use std::io::{Error, ErrorKind};
        let folder = PathBuf::from("/Volumes/Share/notices");
        let (a, b) = (folder.join("a.png"), folder.join("b.png"));
        let look = |entries: Vec<std::io::Result<PathBuf>>, lost: Option<ErrorKind>, still_there: bool| {
            let changed = |path: &Path| match lost {
                Some(kind) if path == b => Err(Error::from(kind)),
                _ => Ok(at(1)),
            };
            files_listed(entries.into_iter(), changed, || still_there)
        };
        let both = || vec![Ok(b.clone()), Ok(a.clone())];
        assert_eq!(look(both(), None, true), Some(vec![(a.clone(), at(1)), (b.clone(), at(1))]));
        // The list of files broke off.
        assert_eq!(look(vec![Ok(a.clone()), Err(Error::from(ErrorKind::TimedOut))], None, true), None);
        // A file couldn't be asked about, or none is found any more as the share has gone.
        assert_eq!(look(both(), Some(ErrorKind::TimedOut), true), None);
        assert_eq!(look(both(), Some(ErrorKind::NotFound), false), None);
        // The one file went, or may not be read: the others are the folder's.
        for kind in [ErrorKind::NotFound, ErrorKind::PermissionDenied] {
            assert_eq!(look(both(), Some(kind), true), Some(vec![(a.clone(), at(1))]));
        }
    }

    #[test]
    fn a_folder_lists_its_pictures_and_videos_by_name_without_hidden_ones() {
        let dir = crate::test_folder::folder().join(format!("softpresenter-folder-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b10.mp4", "b2.mp4", "a.png", ".downloading.mp4", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = folder_files(&dir)
            .unwrap()
            .into_iter()
            .map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.png", "b2.mp4", "b10.mp4"]);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(folder_files(&dir), Some(Vec::new()), "an empty folder is not one that can't be read");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn places_after_an_item_leaves_the_bin_move_up_and_its_own_is_gone() {
        let picked: Vec<usize> = [0, 2, 3, 5].iter().filter_map(|at| place_after_removal(*at, 3)).collect();
        assert_eq!(picked, [0, 2, 4]);
        assert_eq!(place_after_removal(3, 3), None);
    }

    #[test]
    fn media_files_are_told_from_songs_by_their_names() {
        assert!(is_media(Path::new("a/Sunrise.JPG")));
        assert!(is_media(Path::new("clip.mov")));
        assert!(!is_media(Path::new("song.txt")));
        assert!(!is_media(Path::new("folder")));
    }

    #[test]
    fn loads_a_png_at_its_own_size() {
        let path = temp("small.png");
        write_png(&path, 64, 36);
        let picture = load_picture(&path).unwrap();
        assert_eq!((picture.width(), picture.height()), (64, 36));
    }

    #[test]
    fn the_small_copy_keeps_the_shape_and_says_when_it_is_the_whole_picture() {
        let (big, small) = (temp("small-copy-big.png"), temp("small-copy-small.png"));
        write_png(&big, 1920, 1080);
        write_png(&small, 640, 360);
        let (copy, whole) = load_small(&big).unwrap();
        assert_eq!((copy.width(), copy.height(), whole), (SMALL_SIDE, 540, false));
        let (copy, whole) = load_small(&small).unwrap();
        assert_eq!((copy.width(), copy.height(), whole), (640, 360, true));
        assert!(load_small(Path::new("/x/notes.txt")).unwrap_err().contains("not a picture"));
    }

    #[test]
    fn a_huge_picture_is_scaled_down_keeping_its_shape() {
        let path = temp("huge.png");
        write_png(&path, 5120, 1280);
        let picture = load_picture(&path).unwrap();
        assert_eq!((picture.width(), picture.height()), (MAX_SIDE, 640));
    }

    /// A JPEG of left half red, right half blue, with the camera's turn written in.
    fn write_jpeg(path: &Path, width: u32, height: u32, orientation: u8) {
        let mut rgb = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                rgb.extend(if x < width / 2 { [230, 20, 20] } else { [20, 20, 230] });
            }
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        // An EXIF segment right after the start of the picture: one tag, the orientation.
        let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        exif.extend([0, orientation, 0, 0, 0, 0, 0, 0]);
        let mut with = vec![0xFF, 0xD8, 0xFF, 0xE1];
        with.extend(((exif.len() + 2) as u16).to_be_bytes());
        with.extend(exif);
        with.extend(&jpeg[2..]);
        std::fs::write(path, with).unwrap();
    }

    #[test]
    fn a_picture_is_loaded_at_the_size_asked_for_and_never_enlarged() {
        for ending in ["png", "jpg"] {
            let (big, small) = (temp(&format!("ask.{ending}")), temp(&format!("ask-small.{ending}")));
            image::RgbImage::from_pixel(3000, 1000, image::Rgb([10, 200, 30])).save(&big).unwrap();
            image::RgbImage::from_pixel(64, 36, image::Rgb([10, 200, 30])).save(&small).unwrap();
            for load in [load_picture_at, decode_here] {
                let picture = load(&big, 800).unwrap();
                assert_eq!((picture.width(), picture.height()), (800, 267), "{ending}: scaled to the side asked for");
                let picture = load(&small, 2560).unwrap();
                assert_eq!((picture.width(), picture.height()), (64, 36), "{ending}: a small picture stays as it is");
            }
        }
    }

    fn load_picture_at(path: &Path, side: u32) -> Result<Picture, String> {
        read_picture(path, side, false, &Wanted::default()).map_err(|unread| unread.said)
    }

    fn load_small(path: &Path) -> Result<(Picture, bool), String> {
        read_small(path, false, &Wanted::default()).map_err(|unread| unread.said)
    }

    fn decode_here(path: &Path, side: u32) -> Result<Picture, String> {
        super::decode_here(path, side, &Bounds::default()).map_err(|unread| unread.said)
    }

    /// The files whose size can be told in two ways open as any other: a photo turned by its
    /// camera, one with another after it (as phones keep a second picture in a photo), a TIFF of several
    /// pages, a GIF whose first picture is a part of it.
    #[cfg(target_os = "macos")]
    #[test]
    fn good_files_with_a_turn_or_several_pictures_go_to_the_systems_reader() {
        let taken = |path: &Path| super::system_need(path, &Bounds::default()).unwrap_or_else(|e| panic!("{e}"));
        let opens = |path: &Path, size: (u32, u32)| {
            taken(path);
            let picture = load_picture(path).unwrap();
            assert_eq!((picture.width(), picture.height()), size, "{}", path.display());
        };
        let turned = temp("two-ways-turned.jpg");
        write_jpeg(&turned, 40, 20, 6);
        opens(&turned, (20, 40));
        // A photo with a larger one after it, and the list of both that such files have.
        let (first, second) = (temp("two-ways-first.jpg"), temp("two-ways-second.jpg"));
        write_jpeg(&first, 40, 20, 6);
        write_jpeg(&second, 400, 200, 1);
        let (first, second) = (std::fs::read(first).unwrap(), std::fs::read(second).unwrap());
        let mut list = b"MPF\0MM\0*\0\0\0\x08\0\x03".to_vec();
        list.extend(b"\xB0\0\0\x07\0\0\0\x040100\xB0\x01\0\x04\0\0\0\x01\0\0\0\x02");
        list.extend(b"\xB0\x02\0\x07\0\0\0\x20\0\0\0\x32\0\0\0\0");
        let main = (first.len() + 4 + list.len() + 32) as u32;
        // (Where the second is, is counted from the list's own start, ten bytes into the file.)
        for (kind, length, at) in [(0x0003_0000_u32, main, 0), (0, second.len() as u32, main - 10)] {
            list.extend([kind, length, at, 0].iter().flat_map(|value| value.to_be_bytes()));
        }
        let mut both = first[..2].to_vec();
        both.extend([0xFF, 0xE2]);
        both.extend((list.len() as u16 + 2).to_be_bytes());
        both.extend(list);
        both.extend(&first[2..]);
        assert_eq!(both.len() as u32, main);
        both.extend(second);
        let path = temp("two-ways-both.jpg");
        std::fs::write(&path, both).unwrap();
        opens(&path, (20, 40));
        // Two pages, grey, the second larger.
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        for (width, height, last) in [(30_u32, 10_u32, false), (300, 100, true)] {
            let pixels = tiff.len() as u32 + 2 + 12 * 7 + 4;
            let grey = width * height;
            tiff.extend(7_u16.to_le_bytes());
            for (tag, value) in
                [(256_u16, width), (257, height), (258, 8), (262, 1), (273, pixels), (278, height), (279, grey)]
            {
                tiff.extend(tag.to_le_bytes());
                tiff.extend(4_u16.to_le_bytes());
                tiff.extend(1_u32.to_le_bytes());
                tiff.extend(value.to_le_bytes());
            }
            tiff.extend(if last { 0 } else { pixels + grey }.to_le_bytes());
            tiff.extend(std::iter::repeat_n(120, grey as usize));
        }
        let path = temp("two-ways-pages.tiff");
        std::fs::write(&path, tiff).unwrap();
        opens(&path, (30, 10));
        // Forty by thirty, its first picture ten by ten.
        let part = image::RgbaImage::from_pixel(10, 10, image::Rgba([200, 30, 30, 255]));
        let mut gif = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frame(image::Frame::new(part)).unwrap();
        gif[6..10].copy_from_slice(&[40, 0, 30, 0]);
        let path = temp("two-ways-part.gif");
        std::fs::write(&path, gif).unwrap();
        taken(&path);
        load_picture(&path).unwrap();
        // One of the photos of several pictures that come with a Mac, where there is one.
        let shipped = std::fs::read_dir("/System/Library/Desktop Pictures").into_iter().flatten().flatten();
        if let Some(path) = shipped.map(|file| file.path()).find(|path| extension(path) == "heic") {
            taken(&path);
            read_picture(&path, 640, false, &Wanted::default()).unwrap();
        }
    }

    #[test]
    fn a_picture_is_turned_the_way_the_camera_held_it() {
        let path = temp("turned.jpg");
        for (orientation, size) in [(1, (40, 20)), (3, (40, 20)), (6, (20, 40)), (8, (20, 40))] {
            write_jpeg(&path, 40, 20, orientation);
            for picture in [load_picture_at(&path, 2560).unwrap(), decode_here(&path, 2560).unwrap()] {
                assert_eq!((picture.width(), picture.height()), size, "orientation {orientation}");
            }
            assert_eq!(picture_size(&path).unwrap(), size, "measured as it is shown");
        }
        // Turned a quarter clockwise, the left (red) half is on top.
        write_jpeg(&path, 40, 20, 6);
        for picture in [load_picture_at(&path, 2560).unwrap(), decode_here(&path, 2560).unwrap()] {
            let pixels = picture.pixels();
            let at = |y: usize| &pixels[(y * 20 + 10) * 4..(y * 20 + 10) * 4 + 4];
            assert!(at(5)[0] > 150 && at(5)[2] < 100, "top is red: {:?}", at(5));
            assert!(at(35)[2] > 150 && at(35)[0] < 100, "bottom is blue: {:?}", at(35));
        }
    }

    /// The largest photo a phone makes (16320 by 12240) may be sent from a page, and no larger one;
    /// one added at the computer may be ten times that.
    #[test]
    fn a_picture_sent_from_a_page_is_no_larger_than_a_phones() {
        let uploads = Path::new("/library/Media/Uploads");
        let most = |path: &str| bounds_of(Path::new(path), Some(uploads)).pixels;
        assert!((16_320 * 12_240..210_000_000).contains(&most("/library/Media/Uploads/a.jpg")));
        assert_eq!(most("/library/Media/a.jpg"), picture_reading::MOST_PIXELS);
        assert_eq!(bounds_of(Path::new("/a.jpg"), None).pixels, picture_reading::MOST_PIXELS);
        let sent = bounds_of(&uploads.join("a.tif"), Some(uploads));
        let refused = picture_reading::system_need_for((20_000, 12_000), None, 4, &sent);
        let said = refused.unwrap_err().said("a.tif");
        assert!(said.contains("sent from a page") && said.contains("200 million"), "{said}");
    }

    #[test]
    fn a_pictures_see_through_pixels_stay_see_through() {
        let path = temp("alpha.png");
        let mut pixels = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 255]));
        pixels.put_pixel(1, 1, image::Rgba([200, 100, 50, 128]));
        pixels.put_pixel(2, 2, image::Rgba([0, 0, 0, 0]));
        pixels.save(&path).unwrap();
        for picture in [load_picture_at(&path, 2560).unwrap(), decode_here(&path, 2560).unwrap()] {
            let data = picture.pixels();
            let at = |x: usize, y: usize| &data[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
            assert_eq!(at(0, 0), [200, 100, 50, 255]);
            assert!(at(1, 1)[3].abs_diff(128) <= 1 && at(1, 1)[0].abs_diff(200) <= 3, "{:?}", at(1, 1));
            assert_eq!(at(2, 2)[3], 0);
        }
    }

    #[test]
    fn the_screens_ask_for_a_size_that_is_never_below_before_and_never_above_4k() {
        let side = AtomicU32::new(MAX_SIDE);
        raise(&side, 1920, 1080);
        assert_eq!(side.load(Ordering::Relaxed), MAX_SIDE, "a 1080p screen doesn't make pictures smaller");
        raise(&side, 3840, 2160);
        assert_eq!(side.load(Ordering::Relaxed), 3840);
        raise(&side, 1920, 1080);
        assert_eq!(side.load(Ordering::Relaxed), 3840, "nor does one opened after a 4K screen");
        raise(&side, 7680, 4320);
        assert_eq!(side.load(Ordering::Relaxed), 3840, "8K is shown from the 4K picture");
    }

    #[test]
    fn other_files_are_refused_in_plain_words() {
        assert!(is_video(Path::new("/x/clip.WEBM")) && is_video(Path::new("/x/clip.mkv")));
        assert!(load_picture(Path::new("/x/notes.txt")).unwrap_err().contains("not a picture"));
        assert!(load_picture(Path::new("/x/no-extension")).unwrap_err().contains("not a picture"));
        assert!(is_video(Path::new("a/Clip.MOV")) && !is_video(Path::new("a/photo.heic")));
    }

    /// A tiny file that says it holds a gigapixel is refused for its size, by the decoders here,
    /// by the way every picture comes in, and when it is measured; nothing of it is unpacked.
    #[test]
    fn a_tiny_file_of_a_huge_picture_is_refused_for_its_size() {
        // A PNG's start and one byte of its pixels: 60000 by 50000, one byte a pixel.
        let start =
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\xea\x60\0\0\xc3\x50\x08\0\0\0\0\xfb\xe6\x51\x7c\0\0\0\x01IDAT\x78";
        let path = temp("huge-other.png");
        std::fs::write(&path, start).unwrap();
        let said = decode_here(&path, SMALL_SIDE).unwrap_err();
        assert!(said.contains("too large") && said.contains("60000 × 50000"), "{said}");
        for said in [load_small(&path).map(|_| ()).unwrap_err(), picture_size(&path).map(|_| ()).unwrap_err()] {
            assert!(said.contains("too large"), "{said}");
        }
    }

    /// A photo in a kind only a Mac reads is refused elsewhere saying what to do.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_phones_own_kind_of_photo_says_it_needs_a_mac() {
        let path = temp("photo.heic");
        std::fs::write(&path, b"\0\0\0\x18ftypheic\0\0\0\0heicmif1").unwrap();
        for said in [load_small(&path).map(|_| ()).unwrap_err(), picture_size(&path).map(|_| ()).unwrap_err()] {
            assert!(said.contains("JPEG or PNG"), "{said}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_reads_tiff_and_a_missing_video_is_said_so() {
        let path = temp("small.tiff");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 200, 30, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        // A PNG named .tiff still opens: the system reads what the file is, not its name.
        let picture = load_picture(&path).unwrap();
        assert_eq!((picture.width(), picture.height()), (40, 30));
        assert!(load_picture(Path::new("/x/clip.MP4")).unwrap_err().contains("could not be found"));
    }

    #[test]
    fn a_broken_picture_file_is_an_error_not_a_crash() {
        let path = temp("broken.png");
        std::fs::write(&path, b"this is not a png").unwrap();
        assert!(load_picture(&path).unwrap_err().contains("could not be opened"));
        assert!(load_picture(&temp("missing.png")).unwrap_err().contains("could not be opened"));
    }
}
