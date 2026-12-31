//! A Raspberry Pi 4's own H.264 decoder (`bcm2835-codec-decode`, through V4L2), decoding
//! straight into memory the display shows: each picture is a buffer of the decoder's, which
//! the card takes as a framebuffer once (`DRM PRIME`) and a screen then puts on its video
//! plane as it is. No picture is copied, converted or scaled by the processor.
//!
//! The access units come from whoever demuxes the file (FFmpeg, as a separate program, with
//! `-c:v copy`), each with its time; the pictures come back in the order they are shown, each
//! with the time of its own unit.
//!
//! A picture's buffer goes back to the decoder only once nobody holds it ([`ChipPicture`] let
//! go) and no display shows it (`plan::Shown`, counted from the commit that puts it on until
//! the flip that takes it off): a display never shows a picture being written. Its framebuffer
//! stays as long as a display shows it, after the decoder is gone too (a video that ends or is
//! replaced leaves its last picture on the glass until the next one is there).

use std::io;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use drm::buffer::{DrmFourcc, DrmModifier, PlanarBuffer};
use drm::control::{Device as _, FbCmd2Flags, framebuffer};

use crate::columns::Columns;
use crate::linux::{Card, VideoBuffer};
use crate::v4l2::{self, Buffer, Device, Format, Queue};

/// How many access units can be queued to the decoder at once, and the most bytes each holds
/// (a 1080p H.264 picture is a few tens of kilobytes; the largest of the 1080p60 test video's
/// 1200, a key picture, is 195 kB).
/// How long after a stream's end the decoder is waited for to say how its pictures are laid
/// out, when it had not by then: after this the stream is taken to hold no picture.
const NO_LAYOUT: Duration = Duration::from_secs(2);

const INPUTS: u32 = 6;
const INPUT_BYTES: u32 = 1 << 20;

/// Buffers for pictures beyond the decoder's own least number: one being shown, one on its
/// way off the display, one waiting to be shown, the one the player keeps to show again (a
/// paused video), and some the decoder fills ahead.
const SPARE_PICTURES: u32 = 7;

/// The size the decoder is told its stream is, before it has read the stream: the smallest it
/// takes, so that it always says the stream's own size and layout (`EVENT_SOURCE_CHANGE`),
/// which is when the pictures' buffers are made. Told the stream's own size, devpi4's decoder
/// (bcm2835-codec) never said it, and gave no picture: 1080p60 told 1920 x 1080 and 720p60
/// told 1280 x 720 gave none in 5 s, both told 32 x 32 gave their first in under 0.45 s.
const ASKED_SIZE: (u32, u32) = (32, 32);

/// How long the decoder is given to answer: to give something back (an access unit it has
/// read, a picture, word of the pictures' layout) while it has access units and room for
/// pictures, and to be opened, set up or closed. A Raspberry Pi 4's answers in a few
/// milliseconds; one that has not in this long is taken to have stopped ([`chip_decoder_answers`]),
/// and its video is decoded on the processor instead, so the screens never wait on it. (On
/// 17 Dec 2026 devpi4's stopped for good, until a restart of the computer: a decoder that had
/// given no picture in 4 s was closed, the closing waited 20 s in the kernel, and from then
/// on no decoder of the computer's gave a picture or could be opened.)
pub(crate) const ANSWERS_WITHIN: Duration = Duration::from_secs(1);

/// How many decoders the computer's firmware runs at once: two (a video behind the slide and
/// an announcement's). Counted with those that are closed while a picture of theirs is still
/// held or on a display (`Card::chip_lingering`): on devpi4 (17 Dec 2026, `chip_cycle kept`)
/// a decoder opened beside one that played, while a picture of a closed third was still held,
/// never gave a picture, twice out of two tries; nine opened beside one that played with
/// nothing held all did. A decoder asked for beyond these is refused ([`ChipDecoder::open`]),
/// and its video is decoded on the processor.
pub(crate) const MOST_AT_ONCE: usize = 2;

/// How long an opening waits for one of those places: a video that takes another's place is
/// opened a moment before the other's decoder has closed.
const PLACE_WITHIN: Duration = Duration::from_millis(300);

/// One decoder is opened, set up or closed at a time, in the whole program: the firmware
/// behind every decoder of the computer is one, and an opening is never begun while a closing
/// is under way.
static LIFE: Life = Life { busy: Mutex::new(None), freed: Condvar::new() };

/// Why the decoder is taken to have stopped answering, once it is: for the rest of the
/// program's life (only a restart of the computer brought devpi4's back).
static STOPPED: OnceLock<String> = OnceLock::new();

/// How many decoders are open now, the most there were at once, and the longest any was
/// waited on for an answer it owed (in microseconds).
static OPEN: AtomicUsize = AtomicUsize::new(0);
static MOST_OPEN: AtomicUsize = AtomicUsize::new(0);
static LONGEST_WAIT: AtomicU64 = AtomicU64::new(0);

/// One at a time ([`LIFE`]): a turn is waited for, for so long at most.
struct Life {
    /// Since when a turn is taken.
    busy: Mutex<Option<Instant>>,
    freed: Condvar,
}

/// A turn at opening, setting up or closing a decoder; given back when dropped.
struct Turn<'a>(&'a Life);

impl Life {
    fn turn(&self, within: Duration) -> Option<Turn<'_>> {
        let until = Instant::now() + within;
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        while busy.is_some() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            busy = self.freed.wait_timeout(busy, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        *busy = Some(Instant::now());
        Some(Turn(self))
    }

    /// How long the turn now taken has lasted.
    fn busy_for(&self) -> Option<Duration> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner).map(|since| since.elapsed())
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.0.freed.notify_one();
    }
}

fn stopped_answering(why: String) {
    let _ = STOPPED.set(why);
}

/// Whether the computer's decoder answers, as far as is known: false once a decoder owed an
/// answer for [`ANSWERS_WITHIN`], or one's opening, setting up or closing has lasted that
/// long (asked while it still does, this says so at once: whoever asks need not wait for the
/// kernel to give up, which takes many seconds). From then on no decoder is opened, and those
/// that are open are left as they are rather than closed.
pub fn chip_decoder_answers() -> bool {
    if let Some(busy) = LIFE.busy_for().filter(|busy| *busy >= ANSWERS_WITHIN) {
        stopped_answering(format!("opening or closing one has taken {:.1} s so far", busy.as_secs_f64()));
    }
    STOPPED.get().is_none()
}

/// For the log: how many decoders are open, the most that were at once, the longest wait for
/// an answer owed (milliseconds), and why the decoder is taken to have stopped answering, if
/// it is.
pub fn chip_decoder_state() -> (usize, usize, f64, Option<String>) {
    let longest = LONGEST_WAIT.load(Ordering::Relaxed) as f64 / 1000.0;
    (OPEN.load(Ordering::Relaxed), MOST_OPEN.load(Ordering::Relaxed), longest, STOPPED.get().cloned())
}

/// Whether another decoder may be opened: fewer than [`MOST_AT_ONCE`] are open or closed with
/// a picture still held or shown.
pub(crate) fn has_place(open: usize, lingering: usize) -> bool {
    open + lingering < MOST_AT_ONCE
}

/// How long a decoder made ready again ([`ChipDecoder::again`]) is first waited on for the
/// access units it still has, and how many access units' times are kept since.
const AGAIN_WAITS: Duration = Duration::from_millis(60);
const TIMES_KEPT: usize = 256;

/// Whether a picture's time is one of the access units' handed to the decoder since it was
/// made ready again (`times`): that one is then forgotten.
pub(crate) fn is_since_again(times: &mut std::collections::VecDeque<i64>, micros: i64) -> bool {
    let Some(at) = times.iter().position(|time| *time == micros) else { return false };
    times.remove(at);
    true
}

/// Numbers the program's decoders.
pub(crate) static DECODERS: AtomicU64 = AtomicU64::new(1);

/// Whether the decoder owes an answer: it holds access units to decode, has room for their
/// pictures (two buffers at least, once its pictures are set up; before that it owes word of
/// their layout), none of its pictures waits to be taken, and its stream has not ended. A
/// decoder whose pictures are not taken (a paused video's) fills its buffers and then rightly
/// stands still.
pub(crate) fn owes_an_answer(units: usize, room: Option<usize>, picture_waits: bool, ended: bool) -> bool {
    !ended && !picture_waits && units > 0 && room.is_none_or(|room| room >= 2)
}

/// The decoder's device file, found by its name: `/dev/video10` on a Raspberry Pi 4.
pub fn chip_decoder_path() -> Option<PathBuf> {
    let entries = std::fs::read_dir("/sys/class/video4linux").ok()?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            std::fs::read_to_string(entry.path().join("name")).is_ok_and(|name| name.trim() == "bcm2835-codec-decode")
        })
        .map(|entry| PathBuf::from("/dev").join(entry.file_name()))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// A decoder buffer's picture as a framebuffer: NV12 in one buffer, the colour pairs after
/// every line of brightness the decoder makes (`coded` lines, 1088 for a 1080-line video), of
/// which `size` are shown.
struct Decoded {
    handle: drm::buffer::Handle,
    size: (u32, u32),
    pitch: u32,
    chroma_at: u32,
}

impl PlanarBuffer for Decoded {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Nv12
    }
    fn modifier(&self) -> Option<DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.pitch, self.pitch, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.handle), Some(self.handle), None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [0, self.chroma_at, 0, 0]
    }
}

/// How the decoder's pictures are laid out, once it has said (after the first access units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The part shown.
    pub size: (u32, u32),
    /// Bytes from one line to the next, in both planes.
    pub pitch: u32,
    /// Where the colour pairs start.
    pub chroma_at: usize,
    /// The picture is laid out in columns (a Raspberry Pi's HEVC decoder's), so: `pitch` and
    /// `chroma_at` are then what the display is told of it, not where a reader finds its
    /// lines ([`ChipPicture::unpack`]).
    pub columns: Option<Columns>,
}

/// Whether the decoder's CAPTURE format is one a display plane and the app's readers take as
/// it is: NV12 in one buffer, lines as long as the picture is wide (the app's readers take the
/// planes' lines with no padding), the colour pairs after the coded lines. `visible` is the part
/// shown, where the decoder says.
pub(crate) fn layout_of(format: Format, visible: Option<(u32, u32)>) -> Result<Layout, String> {
    if format.fourcc != v4l2::NV12 || format.planes != 1 {
        return Err("the decoder would not give its pictures as NV12 in one buffer".to_owned());
    }
    let size = visible.unwrap_or((format.width, format.height));
    let size = (size.0.min(format.width), size.1.min(format.height));
    if size.0 == 0 || size.1 == 0 || !size.0.is_multiple_of(2) || !size.1.is_multiple_of(2) {
        return Err(format!("the decoder's pictures are {} x {}", size.0, size.1));
    }
    if format.bytesperline != size.0 {
        return Err(format!("the decoder's lines are {} bytes for pictures {} wide", format.bytesperline, size.0));
    }
    let chroma_at = format.bytesperline as usize * format.height as usize;
    let needed = chroma_at + format.bytesperline as usize * (format.height as usize).div_ceil(2);
    if (format.sizeimage as usize) < needed {
        return Err(format!("the decoder's buffers hold {} bytes, not {needed}", format.sizeimage));
    }
    Ok(Layout { size, pitch: format.bytesperline, chroma_at, columns: None })
}

/// The decoder once it has said how its pictures are laid out, and made its buffers.
struct Pictures {
    layout: Layout,
    /// The card's slot for each CAPTURE buffer, by its index.
    slots: Vec<usize>,
}

/// One stream's decoder (`ChipDecoder::open`): access units in, pictures out.
pub struct ChipDecoder {
    card: Card,
    /// Which decoder it is, among the program's (the card's slots say whose each is).
    id: u64,
    device: Device,
    /// OUTPUT buffers not queued.
    inputs: Vec<Buffer>,
    pictures: Option<Pictures>,
    /// CAPTURE buffers given back by pictures let go, not yet queued again.
    returned: Arc<Mutex<Vec<Buffer>>>,
    /// The decoder was told the stream has ended, and its last picture has come.
    finishing: bool,
    ended: bool,
    /// The stream ended before the decoder said how its pictures are laid out, at this time:
    /// it is still to be told (`finish`).
    drain_owed: Option<Instant>,
    /// When it last gave something back, or owed nothing (`owes_an_answer`).
    answered: Instant,
    /// It stopped answering: it is left open, not closed (`Drop`).
    silent: bool,
    /// Since it was last made ready for another place in its stream ([`ChipDecoder::again`]):
    /// the times of the access units handed to it. A picture with another time is one from
    /// before, and is not given.
    since_again: Option<std::collections::VecDeque<i64>>,
    /// The turn its closing takes. (After `device`, so that it is given back once the device
    /// has been stopped and closed.)
    closing: Option<Turn<'static>>,
}

/// A decoded picture, in a buffer of the decoder's that a display can show
/// ([`ChipPicture::video_buffer`]). Let go, it goes back to the decoder once no display shows
/// it.
pub struct ChipPicture {
    pub(crate) buffer: Option<Buffer>,
    pub(crate) returned: Arc<Mutex<Vec<Buffer>>>,
    pub(crate) card: Card,
    pub(crate) slot: usize,
    /// The time of the access unit it was decoded from.
    pub micros: i64,
    pub layout: Layout,
}

impl ChipPicture {
    /// The picture's bytes: its lines of brightness, then from `layout.chroma_at` its lines of
    /// colour pairs. (Memory the processor reads slowly a byte at a time: copy whole lines.)
    pub fn bytes(&self) -> &[u8] {
        self.buffer.as_ref().map_or(&[], Buffer::bytes)
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        self.buffer.as_mut().map_or(&mut [], Buffer::bytes_mut)
    }

    /// Its number among the card's decoder buffers.
    pub fn slot(&self) -> usize {
        self.slot
    }

    /// For a picture laid out in columns (`layout.columns`): the picture as plain NV12 in
    /// `into`, eight bits a value, its lines of brightness and then its lines of colour pairs,
    /// each as long as the picture is wide. False, with `into` as it was, for a picture that
    /// is plain already ([`ChipPicture::bytes`]), or one cut short.
    pub fn unpack(&self, into: &mut Vec<u8>) -> bool {
        self.layout.columns.is_some_and(|columns| columns.unpack(self.bytes(), self.layout.size, into))
    }

    /// For a picture laid out in columns: one of its lines, as brightness and colour pairs
    /// ([`Columns::line`]). False for a picture that is plain, or outside the picture.
    pub fn line(&self, y: u32, luma: &mut [u8], pairs: &mut [u8]) -> bool {
        self.layout.columns.is_some_and(|columns| columns.line(self.bytes(), self.layout.size, y, luma, pairs))
    }
}

impl Drop for ChipPicture {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            self.returned.lock().unwrap_or_else(PoisonError::into_inner).push(buffer);
        }
        self.card.chip_let_go(self.slot);
    }
}

fn other(said: String) -> io::Error {
    io::Error::other(said)
}

impl ChipDecoder {
    /// Opens the decoder for a stream of H.264. An error where the computer has none, or it is
    /// in use.
    pub fn open(card: &Card) -> io::Result<ChipDecoder> {
        let path =
            chip_decoder_path().ok_or_else(|| other("this computer has no H.264 decoder of its own".to_owned()))?;
        if let Some(why) = STOPPED.get() {
            return Err(other(format!("the decoder stopped answering earlier ({why})")));
        }
        let asked = Instant::now();
        while !has_place(OPEN.load(Ordering::Relaxed), card.chip_lingering()) && asked.elapsed() < PLACE_WITHIN {
            std::thread::sleep(Duration::from_millis(5));
        }
        let Some(_turn) = LIFE.turn(ANSWERS_WITHIN) else {
            let why = "another was still being opened or closed a second on".to_owned();
            stopped_answering(why.clone());
            return Err(other(format!("the decoder stopped answering ({why})")));
        };
        // (Looked at again in the turn: no other is opened meanwhile.)
        let (open, lingering) = (OPEN.load(Ordering::Relaxed), card.chip_lingering());
        if !has_place(open, lingering) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                format!(
                    "it decodes {MOST_AT_ONCE} videos at once, and {open} are open with {lingering} more closed \
                     whose last picture is still shown"
                ),
            ));
        }
        let id = DECODERS.fetch_add(1, Ordering::Relaxed);
        let mut device = Device::open(&path)?;
        let format = device.set_format(Queue::Output, v4l2::H264, ASKED_SIZE, INPUT_BYTES)?;
        if format.fourcc != v4l2::H264 {
            return Err(other(format!("{} does not decode H.264", path.display())));
        }
        device.subscribe(v4l2::EVENT_SOURCE_CHANGE)?;
        // (Said with the last picture's buffer as well; asked for so that a decoder that says
        // only this is heard.)
        let _ = device.subscribe(v4l2::EVENT_END);
        let inputs = device.request(Queue::Output, INPUTS)?;
        device.stream(Queue::Output, true)?;
        let open = OPEN.fetch_add(1, Ordering::Relaxed) + 1;
        MOST_OPEN.fetch_max(open, Ordering::Relaxed);
        Ok(ChipDecoder {
            card: card.clone(),
            id,
            device,
            inputs,
            pictures: None,
            returned: Arc::default(),
            finishing: false,
            ended: false,
            drain_owed: None,
            answered: Instant::now(),
            silent: false,
            since_again: None,
            closing: None,
        })
    }

    /// Makes the decoder ready for its stream from another place (a seek, or a video going
    /// round its end), in place of closing it and opening another: the access units it has
    /// not decoded are dropped, and the pictures still to come from them are not given. The
    /// next unit handed to it must start with the stream's parameter sets and a key picture.
    /// Its pictures' buffers stay as they are, the one a display shows too.
    ///
    /// (Closed and opened instead, a Raspberry Pi 4's decoder counted as a third while the
    /// closed one's last picture was still shown beside another video, which the firmware does
    /// not run: the video sought was decoded on the processor from then on.)
    ///
    /// How long it took; an error leaves the decoder to be closed.
    pub fn again(&mut self) -> io::Result<Duration> {
        if self.silent || STOPPED.get().is_some() {
            return Err(other("the decoder stopped answering".to_owned()));
        }
        // (The kernel waits two seconds for the last access unit the decoder still has, when
        // it is the only one: they are waited for here first, a moment.)
        let asked = Instant::now();
        while self.device.queued(Queue::Output) > 0 && asked.elapsed() < AGAIN_WAITS {
            self.take_back_inputs()?;
            if self.device.queued(Queue::Output) > 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let began = Instant::now();
        let back = self.device.stream(Queue::Output, false)?;
        self.inputs.extend(back);
        // (After a stream's last picture the kernel gives no more until told another begins.)
        if self.finishing && self.drain_owed.is_none() {
            self.device.start()?;
        }
        self.device.stream(Queue::Output, true)?;
        (self.finishing, self.ended, self.drain_owed) = (false, false, None);
        self.answered = Instant::now();
        self.since_again = Some(std::collections::VecDeque::new());
        Ok(began.elapsed())
    }

    /// Hands the decoder one access unit (Annex B), with the time its picture is to come back
    /// with. False when it has no room for one now: [`ChipDecoder::wait`], then again.
    pub fn feed(&mut self, unit: &[u8], micros: i64) -> io::Result<bool> {
        self.take_back_inputs()?;
        self.answers()?;
        let Some(mut input) = self.inputs.pop() else { return Ok(false) };
        let room = input.bytes_mut();
        if unit.len() > room.len() {
            self.inputs.push(input);
            return Err(other(format!("an access unit of {} bytes is larger than the decoder takes", unit.len())));
        }
        room[..unit.len()].copy_from_slice(unit);
        self.device.queue(input, unit.len() as u32, micros).map_err(|(e, input)| {
            self.inputs.push(input);
            e
        })?;
        if let Some(times) = &mut self.since_again {
            if times.len() >= TIMES_KEPT {
                times.pop_front();
            }
            times.push_back(micros);
        }
        Ok(true)
    }

    /// The stream has ended: the pictures the decoder still holds come out, then
    /// [`ChipDecoder::ended`].
    pub fn finish(&mut self) -> io::Result<()> {
        if !self.finishing {
            self.finishing = true;
            if self.pictures.is_none() {
                // The decoder has not yet said how its pictures are laid out (a video of a few
                // pictures is all fed before it does): it is told that the stream has ended
                // once it has, in `picture`. Said now, it gave no picture at all.
                self.drain_owed = Some(Instant::now());
                return Ok(());
            }
            self.device.stop()?;
        }
        Ok(())
    }

    /// Whether the last picture of a finished stream has come.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// For a trace: how many access units the decoder holds, and how many of its pictures'
    /// buffers are with it to fill.
    pub fn queued(&self) -> (usize, usize) {
        (self.device.queued(Queue::Output), self.pictures.as_ref().map_or(0, |_| self.device.queued(Queue::Capture)))
    }

    /// Waits up to `most` for the decoder to have a picture or room for input.
    pub fn wait(&mut self, most: Duration) -> io::Result<()> {
        // An access unit the decoder is done with counts as room for input until its buffer is
        // taken back: left with the device (nothing more to feed, as a stream ends), the wait
        // would return at once every time, and whoever waits would spin.
        self.take_back_inputs()?;
        self.answers()?;
        let ready = self.device.wait(most)?;
        // Before the first pictures (or with nothing queued) the device says it can't be
        // waited on, at once: not a reason to spin.
        if ready.error && !ready.picture && !ready.input && !ready.event {
            std::thread::sleep(most.min(Duration::from_millis(2)));
        }
        Ok(())
    }

    /// A picture, if one is ready. Also queues again the pictures let go that no display
    /// shows, and sets the decoder's pictures up when it first says how they are laid out.
    pub fn picture(&mut self) -> io::Result<Option<ChipPicture>> {
        while let Some(event) = self.device.event()? {
            self.answered = Instant::now();
            if event == v4l2::EVENT_SOURCE_CHANGE {
                if self.pictures.is_some() {
                    return Err(other("the video changes its size part way".to_owned()));
                }
                self.set_up_pictures()?;
            }
        }
        if let Some(since) = self.drain_owed {
            if self.pictures.is_some() {
                self.drain_owed = None;
                self.device.stop()?;
            } else if since.elapsed() >= NO_LAYOUT {
                // Nothing in the stream made a picture: there is nothing to drain.
                self.drain_owed = None;
                self.ended = true;
            }
        }
        self.queue_returned()?;
        // After the stream's last buffer the kernel answers every further ask with an error
        // (EPIPE), which is not a failure of the decoder's: nothing more is asked of it.
        if self.ended {
            return Ok(None);
        }
        let Some(pictures) = &self.pictures else { return Ok(None) };
        loop {
            let Some((buffer, done)) = self.device.dequeue(Queue::Capture)? else { return Ok(None) };
            self.answered = Instant::now();
            if done.flags & v4l2::FLAG_LAST != 0 {
                if self.finishing || self.since_again.is_none() {
                    self.ended = true;
                } else {
                    // The end of the stream before the decoder was made ready again, come
                    // only now: the pictures after it are asked for.
                    self.device.start()?;
                }
            }
            let slot = pictures.slots.get(buffer.index() as usize).copied();
            // (Not a picture of the access units from before the decoder was made ready again.)
            let from_now = self.since_again.as_mut().is_none_or(|times| is_since_again(times, done.micros));
            let usable = done.bytes > 0 && done.flags & v4l2::FLAG_ERROR == 0 && from_now;
            match slot.filter(|_| usable) {
                Some(slot) => {
                    self.card.chip_hold(slot);
                    return Ok(Some(ChipPicture {
                        buffer: Some(buffer),
                        returned: self.returned.clone(),
                        card: self.card.clone(),
                        slot,
                        micros: done.micros,
                        layout: pictures.layout,
                    }));
                }
                // An empty last buffer, or a picture the decoder marked broken: straight back.
                None if !self.ended => {
                    self.device.queue(buffer, 0, 0).map_err(|(e, _)| e)?;
                }
                None => return Ok(None),
            }
        }
    }

    /// The pictures' layout, once the decoder has said.
    pub fn layout(&self) -> Option<Layout> {
        self.pictures.as_ref().map(|pictures| pictures.layout)
    }

    /// The card's decoder buffers' framebuffer for a picture of this decoder's.
    pub fn video_buffer(&self, picture: &ChipPicture) -> Option<VideoBuffer> {
        self.card.chip_buffer(picture.slot)
    }

    fn take_back_inputs(&mut self) -> io::Result<()> {
        while let Some((input, _)) = self.device.dequeue(Queue::Output)? {
            self.inputs.push(input);
            self.answered = Instant::now();
        }
        Ok(())
    }

    /// An error once the decoder has owed an answer for [`ANSWERS_WITHIN`] (`owes_an_answer`):
    /// it has stopped, and from then on is left as it is.
    fn answers(&mut self) -> io::Result<()> {
        if self.silent {
            return Err(other("the decoder stopped answering".to_owned()));
        }
        let units = self.device.queued(Queue::Output);
        let room = self.pictures.as_ref().map(|_| self.device.queued(Queue::Capture));
        // (Asked only when the rest says it owes one: a look at the device, which never waits.)
        let owes = owes_an_answer(units, room, false, self.ended)
            && !self.device.wait(Duration::ZERO).is_ok_and(|ready| ready.picture || ready.event);
        if !owes {
            self.answered = Instant::now();
            return Ok(());
        }
        let waited = self.answered.elapsed();
        LONGEST_WAIT.fetch_max(waited.as_micros() as u64, Ordering::Relaxed);
        if waited < ANSWERS_WITHIN {
            return Ok(());
        }
        self.silent = true;
        let why = format!(
            "one gave nothing back for {:.1} s with {units} access units and room for {} pictures",
            waited.as_secs_f64(),
            room.map_or_else(|| "no".to_owned(), |room| room.to_string()),
        );
        stopped_answering(why.clone());
        Err(other(format!("the decoder stopped answering: {why}")))
    }

    /// Queues again the pictures' buffers let go, but not one a display still shows: that one
    /// waits for the flip that takes it off.
    fn queue_returned(&mut self) -> io::Result<()> {
        let Some(pictures) = &self.pictures else { return Ok(()) };
        let shown = self.card.chip_shown();
        let mut returned = self.returned.lock().unwrap_or_else(PoisonError::into_inner);
        let mut at = 0;
        while at < returned.len() {
            let slot = pictures.slots.get(returned[at].index() as usize).copied();
            if slot.is_some_and(|slot| shown.is(slot)) {
                at += 1;
                continue;
            }
            let buffer = returned.swap_remove(at);
            if let Err((e, buffer)) = self.device.queue(buffer, 0, 0) {
                returned.push(buffer);
                return Err(e);
            }
        }
        Ok(())
    }

    /// The decoder has said how its pictures are laid out: asks it for NV12, makes its
    /// buffers, gives each to the card as a framebuffer, and starts it filling them.
    fn set_up_pictures(&mut self) -> io::Result<()> {
        let Some(_turn) = LIFE.turn(ANSWERS_WITHIN) else {
            self.silent = true;
            let why = "another was still being opened or closed a second on".to_owned();
            stopped_answering(why.clone());
            return Err(other(format!("the decoder stopped answering ({why})")));
        };
        // (Each step's error says which step it was: the kernel's own word is one number.)
        let at = |step: &'static str| move |e: io::Error| io::Error::new(e.kind(), format!("{step}: {e}"));
        let now = self.device.format(Queue::Capture).map_err(at("asking the pictures' format"))?;
        let format = if now.fourcc == v4l2::NV12 {
            now
        } else {
            self.device
                .set_format(Queue::Capture, v4l2::NV12, (now.width, now.height), 0)
                .map_err(at("setting the pictures' format"))?
        };
        let layout = layout_of(format, self.device.visible()).map_err(other)?;
        let least = self.device.control(v4l2::MIN_BUFFERS_FOR_CAPTURE).unwrap_or(1).clamp(1, 32) as u32;
        let buffers = self
            .device
            .request(Queue::Capture, least + SPARE_PICTURES)
            .map_err(at("asking for the pictures' buffers"))?;
        let mut slots = Vec::with_capacity(buffers.len());
        let made = (|| {
            for buffer in &buffers {
                let fd = self.device.export(buffer).map_err(at("taking a picture's buffer out"))?;
                slots.push(self.card.chip_import(fd.as_fd(), layout, self.id).map_err(at("giving it to the display"))?);
            }
            Ok::<(), io::Error>(())
        })();
        if let Err(e) = made {
            for slot in slots {
                self.card.chip_let_go_of(slot);
            }
            return Err(e);
        }
        self.pictures = Some(Pictures { layout, slots });
        for buffer in buffers {
            self.device.queue(buffer, 0, 0).map_err(|(e, _)| at("queuing a picture's buffer")(e))?;
        }
        self.device.stream(Queue::Capture, true).map_err(at("starting the pictures"))?;
        Ok(())
    }
}

impl Drop for ChipDecoder {
    /// The card's framebuffers of the decoder's pictures go when no display shows them and no
    /// picture is held; the decoder itself stops at once, in a turn of its own ([`LIFE`]), so
    /// that none is opened while it does. One that has stopped answering is not stopped or
    /// closed at all, nor is any once one has: it is left open (`Device::park`).
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::Relaxed);
        if let Some(pictures) = self.pictures.take() {
            for slot in pictures.slots {
                self.card.chip_let_go_of(slot);
            }
        }
        if !self.silent && chip_decoder_answers() {
            self.closing = LIFE.turn(ANSWERS_WITHIN);
            if self.closing.is_some() {
                // (`device` is stopped and closed next, as this value's fields go; a closing
                // that lasts is seen by whoever asks `chip_decoder_answers` meanwhile.)
                return;
            }
            stopped_answering("another was still being opened or closed a second on".to_owned());
        }
        self.device.park();
    }
}

/// The card's framebuffers of decoders' pictures, numbered as slots (see [`Card::chip_import`]).
pub(crate) struct ChipSlots {
    slots: Vec<ChipSlot>,
}

/// How many of a decoder's pictures the card keeps framebuffers for at once: two decoders'
/// worth (a video lined up to follow another, or the one before still on the glass).
pub(crate) const CHIP_SLOTS: usize = 32;

#[derive(Default)]
struct ChipSlot {
    made: Option<(framebuffer::Handle, drm::buffer::Handle)>,
    /// Which decoder's it is (`ChipDecoder::id`).
    decoder: u64,
    /// A decoder that is open has it.
    owned: bool,
    /// A picture in it is held ([`ChipPicture`]).
    held: bool,
}

/// How many decoders the slots left behind are of: each slot's decoder, and whether the slot
/// is still made with its decoder gone.
fn lingering(slots: &[(u64, bool)]) -> usize {
    let mut whose: Vec<u64> = slots.iter().filter(|(_, left)| *left).map(|(decoder, _)| *decoder).collect();
    whose.sort_unstable();
    whose.dedup();
    whose.len()
}

impl ChipSlots {
    pub(crate) fn new() -> ChipSlots {
        ChipSlots { slots: (0..CHIP_SLOTS).map(|_| ChipSlot::default()).collect() }
    }
}

impl Card {
    /// Takes a decoder's buffer (`fd`) as a framebuffer laid out as `layout` says, in a free
    /// slot: its number.
    pub(crate) fn chip_import(
        &self,
        fd: std::os::fd::BorrowedFd<'_>,
        layout: Layout,
        decoder: u64,
    ) -> io::Result<usize> {
        let node = &self.0.node;
        let mut slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = &self.0.chip_shown;
        let free = (0..slots.slots.len())
            .find(|&at| slots.slots[at].made.is_none() && !slots.slots[at].owned && !shown.is(at))
            .ok_or_else(|| other("the display has no room for more decoded pictures".to_owned()))?;
        if self.0.beside {
            slots.slots[free] = ChipSlot { made: None, decoder, owned: true, held: false };
            return Ok(free);
        }
        let handle = node.prime_fd_to_buffer(fd)?;
        let chroma_at = u32::try_from(layout.chroma_at).map_err(|e| other(e.to_string()))?;
        let fb = match layout.columns {
            None => node.add_planar_framebuffer(
                &Decoded { handle, size: layout.size, pitch: layout.pitch, chroma_at },
                FbCmd2Flags::empty(),
            ),
            // (By the kernel's own call: the format of ten bits in columns is not among those
            // the binding names.)
            Some(columns) => {
                let (raw, modifier) = (u32::from(handle), columns.modifier());
                drm_ffi::mode::add_fb2(
                    node.as_fd(),
                    layout.size.0,
                    layout.size.1,
                    columns.format(),
                    &[raw, raw, 0, 0],
                    &[layout.pitch, layout.pitch, 0, 0],
                    &[0, chroma_at, 0, 0],
                    &[modifier, modifier, 0, 0],
                    FbCmd2Flags::MODIFIERS.bits(),
                )
                .and_then(|made| {
                    drm::control::from_u32(made.fb_id)
                        .ok_or_else(|| other("the display gave no framebuffer".to_owned()))
                })
            }
        };
        let fb = match fb {
            Ok(fb) => fb,
            Err(e) => {
                let _ = node.close_buffer(handle);
                return Err(e);
            }
        };
        slots.slots[free] = ChipSlot { made: Some((fb, handle)), decoder, owned: true, held: false };
        Ok(free)
    }

    /// How many closed decoders still have a picture held or on a display: their buffers are
    /// still the display's (and mapped here), so the firmware has not let them go.
    pub(crate) fn chip_lingering(&self) -> usize {
        let slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        let left: Vec<(u64, bool)> =
            slots.slots.iter().map(|slot| (slot.decoder, slot.made.is_some() && !slot.owned)).collect();
        lingering(&left)
    }

    /// A picture in a slot is held.
    pub(crate) fn chip_hold(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.held = true;
        }
    }

    /// The picture in a slot was let go.
    fn chip_let_go(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.held = false;
        }
        self.chip_sweep();
    }

    /// The decoder that had a slot is gone.
    pub(crate) fn chip_let_go_of(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.owned = false;
        }
        self.chip_sweep();
    }

    /// Lets go of the framebuffers of slots no decoder has, no picture holds and no display
    /// shows. For whoever stops saying a slot is shown (`chip_shown`) other than a screen.
    pub fn chip_sweep(&self) {
        let node = &self.0.node;
        let shown = &self.0.chip_shown;
        let mut slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        for (at, slot) in slots.slots.iter_mut().enumerate() {
            if !slot.owned
                && !slot.held
                && !shown.is(at)
                && let Some((fb, handle)) = slot.made.take()
            {
                let _ = node.destroy_framebuffer(fb);
                let _ = node.close_buffer(handle);
            }
        }
    }

    /// The framebuffer of a slot's picture, for a screen to show ([`crate::Video`]).
    pub fn chip_buffer(&self, slot: usize) -> Option<VideoBuffer> {
        let slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        let (fb, _) = slots.slots.get(slot)?.made?;
        Some(VideoBuffer::made(fb, slot))
    }

    /// Where screens say which of the card's decoder buffers they show.
    pub fn chip_shown(&self) -> &Arc<crate::plan::Shown> {
        &self.0.chip_shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(width: u32, height: u32, bytesperline: u32) -> Format {
        Format { fourcc: v4l2::NV12, width, height, bytesperline, sizeimage: bytesperline * height * 3 / 2, planes: 1 }
    }

    #[test]
    fn a_1080_line_picture_decoded_1088_tall_is_shown_1080_with_its_colours_after_1088() {
        let layout = layout_of(format(1920, 1088, 1920), Some((1920, 1080))).expect("taken");
        assert_eq!(layout, Layout { size: (1920, 1080), pitch: 1920, chroma_at: 1920 * 1088, columns: None });
        // With no word of the part shown, the whole is.
        assert_eq!(layout_of(format(1280, 720, 1280), None).map(|layout| layout.size), Ok((1280, 720)));
    }

    /// The rule that says a decoder has stopped: it owes an answer only with access units in
    /// hand, room for pictures, none waiting to be taken, and its stream not ended. (devpi4,
    /// 17 Dec 2026: a decoder with its six access units and no word of its pictures' layout
    /// for 4 s was not seen as stopped; closing it then took every decoder down.)
    #[test]
    fn a_decoder_owes_an_answer_only_with_units_in_hand_and_room_for_pictures() {
        // Before its pictures are set up: it owes word of their layout.
        assert!(owes_an_answer(6, None, false, false));
        assert!(!owes_an_answer(0, None, false, false), "nothing to decode");
        // Set up: with room for two pictures at least.
        assert!(owes_an_answer(1, Some(2), false, false));
        assert!(owes_an_answer(6, Some(12), false, false));
        // A paused video's decoder has filled its buffers, or a picture waits to be taken.
        assert!(!owes_an_answer(6, Some(0), false, false));
        assert!(!owes_an_answer(6, Some(1), false, false));
        assert!(!owes_an_answer(6, Some(12), true, false));
        // After the stream's last picture nothing more is asked of it.
        assert!(!owes_an_answer(6, Some(12), false, true));
    }

    /// devpi4, 17 Dec 2026: a third decoder, opened while a closed one's picture was still
    /// held, never started, and closing it took every decoder down. A place is counted for
    /// each open decoder and for each closed one with a picture left.
    #[test]
    fn after_a_decoder_is_made_ready_again_only_pictures_of_units_handed_since_are_given() {
        let mut times: std::collections::VecDeque<i64> = [10_000_000, 10_033_333, 10_016_666].into();
        // A picture from before (its unit was dropped or decoded before the seek): not given.
        assert!(!is_since_again(&mut times, 29_983_333));
        // Those of the units handed since, in whatever order they come; each once.
        assert!(is_since_again(&mut times, 10_000_000));
        assert!(is_since_again(&mut times, 10_016_666));
        assert!(!is_since_again(&mut times, 10_016_666));
        assert_eq!(times, [10_033_333]);
    }

    #[test]
    fn a_decoder_has_a_place_only_while_fewer_than_two_are_open_or_left_with_a_picture() {
        assert!(has_place(0, 0) && has_place(1, 0) && has_place(0, 1));
        assert!(!has_place(2, 0), "two open");
        assert!(!has_place(1, 1), "one open, and one closed whose last picture is still shown");
        assert!(!has_place(0, 2));
        // Slots left by two decoders, several of one: each decoder counts once.
        assert_eq!(lingering(&[(1, false), (2, true), (2, true), (3, true), (4, false)]), 2);
        assert_eq!(lingering(&[(1, false), (0, false)]), 0);
    }

    #[test]
    fn one_decoder_is_opened_or_closed_at_a_time_and_a_turn_is_not_waited_for_longer_than_said() {
        let life = Life { busy: Mutex::new(None), freed: Condvar::new() };
        let first = life.turn(Duration::from_millis(10)).expect("free");
        assert!(life.busy_for().is_some());
        let began = Instant::now();
        assert!(life.turn(Duration::from_millis(40)).is_none(), "taken");
        assert!(began.elapsed() >= Duration::from_millis(40));
        // Given back while another waits: the other gets it.
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| life.turn(Duration::from_secs(5)).is_some());
            std::thread::sleep(Duration::from_millis(20));
            drop(first);
            assert!(waiting.join().expect("the waiting thread"), "the turn passed on");
        });
        assert!(life.busy_for().is_none(), "given back when dropped");
    }

    #[test]
    fn layouts_the_display_or_the_readers_cant_take_are_refused() {
        // Lines longer than the picture is wide (an 854-wide video in lines of 864).
        assert!(layout_of(format(864, 480, 864), Some((854, 480))).is_err());
        // Another pixel format, or planes in buffers of their own.
        assert!(layout_of(Format { fourcc: v4l2::fourcc(b"YU12"), ..format(1920, 1088, 1920) }, None).is_err());
        assert!(layout_of(Format { planes: 2, ..format(1920, 1088, 1920) }, None).is_err());
        // A buffer too small for the colours after the coded lines.
        assert!(layout_of(Format { sizeimage: 1920 * 1088, ..format(1920, 1088, 1920) }, None).is_err());
        // Odd sides.
        assert!(layout_of(format(1920, 1088, 1920), Some((1920, 1079))).is_err());
    }
}
