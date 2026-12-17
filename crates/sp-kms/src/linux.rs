//! The card, its displays, and a screen on planes (see the crate's notes).

use std::any::Any;
use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use drm::Device as _;
use drm::buffer::{Buffer as _, DrmFourcc, DrmModifier, PlanarBuffer};
use drm::control::dumbbuffer::{DumbBuffer, DumbMapping};
use drm::control::{
    AtomicCommitFlags, Device as _, FbCmd2Flags, Mode, ModeFlags, ModeTypeFlags, PlaneType, ResourceHandle, connector,
    crtc, framebuffer, property,
};

use crate::chip::{CHIP_SLOTS, ChipSlots};
use crate::plan::{self, Alphas, Hold, Mix, ModeFacts, Placed, SOLID, Shown, WholeFormat};

/// How many buffers a screen has. Two may be on the display (the two pictures of a fade) while
/// two more are filled (a new slide that comes part way through that fade, and the mix it
/// starts from).
const BUFFERS: usize = 4;

/// How long a commit is waited for to reach the display before it is given up (a display that
/// was unplugged never says): six refreshes at 60 a second.
const FLIP_WAIT: Duration = Duration::from_millis(100);

/// How many of a video's pictures wait for the display at most. At 60 pictures a second on a
/// display of 60 refreshes two often come between two flips (the player's clock and the
/// display's are not one), and with room for one only, one of them was lost each time.
const WAITING: usize = 2;

/// How often the thread that hears the card's flips looks at the screens with nothing heard, in
/// milliseconds: to give up a commit a display never answered.
const HEAR_EVERY: u8 = 50;

/// How long past due the newest picture of a video is kept for a display that does not show
/// the video on its plane (it is the first one shown if the display turns to the video).
const KEPT_UNSHOWN: Duration = Duration::from_millis(500);

/// How many figures of when a video's pictures reached the display are kept until asked for.
const REACHED_KEPT: usize = 256;

/// The card's device file.
pub(crate) struct Node(File);

impl AsFd for Node {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Node {}
impl drm::control::Device for Node {}

pub(crate) struct Shared {
    pub(crate) node: Node,
    /// The CRTCs and planes the screens open now use, by id.
    taken: Mutex<Vec<u32>>,
    /// The screens open now, by their CRTC. The card says through its one device when a
    /// commit of any of them has reached its display; one thread hears it (`hear_flips`) and
    /// tells each screen its own.
    stages: Mutex<Vec<(u32, Weak<Stage>)>>,
    /// The card's stamps on this program's clock.
    clock: Mutex<plan::FlipClock>,
    /// The framebuffers made of video decoders' pictures (`chip.rs`), and which of them the
    /// screens show.
    pub(crate) chip: Mutex<ChipSlots>,
    pub(crate) chip_shown: Arc<plan::Shown>,
    /// Its closing, when the last copy of the card is let go, ends the thread that hears the
    /// card's flips.
    _ends_hearing: io::PipeWriter,
}

/// The graphics card that drives the displays. Copies share the one open device.
#[derive(Clone)]
pub struct Card(pub(crate) Arc<Shared>);

/// A connected display, and the mode it is driven at (`plan::choose_mode`).
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// The kernel's name for where it is plugged in: "HDMI-A-1".
    pub name: String,
    pub w: u32,
    pub h: u32,
    /// Refreshes a second.
    pub refresh: u32,
    connector: connector::Handle,
    mode: Mode,
}

fn other(said: String) -> io::Error {
    io::Error::other(said)
}

/// The card's open device, for a check that asks it what the crate has no need of itself
/// (`examples/writeback_check`).
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.node.as_fd()
    }
}

impl Card {
    /// Opens the first card that has somewhere to plug a display in and takes the say over its
    /// displays (on a Pi the GPU is one card and the display controller another). An error
    /// when there is none, or another program (a window system) has the say.
    pub fn open() -> io::Result<Card> {
        let mut why = other("no graphics card with a display connector was found in /dev/dri".to_owned());
        for n in 0..8 {
            let path = format!("/dev/dri/card{n}");
            let Ok(file) = File::options().read(true).write(true).open(&path) else { continue };
            let node = Node(file);
            let ready = node
                .set_client_capability(drm::ClientCapability::UniversalPlanes, true)
                .and_then(|()| node.set_client_capability(drm::ClientCapability::Atomic, true))
                .and_then(|()| node.resource_handles());
            match ready {
                Ok(resources) if resources.connectors().is_empty() => {}
                Ok(_) => match node.acquire_master_lock() {
                    Ok(()) => {
                        let (taken, stages, clock) = (Mutex::default(), Mutex::default(), Mutex::default());
                        let chip = Mutex::new(ChipSlots::new());
                        let chip_shown = Arc::new(plan::Shown::new(CHIP_SLOTS));
                        // (The same open device, to wait on without keeping the card.)
                        let waited_on = node.0.try_clone()?;
                        let (ends, _ends_hearing) = io::pipe()?;
                        let shared = Shared { node, taken, stages, clock, chip, chip_shown, _ends_hearing };
                        let card = Card(Arc::new(shared));
                        let weak = Arc::downgrade(&card.0);
                        std::thread::Builder::new()
                            .name("display flips".to_owned())
                            .spawn(move || hear_flips(&weak, &waited_on, &ends))?;
                        return Ok(card);
                    }
                    Err(e) => why = other(format!("another program is drawing on the displays of {path} ({e})")),
                },
                Err(e) => why = other(format!("{path} can't be driven by planes ({e})")),
            }
        }
        Err(why)
    }

    /// The displays connected now. With `probe` each connector is asked afresh, which reads
    /// the display's own description and can take tens of milliseconds: for a thread nothing
    /// waits for.
    pub fn displays(&self, probe: bool) -> Vec<Display> {
        let node = &self.0.node;
        let Ok(resources) = node.resource_handles() else { return Vec::new() };
        let mut displays = Vec::new();
        for &handle in resources.connectors() {
            let Ok(info) = node.get_connector(handle, probe) else { continue };
            if info.state() != connector::State::Connected {
                continue;
            }
            let facts: Vec<ModeFacts> = info.modes().iter().map(facts_of).collect();
            let Some(mode) = plan::choose_mode(&facts).and_then(|at| info.modes().get(at)) else { continue };
            let (w, h) = mode.size();
            displays.push(Display {
                name: format!("{}-{}", info.interface().as_str(), info.interface_id()),
                w: u32::from(w),
                h: u32::from(h),
                refresh: mode.vrefresh(),
                connector: handle,
                mode: *mode,
            });
        }
        displays
    }

    /// Starts the thread that says when a display was plugged in or out: `changed` is called
    /// on it with the displays connected then, and should only pass the word on. The thread
    /// sleeps until the kernel says something, and ends when the [`Watch`] is let go.
    pub fn watch(&self, changed: impl Fn(Vec<Display>) + Send + 'static) -> io::Result<Watch> {
        use nix::errno::Errno;
        use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
        use nix::sys::socket::{
            AddressFamily, MsgFlags, NetlinkAddr, SockFlag, SockProtocol, SockType, bind, recv, socket,
        };
        // The kernel's own word of devices coming and going (group 1), with no udev.
        let kernel = socket(
            AddressFamily::Netlink,
            SockType::Datagram,
            SockFlag::SOCK_CLOEXEC,
            SockProtocol::NetlinkKObjectUEvent,
        )?;
        bind(kernel.as_raw_fd(), &NetlinkAddr::new(0, 1))?;
        let (stop, stopper) = io::pipe()?;
        let card = self.clone();
        std::thread::Builder::new().name("display watch".to_owned()).spawn(move || {
            let mut said = [0u8; 4096];
            loop {
                let mut waiting =
                    [PollFd::new(kernel.as_fd(), PollFlags::POLLIN), PollFd::new(stop.as_fd(), PollFlags::POLLIN)];
                match poll(&mut waiting, PollTimeout::NONE) {
                    Ok(_) | Err(Errno::EINTR) => {}
                    Err(_) => return,
                }
                let came = |at: usize| waiting[at].revents().is_some_and(|events| !events.is_empty());
                // The watch was let go (its end of the pipe closed).
                if came(1) {
                    return;
                }
                if !came(0) {
                    continue;
                }
                let about_displays = match recv(kernel.as_raw_fd(), &mut said, MsgFlags::empty()) {
                    // Fields with a zero byte between them; a display coming or going is the
                    // graphics subsystem's.
                    Ok(length) => said[..length].split(|&byte| byte == 0).any(|field| field == b"SUBSYSTEM=drm"),
                    // More was said than the socket held (a burst as devices are found): some
                    // of it is lost, and may have been about a display.
                    Err(Errno::ENOBUFS) => true,
                    Err(Errno::EINTR | Errno::EAGAIN) => false,
                    Err(_) => return,
                };
                if about_displays {
                    changed(card.displays(true));
                }
            }
        })?;
        Ok(Watch { _stopper: stopper })
    }

    /// Takes in what the card has said (`said`: it has something to say), on the thread that
    /// hears it: each commit that has reached its display is told to its screen, which lets go
    /// of what left the display and makes its next commit at once if something waits for it.
    /// Every screen is also looked at for a commit its display never answered.
    fn heard(&self, said: bool) {
        let mut flips: Vec<(u32, Instant)> = Vec::new();
        if said && let Ok(events) = self.0.node.receive_events() {
            let heard = Instant::now();
            let mut clock = self.0.clock.lock().unwrap_or_else(PoisonError::into_inner);
            for event in events {
                if let drm::control::Event::PageFlip(flip) = event {
                    clock.heard(heard, flip.duration);
                    flips.push((flip.crtc.into(), clock.instant(flip.duration).unwrap_or(heard)));
                }
            }
        }
        let stages: Vec<(u32, Arc<Stage>)> = {
            let stages = self.0.stages.lock().unwrap_or_else(PoisonError::into_inner);
            stages.iter().filter_map(|(crtc, stage)| Some((*crtc, stage.upgrade()?))).collect()
        };
        for (crtc, stage) in stages {
            let mut state = stage.lock();
            for (_, at) in flips.iter().filter(|(flipped, _)| *flipped == crtc) {
                state.flipped(self, Some(*at));
            }
            state.give_up_if_late(self);
            state.pump(self);
            state.let_go_of_old();
            drop(state);
            stage.changed.notify_all();
        }
    }
}

/// The thread that hears a card's flips ([`Card::heard`]), until the card is let go (`ends`
/// closes). It sleeps until the card says something, and looks at the screens now and then.
fn hear_flips(card: &Weak<Shared>, waited_on: &File, ends: &io::PipeReader) {
    use nix::errno::Errno;
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    loop {
        let mut waiting =
            [PollFd::new(waited_on.as_fd(), PollFlags::POLLIN), PollFd::new(ends.as_fd(), PollFlags::POLLIN)];
        match poll(&mut waiting, PollTimeout::from(HEAR_EVERY)) {
            Ok(_) | Err(Errno::EINTR) => {}
            Err(_) => return,
        }
        let came = |at: usize| waiting[at].revents().is_some_and(|events| !events.is_empty());
        if came(1) {
            return;
        }
        let Some(shared) = card.upgrade() else { return };
        Card(shared).heard(came(0));
    }
}

fn facts_of(mode: &Mode) -> ModeFacts {
    let (w, h) = mode.size();
    ModeFacts {
        w: u32::from(w),
        h: u32::from(h),
        refresh: mode.vrefresh(),
        preferred: mode.mode_type().contains(ModeTypeFlags::PREFERRED),
        interlaced: mode.flags().contains(ModeFlags::INTERLACE),
    }
}

/// The thread a [`Card`] is watched on, for as long as this is kept.
pub struct Watch {
    _stopper: io::PipeWriter,
}

/// A painted picture to show: its pixels (red, green, blue, alpha; rows with no padding, at
/// the screen's size), and the allocation that holds them, by which a screen knows a picture
/// it has in a buffer already.
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub bytes: &'a [u8],
    pub held: &'a Arc<dyn Any + Send + Sync>,
}

/// A buffer the display scans out, and the picture in it.
struct Scanout {
    buffer: DumbBuffer,
    fb: framebuffer::Handle,
    /// The same buffer with each pixel's fourth byte as its alpha, where the upper plane takes
    /// that: for a slide over a video.
    see_through: Option<framebuffer::Handle>,
    /// The picture's allocation: not kept alive by this, but while this stands no other
    /// picture can come to be at its address, so the same address is the same picture.
    holds: Option<Weak<dyn Any + Send + Sync>>,
}

impl Scanout {
    fn has(&self, picture: &Pixels<'_>) -> bool {
        self.holds.as_ref().is_some_and(|held| std::ptr::addr_eq(held.as_ptr(), Arc::as_ptr(picture.held)))
    }
}

/// A dumb buffer as a framebuffer of one plane of four-byte pixels.
struct Whole<'a>(&'a DumbBuffer, DrmFourcc);

impl PlanarBuffer for Whole<'_> {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn format(&self) -> DrmFourcc {
        self.1
    }
    fn modifier(&self) -> Option<DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.0.pitch(), 0, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.0.handle()), None, None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [0; 4]
    }
}

/// A part of a buffer of bytes as a framebuffer of a video's picture: its plane of brightness
/// in rows as long as the picture is wide, then its plane of colour pairs.
struct Nv12(DumbBuffer, (u32, u32));

impl PlanarBuffer for Nv12 {
    fn size(&self) -> (u32, u32) {
        self.1
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Nv12
    }
    fn modifier(&self) -> Option<DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        // (A row of colour pairs is a byte longer than the picture is wide when that is odd.)
        [self.1.0, self.1.0.div_ceil(2) * 2, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.0.handle()), Some(self.0.handle()), None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [0, self.1.0 * self.1.1, 0, 0]
    }
}

/// A part of a buffer of bytes as a framebuffer of a video's picture in three planes: its
/// plane of brightness in rows as long as the picture is wide, then each of its two planes of
/// colour, half as wide and half as high (rounded up), as FFmpeg's own decoders give a picture.
struct Yuv420(DumbBuffer, (u32, u32));

impl PlanarBuffer for Yuv420 {
    fn size(&self) -> (u32, u32) {
        self.1
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Yuv420
    }
    fn modifier(&self) -> Option<DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.1.0, self.1.0.div_ceil(2), self.1.0.div_ceil(2), 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.0.handle()), Some(self.0.handle()), Some(self.0.handle()), None]
    }
    fn offsets(&self) -> [u32; 4] {
        let (luma, colour) = three_planes(self.1);
        [0, luma, luma + colour, 0]
    }
}

/// How many bytes a picture's plane of brightness takes, and each of its two planes of colour,
/// laid out one after the other with no padding.
fn three_planes(size: (u32, u32)) -> (u32, u32) {
    (size.0 * size.1, size.0.div_ceil(2) * size.1.div_ceil(2))
}

/// A buffer of the card's that a video's pictures are read into and a display shows as they
/// are: which one it is, for a screen that is to show it.
#[derive(Clone, Copy)]
pub struct VideoBuffer {
    memory: Memory,
    index: usize,
    /// The picture in it is in three planes ([`plan::YUV420`]), not in two ([`plan::NV12`]).
    three: bool,
}

/// Where a [`VideoBuffer`]'s picture is.
#[derive(Clone, Copy)]
enum Memory {
    /// One of the card's buffers of bytes ([`Card::video_rooms`]): a screen makes a
    /// framebuffer of it for the size of the picture in it.
    Dumb(DumbBuffer),
    /// A video decoder's buffer, a framebuffer already ([`Card::chip_buffer`]).
    Made(framebuffer::Handle),
}

impl VideoBuffer {
    /// Its number among the card's ([`Card::video_rooms`]), or among its decoder buffers
    /// ([`Card::chip_buffer`]).
    pub fn index(&self) -> usize {
        self.index
    }

    /// A video decoder's picture's framebuffer, by its number on the card: for a check that
    /// puts it on a plane itself (`examples/writeback_check`).
    pub fn framebuffer(&self) -> Option<u32> {
        match self.memory {
            Memory::Made(fb) => Some(fb.into()),
            Memory::Dumb(_) => None,
        }
    }

    pub(crate) fn made(fb: framebuffer::Handle, index: usize) -> VideoBuffer {
        VideoBuffer { memory: Memory::Made(fb), index, three: false }
    }

    /// The same buffer, holding a picture in three planes (`three`: brightness, then each
    /// colour value's own plane) or in two (brightness, then the colour pairs): whoever read
    /// the picture into it says which, for the screen that shows it. Only where
    /// [`Card::shows_three_planes`]; a decoder's own picture is as its decoder made it.
    #[must_use]
    pub fn in_three_planes(self, three: bool) -> VideoBuffer {
        VideoBuffer { three: three && matches!(self.memory, Memory::Dumb(_)), ..self }
    }
}

/// The memory of a [`VideoBuffer`], to read a picture into.
pub struct Room {
    map: DumbMapping<'static>,
    buffer: VideoBuffer,
}

impl Room {
    pub fn bytes(&self) -> &[u8] {
        self.map.as_ref()
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        self.map.as_mut()
    }

    pub fn buffer(&self) -> VideoBuffer {
        self.buffer
    }
}

impl Card {
    /// Makes `count` buffers that each hold a video's picture of up to `size` (its two planes
    /// one after the other, a byte and a half a pixel), numbered from 0, and gives their
    /// memory. They are the card's until the program ends: made once and used for every
    /// video, never made for one. (Each leaves 32 bytes that are never given back: with no
    /// `unsafe` code, memory that stays mapped must borrow its buffer's record for ever.)
    pub fn video_rooms(&self, size: (u32, u32), count: usize) -> io::Result<Vec<Room>> {
        let node = &self.0.node;
        let mut rooms = Vec::with_capacity(count);
        for index in 0..count {
            let buffer = node.create_dumb_buffer((size.0, size.1 + size.1.div_ceil(2)), DrmFourcc::R8, 8)?;
            let kept: &'static mut DumbBuffer = Box::leak(Box::new(buffer));
            let map = node.map_dumb_buffer(kept)?;
            rooms.push(Room { map, buffer: VideoBuffer { memory: Memory::Dumb(buffer), index, three: false } });
        }
        Ok(rooms)
    }

    /// Whether the card's planes show a video's picture in three planes too
    /// ([`VideoBuffer::in_three_planes`]): every plane of the card that takes one in two takes
    /// it. FFmpeg's own decoders give three, so nothing has to turn each picture into two.
    pub fn shows_three_planes(&self) -> bool {
        let node = &self.0.node;
        let Ok(planes) = node.plane_handles() else { return false };
        let formats: Vec<Vec<u32>> =
            planes.iter().filter_map(|&plane| Some(node.get_plane(plane).ok()?.formats().to_vec())).collect();
        plan::all_show_three_planes(formats.iter().map(Vec::as_slice))
    }
}

/// The standard a video's colours were written in, of those a plane may know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Bt601,
    Bt709,
    Bt2020,
}

/// A video's picture for the plane below the slide.
#[derive(Clone, Copy)]
pub struct Video<'a> {
    pub buffer: VideoBuffer,
    /// Where the screen says which buffer it shows ([`plan::Shelf::shown`]).
    pub shown: &'a Arc<Shown>,
    /// The picture's size in the buffer.
    pub size: (u32, u32),
    pub placed: Placed,
    pub encoding: Encoding,
    pub full_range: bool,
    /// Which video it is a picture of, where the video's player also puts its pictures out by
    /// itself ([`VideoTap::picture`], with the same number): those are then the ones shown,
    /// in their order. `None` for a source whose pictures come by the screens' thread alone.
    pub feed: Option<u64>,
    /// When it was due on the display, where that is known ([`Screen::take_reached`]).
    pub due: Option<Instant>,
    /// It is a live source's.
    pub live: bool,
}

/// One of the display controller's planes, and the properties a commit sets, by id.
struct Layer {
    id: u32,
    fb: u32,
    crtc: u32,
    /// SRC_X, SRC_Y, SRC_W, SRC_H, CRTC_X, CRTC_Y, CRTC_W, CRTC_H.
    place: [u32; 8],
    alpha: Option<u32>,
    /// The property and the value to give it, where the order of planes can be set.
    zpos: Option<(u32, u64)>,
    /// The property that says how a video's colours are read, and its value for each
    /// [`Encoding`] the plane knows; then the same for the limited and the full range.
    encoding: Option<(u32, [Option<u64>; 3])>,
    range: Option<(u32, [Option<u64>; 2])>,
    /// The property that says how a pixel's own alpha is read, and its value for colours
    /// multiplied by it already (as the painter's are), where that can be set.
    premultiplied: Option<(u32, u64)>,
    /// What the plane was last asked for, `None` while it is off.
    sent: Option<Sent>,
}

/// What a plane is asked to show.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Sent {
    fb: u32,
    /// As `Layer::place`.
    place: [u64; 8],
    alpha: u16,
    /// How a video's colours are read (the properties' values), for a video's picture.
    colours: Option<(u64, u64)>,
}

/// What the lower plane shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Below {
    /// A whole picture in a buffer of the screen's.
    Whole(usize),
    /// A video's pictures ([`Video`]), placed and read so: whichever of them is the newest
    /// that has come for the display (`Flips::next_picture`). `feed` is the video's number.
    /// `size` is the pictures' size the placement was worked out for: a picture of another
    /// size (a video that changes its size part way) is not shown so, for its source
    /// rectangle would be the other size's, which a display refuses outright when it reaches
    /// past the picture.
    Video { placed: Placed, colours: (u64, u64), feed: Option<u64>, size: (u32, u32) },
}

/// What the planes show: the lower plane's picture and alpha, and the upper's buffer and
/// alpha when it is on (`see_through`: its pixels' own alphas count, over a video). `middle`
/// asks for the plane between the two, at that alpha: on it stays the picture the lower plane
/// showed of a video when another video's first picture took its place there
/// (`Flips::kept`), for a dissolve from the one video to the other.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Look {
    bottom: (Below, u16),
    middle: Option<u16>,
    top: Option<(usize, u16)>,
    see_through: bool,
}

/// A video's picture on the plane between the video's and the slide's ([`Look::middle`]): held
/// as a picture on the video's own plane is, and laid as that plane showed it.
struct Kept {
    picture: Pic,
    place: [u64; 8],
    colours: (u64, u64),
}

impl Look {
    fn has(&self, buffer: usize) -> bool {
        self.bottom.0 == Below::Whole(buffer) || self.top.is_some_and(|(top, _)| top == buffer)
    }
}

/// An atomic commit's lists, kept and filled again for each commit.
#[derive(Default)]
struct Request {
    objects: Vec<u32>,
    counts: Vec<u32>,
    properties: Vec<u32>,
    values: Vec<u64>,
}

impl Request {
    fn clear(&mut self) {
        self.objects.clear();
        self.counts.clear();
        self.properties.clear();
        self.values.clear();
    }

    /// Sets a property of an object; an object's properties are set one after another.
    fn set(&mut self, object: u32, property: u32, value: u64) {
        if self.objects.last() == Some(&object) {
            *self.counts.last_mut().expect("an object has a count") += 1;
        } else {
            self.objects.push(object);
            self.counts.push(1);
        }
        self.properties.push(property);
        self.values.push(value);
    }

    fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
}

/// One picture of a video for the lower plane: its framebuffer, and the hold that keeps its
/// buffer from being written for as long as this is kept (while it waits for the display, is
/// on it, and until the flip that takes it off is heard).
struct Pic {
    fb: u32,
    /// Its size in its buffer.
    size: (u32, u32),
    hold: Hold,
    feed: Option<u64>,
    /// When it was due on the display.
    due: Option<Instant>,
    live: bool,
}

impl Pic {
    /// Whether the two are the same picture: the same buffer of the same video. (A buffer is
    /// not written while a picture in it is kept, so it is the same picture then.)
    fn same(&self, other: &Pic) -> bool {
        self.fb == other.fb && self.feed == other.feed && self.hold.is(other.hold.shown(), other.hold.buffer())
    }
}

/// A video's picture reached the display: when it was due, when the display's refresh that
/// showed it was, and whether it is a live source's ([`Screen::take_reached`]).
#[derive(Clone, Copy, Debug)]
pub struct Reached {
    pub due: Instant,
    pub at: Instant,
    pub live: bool,
    /// The video it is a picture of, where its player named it ([`Video::feed`]).
    pub feed: Option<u64>,
}

/// A screen's commits: what its display shows, what is on its way there, and what waits to
/// go next. One of these per screen, behind a lock, is all that makes commits for it
/// (`Flips::pump`): whoever comes when no commit is in flight (the screens' thread with a
/// slide, a video's player with a picture) makes one there and then; whatever comes while one
/// is in flight waits here, and the thread that hears the card's flips makes the next commit
/// the moment that one has reached the display, with the newest of both planes in it. So a
/// display is never asked for two commits at once (it refuses the second), the two planes
/// never tear against each other (each commit is whole), and neither plane waits for whoever
/// fills the other.
struct Flips {
    crtc: u32,
    size: (u32, u32),
    bottom: Layer,
    /// The plane between the two, where the display has one that shows a video's picture as
    /// the lower plane does (`Screen::open`).
    middle: Option<Layer>,
    top: Option<Layer>,
    /// The screen's buffers as framebuffers: each whole, and with its pixels' alphas counted.
    fbs: Vec<(u32, Option<u32>)>,
    /// What the first commit sets beside the planes: the connector's CRTC, the CRTC's mode and
    /// that it is on, and every other plane on this CRTC (a pointer's, the console's) off.
    setup: Vec<(u32, u32, u64)>,
    request: Request,
    /// What the display shows (or will, once the commit in flight reaches it); `None` until
    /// the first commit, which also sets the mode.
    shown: Option<Look>,
    /// What the display shows until the commit in flight reaches it.
    on_glass: Option<Look>,
    /// When the commit that has not yet reached the display was made.
    in_flight: Option<Instant>,
    /// The commits that reached the display, counted, and when the last of them did.
    flips: u64,
    flipped_at: Option<Instant>,
    /// The look the screens' thread asked for that no commit has taken yet, with the video's
    /// picture it had in hand.
    wanted: Option<(Look, Option<Pic>)>,
    /// How many looks were asked for, how many of them a commit has taken (or was refused),
    /// and what the display said to the last, if it refused it.
    posted: u64,
    taken: u64,
    refused: Option<io::Error>,
    /// The video's picture the lower plane shows (or will), and the one it stops showing when
    /// the commit in flight reaches the display.
    on_plane: Option<Pic>,
    leaving: Option<Pic>,
    /// The video's picture the middle plane shows, and the one it stops showing when the commit
    /// in flight reaches the display.
    kept: plan::Between<Kept>,
    /// The commit in flight put a new picture of a video on the plane.
    fresh: bool,
    /// The pictures a video's player has put out that no commit has taken yet
    /// ([`VideoTap::picture`]).
    waiting: plan::Waiting<Pic>,
    /// The framebuffers made on the card's video buffers, each for the size of the picture
    /// the buffer last held here: (the buffer's number, the size, the framebuffer).
    video_fbs: Vec<(usize, (u32, u32), bool, framebuffer::Handle)>,
    /// The display refused a video's picture that came by itself: said to the screens' thread
    /// when it next asks for a video.
    /// (Kept with the video whose picture it was: a refusal of one video's picture is not
    /// told of the next video.)
    video_error: Option<(Option<u64>, io::Error)>,
    /// When the video's last pictures reached the display, until asked for; how many did in
    /// all, and how many were passed over (a third came while two waited) or refused.
    reached: VecDeque<Reached>,
    video_reached: u64,
    video_missed: u64,
    /// Why pictures were passed over, counted: commits of a picture alone the display refused;
    /// flips that took more than a refresh and a half from the flip before though their commit
    /// was made within half a refresh of it; flips heard more than half a refresh after they
    /// happened; commits given up as never answered.
    held_up: [u64; 4],
}

/// A screen's [`Flips`], and what says that they changed (a commit was made, or reached the
/// display).
struct Stage {
    state: Mutex<Flips>,
    changed: Condvar,
}

impl Stage {
    fn lock(&self) -> MutexGuard<'_, Flips> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Flips {
    /// The commit in flight has reached the display, at `at`; or, with `None`, is given up
    /// (the display never said). What it took off the display is free again.
    fn flipped(&mut self, card: &Card, at: Option<Instant>) {
        let Some(made) = self.in_flight.take() else { return };
        self.on_glass = None;
        let fresh = std::mem::take(&mut self.fresh);
        if at.is_none() {
            self.held_up[3] += 1;
        }
        if let Some(at) = at {
            if let Some(before) = self.flipped_at
                && at.saturating_duration_since(before) > Duration::from_millis(25)
                && made.saturating_duration_since(before) < Duration::from_millis(8)
            {
                self.held_up[1] += 1;
            }
            if at.elapsed() > Duration::from_millis(8) {
                self.held_up[2] += 1;
            }
            self.flips += 1;
            self.flipped_at = Some(at);
            if let (true, Some(picture)) = (fresh, &self.on_plane) {
                self.video_reached += 1;
                if let Some(due) = picture.due {
                    if self.reached.len() >= REACHED_KEPT {
                        self.reached.pop_front();
                    }
                    self.reached.push_back(Reached { due, at, live: picture.live, feed: picture.feed });
                }
            }
        }
        // The video's picture that commit took off the display may be written again. (A video
        // decoder's picture that no one holds any longer goes now.)
        self.leaving = None;
        self.kept.flipped();
        card.chip_sweep();
    }

    /// Gives up a commit the display has not answered in [`FLIP_WAIT`] (a display that was
    /// unplugged never says): it is not waited for again.
    fn give_up_if_late(&mut self, card: &Card) {
        if self.in_flight.is_some_and(|since| since.elapsed() >= FLIP_WAIT) {
            self.flipped(card, None);
        }
    }

    /// Lets go of a picture that waits for a display that does not show its video, once it
    /// is [`KEPT_UNSHOWN`] past due: its video has ended or is shown another way, and its
    /// buffer is not kept from whoever reads into it for longer.
    fn let_go_of_old(&mut self) {
        let look = self.wanted.as_ref().map(|(look, _)| look).or(self.shown.as_ref());
        let Some((feed, newest)) = self.waiting.newest() else { return };
        let followed = matches!(look, Some(Look { bottom: (Below::Video { feed: Some(follows), .. }, _), .. }) if *follows == feed);
        if !followed && newest.due.is_none_or(|due| due.elapsed() >= KEPT_UNSHOWN) {
            self.waiting.clear();
        }
    }

    /// Makes the next commit, if none is in flight and something waits: the look asked for
    /// (or the one shown), with the video's next picture.
    fn pump(&mut self, card: &Card) {
        if self.in_flight.is_some() {
            return;
        }
        let (look, in_hand, asked) = match self.wanted.take() {
            Some((look, picture)) => (look, picture, true),
            None => match self.shown {
                Some(look) => (look, None, false),
                None => return,
            },
        };
        let picture = match look.bottom.0 {
            Below::Video { feed, size, .. } => self.next_picture(feed, size, in_hand),
            Below::Whole(_) => None,
        };
        if !asked && picture.is_none() {
            return;
        }
        let done = self.commit(card, look, picture);
        if asked {
            self.taken = self.posted;
            self.refused = done.err();
        } else if let Err(e) = done {
            self.video_missed += 1;
            self.held_up[0] += 1;
            // (Still taking the commit before: the next picture is tried as it comes.)
            if e.raw_os_error() != Some(16) {
                let feed = match look.bottom.0 {
                    Below::Video { feed, .. } => feed,
                    Below::Whole(_) => None,
                };
                self.video_error = Some((feed, e));
            }
        }
        if matches!(self.shown, Some(Look { bottom: (Below::Whole(_), _), .. })) {
            self.waiting.keep_newest();
        }
    }

    /// The picture a commit of the video `feed` puts on the plane; `None` to leave the one
    /// that is there. The oldest that waits of the video's own, as its player put them out;
    /// else the one the screens' thread had `in_hand`, for a video whose pictures come by
    /// that alone (a live source) or that has none on the plane yet.
    ///
    /// Only a picture of `size`, the size the look places: one of another size waits for the
    /// look that places it (a video that changes its size part way), and those of the size
    /// before that wait ahead of one that fits are passed over.
    fn next_picture(&mut self, feed: Option<u64>, size: (u32, u32), in_hand: Option<Pic>) -> Option<Pic> {
        let own = self.waiting.is_of(feed);
        if let Some(next) = self.waiting.next_that(feed, |picture: &Pic| picture.size == size) {
            return Some(next);
        }
        let in_hand = in_hand.filter(|picture| picture.size == size)?;
        let on_plane = self.on_plane.as_ref();
        // (The player's own pictures lead: the one in hand is one of them, taken later. Not
        // when the plane holds a picture of another size, which this look can't be shown with.)
        let behind = own && on_plane.is_some_and(|on| on.feed == feed && on.size == size);
        (!behind && !on_plane.is_some_and(|on| on.same(&in_hand))).then_some(in_hand)
    }

    /// A video buffer's framebuffer for a picture of `size`: a decoder's own, or one made on
    /// the card's buffer of bytes when it first holds a picture of that size here.
    fn video_fb(&mut self, node: &Node, buffer: VideoBuffer, size: (u32, u32)) -> io::Result<u32> {
        let (index, three) = (buffer.index, buffer.three);
        let dumb = match buffer.memory {
            Memory::Made(fb) => return Ok(fb.into()),
            Memory::Dumb(dumb) => dumb,
        };
        let made = self.video_fbs.iter().position(|(buffer, ..)| *buffer == index);
        let fb = match made {
            Some(at) if (self.video_fbs[at].1, self.video_fbs[at].2) == (size, three) => self.video_fbs[at].3,
            _ => {
                // (The buffer was lent to be read into, so no display shows the framebuffer
                // made on it for another size or another layout.)
                if let Some(at) = made {
                    let _ = node.destroy_framebuffer(self.video_fbs.swap_remove(at).3);
                }
                let fb = if three {
                    node.add_planar_framebuffer(&Yuv420(dumb, size), FbCmd2Flags::empty())?
                } else {
                    node.add_planar_framebuffer(&Nv12(dumb, size), FbCmd2Flags::empty())?
                };
                self.video_fbs.push((index, size, three, fb));
                fb
            }
        };
        Ok(fb.into())
    }

    /// Asks the display for a look: only what differs from what it shows is sent. The first
    /// commit sets the mode too and waits for it; every later one returns at once, and the
    /// card says when it is on the display. `picture` is the video's picture to put on the
    /// lower plane with it (`None`: the one that is there stays).
    fn commit(&mut self, card: &Card, look: Look, picture: Option<Pic>) -> io::Result<()> {
        let Flips { request, bottom, middle, top, shown, fbs, size, setup, on_plane, kept, .. } = self;
        let crtc = u64::from(self.crtc);
        request.clear();
        let first = shown.is_none();
        if first {
            for &(object, property, value) in setup.iter() {
                request.set(object, property, value);
            }
        }
        // The whole buffer (in 16.16 fixed point) onto the whole display.
        let (w, h) = (u64::from(size.0), u64::from(size.1));
        let whole = [0, 0, w << 16, h << 16, 0, 0, w, h];
        let below = match look.bottom.0 {
            Below::Whole(buffer) => Sent { fb: fbs[buffer].0, place: whole, alpha: look.bottom.1, colours: None },
            Below::Video { placed, colours, .. } => {
                let fb = picture.as_ref().or(on_plane.as_ref()).map(|picture| picture.fb);
                let fb = fb.ok_or_else(|| other("no picture of the video for its plane".to_owned()))?;
                let [source, onto] = [placed.source, placed.onto].map(|side| side.map(u64::from));
                let place = [source[0], source[1], source[2], source[3], onto[0], onto[1], onto[2], onto[3]];
                Sent { fb, place, alpha: look.bottom.1, colours: Some(colours) }
            }
        };
        // The middle plane: the picture kept there already, or, as another video's first
        // picture takes the lower plane, the one that plane showed until now, laid as it was.
        let takes = plan::keeps_between(
            look.middle.is_some(),
            middle.is_some(),
            on_plane.as_ref().map(|on| on.feed),
            picture.as_ref().map(|picture| picture.feed),
        );
        let taken = match (takes, shown.as_ref().map(|look| look.bottom.0), on_plane.as_ref()) {
            (true, Some(Below::Video { placed, colours, .. }), Some(on)) => {
                let [source, onto] = [placed.source, placed.onto].map(|side| side.map(u64::from));
                Some((on.fb, [source[0], source[1], source[2], source[3], onto[0], onto[1], onto[2], onto[3]], colours))
            }
            _ => None,
        };
        let between = look.middle.filter(|_| middle.is_some()).and_then(|alpha| {
            let (fb, place, colours) = match takes {
                true => taken?,
                false => kept.on().map(|kept| (kept.picture.fb, kept.place, kept.colours))?,
            };
            Some(Sent { fb, place, alpha, colours: Some(colours) })
        });
        let above = look.top.map(|(buffer, alpha)| {
            let (fb, see_through) = fbs[buffer];
            Sent { fb: see_through.filter(|_| look.see_through).unwrap_or(fb), place: whole, alpha, colours: None }
        });
        let lay = |request: &mut Request, layer: &Layer, now: Option<Sent>| {
            let before = layer.sent.filter(|_| !first);
            match now {
                Some(now) => {
                    if before.map(|before| before.fb) != Some(now.fb) {
                        request.set(layer.id, layer.fb, u64::from(now.fb));
                    }
                    if before.is_none() {
                        request.set(layer.id, layer.crtc, crtc);
                        if let Some((property, value)) = layer.zpos {
                            request.set(layer.id, property, value);
                        }
                    }
                    for (at, property) in layer.place.iter().enumerate() {
                        if before.map(|before| before.place[at]) != Some(now.place[at]) {
                            request.set(layer.id, *property, now.place[at]);
                        }
                    }
                    if let Some(property) = layer.alpha
                        && before.map(|before| before.alpha) != Some(now.alpha)
                    {
                        request.set(layer.id, property, u64::from(now.alpha));
                    }
                    if let (Some(colours), Some((encoding, _)), Some((range, _))) =
                        (now.colours, layer.encoding, layer.range)
                        && before.and_then(|before| before.colours) != Some(colours)
                    {
                        request.set(layer.id, encoding, colours.0);
                        request.set(layer.id, range, colours.1);
                    }
                }
                None if before.is_some() || first => {
                    request.set(layer.id, layer.fb, 0);
                    request.set(layer.id, layer.crtc, 0);
                }
                None => {}
            }
        };
        lay(request, bottom, Some(below));
        if let Some(middle) = middle {
            lay(request, middle, between);
        }
        if let Some(top) = top {
            lay(request, top, above);
        }
        if request.is_empty() {
            // Nothing differs (a fade's first steps, too small for an alpha to show): the same
            // buffer is asked for again, so that this step too takes one of the display's
            // refreshes, as a window's does, and whoever steps the fade is not left spinning.
            request.set(bottom.id, bottom.fb, u64::from(below.fb));
        }
        let flags = if first {
            AtomicCommitFlags::ALLOW_MODESET
        } else {
            AtomicCommitFlags::NONBLOCK | AtomicCommitFlags::PAGE_FLIP_EVENT
        };
        drm_ffi::mode::atomic_commit(
            card.0.node.as_fd(),
            flags.bits(),
            &mut request.objects,
            &mut request.counts,
            &mut request.properties,
            &mut request.values,
        )?;
        bottom.sent = Some(below);
        if let Some(middle) = middle {
            middle.sent = between;
        }
        if let Some(top) = top {
            top.sent = above;
        }
        let before = shown.replace(look);
        self.on_glass = before.filter(|_| !first);
        self.in_flight = (!first).then(Instant::now);
        // The video's picture the display shows from now on is kept from being written, and
        // the one it showed is free again once this commit has reached the display
        // (`flipped`). (None is on its way off now: no commit was in flight.)
        let mut off = match (look.bottom.0, picture) {
            (Below::Video { .. }, Some(picture)) => {
                self.fresh = !first;
                self.on_plane.replace(picture)
            }
            (Below::Video { .. }, None) => None,
            (Below::Whole(_), _) => self.on_plane.take(),
        };
        // The picture that left the lower plane for the middle one is held there; one the
        // middle plane shows no longer is held until this commit has reached the display.
        match (between.is_some(), taken) {
            (true, Some((_, place, colours))) => {
                if let Some(picture) = off.take() {
                    self.kept.take(Kept { picture, place, colours });
                }
            }
            (true, None) => {}
            (false, _) => self.kept.turn_off(),
        }
        if !first && off.is_some() {
            self.leaving = off;
        }
        Ok(())
    }
}

/// One display shown on through planes: a lower plane for the picture on screen (or a video's
/// pictures) and an upper one for the picture a fade goes to (or the slide over the video).
pub struct Screen {
    card: Card,
    size: (u32, u32),
    format: WholeFormat,
    crtc: crtc::Handle,
    /// Its commits, shared with the thread that hears the card's flips and with the videos'
    /// players ([`VideoTap`]).
    stage: Arc<Stage>,
    buffers: Vec<Scanout>,
    /// What its planes can do, as found when it was opened: whether there is an upper plane,
    /// whether the lower one has an alpha, and the lower one's values for videos' colours.
    has_top: bool,
    has_middle: bool,
    bottom_alpha: bool,
    encodings: Option<[Option<u64>; 3]>,
    ranges: Option<[Option<u64>; 2]>,
    mode_blob: u64,
}

/// An object's properties by name, with their values now.
fn properties<H: ResourceHandle>(node: &Node, handle: H) -> io::Result<Vec<(String, property::Info, u64)>> {
    let set = node.get_properties(handle)?;
    let mut named = Vec::new();
    for (&id, &value) in &set {
        let info = node.get_property(id)?;
        named.push((info.name().to_string_lossy().into_owned(), info, value));
    }
    Ok(named)
}

fn id_of(named: &[(String, property::Info, u64)], name: &str) -> io::Result<u32> {
    named
        .iter()
        .find(|(has, _, _)| has == name)
        .map(|(_, info, _)| info.handle().into())
        .ok_or_else(|| other(format!("the graphics driver has no {name} property where one is needed")))
}

impl Layer {
    fn new(id: u32, named: &[(String, property::Info, u64)], zpos: u64) -> io::Result<Layer> {
        let mut place = [0; 8];
        for (at, name) in
            ["SRC_X", "SRC_Y", "SRC_W", "SRC_H", "CRTC_X", "CRTC_Y", "CRTC_W", "CRTC_H"].iter().enumerate()
        {
            place[at] = id_of(named, name)?;
        }
        let range = |name: &str| {
            named.iter().find(|(has, info, _)| has == name && info.mutable()).and_then(|(_, info, _)| {
                match info.value_type() {
                    property::ValueType::UnsignedRange(least, most) => Some((u32::from(info.handle()), *least, *most)),
                    _ => None,
                }
            })
        };
        // The values of a property that is a choice among names, for the names wanted.
        let choice = |name: &str, wanted: &[&str]| {
            let (_, info, _) = named.iter().find(|(has, info, _)| has == name && info.mutable())?;
            let property::ValueType::Enum(values) = info.value_type() else { return None };
            let (_, names) = values.values();
            let value = |wanted: &str| {
                names.iter().find(|has| has.name().to_bytes() == wanted.as_bytes()).map(|has| has.value())
            };
            Some((u32::from(info.handle()), wanted.iter().map(|wanted| value(wanted)).collect::<Vec<_>>()))
        };
        let encoding = choice("COLOR_ENCODING", &["ITU-R BT.601 YCbCr", "ITU-R BT.709 YCbCr", "ITU-R BT.2020 YCbCr"])
            .map(|(id, values)| (id, [values[0], values[1], values[2]]));
        let colour_range = choice("COLOR_RANGE", &["YCbCr limited range", "YCbCr full range"])
            .map(|(id, values)| (id, [values[0], values[1]]));
        let premultiplied =
            choice("pixel blend mode", &["Pre-multiplied"]).and_then(|(id, values)| Some((id, values[0]?)));
        Ok(Layer {
            encoding,
            range: colour_range,
            premultiplied,
            sent: None,
            id,
            fb: id_of(named, "FB_ID")?,
            crtc: id_of(named, "CRTC_ID")?,
            place,
            alpha: range("alpha").filter(|&(_, least, most)| least == 0 && most == u64::from(SOLID)).map(|(id, ..)| id),
            zpos: range("zpos").filter(|&(_, least, most)| (least..=most).contains(&zpos)).map(|(id, ..)| (id, zpos)),
        })
    }
}

impl Screen {
    /// Takes a CRTC and planes for a display and makes its buffers. Nothing is shown, and the
    /// display's mode is not touched, until the first picture.
    pub fn open(card: &Card, display: &Display) -> io::Result<Screen> {
        let node = &card.0.node;
        let resources = node.resource_handles()?;
        let mut taken = card.0.taken.lock().unwrap_or_else(PoisonError::into_inner);
        // The CRTC the connector has now, when no other screen has it, else the first free one
        // an encoder of the connector can be driven from.
        let connector = node.get_connector(display.connector, false)?;
        let mut crtcs = Vec::new();
        let now = connector.current_encoder().and_then(|encoder| node.get_encoder(encoder).ok()?.crtc());
        crtcs.extend(now);
        for &encoder in connector.encoders() {
            if let Ok(encoder) = node.get_encoder(encoder) {
                crtcs.extend(resources.filter_crtcs(encoder.possible_crtcs()));
            }
        }
        let crtc = crtcs
            .into_iter()
            .find(|&crtc| !taken.contains(&crtc.into()))
            .ok_or_else(|| other(format!("no free display pipeline for {}", display.name)))?;

        // The planes this CRTC can show: its primary one for the lower picture, and the first
        // overlay that takes the same pixels and has an alpha, for the upper.
        let (mut primary, mut overlay, mut between, mut off) = (None, None, None, Vec::new());
        for handle in node.plane_handles()? {
            let info = node.get_plane(handle)?;
            let id = u32::from(handle);
            if !resources.filter_crtcs(info.possible_crtcs()).contains(&crtc) || taken.contains(&id) {
                continue;
            }
            let named = properties(node, handle)?;
            let kind = named.iter().find(|(name, ..)| name == "type").map(|&(_, _, value)| value);
            let zpos_now = named.iter().find(|(name, ..)| name == "zpos").map(|&(_, _, value)| value);
            if kind == Some(PlaneType::Primary as u64) && primary.is_none() {
                primary = Some((Layer::new(id, &named, 1)?, info.formats().to_vec(), zpos_now));
                continue;
            }
            if kind == Some(PlaneType::Overlay as u64) && overlay.is_none() {
                // (Above the plane between the two where it can be put there, else where it
                // was put before there was one.)
                let layer = match Layer::new(id, &named, 3)? {
                    layer if layer.zpos.is_some() => layer,
                    _ => Layer::new(id, &named, 2)?,
                };
                if layer.alpha.is_some() {
                    overlay = Some((layer, info.formats().to_vec(), zpos_now));
                    continue;
                }
            } else if kind == Some(PlaneType::Overlay as u64) && between.is_none() {
                // A second overlay, for the plane between the two: one that can be put there,
                // has an alpha and takes a video's picture as it was decoded.
                let layer = Layer::new(id, &named, 2)?;
                if layer.alpha.is_some() && layer.zpos.is_some() && info.formats().contains(&plan::NV12) {
                    between = Some(layer);
                    continue;
                }
            }
            // Any other plane that is on this CRTC now (a pointer's) goes off with the first
            // commit; a box behind a room's televisions never shows a pointer.
            if info.crtc() == Some(crtc) {
                off.push((id, id_of(&named, "FB_ID")?, id_of(&named, "CRTC_ID")?));
            }
        }
        let (bottom, formats, bottom_zpos) =
            primary.ok_or_else(|| other(format!("no primary plane for {}", display.name)))?;
        // The upper plane is used only where it takes the lower's pixels and is known to lie
        // above it: each by the place it is given, or, where that can't be set, the place the
        // driver says it has.
        let overlay = overlay.filter(|(top, top_formats, top_zpos)| {
            let place = |layer: &Layer, now: &Option<u64>| layer.zpos.map(|(_, place)| place).or(*now);
            let above =
                matches!((place(&bottom, &bottom_zpos), place(top, top_zpos)), (Some(lower), Some(upper)) if upper > lower);
            above && plan::whole_format(top_formats) == plan::whole_format(&formats)
        });
        let format = plan::whole_format(&formats)
            .ok_or_else(|| other(format!("the primary plane of {} takes no 32-bit colour picture", display.name)))?;
        let fourcc = DrmFourcc::try_from(format.fourcc).map_err(|e| other(e.to_string()))?;
        // A video goes on the lower plane as it is decoded, with the slide over it on the upper
        // one, each pixel with its own alpha: where the planes take those pictures.
        let with_alpha = overlay
            .as_ref()
            .filter(|(_, top_formats, _)| {
                top_formats.contains(&plan::with_alpha(format)) && formats.contains(&plan::NV12)
            })
            .and_then(|_| DrmFourcc::try_from(plan::with_alpha(format)).ok());
        let top = overlay.map(|(top, ..)| top);
        // The plane between the two is used only where it lies between them for certain (each
        // by the place it is given; the lower one may have a fixed place under both), where a
        // video goes on the lower plane at all, and where it reads a video's colours by the
        // same values as the lower plane does.
        let middle = between.filter(|middle| {
            let lower = bottom.zpos.map(|(_, place)| place).or(bottom_zpos);
            let upper = top.as_ref().and_then(|top| top.zpos).map(|(_, place)| place);
            let place = middle.zpos.map(|(_, place)| place);
            let ordered = matches!((lower, place, upper), (Some(lower), Some(place), Some(upper)) if lower < place && place < upper);
            let colours = |layer: &Layer| (layer.encoding.map(|(_, values)| values), layer.range.map(|(_, values)| values));
            ordered && with_alpha.is_some() && colours(middle) == colours(&bottom) && middle.encoding.is_some()
        });

        let size = (display.w, display.h);
        let mut buffers: Vec<Scanout> = Vec::with_capacity(BUFFERS);
        let made = (|| {
            for _ in 0..BUFFERS {
                let buffer = node.create_dumb_buffer(size, fourcc, 32)?;
                let fb = node.add_planar_framebuffer(&Whole(&buffer, fourcc), FbCmd2Flags::empty());
                let see_through = with_alpha
                    .and_then(|fourcc| node.add_planar_framebuffer(&Whole(&buffer, fourcc), FbCmd2Flags::empty()).ok());
                match fb {
                    Ok(fb) => buffers.push(Scanout { buffer, fb, see_through, holds: None }),
                    Err(e) => {
                        let _ = node.destroy_dumb_buffer(buffer);
                        return Err(e);
                    }
                }
            }
            let property::Value::Blob(blob) = node.create_property_blob(&display.mode)? else {
                return Err(other("the mode could not be handed to the driver".to_owned()));
            };
            Ok(blob)
        })();
        let mode_blob = match made {
            Ok(blob) => blob,
            Err(e) => {
                release(node, &mut buffers);
                return Err(other(format!(
                    "the display's picture memory could not be made for {} ({} buffers of {} x {}): {e}",
                    display.name, BUFFERS, size.0, size.1
                )));
            }
        };

        let connector_named = properties(node, display.connector)?;
        let crtc_named = properties(node, crtc)?;
        let mut setup = vec![
            (u32::from(display.connector), id_of(&connector_named, "CRTC_ID")?, u64::from(u32::from(crtc))),
            (u32::from(crtc), id_of(&crtc_named, "MODE_ID")?, mode_blob),
            (u32::from(crtc), id_of(&crtc_named, "ACTIVE")?, 1),
        ];
        for (plane, fb, on) in off {
            setup.extend([(plane, fb, 0), (plane, on, 0)]);
        }
        // (Whoever had the upper plane last may have left it reading alphas another way.)
        if let Some((property, value)) = top.as_ref().and_then(|top| top.premultiplied) {
            setup.push((top.as_ref().map_or(0, |top| top.id), property, value));
        }
        taken.push(crtc.into());
        taken.push(bottom.id);
        taken.extend(top.as_ref().map(|top| top.id));
        taken.extend(middle.as_ref().map(|middle| middle.id));
        drop(taken);
        let (has_top, has_middle, bottom_alpha) = (top.is_some(), middle.is_some(), bottom.alpha.is_some());
        let (encodings, ranges) = (bottom.encoding.map(|(_, values)| values), bottom.range.map(|(_, values)| values));
        let fbs = buffers.iter().map(|scanout| (scanout.fb.into(), scanout.see_through.map(u32::from))).collect();
        let stage = Arc::new(Stage {
            state: Mutex::new(Flips {
                crtc: crtc.into(),
                size,
                bottom,
                middle,
                top,
                fbs,
                setup,
                request: Request::default(),
                shown: None,
                on_glass: None,
                in_flight: None,
                flips: 0,
                flipped_at: None,
                wanted: None,
                posted: 0,
                taken: 0,
                refused: None,
                on_plane: None,
                leaving: None,
                kept: plan::Between::default(),
                fresh: false,
                waiting: plan::Waiting::default(),
                video_fbs: Vec::new(),
                video_error: None,
                reached: VecDeque::new(),
                video_reached: 0,
                video_missed: 0,
                held_up: [0; 4],
            }),
            changed: Condvar::new(),
        });
        let mut stages = card.0.stages.lock().unwrap_or_else(PoisonError::into_inner);
        stages.push((crtc.into(), Arc::downgrade(&stage)));
        drop(stages);
        Ok(Screen {
            card: card.clone(),
            size,
            format,
            crtc,
            stage,
            buffers,
            has_top,
            has_middle,
            bottom_alpha,
            encodings,
            ranges,
            mode_blob,
        })
    }

    /// The screen's size in pixels: its display's mode.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// How many commits have reached the display so far, and when the last of them did: what
    /// the display showed when.
    pub fn flipped(&self) -> (u64, Option<Instant>) {
        let state = self.stage.lock();
        (state.flips, state.flipped_at)
    }

    /// When each of a video's pictures reached the display, since this was last asked (the
    /// last few hundred at most): for the sound to be timed by.
    pub fn take_reached(&self) -> Vec<Reached> {
        self.stage.lock().reached.drain(..).collect()
    }

    /// How many of videos' pictures have reached the display on the lower plane so far (each
    /// counted once, when the display said that it showed it), and how many that came for it
    /// did not (passed over for newer ones while the display was behind, or refused).
    pub fn video_pictures(&self) -> (u64, u64) {
        let state = self.stage.lock();
        (state.video_reached, state.video_missed)
    }

    /// What held the display's commits up so far, counted, for the log: commits of a video's
    /// picture the display refused; flips that took two refreshes though asked for in time;
    /// flips heard more than half a refresh late; commits the display never answered.
    pub fn held_up(&self) -> [u64; 4] {
        self.stage.lock().held_up
    }

    /// For videos' players: where they put each picture out for this screen, apart from the
    /// screens' thread ([`VideoTap::picture`]).
    pub fn tap(&self) -> VideoTap {
        VideoTap { card: Arc::downgrade(&self.card.0), stage: Arc::downgrade(&self.stage) }
    }

    /// Whether a step of a fade can be shown by the planes' alphas here.
    pub fn blends(&self, alphas: Alphas) -> bool {
        self.has_top && (alphas.from == SOLID || self.bottom_alpha)
    }

    /// Asks for a look and waits until a commit has taken it: at once when none is in flight,
    /// else as the one in flight reaches the display. This is what keeps a fade's steps to the
    /// display's refreshes. An error when the display would not take it: it shows what it did.
    fn post(&self, look: Look, picture: Option<Pic>) -> io::Result<()> {
        let card = &self.card;
        let mut state = self.stage.lock();
        if let Below::Video { feed, .. } = look.bottom.0 {
            if let Some(e) = refusal_of(state.video_error.take(), feed) {
                return Err(e);
            }
            // The video's own pictures are on the plane under this very look already (its
            // player puts them there): nothing to ask, and nothing to wait for.
            let own = state.waiting.is_of(feed);
            let on_plane = state.on_plane.as_ref().is_some_and(|on| on.feed == feed);
            if own && on_plane && state.wanted.is_none() && state.shown == Some(look) {
                return Ok(());
            }
        }
        state.posted += 1;
        let mine = state.posted;
        state.wanted = Some((look, picture));
        let until = Instant::now() + 2 * FLIP_WAIT;
        loop {
            state.give_up_if_late(card);
            state.pump(card);
            if state.taken >= mine {
                break;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // (Not once in two waits: said as a display still taking the picture before.)
                state.wanted = None;
                state.taken = mine;
                return Err(io::Error::from_raw_os_error(16));
            }
            state =
                self.stage.changed.wait_timeout(state, left.min(FLIP_WAIT)).unwrap_or_else(PoisonError::into_inner).0;
        }
        self.stage.changed.notify_all();
        state.refused.take().map_or(Ok(()), Err)
    }

    /// A buffer that can be filled now: one the display neither shows nor is about to, not
    /// `beside` (the other picture of the same step), and not one that is `kept` where another
    /// is free. Waits for the commit in flight to reach the display when there is none.
    fn free_buffer(&self, beside: Option<usize>, kept: impl Fn(usize) -> bool) -> io::Result<usize> {
        let mut state = self.stage.lock();
        let until = Instant::now() + 2 * FLIP_WAIT;
        loop {
            state.give_up_if_late(&self.card);
            let looks = [state.shown.as_ref(), state.on_glass.as_ref(), state.wanted.as_ref().map(|(look, _)| look)];
            let busy = |at: usize| looks.iter().flatten().any(|look| look.has(at));
            let free = (0..self.buffers.len()).filter(|&at| !busy(at) && beside != Some(at)).min_by_key(|&at| kept(at));
            if let Some(at) = free {
                return Ok(at);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(other("no display buffer is free".to_owned()));
            }
            state =
                self.stage.changed.wait_timeout(state, left.min(FLIP_WAIT)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Shows one whole picture. An error when the display would not take it: it shows what it
    /// did.
    pub fn show(&mut self, picture: Pixels<'_>) -> io::Result<()> {
        let at = self.buffer_with(picture, None)?;
        self.post(Look { bottom: (Below::Whole(at), SOLID), middle: None, top: None, see_through: false }, None)
    }

    /// Shows a step of a fade between two whole pictures (`plan::alphas`), as
    /// [`Screen::show`] shows one: ask [`Screen::blends`] first. A step that is one of the
    /// pictures whole is shown on one plane.
    pub fn blend(&mut self, from: Pixels<'_>, to: Pixels<'_>, alphas: Alphas) -> io::Result<()> {
        if alphas.to == SOLID {
            return self.show(to);
        }
        if alphas == (Alphas { from: SOLID, to: 0 }) {
            return self.show(from);
        }
        let lower = self.buffer_with(from, None)?;
        let upper = self.buffer_with(to, Some(lower))?;
        let look = Look {
            bottom: (Below::Whole(lower), alphas.from),
            middle: None,
            top: Some((upper, alphas.to)),
            see_through: false,
        };
        self.post(look, None)
    }

    /// Whether a video whose colours are read so can be shown on the lower plane as it was
    /// decoded, with a slide over it on the upper one ([`Screen::show_over`]).
    pub fn takes_video(&self, encoding: Encoding, full_range: bool) -> bool {
        self.colours(encoding, full_range).is_some()
            && self.bottom_alpha
            && self.buffers.iter().all(|buffer| buffer.see_through.is_some())
    }

    /// The lower plane's values for a video's colours, where it has them.
    fn colours(&self, encoding: Encoding, full_range: bool) -> Option<(u64, u64)> {
        Some((self.encodings?[encoding as usize]?, self.ranges?[usize::from(full_range)]?))
    }

    /// Shows a video's picture with a slide over it: `slide` is a picture of the screen's size
    /// whose colours are multiplied by each pixel's own alpha, clear where the video shows.
    /// Ask [`Screen::takes_video`] first. A new picture of the video under the same slide
    /// changes one framebuffer and copies nothing.
    pub fn show_over(&mut self, video: Video<'_>, slide: Pixels<'_>) -> io::Result<()> {
        self.show_over_faded(video, slide, SOLID)
    }

    /// As [`Screen::show_over`], with the video's plane at `video_alpha` (from 0, clear, to
    /// [`SOLID`]) where the plane has an alpha ([`Screen::fades_video`]): under the slide, the
    /// video fades to the black behind the planes. Solid where it has none.
    pub fn show_over_faded(&mut self, video: Video<'_>, slide: Pixels<'_>, video_alpha: u16) -> io::Result<()> {
        self.show_over_kept(video, slide, video_alpha, None)
    }

    /// As [`Screen::show_over_faded`], in a dissolve from another video to this one under the
    /// same slide: with `kept` (an alpha, `plan::between_alpha`), the picture the lower plane
    /// showed of the video before stays, on the plane between the video's and the slide's at
    /// that alpha, from the commit that puts this video's first picture on the lower plane.
    /// Nothing is copied. Ask [`Screen::keeps_video`] first; where nothing can be kept the
    /// video is shown as by [`Screen::show_over_faded`]. The kept picture goes with the first
    /// picture shown without `kept`.
    pub fn show_over_kept(
        &mut self,
        video: Video<'_>,
        slide: Pixels<'_>,
        video_alpha: u16,
        kept: Option<u16>,
    ) -> io::Result<()> {
        let (bottom, picture) = self.video_below(&video)?;
        let at = self.buffer_with(slide, None)?;
        let video_alpha = if self.fades_video() { video_alpha } else { SOLID };
        let middle = kept.filter(|_| self.has_middle);
        let look = Look { bottom: (bottom, video_alpha), middle, top: Some((at, SOLID)), see_through: true };
        self.post(look, Some(picture))
    }

    /// Where the lower plane shows a video's picture now that a dissolve to another video can
    /// keep on a plane of its own ([`Screen::show_over_kept`], [`Screen::mix_over_kept`]):
    /// `None` where the display has no plane for it, or the lower plane shows no video.
    pub fn keeps_video(&self) -> Option<Placed> {
        match self.video_shown().filter(|_| self.has_middle)? {
            Below::Video { placed, .. } => Some(placed),
            Below::Whole(_) => None,
        }
    }

    /// What the last commit asked of the plane between the video's and the slide's: the
    /// framebuffer of the picture kept there and its alpha. `None` while it is off.
    pub fn kept_now(&self) -> Option<(u32, u16)> {
        let state = self.stage.lock();
        state.middle.as_ref().and_then(|middle| middle.sent).map(|sent| (sent.fb, sent.alpha))
    }

    /// Whether the video's plane has an alpha, so a video under a slide can be faded out.
    pub fn fades_video(&self) -> bool {
        self.bottom_alpha
    }

    /// Shows a step of a fade between two slides over a video's picture (`plan::over_video`
    /// gives `mix` and `video_alpha`), as [`Screen::show_over`] shows one slide: the two are
    /// mixed into a buffer the display does not show.
    pub fn mix_over(
        &mut self,
        video: Video<'_>,
        from: Pixels<'_>,
        to: Pixels<'_>,
        mix: Mix,
        video_alpha: u16,
    ) -> io::Result<()> {
        self.mix_over_kept(video, from, to, mix, video_alpha, None)
    }

    /// As [`Screen::mix_over`], with the video before kept as [`Screen::show_over_kept`] keeps
    /// it: a step of a dissolve from one video under a slide to another under another slide.
    pub fn mix_over_kept(
        &mut self,
        video: Video<'_>,
        from: Pixels<'_>,
        to: Pixels<'_>,
        mix: Mix,
        video_alpha: u16,
        kept: Option<u16>,
    ) -> io::Result<()> {
        let (bottom, picture) = self.video_below(&video)?;
        let at = self.mixed(from, to, mix)?;
        let middle = kept.filter(|_| self.has_middle);
        let look = Look { bottom: (bottom, video_alpha), middle, top: Some((at, SOLID)), see_through: true };
        self.post(look, Some(picture))
    }

    /// Whether the lower plane shows a video's picture (or is about to).
    pub fn shows_video(&self) -> bool {
        self.video_shown().is_some()
    }

    /// What the lower plane shows of a video, as the look last asked for has it: `None` when
    /// that is a whole picture, or no picture of the video has reached the plane.
    fn video_shown(&self) -> Option<Below> {
        let state = self.stage.lock();
        let look = state.wanted.as_ref().map(|(look, _)| look).or(state.shown.as_ref())?;
        let coming = state.wanted.as_ref().is_some_and(|(_, picture)| picture.is_some());
        (matches!(look.bottom.0, Below::Video { .. }) && (coming || state.on_plane.is_some())).then_some(look.bottom.0)
    }

    /// Shows a step of a fade from a slide over a video to a picture without that video
    /// (`plan::over_video` gives `mix` and `video_alpha`; `to` is the new picture whole, solid),
    /// with the picture of the video that the lower plane shows left there under the mix: the
    /// video has been taken off or has ended, and no new picture of it is asked for. (One its
    /// player still puts out goes onto the plane as before.) An error when the lower plane
    /// shows no video ([`Screen::shows_video`]). The fade ends with [`Screen::show`].
    pub fn mix_over_last(&mut self, from: Pixels<'_>, to: Pixels<'_>, mix: Mix, video_alpha: u16) -> io::Result<()> {
        let bottom = self.video_shown().ok_or_else(|| other("no video is on the lower plane".to_owned()))?;
        let at = self.mixed(from, to, mix)?;
        let look = Look { bottom: (bottom, video_alpha), middle: None, top: Some((at, SOLID)), see_through: true };
        self.post(look, None)
    }

    /// Mixes two pictures of the display's size into a buffer the display does not show, for
    /// the upper plane; which buffer.
    fn mixed(&mut self, from: Pixels<'_>, to: Pixels<'_>, mix: Mix) -> io::Result<usize> {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if from.bytes.len() != w * h * 4 || to.bytes.len() != w * h * 4 {
            return Err(other("a slide is not this display's size".to_owned()));
        }
        // Mixed while the step before is still on its way to the display, into a buffer that
        // neither it nor the picture it takes the place of is in, and not one that holds one
        // of the two slides whole where another is free (the fade ends on one of them, which
        // is then shown with nothing copied). The video's own pictures go on under the step
        // before meanwhile (a 1920 x 1080 step takes more than one refresh of 60 to mix on a
        // Raspberry Pi 4).
        let at = self.free_buffer(None, |at| self.buffers[at].has(&from) || self.buffers[at].has(&to))?;
        let scanout = &mut self.buffers[at];
        scanout.holds = None;
        let pitch = scanout.buffer.pitch() as usize;
        let mut map = self.card.0.node.map_dumb_buffer(&mut scanout.buffer)?;
        plan::mix_rows(from.bytes, to.bytes, &mut map, plan::Rows { w, h, pitch, swap: self.format.swap }, mix);
        drop(map);
        Ok(at)
    }

    /// A video's picture as the lower plane shows it, held from now until it has left the
    /// display or another is shown in its place.
    fn video_below(&self, video: &Video<'_>) -> io::Result<(Below, Pic)> {
        let colours = self
            .colours(video.encoding, video.full_range)
            .ok_or_else(|| other("the display's plane does not know the video's colours".to_owned()))?;
        let fb = self.stage.lock().video_fb(&self.card.0.node, video.buffer, video.size)?;
        let hold = Hold::new(video.shown, video.buffer.index);
        let picture = Pic { fb, size: video.size, hold, feed: video.feed, due: video.due, live: video.live };
        Ok((Below::Video { placed: video.placed, colours, feed: video.feed, size: video.size }, picture))
    }

    /// The buffer that holds a picture: the one it is in already, or one that is neither on
    /// the display nor `beside` (the other picture of the same step), filled with it now.
    fn buffer_with(&mut self, picture: Pixels<'_>, beside: Option<usize>) -> io::Result<usize> {
        if let Some(at) = self.buffers.iter().position(|buffer| buffer.has(&picture)) {
            return Ok(at);
        }
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        if picture.bytes.len() != w * h * 4 {
            return Err(other(format!("a picture of {} bytes is not this display's size", picture.bytes.len())));
        }
        let at = self.free_buffer(beside, |_| false)?;
        let scanout = &mut self.buffers[at];
        // Not this picture's until every row is in (a failed map leaves it nobody's).
        scanout.holds = None;
        let pitch = scanout.buffer.pitch() as usize;
        let mut map = self.card.0.node.map_dumb_buffer(&mut scanout.buffer)?;
        plan::copy_rows(picture.bytes, &mut map, w, h, pitch, self.format.swap);
        drop(map);
        scanout.holds = Some(Arc::downgrade(picture.held));
        Ok(at)
    }
}

/// Where a video's player puts its pictures out for a screen ([`Screen::tap`]), from its own
/// thread, at the moment each is due: while the screen shows that video on its lower plane,
/// each goes onto it in turn, one for each of the display's refreshes, whatever the screens'
/// thread is doing (painting the next slide, mixing a fade's step). It can be sent to any
/// thread and outlives its screen.
#[derive(Clone)]
pub struct VideoTap {
    card: Weak<Shared>,
    stage: Weak<Stage>,
}

impl VideoTap {
    /// A picture of the video `feed` (a number of the player's own, the same one the screens'
    /// thread gives in [`Video::feed`]) is out, in `buffer`, to be seen at `due`. Held from now
    /// (the caller still keeps it) until it has left the display or was passed over. Says
    /// whether the screen shows that video's pictures on its plane now, and so takes this one
    /// by itself; `None` once the screen is gone.
    pub fn picture(
        &self,
        buffer: VideoBuffer,
        shown: &Arc<Shown>,
        size: (u32, u32),
        feed: u64,
        due: Instant,
    ) -> Option<bool> {
        let (Some(card), Some(stage)) = (self.card.upgrade(), self.stage.upgrade()) else { return None };
        let card = Card(card);
        let mut state = stage.lock();
        let Ok(fb) = state.video_fb(&card.0.node, buffer, size) else { return Some(false) };
        let hold = Hold::new(shown, buffer.index);
        let picture = Pic { fb, size, hold, feed: Some(feed), due: Some(due), live: false };
        let Flips { waiting, wanted, shown, .. } = &mut *state;
        let look = wanted.as_ref().map(|(look, _)| look).or(shown.as_ref());
        // (A picture of another size than the look places is left to the screens' thread,
        // which places it anew.)
        let follows = |feed: u64| matches!(look, Some(Look { bottom: (Below::Video { feed: Some(follows), size: placed, .. }, _), .. }) if *follows == feed && *placed == size);
        let followed = follows(feed);
        let passed_over = waiting.put(picture, feed, follows, WAITING);
        state.video_missed += passed_over as u64;
        state.give_up_if_late(&card);
        state.pump(&card);
        Some(followed)
    }
}

/// The refusal kept of a player's own picture (`Flips::video_error`), for a look that shows the
/// video `feed`: told only when it was a picture of that video. One of an earlier video's is
/// let go: told of the next video, it had that one painted for a picture it never showed.
fn refusal_of<E>(kept: Option<(Option<u64>, E)>, feed: Option<u64>) -> Option<E> {
    kept.filter(|(of, _)| *of == feed).map(|(_, error)| error)
}

/// Lets a screen's buffers go.
fn release(node: &Node, buffers: &mut Vec<Scanout>) {
    for scanout in buffers.drain(..) {
        let _ = node.destroy_framebuffer(scanout.fb);
        if let Some(fb) = scanout.see_through {
            let _ = node.destroy_framebuffer(fb);
        }
        let _ = node.destroy_dumb_buffer(scanout.buffer);
    }
}

impl Drop for Screen {
    /// Switches the display's pipeline off and gives back what the screen took. (Errors are
    /// passed over: a display that was unplugged may take no commit.)
    fn drop(&mut self) {
        let node = &self.card.0.node;
        let mut stages = self.card.0.stages.lock().unwrap_or_else(PoisonError::into_inner);
        stages.retain(|(_, stage)| !std::ptr::eq(stage.as_ptr(), Arc::as_ptr(&self.stage)));
        drop(stages);
        let mut state = self.stage.lock();
        if state.shown.is_some() {
            let Flips { request, setup, bottom, middle, top, .. } = &mut *state;
            request.clear();
            // The connector's CRTC, the CRTC's mode and that it is on: all let go.
            for &(object, property, _) in &setup[..3] {
                request.set(object, property, 0);
            }
            for layer in std::iter::once(&*bottom).chain(middle.as_ref()).chain(top.as_ref()) {
                request.set(layer.id, layer.fb, 0);
                request.set(layer.id, layer.crtc, 0);
            }
            let _ = drm_ffi::mode::atomic_commit(
                node.as_fd(),
                AtomicCommitFlags::ALLOW_MODESET.bits(),
                &mut request.objects,
                &mut request.counts,
                &mut request.properties,
                &mut request.values,
            );
        }
        // Nothing is shown from now on, whatever a video's player still puts out: its pictures
        // are let go, and with them what they held.
        (state.shown, state.on_glass, state.in_flight, state.wanted) = (None, None, None, None);
        (state.on_plane, state.leaving) = (None, None);
        state.kept.clear();
        state.waiting.clear();
        // (The card's video buffers stay: only this screen's framebuffers on them go.)
        for (_, _, _, fb) in state.video_fbs.drain(..) {
            let _ = node.destroy_framebuffer(fb);
        }
        drop(state);
        self.stage.changed.notify_all();
        release(node, &mut self.buffers);
        self.card.chip_sweep();
        let _ = node.destroy_property_blob(self.mode_blob);
        let mut taken = self.card.0.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let mine = {
            let state = self.stage.lock();
            let id = |layer: &Option<Layer>| layer.as_ref().map_or(0, |layer| layer.id);
            [u32::from(self.crtc), state.bottom.id, id(&state.middle), id(&state.top)]
        };
        taken.retain(|id| !mine.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::refusal_of;

    #[test]
    fn a_refusal_is_told_only_of_the_video_whose_picture_it_was() {
        // The same video's next look is told, once (the caller takes it).
        assert_eq!(refusal_of(Some((Some(7), "refused")), Some(7)), Some("refused"));
        // Another video's look is not, and neither is a source without a number after a video.
        assert_eq!(refusal_of(Some((Some(7), "refused")), Some(8)), None);
        assert_eq!(refusal_of(Some((Some(7), "refused")), None), None);
        // A source without a number is told of its own.
        assert_eq!(refusal_of(Some((None, "refused")), None), Some("refused"));
        assert_eq!(refusal_of(None::<(Option<u64>, &str)>, Some(7)), None);
    }
}
