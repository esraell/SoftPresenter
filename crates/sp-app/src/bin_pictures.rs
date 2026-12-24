//! The pictures of the media bin's items.
//!
//! Each item keeps a small copy for as long as it is in the bin, for its thumbnail and the
//! Program preview. The full-size picture the screens show is read only when the item goes on
//! screen, or is about to (the next item of a media playlist playing, the media of the slide
//! Next would show), and only a few are kept: a full-size picture is up to 26 MB, and a bin of
//! thirty backgrounds once held half a gigabyte of them all the time.
//!
//! Reading is done by threads of their own, never by the window's thread or the screens': the
//! window asks, a reader reads, and the window is woken when the picture is there. Until an
//! item's full-size picture comes (a fraction of a second), the screens show its small copy.
//! The full-size pictures have a reader of their own, so one wanted on screen never waits
//! behind the small copies being read when the app starts.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::media_check::Stamp;

use sp_model::Uuid;
use sp_render::Picture;

use crate::media::{SHORT_LOOK_EVERY, Unread};
use crate::picture_reading::Wanted;
use crate::picture_reading::at_file::{self, AtFile};

/// Full-size pictures kept at once: the one on screen, the one shown before it (to go back
/// to), and one read ahead.
pub const FULL_KEPT: usize = 3;

/// Readers of small copies at work at once. At the start every item in the bin is read, and
/// a few at a time fill the bin in about a second.
const SMALL_READERS: usize = 3;

/// What a reading is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    /// The small copy, kept while the item is in the bin.
    Small,
    /// The full-size picture of the item on screen.
    FullNow,
    /// The full-size picture of an item about to go on screen.
    FullAhead,
    /// A video's length alone, for an item whose small copy was read already (one just added).
    Length,
}

/// What an item's file is known by: a new one each time it is read anew. What was asked for under
/// the one before isn't wanted any more, nor anything of an item that has left the bin.
#[derive(Clone, Default)]
struct Asked {
    at: u64,
    wanted: Wanted,
}

struct Job {
    id: Uuid,
    path: PathBuf,
    want: Want,
    stamp: Asked,
}

/// A reading a reader has done.
struct Read {
    id: Uuid,
    want: Want,
    stamp: u64,
    /// The picture, and whether a small copy is the whole picture (it was no larger).
    result: Result<(Picture, bool), Unread>,
    /// A video's length in seconds, read with its small copy, when it could be.
    length: Option<f64>,
    /// A picture that couldn't be read because its file isn't there to read: gone, or on a
    /// drive or share that isn't reachable (looked at by the reader, never the window).
    gone: bool,
    /// For a small copy, the file as it was before it was read.
    file: Option<Stamp>,
    /// For the small copy of a video that is shown upright, the size its pictures are stored in
    /// (`media::squashed_upright`).
    stored: Option<(u32, u32)>,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// The most readings of one set of readers left behind on their threads at once ([`Readers`]).
const MOST_LEFT: usize = 3;

/// The jobs waiting for a set of readers, and those at work on one.
#[derive(Default)]
struct Line {
    jobs: VecDeque<Job>,
    at_work: Vec<AtWork>,
    /// How many are left behind, each still at a file that hasn't answered.
    left: usize,
    /// The number the last reader started was given.
    last: u64,
}

/// A reader at work, and whether the file it is at answers.
struct AtWork {
    reader: u64,
    at: AtFile,
}

/// Jobs waiting for a reader, and the readers at work. A reader starts when a job comes and every
/// reader is busy, and ends once nothing is left to read, so no thread waits about between readings
/// (and whatever the system keeps for a thread is let go with it).
///
/// A file may never answer (on a drive or a share that has gone), and nothing ends an operation the
/// system is in ([`at_file`]). A reader that has been in one for `answers_within` while others wait is
/// left behind on its thread, and another takes its place ([`MOST_LEFT`] of them at most). What it
/// reads still counts, if it comes; then its thread ends. One that only takes long, or waits for its
/// turn, is never left behind.
struct Readers {
    name: &'static str,
    most: usize,
    /// Whether what they read is for the screens, and goes before what isn't.
    first: bool,
    answers_within: Duration,
    queue: Arc<Mutex<Line>>,
}

impl Readers {
    fn new(name: &'static str, most: usize, first: bool) -> Readers {
        Readers { name, most, first, answers_within: crate::video_wait::limit(), queue: Arc::default() }
    }

    /// Puts a job in line, at its head when `first`, and starts a reader if none is free.
    fn push(&self, job: Job, first: bool, done: &Sender<Read>, wake: &Wake) {
        if let Ok(mut line) = self.queue.lock() {
            if first {
                line.jobs.push_front(job);
            } else {
                line.jobs.push_back(job);
            }
        }
        self.look(Instant::now(), done, wake);
    }

    /// Has the jobs waiting read: starts a reader if there is room for one, and one in place of each
    /// whose file hasn't answered. Says when to look again.
    fn look(&self, now: Instant, done: &Sender<Read>, wake: &Wake) -> Option<Instant> {
        let mut line = self.queue.lock().ok()?;
        let mut start = usize::from(!line.jobs.is_empty() && line.at_work.len() < self.most);
        while line.left < MOST_LEFT
            && start < line.jobs.len()
            && let Some(at) = line.at_work.iter().position(|reader| reader.at.hangs(now, self.answers_within))
        {
            line.at_work.remove(at);
            line.left += 1;
            start += 1;
            crate::applog::event("media", &format!("a file hasn't answered: another of the {} goes on", self.name));
        }
        for _ in 0..start {
            line.last += 1;
            let reader = line.last;
            let at = AtFile::default();
            line.at_work.push(AtWork { reader, at: at.clone() });
            let (queue, done, wake, first) = (Arc::clone(&self.queue), done.clone(), Arc::clone(wake), self.first);
            let started = std::thread::Builder::new().name(self.name.to_owned()).spawn(move || {
                at.be_mine();
                read_all(&queue, reader, first, &done, &wake);
            });
            if let Err(e) = started {
                eprintln!("could not start a {} reader: {e}", self.name);
                line.at_work.retain(|at| at.reader != reader);
            }
        }
        let due =
            line.at_work.iter().map(|reader| reader.at.due(now, self.answers_within)).filter(|due| *due > now).min();
        due.filter(|_| !line.jobs.is_empty())
    }

    /// Whether every reader is at work.
    fn busy(&self) -> bool {
        self.queue.lock().is_ok_and(|line| line.at_work.len() >= self.most)
    }

    /// Whether jobs wait that none will read until a file answers: as many as may be are left behind,
    /// and those in their place haven't been answered either.
    fn stuck(&self, now: Instant) -> bool {
        self.queue.lock().is_ok_and(|line| {
            !line.jobs.is_empty()
                && line.left >= MOST_LEFT
                && line.at_work.len() >= self.most
                && line.at_work.iter().all(|reader| reader.at.hangs(now, self.answers_within))
        })
    }

    /// Takes a waiting job out of the line, to be read elsewhere.
    fn take_waiting(&self, wanted: impl Fn(&Job) -> bool) -> Option<Job> {
        let mut queue = self.queue.lock().ok()?;
        let at = queue.jobs.iter().position(wanted)?;
        queue.jobs.remove(at)
    }

    /// Takes the waiting jobs `unwanted` picks out of the line, and says whose they were.
    fn drop_waiting(&self, unwanted: impl Fn(&Job) -> bool) -> Vec<Uuid> {
        let Ok(mut queue) = self.queue.lock() else { return Vec::new() };
        let mut dropped = Vec::new();
        queue.jobs.retain(|job| {
            let drop = unwanted(job);
            if drop {
                dropped.push(job.id);
            }
            !drop
        });
        dropped
    }
}

/// Testing aids: SOFTPRESENTER_SLOW_PICTURES=<ms>:<part of a name> makes each file with that in its
/// name answer the media bin's readers that much later, and SOFTPRESENTER_SLOW_FULL_PICTURES each reading
/// of it for the screens. `switch` is the one of them. With SOFTPRESENTER_SLOW_PICTURES_UNTIL=<file> it
/// answers as soon as that file is there, and that much later at the latest: so a test says when, however
/// slowly the copy started.
pub(crate) fn slow_for_a_test(switch: &str, path: &Path) {
    let Some(said) = crate::testing_aids::var(switch) else { return };
    if let Some((ms, part)) = said.split_once(':')
        && let Ok(ms) = ms.trim().parse()
        && path.file_name().is_some_and(|name| name.to_string_lossy().contains(part))
    {
        let until = crate::testing_aids::var_os("SOFTPRESENTER_SLOW_PICTURES_UNTIL").map(PathBuf::from);
        let (began, most) = (std::time::Instant::now(), Duration::from_millis(ms));
        at_file::ask(|| match until {
            Some(until) => {
                while began.elapsed() < most && !until.exists() {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            None => std::thread::sleep(most),
        });
    }
}

/// Testing aid: SOFTPRESENTER_SHORT_PICTURES=<times>:<part of a name> has the media bin's readers find no
/// memory the first <times> times they read a file with that in its name.
fn short_for_a_test(path: &Path) -> bool {
    static TRIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let Some(said) = crate::testing_aids::var("SOFTPRESENTER_SHORT_PICTURES") else { return false };
    said.split_once(':').is_some_and(|(times, part)| {
        path.file_name().is_some_and(|name| name.to_string_lossy().contains(part))
            && TRIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < times.trim().parse().unwrap_or(0)
    })
}

/// Testing aid: SOFTPRESENTER_PICTURES_TOGETHER=<how many>:<part of a name> has the media bin's readers hand
/// over what they read of files with that in their names only once there is that much of it, all at once
/// and in the order of their names. What is to be handed over now: nothing yet, or all of it.
fn together_for_a_test(path: &Path, read: Read) -> Vec<Read> {
    static HELD: Mutex<Vec<(PathBuf, Read)>> = Mutex::new(Vec::new());
    let many = crate::testing_aids::var("SOFTPRESENTER_PICTURES_TOGETHER").and_then(|said| {
        let (many, part) = said.split_once(':')?;
        path.file_name()?.to_string_lossy().contains(part).then(|| many.trim().parse::<usize>().ok())?
    });
    let (Some(many), Ok(mut held)) = (many, HELD.lock()) else { return vec![read] };
    held.push((path.to_owned(), read));
    if held.len() < many {
        return Vec::new();
    }
    held.sort_by(|(one, _), (other, _)| one.cmp(other));
    held.drain(..).map(|(_, read)| read).collect()
}

/// A reader: reads job after job until none is left, and says each is done. One left behind meanwhile
/// (another has its place) ends once its file has answered.
fn read_all(queue: &Mutex<Line>, reader: u64, first: bool, done: &Sender<Read>, wake: &Wake) {
    loop {
        let job = {
            let Ok(mut line) = queue.lock() else { return };
            let Some(at) = line.at_work.iter().position(|at| at.reader == reader) else {
                line.left -= 1;
                // Another may be left behind now, if one is to be.
                let waits = !line.jobs.is_empty();
                drop(line);
                if waits {
                    wake();
                }
                return;
            };
            let Some(job) = line.jobs.pop_front() else {
                line.at_work.remove(at);
                return;
            };
            job
        };
        let file = (job.want == Want::Small).then(|| at_file::ask(|| Stamp::of(&job.path))).flatten();
        if job.want == Want::Small {
            slow_for_a_test("SOFTPRESENTER_SLOW_PICTURES", &job.path);
        }
        // A decoder that panics on a strange file is a file that can't be read, not a reader lost.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match job.want {
            Want::Small if short_for_a_test(&job.path) => {
                let said = format!("{}: there is no memory for it just now (a test's).", job.path.display());
                Err(Unread { said, passing: true })
            }
            Want::Small => crate::media::read_small(&job.path, first, &job.stamp.wanted),
            Want::FullNow | Want::FullAhead => {
                crate::media::read_for_screens(&job.path, &job.stamp.wanted).map(|picture| (picture, false))
            }
            Want::Length => Err(String::new().into()),
        }))
        .unwrap_or_else(|_| Err(format!("{}: the picture could not be read.", job.path.display()).into()));
        // Deleted or written over meanwhile: nobody waits for it.
        if !job.stamp.wanted.still() {
            continue;
        }
        // A file whose small copy can't be read: the log says why, with the file's size and what
        // its first bytes look like, looked at here, away from the window.
        if job.want == Want::Small
            && let Err(problem) = &result
            && !problem.passing
        {
            let kind = at_file::ask(|| crate::applog::file_kind::of(&job.path));
            // What a reader makes of a video that isn't all there says nothing of the video.
            let said = match crate::media::is_video(&job.path)
                && at_file::ask(|| crate::media_check::may_be_copied(&job.path))
            {
                true => format!("{} has no picture yet: its file is new, or still being copied", job.path.display()),
                false => problem.said.clone(),
            };
            crate::applog::event("media", &crate::applog::file_kind::noted(&said, kind.as_deref()));
        }
        // A video's length goes with its small copy, for its tile.
        let length = (job.want == Want::Length || job.want == Want::Small && result.is_ok())
            .then(|| {
                if job.want == Want::Length {
                    crate::picture_reading::read_start(&job.path);
                }
                std::panic::catch_unwind(|| crate::media::video_length(&job.path)).ok().flatten()
            })
            .flatten();
        // Whether a picture refused is a file that isn't there at all (a drive not plugged
        // in, a cloud file not on this computer): asked here, as it can take a while.
        let gone =
            job.want != Want::Length && result.is_err() && !matches!(at_file::ask(|| job.path.try_exists()), Ok(true));
        // (Asked only of one that is upright as it is shown: it means opening the file once more.)
        let upright = job.want == Want::Small && result.as_ref().is_ok_and(|(still, _)| still.height() > still.width());
        let stored = (upright && crate::media::is_video(&job.path))
            .then(|| at_file::ask(|| sp_video::stored_size(&job.path)))
            .flatten();
        let read = Read { id: job.id, want: job.want, stamp: job.stamp.at, result, length, gone, file, stored };
        if together_for_a_test(&job.path, read).into_iter().any(|read| done.send(read).is_err()) {
            // (Nobody to hear it: the bin is gone, and the app with it.)
            return;
        }
        wake();
    }
}

/// What came in from the readers, for the app to act on.
#[derive(Debug, PartialEq)]
pub enum Arrived {
    /// An item's small copy is there: its first, or a new one after its file changed.
    Small(Uuid),
    /// An item's small copy couldn't be read; the words say why (and the reader has logged
    /// them, with what the file looks like), and whether its file isn't there to read at all
    /// (gone, or on a drive or share that isn't reachable) rather than there and unreadable.
    Refused(Uuid, String, bool),
    /// An item's full-size picture is there.
    Full(Uuid),
    /// An item's full-size picture couldn't be read, as its file isn't there any more (its drive has
    /// gone, say). Its small copy is still kept.
    Gone(Uuid),
    /// An item's length in seconds, read with its new small copy (`None` for a picture, or a
    /// video whose length couldn't be read).
    Length(Uuid, Option<f64>),
}

/// A full-size picture kept, and when it was last shown.
struct Kept {
    id: Uuid,
    picture: Picture,
    used: u64,
    /// The item's stamp when it was read: one read before its file changed is let go once the
    /// new small copy comes.
    stamp: u64,
}

/// The media bin's pictures, by item: the small copies, the few full-size pictures kept, and
/// the readers.
pub struct BinPictures {
    small: HashMap<Uuid, Picture>,
    /// See [`BinPictures::small_changes`].
    small_changes: u64,
    /// Items that had a small copy already when their last one came: their file was read anew.
    had_small: HashSet<Uuid>,
    /// Items whose small copy is the whole picture (or a video's still), which the screens show
    /// as it is.
    whole: HashSet<Uuid>,
    /// Each item's stamp, new each time its file is read anew, so a reading asked for before is
    /// let go when it comes. An item without one has left the bin.
    stamps: HashMap<Uuid, Asked>,
    last_stamp: u64,
    /// Each item's file as it was when its small copy was last read, or refused.
    files: HashMap<Uuid, Stamp>,
    /// Items whose file has changed since a small copy of it was made, until that is taken in
    /// ([`BinPictures::take_changed`]).
    changed: HashSet<Uuid>,
    /// The size each video's pictures are stored in (see [`Read::stored`]).
    stored: HashMap<Uuid, (u32, u32)>,
    small_coming: HashSet<Uuid>,
    full: Vec<Kept>,
    full_coming: HashSet<Uuid>,
    /// Items whose full-size picture couldn't be read, not tried again until their file changes.
    full_refused: HashSet<Uuid>,
    /// Items whose small copy this computer hadn't the memory for just then, with what was said and
    /// when to try again.
    short: HashMap<Uuid, (String, Instant)>,
    /// The same for the full-size picture of the item on screen.
    full_short: Option<(Uuid, Instant)>,
    /// The item whose full-size picture the log last said there was no memory for (once, not at
    /// each try).
    full_short_said: Option<Uuid>,
    /// The item on screen, whose full-size picture is never let go, and when its full-size
    /// picture was asked for, while it is being read (for the log).
    on_screen: Option<Uuid>,
    asked: Option<(Uuid, Instant)>,
    /// Whether the screens were last handed a kept full-size picture (not a small copy, or
    /// nothing while the small copy was still being read).
    screens_full: bool,
    clock: u64,
    small_readers: Readers,
    full_reader: Readers,
    done_tx: Sender<Read>,
    done_rx: Receiver<Read>,
    wake: Wake,
}

impl BinPictures {
    /// `wake` is called on a reader's thread each time a reading is done.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> BinPictures {
        let (done_tx, done_rx) = channel();
        BinPictures {
            small: HashMap::new(),
            small_changes: 0,
            had_small: HashSet::new(),
            whole: HashSet::new(),
            stamps: HashMap::new(),
            last_stamp: 0,
            files: HashMap::new(),
            changed: HashSet::new(),
            stored: HashMap::new(),
            small_coming: HashSet::new(),
            full: Vec::new(),
            full_coming: HashSet::new(),
            full_refused: HashSet::new(),
            short: HashMap::new(),
            full_short: None,
            full_short_said: None,
            on_screen: None,
            asked: None,
            screens_full: false,
            clock: 0,
            small_readers: Readers::new("media bin pictures", SMALL_READERS, false),
            full_reader: Readers::new("full-size pictures", 1, true),
            done_tx,
            done_rx,
            wake: Arc::new(wake),
        }
    }

    /// Whether an item had a small copy before its last one came, so that was its file read anew.
    pub fn had_small(&self, id: Uuid) -> bool {
        self.had_small.contains(&id)
    }

    /// Whether an item's file isn't the one it was when it was read before, as its new small copy has
    /// shown: said once.
    pub fn take_changed(&mut self, id: Uuid) -> bool {
        self.changed.remove(&id)
    }

    /// An item's small copy, once it is there.
    pub fn small(&self, id: Uuid) -> Option<&Picture> {
        self.small.get(&id)
    }

    /// The size an upright video's pictures are stored in, once its small copy is there.
    pub fn stored(&self, id: Uuid) -> Option<(u32, u32)> {
        self.stored.get(&id).copied()
    }

    /// Goes up each time a small copy comes or goes: tells whoever worked something out from which
    /// items have one to look again.
    pub fn small_changes(&self) -> u64 {
        self.small_changes
    }

    /// True while any small copy is being read.
    pub fn any_coming(&self) -> bool {
        !self.small_coming.is_empty()
    }

    /// Has an item's picture read again if its file, quiet now, isn't as it was when it was read: it was
    /// still being copied then, or was written over since.
    pub fn read_if_changed(&mut self, id: Uuid, path: &Path, now: Stamp) {
        if !self.reading(id) && self.files.get(&id).is_some_and(|read| *read != now) {
            crate::applog::event("media", &format!("{} changed after it was read: it is read again", path.display()));
            self.read(id, path);
        }
    }

    /// True while an item's small copy is being read.
    pub fn reading(&self, id: Uuid) -> bool {
        self.small_coming.contains(&id)
    }

    /// What was said of an item whose small copy this computer hadn't the memory for when it was last
    /// tried: nothing is wrong with it, and it is tried again.
    pub fn short(&self, id: Uuid) -> Option<&str> {
        self.short.get(&id).map(|(said, _)| said.as_str())
    }

    /// The items to be read again now, as this computer hadn't the memory for them.
    pub fn short_due(&self, now: Instant) -> Vec<Uuid> {
        self.short.iter().filter(|(id, (_, at))| *at <= now && !self.reading(**id)).map(|(id, _)| *id).collect()
    }

    /// Whether the full-size picture of the item on screen is to be asked for again now.
    pub fn full_due(&self, now: Instant) -> bool {
        self.full_short.is_some_and(|(id, at)| at <= now && self.on_screen == Some(id))
    }

    /// When either is to be looked at next.
    pub fn next_short(&self) -> Option<Instant> {
        let small = self.short.iter().filter(|(id, _)| !self.reading(**id)).map(|(_, (_, at))| *at);
        let full = self.full_short.filter(|(id, _)| self.on_screen == Some(*id)).map(|(_, at)| at);
        small.chain(full).min()
    }

    /// A new stamp for an item: readings asked for before it are given up, or let go when they
    /// come.
    fn new_stamp(&mut self, id: Uuid) -> Asked {
        self.last_stamp += 1;
        let stamp = Asked { at: self.last_stamp, wanted: Wanted::default() };
        if let Some(before) = self.stamps.insert(id, stamp.clone()) {
            before.wanted.let_go();
        }
        stamp
    }

    /// Lets go of an item's full-size picture and whatever is being read of it.
    fn drop_full(&mut self, id: Uuid) {
        self.full.retain(|kept| kept.id != id);
        if self.on_screen == Some(id) {
            self.screens_full = false;
        }
        self.stop_full_reads(id);
    }

    /// Stops waiting for an item's full-size picture (one being read is let go when it comes,
    /// by its stamp), and lets it be tried again if it couldn't be read.
    fn stop_full_reads(&mut self, id: Uuid) {
        self.full_coming.remove(&id);
        self.full_refused.remove(&id);
        self.full_settled(id);
        self.full_reader.drop_waiting(|job| job.id == id);
    }

    /// Keeps an item's small copy, as if a reader had read it. `whole` says it is the whole
    /// picture.
    #[cfg(test)]
    pub fn set_small(&mut self, id: Uuid, picture: Picture, whole: bool) {
        self.new_stamp(id);
        self.drop_full(id);
        self.small_coming.remove(&id);
        self.small_readers.drop_waiting(|job| job.id == id);
        self.small.insert(id, picture);
        self.small_changes += 1;
        if whole {
            self.whole.insert(id);
        } else {
            self.whole.remove(&id);
        }
    }

    /// Has an item's small copy read by a reader (the items in the bin when the app starts, a
    /// file come into a followed folder, one written over). Whatever it had (its small copy, and
    /// its full-size picture if one is kept) is shown until the new small copy comes, so a file
    /// half written, which can't be read, leaves the item as it was.
    pub fn read(&mut self, id: Uuid, path: &Path) {
        self.read_small(id, path, false);
    }

    /// The same, before whatever else waits to be read (a picture just added, which someone is
    /// waiting for).
    pub fn read_first(&mut self, id: Uuid, path: &Path) {
        self.read_small(id, path, true);
    }

    fn read_small(&mut self, id: Uuid, path: &Path, first: bool) {
        let stamp = self.new_stamp(id);
        self.stop_full_reads(id);
        self.small_readers.drop_waiting(|job| job.id == id);
        self.small_coming.insert(id);
        let job = Job { id, path: path.to_owned(), want: Want::Small, stamp };
        self.small_readers.push(job, first, &self.done_tx, &self.wake);
    }

    /// Has an item's small copy read at once by the reader kept for the screens: it was asked for
    /// there, and isn't being read.
    pub fn read_for_a_show(&mut self, id: Uuid, path: &Path) {
        let stamp = self.new_stamp(id);
        self.stop_full_reads(id);
        self.small_coming.insert(id);
        self.push_for_a_show(Job { id, path: path.to_owned(), want: Want::Small, stamp });
    }

    /// Has an item's small copy, if it still waits to be read, read at once, by the reader kept for
    /// the screens: it was asked for there, and the others may be busy with a batch.
    pub fn hurry(&mut self, id: Uuid) {
        if let Some(job) = self.small_readers.take_waiting(|job| job.id == id && job.want == Want::Small) {
            self.push_for_a_show(job);
        }
    }

    /// Has a small copy asked for on the screens read by the reader kept for them, unless that is at
    /// work: its file may never answer (a drive that has gone), so the first of the others takes it.
    fn push_for_a_show(&self, job: Job) {
        let reader = if self.full_reader.busy() { &self.small_readers } else { &self.full_reader };
        reader.push(job, true, &self.done_tx, &self.wake);
    }

    /// Has the readers go on past files that don't answer ([`Readers`]). Says when to look again.
    pub fn look_at_readers(&self, now: Instant) -> Option<Instant> {
        let sets = [&self.small_readers, &self.full_reader];
        sets.into_iter().filter_map(|readers| readers.look(now, &self.done_tx, &self.wake)).min()
    }

    /// What the operator is told while pictures wait for files that don't answer, if they do.
    pub fn stuck_told(&self, now: Instant) -> Option<&'static str> {
        (self.small_readers.stuck(now) || self.full_reader.stuck(now)).then(|| {
            crate::i18n::t(
                "notices.media.pictures_wait",
                "Some pictures\u{2019} files don\u{2019}t answer, so other pictures have to wait. If they are on a \
                 drive or a network share, check that it is connected.",
            )
        })
    }

    /// Has a video's length read, for an item whose small copy was read already (one just
    /// added); it comes as [`Arrived::Length`]. Nothing for a picture.
    pub fn read_length(&mut self, id: Uuid, path: &Path) {
        let Some(stamp) = self.stamps.get(&id).cloned().filter(|_| crate::media::is_video(path)) else { return };
        let job = Job { id, path: path.to_owned(), want: Want::Length, stamp };
        self.small_readers.push(job, false, &self.done_tx, &self.wake);
    }

    /// Forgets an item that has left the bin.
    pub fn forget(&mut self, id: Uuid) {
        self.drop_full(id);
        self.small_readers.drop_waiting(|job| job.id == id);
        if let Some(stamp) = self.stamps.remove(&id) {
            stamp.wanted.let_go();
        }
        self.files.remove(&id);
        self.changed.remove(&id);
        self.stored.remove(&id);
        self.small_changes += u64::from(self.small.remove(&id).is_some());
        self.had_small.remove(&id);
        self.whole.remove(&id);
        self.small_coming.remove(&id);
        self.short.remove(&id);
        if self.on_screen == Some(id) {
            self.on_screen = None;
        }
    }

    /// True when the screens were last handed a kept full-size picture, so a new small copy of
    /// the item on screen changes nothing there. (A video's still, or a picture no larger than
    /// its small copy, is its small copy, and changes with it.)
    pub fn screens_have_full(&self) -> bool {
        self.screens_full
    }

    /// True when an item's whole picture is there for the screens: kept, or its small copy.
    fn has_full(&self, id: Uuid, path: &Path) -> bool {
        crate::media::is_video(path) || self.whole.contains(&id) || self.full.iter().any(|kept| kept.id == id)
    }

    /// The picture for the screens of the item on screen (`None` when there is none), which is
    /// kept while it is there. Its full-size picture if it is kept; otherwise its small copy
    /// stands in, and the full one is read at once, before anything else (whatever was waiting
    /// to be read for the screens before isn't on them any more). A video shows its still only
    /// until its first picture comes, so the small copy does.
    pub fn for_screens(&mut self, live: Option<(Uuid, &Path)>) -> Option<Picture> {
        self.on_screen = live.map(|(id, _)| id);
        self.screens_full = false;
        let (id, path) = live?;
        if self.has_full(id, path) {
            self.clock += 1;
            let clock = self.clock;
            if let Some(kept) = self.full.iter_mut().find(|kept| kept.id == id) {
                kept.used = clock;
                self.screens_full = true;
                return Some(kept.picture.clone());
            }
            return self.small.get(&id).cloned();
        }
        if !self.full_waits(id) && !self.full_refused.contains(&id) {
            self.full_short = None;
            let dropped = self
                .full_reader
                .drop_waiting(|job| job.want != Want::Small && (job.want == Want::FullNow || job.id == id));
            for gone in dropped {
                self.full_coming.remove(&gone);
            }
            if self.full_coming.insert(id) {
                let stamp = self.stamps.entry(id).or_default().clone();
                let job = Job { id, path: path.to_owned(), want: Want::FullNow, stamp };
                self.full_reader.push(job, true, &self.done_tx, &self.wake);
                self.asked = Some((id, Instant::now()));
            }
        }
        self.small.get(&id).cloned()
    }

    /// Whether the memory for an item's full-size picture wasn't there, and its next try is to come.
    fn full_waits(&self, id: Uuid) -> bool {
        self.full_short.is_some_and(|(short, at)| short == id && at > Instant::now())
    }

    /// Notes that an item's full-size picture has come, or never can.
    fn full_settled(&mut self, id: Uuid) {
        self.full_short = self.full_short.filter(|(short, _)| *short != id);
        self.full_short_said = self.full_short_said.filter(|said| *said != id);
    }

    /// How long the small copy stood in on the screens for an item whose full-size picture has
    /// just come, if it was asked for there.
    pub fn stood_in(&mut self, id: Uuid) -> Option<std::time::Duration> {
        let (asked, since) = self.asked?;
        (asked == id).then(|| {
            self.asked = None;
            since.elapsed()
        })
    }

    /// Has an item's full-size picture read ahead, for an item about to go on screen, unless it
    /// is kept or being read already. Only the newest item asked for waits to be read.
    pub fn read_ahead(&mut self, id: Uuid, path: &Path) {
        if self.has_full(id, path)
            || self.full_coming.contains(&id)
            || self.full_refused.contains(&id)
            || self.full_waits(id)
        {
            return;
        }
        for gone in self.full_reader.drop_waiting(|job| job.want == Want::FullAhead) {
            self.full_coming.remove(&gone);
        }
        self.full_coming.insert(id);
        let stamp = self.stamps.entry(id).or_default().clone();
        let job = Job { id, path: path.to_owned(), want: Want::FullAhead, stamp };
        self.full_reader.push(job, false, &self.done_tx, &self.wake);
    }

    /// Whether the best there is to show of an item is there: its whole picture, or, where that can't
    /// be read (or there is no memory for it just now), its small copy.
    pub fn settled(&self, id: Uuid, path: &Path) -> bool {
        self.has_full(id, path) || self.full_refused.contains(&id) || self.full_short_said == Some(id)
    }

    /// Keeps a full-size picture, letting go of the one shown longest ago past [`FULL_KEPT`]
    /// (never the one on screen, nor this one).
    fn keep_full(&mut self, id: Uuid, picture: Picture, stamp: u64) {
        self.full_settled(id);
        self.full.retain(|kept| kept.id != id);
        self.clock += 1;
        self.full.push(Kept { id, picture, used: self.clock, stamp });
        while self.full.len() > FULL_KEPT {
            let on_screen = self.on_screen;
            let oldest = self
                .full
                .iter()
                .enumerate()
                .filter(|(_, kept)| kept.id != id && Some(kept.id) != on_screen)
                .min_by_key(|(_, kept)| kept.used)
                .map(|(at, _)| at);
            let Some(at) = oldest else { break };
            self.full.remove(at);
        }
    }

    /// Takes in what the readers have read since the last look.
    pub fn take_arrived(&mut self) -> Vec<Arrived> {
        let mut arrived = Vec::new();
        while let Ok(read) = self.done_rx.try_recv() {
            let (id, length) = (read.id, read.length);
            let came = self.arrived(read);
            let small = matches!(came, Some(Arrived::Small(_)));
            arrived.extend(came);
            if small {
                arrived.push(Arrived::Length(id, length));
            }
        }
        arrived
    }

    /// Takes in one reading; one asked for before the item's file was read anew, or for an item
    /// that has left the bin, is let go.
    fn arrived(&mut self, read: Read) -> Option<Arrived> {
        let id = read.id;
        if self.stamps.get(&id).is_none_or(|stamp| stamp.at != read.stamp) {
            return None;
        }
        match read.want {
            Want::Small => {
                self.small_coming.remove(&id);
                // Another file than the one read before, even if what came between was refused.
                let before = self.files.get(&id).copied();
                if before.zip(read.file).is_some_and(|(before, now)| !before.same_file(now)) {
                    self.changed.insert(id);
                }
                // The same one: its drive was away, or this is its copy in the library, and its kept
                // full-size picture is still good.
                let same = before.is_some() && read.file.is_some() && !self.changed.contains(&id);
                self.files.extend(read.file.map(|file| (id, file)));
                self.stored.extend(read.stored.map(|size| (id, size)));
                match read.result {
                    Ok((picture, whole)) => {
                        self.short.remove(&id);
                        if self.small.insert(id, picture).is_some() {
                            self.had_small.insert(id);
                        }
                        self.small_changes += 1;
                        if whole {
                            self.whole.insert(id);
                        } else {
                            self.whole.remove(&id);
                        }
                        // A full-size picture of the file as it was before is let go (the screens
                        // then take the new small copy, and the new full-size picture is read).
                        if same {
                            self.full.iter_mut().filter(|kept| kept.id == id).for_each(|kept| kept.stamp = read.stamp);
                        } else if self.full.iter().any(|kept| kept.id == id && kept.stamp != read.stamp) {
                            self.drop_full(id);
                        }
                        Some(Arrived::Small(id))
                    }
                    Err(problem) => {
                        let at = Instant::now() + SHORT_LOOK_EVERY;
                        let was = if problem.passing {
                            self.short.insert(id, (problem.said.clone(), at))
                        } else {
                            self.short.remove(&id)
                        };
                        if problem.passing && was.is_none() {
                            crate::applog::event("media", &problem.said);
                        }
                        Some(Arrived::Refused(id, problem.said, read.gone))
                    }
                }
            }
            Want::Length => Some(Arrived::Length(id, read.length)),
            Want::FullNow | Want::FullAhead => {
                self.full_coming.remove(&id);
                match read.result {
                    Ok((picture, _)) => {
                        self.keep_full(id, picture, read.stamp);
                        Some(Arrived::Full(id))
                    }
                    Err(problem) => {
                        if !problem.passing || self.full_short_said != Some(id) {
                            let said = &problem.said;
                            crate::applog::event("media", &format!("could not read the full-size picture: {said}"));
                        }
                        if !problem.passing {
                            self.full_settled(id);
                            self.full_refused.insert(id);
                            return read.gone.then_some(Arrived::Gone(id));
                        }
                        self.full_short_said = Some(id);
                        if self.on_screen == Some(id) {
                            self.full_short = Some((id, Instant::now() + SHORT_LOOK_EVERY));
                        }
                        None
                    }
                }
            }
        }
    }

    /// How many full-size pictures are kept.
    #[cfg(test)]
    fn full_kept(&self) -> Vec<Uuid> {
        self.full.iter().map(|kept| kept.id).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_small_copy_coming_or_going_is_counted() {
        let mut pictures = BinPictures::new(|| {});
        let (id, other) = (Uuid::new_v4(), Uuid::new_v4());
        let start = pictures.small_changes();
        pictures.set_small(id, picture(4), true);
        assert_eq!(pictures.small_changes(), start + 1);
        pictures.forget(other);
        assert_eq!(pictures.small_changes(), start + 1, "it had none");
        pictures.forget(id);
        assert_eq!(pictures.small_changes(), start + 2);
        // One a reader has read.
        pictures.read(id, Path::new("/no/such/picture.png"));
        let stamp = pictures.stamps[&id].at;
        let result = Ok((picture(4), true));
        pictures.arrived(Read {
            id,
            stamp,
            want: Want::Small,
            result,
            length: None,
            file: None,
            stored: None,
            gone: false,
        });
        assert_eq!(pictures.small_changes(), start + 3);
    }

    /// The first reading of an item is told from one of its file read anew.
    #[test]
    fn an_item_read_anew_is_known_to_have_had_a_small_copy() {
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        let read = |pictures: &mut BinPictures| {
            pictures.read(id, Path::new("/no/such/picture.png"));
            let stamp = pictures.stamps[&id].at;
            let result = Ok((picture(4), true));
            let (length, file, stored) = (None, None, None);
            let came =
                pictures.arrived(Read { id, stamp, want: Want::Small, result, length, file, stored, gone: false });
            assert_eq!(came, Some(Arrived::Small(id)));
            pictures.had_small(id)
        };
        assert!(!read(&mut pictures), "just added");
        assert!(read(&mut pictures), "its file was read anew");
        pictures.forget(id);
        assert!(!read(&mut pictures), "it left the bin, and is there again");
    }

    /// A file that has changed since it was read is told from the same one read again, also when a reading
    /// between the two was refused; and a full-size picture is kept only for the same file.
    #[test]
    fn a_file_that_has_changed_is_told_from_the_same_one_read_again() {
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        let read = |pictures: &mut BinPictures, len: u64| {
            pictures.read(id, Path::new("/no/such/picture.png"));
            let stamp = pictures.stamps[&id].at;
            let file = serde_json::from_value(serde_json::json!({"len": len, "changed": 1})).unwrap();
            let (result, length, stored) = (Ok((picture(4), false)), None, None);
            let read = Read { id, stamp, want: Want::Small, result, length, file: Some(file), stored, gone: false };
            pictures.arrived(read);
            (pictures.full_kept().len(), pictures.take_changed(id))
        };
        assert_eq!(read(&mut pictures, 5), (0, false), "read for the first time");
        let stamp = pictures.stamps[&id].at;
        pictures.keep_full(id, picture(8), stamp);
        assert_eq!(read(&mut pictures, 5), (1, false), "its drive was away");
        pictures.read(id, Path::new("/no/such/picture.png"));
        let stamp = pictures.stamps[&id].at;
        let file = serde_json::from_value(serde_json::json!({"len": 9, "changed": 1})).unwrap();
        let (result, length, stored) = (Err(String::new().into()), None, None);
        pictures.arrived(Read { id, stamp, want: Want::Small, result, length, file: Some(file), stored, gone: false });
        assert_eq!(pictures.full_kept().len(), 1, "refused, what there is stays");
        assert_eq!(read(&mut pictures, 9), (0, true), "another file");
        assert_eq!(read(&mut pictures, 9), (0, false), "said once");
    }

    /// A stick keeps the times of its files less exactly than the computer's disk: the copy of a picture in
    /// the library is the same file all the same, and so is a stick's of one from the computer.
    #[test]
    fn a_time_kept_less_exactly_is_the_same_files() {
        let stamp = |len: u64, changed: u64| -> Stamp {
            serde_json::from_value(serde_json::json!({"len": len, "changed": changed})).unwrap()
        };
        let exact = stamp(5, 1_766_000_001_234_567_890);
        for kept in [1_766_000_001_234_567_800, 1_766_000_001_230_000_000, 1_766_000_001_000_000_000] {
            assert!(exact.same_file(stamp(5, kept)) && stamp(5, kept).same_file(exact), "{kept}");
        }
        assert!(exact.same_file(stamp(5, 1_766_000_000_000_000_000)), "FAT, down to two seconds");
        assert!(exact.same_file(stamp(5, 1_766_000_002_000_000_000)), "and up");
        assert!(!exact.same_file(stamp(5, 1_766_000_004_000_000_000)));
        assert!(!exact.same_file(stamp(6, 1_766_000_001_234_567_890)), "another size");
        assert!(!exact.same_file(stamp(5, 1_766_000_001_734_567_891)), "saved again half a second later");
    }

    fn picture(side: u32) -> Picture {
        Picture::from_rgba(side, side, vec![0; (side * side * 4) as usize]).unwrap()
    }

    fn quiet() -> BinPictures {
        BinPictures::new(|| {})
    }

    /// As many readers at work, none of them in an operation on its file.
    fn at_work(readers: usize) -> Vec<AtWork> {
        (0..readers).map(|_| AtWork { reader: 0, at: AtFile::default() }).collect()
    }

    /// A reader in an operation on a file that isn't answered until what it gives is dropped.
    fn hanging() -> (AtWork, Sender<()>) {
        let (end, ended) = channel::<()>();
        let (said, at) = channel();
        std::thread::spawn(move || {
            at_file::ask(|| {
                said.send(AtFile::mine()).unwrap();
                let _ = ended.recv();
            });
        });
        (AtWork { reader: 0, at: at.recv().unwrap() }, end)
    }

    /// A reader whose file doesn't answer is left behind, and another reads what waits, but only so many
    /// times: then it is said.
    #[test]
    fn a_reader_whose_file_never_answers_leaves_its_place_to_another() {
        let mut pictures = quiet();
        let within = pictures.full_reader.answers_within;
        let path = Path::new("/x/none.png");
        let line = Arc::clone(&pictures.full_reader.queue);
        let mut ends = Vec::new();
        let mut hang = || {
            let (reader, end) = hanging();
            line.lock().unwrap().at_work = vec![reader];
            ends.push(end);
        };
        for left in 0..MOST_LEFT {
            hang();
            let began = Instant::now();
            pictures.read_ahead(Uuid::new_v4(), path);
            assert!(pictures.look_at_readers(began).is_some_and(|at| at <= Instant::now() + within), "looked at then");
            assert_eq!(line.lock().unwrap().left, left, "it has its time first");
            pictures.look_at_readers(Instant::now() + within);
            assert_eq!(line.lock().unwrap().left, left + 1);
            let read = pictures.done_rx.recv_timeout(Duration::from_secs(20)).expect("the other reads what waits");
            assert!(read.want == Want::FullAhead && read.result.is_err());
            while !line.lock().unwrap().at_work.is_empty() {
                assert!(began.elapsed() < Duration::from_secs(20), "it ends once nothing waits");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(pictures.stuck_told(Instant::now() + within).is_none());
        }
        hang();
        pictures.read_ahead(Uuid::new_v4(), path);
        let later = Instant::now() + within;
        assert_eq!(pictures.look_at_readers(later), None);
        assert_eq!(line.lock().unwrap().jobs.len(), 1, "it waits");
        assert!(pictures.stuck_told(Instant::now()).is_none() && pictures.stuck_told(later).is_some());
    }

    /// A reader that only takes long (unpacking a large picture, or waiting for its turn to) isn't left
    /// behind however long it does, and nothing is said of its file. It is looked at again.
    #[test]
    fn a_reader_that_only_takes_long_keeps_its_place() {
        let mut pictures = quiet();
        let line = Arc::clone(&pictures.full_reader.queue);
        line.lock().unwrap().left = MOST_LEFT - 1;
        line.lock().unwrap().at_work = at_work(1);
        pictures.read_ahead(Uuid::new_v4(), Path::new("/x/none.png"));
        let later = Instant::now() + Duration::from_secs(3600);
        assert!(pictures.look_at_readers(later).is_some_and(|at| at > later));
        assert_eq!(line.lock().unwrap().left, MOST_LEFT - 1);
        assert_eq!(line.lock().unwrap().jobs.len(), 1, "the next waits for it");
        line.lock().unwrap().left = MOST_LEFT;
        assert!(pictures.stuck_told(later).is_none());
    }

    /// One left behind whose file answers after all ends, and gives back its place among those.
    #[test]
    fn a_reader_left_behind_ends_when_its_file_answers() {
        let queue = Mutex::new(Line { left: 1, ..Line::default() });
        let (done, _read) = channel();
        read_all(&queue, 1, false, &done, &(Arc::new(|| {}) as Wake));
        assert_eq!(queue.lock().unwrap().left, 0);
    }

    /// A full-size picture read for an item, as a reader hands it back.
    fn full_read(pictures: &BinPictures, id: Uuid, side: u32) -> Read {
        Read {
            id,
            want: Want::FullNow,
            stamp: pictures.stamps[&id].at,
            result: Ok((picture(side), false)),
            length: None,
            gone: false,
            stored: None,
            file: None,
        }
    }

    fn made_folder(name: &str) -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("softpresenter-bin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Waits for the readers until `done` says enough has come.
    fn wait_for(pictures: &mut BinPictures, mut done: impl FnMut(&[Arrived]) -> bool) -> Vec<Arrived> {
        let mut all = Vec::new();
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            all.extend(pictures.take_arrived());
            if done(&all) {
                return all;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the readers didn't finish: {all:?}");
    }

    #[test]
    fn only_a_few_full_size_pictures_are_kept_and_never_the_one_on_screen() {
        let mut pictures = quiet();
        let ids: Vec<Uuid> = (0..5).map(|_| Uuid::new_v4()).collect();
        for id in &ids {
            pictures.set_small(*id, picture(8), false);
        }
        let path = Path::new("/x/a.png");
        // The first goes on screen and stays there while the others are read.
        let read = full_read(&pictures, ids[0], 16);
        assert_eq!(pictures.arrived(read), Some(Arrived::Full(ids[0])));
        assert_eq!(pictures.for_screens(Some((ids[0], path))).map(|p| p.width()), Some(16));
        for id in &ids[1..] {
            let read = full_read(&pictures, *id, 16);
            pictures.arrived(read);
        }
        let kept = pictures.full_kept();
        assert_eq!(kept.len(), FULL_KEPT);
        assert!(kept.contains(&ids[0]), "the one on screen stays");
        assert!(kept.contains(&ids[4]) && kept.contains(&ids[3]), "then the newest");
        // Off the screen, it is let go like any other once it is the oldest.
        pictures.for_screens(None);
        for id in &ids[1..3] {
            let read = full_read(&pictures, *id, 16);
            pictures.arrived(read);
        }
        assert!(!pictures.full_kept().contains(&ids[0]));
    }

    #[test]
    fn a_reading_asked_for_before_a_file_changed_or_left_the_bin_is_let_go() {
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        pictures.set_small(id, picture(8), false);
        let stale = full_read(&pictures, id, 16);
        // The file is written over: what was being read of the old one doesn't count.
        pictures.set_small(id, picture(9), false);
        assert_eq!(pictures.arrived(stale), None);
        assert!(pictures.full_kept().is_empty());
        let fresh = full_read(&pictures, id, 16);
        pictures.forget(id);
        assert_eq!(pictures.arrived(fresh), None, "the item left the bin");
        assert!(pictures.small(id).is_none() && pictures.full_kept().is_empty());
    }

    /// A reading of a file written over, or of an item that has left the bin, is given up where it
    /// is, not only when it comes: it may hold the turn others wait for.
    #[test]
    fn a_reading_nobody_waits_for_is_given_up() {
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        pictures.set_small(id, picture(8), false);
        let first = pictures.stamps[&id].wanted.clone();
        assert!(first.still());
        pictures.set_small(id, picture(9), false);
        let second = pictures.stamps[&id].wanted.clone();
        assert!(!first.still() && second.still());
        pictures.forget(id);
        assert!(!second.still());
    }

    #[test]
    fn a_picture_written_over_on_screen_stays_until_the_new_one_has_been_read() {
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        let path = Path::new("/x/notice.png");
        pictures.set_small(id, picture(8), false);
        let read = full_read(&pictures, id, 16);
        pictures.arrived(read);
        assert_eq!(pictures.for_screens(Some((id, path))).map(|p| p.width()), Some(16));
        // Written over: until the new small copy comes, the screens keep the old picture.
        pictures.read(id, path);
        assert_eq!(pictures.for_screens(Some((id, path))).map(|p| p.width()), Some(16));
        assert!(pictures.screens_have_full());
        // Half written, it can't be read yet: still the old picture.
        let refused = Read {
            id,
            want: Want::Small,
            stamp: pictures.stamps[&id].at,
            result: Err("half written".to_owned().into()),
            length: None,
            gone: false,
            stored: None,
            file: None,
        };
        assert!(matches!(pictures.arrived(refused), Some(Arrived::Refused(..))));
        assert_eq!(pictures.for_screens(Some((id, path))).map(|p| p.width()), Some(16));
        // Read at last: the old full-size picture goes, so the screens take the new small copy
        // (the app is told the screens don't have the full one), and the new full one is read.
        pictures.read(id, path);
        let new = Read {
            id,
            want: Want::Small,
            stamp: pictures.stamps[&id].at,
            result: Ok((picture(9), false)),
            length: None,
            gone: false,
            stored: None,
            file: None,
        };
        assert_eq!(pictures.arrived(new), Some(Arrived::Small(id)));
        assert!(!pictures.screens_have_full() && pictures.full_kept().is_empty());
        assert_eq!(pictures.for_screens(Some((id, path))).map(|p| p.width()), Some(9));
        assert!(pictures.full_coming.contains(&id));
        // At the start the full-size picture can come before the small copy: the same file, kept.
        let other = Uuid::new_v4();
        pictures.read(other, Path::new("/x/none.png"));
        let stamp = pictures.stamps[&other].at;
        pictures.arrived(Read {
            id: other,
            want: Want::FullNow,
            stamp,
            result: Ok((picture(16), false)),
            length: None,
            gone: false,
            stored: None,
            file: None,
        });
        pictures.arrived(Read {
            id: other,
            want: Want::Small,
            stamp,
            result: Ok((picture(8), false)),
            length: None,
            gone: false,
            stored: None,
            file: None,
        });
        assert!(pictures.full_kept().contains(&other));
    }

    #[test]
    fn the_screens_get_the_small_copy_until_the_full_size_picture_is_read() {
        let dir = made_folder("full");
        let (big, tiny) = (dir.join("big.png"), dir.join("tiny.png"));
        image::RgbaImage::from_pixel(2000, 1000, image::Rgba([200, 10, 10, 255])).save(&big).unwrap();
        image::RgbaImage::from_pixel(100, 50, image::Rgba([10, 10, 200, 255])).save(&tiny).unwrap();
        let mut pictures = quiet();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        pictures.read(a, &big);
        pictures.read(b, &tiny);
        assert!(pictures.small_coming.contains(&a) && pictures.any_coming());
        wait_for(&mut pictures, |all| all.contains(&Arrived::Small(a)) && all.contains(&Arrived::Small(b)));
        assert!(!pictures.any_coming());
        assert_eq!(pictures.small(a).map(|p| (p.width(), p.height())), Some((crate::media::SMALL_SIDE, 480)));
        // On screen: the small copy stands in, and the full-size picture is read.
        let first = pictures.for_screens(Some((a, &big))).unwrap();
        assert_eq!(first.width(), crate::media::SMALL_SIDE);
        assert!(!pictures.has_full(a, &big) && !pictures.screens_have_full());
        wait_for(&mut pictures, |all| all.contains(&Arrived::Full(a)));
        assert_eq!(pictures.for_screens(Some((a, &big))).map(|p| p.width()), Some(2000));
        assert!(pictures.screens_have_full());
        // A picture no bigger than its small copy is its own full-size picture: nothing more is read.
        assert!(pictures.has_full(b, &tiny));
        assert_eq!(pictures.for_screens(Some((b, &tiny))).map(|p| p.width()), Some(100));
        assert!(pictures.full_coming.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A file that isn't there (a drive not plugged in, a library carried to another computer)
    /// is said to be gone, apart from one that is there and can't be read.
    #[test]
    fn a_file_that_isnt_there_is_said_to_be_gone() {
        let dir = made_folder("gone");
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        pictures.read(id, &dir.join("on a drive not plugged in.png"));
        let all = wait_for(&mut pictures, |all| !all.is_empty());
        assert!(matches!(&all[..], [Arrived::Refused(got, _, true)] if *got == id), "{all:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_cant_be_read_says_so_and_its_full_size_picture_isnt_asked_for_again() {
        let dir = made_folder("broken");
        let broken = dir.join("broken.png");
        std::fs::write(&broken, b"not a picture").unwrap();
        let mut pictures = quiet();
        let id = Uuid::new_v4();
        pictures.read(id, &broken);
        let all = wait_for(&mut pictures, |all| !all.is_empty());
        // It is there: unreadable, not gone.
        assert!(
            matches!(&all[..], [Arrived::Refused(got, why, false)] if *got == id && why.contains("could not be opened")),
            "{all:?}"
        );
        // Asked for on screen, it is tried once; a second ask doesn't read it again.
        assert!(pictures.for_screens(Some((id, &broken))).is_none());
        let started = Instant::now();
        while pictures.full_coming.contains(&id) && started.elapsed() < Duration::from_secs(10) {
            pictures.take_arrived();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pictures.full_refused.contains(&id));
        pictures.for_screens(Some((id, &broken)));
        assert!(!pictures.full_coming.contains(&id));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A full-size picture whose file has gone is told of, for its item to be marked, and the one kept of
    /// a file that comes back as it was stays: the screens don't go soft while it is read again.
    #[test]
    fn a_picture_whose_drive_has_gone_is_told_of_and_the_one_on_screen_stays_sharp_when_it_is_back() {
        let dir = made_folder("away");
        let file = dir.join("hall.png");
        std::fs::write(&file, b"as it is").unwrap();
        let mut pictures = quiet();
        let (id, none) = (Uuid::new_v4(), Path::new("/x/none.png"));
        let read = |pictures: &BinPictures, want, result, gone| Read {
            id,
            want,
            stamp: pictures.stamps[&id].at,
            result,
            length: None,
            gone,
            stored: None,
            file: Stamp::of(&file).filter(|_| want == Want::Small),
        };
        pictures.new_stamp(id);
        let small = read(&pictures, Want::Small, Ok((picture(8), false)), false);
        pictures.arrived(small);
        assert!(!pictures.settled(id, none), "its full-size picture is still to be read");
        let gone = read(&pictures, Want::FullAhead, Err("not there".to_owned().into()), true);
        assert_eq!(pictures.arrived(gone), Some(Arrived::Gone(id)));
        assert!(pictures.settled(id, none) && pictures.small(id).is_some());
        // There again, with its full-size picture kept.
        pictures.new_stamp(id);
        pictures.stop_full_reads(id);
        let full = read(&pictures, Want::FullNow, Ok((picture(9), false)), false);
        pictures.arrived(full);
        pictures.new_stamp(id);
        let again = read(&pictures, Want::Small, Ok((picture(8), false)), false);
        assert_eq!(pictures.arrived(again), Some(Arrived::Small(id)));
        assert_eq!(pictures.full_kept(), [id], "the same file");
        // Written over, it is let go as ever.
        std::fs::write(&file, b"another picture").unwrap();
        pictures.new_stamp(id);
        let other = read(&pictures, Want::Small, Ok((picture(8), false)), false);
        pictures.arrived(other);
        assert!(pictures.full_kept().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What this computer hadn't the memory for just then isn't taken for a picture that can't be
    /// read: it is asked for again, a while later or as it goes on screen anew.
    #[test]
    fn a_picture_there_was_no_memory_for_is_tried_again() {
        let mut pictures = quiet();
        let (id, path) = (Uuid::new_v4(), Path::new("/x/none.png"));
        let refused = |pictures: &BinPictures, want| Read {
            id,
            want,
            stamp: pictures.stamps[&id].at,
            result: Err(Unread { said: "none.png: not enough".to_owned(), passing: true }),
            length: None,
            gone: false,
            stored: None,
            file: None,
        };
        pictures.read(id, path);
        let read = refused(&pictures, Want::Small);
        assert!(matches!(pictures.arrived(read), Some(Arrived::Refused(..))));
        assert_eq!(pictures.short(id), Some("none.png: not enough"));
        let later = Instant::now() + SHORT_LOOK_EVERY;
        assert_eq!((pictures.short_due(Instant::now()), pictures.short_due(later)), (vec![], vec![id]));
        assert!(pictures.next_short().is_some_and(|at| at <= later));
        // There is room now.
        pictures.read(id, path);
        assert_eq!((pictures.short_due(later), pictures.next_short()), (vec![], None), "being read");
        let read = Read { result: Ok((picture(8), false)), ..refused(&pictures, Want::Small) };
        assert_eq!(pictures.arrived(read), Some(Arrived::Small(id)));
        assert_eq!(pictures.short(id), None);
        // The same for its full-size picture on the screens, where the small copy stands in.
        assert!(pictures.for_screens(Some((id, path))).is_some());
        let read = refused(&pictures, Want::FullNow);
        assert_eq!(pictures.arrived(read), None);
        assert!(!pictures.full_refused.contains(&id));
        pictures.for_screens(Some((id, path)));
        assert!(!pictures.full_coming.contains(&id), "not over and over");
        assert!(pictures.full_due(Instant::now() + SHORT_LOOK_EVERY) && !pictures.full_due(Instant::now()));
        pictures.full_short = Some((id, Instant::now()));
        pictures.for_screens(Some((id, path)));
        assert!(pictures.full_coming.contains(&id), "asked for again");
    }

    /// A picture asked for goes to the reader kept for the screens, but not behind one it is at work on,
    /// which may never end: then it is the next of the others.
    #[test]
    fn a_picture_asked_for_never_waits_behind_the_one_the_screens_reader_has() {
        let mut pictures = quiet();
        // The others are all at work, and stay so.
        pictures.small_readers.queue.lock().unwrap().at_work = at_work(SMALL_READERS);
        let [first, second, third] = [(); 3].map(|()| Uuid::new_v4());
        for id in [first, second, third] {
            pictures.read(id, Path::new("/x/none.png"));
        }
        pictures.full_reader.queue.lock().unwrap().at_work = at_work(1);
        pictures.hurry(third);
        let in_line =
            |readers: &Readers| readers.queue.lock().unwrap().jobs.iter().map(|job| job.id).collect::<Vec<_>>();
        assert_eq!(in_line(&pictures.small_readers), [third, first, second]);
        assert!(in_line(&pictures.full_reader).is_empty());
        // Not at work, it takes it at once.
        pictures.full_reader.queue.lock().unwrap().at_work.clear();
        pictures.hurry(third);
        assert_eq!(in_line(&pictures.small_readers), [first, second]);
    }

    /// Once the full-size picture of the item on screen has come, however it was asked for (or can
    /// never come), nothing is left to look at again: it was looked for at each turn of the loop.
    #[test]
    fn a_full_size_picture_that_came_is_not_tried_again() {
        let mut pictures = quiet();
        let (id, path) = (Uuid::new_v4(), Path::new("/x/none.png"));
        let read = |pictures: &BinPictures, want, result| Read {
            id,
            want,
            stamp: pictures.stamps[&id].at,
            result,
            length: None,
            gone: false,
            stored: None,
            file: None,
        };
        let short = || Err(Unread { said: "none.png: not enough".to_owned(), passing: true });
        for came in [Ok((picture(8), false)), Err("half written".to_owned().into())] {
            pictures.forget(id);
            pictures.for_screens(Some((id, path)));
            let refused = read(&pictures, Want::FullNow, short());
            pictures.arrived(refused);
            assert!(pictures.next_short().is_some());
            pictures.read_ahead(id, path);
            assert!(!pictures.full_coming.contains(&id), "its next try is to come");
            // One asked for before that comes all the same.
            let ahead = read(&pictures, Want::FullAhead, came);
            pictures.arrived(ahead);
            assert_eq!(pictures.next_short(), None);
            assert!(!pictures.full_due(Instant::now() + SHORT_LOOK_EVERY));
        }
    }

    #[test]
    fn a_new_item_on_screen_goes_before_one_still_waiting_to_be_read() {
        let mut pictures = quiet();
        // No readers are started for jobs put straight in line, so the line can be looked at.
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        for id in [a, b, c] {
            pictures.stamps.insert(id, Asked::default());
            pictures.full_coming.insert(id);
        }
        let job = |id, want| Job { id, path: PathBuf::from("/x/none.png"), want, stamp: Asked::default() };
        if let Ok(mut queue) = pictures.full_reader.queue.lock() {
            queue.at_work = at_work(1); // as if the reader were busy
            queue.jobs.push_back(job(a, Want::FullNow));
            queue.jobs.push_back(job(b, Want::FullAhead));
        }
        // c goes on screen: a, waiting for the screens, isn't wanted now; b, read ahead, still is.
        pictures.full_coming.remove(&c);
        pictures.for_screens(Some((c, Path::new("/x/c.png"))));
        let waiting: Vec<(Uuid, Want)> =
            pictures.full_reader.queue.lock().unwrap().jobs.iter().map(|job| (job.id, job.want)).collect();
        assert_eq!(waiting, vec![(c, Want::FullNow), (b, Want::FullAhead)]);
        assert!(!pictures.full_coming.contains(&a));
    }
}
