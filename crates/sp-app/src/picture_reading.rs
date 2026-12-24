//! Reads pictures' files with bounds: what a file says of its size is looked at first, and one
//! that would take more memory than a computer can spare is refused before any of it is unpacked.
//!
//! A picture file can be small and still unpack to gigabytes (one colour, thirty thousand pixels
//! a side), and the decoders make room for all of it as soon as they are asked. On a computer
//! with little memory (a Raspberry Pi) the system then ends the app, and the screens go dark.
//! So every picture a person adds, a phone sends, a presentation holds or a site gives goes
//! through [`pixels`] (or [`decode`], which makes of them what the screens draw):
//!
//! 1. its size is read from its first bytes, and what unpacking it will take is worked out from
//!    its format ([`Header::need`]);
//! 2. one past the [`Bounds`] is refused, saying so;
//! 3. a large one waits for its turn, so several sent together never add up, and those for the
//!    screens go before the media bin's small copies; one too large for the memory free then waits
//!    a little for more ([`turn`]);
//! 4. a large PNG is shrunk row by row as it is unpacked, so it is never held whole;
//! 5. one no longer wanted (deleted, or changed) is given up, waiting or between two rows
//!    ([`Wanted`]): a PNG of one colour can take a small computer a minute, and holds the turn;
//! 6. one whose file doesn't answer any more (on a drive that has gone) loses its turn to the next
//!    ([`at_file`]).
//!
//! What is refused is therefore what a picture costs, not how many pixels it has: a PNG of 800
//! million takes some hundred megabytes, a JPEG that has to be held whole takes gigabytes. A Mac's
//! own reader shrinks both as it unpacks them ([`system_need`]).
//!
//! Animated pictures are shown as their first picture alone, so their other pictures cost
//! nothing. A decoder that panics is a file that can't be read, on whatever thread it ran.

use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat};
use sp_render::Picture;

use crate::i18n::{t, tf};

pub mod at_file;

use at_file::{Answering, AtFile};

/// The most pixels a picture may have, however little memory it takes: a bound on the time a
/// file made to be slow can take. A banner three metres by one scanned at 600 dots an inch is
/// 1,670 million; phones make 200 million.
pub const MOST_PIXELS: u64 = 2_000_000_000;

/// The most pixels a picture sent from a page may have: what the largest phone photos have.
pub const MOST_SENT: u64 = 200_000_000;

/// The most memory unpacking one picture may take, where the computer's own isn't known.
const MOST_MEMORY: u64 = 2 * 1024 * 1024 * 1024;

/// One picture may take one part in this many of a Mac's or a Windows computer's memory ([`share`]).
const ONE_IN: u64 = 2;

/// The longest side a picture is reckoned for before the screens' size is known.
const SCREEN: u32 = 3840;

/// A picture that takes more than this to unpack waits until no other such picture is being
/// unpacked. A photo of 12 megapixels takes twice this, a full HD background a tenth.
const LARGE: u64 = 96 * 1024 * 1024;

/// A picture that takes no more than this, or than a third of what one may take on this computer,
/// is an ordinary one (a photo of 12 megapixels takes 300 MB for a 4K screen): never refused for
/// the memory free now.
const ORDINARY: u64 = 384 * 1024 * 1024;

/// How often the memory free is looked at again when there isn't enough, and how long after.
const LOOKS: u32 = 5;
const LOOK_AGAIN: Duration = Duration::from_millis(400);

/// Memory left to the rest of the computer when a large picture is unpacked.
const KEEP_FREE: u64 = 128 * 1024 * 1024;

/// The longest file handed whole to the JPEG decoder without its size being known first.
const MOST_UNKNOWN_FILE: u64 = 256 * 1024 * 1024;

/// What a decoder may keep beside the pixels while a file's header is read (a colour profile).
const HEADER_MEMORY: u64 = 64 * 1024 * 1024;

/// Whether a picture being read is still wanted: shared by whoever asked for it and the thread
/// that reads it.
#[derive(Clone, Debug, Default)]
pub struct Wanted(Arc<AtomicBool>);

impl Wanted {
    /// It isn't any more: a reading of it that waits for its turn ends now, one under way at its
    /// next row. Never waits for a picture being unpacked.
    pub fn let_go(&self) {
        {
            // (Under the lock, so one about to wait doesn't miss it.)
            let _line = line();
            self.0.store(true, Ordering::Release);
        }
        LINE_MOVED.notify_all();
    }

    pub fn still(&self) -> bool {
        !self.0.load(Ordering::Acquire)
    }

    fn check(&self) -> Result<(), Refused> {
        if self.still() { Ok(()) } else { Err(Refused::LetGo) }
    }
}

/// What a picture may be at most.
#[derive(Clone, Debug)]
pub struct Bounds {
    /// Pixels in all.
    pub pixels: u64,
    /// Pixels on either side.
    pub side: u32,
    /// Bytes of memory while it is unpacked.
    pub memory: u64,
    /// Bytes of memory free on this computer now, where that is known.
    pub free: fn() -> Option<u64>,
    /// Whether it is for the screens, and so takes its turn before those that aren't.
    pub first: bool,
    /// Whether it is still wanted.
    pub wanted: Wanted,
    /// How long one operation on a file may last before the turn it holds goes to the next.
    pub answers_within: Duration,
}

impl Default for Bounds {
    fn default() -> Bounds {
        static MEMORY: OnceLock<u64> = OnceLock::new();
        let memory = *MEMORY
            .get_or_init(|| memory_in_all().map_or(MOST_MEMORY, |memory| share(memory, !cfg!(target_os = "linux"))));
        Bounds {
            pixels: MOST_PIXELS,
            side: u32::MAX,
            memory,
            free: memory_free,
            first: false,
            wanted: Wanted::default(),
            answers_within: crate::video_wait::limit(),
        }
    }
}

/// What one picture may take of a computer's memory. A Mac and Windows make room by writing
/// memory out, and only get slow: half, which one read without that needs at most. Linux ends a
/// program instead, so there the memory free now is looked at too ([`turn`]), and says no first.
fn share(memory: u64, makes_room: bool) -> u64 {
    let share = if makes_room { memory / ONE_IN } else { memory / 4 * 3 };
    share.max(768 * 1024 * 1024)
}

/// The memory this computer has, where it says.
pub(crate) fn memory_in_all() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        Some(sp_video::memory_in_all())
    }
    #[cfg(windows)]
    {
        sp_winapi::process_stats()?.total_bytes
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        line_of(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemTotal:")
    }
}

/// Why a picture isn't read. The words are [`Refused::said`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Sent from a page, and more pixels than such a one may have ([`MOST_SENT`]).
    TooLargeToSend { width: u32, height: u32 },
    /// More pixels than allowed, or more memory than a picture may take on this computer; and the
    /// size of a copy that would do.
    TooLarge { width: u32, height: u32, fits: (u32, u32) },
    /// It could be read, but not with the memory free on this computer now: the bytes it needs,
    /// and the size of a copy that would do.
    NoMemory { needs: u64, fits: (u32, u32) },
    /// No pixels.
    Empty,
    /// Not a kind of picture read here.
    Unknown,
    /// A picture that can't be unpacked: damaged, or cut short.
    Damaged,
    /// The file couldn't be opened.
    Unopened(String),
    /// It was no longer wanted before it was read ([`Wanted`]): nobody is told.
    LetGo,
}

impl Refused {
    /// The sentence for the operator, or for the phone that sent it, naming the file.
    pub fn said(&self, name: &str) -> String {
        let because = |error: &str| {
            tf("media.not_opened", "{name}: could not be opened ({error}).", &[("name", name), ("error", error)])
        };
        match self {
            Refused::TooLarge { width, height, fits } => tf(
                "media.too_large",
                "{name}: too large to open on this computer ({width} × {height} pixels). Save a copy of at most {fit_width} × {fit_height} pixels and add that.",
                &[
                    ("name", name),
                    ("width", &width.to_string()),
                    ("height", &height.to_string()),
                    ("fit_width", &fits.0.to_string()),
                    ("fit_height", &fits.1.to_string()),
                ],
            ),
            Refused::TooLargeToSend { width, height } => tf(
                "media.too_large_sent",
                "{name}: too large to be sent from a page ({width} × {height} pixels; at most {most} million in all). Add it at the computer, or send a smaller copy.",
                &[
                    ("name", name),
                    ("width", &width.to_string()),
                    ("height", &height.to_string()),
                    ("most", &(MOST_SENT / 1_000_000).to_string()),
                ],
            ),
            Refused::NoMemory { needs, fits } => tf(
                "media.no_memory",
                "{name}: this computer hasn't enough free memory to open it (it takes {size}). Save a copy of at most {fit_width} × {fit_height} pixels and add that.",
                &[
                    ("name", name),
                    ("size", &crate::pack::size_words(*needs)),
                    ("fit_width", &fits.0.to_string()),
                    ("fit_height", &fits.1.to_string()),
                ],
            ),
            Refused::Empty => because(t("media.empty_inside", "the picture is empty")),
            Refused::Unknown => because(t("media.unknown_inside", "it isn't a picture SoftPresenter can read")),
            Refused::Damaged => because(t("media.damaged_inside", "the file is damaged or incomplete")),
            Refused::Unopened(error) => because(error),
            // (Never said to anyone.)
            Refused::LetGo => because("no longer wanted"),
        }
    }
}

/// Refuses a picture of a size that no picture may have.
fn check_size(width: u32, height: u32, bounds: &Bounds) -> Result<(), Refused> {
    if width == 0 || height == 0 {
        return Err(Refused::Empty);
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > bounds.pixels && pixels <= MOST_PIXELS && bounds.pixels == MOST_SENT {
        return Err(Refused::TooLargeToSend { width, height });
    }
    if pixels > bounds.pixels || width.max(height) > bounds.side {
        return Err(Refused::TooLarge { width, height, fits: smaller(width, height, |_, _| true) });
    }
    Ok(())
}

/// The size to say a copy may have: the largest of a few that `opens`, in the picture's shape.
/// The last opens on any computer.
fn smaller(width: u32, height: u32, opens: impl Fn(u32, u32) -> bool) -> (u32, u32) {
    let sizes = [8000, 6000, 4096, 1920].map(|side| fitted(width, height, side));
    sizes.into_iter().find(|&(width, height)| opens(width, height)).unwrap_or(sizes[3])
}

/// What a Mac's own reader takes at most for a picture of a size it says itself (one not read
/// here: a photo of an iPhone, a TIFF), or why it may not be asked. A TIFF in `strips` it shrinks as
/// it reads it (one of 800 megapixels took it no more than a small picture); any other kind is
/// reckoned as held whole, `whole` bytes a pixel.
pub fn system_need_for(
    (width, height): (u32, u32),
    strips: Option<Strips>,
    whole: u64,
    bounds: &Bounds,
) -> Result<u64, Refused> {
    check_size(width, height, bounds)?;
    let need = |across: u32, down: u32| {
        let pixels = u64::from(across) * u64::from(down);
        let Some(strips) = strips else { return pixels.saturating_mul(whole) };
        let strip = (u64::from(strips.rows.min(down)) * u64::from(across)).saturating_mul(strips.pixel);
        // Unpacked, and as the file has it if that is another way.
        let strip = strip.saturating_mul(if strips.plain { 1 } else { 2 });
        strip.saturating_add(u64::from(across) * 16 + pixels / 8)
    };
    if need(width, height) > bounds.memory {
        let fits = smaller(width, height, |width, height| need(width, height) <= bounds.memory);
        return Err(Refused::TooLarge { width, height, fits });
    }
    Ok(need(width, height))
}

/// Bytes a pixel takes of a picture a Mac's own reader holds whole: four values, each as deep as the file
/// has it (`depth` bits). One `misread` here may be of any kind, a JPEG in passes of four colours too, the
/// costliest there is of eight bits: twelve at least.
pub fn whole_pixel(depth: Option<u32>, misread: bool) -> u64 {
    let value = match depth.unwrap_or(8) {
        0..=8 => 1,
        9..=16 => 2,
        _ => 4,
    };
    (value * 4).max(if misread { 12 } else { 4 })
}

/// The larger of the two sizes, if a Mac's own reader finds another in a file (`system`, of its first
/// picture, the one it reads) than its header has as read here: what was reckoned is then of another
/// picture. One turned by its camera is the same, whichever way up.
pub fn sized_otherwise(path: &Path, system: (u32, u32)) -> Option<(u32, u32)> {
    let header = open(path).and_then(|mut source| caught(|| header(&mut source))).ok()?;
    larger_if_other((header.width, header.height), system)
}

fn larger_if_other(here: (u32, u32), system: (u32, u32)) -> Option<(u32, u32)> {
    let pixels = |(width, height): (u32, u32)| u64::from(width) * u64::from(height);
    (!same_sides(here, system)).then(|| if pixels(here) > pixels(system) { here } else { system })
}

fn same_sides((width, height): (u32, u32), other: (u32, u32)) -> bool {
    other == (width, height) || other == (height, width)
}

/// How a TIFF keeps its picture, when that is in strips one below the other, each a number of whole rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strips {
    rows: u32,
    /// Bytes of a pixel, unpacked.
    pixel: u64,
    /// Not compressed.
    plain: bool,
}

/// [`Strips`] of a file whose picture has this `size`, as the system says. `None`, and so reckoned as held
/// whole, for any other kind, for a TIFF in tiles or colour by colour, and for one that says anything in
/// a way that could be read otherwise. Only its header is read.
pub fn strips_of(path: &Path, size: (u32, u32)) -> Option<Strips> {
    strips(&mut open(path).ok()?, size)
}

fn strips<R: BufRead + Seek>(source: &mut R, size: (u32, u32)) -> Option<Strips> {
    /// The most bits a value has, and the most values a pixel: no TIFF a person has says more.
    const MOST: u32 = 64;
    let mut start = [0; 8];
    source.read_exact(&mut start).ok()?;
    let little = start.starts_with(b"II*\0");
    if !little && !start.starts_with(b"MM\0*") {
        return None;
    }
    let short = |b: [u8; 2]| u32::from(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) });
    let long = |b: [u8; 4]| if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) };
    let [.., a, b, c, d] = start;
    source.seek(SeekFrom::Start(long([a, b, c, d]).into())).ok()?;
    let mut count = [0; 2];
    source.read_exact(&mut count).ok()?;
    let (mut width, mut height) = (0, 0);
    // What it leaves out: one bit, one value a pixel, together, not compressed, and all of it one strip.
    let (mut deep, mut values, mut rows, mut together, mut plain) = (1, 1, u32::MAX, true, true);
    let (mut deep_at, mut last) = (None, 0);
    for _ in 0..short(count) {
        let mut entry = [0; 12];
        source.read_exact(&mut entry).ok()?;
        let [t0, t1, k0, k1, n0, n1, n2, n3, value @ ..] = entry;
        // Each once, and in order: of one given twice, readers take one or the other.
        let tag = short([t0, t1]);
        if tag <= last {
            return None;
        }
        last = tag;
        let (kind, many) = (short([k0, k1]), long([n0, n1, n2, n3]));
        let one = || match (kind, many) {
            (3, 1) => Some(short([value[0], value[1]])),
            (4, 1) => Some(long(value)),
            _ => None,
        };
        match tag {
            256 => width = one()?,
            257 => height = one()?,
            // Bits of each value of a pixel: here up to two, elsewhere in the file if more.
            258 => match (kind, many) {
                (3, 2) => deep = short([value[0], value[1]]).max(short([value[2], value[3]])),
                (3, 3..=MOST) => deep_at = Some((long(value), many as usize)),
                _ => deep = one()?,
            },
            259 => plain = one()? == 1,
            277 => values = one()?,
            278 => rows = one()?,
            284 => together = one()? == 1,
            // Tiles.
            322..=325 => return None,
            _ => {}
        }
    }
    if let Some((at, many)) = deep_at {
        source.seek(SeekFrom::Start(at.into())).ok()?;
        let mut bits = vec![0; many * 2];
        source.read_exact(&mut bits).ok()?;
        deep = bits.as_chunks::<2>().0.iter().map(|bits| short(*bits)).max()?;
    }
    let plausible = (1..=MOST).contains(&deep) && (1..=MOST).contains(&values) && rows > 0;
    if !plausible || !(together || values == 1) || !same_sides((width, height), size) {
        return None;
    }
    let pixel = (u64::from(deep) * u64::from(values)).div_ceil(8).max(4);
    Some(Strips { rows, pixel, plain })
}

/// What a Mac's own reader takes at most for a file whose size is read here, or why it may not
/// be asked for it.
pub fn system_need(path: &Path, bounds: &Bounds) -> Result<u64, Refused> {
    let mut source = open(path)?;
    caught(|| {
        let header = header(&mut source)?;
        check_size(header.width, header.height, bounds)?;
        header.within(Header::system_need, bounds.memory)
    })
}

/// The large pictures waiting to be unpacked, one at a time.
struct Line {
    holder: Option<Holder>,
    /// Those whose turn went to the next because their file didn't answer. One whose file does after
    /// all waits for the turn again ([`take_turn_back`]).
    passed_over: Vec<Holder>,
    /// How many of those waiting are for the screens.
    first: usize,
    /// The number the last turn was given.
    last: u64,
}

/// Who has the turn.
#[derive(Clone, Debug)]
struct Holder {
    turn: u64,
    first: bool,
    wanted: Wanted,
    answers_within: Duration,
    at: AtFile,
}

static LINE: Mutex<Line> = Mutex::new(Line { holder: None, passed_over: Vec::new(), first: 0, last: 0 });
static LINE_MOVED: Condvar = Condvar::new();

fn line() -> MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Holder {
    /// Waits for the turn, or takes it from one whose file doesn't answer. False once it is no longer
    /// wanted.
    fn wait(self, mut line: MutexGuard<'static, Line>) -> bool {
        line.first += usize::from(self.first);
        while self.wanted.still() {
            let now = Instant::now();
            let due = line.holder.as_ref().map(|holder| holder.at.due(now, self.answers_within));
            if due.is_none_or(|due| due <= now) && (self.first || line.first == 0) {
                break;
            }
            // (Looked at again only when it can have hung for long enough.)
            let within = due.map_or(self.answers_within, |due| due.saturating_duration_since(now));
            let within = within.max(Duration::from_millis(1));
            line = LINE_MOVED.wait_timeout(line, within).unwrap_or_else(PoisonError::into_inner).0;
        }
        line.first -= usize::from(self.first);
        if !self.wanted.still() {
            drop(line);
            // (Those that let it go before them may go now.)
            LINE_MOVED.notify_all();
            return false;
        }
        if let Some(hangs) = line.holder.replace(self) {
            line.passed_over.push(hangs);
            drop(line);
            crate::applog::event("media", "the file of a large picture doesn't answer: the next one has its turn");
        }
        true
    }
}

/// After an operation on a file: if it lasted so long that this thread's turn went to another picture,
/// waits for it again. An error once the picture is no longer wanted.
fn take_turn_back() -> std::io::Result<()> {
    let mut line = line();
    if line.passed_over.is_empty() {
        return Ok(());
    }
    let mine = AtFile::mine();
    let Some(at) = line.passed_over.iter().position(|holder| holder.at.is(&mine)) else { return Ok(()) };
    let holder = line.passed_over.remove(at);
    if holder.wait(line) { Ok(()) } else { Err(std::io::Error::other("no longer wanted")) }
}

/// One large picture's turn to be unpacked, until it is dropped, or its file doesn't answer while
/// another waits.
#[derive(Debug)]
pub struct Turn(u64);

impl Turn {
    /// Waits for its turn; `None` once it is no longer wanted.
    fn take(bounds: &Bounds) -> Option<Turn> {
        let mut line = line();
        line.last += 1;
        let turn = line.last;
        let (first, wanted, answers_within) = (bounds.first, bounds.wanted.clone(), bounds.answers_within);
        Holder { turn, first, wanted, answers_within, at: AtFile::mine() }.wait(line).then_some(Turn(turn))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut line = line();
        line.passed_over.retain(|holder| holder.turn != self.0);
        // (It may be another's by now.)
        if line.holder.take_if(|holder| holder.turn == self.0).is_some() {
            LINE_MOVED.notify_all();
        }
    }
}

/// Waits for a picture that takes `needs` bytes to have its turn; nothing to wait for unless it
/// is large, nor once it is no longer wanted (to be looked at after: [`Wanted::still`]). If the computer hasn't that much free then, the others go on and it looks again a few
/// times; one still without is an error, the bytes it may take now, unless it is an ordinary one.
/// Never called on the app's main thread, nor on the one that draws the screens.
pub fn turn(needs: u64, bounds: &Bounds) -> Result<Option<Turn>, u64> {
    if needs <= LARGE {
        return Ok(None);
    }
    let mut looks = 0;
    loop {
        let Some(turn) = Turn::take(bounds) else { return Ok(None) };
        looks += 1;
        let short = (bounds.free)().map(|free| free.saturating_sub(KEEP_FREE)).filter(|room| needs > *room);
        let short = match short {
            // (What Linux says is free is an estimate: it was never asked before.)
            Some(_) if looks >= LOOKS && needs <= ORDINARY.max(bounds.memory / 3) => None,
            short => short,
        };
        let Some(room) = short.or_else(|| not_given(needs)) else { return Ok(Some(turn)) };
        if looks >= LOOKS {
            return Err(room);
        }
        drop(turn);
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// Asks Windows for the memory a picture takes: what it may take instead, if Windows says no.
fn not_given(needs: u64) -> Option<u64> {
    // Windows says no when it can't back what is asked of it: asked for this way, a no is an
    // answer and not the end of the app. (Not elsewhere: they always say yes, and a Mac then
    // uses more memory than without the asking.)
    let given = !cfg!(windows) || {
        let mut room = Vec::<u8>::new();
        let given = usize::try_from(needs).is_ok_and(|needs| room.try_reserve_exact(needs).is_ok());
        // (Kept from being worked away as memory nobody uses.)
        drop(std::hint::black_box(room));
        given
    };
    (!given).then_some(needs / 2)
}

/// The memory free for programs on Linux, as the system reckons it; not known elsewhere, where
/// the system makes room by writing memory out.
fn memory_free() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    line_of(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemAvailable:")
}

/// A line of what Linux says of its memory, in bytes.
fn line_of(meminfo: &str, name: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|line| line.strip_prefix(name))?;
    line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?.checked_mul(1024)
}

/// What a file says of its picture, before it is unpacked.
#[derive(Clone, Debug)]
struct Header {
    format: ImageFormat,
    width: u32,
    height: u32,
    orientation: Orientation,
    /// Bytes of the picture once unpacked, as its decoder hands it over.
    unpacked: u64,
    /// Bytes the decoder keeps beside those while it works.
    beside: u64,
    /// Kept in rows from top to bottom, so a reader can shrink it as it is unpacked: a PNG that
    /// isn't interlaced (here too), a JPEG sent in one pass (a Mac's reader alone).
    in_rows: bool,
}

impl Header {
    /// The size it is shown at: turned as the camera held it.
    fn shown(&self) -> (u32, u32) {
        use Orientation::{Rotate90, Rotate90FlipH, Rotate270, Rotate270FlipH};
        let turned = matches!(self.orientation, Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH);
        if turned { (self.height, self.width) } else { (self.width, self.height) }
    }

    /// Bytes of memory that unpacking it and scaling it to `max_side` takes at most.
    fn need(&self, max_side: u32) -> u64 {
        let (width, height) = (u64::from(self.width), u64::from(self.height));
        let step = u64::from(step(self.width, self.height, max_side));
        let (across, down) = (width.div_ceil(step), height.div_ceil(step));
        // Scaling keeps a picture as wide as this one and as high as the last, in floats.
        // The last one is there twice at the end, as it was made and with its see-through part.
        let (wide, high) = fitted(self.width, self.height, max_side);
        let (wide, high) = (u64::from(wide), u64::from(high));
        let scaling = if high < height { across * high * 16 } else { 0 } + wide * high * 8;
        if step == 1 {
            return self.unpacked + self.beside.max(scaling);
        }
        let reduced = across * down * 4;
        if self.shrunk_by_rows() {
            return width * 16 + reduced + scaling;
        }
        (self.unpacked + self.beside.max(reduced)).max(reduced + scaling)
    }

    fn shrunk_by_rows(&self) -> bool {
        self.in_rows && self.format == ImageFormat::Png
    }

    /// Bytes of memory that a Mac's own reader takes at most: it shrinks what is kept in rows as
    /// it reads it, and holds the rest whole.
    fn system_need(&self) -> u64 {
        let pixels = u64::from(self.width) * u64::from(self.height);
        if self.in_rows {
            return u64::from(self.width) * 16 + pixels / 8;
        }
        // (A JPEG in passes of 200 megapixels took it 1.1 GB, an interlaced PNG 0.7 GB.)
        let beside = if matches!(self.format, ImageFormat::Jpeg | ImageFormat::Gif) { self.beside } else { 0 };
        (self.unpacked + beside).max(pixels * 4)
    }

    /// What it takes by `need`, if that is within `room`; refused with a size that is, if not.
    fn within(&self, need: impl Fn(&Header) -> u64, room: u64) -> Result<u64, Refused> {
        let needs = need(self);
        if needs <= room {
            return Ok(needs);
        }
        Err(Refused::TooLarge { width: self.width, height: self.height, fits: self.smaller(need, room) })
    }

    /// The size of a copy of the same kind that takes no more than `room` by `need`.
    fn smaller(&self, need: impl Fn(&Header) -> u64, room: u64) -> (u32, u32) {
        let pixels = u128::from(self.width) * u128::from(self.height);
        smaller(self.width, self.height, |width, height| {
            let part = |bytes: u64| {
                let part = u128::from(bytes) * u128::from(width) * u128::from(height) / pixels.max(1);
                u64::try_from(part).unwrap_or(u64::MAX)
            };
            let (unpacked, beside) = (part(self.unpacked), part(self.beside));
            need(&Header { width, height, unpacked, beside, ..self.clone() }) <= room
        })
    }
}

/// How many pixels each way become one before the last scaling: as many as leave the picture at
/// least twice as large as it will be, so the last scaling still makes the picture.
fn step(width: u32, height: u32, max_side: u32) -> u32 {
    width.max(height).checked_div(max_side).map_or(1, |times| (times / 2).max(1))
}

/// The size of a picture scaled to no more than `max_side` on its longer side, never enlarged.
fn fitted(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let longer = width.max(height);
    if max_side == 0 || longer <= max_side {
        return (width, height);
    }
    let scaled = |side: u32| {
        let side = (u64::from(side) * u64::from(max_side) * 2 + u64::from(longer)) / (u64::from(longer) * 2);
        u32::try_from(side).unwrap_or(max_side).max(1)
    };
    (scaled(width), scaled(height))
}

/// Reads and unpacks a picture's file, scaled to no more than `max_side` on its longer side and
/// turned as its camera held it.
pub fn decode_file(path: &Path, max_side: u32, bounds: &Bounds) -> Result<Picture, Refused> {
    decode(open(path)?, max_side, bounds)
}

/// How big a picture's file says it is, the way up its camera held it, if it is one that would
/// be read: here, or by a Mac's own reader. Only the file's start is read.
pub fn size_of_file(path: &Path, bounds: &Bounds) -> Result<(u32, u32), Refused> {
    let mut source = open(path)?;
    caught(|| {
        let header = header(&mut source)?;
        check_size(header.width, header.height, bounds)?;
        header.within(
            |header| {
                let here = header.need(SCREEN);
                if cfg!(target_os = "macos") { here.min(header.system_need()) } else { here }
            },
            bounds.memory,
        )?;
        Ok(header.shown())
    })
}

fn open(path: &Path) -> Result<std::io::BufReader<Answering>, Refused> {
    Answering::open(path).map(std::io::BufReader::new).map_err(|e| Refused::Unopened(e.to_string()))
}

/// How much of a file is read at a time by [`read_through`]: a slow share answers for this much in time.
const PART: usize = 256 * 1024;

/// Reads a file the system then reads by itself, so that one that doesn't answer is noticed here
/// ([`at_file`]) and before its turn. The system then has it from its memory of files just read.
pub fn read_through(path: &Path, wanted: &Wanted) -> Result<(), Refused> {
    let mut file = open(path)?.into_inner();
    let mut part = vec![0; PART];
    while file.read(&mut part).map_err(unread)? > 0 {
        wanted.check()?;
    }
    Ok(())
}

/// Reads the start of a file that is then opened by itself elsewhere (a video), for the same reason.
/// Why it can't be read is said there.
pub fn read_start(path: &Path) {
    if let Ok(mut file) = Answering::open(path) {
        let _ = file.read(&mut [0; 4096]);
    }
}

/// Unpacks a picture for the screens (see the module's head). Not for the app's main thread.
pub fn decode<R: BufRead + Seek>(source: R, max_side: u32, bounds: &Bounds) -> Result<Picture, Refused> {
    let rgba = pixels(source, max_side, Way::Up, bounds)?.into_rgba8();
    let (width, height) = rgba.dimensions();
    Picture::from_rgba(width, height, rgba.into_raw()).ok_or(Refused::Empty)
}

/// Which way up a picture's pixels are given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Turned as its camera held it.
    Up,
    /// As they lie in the file: what a part of a picture given in the file's own measures is
    /// cut from.
    Stored,
}

/// The size of a picture as its pixels lie in the file, if it is within the bounds. Nothing of
/// it is unpacked.
pub fn stored_size<R: BufRead + Seek>(mut source: R, bounds: &Bounds) -> Result<(u32, u32), Refused> {
    caught(|| {
        let header = header(&mut source)?;
        check_size(header.width, header.height, bounds)?;
        Ok((header.width, header.height))
    })
}

/// Unpacks a picture to its pixels, no more than `max_side` on its longer side (0: as many as it
/// has). Not for the app's main thread.
pub fn pixels<R: BufRead + Seek>(
    mut source: R,
    max_side: u32,
    way: Way,
    bounds: &Bounds,
) -> Result<DynamicImage, Refused> {
    caught(|| {
        let header = header(&mut source)?;
        check_size(header.width, header.height, bounds)?;
        let need = |header: &Header| header.need(max_side);
        let needs = header.within(need, bounds.memory)?;
        let _turn =
            turn(needs, bounds).map_err(|room| Refused::NoMemory { needs, fits: header.smaller(need, room) })?;
        bounds.wanted.check()?;
        source.seek(SeekFrom::Start(0)).map_err(unread)?;
        let step = step(header.width, header.height, max_side);
        let picture = if header.shrunk_by_rows() && step > 1 {
            reduced_png(&mut source, &header, step, &bounds.wanted)?
        } else {
            let whole = unpacked(&mut source, &header)?;
            bounds.wanted.check()?;
            if step > 1 { reduced(whole, step) } else { whole }
        };
        bounds.wanted.check()?;
        let (width, height) = fitted(header.width, header.height, max_side);
        let mut picture = if (picture.width(), picture.height()) == (width, height) {
            picture
        } else {
            picture.resize_exact(width, height, image::imageops::FilterType::Triangle)
        };
        if way == Way::Up {
            picture.apply_orientation(header.orientation);
        }
        Ok(picture)
    })
}

/// A decoder that panics on a strange file is a file that can't be read, not a thread lost.
fn caught<T>(read: impl FnOnce() -> Result<T, Refused>) -> Result<T, Refused> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or(Err(Refused::Damaged))
}

/// What a decoder says can hold bytes of the file, which are neither shown nor logged: the reader
/// logs the file's size and kind (`applog::file_kind`).
fn unread<E>(_: E) -> Refused {
    Refused::Damaged
}

fn decoder_for<'a, R: BufRead + Seek + 'a>(
    source: R,
    format: ImageFormat,
    memory: u64,
) -> image::ImageResult<impl ImageDecoder + 'a> {
    let mut reader = image::ImageReader::with_format(source, format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(memory);
    reader.limits(limits);
    reader.into_decoder()
}

/// Reads what a file says of its picture. Nothing of the picture is unpacked.
fn header<R: BufRead + Seek>(source: &mut R) -> Result<Header, Refused> {
    let mut start = Vec::new();
    source.by_ref().take(32).read_to_end(&mut start).map_err(unread)?;
    source.seek(SeekFrom::Start(0)).map_err(unread)?;
    let format = image::guess_format(&start).map_err(|_| Refused::Unknown)?;
    if format == ImageFormat::Jpeg
        && let Some(header) = jpeg_header(source)
    {
        return Ok(header);
    }
    if format == ImageFormat::Jpeg && source.seek(SeekFrom::End(0)).map_err(unread)? > MOST_UNKNOWN_FILE {
        return Err(Refused::Damaged);
    }
    source.seek(SeekFrom::Start(0)).map_err(unread)?;
    let too_large = || {
        let side = |at: usize| start.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_be_bytes);
        if format == ImageFormat::Png {
            let (width, height) = (side(16), side(20));
            Refused::TooLarge { width, height, fits: smaller(width, height, |_, _| true) }
        } else {
            Refused::Damaged
        }
    };
    let mut decoder = decoder_for(&mut *source, format, HEADER_MEMORY).map_err(|e| match e {
        image::ImageError::Limits(_) => too_large(),
        image::ImageError::Unsupported(_) => Refused::Unknown,
        e => unread(e),
    })?;
    let (width, height) = decoder.dimensions();
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let unpacked = decoder.total_bytes();
    let pixels = u64::from(width) * u64::from(height);
    let beside = match format {
        // One without its size where it is looked for: as the costliest there is.
        ImageFormat::Jpeg => pixels.saturating_mul(16),
        // One that isn't see-through is unpacked as if it were, beside; a moving one's first
        // picture beside that.
        ImageFormat::WebP => {
            let moving = start.get(12..16) == Some(b"VP8X") && start.get(20).is_some_and(|flags| flags & 2 != 0);
            pixels.saturating_mul(if moving { 8 } else { 5 })
        }
        // Its first picture has a size of its own, a part of the whole or, in a file made so, more; it is
        // unpacked beside.
        ImageFormat::Gif => {
            drop(decoder);
            let (across, down) = gif_first(source).ok_or(Refused::Damaged)?;
            pixels.max(u64::from(across) * u64::from(down)).saturating_mul(4)
        }
        _ => u64::from(width) * 16,
    };
    Ok(Header {
        format,
        width,
        height,
        orientation,
        unpacked,
        beside,
        in_rows: format == ImageFormat::Png && start.get(28) == Some(&0),
    })
}

/// The size of a GIF's first picture.
fn gif_first<R: BufRead + Seek>(source: &mut R) -> Option<(u16, u16)> {
    let table = |flags: u8| if flags & 0x80 == 0 { 0 } else { 3_i64 << ((flags & 7) + 1) };
    source.seek(SeekFrom::Start(10)).ok()?;
    let mut rest = [0; 3];
    source.read_exact(&mut rest).ok()?;
    source.seek_relative(table(rest[0])).ok()?;
    loop {
        let mut kind = [0];
        source.read_exact(&mut kind).ok()?;
        match kind[0] {
            0x2C => {
                let mut place = [0; 8];
                source.read_exact(&mut place).ok()?;
                let [_, _, _, _, a, b, c, d] = place;
                return Some((u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])));
            }
            // Something said of it: what it is, then blocks, each after its length, up to an empty one.
            0x21 => {
                source.seek_relative(1).ok()?;
                loop {
                    let mut length = [0];
                    source.read_exact(&mut length).ok()?;
                    if length[0] == 0 {
                        break;
                    }
                    source.seek_relative(length[0].into()).ok()?;
                }
            }
            _ => return None,
        }
    }
}

/// A JPEG's header, read marker by marker, as its decoder would first read the whole file into
/// memory. `None` when the size isn't where it should be; the decoder is asked then.
fn jpeg_header<R: BufRead + Seek>(source: &mut R) -> Option<Header> {
    let length = source.seek(SeekFrom::End(0)).ok()?;
    source.seek(SeekFrom::Start(2)).ok()?;
    let mut orientation = Orientation::NoTransforms;
    let mut frame = None;
    loop {
        // The next marker: any number of 0xFF, then what it is.
        let mut byte = [0];
        source.read_exact(&mut byte).ok()?;
        if byte[0] != 0xFF {
            return None;
        }
        while byte[0] == 0xFF {
            source.read_exact(&mut byte).ok()?;
        }
        let marker = byte[0];
        if matches!(marker, 0x01 | 0xD0..=0xD8) {
            continue;
        }
        let mut size = [0; 2];
        source.read_exact(&mut size).ok()?;
        let size = u64::from(u16::from_be_bytes(size)).checked_sub(2)?;
        let next = source.stream_position().ok()?.checked_add(size)?;
        let mut body = Vec::new();
        if matches!(marker, 0xC0..=0xCF | 0xDA | 0xE1) {
            source.by_ref().take(size).read_to_end(&mut body).ok()?;
        }
        match marker {
            0xE1 => {
                if let Some(turned) = body.strip_prefix(b"Exif\0\0").and_then(Orientation::from_exif_chunk) {
                    orientation = turned;
                }
            }
            0xC4 | 0xC8 | 0xCC => {}
            0xC0..=0xCF => {
                let height = u32::from(u16::from_be_bytes([*body.get(1)?, *body.get(2)?]));
                let width = u32::from(u16::from_be_bytes([*body.get(3)?, *body.get(4)?]));
                let parts: Vec<u64> = body
                    .get(6..)?
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take(usize::from(*body.get(5)?))
                    .map(|part| u64::from(part[1] >> 4) * u64::from(part[1] & 15))
                    .collect();
                if width == 0 || height == 0 || parts.is_empty() {
                    return None;
                }
                frame = Some((marker, width, height, parts));
            }
            0xDA => {
                let (kind, width, height, parts) = frame?;
                let pixels = u64::from(width) * u64::from(height);
                let most = parts.iter().copied().max().filter(|most| *most > 0)?;
                let whole: u64 = parts.iter().sum();
                // One sent in several passes is kept whole until the last, two bytes a value; one
                // that sends its colours one after the other, four. Any other kind: as the
                // costliest there is.
                let bytes = match kind {
                    0xC2 => 2,
                    0xC0 | 0xC1 if usize::from(*body.first()?) >= parts.len() => 0,
                    0xC0 | 0xC1 => 4,
                    _ => 8,
                };
                let kept = pixels.saturating_mul(whole).div_ceil(most).saturating_mul(bytes);
                return Some(Header {
                    format: ImageFormat::Jpeg,
                    width,
                    height,
                    orientation,
                    unpacked: pixels * if parts.len() == 1 { 1 } else { 3 },
                    beside: length.saturating_add(kept),
                    in_rows: bytes == 0,
                });
            }
            0xD9 => return None,
            _ => {}
        }
        source.seek(SeekFrom::Start(next)).ok()?;
    }
}

/// Unpacks a picture whole.
fn unpacked<R: BufRead + Seek>(source: R, header: &Header) -> Result<DynamicImage, Refused> {
    let (width, height) = (header.width, header.height);
    let failed = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => Refused::TooLarge { width, height, fits: smaller(width, height, |_, _| true) },
        e => unread(e),
    };
    let decoder = decoder_for(source, header.format, header.beside.max(HEADER_MEMORY)).map_err(failed)?;
    // The decoder goes by its own reading of the file: it makes room for no more than was allowed.
    if decoder.dimensions() != (width, height) || decoder.total_bytes() > header.unpacked {
        return Err(Refused::Damaged);
    }
    DynamicImage::from_decoder(decoder).map_err(failed)
}

/// Whether a picture's file surely ends before the picture does: a PNG without the part that ends one,
/// however much of it can be drawn. Of every other kind the file alone doesn't say (many a good JPEG
/// has no end mark), so it is not said of them. Nor is anything said of a file that can't be read now.
/// Only the heads of the file's parts are read; not for the app's main thread all the same.
pub fn cut_short(path: &Path) -> std::io::Result<bool> {
    ends_early(&mut std::io::BufReader::new(Answering::open(path)?))
}

/// [`cut_short`] of a file open at its start. A file that stops being a PNG on the way isn't said to be
/// cut, but damaged in some other way.
fn ends_early<R: BufRead + Seek>(source: &mut R) -> std::io::Result<bool> {
    let length = source.seek(SeekFrom::End(0))?;
    source.seek(SeekFrom::Start(0))?;
    let mut start = Vec::new();
    source.by_ref().take(8).read_to_end(&mut start)?;
    if start != b"\x89PNG\r\n\x1a\n" {
        return Ok(false);
    }
    let mut at = 8;
    loop {
        // Each part: how long it is, its name, what is in it, and four bytes to check it by.
        if at + 12 > length {
            return Ok(true);
        }
        source.seek(SeekFrom::Start(at))?;
        let mut head = [0; 8];
        source.read_exact(&mut head)?;
        let [a, b, c, d, name @ ..] = head;
        if !name.iter().all(u8::is_ascii_alphabetic) {
            return Ok(false);
        }
        at += 12 + u64::from(u32::from_be_bytes([a, b, c, d]));
        if at > length {
            return Ok(true);
        }
        if &name == b"IEND" {
            return Ok(false);
        }
    }
}

/// How much of a file's end is looked through for the mark that ends its picture, which may have other
/// things after it.
const FILE_END: u64 = 16 * 1024;

/// How many zeros at a file's end say that it may not be filled yet: some copiers give a file its full
/// length first. A good picture can end so too (a BMP that is black at its top).
const EMPTY_END: u64 = 16;

/// Whether a picture's file surely goes as far as the picture does. One that doesn't may still be a good
/// one (a JPEG with no end mark), or of a kind that doesn't say (a TIFF); or its copying has stood still.
/// Only the file's heads and its last few kilobytes are read; not for the app's main thread all the same.
pub fn surely_whole(path: &Path) -> std::io::Result<bool> {
    match reaches_its_end(&mut std::io::BufReader::new(Answering::open(path)?)) {
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        said => said,
    }
}

/// [`surely_whole`] of a file open at its start. A file that ends too soon may be said by that error.
fn reaches_its_end<R: BufRead + Seek>(source: &mut R) -> std::io::Result<bool> {
    let length = source.seek(SeekFrom::End(0))?;
    source.seek(SeekFrom::Start(0))?;
    let mut start = [0; 12];
    source.read_exact(&mut start)?;
    let four = |at: usize| [start[at], start[at + 1], start[at + 2], start[at + 3]];
    let little = |at: usize| u64::from(u32::from_le_bytes(four(at)));
    // Asked of the kinds that say their length, which a file not filled yet has already.
    source.seek(SeekFrom::Start(length.saturating_sub(EMPTY_END)))?;
    let mut end = Vec::new();
    source.read_to_end(&mut end)?;
    let filled = end.iter().any(|byte| *byte != 0);
    match &start {
        [0x89, b'P', b'N', b'G', ..] => Ok(filled && !ends_early(source)?),
        [0xFF, 0xD8, 0xFF, ..] => jpeg_ends(source, length),
        [b'G', b'I', b'F', b'8', ..] => {
            source.seek(SeekFrom::Start(length.saturating_sub(FILE_END)))?;
            let mut end = Vec::new();
            source.read_to_end(&mut end)?;
            // (The last part of a picture ends with a zero, and the file with this. Zeros may follow.)
            let last = end.iter().rposition(|byte| *byte != 0);
            Ok(last.is_some_and(|last| end[..=last].ends_with(&[0, b';'])))
        }
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => Ok(filled && little(4) + 8 <= length),
        [b'B', b'M', ..] => Ok(filled && (1..=length).contains(&little(2))),
        // HEIC, AVIF and JPEG 2000: parts one after the other, each with its length.
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [_, _, _, _, b'j', b'P', b' ', b' ', ..] => {
            let mut at = 0u64;
            for _ in 0..1000 {
                if at >= length {
                    return Ok(filled && at == length);
                }
                source.seek(SeekFrom::Start(at))?;
                let (mut head, mut long) = ([0; 8], [0; 8]);
                source.read_exact(&mut head)?;
                let size = match u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]])) {
                    1 => {
                        source.read_exact(&mut long)?;
                        u64::from_be_bytes(long)
                    }
                    size => size,
                };
                // (None: it goes to the end of the file, wherever that is.)
                if size < 8 {
                    return Ok(false);
                }
                at = at.saturating_add(size);
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

/// Whether a JPEG's end mark is there, after its picture has begun: the small picture some have in their
/// head has an end mark of its own.
fn jpeg_ends<R: BufRead + Seek>(source: &mut R, length: u64) -> std::io::Result<bool> {
    let (mut at, mut parts) = (2, 0);
    loop {
        source.seek(SeekFrom::Start(at))?;
        let mut head = [0; 4];
        source.read_exact(&mut head)?;
        parts += 1;
        match head {
            [0xFF, 0xDA, ..] => break,
            _ if parts > 1000 => return Ok(false),
            // (Any number of these may come before a mark.)
            [0xFF, 0xFF, ..] => at += 1,
            [0xFF, _, high, low] => at += 2 + u64::from(u16::from_be_bytes([high, low])),
            _ => return Ok(false),
        }
    }
    source.seek(SeekFrom::Start(at.max(length.saturating_sub(FILE_END))))?;
    let mut end = Vec::new();
    source.read_to_end(&mut end)?;
    Ok(end.windows(2).any(|two| two == [0xFF, 0xD9]))
}

/// Whether a file is cut so short ([`cut_short`]) that not one row of its picture is there. A Mac's own
/// reader gives an empty picture for one, and says that nothing is wrong.
pub fn holds_nothing(path: &Path) -> bool {
    cut_short(path).unwrap_or(false)
        && caught(|| {
            let mut decoder = png::Decoder::new(open(path)?);
            decoder.set_transformations(png::Transformations::IDENTITY);
            let ended = |error: &png::DecodingError| {
                matches!(error, png::DecodingError::IoError(error) if error.kind() == std::io::ErrorKind::UnexpectedEof)
            };
            Ok(match decoder.read_info() {
                Ok(mut reader) => reader.next_row().as_ref().is_err_and(ended),
                Err(error) => ended(&error),
            })
        })
        .unwrap_or(false)
}

/// Unpacks a PNG row by row, making `step` pixels each way into one as they come.
fn reduced_png<R: BufRead + Seek>(
    source: R,
    header: &Header,
    step: u32,
    wanted: &Wanted,
) -> Result<DynamicImage, Refused> {
    let row = usize::try_from(u64::from(header.width) * 16).map_err(unread)?;
    let room = usize::try_from(HEADER_MEMORY).unwrap_or(usize::MAX).saturating_add(row);
    let mut decoder = png::Decoder::new_with_limits(source, png::Limits { bytes: room });
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(unread)?;
    if reader.info().size() != (header.width, header.height) || reader.info().interlaced {
        return Err(Refused::Damaged);
    }
    let channels = reader.output_color_type().0.samples();
    let mut reducer = Reducer::new(header.width, header.height, channels, step);
    while let Some(row) = reader.next_row().map_err(unread)? {
        reducer.row(row.data());
        wanted.check()?;
    }
    reducer.finish().ok_or(Refused::Damaged)
}

/// Makes `step` pixels each way of a picture into one.
fn reduced(picture: DynamicImage, step: u32) -> DynamicImage {
    let color = picture.color();
    let channels = usize::from(color.channel_count());
    let deep = match usize::from(color.bytes_per_pixel()) / channels {
        1 => false,
        2 => true,
        // Floats: none of the kinds read here has them.
        _ => return picture,
    };
    let mut reducer = Reducer::new(picture.width(), picture.height(), channels, step);
    let mut plain = Vec::new();
    for row in picture.as_bytes().chunks_exact(picture.width() as usize * usize::from(color.bytes_per_pixel())) {
        if deep {
            plain.clear();
            plain.extend(row.as_chunks::<2>().0.iter().map(|value| (u16::from_ne_bytes(*value) >> 8) as u8));
            reducer.row(&plain);
        } else {
            reducer.row(row);
        }
    }
    reducer.finish().unwrap_or(picture)
}

/// Makes each square of `step` × `step` pixels into one, their mean, taking a picture row by row
/// (what is left at the right and the bottom counts as a smaller square).
struct Reducer {
    width: u32,
    height: u32,
    channels: usize,
    step: usize,
    /// The sums of the row of squares being read, a value for each channel.
    sums: Vec<u64>,
    /// Rows read of it, and in all.
    rows: usize,
    read: u32,
    out: Vec<u8>,
}

impl Reducer {
    fn new(width: u32, height: u32, channels: usize, step: u32) -> Reducer {
        let across = width.div_ceil(step) as usize * channels;
        let out = Vec::with_capacity(across * height.div_ceil(step) as usize);
        Reducer { width, height, channels, step: step as usize, sums: vec![0; across], rows: 0, read: 0, out }
    }

    fn row(&mut self, row: &[u8]) {
        if self.read == self.height || row.len() != self.width as usize * self.channels {
            return;
        }
        for (sums, square) in self.sums.chunks_exact_mut(self.channels).zip(row.chunks(self.step * self.channels)) {
            for pixel in square.chunks_exact(self.channels) {
                for (sum, value) in sums.iter_mut().zip(pixel) {
                    *sum += u64::from(*value);
                }
            }
        }
        self.rows += 1;
        self.read += 1;
        if self.rows == self.step || self.read == self.height {
            let (width, step) = (self.width as usize, self.step);
            for (at, sums) in self.sums.chunks_exact_mut(self.channels).enumerate() {
                let pixels = (step.min(width - at * step) * self.rows) as u64;
                for sum in sums {
                    self.out.push(((*sum + pixels / 2) / pixels) as u8);
                    *sum = 0;
                }
            }
            self.rows = 0;
        }
    }

    /// The picture, if every row of it came.
    fn finish(self) -> Option<DynamicImage> {
        use image::ImageBuffer;
        if self.read != self.height {
            return None;
        }
        let step = self.step as u32;
        let (width, height) = (self.width.div_ceil(step), self.height.div_ceil(step));
        match self.channels {
            1 => ImageBuffer::from_raw(width, height, self.out).map(DynamicImage::ImageLuma8),
            2 => ImageBuffer::from_raw(width, height, self.out).map(DynamicImage::ImageLumaA8),
            3 => ImageBuffer::from_raw(width, height, self.out).map(DynamicImage::ImageRgb8),
            _ => ImageBuffer::from_raw(width, height, self.out).map(DynamicImage::ImageRgba8),
        }
    }
}

#[cfg(test)]
#[path = "picture_reading/tests.rs"]
mod tests;
