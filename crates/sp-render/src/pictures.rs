//! Pictures that slide objects show, by the file they name. The app says how a file becomes a
//! picture; each is read once and kept, so every screen shares it. What is kept is held to a
//! size that follows the computer's memory ([`keep_pictures_for`]): past it, the pictures drawn
//! longest ago are let go, and read again if they are drawn again. A picture in use never makes
//! room: one a screen, a fade or the preview shows, one lined up as next, a video's newest
//! ([`Kept::in_use`] says how that is known).
//!
//! Where slides are painted on the processor (a Raspberry Pi: [`crate::cpu`]), the painter takes a
//! picture's pixels in another form, and the copies made ready for it count in the same size. They
//! are the first to make room: one is made again by a pass over the picture's pixels, where a
//! picture is read from its file and decoded. Those of the two last paintings with pictures stay, and
//! those drawn within the last two seconds ([`READY_STAYS`]).
//! No other computer has any.
//!
//! The thread drawing the screens never reads a file: a picture it doesn't have yet is read by
//! a loader thread of its own while the screens show its small copy (or nothing), and the
//! screens are told to draw again once it is there. Reading a big photo, or taking a video's
//! still, can take a good part of a second, which the audience would see as a freeze. A file that
//! doesn't answer (its drive has gone) keeps no other from being read: [`crate::readers`].
//!
//! Something drawn small (a thumbnail, a preview) gets a small copy of the picture instead.
//! The renderer keeps every picture it draws in a texture of its own until that fills, and a
//! grid of thumbnails of full-size pages would fill it with full-size pictures: a 60-page deck
//! took a gigabyte that way.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, LockResult, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use vello::peniko::{Blob, WeakBlob};
use vello_cpu::Pixmap;

use crate::Picture;
use crate::readers::{Readers, Reads};

/// Reads the picture a file names, or `None` if it can't.
pub type Loader = fn(&str) -> Option<Picture>;

/// Reads the picture a file names no larger than the given number of pixels on its longer side
/// (decoded at that size, so a big photo is never held whole for a thumbnail), or `None` if it
/// can't.
pub type SmallLoader = fn(&str, u32) -> Option<Picture>;

/// How long after a file couldn't be read just then ([`read_it_later`]) it is read again.
const READ_AGAIN: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(10) };

/// How many bytes of pixels are kept at most, on a computer with 4 GB of memory or more and
/// where its memory isn't known: room for about sixty full-screen 1080p pictures.
const KEEP_BYTES: usize = 512 * 1024 * 1024;

/// How many are kept at most on the smallest computer: fifteen such pictures, three for a 4K
/// screen.
const KEEP_LEAST: usize = 128 * 1024 * 1024;

/// The part of a computer's memory the pictures kept may take: an eighth. A Raspberry Pi with
/// 4 GB keeps 474 MB, nearly the 512 of before, so a round of 40 full-screen 1080p pictures
/// isn't read from its files on every lap (one longer than what is kept would be: the picture
/// used longest ago is always the next one needed). The 512 were half of a computer with 1 GB.
const KEEP_PART: u64 = 8;

/// The part of what is kept at most that the small copies may take without making room for
/// others: a quarter (sixty of them are 53 MB).
const SMALL_PART: usize = 4;

/// How long a copy ready for the processor's painter stays after it was last drawn, whatever room is
/// needed. The screens, NDI, the stage, the slide ahead and the thumbnails all paint: with words that
/// scroll or build, three or more of them draw again at every refresh, and by the last paintings alone
/// each would push out the copy the next one needs, to be made again every time.
const READY_STAYS: Duration = Duration::from_secs(2);

/// How a small copy's name ends.
const SMALL_END: &str = "\u{0}small";

/// How many bytes of pixels are kept at most on a computer with this much memory.
fn keep_bytes_for(memory: Option<u64>) -> usize {
    let Some(memory) = memory else { return KEEP_BYTES };
    usize::try_from(memory / KEEP_PART).unwrap_or(KEEP_BYTES).clamp(KEEP_LEAST, KEEP_BYTES)
}

/// A picture drawn no larger than this (its longer side, in pixels) is drawn from a copy this
/// size.
pub(crate) const SMALL_SIDE: u32 = 640;

/// The most names of pictures live values put in place ([`show_picture_if_gone`]) remembered at
/// once, however many values have shown: past it, the one handed over longest ago is let go.
const MOST_VALUE_PICTURES: usize = 256;

/// The name a file's small copy is kept under.
fn small_name(file: &str) -> String {
    format!("{file}{SMALL_END}")
}

/// Whether a name is a small copy's.
fn is_small(name: &str) -> bool {
    name.ends_with(SMALL_END)
}

/// The pending key for a full-size read queued by the window. Both queues cache full-size
/// pictures under the file name, but a screen can start its read while the window's is queued.
fn window_full_name(file: &str) -> String {
    format!("{file}\u{0}window")
}

static LOADER: OnceLock<Loader> = OnceLock::new();
static SMALL_LOADER: OnceLock<SmallLoader> = OnceLock::new();
static KEPT: OnceLock<Mutex<Kept>> = OnceLock::new();
/// Files the screens draw, or are to draw next, to be read by a loader thread.
static SCREEN_QUEUE: LazyLock<PictureQueue> = LazyLock::new(|| PictureQueue::new("pictures", &SCREEN_QUEUE));
/// Files the app has read before the screens draw them ([`read_ahead`]): a round of announcements asks for
/// its next picture at each turn, and a folder of them that has gone would soon have every reader the
/// slides have waiting at one of its files.
static AHEAD_QUEUE: LazyLock<PictureQueue> = LazyLock::new(|| PictureQueue::new("pictures read ahead", &AHEAD_QUEUE));
/// A grid of thumbnails can queue many reads. The screens' reads have their own queue.
static WINDOW_QUEUE: LazyLock<PictureQueue> = LazyLock::new(|| PictureQueue::new("window pictures", &WINDOW_QUEUE));

enum PictureWork {
    Read { file: String, kind: ReadKind, stamp: u64 },
    ShrinkNdi(String, u64),
}

#[derive(Clone, Copy)]
enum ReadKind {
    /// Drawn by the screens' thread, or asked for by it.
    Screen,
    /// Read ahead for the screens by another thread. It is noted as the screens' own reading is, so a file
    /// is read once for both ([`queue_read`]).
    Ahead,
    WindowFull,
    WindowSmall,
}

impl ReadKind {
    fn queue(self) -> &'static PictureQueue {
        match self {
            Self::Screen => &SCREEN_QUEUE,
            Self::Ahead => &AHEAD_QUEUE,
            Self::WindowFull | Self::WindowSmall => &WINDOW_QUEUE,
        }
    }

    fn pending_key(self, file: &str) -> String {
        match self {
            Self::Screen | Self::Ahead => file.to_owned(),
            Self::WindowFull => window_full_name(file),
            Self::WindowSmall => small_name(file),
        }
    }
}

/// How long a file may take to answer, while others wait to be read, before its reader is left behind:
/// as long as the app waits for a video's first picture.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

type Said = Box<dyn Fn(&str) + Send + Sync>;
static WATCHED_BY: OnceLock<(Duration, Said)> = OnceLock::new();

/// Says how long a file may take to answer before the pictures after it are read by another reader, and
/// who is told, on any thread, when one hasn't, or when the others have to wait ([`pictures_stuck`]). Set
/// once, when the app starts; without it ten seconds, and nobody.
pub fn watch_picture_readers(answers_within: Duration, said: impl Fn(&str) + Send + Sync + 'static) {
    let _ = WATCHED_BY.set((answers_within, Box::new(said)));
}

/// Whether pictures wait to be read until a file answers: as many readers as may be are left behind at
/// files that don't.
pub fn pictures_stuck(now: Instant) -> bool {
    [&SCREEN_QUEUE, &AHEAD_QUEUE, &WINDOW_QUEUE].into_iter().any(|queue| queue.readers.stuck(now))
}

/// One reader and what waits for it, looked at by time ([`PictureQueue::look`]).
struct PictureQueue {
    readers: Readers<PictureWork, PictureReads>,
    /// Whether a thread waits to look at it again.
    looked_at: Mutex<bool>,
}

struct PictureReads {
    queue: &'static LazyLock<PictureQueue>,
}

impl Reads<PictureWork> for PictureReads {
    fn read(&self, work: PictureWork) {
        match work {
            PictureWork::Read { file, kind, stamp } => read_into_kept(&file, kind, stamp),
            PictureWork::ShrinkNdi(source, revision) => shrink_stopped_ndi(&source, revision),
        }
        // (Nobody may be looking any more, if this one's file kept the others waiting until now.)
        self.queue.look();
    }

    /// On a thread of its own: whoever puts a file in line, the screens' thread too, holds the pictures kept
    /// meanwhile, and a log on a disk that has stalled takes its time. (Said a few times at most.)
    fn say(&self, said: &str) {
        if let Some((_, say)) = WATCHED_BY.get() {
            let said = said.to_owned();
            let _ = std::thread::Builder::new().name("late pictures".to_owned()).spawn(move || say(&said));
        }
    }

    fn look_again(&self) {
        self.queue.look();
    }
}

impl PictureQueue {
    fn new(name: &'static str, queue: &'static LazyLock<PictureQueue>) -> Self {
        let within = WATCHED_BY.get().map_or(ANSWERS_WITHIN, |(within, _)| *within);
        Self { readers: Readers::new(name, 1, within, PictureReads { queue }), looked_at: Mutex::new(false) }
    }

    fn push(&'static self, work: PictureWork) {
        self.push_at(work, false);
    }

    /// Puts it in line, at its head when `first`.
    fn push_at(&'static self, work: PictureWork, first: bool) {
        if self.readers.push(work, first).is_some() {
            self.look();
        }
    }

    /// Takes the reading with this stamp out of the line. False if it isn't there: a reader is at it.
    fn take_waiting(&self, stamp: u64) -> bool {
        let mut line = self.readers.queue.lock().unwrap_or_else(PoisonError::into_inner);
        let ours = |work: &PictureWork| matches!(work, PictureWork::Read { stamp: theirs, .. } if *theirs == stamp);
        let at = line.jobs.iter().position(ours);
        at.and_then(|at| line.jobs.remove(at)).is_some()
    }

    /// Looks whether its reader's file answers, and while others wait has it looked at again when it is
    /// due: nothing else may happen meanwhile (what waits is asked for once).
    fn look(&'static self) {
        let mut looked_at = self.looked_at.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(mut due) = self.readers.look(Instant::now()) else { return };
        if *looked_at {
            return;
        }
        let looks = std::thread::Builder::new().name("late pictures".to_owned()).spawn(move || {
            loop {
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                let mut looked_at = self.looked_at.lock().unwrap_or_else(PoisonError::into_inner);
                let Some(next) = self.readers.look(Instant::now()) else {
                    *looked_at = false;
                    return;
                };
                due = next;
            }
        });
        *looked_at = looks.is_ok();
    }
}

static ON_LOADED: Mutex<Option<crate::fonts::Loaded>> = Mutex::new(None);
type WindowLoaded = Box<dyn Fn(&str) + Send + Sync>;
static WINDOW_LOADED: OnceLock<WindowLoaded> = OnceLock::new();

thread_local! {
    /// Whether this thread only draws pictures already kept (the screens' thread).
    static KEPT_ONLY: Cell<bool> = const { Cell::new(false) };
    /// Picture files the current window drawing is waiting for.
    static WINDOW_PENDING: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
    /// How long this thread has waited, in all, for the locks every thread that draws shares
    /// (the pictures kept, the font files read).
    static LOCK_WAITS: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    /// Whether the file this thread reads could be read later ([`read_it_later`]).
    static LATER: Cell<bool> = const { Cell::new(false) };
}

/// Said by a [`Loader`] or [`SmallLoader`] before it gives nothing for a file with nothing wrong
/// with it, that this computer hadn't the memory for just then: it isn't kept as missing but
/// stays on its way, and is read again.
pub fn read_it_later() {
    LATER.with(|later| later.set(true));
}

/// Takes one of the locks every thread that draws shares, adding the time it waited for it to
/// this thread's [`lock_waits`].
///
/// Always `Ok`: a lock a thread panicked while holding is taken all the same, and no longer
/// marked. What these locks keep (the pictures read, the font files read) is changed one entry
/// at a time, so a thread that died part-way left at worst one entry or the count of bytes a
/// little out, never something unsafe to read. Left marked, the pictures' lock failed every
/// taker for the rest of the run: nothing was kept or found any more, so each drawing read its
/// pictures' files again, on the screens' thread too, and a video's or web page's newest picture
/// was never found; the screens' thread starting over after a fault (`sp-app`'s `output.rs`)
/// would have come back to that.
pub(crate) fn timed_lock<T>(lock: &Mutex<T>) -> LockResult<MutexGuard<'_, T>> {
    let asked = Instant::now();
    let taken = lock.lock().or_else(|poisoned| {
        lock.clear_poison();
        Ok(poisoned.into_inner())
    });
    LOCK_WAITS.with(|waits| waits.set(waits.get() + asked.elapsed()));
    taken
}

/// How long the calling thread has waited, in all, for the locks every thread that draws
/// shares: the pictures kept and the font files read. Another thread holding one while it does
/// something slow would show here; the screens' thread reads it to say where a hold-up went.
pub fn lock_waits() -> Duration {
    LOCK_WAITS.with(Cell::get)
}

/// Says how a picture object's file is read. Set once, when the app starts.
pub fn set_picture_loader(loader: Loader) {
    let _ = LOADER.set(loader);
}

/// Says how a picture object's file is read for a small copy. Set once, when the app starts;
/// without it a file is read whole and shrunk.
pub fn set_small_picture_loader(loader: SmallLoader) {
    let _ = SMALL_LOADER.set(loader);
}

/// Says how much memory this computer has, where that is known: what is kept follows it (an
/// eighth, no less than 128 MB and no more than 512). Called once, when the app starts; without
/// it 512 MB are kept.
pub fn keep_pictures_for(memory: Option<u64>) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept) {
        kept.limit = keep_bytes_for(memory);
    }
}

/// Wakes the operator's window when a file read by the picture loader has finished.
pub fn set_window_picture_waker(wake: impl Fn(&str) + Send + Sync + 'static) {
    let _ = WINDOW_LOADED.set(Box::new(wake));
}

/// Draws with cached pictures and queues any missing ones. Returns the files still needed
/// by the drawing so the window can redraw it when one of those reads finishes.
pub fn with_async_pictures<R>(draw: impl FnOnce() -> R) -> (R, HashSet<String>) {
    struct Restore(Option<HashSet<String>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            WINDOW_PENDING.with(|pending| pending.replace(self.0.take()));
        }
    }
    let _restore = Restore(WINDOW_PENDING.with(|pending| pending.replace(Some(HashSet::new()))));
    let drawn = draw();
    let pending = WINDOW_PENDING.with(|pending| pending.take().unwrap_or_default());
    (drawn, pending)
}

/// Reads a file's picture for a small copy: at that size if the app says how, else whole and
/// shrunk, the whole one let go at once.
fn read_small(file: &str) -> Option<Picture> {
    match SMALL_LOADER.get() {
        Some(load) => load(file, SMALL_SIDE).map(|small| small.shrunk(SMALL_SIDE)),
        None => LOADER.get().and_then(|load| load(file)).map(|full| full.shrunk(SMALL_SIDE)),
    }
}

/// Says this thread draws only pictures and fonts already read, never reading a file itself: a
/// picture or a font not read yet is read by a loader thread meanwhile, and `loaded` is called
/// once it is there, so the thread can draw again. For the thread that draws the screens.
pub fn draw_kept_only(loaded: impl Fn() + Send + Sync + 'static) {
    KEPT_ONLY.with(|only| only.set(true));
    let loaded: crate::fonts::Loaded = std::sync::Arc::new(loaded);
    crate::fonts::read_fonts_elsewhere(loaded.clone());
    if let Ok(mut on_loaded) = ON_LOADED.lock() {
        *on_loaded = Some(loaded);
    }
}

/// Has the pictures a slide shows read ahead, on a loader thread, so they are kept by the
/// time it goes on screen: the screens' thread asks for the next slide's. Those any other thread asks
/// for (the announcements') have a loader thread of their own, so that files of theirs that don't answer
/// leave the slides' alone.
///
/// They are lined up from here on: kept, however long the slide before stays on and whatever
/// else is read meanwhile, until the same thread has asked for two other slides' (the one
/// before stays, for the app's own thread asks for the announcement going on and then for the
/// one after it).
pub fn read_ahead(slide: &sp_model::Slide) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    let Ok(mut kept) = timed_lock(kept) else { return };
    let kind = if kept_only() { ReadKind::Screen } else { ReadKind::Ahead };
    let mut files = Vec::new();
    for object in &slide.objects {
        // (A value's picture is no file to read, and is handed over again by each drawing.)
        if let sp_model::ObjectKind::Image { file, .. } = &object.kind
            && !is_value_key(file)
        {
            if !kept.pictures.contains_key(file.as_str()) && !kept.live.contains(file.as_str()) {
                queue_read(&mut kept, file, kind, false);
            }
            files.push(file.clone());
        }
    }
    kept.line_up(kept_only(), files);
}

/// True while a file's picture is being read by the loader thread (so it is drawn as nothing
/// for now, not as a picture that can't be read).
pub(crate) fn coming(file: &str) -> bool {
    WINDOW_PENDING.with(|pending| pending.borrow().as_ref().is_some_and(|pending| pending.contains(file)))
        || KEPT.get().and_then(|kept| timed_lock(kept).ok()).is_some_and(|kept| kept.reading.contains_key(file))
}

/// Has a loader thread read a file, unless one is reading it already: before what waits already when it is
/// `drawn` by the screens now.
///
/// One the screens' thread asks for that still waits to be read ahead is read for the screens instead: it
/// may wait there behind a file that doesn't answer. One a reader is at stays with that reader, so a file that
/// hangs doesn't hold up another. And once nothing read ahead goes on, as too many files don't answer, what
/// waits there stays, for it is likely to hang as well (a round of a folder that has gone): its small copy is
/// drawn until one answers, and then it is read and the screens are told, or it is taken over when drawn.
fn queue_read(kept: &mut Kept, file: &str, kind: ReadKind, drawn: bool) {
    // An outstanding full-size read also makes the small copy.
    if let Some(&stamp) = kept.reading.get(file) {
        if matches!(kind, ReadKind::Screen)
            && (!AHEAD_QUEUE.readers.stuck(Instant::now()) && AHEAD_QUEUE.take_waiting(stamp)
                || drawn && SCREEN_QUEUE.take_waiting(stamp))
        {
            SCREEN_QUEUE.push_at(PictureWork::Read { file: file.to_owned(), kind, stamp }, drawn);
        }
        return;
    }
    let key = kind.pending_key(file);
    if kept.reading.contains_key(&key)
        || matches!(kind, ReadKind::WindowSmall) && kept.reading.contains_key(&window_full_name(file))
    {
        return;
    }
    kept.read_stamp += 1;
    let stamp = kept.read_stamp;
    kept.reading.insert(key, stamp);
    kind.queue().push_at(PictureWork::Read { file: file.to_owned(), kind, stamp }, drawn);
}

/// On the loader thread: reads a file, keeps its picture and small copy, and says it is there.
fn read_into_kept(file: &str, kind: ReadKind, stamp: u64) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    let small_key = small_name(file);
    let key = kind.pending_key(file);
    let small = matches!(kind, ReadKind::WindowSmall);
    if timed_lock(kept).is_ok_and(|kept| kept.reading.get(&key) == Some(&stamp)) {
        let read = std::panic::catch_unwind(|| {
            let full = timed_lock(kept).ok().and_then(|mut kept| {
                // A read may outlast playback. Only a still can be kept as the file's picture.
                if kept.live.contains(file) { None } else { kept.get(file) }
            });
            if small {
                match full.flatten() {
                    Some(full) => Some(full.shrunk(SMALL_SIDE)),
                    None => read_small(file),
                }
            } else {
                full.unwrap_or_else(|| LOADER.get().and_then(|load| load(file)))
            }
        })
        .unwrap_or_default();
        if LATER.with(Cell::take) {
            read_again(file, kind, stamp);
            return;
        }
        let copy = if small { None } else { read.as_ref().map(|full| full.shrunk(SMALL_SIDE)) };
        if let Ok(mut kept) = timed_lock(kept)
            && kept.reading.get(&key) == Some(&stamp)
        {
            kept.reading.remove(&key);
            // A video's newest frame shown in its place meanwhile wins over its still.
            if !kept.live.contains(file) {
                if small {
                    if read.is_some() || !kept.pictures.contains_key(&small_key) {
                        kept.insert(&small_key, read);
                    }
                } else if read.is_some() || !kept.pictures.contains_key(file) {
                    if let Some(copy) = copy {
                        kept.insert(&small_key, Some(copy));
                    }
                    kept.insert(file, read);
                }
            }
        }
    }
    if matches!(kind, ReadKind::Screen | ReadKind::Ahead) {
        // (Called with the lock let go.)
        let loaded = ON_LOADED.lock().ok().and_then(|on| on.clone());
        if let Some(loaded) = loaded {
            loaded();
        }
    }
    if let Some(wake) = WINDOW_LOADED.get() {
        wake(file);
    }
}

/// Puts a file in its line again a while later, unless it is no longer wanted then (its stamp).
fn read_again(file: &str, kind: ReadKind, stamp: u64) {
    // (Its file has answered, so it needn't wait behind those read ahead: the screens may show it by now.)
    let kind = if matches!(kind, ReadKind::Ahead) { ReadKind::Screen } else { kind };
    let work = PictureWork::Read { file: file.to_owned(), kind, stamp };
    let waits = std::thread::Builder::new().name("a picture for later".to_owned()).spawn(move || {
        std::thread::sleep(READ_AGAIN);
        kind.queue().push(work);
    });
    // (Asked for by the next drawing instead.)
    if waits.is_err()
        && let Some(Ok(mut kept)) = KEPT.get().map(timed_lock)
    {
        kept.reading.remove(&kind.pending_key(file));
    }
}

fn kept_only() -> bool {
    KEPT_ONLY.with(Cell::get)
}

fn queue_for_window(kept: &mut Kept, file: &str, small: bool) -> bool {
    WINDOW_PENDING.with(|pending| {
        let mut pending = pending.borrow_mut();
        let Some(pending) = pending.as_mut() else { return false };
        let kind = if small { ReadKind::WindowSmall } else { ReadKind::WindowFull };
        queue_read(kept, file, kind, false);
        pending.insert(file.to_owned());
        true
    })
}

/// The picture a file names: read the first time it is asked for, then kept. A file that
/// can't be read is remembered as missing, so it is not tried again on every frame. On the
/// screens' thread, one not kept yet is read meanwhile (see [`draw_kept_only`]). The small copy, if
/// kept, stands in for one not read yet, and for one that can't be read (its drive has gone).
pub(crate) fn picture(file: &str) -> Option<Picture> {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept) {
        if let Some(found) = kept.get(file) {
            return found.or_else(|| kept.get(&small_name(file)).flatten());
        }
        // Nothing on disk has a value picture's name, which can hold an address from outside:
        // it is never read as a file, only handed over again with the next drawing.
        if is_value_key(file) {
            return None;
        }
        if kept_only() {
            queue_read(&mut kept, file, ReadKind::Screen, true);
            return kept.get(&small_name(file)).flatten();
        }
        if queue_for_window(&mut kept, file, false) {
            return kept.get(&small_name(file)).flatten();
        }
    }
    // Read without holding the lock, so another screen isn't kept waiting.
    let read = LOADER.get().and_then(|load| load(file));
    if !LATER.with(Cell::take)
        && let Ok(mut kept) = timed_lock(kept)
    {
        kept.insert(file, read.clone());
    }
    read
}

/// The picture that stands before a line. Its pixels are in the line's own look, so it is always there
/// at once; it is kept as a file's is, by what it is, so that drawing it again sends nothing anew.
pub(crate) fn mark_picture(own: &sp_model::MarkPicture) -> Option<Picture> {
    let name = format!("{MARK}{}", own.saved());
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept)
        && let Some(found) = kept.get(&name)
    {
        return found;
    }
    let made = Picture::from_rgba(own.width(), own.height(), own.pixels());
    if let Ok(mut kept) = timed_lock(kept) {
        kept.insert(&name, made.clone());
    }
    made
}

/// Before the name such a picture is kept under. (No file's name starts so.)
const MARK: &str = "\0mark ";

/// The picture a file names, for drawing with its longer side `drawn_side` pixels long: a small
/// copy when that is no more than [`SMALL_SIDE`], made once and kept (the full picture is not
/// kept for it). A picture shown in place of a file's, such as a video's newest frame, is
/// always handed back as it is, so it never stops moving in a thumbnail.
pub(crate) fn picture_at(file: &str, drawn_side: f64) -> Option<Picture> {
    if drawn_side > f64::from(SMALL_SIDE) {
        return picture(file);
    }
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    let small = small_name(file);
    if let Ok(mut kept) = timed_lock(kept) {
        if kept.live.contains(file) || is_value_key(file) {
            return kept.get(file).flatten();
        }
        if let Some(found) = kept.get(&small) {
            return found;
        }
        if !kept_only() && queue_for_window(&mut kept, file, true) {
            return None;
        }
        // The full picture, if it is kept already, makes the copy without reading the file
        // (the screens' thread draws it as it is rather than spend time shrinking it).
        if let Some(Some(full)) = kept.get(file) {
            if kept_only() {
                return Some(full);
            }
            let copy = full.shrunk(SMALL_SIDE);
            kept.insert(&small, Some(copy.clone()));
            return Some(copy);
        }
        if kept_only() {
            queue_read(&mut kept, file, ReadKind::Screen, true);
            return None;
        }
    }
    let read = read_small(file);
    if !LATER.with(Cell::take)
        && let Ok(mut kept) = timed_lock(kept)
    {
        kept.insert(&small, read.clone());
    }
    read
}

/// A picture put in place by [`show_picture`] (a web page's newest frame), and nothing else:
/// never read from a file.
pub(crate) fn shown(name: &str) -> Option<Picture> {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    let mut kept = timed_lock(kept).ok()?;
    if !kept.live.contains(name) {
        return None;
    }
    kept.get(name).flatten()
}

/// The name a web page box's frames are shown under: its address and its size in slide units
/// (a page is laid out at its box's size, so two boxes of different sizes are two pages).
pub fn web_key(url: &str, width: f32, height: f32) -> String {
    format!("{WEB}{}x{}:{url}", width.round() as i64, height.round() as i64)
}

/// How every [`web_key`] starts. A video's frames are shown under its file's name, which never
/// does: the two share the pictures kept here.
const WEB: &str = "web:";

/// True for a name a web page box's frames are shown under ([`web_key`]), not a video's file.
pub fn is_web_key(name: &str) -> bool {
    name.starts_with(WEB)
}

/// The name a picture a live value shows is put in place under ([`show_picture_if_gone`]), in
/// place of a picture object's file: `picture` is the address or the library's name for it.
pub fn value_key(picture: &str) -> String {
    format!("{VALUE}{picture}")
}

/// How every [`value_key`] starts. No file's name the app keeps does (a file is given by its
/// whole path), so such a name is never read as a file.
const VALUE: &str = "live-value:";

/// True for a name a live value's picture is put in place under ([`value_key`]).
pub fn is_value_key(name: &str) -> bool {
    name.starts_with(VALUE)
}

/// Puts a picture in place of a file's, until it is forgotten: how a video on a slide shows its
/// newest frame where its still would be.
/// The picture shown under a name now ([`show_picture`]), if one is: a video's still, or its
/// newest picture.
pub fn shown_picture(file: &str) -> Option<Picture> {
    shown(file)
}

pub fn show_picture(file: &str, picture: Picture) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept) {
        kept.insert(file, Some(picture));
        kept.live.insert(file.to_owned());
        kept.remove(&small_name(file));
    }
}

/// Puts a picture in place of a name as [`show_picture`] does, unless that very picture is in
/// place already: for a picture a live value names, handed over with each drawing that shows
/// it, so the cache letting it go never leaves the name to be read as a file, and a picture
/// fetched again at the same address takes the old one's place.
///
/// At most [`MOST_VALUE_PICTURES`] such names are remembered, and [`keep_value_pictures`] lets
/// go of the ones no value shows any longer.
pub fn show_picture_if_gone(name: &str, picture: &Picture) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept) {
        kept.show_value(name, picture);
    }
}

/// Lets go of each picture put in place by [`show_picture_if_gone`] that no live value shows now
/// (`in_use` holds the names of those that do), unless it was handed over since this was last
/// called: the screens may still be drawing the values as they were. Its name and its pixels go,
/// and a drawing that shows it again puts it back. Called each time the values' snapshot changes.
pub fn keep_value_pictures(in_use: &HashSet<String>) {
    if let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) {
        kept.keep_values(in_use);
    }
}

/// Forgets a file's picture. A still already requested by the screens can finish reading.
pub fn forget_picture(file: &str) {
    if let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) {
        let small = small_name(file);
        kept.remove(file);
        kept.remove(&small);
        kept.live.remove(file);
        kept.values.remove(file);
        kept.reading.remove(&small);
        kept.reading.remove(&window_full_name(file));
    }
}

/// Whether a file's full-size picture is kept, ready to be drawn. `Some(false)` for one that couldn't
/// be read, `None` for one not read yet.
pub fn picture_kept(file: &str) -> Option<bool> {
    let kept = timed_lock(KEPT.get()?).ok()?;
    kept.pictures.get(file).map(|(picture, _)| picture.is_some())
}

/// Forgets that a file couldn't be read, so it is read again when it is next asked for. One that was
/// read stays.
pub fn forget_unread(file: &str) {
    if let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) {
        for name in [file.to_owned(), small_name(file)] {
            if kept.pictures.get(&name).is_some_and(|(picture, _)| picture.is_none()) {
                kept.remove(&name);
            }
        }
    }
}

/// Hands over a smaller copy of a file's picture, to be drawn until the file has been read, and if it
/// can't be. One made from the file before stays.
pub fn stand_in(file: &str, picture: &Picture) {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    if let Ok(mut kept) = timed_lock(kept) {
        let small = small_name(file);
        if kept.pictures.get(&small).is_none_or(|(copy, _)| copy.is_none()) {
            kept.insert(&small, Some(picture.clone()));
        }
    }
}

/// A file that was read has changed: what is kept of it is let go, and a reading of it under way is not
/// kept when it comes. `small`, made from the file as it is now, is drawn until it has been read again:
/// at once if it was read whole, or was to be, as a screen may show it (the screens are drawn again then).
/// Nothing for a file nobody has drawn, or one a video's picture is shown in place of.
pub fn read_anew(file: &str, small: &Picture) {
    let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) else { return };
    let copy = small_name(file);
    let known =
        [file, &copy].into_iter().any(|name| kept.pictures.contains_key(name) || kept.reading.contains_key(name));
    if !known || kept.live.contains(file) {
        return;
    }
    let whole = kept.pictures.contains_key(file) || kept.reading.contains_key(file);
    kept.remove(file);
    for pending in [file, &copy, &window_full_name(file)] {
        kept.reading.remove(pending);
    }
    kept.insert(&copy, Some(small.clone()));
    if whole {
        queue_read(&mut kept, file, ReadKind::Screen, false);
    }
}

/// A number for a painting on the processor that draws pictures: the copies made ready for it and for
/// the one before are not let go for room.
pub(crate) fn next_painting() -> u64 {
    let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
    timed_lock(kept).map_or(0, |mut kept| kept.next_painting())
}

/// The copy of a picture (by its pixels' name) ready for the processor's painter, if it is kept.
pub(crate) fn ready_copy(name: u64, painting: u64) -> Option<Arc<Pixmap>> {
    timed_lock(KEPT.get()?).ok()?.ready_copy(name, painting, Instant::now())
}

/// Keeps the copy made ready of a picture with these pixels, for as long as something else holds them
/// and there is room.
pub(crate) fn keep_ready_copy(pixels: &Blob<u8>, copy: &Arc<Pixmap>, painting: u64) {
    if let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) {
        kept.keep_ready_copy(pixels, copy, painting, Instant::now());
    }
}

/// Lets go of the ready copies of pictures nothing holds any longer.
pub(crate) fn let_go_of_spare_copies() {
    if let Some(Ok(mut kept)) = KEPT.get().map(timed_lock) {
        kept.let_go_of_spare_copies();
    }
}

/// A copy of a picture ready for the processor's painter (premultiplied, red first).
struct Ready {
    /// The pixels it was made from, held by others.
    of: WeakBlob<u8>,
    copy: Arc<Pixmap>,
    /// The last painting that drew it, and when.
    painting: u64,
    drawn: Instant,
}

impl Ready {
    fn bytes(&self) -> usize {
        usize::from(self.copy.width()) * usize::from(self.copy.height()) * 4
    }
}

/// The pictures kept, each with when it was last asked for, and how many bytes they come to.
struct Kept {
    /// How many bytes the pictures and the ready copies may take together.
    limit: usize,
    bytes: usize,
    /// The copies ready for the processor's painter, by the names of the pixels they were made from,
    /// how many bytes they come to, and how many paintings have drawn pictures.
    ready: HashMap<u64, Ready>,
    ready_bytes: usize,
    paintings: u64,
    clock: u64,
    pictures: HashMap<String, (Option<Picture>, u64)>,
    /// Files whose picture is shown in place of theirs (see [`show_picture`]).
    live: HashSet<String>,
    /// The names of live values' pictures put in place ([`show_picture_if_gone`]), each with
    /// when it was last handed over, by [`Kept::clock`]. They are in `live` too.
    values: HashMap<String, u64>,
    /// The clock when [`keep_value_pictures`] last ran.
    values_kept_at: u64,
    /// The files of the two slides last read ahead ([`read_ahead`]), newest first: by the
    /// screens' thread, and by any other.
    lined_up: [[Vec<String>; 2]; 2],
    /// Files the loader thread is reading.
    reading: HashMap<String, u64>,
    read_stamp: u64,
}

fn bytes_of(picture: Option<&Picture>) -> usize {
    picture.map_or(0, |p| (p.width() as usize) * (p.height() as usize) * 4)
}

impl Kept {
    fn new(limit: usize) -> Kept {
        Kept {
            limit,
            bytes: 0,
            ready: HashMap::new(),
            ready_bytes: 0,
            paintings: 0,
            clock: 0,
            pictures: HashMap::new(),
            live: HashSet::new(),
            values: HashMap::new(),
            values_kept_at: 0,
            lined_up: Default::default(),
            reading: HashMap::new(),
            read_stamp: 0,
        }
    }

    /// The picture kept for a file (`Some(None)` for one known to be missing), marked as just used.
    fn get(&mut self, file: &str) -> Option<Option<Picture>> {
        self.clock += 1;
        let clock = self.clock;
        self.pictures.get_mut(file).map(|(picture, used)| {
            *used = clock;
            picture.clone()
        })
    }

    /// Keeps a picture, letting go of the ones used longest ago while there are too many bytes.
    /// The one just kept always stays, however big it is, and so do those in use
    /// ([`Kept::in_use`]): with nothing else left to let go, more than the limit is kept.
    ///
    /// Small copies make no room while together they take no more than a quarter of the limit
    /// (so up to that much more than the limit is kept): a slide gone back to then shows its
    /// small copy until its picture is read again. By age alone a slide's small copy went
    /// first (it is put in just before its picture, and drawing the picture doesn't renew it),
    /// and the picture's place was empty meanwhile. Past a quarter they go by age as the rest.
    fn insert(&mut self, file: &str, picture: Option<Picture>) {
        self.insert_at(file, picture, Instant::now());
    }

    fn insert_at(&mut self, file: &str, picture: Option<Picture>, now: Instant) {
        self.remove(file);
        self.clock += 1;
        self.bytes += bytes_of(picture.as_ref());
        self.pictures.insert(file.to_owned(), (picture, self.clock));
        self.make_room(Some(file), now);
    }

    /// Lets go of what was used longest ago until the pictures and the ready copies are within the
    /// limit: first of the ready copies, but for those of the two last paintings and those drawn just now
    /// ([`READY_STAYS`]), then of the pictures, but for the one `just_kept` (see [`Kept::insert`]).
    fn make_room(&mut self, just_kept: Option<&str>, now: Instant) {
        while self.bytes + self.ready_bytes > self.limit {
            let spare = self.ready.iter().filter(|(_, ready)| {
                ready.painting + 1 < self.paintings && now.saturating_duration_since(ready.drawn) >= READY_STAYS
            });
            if let Some(name) = spare.min_by_key(|(_, ready)| ready.painting).map(|(name, _)| *name) {
                self.remove_ready_copy(name);
                continue;
            }
            let small_bytes: usize = self
                .pictures
                .iter()
                .filter(|(name, _)| is_small(name))
                .map(|(_, (picture, _))| bytes_of(picture.as_ref()))
                .sum();
            let small_stay = small_bytes <= self.limit / SMALL_PART;
            let oldest = self
                .pictures
                .iter()
                .filter(|(name, (picture, _))| {
                    Some(name.as_str()) != just_kept
                        && !(small_stay && is_small(name))
                        && picture.as_ref().is_some_and(|picture| !self.in_use(name, picture))
                })
                .min_by_key(|(_, (_, used))| *used)
                .map(|(name, _)| name.clone());
            let Some(oldest) = oldest else { break };
            self.remove(&oldest);
            self.let_go_of_spare_copies();
        }
    }

    /// See [`next_painting`].
    fn next_painting(&mut self) -> u64 {
        self.paintings += 1;
        self.paintings
    }

    /// See [`ready_copy`].
    fn ready_copy(&mut self, name: u64, painting: u64, now: Instant) -> Option<Arc<Pixmap>> {
        let ready = self.ready.get_mut(&name)?;
        ready.painting = ready.painting.max(painting);
        ready.drawn = ready.drawn.max(now);
        Some(ready.copy.clone())
    }

    /// See [`keep_ready_copy`].
    fn keep_ready_copy(&mut self, pixels: &Blob<u8>, copy: &Arc<Pixmap>, painting: u64, now: Instant) {
        // (Another thread may have made the same one meanwhile, for a later painting.)
        let painting = self.ready.get(&pixels.id()).map_or(painting, |theirs| theirs.painting.max(painting));
        self.remove_ready_copy(pixels.id());
        let ready = Ready { of: pixels.downgrade(), copy: copy.clone(), painting, drawn: now };
        self.ready_bytes += ready.bytes();
        self.ready.insert(pixels.id(), ready);
        self.make_room(None, now);
    }

    fn remove_ready_copy(&mut self, name: u64) {
        if let Some(ready) = self.ready.remove(&name) {
            self.ready_bytes -= ready.bytes();
        }
    }

    /// See [`let_go_of_spare_copies`].
    fn let_go_of_spare_copies(&mut self) {
        self.ready.retain(|_, ready| ready.of.upgrade().is_some());
        self.ready_bytes = self.ready.values().map(Ready::bytes).sum();
    }

    /// Whether something other than this store has a use for a picture kept under a name, so
    /// that it isn't let go for room:
    ///
    /// - one that moves (a video's newest, a web page's, a camera's): nothing reads it from a
    ///   file again (a live value's picture is put in place the same way, but each drawing
    ///   that shows it hands it over again, so it makes room as any other);
    /// - one lined up as next ([`read_ahead`]): only this store holds it until its slide goes on;
    /// - one that something else holds too. A thread that draws keeps what it built for each
    ///   screen, for the two sides of a fade and for the preview, and what it built holds its
    ///   pictures; so does the renderer's texture of pictures, for as long as a picture is in
    ///   it. Letting go of such a picture would free nothing, and reading it again would make a
    ///   second one beside it.
    ///
    /// (A slide the screens' thread keeps as a texture over a playing video is held too: it
    /// keeps what the texture was painted from beside it, `Steady` in `sp-app`'s `output.rs`.)
    fn in_use(&self, name: &str, picture: &Picture) -> bool {
        let moves = self.live.contains(name) && !is_value_key(name);
        if moves || self.lined_up.iter().flatten().flatten().any(|file| file == name) {
            return true;
        }
        let holders = picture.image.data.strong_count();
        if holders <= 1 {
            return false;
        }
        // A picture no larger than a small copy is its own small copy: kept twice here.
        let other = match name.strip_suffix(SMALL_END) {
            Some(file) => self.pictures.get(file),
            None => self.pictures.get(&small_name(name)),
        };
        let twice = other.and_then(|(other, _)| other.as_ref()).is_some_and(|other| other.same(picture));
        holders > 1 + usize::from(twice)
    }

    /// Notes the files of a slide read ahead, by the screens' thread or another. The same ones
    /// asked for again (the screens' thread told of its slide twice) are noted already: noted
    /// twice, they would push out the ones before.
    fn line_up(&mut self, screens: bool, files: Vec<String>) {
        let lane = &mut self.lined_up[usize::from(screens)];
        if lane[0] != files {
            lane.swap(0, 1);
            lane[0] = files;
        }
    }

    fn remove(&mut self, file: &str) {
        if let Some((picture, _)) = self.pictures.remove(file) {
            self.bytes -= bytes_of(picture.as_ref());
        }
    }

    /// See [`show_picture_if_gone`].
    fn show_value(&mut self, name: &str, picture: &Picture) {
        self.clock += 1;
        self.values.insert(name.to_owned(), self.clock);
        let same =
            self.pictures.get(name).and_then(|(kept, _)| kept.as_ref()).is_some_and(|kept| kept.same_as(picture));
        if !(same && self.live.contains(name)) {
            self.insert(name, Some(picture.clone()));
            self.live.insert(name.to_owned());
            self.remove(&small_name(name));
        }
        while self.values.len() > MOST_VALUE_PICTURES {
            let oldest = self.values.iter().filter(|(other, _)| *other != name).min_by_key(|(_, at)| **at);
            let Some(oldest) = oldest.map(|(other, _)| other.clone()) else { break };
            self.forget_value(&oldest);
        }
    }

    /// See [`keep_value_pictures`].
    fn keep_values(&mut self, in_use: &HashSet<String>) {
        let since = self.values_kept_at;
        let gone: Vec<String> = self
            .values
            .iter()
            .filter(|(name, at)| **at <= since && !in_use.contains(*name))
            .map(|(name, _)| name.clone())
            .collect();
        for name in gone {
            self.forget_value(&name);
        }
        self.values_kept_at = self.clock;
    }

    /// Lets go of a live value's picture: its name, its pixels and its small copy.
    fn forget_value(&mut self, name: &str) {
        self.values.remove(name);
        self.live.remove(name);
        self.remove(name);
        self.remove(&small_name(name));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_lock_a_thread_panicked_holding_is_taken_all_the_same_with_what_it_kept() {
        let lock = std::sync::Arc::new(std::sync::Mutex::new(vec![1, 2]));
        let theirs = lock.clone();
        let died = std::thread::spawn(move || {
            let mut kept = theirs.lock().unwrap();
            kept.push(3);
            panic!("a fault while the lock is held");
        })
        .join();
        assert!(died.is_err() && lock.is_poisoned());
        let kept = super::timed_lock(&lock).expect("always taken");
        assert_eq!(*kept, vec![1, 2, 3]);
        drop(kept);
        assert!(!lock.is_poisoned(), "and no longer marked");
        assert!(super::timed_lock(&lock).is_ok());
    }

    use super::*;
    use std::sync::mpsc::{Sender, channel};

    fn square(side: u32) -> Option<Picture> {
        Picture::from_rgba(side, side, vec![0; (side * side * 4) as usize])
    }

    // The callback for the screens belongs to the process, even in tests.
    static SCREEN_TEST: Mutex<()> = Mutex::new(());

    struct HeldRead {
        file: &'static str,
        started: Sender<std::thread::ThreadId>,
        finish: std::sync::mpsc::Receiver<()>,
    }

    static HELD_READS: Mutex<Vec<HeldRead>> = Mutex::new(Vec::new());

    fn hold_read(file: &'static str) -> (std::sync::mpsc::Receiver<std::thread::ThreadId>, Sender<()>) {
        let (started, reading) = channel();
        let (release, finish) = channel();
        HELD_READS.lock().unwrap().push(HeldRead { file, started, finish });
        (reading, release)
    }

    fn wide_picture(file: &str) -> Option<Picture> {
        let held = {
            let mut reads = HELD_READS.lock().unwrap();
            reads.iter().position(|read| read.file == file).map(|i| reads.remove(i))
        };
        if let Some(read) = held {
            read.started.send(std::thread::current().id()).unwrap();
            read.finish.recv_timeout(Duration::from_secs(5)).expect("the test released the read");
        }
        if file.starts_with("wide-short") && SHORT.swap(false, std::sync::atomic::Ordering::SeqCst) {
            read_it_later();
            return None;
        }
        file.starts_with("wide").then(|| Picture::from_rgba(1280, 720, vec![255; 1280 * 720 * 4])).flatten()
    }

    static SHORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

    /// A file this computer hadn't the memory for just then isn't kept as missing: it is on its way
    /// until it has been read, with nobody asking again.
    #[test]
    fn a_file_there_was_no_memory_for_is_read_again() {
        let _screen = SCREEN_TEST.lock().unwrap();
        set_picture_loader(wide_picture);
        const FILE: &str = "wide-short";
        let began = Instant::now();
        std::thread::spawn(move || {
            draw_kept_only(|| {});
            assert!(picture(FILE).is_none());
            while SHORT.load(std::sync::atomic::Ordering::SeqCst) {
                assert!(began.elapsed() < Duration::from_secs(5), "never read");
                std::thread::sleep(Duration::from_millis(1));
            }
            let kept = || KEPT.get().and_then(|kept| timed_lock(kept).ok()?.get(FILE));
            while kept().is_none() {
                assert!(coming(FILE) || kept().is_some(), "on its way until it has been read");
                assert!(began.elapsed() < Duration::from_secs(5), "never read again");
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(kept().flatten().map(|picture| picture.width()), Some(1280), "read, and not kept as missing");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn a_web_page_boxs_name_is_told_from_a_videos() {
        assert!(is_web_key(&web_key("https://example.org/captions", 1920.0, 300.4)));
        for video in ["Loop.mp4", "/Media/Announcements.mov", "C:\\Media\\web.mp4", "webcast.mp4", ""] {
            assert!(!is_web_key(video), "{video}");
        }
    }

    #[test]
    fn something_drawn_small_gets_a_small_copy_and_a_live_picture_comes_as_it_is() {
        set_picture_loader(wide_picture);
        let small = picture_at("wide-a", 300.0).unwrap();
        assert_eq!((small.width(), small.height()), (SMALL_SIDE, 360));
        assert_eq!(picture_at("wide-a", 1920.0).unwrap().width(), 1280, "drawn large, the whole picture");
        show_picture("wide-live", Picture::from_rgba(1280, 720, vec![0; 1280 * 720 * 4]).unwrap());
        assert_eq!(picture_at("wide-live", 300.0).unwrap().width(), 1280, "a video's frame is never a stale copy");
        forget_picture("wide-live");
        assert!(picture_at("missing", 300.0).is_none());
    }

    /// A picture whose drive has gone since is drawn from its small copy, never as the grey box with a
    /// cross of a file that can't be read; and it is read again once it is there.
    #[test]
    fn a_file_that_has_gone_is_drawn_from_its_small_copy() {
        set_picture_loader(wide_picture);
        const FILE: &str = "on a drive that has gone";
        assert_eq!(picture_kept(FILE), None);
        assert!(picture_at(FILE, 1920.0).is_none());
        assert_eq!(picture_kept(FILE), Some(false), "it couldn't be read");
        stand_in(FILE, &square(4).unwrap());
        assert_eq!(picture_at(FILE, 1920.0).map(|drawn| drawn.width()), Some(4));
        assert_eq!(picture_kept(FILE), Some(false));
        forget_unread(FILE);
        assert_eq!(picture_kept(FILE), None, "to be read again");
        assert_eq!(picture_at(FILE, 300.0).map(|drawn| drawn.width()), Some(4), "its copy stays meanwhile");
        // One that was read isn't forgotten.
        assert_eq!(picture_at("wide-on-a-drive", 1920.0).map(|drawn| drawn.width()), Some(1280));
        forget_unread("wide-on-a-drive");
        assert_eq!(picture_kept("wide-on-a-drive"), Some(true));
    }

    /// A picture whose file has changed since it was read (it was still being copied) is drawn from the
    /// small copy handed over with that, and read again without anybody drawing it, so that a slide that is
    /// up is drawn again.
    #[test]
    fn a_file_that_has_changed_is_read_anew() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        const FILE: &str = "wide-half-copied";
        set_picture_loader(wide_picture);
        let (wake, loaded) = channel();
        std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = wake.send(());
            })
        })
        .join()
        .unwrap();
        let new = square(4).unwrap();
        read_anew("wide-never-drawn", &new);
        assert!(picture_kept("wide-never-drawn").is_none() && !coming("wide-never-drawn"));
        let width = |side: f64| picture_at(FILE, side).map(|drawn| drawn.width());
        assert_eq!((width(1920.0), width(300.0)), (Some(1280), Some(SMALL_SIDE)));
        let (reading, finish) = hold_read(FILE);
        read_anew(FILE, &new);
        reading.recv_timeout(within).expect("it is read again");
        assert!(coming(FILE) && picture_kept(FILE).is_none());
        assert_eq!(width(300.0), Some(4), "the new copy meanwhile");
        finish.send(()).unwrap();
        loaded.recv_timeout(within).expect("the screens are told");
        assert_eq!(width(1920.0), Some(1280));
    }

    /// A reader left behind at a file that answers late: what it read is kept if nothing has been read
    /// since, and never takes the place of what was.
    #[test]
    fn a_picture_that_comes_late_never_replaces_a_newer_one() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        set_picture_loader(wide_picture);
        let kept = || timed_lock(KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)))).unwrap();
        // As `queue_read` notes it.
        let asked = |file: &str| {
            let mut kept = kept();
            kept.read_stamp += 1;
            let stamp = kept.read_stamp;
            kept.reading.insert(file.to_owned(), stamp);
            stamp
        };
        let late = |file: &'static str| {
            let (reading, finish) = hold_read(file);
            let stamp = asked(file);
            let reader = std::thread::spawn(move || read_into_kept(file, ReadKind::Screen, stamp));
            reading.recv_timeout(within).expect("it is at its file");
            (reader, finish)
        };
        let (reader, finish) = late("wide-late-and-wanted");
        finish.send(()).unwrap();
        reader.join().unwrap();
        assert_eq!(picture_kept("wide-late-and-wanted"), Some(true));

        const FILE: &str = "wide-late-and-old";
        let (reader, finish) = late(FILE);
        // Its file changes, and is read by another reader.
        kept().reading.remove(FILE);
        let stamp = asked(FILE);
        read_into_kept(FILE, ReadKind::Screen, stamp);
        let newer = kept().get(FILE).flatten().expect("read");
        finish.send(()).unwrap();
        reader.join().unwrap();
        assert!(kept().get(FILE).flatten().is_some_and(|now| now.same_as(&newer)), "the newer one stays");
    }

    /// A file read ahead that doesn't answer keeps none the screens draw from being read, not one that waits
    /// behind it to be read ahead either; and the screens' reader doesn't go to it as well.
    #[test]
    fn a_file_read_ahead_that_hangs_leaves_what_the_screens_draw_alone() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        const HANGS: &str = "wide-ahead-hangs";
        const BEHIND: &str = "wide-ahead-behind-it";
        set_picture_loader(wide_picture);
        let ahead = |file: &str| {
            let slide = sp_model::Slide::new(vec![sp_model::Object::image(file.to_owned(), "Ahead".to_owned(), 16, 9)]);
            read_ahead(&slide);
        };
        let (reading, finish) = hold_read(HANGS);
        ahead(HANGS);
        reading.recv_timeout(within).expect("a reader is at it");
        ahead(BEHIND);
        assert!(coming(BEHIND) && picture_kept(BEHIND).is_none());
        let (wake, loaded) = channel();
        std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = wake.send(());
            });
            assert!(picture(HANGS).is_none() && picture(BEHIND).is_none());
        })
        .join()
        .unwrap();
        // (Told of another test's reading, perhaps, before ours.)
        let told_of = |file: &str| {
            while picture_kept(file).is_none() {
                loaded.recv_timeout(within).expect("the screens are told");
            }
        };
        told_of(BEHIND);
        assert_eq!(picture_kept(HANGS), None);
        for queue in [&AHEAD_QUEUE, &SCREEN_QUEUE] {
            assert!(queue.readers.queue.lock().unwrap().jobs.is_empty(), "each is read once");
        }
        finish.send(()).unwrap();
        told_of(HANGS);
        assert_eq!((picture_kept(BEHIND), picture_kept(HANGS)), (Some(true), Some(true)));
    }

    static ASKED: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

    fn small_of_wide(file: &str, side: u32) -> Option<Picture> {
        ASKED.lock().unwrap().push((file.to_owned(), side));
        file.starts_with("wide")
            .then(|| Picture::from_rgba(side, side * 9 / 16, vec![255; (side * (side * 9 / 16) * 4) as usize]))
            .flatten()
    }

    #[test]
    fn a_small_copy_is_read_at_the_size_it_needs_not_whole() {
        set_small_picture_loader(small_of_wide);
        let small = picture_at("wide-asks", 300.0).unwrap();
        assert_eq!((small.width(), small.height()), (SMALL_SIDE, 360));
        let asked = ASKED.lock().unwrap().iter().filter(|(file, _)| file == "wide-asks").cloned().collect::<Vec<_>>();
        assert_eq!(asked, [("wide-asks".to_owned(), SMALL_SIDE)], "asked once, for the small side only");
    }

    #[test]
    fn the_screens_thread_never_reads_a_file_itself() {
        let _screen = SCREEN_TEST.lock().unwrap();
        set_picture_loader(wide_picture);
        let (_reading, release) = hold_read("wide-screens");
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let drawn = std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = tx.lock().map(|tx| tx.send(()));
            });
            // Not kept yet: nothing for now, and it is coming, not missing.
            let first = picture("wide-screens");
            let coming_then = coming("wide-screens");
            release.send(()).unwrap();
            // Once the loader has read it, it is there, full size; and a small copy too.
            rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the loader said it was read");
            (
                first.is_none(),
                coming_then,
                picture("wide-screens").map(|p| p.width()),
                picture_at("wide-screens", 300.0).map(|p| p.width()),
            )
        });
        let (first_none, coming_then, after, small) = drawn.join().unwrap();
        assert!(first_none && coming_then);
        assert_eq!(after, Some(1280));
        assert_eq!(small, Some(SMALL_SIDE), "the loader made the small copy as well");
        assert!(!coming("wide-screens"));
    }

    #[test]
    fn window_full_reads_wake_only_the_window() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        set_picture_loader(wide_picture);
        let (wake_screen, screen) = channel();
        std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = wake_screen.send(());
            });
        })
        .join()
        .unwrap();
        let (wake_window, window) = channel();
        set_window_picture_waker(move |file| {
            if file.starts_with("wide-async-") {
                let _ = wake_window.send(file.to_owned());
            }
        });

        let draw = |file: &str, side| {
            let (picture, pending) = with_async_pictures(|| picture_at(file, side));
            assert!(picture.is_none());
            assert_eq!(pending, HashSet::from([file.to_owned()]));
        };
        let stamp = |file: &str, kind: ReadKind| {
            KEPT.get().unwrap().lock().unwrap().reading.get(&kind.pending_key(file)).copied()
        };

        const WINDOW: &str = "wide-async-window";
        let (reading, release) = hold_read(WINDOW);
        draw(WINDOW, 2560.0);
        assert_ne!(reading.recv_timeout(within).unwrap(), std::thread::current().id());
        let first = stamp(WINDOW, ReadKind::WindowFull).unwrap();
        draw(WINDOW, 1920.0);
        draw(WINDOW, 320.0);
        assert_eq!(stamp(WINDOW, ReadKind::WindowFull), Some(first));
        assert!(stamp(WINDOW, ReadKind::WindowSmall).is_none(), "the full read makes the small copy");
        assert!(stamp(WINDOW, ReadKind::Screen).is_none());
        release.send(()).unwrap();
        assert_eq!(window.recv_timeout(within).unwrap(), WINDOW);
        assert!(screen.try_recv().is_err(), "a full-size window read must not wake the screens");
        assert_eq!(picture_at(WINDOW, 2560.0).unwrap().width(), 1280);
        assert_eq!(picture_at(WINDOW, 320.0).unwrap().width(), SMALL_SIDE);
    }

    #[test]
    fn forgetting_a_video_keeps_the_screens_read_and_rejects_the_old_window_read() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        const FILE: &str = "wide-stopping-video";
        set_picture_loader(wide_picture);
        let (wake_screen, screen) = channel();
        std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = wake_screen.send(());
            });
        })
        .join()
        .unwrap();
        let slide = sp_model::Slide::new(vec![sp_model::Object::image(FILE.to_owned(), "Video".to_owned(), 16, 9)]);
        let draw = || {
            let (picture, pending) = with_async_pictures(|| picture(FILE));
            assert!(picture.is_none());
            assert!(pending.contains(FILE));
        };
        let kept = KEPT.get_or_init(|| Mutex::new(Kept::new(KEEP_BYTES)));
        let stamp = |kind: ReadKind| kept.lock().unwrap().reading.get(&kind.pending_key(FILE)).copied();

        let (old_reading, old_release) = hold_read(FILE);
        draw();
        let window_thread = old_reading.recv_timeout(within).unwrap();
        let old = stamp(ReadKind::WindowFull).unwrap();
        forget_picture(FILE);
        draw();
        let new = stamp(ReadKind::WindowFull).unwrap();
        assert!(new > old);

        let (screen_reading, screen_release) = hold_read(FILE);
        read_ahead(&slide);
        assert_ne!(screen_reading.recv_timeout(within).unwrap(), window_thread);
        let screen_stamp = stamp(ReadKind::Screen).unwrap();

        let (new_reading, new_release) = hold_read(FILE);
        old_release.send(()).unwrap();
        assert_eq!(new_reading.recv_timeout(within).unwrap(), window_thread);
        assert_eq!(stamp(ReadKind::WindowFull), Some(new));
        assert!(!kept.lock().unwrap().pictures.contains_key(FILE), "the forgotten read did not replace the still");

        show_picture(FILE, square(2).unwrap());
        assert_eq!(picture(FILE).unwrap().width(), 2);
        forget_picture(FILE);
        read_ahead(&slide);
        assert!(coming(FILE));
        assert_eq!(stamp(ReadKind::Screen), Some(screen_stamp), "no second read was queued");
        assert!(stamp(ReadKind::WindowFull).is_none());
        screen_release.send(()).unwrap();
        screen.recv_timeout(within).expect("the screen read woke the screens");
        assert!(!coming(FILE));
        assert_eq!(picture(FILE).unwrap().width(), 1280);
        new_release.send(()).unwrap();
    }

    #[test]
    fn a_still_read_starting_during_playback_does_not_keep_the_video_frame() {
        let _screen = SCREEN_TEST.lock().unwrap();
        let within = Duration::from_secs(5);
        const BLOCKER: &str = "live-guard-blocker";
        const FILE: &str = "wide-live-guard.mp4";
        set_picture_loader(wide_picture);
        let (wake, loaded) = channel();
        std::thread::spawn(move || {
            draw_kept_only(move || {
                let _ = wake.send(());
            })
        })
        .join()
        .unwrap();

        let queue = |file: &str| {
            let slide = sp_model::Slide::new(vec![sp_model::Object::image(file.to_owned(), "Video".to_owned(), 16, 9)]);
            read_ahead(&slide);
        };
        let (blocking, unblock) = hold_read(BLOCKER);
        queue(BLOCKER);
        blocking.recv_timeout(within).expect("the screens' reader is busy");

        let (reading, finish) = hold_read(FILE);
        queue(FILE);
        show_picture(FILE, square(2).unwrap());
        unblock.send(()).unwrap();
        reading.recv_timeout(within).expect("the reader must load the still while the video frame is cached");

        // Stopping playback clears the frame but leaves the screens' still read outstanding.
        forget_picture(FILE);
        assert!(coming(FILE));
        finish.send(()).unwrap();
        loaded.recv_timeout(within).expect("the blocking read finished");
        loaded.recv_timeout(within).expect("the still read finished");
        let kept = KEPT.get().unwrap().lock().unwrap();
        let width = |name: &str| kept.pictures.get(name).and_then(|(picture, _)| picture.as_ref()).map(Picture::width);
        assert_eq!(width(FILE), Some(1280));
        assert_eq!(width(&small_name(FILE)), Some(SMALL_SIDE));
    }

    /// The pictures live values put in place are let go once no value shows them and the
    /// screens can't still be drawing them: their names and their pixels. A video's frame, shown
    /// the same way, stays.
    #[test]
    fn value_pictures_no_value_shows_are_let_go() {
        let mut kept = Kept::new(KEEP_BYTES);
        kept.insert("video.mp4", square(10));
        kept.live.insert("video.mp4".to_owned());
        let (ann, bob) = (value_key("https://example.org/ann.jpg"), value_key("https://example.org/bob.jpg"));
        kept.show_value(&ann, &square(10).unwrap());
        kept.show_value(&bob, &square(10).unwrap());
        let shown_now = HashSet::from([ann.clone()]);
        // Bob was handed over since the last time: the screens may still draw him.
        kept.keep_values(&shown_now);
        assert!(kept.live.contains(&bob) && kept.values.contains_key(&bob));
        // Only Ann is drawn after: Bob goes, name and pixels.
        kept.show_value(&ann, &square(10).unwrap());
        kept.keep_values(&shown_now);
        assert!(!kept.live.contains(&bob) && !kept.values.contains_key(&bob) && kept.get(&bob).is_none());
        assert!(kept.live.contains(&ann) && kept.live.contains("video.mp4"));
        assert_eq!(kept.bytes, 2 * 400);
        // Shown again, he comes back.
        kept.show_value(&bob, &square(10).unwrap());
        assert!(kept.live.contains(&bob) && kept.get(&bob).is_some_and(|picture| picture.is_some()));
    }

    /// A live value's picture that nothing holds makes room as a file's does, though it is put in
    /// place as a video's is: a drawing that shows it again hands it over again.
    #[test]
    fn live_values_pictures_make_room_when_nothing_holds_them() {
        // Room for two 10×10 pictures (400 bytes each).
        let mut kept = Kept::new(800);
        let (a, b, c) = (value_key("a"), value_key("b"), value_key("c"));
        for name in [&a, &b] {
            kept.show_value(name, &square(10).unwrap());
        }
        let on_a_screen = kept.get(&b).flatten().expect("kept");
        kept.show_value(&c, &square(10).unwrap());
        assert!(!kept.pictures.contains_key(&a), "held by nothing: it made room");
        assert!(kept.pictures.contains_key(&b) && kept.pictures.contains_key(&c));
        kept.show_value(&a, &square(10).unwrap());
        assert!(kept.pictures.contains_key(&a) && kept.pictures.contains_key(&b), "the one on a screen stays");
        drop(on_a_screen);
    }

    /// However many pictures values have shown, only so many of their names are remembered:
    /// the ones handed over longest ago go first.
    #[test]
    fn only_so_many_value_pictures_are_remembered() {
        let name = |n: usize| value_key(&format!("https://remembered.example/{n}.jpg"));
        for n in 0..2 * MOST_VALUE_PICTURES {
            show_picture_if_gone(&name(n), &square(2).unwrap());
        }
        let kept = KEPT.get().unwrap().lock().unwrap();
        let ours = |names: &mut dyn Iterator<Item = &String>| {
            names.filter(|key| key.starts_with(&value_key("https://remembered.example/"))).count()
        };
        assert!(ours(&mut kept.live.iter()) <= MOST_VALUE_PICTURES, "{}", ours(&mut kept.live.iter()));
        assert!(kept.live.contains(&name(2 * MOST_VALUE_PICTURES - 1)) && !kept.live.contains(&name(0)));
    }

    /// A value picture's name can hold an address from outside: it is never read as a file,
    /// drawn large or small, even once it is let go.
    #[test]
    fn a_value_pictures_name_is_never_read_as_a_file() {
        set_picture_loader(wide_picture);
        set_small_picture_loader(small_of_wide);
        let name = value_key("wide-face.jpg");
        assert!(is_value_key(&name) && !is_value_key("wide-face.jpg") && !is_web_key(&name));
        assert!(picture(&name).is_none() && picture_at(&name, 300.0).is_none());
        assert!(!ASKED.lock().unwrap().iter().any(|(file, _)| *file == name), "the small loader was asked");
        let kept = KEPT.get().unwrap().lock().unwrap();
        assert!(!kept.pictures.contains_key(&name), "read as a file, and remembered as missing");
    }

    #[test]
    fn the_pictures_used_longest_ago_are_let_go_past_the_limit() {
        // Room for two 10×10 pictures (400 bytes each).
        let mut kept = Kept::new(800);
        kept.insert("a", square(10));
        kept.insert("b", square(10));
        kept.insert("missing", None);
        assert_eq!(kept.bytes, 800);
        // "a" is drawn again, so "b" is now the one used longest ago.
        assert!(kept.get("a").is_some_and(|p| p.is_some()));
        kept.insert("c", square(10));
        assert_eq!(kept.bytes, 800);
        assert!(kept.get("b").is_none(), "b was let go");
        assert!(kept.get("a").is_some() && kept.get("c").is_some());
        // A missing file is still remembered as missing; it takes no room.
        assert!(matches!(kept.get("missing"), Some(None)));
        // One picture bigger than the limit is kept on its own.
        kept.insert("huge", square(20));
        assert_eq!(kept.bytes, 1600);
        assert!(kept.get("huge").is_some() && kept.get("a").is_none() && kept.get("c").is_none());
        kept.remove("huge");
        assert_eq!(kept.bytes, 0);
    }

    const GB: u64 = 1024 * 1024 * 1024;
    const MB: usize = 1024 * 1024;

    /// What is kept at most is an eighth of the computer's memory, between 128 and 512 MB:
    /// the 512 MB of every computer before were half of one with 1 GB.
    #[test]
    fn what_is_kept_at_most_follows_the_computers_memory() {
        assert_eq!(keep_bytes_for(Some(GB)), 128 * MB);
        assert_eq!(keep_bytes_for(Some(2 * GB)), 256 * MB);
        assert_eq!(keep_bytes_for(Some(4 * GB)), 512 * MB);
        assert_eq!(keep_bytes_for(Some(8 * GB)), 512 * MB);
        assert_eq!(keep_bytes_for(Some(64 * GB)), 512 * MB);
        // What a Raspberry Pi with 4 GB says it has: a round of 40 pictures of 1920 x 1080 with
        // their small copies stays, and isn't read again on every lap.
        let pi = keep_bytes_for(Some(3_884_000 * 1024));
        assert_eq!(pi / MB, 474);
        // With them the ready copies of the last two slides painted there.
        assert!(40 * (1920 * 1080 * 4 + 640 * 360 * 4) + 2 * 1920 * 1080 * 4 < pi);
        // Never less than a few full-screen pictures, and as before where it doesn't say.
        assert_eq!(keep_bytes_for(Some(GB / 2)), 128 * MB);
        assert_eq!(keep_bytes_for(Some(0)), 128 * MB);
        assert_eq!(keep_bytes_for(None), KEEP_BYTES);
        assert_eq!(keep_bytes_for(Some(u64::MAX)), KEEP_BYTES);
    }

    /// On a computer that paints slides on the processor, the copies made ready for its painter are
    /// within the limit too: before, each picture kept there was kept twice, one of them uncounted.
    /// They make room first, and those of the two last paintings, the slide on screen and the next one
    /// painted ahead, stay.
    #[test]
    fn copies_ready_for_the_processor_count_in_the_limit_and_go_first() {
        // Room for ten 10×10 pictures (400 bytes each).
        let mut kept = Kept::new(4_000);
        let mut made = 0;
        // A slide every three seconds.
        let start = Instant::now();
        let at_slide = |at: usize| start + Duration::from_secs(3) * u32::try_from(at).expect("a few");
        let mut paint = |kept: &mut Kept, files: &[&str], now: Instant| {
            let painting = kept.next_painting();
            for file in files {
                let picture = kept.get(file).flatten().expect("kept");
                let pixels = &picture.image.data;
                if kept.ready_copy(pixels.id(), painting, now).is_none() {
                    made += 1;
                    kept.keep_ready_copy(pixels, &Arc::new(Pixmap::new(10, 10)), painting, now);
                }
            }
            made
        };
        kept.insert("background", square(10));
        let slides: Vec<String> = (0..60).map(|n| format!("slide {n}")).collect();
        for (at, slide) in slides.iter().enumerate() {
            kept.insert_at(slide, square(10), at_slide(at));
            // The background every slide shows was made ready once.
            assert_eq!(paint(&mut kept, &["background", slide], at_slide(at)), at + 2);
            assert!(kept.bytes + kept.ready_bytes <= 4_000, "{} and {}", kept.bytes, kept.ready_bytes);
        }
        // The copies gave way, not the pictures: seven are there, and the copies of the last two slides.
        assert_eq!((kept.pictures.len(), kept.ready.len()), (7, 3));
        assert!(slides[54..].iter().all(|slide| kept.pictures.contains_key(slide)));
        // Those two are painted again with nothing made again.
        for slide in &slides[58..] {
            assert_eq!(paint(&mut kept, &["background", slide], at_slide(60)), 61);
        }
        // A picture let go takes its copy with it.
        kept.remove(&slides[59]);
        kept.let_go_of_spare_copies();
        assert_eq!((kept.ready.len(), kept.ready_bytes), (2, 800));
    }

    /// Three painters (a screen, NDI, the stage) that each draw another full-size picture again and
    /// again, with no room to spare: each copy is made once, and the pictures not in use make the room.
    /// By the last two paintings alone each copy pushed out the one needed next, at every refresh.
    #[test]
    fn copies_drawn_in_turn_by_three_painters_are_each_made_once() {
        // Room for ten 10×10 pictures (400 bytes each), and full: seven others are the newer ones.
        let mut kept = Kept::new(4_000);
        let shown = ["screen", "ndi", "stage"].map(|name| {
            kept.insert(name, square(10));
            kept.get(name).flatten().expect("kept")
        });
        for other in 0..7 {
            kept.insert(&format!("other {other}"), square(10));
        }
        assert_eq!(kept.bytes, 4_000);
        let start = Instant::now();
        let mut made = 0;
        for refresh in 0..30_u32 {
            let now = start + Duration::from_millis(16) * refresh;
            let pixels = &shown[refresh as usize % 3].image.data;
            let painting = kept.next_painting();
            if kept.ready_copy(pixels.id(), painting, now).is_none() {
                made += 1;
                kept.keep_ready_copy(pixels, &Arc::new(Pixmap::new(10, 10)), painting, now);
            }
            assert!(kept.bytes + kept.ready_bytes <= 4_000);
        }
        assert_eq!((made, kept.ready.len(), kept.pictures.len()), (3, 3, 7));
        // Two threads made the same copy: it counts once, for the later of their paintings.
        let pixels = &shown[2].image.data;
        kept.keep_ready_copy(pixels, &Arc::new(Pixmap::new(10, 10)), 1, start);
        assert_eq!((kept.ready[&pixels.id()].painting, kept.ready_bytes), (30, 1_200));
    }

    /// A picture a screen shows (what was built for the screen holds it), one lined up as next
    /// and one that moves are never let go to make room: with only such pictures, more than
    /// the limit is kept. The audience's picture was the one used longest ago, and so the first
    /// to go, while a slide stayed on and other pictures were read.
    #[test]
    fn pictures_in_use_stay_also_when_they_alone_are_over_the_limit() {
        // Room for two 10×10 pictures (400 bytes each).
        let mut kept = Kept::new(800);
        kept.insert("on a screen", square(10));
        let built_for_the_screen = kept.get("on a screen").flatten().expect("kept");
        kept.insert("next", square(10));
        kept.line_up(true, vec!["next".to_owned()]);
        kept.live.insert("video".to_owned());
        kept.insert("video", square(10));
        assert_eq!(kept.bytes, 1200, "all three are in use");
        kept.insert("another", square(20));
        assert_eq!(kept.bytes, 2800, "the one just kept stays, as before");
        kept.insert("one more", square(10));
        assert!(kept.get("another").is_none(), "the only one not in use made room");
        for name in ["on a screen", "next", "video", "one more"] {
            assert!(kept.get(name).is_some_and(|picture| picture.is_some()), "{name} was let go");
        }
        assert_eq!(kept.bytes, 1600);
        // The slide after next is lined up, and told of twice: the one before stays lined up.
        kept.line_up(true, vec!["after next".to_owned()]);
        kept.line_up(true, vec!["after next".to_owned()]);
        assert!(kept.lined_up.iter().flatten().flatten().any(|file| file == "next"));
        // The screen shows something else, another slide yet is lined up, the video has
        // stopped: they make room as any other.
        drop(built_for_the_screen);
        kept.line_up(true, Vec::new());
        kept.live.remove("video");
        kept.insert("last", square(10));
        assert_eq!(kept.bytes, 800);
        assert!(kept.get("last").is_some() && kept.get("one more").is_some());
        assert!(kept.get("on a screen").is_none() && kept.get("next").is_none() && kept.get("video").is_none());
    }

    /// When room is needed, a slide's picture goes before its small copy, so going back to it
    /// shows the small copy until the picture is read again. By age the small copy went first,
    /// being put in just before its picture: the picture's place was empty meanwhile.
    #[test]
    fn full_pictures_make_room_before_small_copies() {
        // Room for four pictures of 10×10 (400 bytes) with their small copies (16 bytes).
        let mut kept = Kept::new(1700);
        let files = ["1", "2", "3", "4", "5"];
        for file in files {
            // As the reader keeps them: the small copy, then the picture.
            kept.insert(&small_name(file), square(2));
            kept.insert(file, square(10));
        }
        assert!(!kept.pictures.contains_key("1"), "the picture used longest ago made room");
        assert_eq!(kept.bytes, 4 * 400 + 5 * 16);
        for file in files {
            assert!(kept.get(&small_name(file)).is_some_and(|small| small.is_some()), "{file}'s small copy went");
        }
        assert!(files[1..].iter().all(|file| kept.pictures.contains_key(*file)));

        // Small copies that take more than a quarter of the room go by age, as any other.
        let mut kept = Kept::new(60);
        for file in ["a", "b", "c"] {
            kept.insert(&small_name(file), square(2));
        }
        kept.insert("x", square(3));
        assert_eq!(kept.bytes, 16 + 36);
        assert!(kept.pictures.contains_key(&small_name("c")) && kept.pictures.contains_key("x"));
        // With no full picture that could go, the few small copies stay all the same: letting
        // them go would not bring it under the limit, and nothing would stand in.
        let mut kept = Kept::new(440);
        kept.insert(&small_name("a"), square(2));
        kept.insert(&small_name("b"), square(2));
        kept.insert("x", square(11));
        assert_eq!(kept.bytes, 484 + 32, "the one just kept stays, and both small copies");
    }
}

// ---- NDI sources ----------------------------------------------------------------------------

/// How long a source that has stopped sending keeps its last picture on the screens.
pub const NDI_HOLD: Duration = Duration::from_secs(2);
/// How long the picture then takes to fade out, and to fade back in when the source returns.
pub const NDI_FADE: Duration = Duration::from_millis(500);

/// What is known of one NDI source's pictures (see [`show_ndi`]).
#[derive(Clone, Copy)]
struct NdiTiming {
    revision: u64,
    has_picture: bool,
    /// When its newest picture arrived.
    last: Instant,
    /// After a gap long enough for the picture to have begun fading out: when the new picture
    /// came, and how visible the old one then was, from where it fades back in.
    back: Option<(Instant, f32)>,
    /// True while the app is receiving the source.
    receiving: bool,
    /// The app says the source isn't there (not on the network, or not answering).
    missing: bool,
    /// Its sender is there and sends a new picture only when something moves ([`set_mirror_there`]):
    /// while it is received its last picture is as good as new, however long ago it came.
    there: bool,
    /// When its newest picture was taken, for a source that says ([`show_taken`]).
    taken: Option<Instant>,
}

impl NdiTiming {
    /// A source nothing is known of yet.
    fn new(now: Instant) -> NdiTiming {
        NdiTiming {
            revision: 0,
            has_picture: false,
            last: now,
            back: None,
            receiving: false,
            missing: false,
            there: false,
            taken: None,
        }
    }

    /// When its picture was last good: its newest one's arrival, or now while its sender is there.
    fn good_at(&self, now: Instant) -> Instant {
        if self.there && self.receiving { now } else { self.last }
    }

    /// Changes what [`NdiTiming::good_at`] goes by. A picture that was good until now is held and
    /// fades from now on, not from when it came.
    fn change(&mut self, now: Instant, change: impl FnOnce(&mut NdiTiming)) {
        self.last = self.good_at(now);
        change(self);
    }
}

static NDI: Mutex<Option<HashMap<String, NdiTiming>>> = Mutex::new(None);
static NDI_CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The name an NDI source's newest picture is kept under.
fn ndi_key(source: &str) -> String {
    if source == MIRROR_SOURCE { "mirror:".to_owned() } else { format!("ndi:{source}") }
}

/// How visible an NDI source's picture is: whole while pictures keep coming and for
/// [`NDI_HOLD`] after the last, then fading to nothing over [`NDI_FADE`]; after a gap that
/// began the fade, fading back in over [`NDI_FADE`] from where it had got to.
fn ndi_visible(last: Instant, back: Option<(Instant, f32)>, now: Instant) -> f32 {
    let quiet = now.saturating_duration_since(last);
    let out = if quiet <= NDI_HOLD {
        1.0
    } else {
        (1.0 - (quiet - NDI_HOLD).as_secs_f32() / NDI_FADE.as_secs_f32()).clamp(0.0, 1.0)
    };
    let back_in = back.map_or(1.0, |(at, from)| {
        let t = (now.saturating_duration_since(at).as_secs_f32() / NDI_FADE.as_secs_f32()).clamp(0.0, 1.0);
        from + (1.0 - from) * t
    });
    out.min(back_in)
}

/// The fade back in ([`NdiTiming::back`]) once a picture has come `now`: one of its own after a gap
/// that began the fade out, else the one going on, so the pictures after the first don't end it.
fn ndi_comes_back(last: Instant, back: Option<(Instant, f32)>, now: Instant) -> Option<(Instant, f32)> {
    if now.saturating_duration_since(last) > NDI_HOLD { Some((now, ndi_visible(last, back, now))) } else { back }
}

/// An NDI source's newest picture, as its receiver's thread hands it over: every box showing the
/// source shows it from now on. Says the source is sending, and that the screens must draw again.
pub fn show_ndi(source: &str, picture: Picture) {
    show_taken(source, picture, None);
}

/// [`show_ndi`], for a source that knows when its picture was taken (a camera or a capture card
/// on this computer): whoever shows the picture can then say how long it took to reach a
/// screen ([`ndi_taken`]).
pub fn show_taken(source: &str, picture: Picture, taken: Option<Instant>) {
    show_picture(&ndi_key(source), picture);
    note_input_picture(source, taken);
}

/// Updates visibility and timing for a capture frame that the screens receive separately.
pub fn note_input_picture(source: &str, taken: Option<Instant>) {
    let now = Instant::now();
    if let Ok(mut all) = NDI.lock() {
        let all = all.get_or_insert_with(HashMap::new);
        let back = all.get(source).and_then(|was| ndi_comes_back(was.good_at(now), was.back, now));
        let receiving = all.get(source).is_none_or(|was| was.receiving);
        let there = all.get(source).is_some_and(|was| was.there);
        let revision = next_ndi_revision();
        all.insert(
            source.to_owned(),
            NdiTiming { revision, has_picture: true, last: now, back, receiving, missing: false, there, taken },
        );
    }
    // Whoever draws the screens is told at once, so the picture doesn't wait for its next look.
    if taken.is_some() {
        input_picture_came();
    }
}

/// Has whoever draws the screens look for a live input's new picture now, not at its next look:
/// for pictures handed over without the moment they were taken (a mirrored screen's).
pub fn input_picture_came() {
    let came = ON_TAKEN.lock().ok().and_then(|came| came.clone());
    if let Some(came) = came {
        came();
    }
}

/// Called with each picture shown with the moment it was taken ([`show_taken`]), and by
/// [`input_picture_came`], on the thread that shows it: it should only wake whoever draws.
static ON_TAKEN: Mutex<Option<std::sync::Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// Has `came` called whenever a camera's, a capture card's or a mirrored screen's new picture is
/// there ([`show_taken`], [`input_picture_came`]). Set by the thread that draws the screens; one started later takes its place.
pub fn on_taken_picture(came: impl Fn() + Send + Sync + 'static) {
    if let Ok(mut on_taken) = ON_TAKEN.lock() {
        *on_taken = Some(std::sync::Arc::new(came));
    }
}

/// When a source's newest picture was taken, and which picture that is (a number that changes
/// with each one); `None` for a source that doesn't say, or has none.
pub fn ndi_taken(source: &str) -> Option<(u64, Instant)> {
    let all = NDI.lock().ok()?;
    let timing = all.as_ref()?.get(source)?;
    Some((timing.revision, timing.taken?))
}

/// Says whether the app is receiving a source now, and whether it knows the source isn't there.
/// Not receiving, a source's last picture stays (small) for the editor and thumbnails and
/// nothing is called missing.
pub fn set_ndi_receiving(source: &str, receiving: bool, missing: bool) {
    let mut starts = false;
    let mut stopped = None;
    if let Ok(mut all) = NDI.lock() {
        let all = all.get_or_insert_with(HashMap::new);
        let now = Instant::now();
        let timing = all.entry(source.to_owned()).or_insert_with(|| NdiTiming::new(now));
        starts = receiving && !timing.receiving;
        let stops = timing.receiving && !receiving;
        if starts {
            timing.last = now;
            timing.back = None;
            timing.has_picture = false;
        }
        if timing.receiving != receiving || timing.missing != missing {
            timing.revision = next_ndi_revision();
        }
        timing.change(now, |timing| timing.receiving = receiving);
        timing.missing = missing;
        stopped = stops.then_some(timing.revision);
    }
    if starts {
        // A thumbnail from a previous connection is no longer a live picture. The app calls
        // this before enabling the new receiver.
        forget_picture(&ndi_key(source));
    }
    if let Some(revision) = stopped {
        SCREEN_QUEUE.push(PictureWork::ShrinkNdi(source.to_owned(), revision));
    }
}

/// Shrinks a stopped source's still away from the receiver and drawing threads.
fn shrink_stopped_ndi(source: &str, revision: u64) {
    let still_stopped = || {
        NDI.lock().is_ok_and(|all| {
            all.as_ref().and_then(|all| all.get(source)).is_some_and(|timing| timing.revision == revision)
        })
    };
    if !still_stopped() {
        return;
    }
    let key = ndi_key(source);
    let Some(picture) = shown(&key).filter(|picture| picture.width().max(picture.height()) > SMALL_SIDE) else {
        return;
    };
    let small = picture.shrunk(SMALL_SIDE);
    // A restart forgets the old picture before the receiver can publish its first one.
    if still_stopped()
        && let Some(kept) = KEPT.get()
        && let Ok(mut kept) = timed_lock(kept)
        && kept
            .pictures
            .get(&key)
            .and_then(|(picture, _)| picture.as_ref())
            .is_some_and(|current| current.same_as(&picture))
    {
        kept.insert(&key, Some(small));
    }
}

fn next_ndi_revision() -> u64 {
    NDI_CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// Whether a source being received has given a picture recently enough to show.
pub fn ndi_ready(source: &str) -> bool {
    ndi_quiet(source).is_some_and(|quiet| quiet < NDI_HOLD) && shown(&ndi_key(source)).is_some()
}

/// Forgets what is kept of a source's pictures.
pub fn forget_ndi(source: &str) {
    forget_picture(&ndi_key(source));
    if let Ok(mut all) = NDI.lock()
        && let Some(all) = all.as_mut()
        && all.remove(source).is_some()
    {
        next_ndi_revision();
    }
}

/// The small CPU picture used by the editor for a capture input. The receiver separately
/// marks each live frame's arrival, so a sampled thumbnail never changes its timing.
pub fn show_input_thumbnail(source: &str, picture: Picture) {
    show_picture(&ndi_key(source), picture);
    next_ndi_revision();
}

thread_local! {
    static CAPTURE_PICTURES: std::cell::RefCell<Vec<(String, Picture, f32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Uses the screens' textures while building their scene. The operator's own painter can
/// only draw the CPU thumbnail, since the texture is registered with the screens' painter.
/// Beside each is how visible it may be at most (0 to 1), whatever is said of its source while
/// the scene is being built.
pub fn with_capture_pictures<R>(pictures: Vec<(String, Picture, f32)>, build: impl FnOnce() -> R) -> R {
    struct Restore(Vec<(String, Picture, f32)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CAPTURE_PICTURES.replace(std::mem::take(&mut self.0));
        }
    }
    let _restore = Restore(CAPTURE_PICTURES.replace(pictures));
    build()
}

/// What one NDI box needs to be drawn.
pub(crate) struct NdiShown {
    pub picture: Option<Picture>,
    /// 0 to 1, how visible it is on the screens.
    pub visible: f32,
    /// True when the source is, as far as the app knows, not sending.
    pub stopped: bool,
}

pub(crate) fn ndi_shown(source: &str) -> NdiShown {
    let now = Instant::now();
    let timing = NDI.lock().ok().and_then(|all| all.as_ref().and_then(|all| all.get(source).copied()));
    let lent = CAPTURE_PICTURES.with_borrow(|pictures| {
        pictures.iter().find(|(name, ..)| name == source).map(|(_, picture, most)| (picture.clone(), *most))
    });
    let (picture, most) = match lent {
        Some((picture, most)) => (Some(picture), most),
        None => (shown(&ndi_key(source)), 1.0),
    };
    match timing {
        None => NdiShown { visible: if picture.is_some() { most } else { 0.0 }, picture, stopped: false },
        Some(timing) => {
            let good_at = timing.good_at(now);
            let quiet = now.saturating_duration_since(good_at) > NDI_HOLD;
            NdiShown {
                visible: if picture.is_some() { ndi_visible(good_at, timing.back, now).min(most) } else { 0.0 },
                stopped: timing.receiving && (timing.missing || quiet),
                picture,
            }
        }
    }
}

/// How long a source being received has gone without a picture (from when it was first wanted, if
/// none has come); `None` when it isn't being received.
pub fn ndi_quiet(source: &str) -> Option<Duration> {
    let all = NDI.lock().ok()?;
    let timing = all.as_ref()?.get(source)?;
    let now = Instant::now();
    timing.receiving.then(|| now.saturating_duration_since(timing.good_at(now)))
}

/// A number that changes whenever any NDI picture arrives or a source starts or stops being
/// received. The editor uses it to check for new pictures.
pub fn ndi_changes() -> u64 {
    NDI_CHANGES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Each source's picture revision and visibility, in order. Unrelated sources leave these
/// values alone. Visibility also changes during a fade, without a new picture.
pub fn ndi_activity<'a>(sources: impl IntoIterator<Item = &'a String>) -> Vec<(u64, f32)> {
    let now = Instant::now();
    let all = NDI.lock().ok();
    sources
        .into_iter()
        .map(|source| {
            all.as_ref().and_then(|all| all.as_ref().and_then(|all| all.get(source))).map_or((0, 0.0), |timing| {
                let visible = if timing.has_picture { ndi_visible(timing.good_at(now), timing.back, now) } else { 0.0 };
                (timing.revision, visible)
            })
        })
        .collect()
}

/// How visible each source's picture is, in the order given.
pub fn ndi_visibility<'a>(sources: impl IntoIterator<Item = &'a String>) -> Vec<f32> {
    ndi_activity(sources).into_iter().map(|(_, visible)| visible).collect()
}

// ---- A phone's, tablet's or computer's screen shown to this computer -------------------------

/// The name the pictures of a mirrored screen (an iPhone, iPad or Mac showing its screen to
/// this computer) go under, in the list of sources a screen watches beside its NDI sources. It
/// is no NDI source's name (NDI names hold no such character), and its pictures are kept in a
/// name space of their own (`mirror:` beside `ndi:`). One sender at a time, so one name.
pub const MIRROR_SOURCE: &str = sp_model::AIRPLAY_SOURCE;

/// A mirrored screen's newest picture, as the thread reading it hands it over: every Phone or
/// iPad Screen box shows it from now on, through the same door as an NDI source's
/// ([`show_ndi`]), so it holds and fades the same way when the sender goes.
pub fn show_mirror(picture: Picture) {
    show_ndi(MIRROR_SOURCE, picture);
}

/// Says whether a slide on screen or being edited has a box for a mirrored screen, and whether
/// nobody is showing one (see [`set_ndi_receiving`]).
pub fn set_mirror_receiving(receiving: bool, missing: bool) {
    set_ndi_receiving(MIRROR_SOURCE, receiving, missing);
}

/// Says whether the device that shows its screen is there. While it is, its last picture stays: a
/// screen that isn't moving sends no other, and that is no source that stopped. Once it has gone
/// the picture is held and fades as such a source's does.
///
/// Said once as the device is let in and once as it goes, by whoever hears of it, so that nothing
/// has to go on saying it: the picture is on the audience's screens, however busy the
/// operator's window is.
pub fn set_mirror_there(there: bool) {
    let now = Instant::now();
    if let Ok(mut all) = NDI.lock() {
        let all = all.get_or_insert_with(HashMap::new);
        if there {
            // (Received until the app says otherwise, as with a first picture: that one may come
            // before the app says so, and would be taken for one from before.)
            all.entry(MIRROR_SOURCE.to_owned()).or_insert_with(|| NdiTiming {
                revision: next_ndi_revision(),
                receiving: true,
                ..NdiTiming::new(now)
            });
        }
        if let Some(timing) = all.get_mut(MIRROR_SOURCE) {
            timing.change(now, |timing| timing.there = there);
        }
    }
}

/// How long the mirrored screen has gone without a picture ([`ndi_quiet`]).
pub fn mirror_quiet() -> Option<Duration> {
    ndi_quiet(MIRROR_SOURCE)
}

/// Forgets what is kept of the mirrored screen's pictures: its sender has gone, and the next
/// one's screen is another's.
pub fn forget_mirror() {
    forget_ndi(MIRROR_SOURCE);
}

#[cfg(test)]
mod mirror_tests {
    use super::*;

    /// One test, since the mirrored screen is one name shared by every test in the program.
    #[test]
    fn a_mirrored_screen_goes_through_the_ndi_door_under_a_name_of_its_own() {
        assert_eq!(ndi_key(MIRROR_SOURCE), "mirror:");
        assert_eq!(ndi_key("PC (Camera)"), "ndi:PC (Camera)");
        forget_mirror();
        assert!(ndi_shown(MIRROR_SOURCE).picture.is_none());
        set_mirror_receiving(true, true);
        assert!(ndi_shown(MIRROR_SOURCE).stopped, "nobody is showing a screen");
        let before = ndi_changes();
        show_mirror(Picture::from_rgba(2, 2, vec![255; 16]).unwrap());
        assert!(ndi_changes() > before, "the screens are told to draw again");
        let shown = ndi_shown(MIRROR_SOURCE);
        assert!(shown.picture.is_some() && shown.visible == 1.0 && !shown.stopped);
        assert_eq!(ndi_visibility([MIRROR_SOURCE.to_owned()].iter()), [1.0]);
        assert!(mirror_quiet().is_some_and(|quiet| quiet < Duration::from_secs(1)));
        // No NDI source of any name shows it.
        assert!(ndi_shown("mirror").picture.is_none() && ndi_shown("").picture.is_none());
        // A still screen whose device is there: its picture never starts to fade, however long
        // ago it came and though nobody says a word meanwhile.
        let came = |ago: Duration| {
            if let Ok(mut all) = NDI.lock() {
                let timing = all.as_mut().unwrap().get_mut(MIRROR_SOURCE).unwrap();
                timing.last = Instant::now().checked_sub(ago).unwrap();
            }
        };
        set_mirror_there(true);
        came(Duration::from_secs(600));
        let shown = ndi_shown(MIRROR_SOURCE);
        assert!(shown.visible == 1.0 && !shown.stopped);
        assert_eq!(ndi_visibility([MIRROR_SOURCE.to_owned()].iter()), [1.0]);
        assert_eq!(mirror_quiet(), Some(Duration::ZERO));
        // Its next picture is no return from a dropout: whole at once.
        show_mirror(Picture::from_rgba(2, 2, vec![200; 16]).unwrap());
        assert_eq!(ndi_shown(MIRROR_SOURCE).visible, 1.0);
        // No box wants it for a while: as for any source, and whole again with the next.
        came(Duration::from_secs(600));
        set_mirror_receiving(false, false);
        assert!(mirror_quiet().is_none() && ndi_shown(MIRROR_SOURCE).visible == 1.0, "it is held from now on");
        came(Duration::from_secs(5));
        assert_eq!(ndi_shown(MIRROR_SOURCE).visible, 0.0);
        set_mirror_receiving(true, false);
        show_mirror(Picture::from_rgba(2, 2, vec![200; 16]).unwrap());
        assert_eq!(ndi_shown(MIRROR_SOURCE).visible, 1.0);
        // It goes: held from that moment, not from when its picture came, then faded out.
        came(Duration::from_secs(600));
        set_mirror_there(false);
        assert!(ndi_shown(MIRROR_SOURCE).visible == 1.0 && mirror_quiet().unwrap() < Duration::from_secs(1));
        came(NDI_HOLD + NDI_FADE / 2);
        let fading = ndi_shown(MIRROR_SOURCE).visible;
        assert!(fading > 0.0 && fading < 1.0, "{fading}");
        came(Duration::from_secs(5));
        assert_eq!(ndi_shown(MIRROR_SOURCE).visible, 0.0);
        assert!(ndi_shown(MIRROR_SOURCE).stopped);
        // Another is let in: nothing of the one before, and its own first picture stays though it
        // comes before the app says that it is received.
        forget_mirror();
        set_mirror_there(true);
        assert!(ndi_shown(MIRROR_SOURCE).picture.is_none());
        show_mirror(Picture::from_rgba(2, 2, vec![100; 16]).unwrap());
        set_mirror_receiving(true, false);
        came(Duration::from_secs(600));
        let shown = ndi_shown(MIRROR_SOURCE);
        assert!(shown.picture.is_some() && shown.visible == 1.0 && !shown.stopped);
        set_mirror_there(false);
        forget_mirror();
        // Nobody's going leaves nothing behind.
        set_mirror_there(false);
        assert!(mirror_quiet().is_none());
        assert!(ndi_shown(MIRROR_SOURCE).picture.is_none());
        assert!(mirror_quiet().is_none());
    }
}

#[cfg(test)]
mod ndi_tests {
    use super::*;

    #[test]
    fn a_source_that_stops_holds_its_picture_two_seconds_then_fades_over_half_of_one() {
        let began = Instant::now();
        let at = |seconds: f32| ndi_visible(began, None, began + Duration::from_secs_f32(seconds));
        assert_eq!(at(0.0), 1.0);
        assert_eq!(at(1.99), 1.0, "a hiccup passes unseen");
        assert_eq!(at(2.0), 1.0);
        assert!((at(2.25) - 0.5).abs() < 0.01, "half way through the fade");
        assert_eq!(at(2.5), 0.0);
        assert_eq!(at(60.0), 0.0, "never a frozen face");
    }

    #[test]
    fn a_source_that_returns_fades_back_in_from_where_it_was() {
        let began = Instant::now();
        let back = Some((began + Duration::from_secs(10), 0.0));
        let at = |seconds: f32| {
            ndi_visible(began + Duration::from_secs(10), back, began + Duration::from_secs_f32(10.0 + seconds))
        };
        assert_eq!(at(0.0), 0.0);
        assert!((at(0.25) - 0.5).abs() < 0.01);
        assert_eq!(at(0.5), 1.0);
        // Back during the fade-out, at 0.4: it rises from there.
        let partway = Some((began, 0.4));
        assert!((ndi_visible(began, partway, began) - 0.4).abs() < 0.01);
    }

    /// A camera that comes back sends one picture after another: the second and those after it go on
    /// with the fade the first began, and never end it.
    #[test]
    fn the_pictures_after_the_one_that_came_back_go_on_with_its_fade() {
        let began = Instant::now();
        let at = |ms: u64| began + Duration::from_millis(ms);
        // Its last picture came at 0, and those after the gap each 100 ms from ten seconds on.
        let (mut last, mut back) = (began, None);
        let mut comes = |ms: u64| {
            back = ndi_comes_back(last, back, at(ms));
            last = at(ms);
            ndi_visible(last, back, last)
        };
        let seen: Vec<f32> = (0..7).map(|picture| comes(10_000 + picture * 100)).collect();
        for (seen, fade) in seen.iter().zip([0.0, 0.2, 0.4, 0.6, 0.8, 1.0, 1.0]) {
            assert!((seen - fade).abs() < 0.01, "{seen} for {fade}");
        }
        // Gone again and back again: a fade of its own.
        assert_eq!(comes(20_000), 0.0);
        assert!((comes(20_250) - 0.5).abs() < 0.01);
        // A source is told of its pictures by the same rule.
        let source = "TEST-PC (comes back)";
        forget_ndi(source);
        note_input_picture(source, None);
        if let Ok(mut all) = NDI.lock() {
            let timing = all.as_mut().unwrap().get_mut(source).unwrap();
            timing.last = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
        }
        let fade = || NDI.lock().unwrap().as_ref().unwrap()[source].back;
        note_input_picture(source, None);
        let first = fade();
        assert!(first.is_some());
        note_input_picture(source, None);
        assert_eq!(fade(), first, "the next picture goes on with it");
        forget_ndi(source);
    }

    /// A texture handed over with how visible it was is no more visible than that, though its source
    /// is forgotten, or begins again, while the scene is being built.
    #[test]
    fn a_picture_handed_over_is_never_more_visible_than_it_was_said_to_be() {
        let source = "TEST-PC (handed over)";
        let seen = |most: f32| {
            let picture = Picture::from_rgba(2, 2, vec![255; 16]).unwrap();
            with_capture_pictures(vec![(source.to_owned(), picture, most)], || ndi_shown(source).visible)
        };
        forget_ndi(source);
        assert_eq!([seen(0.0), seen(0.25), seen(1.0)], [0.0, 0.25, 1.0], "nothing is said of it");
        set_ndi_receiving(source, true, false);
        assert_eq!([seen(0.0), seen(0.25), seen(1.0)], [0.0, 0.25, 1.0], "it begins again");
        forget_ndi(source);
    }

    #[test]
    fn one_source_shared_by_two_boxes_is_one_picture_with_one_timing() {
        let source = "TEST-PC (shared one)";
        show_ndi(source, Picture::from_rgba(2, 2, vec![255; 16]).unwrap());
        let (a, b) = (ndi_shown(source), ndi_shown(source));
        assert!(a.picture.as_ref().unwrap().same(b.picture.as_ref().unwrap()));
        assert_eq!((a.visible, b.visible), (1.0, 1.0));
        assert!(!a.stopped);
        forget_ndi(source);
        assert!(ndi_shown(source).picture.is_none());
    }
}
