//! The card, its displays, and a screen on planes (see the crate's notes).

use std::any::Any;
use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, TryLockError, Weak};
use std::task::Poll;
use std::time::{Duration, Instant};

use drm::Device as _;
use drm::buffer::{Buffer as _, DrmFourcc, DrmModifier, PlanarBuffer};
use drm::control::dumbbuffer::{DumbBuffer, DumbMapping};
use drm::control::{
    AtomicCommitFlags, Device as _, FbCmd2Flags, Mode, ModeFlags, ModeTypeFlags, PlaneType, ResourceHandle, connector,
    crtc, framebuffer, property,
};

use crate::chip::{CHIP_SLOTS, ChipSlots};
use crate::plan::{self, Alphas, Format, Hold, Mix, ModeFacts, Placed, SOLID, Shown, WholeFormat};

/// How many buffers a screen has. Two may be on the display (the two pictures of a fade) while
/// two more are filled (a new slide that comes part way through that fade, and the mix it
/// starts from).
const BUFFERS: usize = 4;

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

/// For how long after a display's last refresh its next ones are said from it
/// ([`VideoTap::shown`]): the display's clock and this program's part by some tens of
/// millionths, a millisecond or two in this time.
const REFRESH_KNOWN: Duration = Duration::from_secs(60);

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
    /// The format chosen for an output, by its connector's name ("HDMI-A-1"); nothing chosen
    /// for the rest.
    formats: Mutex<Vec<(String, Format)>>,
    /// The framebuffers made of video decoders' pictures (`chip.rs`), and which of them the
    /// screens show.
    pub(crate) chip: Mutex<ChipSlots>,
    pub(crate) chip_shown: Arc<plan::Shown>,
    /// The card was opened beside whoever has the say over its displays ([`Card::open_beside`]):
    /// nothing is asked of it for a decoder's pictures.
    pub(crate) beside: bool,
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
    /// Refreshes a second, rounded.
    pub refresh: u32,
    /// Refreshes in a thousand seconds, from the mode's pixel clock: 23976 for 1080p23.976.
    pub millihertz: u32,
    /// The mode's pixel clock, in kHz.
    pub clock: u32,
    /// The format chosen for it ([`Card::set_formats`]), where one was; `as_asked` is false
    /// when the display offers no such mode, and it is driven at its usual one.
    pub format: Format,
    pub as_asked: bool,
    connector: connector::Handle,
    mode: Mode,
}

impl Display {
    /// The mode in words: "1920 x 1080 at 23.976 Hz".
    pub fn mode_words(&self) -> String {
        let rate = f64::from(self.millihertz) / 1000.0;
        let rate = if self.millihertz.is_multiple_of(1000) { format!("{rate:.0}") } else { format!("{rate:.3}") };
        format!("{} x {} at {rate} Hz", self.w, self.h)
    }

    /// How long one of its refreshes lasts.
    fn period(&self) -> Duration {
        Duration::from_micros(facts_of(&self.mode).period_us().unsigned_abs())
    }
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
        Card::open_as(true)
    }

    /// The same card without the say over its displays, which another program may have: for a
    /// check that decodes pictures and shows nothing (`examples/chip_hevc`). A decoder's
    /// pictures are given numbers on it as on any card, but no framebuffer is made of them,
    /// and no [`Screen`] can be opened on it.
    pub fn open_beside() -> io::Result<Card> {
        Card::open_as(false)
    }

    fn open_as(with_say: bool) -> io::Result<Card> {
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
                Ok(_) => match if with_say { node.acquire_master_lock() } else { Ok(()) } {
                    Ok(()) => {
                        let (taken, stages, clock) = (Mutex::default(), Mutex::default(), Mutex::default());
                        let formats = Mutex::default();
                        let chip = Mutex::new(ChipSlots::new());
                        let chip_shown = Arc::new(plan::Shown::new(CHIP_SLOTS));
                        // (The same open device, to wait on without keeping the card.)
                        let waited_on = node.0.try_clone()?;
                        let (ends, _ends_hearing) = io::pipe()?;
                        let shared = Shared {
                            node,
                            taken,
                            stages,
                            clock,
                            formats,
                            chip,
                            chip_shown,
                            beside: !with_say,
                            _ends_hearing,
                        };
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

    /// Sets the format each output is driven at, by its connector's name ("HDMI-A-1"); an
    /// output not named is driven as before there was a choice. The displays found from now
    /// on ([`Card::displays`]) have the modes these choose.
    pub fn set_formats(&self, formats: Vec<(String, Format)>) {
        *self.0.formats.lock().unwrap_or_else(PoisonError::into_inner) = formats;
    }

    /// The displays connected now. With `probe` each connector is asked afresh, which reads
    /// the display's own description and can take tens of milliseconds: for a thread nothing
    /// waits for.
    pub fn displays(&self, probe: bool) -> Vec<Display> {
        let node = &self.0.node;
        let Ok(resources) = node.resource_handles() else { return Vec::new() };
        let formats = self.0.formats.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut displays = Vec::new();
        for &handle in resources.connectors() {
            let Ok(info) = node.get_connector(handle, probe) else { continue };
            if info.state() != connector::State::Connected {
                continue;
            }
            let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
            let format = formats.iter().find(|(of, _)| *of == name).map_or(Format::Usual, |(_, format)| *format);
            let facts: Vec<ModeFacts> = info.modes().iter().map(facts_of).collect();
            let Some(chosen) = plan::choose_mode(&facts, format) else { continue };
            let Some(mode) = info.modes().get(chosen.at) else { continue };
            let (w, h) = mode.size();
            displays.push(Display {
                name,
                w: u32::from(w),
                h: u32::from(h),
                refresh: mode.vrefresh(),
                millihertz: facts[chosen.at].millihertz(),
                clock: mode.clock(),
                format,
                as_asked: chosen.as_asked,
                connector: handle,
                mode: *mode,
            });
        }
        displays
    }

    /// The formats a connected display offers, by their names (`plan::Format::name`), the
    /// usual sizes only and none interlaced: for the log, and for whoever chooses one.
    pub fn formats_of(&self, display: &Display) -> Vec<String> {
        let Ok(info) = self.0.node.get_connector(display.connector, false) else { return Vec::new() };
        let mut names: Vec<String> = Vec::new();
        for facts in info.modes().iter().map(facts_of).filter(|facts| !facts.interlaced) {
            let (w, h, millihertz) = (facts.w, facts.h, facts.millihertz());
            // (Only the sizes formats are named for.)
            if let Some(name) = (Format::Chosen { w, h, millihertz }).name()
                && matches!(Format::parse(&name), Some(Format::Chosen { w: named_w, .. }) if named_w == w)
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names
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
        let mut flips: Vec<(u32, Instant, Duration)> = Vec::new();
        if said && let Ok(events) = self.0.node.receive_events() {
            let heard = Instant::now();
            let mut clock = self.0.clock.lock().unwrap_or_else(PoisonError::into_inner);
            for event in events {
                if let drm::control::Event::PageFlip(flip) = event {
                    clock.heard(heard, flip.duration);
                    flips.push((flip.crtc.into(), clock.instant(flip.duration).unwrap_or(heard), flip.duration));
                }
            }
        }
        let stages: Vec<(u32, Arc<Stage>)> = {
            let stages = self.0.stages.lock().unwrap_or_else(PoisonError::into_inner);
            stages.iter().filter_map(|(crtc, stage)| Some((*crtc, stage.upgrade()?))).collect()
        };
        // (A fill and its key are one stage under both their CRTCs: each hears its own.)
        for (crtc, stage) in stages {
            let mut state = stage.lock();
            for (_, at, stamp) in flips.iter().filter(|(flipped, ..)| *flipped == crtc) {
                state.heard_flip(self, crtc, *at, *stamp);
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
        clock: mode.clock(),
        htotal: u32::from(mode.hsync().2),
        vtotal: u32::from(mode.vsync().2),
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

/// A step of an object that moves over its slide ([`Screen::show_moved`]). Its picture and what lies
/// over it are of the display's size, clear where the slide shows, colours multiplied by the alpha.
#[derive(Clone, Copy)]
pub struct Moved<'a> {
    /// The slide without the object, and without what is `above` it.
    pub slide: Pixels<'a>,
    pub object: Pixels<'a>,
    /// How far to the right and down of where its picture has it, in the display's pixels.
    pub by: (i32, i32),
    /// How solid it is, up to [`SOLID`].
    pub alpha: u16,
    /// What of the slide lies over the object, where anything does.
    pub above: Option<Pixels<'a>>,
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
    middle: Option<Middle>,
    top: Option<(usize, u16)>,
    see_through: bool,
    /// The buffer whose picture is laid so many pixels to the right and down of the display's
    /// corner, not on the whole of it ([`Screen::show_moved`]).
    moved: Option<(usize, (i32, i32))>,
}

/// What a look has on the plane between the video's and the upper one: a video's last picture at
/// an alpha ([`Kept`]), or the buffer that holds a slide without the object above it
/// ([`Screen::show_apart`]) or an object that moves with more above it ([`Screen::show_moved`]),
/// and its alpha, by which its pixels' own are multiplied.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Middle {
    Video(u16),
    Slide(usize, u16),
}

/// `Layer::place`'s values for a part of a picture on a part of the display.
fn place_values(placed: Placed) -> [u64; 8] {
    let ([x, y, w, h], [left, top, wide, tall]) = (placed.source, placed.onto);
    [x, y, w, h, left, top, wide, tall].map(u64::from)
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
        self.bottom.0 == Below::Whole(buffer)
            || matches!(self.middle, Some(Middle::Slide(slide, _)) if slide == buffer)
            || self.top.is_some_and(|(top, _)| top == buffer)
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
    /// Pictures that came before it were passed over because more waited than there is room
    /// for: the video has more pictures than the display has refreshes.
    pub crowded: bool,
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
    /// The CRTC's place in the card's list, by which the kernel is asked when its last
    /// refresh was.
    pipe: u32,
    size: (u32, u32),
    /// How long one refresh of the display lasts.
    period: Duration,
    /// The key's output, for a fill whose key leaves beside it ([`Screen::open_pair`]).
    key: Option<KeySide>,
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
    /// The last commit made reached the display (not given up as never answered).
    reached_last: bool,
    /// When the last picture of the video whose pictures wait here was put out by its player,
    /// which of the video's it was (the first is 1), and how long after the one before it
    /// came (`plan::look_waits`). Not of the second: the first goes out before the video's
    /// sound starts, any time before the second.
    came: Option<(Instant, u32, Option<Duration>)>,
    /// The look the screens' thread asked for that no commit has taken yet, with the video's
    /// picture it had in hand.
    wanted: Option<(Look, Option<Pic>)>,
    /// How many looks were asked for, how many of them a commit has taken (or was refused),
    /// and what the display said to the last, if it refused it.
    posted: u64,
    taken: u64,
    refused: Option<io::Error>,
    /// Testing aid: the next look asked for is refused ([`Screen::refuse_next`]).
    refuse_next: bool,
    /// When the display showed each of the last looks asked for (`Screen::asked_shown`).
    asked_flips: plan::AskedFlips,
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
    /// The video whose next picture from its player is passed over ([`Screen::pass_over`]).
    pass_over: Option<u64>,
    /// Pictures were passed over for want of room since a picture last reached the display.
    crowded: bool,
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

/// The key's output of a fill and its key ([`Screen::open_pair`]): the same planes as the
/// fill's on a pipeline of its own, set in the fill's commits. Each shows the mirror of what
/// the fill's plane shows (`plan::mirror_rows`: white at each pixel's alpha), read the same way
/// at the same plane alpha, so the display hardware makes of them what it makes of the fill's
/// alpha, at every refresh, with no pixel touched for a step of a fade. A video's picture has
/// no alpha: its mirror is solid white, where the video is.
struct KeySide {
    crtc: u32,
    bottom: Layer,
    middle: Option<Layer>,
    top: Option<Layer>,
    /// The mirrors of the screen's buffers as framebuffers, as `Flips::fbs` has the buffers.
    fbs: Vec<(u32, Option<u32>)>,
    /// A buffer of the screen's size, white all over.
    white: u32,
    /// As `Flips::setup`, for the key's connector and pipeline.
    setup: Vec<(u32, u32, u64)>,
    /// The fill is solid all over (it is not see-through): its key is white all over, whatever
    /// the planes show.
    solid: bool,
    /// The fill's and the key's pipelines by their places in the card's list, as the kernel
    /// is asked when their last refresh was.
    pipes: (u32, u32),
    /// How long the mode's blanking lasts, in microseconds (`plan::pair_wait_us`).
    blank: i64,
    /// The flips the commit in flight is still owed, the fill's and the key's; the card's
    /// stamps of those heard; and when the fill's was, on this program's clock.
    owed: [bool; 2],
    stamps: [Option<Duration>; 2],
    fill_at: Option<Instant>,
    facts: PairFacts,
}

impl KeySide {
    fn layers(&self) -> impl Iterator<Item = &Layer> {
        std::iter::once(&self.bottom).chain(self.middle.as_ref()).chain(self.top.as_ref())
    }
}

/// How a fill and its key leave together ([`Screen::pair`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PairFacts {
    /// The planes each of the two outputs has: 3, or 1 where the computer delivers no more
    /// with both lit (`plan::pair_planes`); a fade is then painted.
    pub planes: usize,
    /// How long after the fill's refreshes the key's are, in microseconds, as measured when
    /// they were lit (`None`: it could not be measured), and how many times the key's output
    /// was lit again to bring them into step.
    pub phase_us: Option<i64>,
    pub lit_again: usize,
    /// The commits both outputs have answered; how many of them the two took a refresh or
    /// more apart; and the widest the two answers' stamps were apart, in microseconds.
    pub commits: u64,
    pub apart: u64,
    pub widest_us: i64,
    /// The commits held back until a refresh of the outputs had passed (`plan::pair_wait_us`).
    pub waited: u64,
    /// What went wrong bringing the two into step, if anything did.
    pub trouble: Option<String>,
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

    /// The same for a thread that may not wait: `None` while another has it.
    fn try_lock(&self) -> Option<MutexGuard<'_, Flips>> {
        match self.state.try_lock() {
            Ok(state) => Some(state),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

impl Flips {
    /// What was asked for last: the display shows it, or will.
    fn newest(&self) -> Option<&Look> {
        self.wanted.as_ref().map(|(look, _)| look).or(self.shown.as_ref())
    }

    /// The commit in flight has reached the display, at `at`; or, with `None`, is given up
    /// (the display never said). What it took off the display is free again.
    fn flipped(&mut self, card: &Card, at: Option<Instant>) {
        let Some(made) = self.in_flight.take() else { return };
        if let Some(key) = &mut self.key {
            (key.owed, key.stamps, key.fill_at) = ([false; 2], [None; 2], None);
        }
        self.on_glass = None;
        let fresh = std::mem::take(&mut self.fresh);
        self.reached_last = at.is_some();
        if at.is_none() {
            self.held_up[3] += 1;
            self.asked_flips.given_up(self.flips + 1);
        }
        if let Some(at) = at {
            if let Some(before) = self.flipped_at
                && at.saturating_duration_since(before) > self.period * 3 / 2
                && made.saturating_duration_since(before) < self.period / 2
            {
                self.held_up[1] += 1;
            }
            if at.elapsed() > self.period / 2 {
                self.held_up[2] += 1;
            }
            self.flips += 1;
            self.flipped_at = Some(at);
            self.asked_flips.flipped(self.flips, at);
            if let (true, Some(picture)) = (fresh, &self.on_plane) {
                self.video_reached += 1;
                if let Some(due) = picture.due {
                    if self.reached.len() >= REACHED_KEPT {
                        self.reached.pop_front();
                    }
                    let (live, feed) = (picture.live, picture.feed);
                    let crowded = std::mem::take(&mut self.crowded);
                    self.reached.push_back(Reached { due, at, live, feed, crowded });
                }
            }
        }
        // The video's picture that commit took off the display may be written again. (A video
        // decoder's picture that no one holds any longer goes now.)
        self.leaving = None;
        self.kept.flipped();
        card.chip_sweep();
    }

    /// Gives up a commit the display has not answered in six refreshes (`plan::flip_wait`; a
    /// display that was unplugged never says): it is not waited for again.
    fn give_up_if_late(&mut self, card: &Card) {
        if self.in_flight.is_some_and(|since| since.elapsed() >= plan::flip_wait(self.period)) {
            self.flipped(card, None);
        }
    }

    /// The card said that the commit in flight reached the display of `crtc`, at `at` (the
    /// card's own `stamp`). A fill with its key waits for both: the commit has reached the
    /// displays when both have said so, and the next is not made before (the kernel refuses a
    /// commit for an output that still takes one).
    fn heard_flip(&mut self, card: &Card, crtc: u32, at: Instant, stamp: Duration) {
        let period = self.period.as_micros() as i64;
        let fill = crtc == self.crtc;
        let Some(key) = &mut self.key else { return self.flipped(card, Some(at)) };
        if self.in_flight.is_none() {
            return;
        }
        let side = usize::from(!fill);
        key.owed[side] = false;
        key.stamps[side] = Some(stamp);
        if fill {
            key.fill_at = Some(at);
        }
        if key.owed != [false; 2] {
            return;
        }
        if let [Some(of_fill), Some(of_key)] = key.stamps {
            let (of_fill, of_key) = (of_fill.as_micros() as i64, of_key.as_micros() as i64);
            key.facts.commits += 1;
            if plan::frames_apart(of_fill, of_key, period) != 0 {
                key.facts.apart += 1;
            }
            key.facts.widest_us = key.facts.widest_us.max((of_key - of_fill).abs());
        }
        let at = key.fill_at.take().unwrap_or(at);
        self.flipped(card, Some(at));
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
        // (A look over a video that plays goes with the video's next picture.)
        if asked && self.look_waits(&look).is_some() {
            self.wanted = Some((look, in_hand));
            return;
        }
        let picture = match look.bottom.0 {
            Below::Video { feed, size, .. } => self.next_picture(feed, size, in_hand),
            Below::Whole(_) => None,
        };
        if !asked && picture.is_none() {
            return;
        }
        let done = match asked && std::mem::take(&mut self.refuse_next) {
            true => Err(io::Error::from_raw_os_error(12)),
            false => self.commit(card, look, picture),
        };
        if asked {
            // (The first commit sets the mode and waits for it: no flip says when it was shown.)
            if let (Ok(()), Some(made)) = (&done, self.in_flight) {
                self.asked_flips.committed(self.posted, self.flips + 1, made);
            }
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

    /// How long more a look asked for waits for the next picture of the video it is shown
    /// over (`plan::look_waits`): a video whose player puts its own pictures on the plane,
    /// with one of them there and none waiting. `None` when it is committed now.
    fn look_waits(&self, look: &Look) -> Option<Duration> {
        let Below::Video { feed, size, .. } = look.bottom.0 else { return None };
        let on_plane = self.on_plane.as_ref().is_some_and(|on| on.feed == feed && on.size == size);
        if !self.waiting.is_of(feed) || !on_plane || !self.waiting.is_empty() {
            return None;
        }
        plan::look_waits(self.flipped_at?.elapsed(), self.period, self.came.and_then(|(.., apart)| apart))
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
        let period = self.period.as_micros() as i64;
        let Flips { request, bottom, middle, top, shown, fbs, size, setup, on_plane, kept, key, .. } = self;
        let crtc = u64::from(self.crtc);
        request.clear();
        let first = shown.is_none();
        if first {
            for &(object, property, value) in setup.iter().chain(key.iter().flat_map(|key| &key.setup)) {
                request.set(object, property, value);
            }
        }
        // The whole buffer (in 16.16 fixed point) onto the whole display.
        let (w, h) = (u64::from(size.0), u64::from(size.1));
        let whole = [0, 0, w << 16, h << 16, 0, 0, w, h];
        // (A picture moved right off the display has no place there: its plane is off.)
        let place_of = |buffer: usize| match look.moved.filter(|(moved, _)| *moved == buffer) {
            Some((_, by)) => plan::moved_by(*size, by).map(place_values),
            None => Some(whole),
        };
        let below = match look.bottom.0 {
            Below::Whole(buffer) => Sent { fb: fbs[buffer].0, place: whole, alpha: look.bottom.1, colours: None },
            Below::Video { placed, colours, .. } => {
                let fb = picture.as_ref().or(on_plane.as_ref()).map(|picture| picture.fb);
                let fb = fb.ok_or_else(|| other("no picture of the video for its plane".to_owned()))?;
                Sent { fb, place: place_values(placed), alpha: look.bottom.1, colours: Some(colours) }
            }
        };
        // The middle plane: the picture kept there already, or, as another video's first
        // picture takes the lower plane, the one that plane showed until now, laid as it was.
        let takes = plan::keeps_between(
            matches!(look.middle, Some(Middle::Video(_))),
            middle.is_some(),
            on_plane.as_ref().map(|on| on.feed),
            picture.as_ref().map(|picture| picture.feed),
        );
        let taken = match (takes, shown.as_ref().map(|look| look.bottom.0), on_plane.as_ref()) {
            (true, Some(Below::Video { placed, colours, .. }), Some(on)) => {
                Some((on.fb, place_values(placed), colours))
            }
            _ => None,
        };
        let between = look.middle.filter(|_| middle.is_some()).and_then(|on| {
            let alpha = match on {
                Middle::Video(alpha) => alpha,
                Middle::Slide(buffer, alpha) => {
                    return Some(Sent { fb: fbs[buffer].1?, place: place_of(buffer)?, alpha, colours: None });
                }
            };
            let (fb, place, colours) = match takes {
                true => taken?,
                false => kept.on().map(|kept| (kept.picture.fb, kept.place, kept.colours))?,
            };
            Some(Sent { fb, place, alpha, colours: Some(colours) })
        });
        let above = look.top.and_then(|(buffer, alpha)| {
            let ((fb, see_through), place) = (fbs[buffer], place_of(buffer)?);
            Some(Sent { fb: see_through.filter(|_| look.see_through).unwrap_or(fb), place, alpha, colours: None })
        });
        // The key's planes: the mirrors of the fill's, laid and read as the fill's are, at the
        // same alphas; white where a video is. All white for a fill that is solid all over.
        let mirrored = key.as_ref().map(|key| {
            if key.solid {
                return (Sent { fb: key.white, place: whole, alpha: SOLID, colours: None }, None, None);
            }
            // (White, unscaled, where the video's picture is on the display.)
            let white = |place: [u64; 8], alpha: u16| {
                let place = [0, 0, place[6] << 16, place[7] << 16, place[4], place[5], place[6], place[7]];
                Sent { fb: key.white, place, alpha, colours: None }
            };
            let below_it = match look.bottom.0 {
                Below::Whole(buffer) => {
                    Sent { fb: key.fbs[buffer].0, place: whole, alpha: look.bottom.1, colours: None }
                }
                Below::Video { .. } => white(below.place, look.bottom.1),
            };
            let between_it = between.map(|sent| white(sent.place, sent.alpha));
            let above_it = look.top.map(|(buffer, alpha)| {
                let (fb, see_through) = key.fbs[buffer];
                Sent { fb: see_through.filter(|_| look.see_through).unwrap_or(fb), place: whole, alpha, colours: None }
            });
            (below_it, between_it, above_it)
        });
        let lay = |request: &mut Request, layer: &Layer, crtc: u64, now: Option<Sent>| {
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
        lay(request, bottom, crtc, Some(below));
        if let Some(middle) = middle {
            lay(request, middle, crtc, between);
        }
        if let Some(top) = top {
            lay(request, top, crtc, above);
        }
        if request.is_empty() {
            // Nothing differs (a fade's first steps, too small for an alpha to show): the same
            // buffer is asked for again, so that this step too takes one of the display's
            // refreshes, as a window's does, and whoever steps the fade is not left spinning.
            request.set(bottom.id, bottom.fb, u64::from(below.fb));
        }
        if let (Some(key), Some((below_it, between_it, above_it))) = (key.as_mut(), mirrored) {
            let key_crtc = u64::from(key.crtc);
            let before = request.properties.len();
            lay(request, &key.bottom, key_crtc, Some(below_it));
            if let Some(middle) = &key.middle {
                lay(request, middle, key_crtc, between_it);
            }
            if let Some(top) = &key.top {
                lay(request, top, key_crtc, above_it);
            }
            // The key's output is in every commit, so that it answers each one beside the
            // fill's: the two are counted against each other, and neither is asked for the
            // next commit while it still takes this one.
            if request.properties.len() == before {
                request.set(key.bottom.id, key.bottom.fb, u64::from(below_it.fb));
            }
            // Not made just before a refresh of either output: both take it at the same one.
            if !first && let Some(phase) = key.facts.phase_us {
                let since = vblank_us(&card.0.node, key.pipes.0).map(|fill| now_us() - fill);
                let wait = since.map_or(0, |since| plan::pair_wait_us(since, phase, period, key.blank));
                if wait > 0 {
                    key.facts.waited += 1;
                    std::thread::sleep(Duration::from_micros(wait.unsigned_abs()));
                }
            }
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
        if let (Some(key), Some((below_it, between_it, above_it))) = (key.as_mut(), mirrored) {
            key.bottom.sent = Some(below_it);
            if let Some(middle) = &mut key.middle {
                middle.sent = between_it;
            }
            if let Some(top) = &mut key.top {
                top.sent = above_it;
            }
            (key.owed, key.stamps, key.fill_at) = ([!first; 2], [None; 2], None);
            // Both are lit now, each begun at its own moment: the key's refreshes are brought
            // into step with the fill's before anything more is shown.
            if first {
                steer(&card.0.node, key, period);
            }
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
        match (between.is_some_and(|between| between.colours.is_some()), taken) {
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

/// Makes a commit now and waits for it.
fn commit_now(node: &Node, request: &mut Request, flags: AtomicCommitFlags) -> io::Result<()> {
    drm_ffi::mode::atomic_commit(
        node.as_fd(),
        flags.bits(),
        &mut request.objects,
        &mut request.counts,
        &mut request.properties,
        &mut request.values,
    )
}

/// This moment on the clock the card stamps its refreshes with, in microseconds.
fn now_us() -> i64 {
    nix::time::clock_gettime(nix::time::ClockId::CLOCK_MONOTONIC)
        .map_or(0, |now| now.tv_sec() * 1_000_000 + now.tv_nsec() / 1000)
}

/// When the last refresh of a pipeline was (`pipe`: its place in the card's list), on the
/// card's clock, in microseconds. Asked of the kernel, which answers at once.
fn vblank_us(node: &Node, pipe: u32) -> io::Result<i64> {
    let reply = node.wait_vblank(drm::VblankWaitTarget::Relative(0), drm::VblankWaitFlags::empty(), pipe, 0)?;
    let at = reply.time().ok_or_else(|| other("the display's last refresh has no time".to_owned()))?;
    Ok(at.as_micros() as i64)
}

/// How long after the fill's refreshes the key's are now: the middle of three measurements, a
/// refresh apart (one alone may be off by the blanking's length, as the kernel corrects it).
fn phase_now(node: &Node, pipes: (u32, u32), period: i64) -> io::Result<i64> {
    let mut found = [0; 3];
    for phase in &mut found {
        *phase = plan::phase_us(next_vblank_us(node, pipes.0)?, next_vblank_us(node, pipes.1)?, period);
    }
    found.sort_unstable();
    Ok(found[1])
}

/// When an output's next refresh comes, waited for: the time the kernel stamped it with as it
/// came.
fn next_vblank_us(node: &Node, pipe: u32) -> io::Result<i64> {
    let reply = node.wait_vblank(drm::VblankWaitTarget::Relative(1), drm::VblankWaitFlags::empty(), pipe, 0)?;
    let at = reply.time().ok_or_else(|| other("the display's refresh has no time".to_owned()))?;
    Ok(at.as_micros() as i64)
}

/// Brings the key's refreshes into step with the fill's, once both outputs are lit.
///
/// One modeset for both does not start them together: each pipeline starts when the driver
/// turns it on, one after the other (measured 18 Dec 2026: 4.4 ms apart on a Raspberry Pi 5,
/// 1.3 ms on a Raspberry Pi 4, and anything when one was running already). A video switcher
/// times each of its inputs by itself, so for as long as its own frame begins between the
/// fill's refresh and the key's, it shows the key a picture behind the fill. So the phase is
/// measured, and while it is more than `plan::PHASE_NEAR_US` the key's output is turned off
/// and lit again a set time after one of the fill's refreshes: the phase follows that time one
/// for one, so the second try lands on the fill's refresh, but for a stray one, which is tried
/// again (`plan::steer_next_us`). The fill's
/// output is never touched. What was reached is kept for [`Screen::pair`].
fn steer(node: &Node, key: &mut KeySide, period: i64) {
    let mut request = Request::default();
    let mut tries: Vec<(i64, i64)> = Vec::new();
    let mut delay: Option<i64> = None;
    for again in 0..=plan::PHASE_TRIES {
        let phase = match phase_now(node, key.pipes, period) {
            Ok(phase) => phase,
            Err(e) => {
                key.facts.trouble = Some(format!("the two outputs' refreshes could not be timed ({e})"));
                return;
            }
        };
        (key.facts.phase_us, key.facts.lit_again) = (Some(phase), again);
        if phase.abs() <= plan::PHASE_NEAR_US {
            return;
        }
        if again == plan::PHASE_TRIES {
            key.facts.trouble = Some(format!(
                "the key's output was lit again {again} times and its refreshes are still not within {} µs of the fill's",
                plan::PHASE_NEAR_US
            ));
            return;
        }
        tries.extend(delay.map(|delay| (delay, phase)));
        let next = plan::steer_next_us(&tries, period);
        // Off: the connector's pipeline, its mode, and every plane on it.
        request.clear();
        for &(object, property, _) in &key.setup[..3] {
            request.set(object, property, 0);
        }
        for layer in key.layers() {
            request.set(layer.id, layer.fb, 0);
            request.set(layer.id, layer.crtc, 0);
        }
        if let Err(e) = commit_now(node, &mut request, AtomicCommitFlags::ALLOW_MODESET) {
            key.facts.trouble = Some(format!("the key's output could not be turned off to be lit in step ({e})"));
            return;
        }
        // On again, with what its planes showed, `next` after one of the fill's refreshes.
        request.clear();
        for &(object, property, value) in &key.setup {
            request.set(object, property, value);
        }
        let key_crtc = u64::from(key.crtc);
        for layer in key.layers() {
            let Some(sent) = layer.sent else { continue };
            request.set(layer.id, layer.fb, u64::from(sent.fb));
            request.set(layer.id, layer.crtc, key_crtc);
            if let Some((property, value)) = layer.zpos {
                request.set(layer.id, property, value);
            }
            for (at, property) in layer.place.iter().enumerate() {
                request.set(layer.id, *property, sent.place[at]);
            }
            if let Some(property) = layer.alpha {
                request.set(layer.id, property, u64::from(sent.alpha));
            }
        }
        if let Ok(fill) = vblank_us(node, key.pipes.0) {
            let mut at = fill + next;
            while at < now_us() + 2000 {
                at += period.max(1);
            }
            // (Slept until just before, then waited out: a sleep ends late by tens of µs.)
            loop {
                let left = at - now_us();
                if left <= 0 {
                    break;
                }
                if left > 400 {
                    std::thread::sleep(Duration::from_micros((left - 300).unsigned_abs()));
                } else {
                    std::hint::spin_loop();
                }
            }
        }
        // (Tried twice: the key's output must not stay off.)
        let lit = commit_now(node, &mut request, AtomicCommitFlags::ALLOW_MODESET)
            .or_else(|_| commit_now(node, &mut request, AtomicCommitFlags::ALLOW_MODESET));
        if let Err(e) = lit {
            key.facts.trouble = Some(format!("the key's output could not be lit again ({e})"));
            return;
        }
        delay = Some(next);
    }
}

/// Whether this computer is a Raspberry Pi 4, by what its firmware says it is.
fn is_pi4() -> bool {
    std::fs::read("/proc/device-tree/compatible").is_ok_and(|said| said.windows(7).any(|part| part == b"bcm2711"))
}

/// An output's part of the card, picked for a screen: its pipeline and the planes on it.
struct Side {
    crtc: crtc::Handle,
    bottom: Layer,
    top: Option<Layer>,
    middle: Option<Layer>,
    /// The plane between the two takes a slide too, each pixel with its own alpha.
    middle_slide: bool,
    format: WholeFormat,
    /// The format of the same bytes with each pixel's alpha counted, where the upper plane
    /// takes it and the lower one takes a video's picture.
    with_alpha: Option<DrmFourcc>,
    /// Every other plane on the pipeline now, to go off: its id, FB_ID and CRTC_ID.
    off: Vec<(u32, u32, u32)>,
}

impl Side {
    fn ids(&self) -> impl Iterator<Item = u32> {
        let layers = [self.top.as_ref(), self.middle.as_ref()].into_iter().flatten().map(|layer| layer.id);
        [u32::from(self.crtc), self.bottom.id].into_iter().chain(layers)
    }

    /// What the first commit sets beside the planes (`Flips::setup`).
    fn setup(&self, node: &Node, display: &Display, mode_blob: u64) -> io::Result<Vec<(u32, u32, u64)>> {
        let connector_named = properties(node, display.connector)?;
        let crtc_named = properties(node, self.crtc)?;
        let crtc = u32::from(self.crtc);
        let mut setup = vec![
            (u32::from(display.connector), id_of(&connector_named, "CRTC_ID")?, u64::from(crtc)),
            (crtc, id_of(&crtc_named, "MODE_ID")?, mode_blob),
            (crtc, id_of(&crtc_named, "ACTIVE")?, 1),
        ];
        for &(plane, fb, on) in &self.off {
            setup.extend([(plane, fb, 0), (plane, on, 0)]);
        }
        // (Whoever had the upper planes last may have left them reading alphas another way.)
        for layer in self.middle.iter().chain(&self.top) {
            setup.extend(layer.premultiplied.map(|(property, value)| (layer.id, property, value)));
        }
        Ok(setup)
    }
}

/// Picks a pipeline and planes for a display, of those not `taken`.
fn pick_side(
    node: &Node,
    resources: &drm::control::ResourceHandles,
    taken: &[u32],
    display: &Display,
) -> io::Result<Side> {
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
        // (Busy: one a screen let go a moment ago is free once that screen has gone.)
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::ResourceBusy, format!("no free display pipeline for {}", display.name))
        })?;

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
                between = Some((layer, info.formats().to_vec()));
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
    // A video goes on the lower plane as it is decoded, with the slide over it on the upper
    // one, each pixel with its own alpha: where the planes take those pictures.
    let with_alpha = overlay
        .as_ref()
        .filter(|(_, top_formats, _)| top_formats.contains(&plan::with_alpha(format)) && formats.contains(&plan::NV12))
        .and_then(|_| DrmFourcc::try_from(plan::with_alpha(format)).ok());
    let top = overlay.map(|(top, ..)| top);
    // The plane between the two is used only where it lies between them for certain (each
    // by the place it is given; the lower one may have a fixed place under both), where a
    // video goes on the lower plane at all, and where it reads a video's colours by the
    // same values as the lower plane does.
    let middle = between.filter(|(middle, _)| {
        let lower = bottom.zpos.map(|(_, place)| place).or(bottom_zpos);
        let upper = top.as_ref().and_then(|top| top.zpos).map(|(_, place)| place);
        let place = middle.zpos.map(|(_, place)| place);
        let ordered =
            matches!((lower, place, upper), (Some(lower), Some(place), Some(upper)) if lower < place && place < upper);
        let colours = |layer: &Layer| (layer.encoding.map(|(_, values)| values), layer.range.map(|(_, values)| values));
        ordered && with_alpha.is_some() && colours(middle) == colours(&bottom) && middle.encoding.is_some()
    });
    let middle_slide = middle.as_ref().is_some_and(|(_, formats)| formats.contains(&plan::with_alpha(format)));
    let middle = middle.map(|(middle, _)| middle);
    Ok(Side { crtc, bottom, top, middle, middle_slide, format, with_alpha, off })
}

/// Makes `count` buffers of a size for whole pictures, each a framebuffer, and one with its
/// pixels' alphas counted where `with_alpha` gives the format. None is left when one fails.
fn make_buffers(
    node: &Node,
    size: (u32, u32),
    fourcc: DrmFourcc,
    with_alpha: Option<DrmFourcc>,
    count: usize,
) -> io::Result<Vec<Scanout>> {
    let mut buffers: Vec<Scanout> = Vec::with_capacity(count);
    for _ in 0..count {
        let made = node.create_dumb_buffer(size, fourcc, 32).and_then(|buffer| {
            match node.add_planar_framebuffer(&Whole(&buffer, fourcc), FbCmd2Flags::empty()) {
                Ok(fb) => Ok((buffer, fb)),
                Err(e) => {
                    let _ = node.destroy_dumb_buffer(buffer);
                    Err(e)
                }
            }
        });
        match made {
            Ok((buffer, fb)) => {
                let see_through = with_alpha
                    .and_then(|fourcc| node.add_planar_framebuffer(&Whole(&buffer, fourcc), FbCmd2Flags::empty()).ok());
                buffers.push(Scanout { buffer, fb, see_through, holds: None });
            }
            Err(e) => {
                release(node, &mut buffers);
                return Err(e);
            }
        }
    }
    Ok(buffers)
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
    /// Whether the plane between the two takes a slide ([`Screen::show_apart`]).
    middle_slide: bool,
    /// Whether a slide on more planes than one was measured at this display's clock ([`plan::slides_apart`]).
    measured: bool,
    bottom_alpha: bool,
    encodings: Option<[Option<u64>; 3]>,
    ranges: Option<[Option<u64>; 2]>,
    mode_blob: u64,
    /// How long one refresh of the display lasts.
    period: Duration,
    /// For a fill whose key leaves beside it ([`Screen::open_pair`]): a mirror for each of
    /// `buffers`, a buffer that is white all over, and the key's pipeline and planes by id.
    mirrors: Vec<Scanout>,
    white: Vec<Scanout>,
    key_ids: Vec<u32>,
    /// See [`Screen::set_key_solid`].
    key_solid: bool,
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
        Screen::open_with(card, display, None)
    }

    /// As [`Screen::open`], for a screen on `fill` whose key leaves on `key` beside it: the
    /// second output is lit in the same modeset, at the fill's mode, and every commit from then
    /// on sets both, so the fill and its key change at the same refresh. The key's output shows
    /// the mirrors of the fill's planes (`plan::mirror_rows`), or white all over for a fill
    /// that is solid ([`Screen::set_key_solid`]). Their refreshes are brought into step as
    /// they are lit ([`Screen::pair`] says how near). An error, with nothing taken, when the
    /// two displays are not driven at one mode or the card has no planes for both.
    pub fn open_pair(card: &Card, fill: &Display, key: &Display) -> io::Result<Screen> {
        Screen::open_with(card, fill, Some(key))
    }

    fn open_with(card: &Card, display: &Display, key: Option<&Display>) -> io::Result<Screen> {
        let node = &card.0.node;
        let resources = node.resource_handles()?;
        let mut taken = card.0.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let mut fill = pick_side(node, &resources, &taken, display)?;
        let mut planes = 3;
        let mut beside = None;
        if let Some(key) = key {
            let same = |a: &Mode, b: &Mode| {
                (a.clock(), a.size(), a.hsync(), a.vsync()) == (b.clock(), b.size(), b.hsync(), b.vsync())
                    && a.flags().contains(ModeFlags::INTERLACE) == b.flags().contains(ModeFlags::INTERLACE)
            };
            if !same(&display.mode, &key.mode) {
                return Err(other(format!(
                    "{} is driven at {} and {} at {}: a key leaves at its fill's format",
                    display.name,
                    display.mode_words(),
                    key.name,
                    key.mode_words()
                )));
            }
            let mut with = taken.clone();
            with.extend(fill.ids());
            let mut side = pick_side(node, &resources, &with, key)?;
            if side.format != fill.format {
                return Err(other(format!("the planes of {} and {} take different pictures", display.name, key.name)));
            }
            // Both outputs are given the same planes, and no more than the computer delivers
            // with both lit.
            planes = plan::pair_planes(is_pi4(), display.clock);
            let top = planes >= 3 && fill.top.is_some() && side.top.is_some();
            let alpha = top && fill.with_alpha.is_some() && side.with_alpha.is_some();
            let middle = alpha && fill.middle.is_some() && side.middle.is_some();
            let lower_alpha = fill.bottom.alpha.is_some() && side.bottom.alpha.is_some();
            for each in [&mut fill, &mut side] {
                if !top {
                    each.top = None;
                }
                if !alpha {
                    each.with_alpha = None;
                }
                if !middle {
                    each.middle = None;
                }
                if !lower_alpha {
                    each.bottom.alpha = None;
                }
            }
            planes = 1 + usize::from(top) + usize::from(middle);
            beside = Some((side, key));
        }
        let Side { format, with_alpha, .. } = fill;
        let fourcc = DrmFourcc::try_from(format.fourcc).map_err(|e| other(e.to_string()))?;

        let size = (display.w, display.h);
        let trouble = |e: io::Error, count: usize| {
            other(format!(
                "the display's picture memory could not be made for {} ({count} buffers of {} x {}): {e}",
                display.name, size.0, size.1
            ))
        };
        let mut buffers = make_buffers(node, size, fourcc, with_alpha, BUFFERS).map_err(|e| trouble(e, BUFFERS))?;
        // The key's: a mirror for each buffer, and one that is white all over.
        let (mut mirrors, mut white) = (Vec::new(), Vec::new());
        let made = (|| {
            if beside.is_some() {
                mirrors = make_buffers(node, size, fourcc, with_alpha, BUFFERS)?;
                white = make_buffers(node, size, fourcc, None, 1)?;
                for scanout in &mut white {
                    node.map_dumb_buffer(&mut scanout.buffer)?.fill(u8::MAX);
                }
            }
            let property::Value::Blob(blob) = node.create_property_blob(&display.mode)? else {
                return Err(other("the mode could not be handed to the driver".to_owned()));
            };
            let setup = fill.setup(node, display, blob).and_then(|setup| {
                let beside = beside.as_ref().map(|(side, key)| side.setup(node, key, blob)).transpose()?;
                Ok((setup, beside))
            });
            match setup {
                Ok((setup, beside)) => Ok((blob, setup, beside)),
                Err(e) => {
                    let _ = node.destroy_property_blob(blob);
                    Err(e)
                }
            }
        })();
        let (mode_blob, setup, key_setup) = match made {
            Ok(made) => made,
            Err(e) => {
                release(node, &mut buffers);
                release(node, &mut mirrors);
                release(node, &mut white);
                return Err(trouble(e, BUFFERS * 2 + 1));
            }
        };

        let pipe = |crtc: crtc::Handle| resources.crtcs().iter().position(|has| *has == crtc).unwrap_or(0) as u32;
        let fbs_of = |buffers: &[Scanout]| -> Vec<(u32, Option<u32>)> {
            buffers.iter().map(|scanout| (scanout.fb.into(), scanout.see_through.map(u32::from))).collect()
        };
        taken.extend(fill.ids());
        let mut key_ids = Vec::new();
        let key = beside.zip(key_setup).map(|((side, _), setup)| {
            key_ids = side.ids().collect();
            taken.extend(side.ids());
            KeySide {
                crtc: side.crtc.into(),
                pipes: (pipe(fill.crtc), pipe(side.crtc)),
                blank: facts_of(&display.mode).blank_us(),
                bottom: side.bottom,
                middle: side.middle,
                top: side.top,
                fbs: fbs_of(&mirrors),
                white: white.first().map_or(0, |scanout| scanout.fb.into()),
                setup,
                solid: false,
                owed: [false; 2],
                stamps: [None; 2],
                fill_at: None,
                facts: PairFacts { planes, ..PairFacts::default() },
            }
        });
        drop(taken);
        let Side { crtc, bottom, top, middle, middle_slide, .. } = fill;
        let measured = plan::slides_apart(is_pi4(), display.clock);
        let middle_slide = middle_slide && measured;
        let (has_top, has_middle, bottom_alpha) = (top.is_some(), middle.is_some(), bottom.alpha.is_some());
        let (encodings, ranges) = (bottom.encoding.map(|(_, values)| values), bottom.range.map(|(_, values)| values));
        let fbs = fbs_of(&buffers);
        let period = display.period();
        let key_crtc = key.as_ref().map(|key| key.crtc);
        let stage = Arc::new(Stage {
            state: Mutex::new(Flips {
                crtc: crtc.into(),
                pipe: pipe(crtc),
                size,
                period,
                key,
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
                reached_last: false,
                came: None,
                wanted: None,
                posted: 0,
                taken: 0,
                refused: None,
                refuse_next: false,
                asked_flips: plan::AskedFlips::default(),
                on_plane: None,
                leaving: None,
                kept: plan::Between::default(),
                fresh: false,
                waiting: plan::Waiting::default(),
                pass_over: None,
                crowded: false,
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
        // (The key's pipeline answers to the same stage: `Card::heard`.)
        stages.extend(key_crtc.map(|crtc| (crtc, Arc::downgrade(&stage))));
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
            middle_slide,
            measured,
            bottom_alpha,
            encodings,
            ranges,
            mode_blob,
            period,
            mirrors,
            white,
            key_ids,
            key_solid: false,
        })
    }

    /// How long from now until a look asked for now ([`Screen::show`], [`Screen::blend`]) is
    /// on the display, at the soonest: at the display's next refresh, or the one after while a
    /// commit is on its way (`plan::lands_in_us`). The last refresh is the one the last commit
    /// reached the display at, while that is fresh; else the kernel is asked, which answers at
    /// once. `None` before the first picture, and where the kernel can't say.
    pub fn lands_in(&self) -> Option<Duration> {
        let state = self.stage.lock();
        state.shown?;
        let in_flight = state.in_flight.is_some() || state.wanted.is_some();
        let fresh = state.flipped_at.map(|at| at.elapsed()).filter(|since| *since < state.period * 4);
        let since = match fresh {
            Some(since) => since.as_micros() as i64,
            None => now_us() - vblank_us(&self.card.0.node, state.pipe).ok()?,
        };
        let lands = plan::lands_in_us(since, state.period.as_micros() as i64, in_flight);
        Some(Duration::from_micros(lands.unsigned_abs()))
    }

    /// How the fill and its key leave together, for a screen opened with its key
    /// ([`Screen::open_pair`]); `None` for any other.
    pub fn pair(&self) -> Option<PairFacts> {
        self.stage.lock().key.as_ref().map(|key| key.facts.clone())
    }

    /// Says whether the fill is solid all over (it is not see-through), for a screen opened
    /// with its key: its key is then white all over, whatever is shown; else the key shows the
    /// mirrors of what the fill shows. The next picture shown is the first shown so.
    pub fn set_key_solid(&mut self, solid: bool) {
        if self.mirrors.is_empty() || self.key_solid == solid {
            return;
        }
        self.key_solid = solid;
        // (No mirror was made of the pictures the buffers hold while the key was white: each
        // is copied in again when it is next shown.)
        for scanout in &mut self.buffers {
            scanout.holds = None;
        }
        if let Some(key) = &mut self.stage.lock().key {
            key.solid = solid;
        }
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

    /// How many looks this screen has been asked for ([`Screen::show`] and the others): the
    /// number of the last one, by which [`Screen::asked_shown`] knows it.
    pub fn asked(&self) -> u64 {
        self.stage.lock().posted
    }

    /// When the commit of the look asked for as number `asked` ([`Screen::asked`]) was made,
    /// and when the look was on the display, by the display's own stamp of the refresh that
    /// showed it. `None` until it is, and for a look no commit took (the first, which sets the
    /// mode, too), one the display never answered, or one of more than the last few asked for
    /// (`plan::ASKED_KEPT`).
    pub fn asked_shown(&self, asked: u64) -> Option<(Instant, Instant)> {
        self.stage.lock().asked_flips.shown(asked)
    }

    /// When each of a video's pictures reached the display, since this was last asked (the
    /// last few hundred at most): for the sound to be timed by.
    pub fn take_reached(&self) -> Vec<Reached> {
        self.stage.lock().reached.drain(..).collect()
    }

    /// How long one refresh of the display lasts.
    pub fn period(&self) -> Duration {
        self.period
    }

    /// The display shows the video `feed` a refresh after its sound (`plan::Lead`): the next
    /// picture its player puts out is passed over, and the one after it is shown by the
    /// refresh that would have shown this one.
    pub fn pass_over(&self, feed: u64) {
        self.stage.lock().pass_over = Some(feed);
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

    /// Testing aid: the display refuses the next look asked for, as the kernel does when it has
    /// no memory for it.
    pub fn refuse_next(&self) {
        self.stage.lock().refuse_next = true;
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
        // The very whole picture the display shows, or is about to: asked for again (a whole
        // drawing of the screens draws each of them, changed or not), its commit took the
        // display's next refresh, and a new picture asked for within that refresh waited for
        // it and was shown a refresh later.
        let whole = matches!(look.bottom.0, Below::Whole(_)) && look.middle.is_none() && picture.is_none();
        let reached = state.reached_last;
        if plan::shown_already(
            state.shown == Some(look),
            whole,
            state.wanted.is_some(),
            state.in_flight.is_some(),
            reached,
        ) {
            return Ok(());
        }
        state.posted += 1;
        let mine = state.posted;
        state.wanted = Some((look, picture));
        let wait = plan::flip_wait(self.period);
        let until = Instant::now() + 2 * wait;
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
            // (A look that waits for a video's picture is committed without it by this thread,
            // when none came.)
            let held = state.wanted.as_ref().and_then(|(look, _)| state.look_waits(look));
            let wait = left.min(wait).min(held.unwrap_or(wait));
            state = self.stage.changed.wait_timeout(state, wait).unwrap_or_else(PoisonError::into_inner).0;
        }
        self.stage.changed.notify_all();
        state.refused.take().map_or(Ok(()), Err)
    }

    /// A buffer that can be filled now: one the display neither shows nor is about to, not
    /// `beside` (the other pictures of the same step), and not one that is `kept` where another
    /// is free. Waits for the commit in flight to reach the display when there is none.
    fn free_buffer(&self, beside: &[usize], kept: impl Fn(usize) -> bool) -> io::Result<usize> {
        let mut state = self.stage.lock();
        let wait = plan::flip_wait(self.period);
        let until = Instant::now() + 2 * wait;
        loop {
            state.give_up_if_late(&self.card);
            let looks = [state.shown.as_ref(), state.on_glass.as_ref(), state.wanted.as_ref().map(|(look, _)| look)];
            let busy = |at: usize| looks.iter().flatten().any(|look| look.has(at));
            let free =
                (0..self.buffers.len()).filter(|&at| !busy(at) && !beside.contains(&at)).min_by_key(|&at| kept(at));
            if let Some(at) = free {
                return Ok(at);
            }
            let left = until.saturating_duration_since(Instant::now());
            // (No wait brings one: this step is refused, and what is painted then takes one buffer.)
            let last = |at: usize| state.newest().is_some_and(|look| look.has(at));
            if !plan::comes_free(self.buffers.len(), last, beside) {
                return Err(other("no display buffer can come free".to_owned()));
            }
            if left.is_zero() {
                // (None has come free: the display is still taking what it was given, as in `post`.)
                return Err(io::Error::from_raw_os_error(16));
            }
            state = self.stage.changed.wait_timeout(state, left.min(wait)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Shows one whole picture. An error when the display would not take it: it shows what it
    /// did.
    pub fn show(&mut self, picture: Pixels<'_>) -> io::Result<()> {
        let at = self.buffer_with(picture, &[])?;
        self.post(
            Look { bottom: (Below::Whole(at), SOLID), middle: None, top: None, see_through: false, moved: None },
            None,
        )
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
        let lower = self.buffer_with(from, &[])?;
        let upper = self.buffer_with(to, &[lower])?;
        let look = Look {
            bottom: (Below::Whole(lower), alphas.from),
            middle: None,
            top: Some((upper, alphas.to)),
            see_through: false,
            moved: None,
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
        let at = self.buffer_with(slide, &[])?;
        let video_alpha = if self.fades_video() { video_alpha } else { SOLID };
        let middle = kept.filter(|_| self.has_middle).map(Middle::Video);
        let look =
            Look { bottom: (bottom, video_alpha), middle, top: Some((at, SOLID)), see_through: true, moved: None };
        self.post(look, Some(picture))
    }

    /// Whether a slide over a video can be shown on two planes ([`Screen::show_apart`]): there is a
    /// plane between the video's and the upper one that takes a slide, and no key leaves beside the
    /// screen (its mirror of a slide there is not made).
    pub fn shows_apart(&self) -> bool {
        self.middle_slide && self.has_middle && self.key_ids.is_empty()
    }

    /// Shows a slide over a video's picture on two planes: `slide` without one of its objects, and
    /// above it `object` at `alpha`, which adds that object by as much (`plan::laid_over` makes it
    /// from the slide without the object and the slide with it). A step that differs from the one
    /// before in its alpha copies nothing and mixes nothing. Ask [`Screen::shows_apart`] first.
    pub fn show_apart(
        &mut self,
        video: Video<'_>,
        slide: Pixels<'_>,
        object: Pixels<'_>,
        alpha: u16,
        video_alpha: u16,
    ) -> io::Result<()> {
        let (bottom, picture) = self.video_below(&video)?;
        let between = self.buffer_with(slide, &[])?;
        let at = self.buffer_with(object, &[between])?;
        let video_alpha = if self.fades_video() { video_alpha } else { SOLID };
        let middle = Some(Middle::Slide(between, SOLID));
        let look =
            Look { bottom: (bottom, video_alpha), middle, top: Some((at, alpha)), see_through: true, moved: None };
        self.post(look, Some(picture))
    }

    /// Whether an object that moves can be shown on a plane of its own ([`Screen::show_moved`]), with
    /// a picture `above` it, or over a video. (No display is asked for both.)
    pub fn shows_moved(&self, above: bool, over_video: bool) -> bool {
        self.has_top
            && self.key_ids.is_empty()
            && self.buffers.iter().all(|buffer| buffer.see_through.is_some())
            && plan::shows_moved(above, over_video, self.measured, self.shows_apart())
    }

    /// How the first step of an object that moves goes to the display now ([`plan::first_step`]), when it
    /// needs so many pictures, and `one` can stand for them.
    pub fn first_step(&self, needs: usize, one: bool) -> plan::FirstStep {
        let mut state = self.stage.lock();
        state.give_up_if_late(&self.card);
        let free = |looks: &[Option<&Look>]| {
            (0..self.buffers.len()).filter(|&at| !looks.iter().flatten().any(|look| look.has(at))).count()
        };
        let newest = state.newest();
        plan::first_step(free(&[state.on_glass.as_ref(), state.shown.as_ref(), newest]), free(&[newest]), needs, one)
    }

    /// Shows an object on a plane of its own, over the slide without it ([`Moved`]) and, with
    /// `video`, that slide over a video's picture at the alpha beside it. A step that differs from
    /// the one before in where the object is and how solid copies nothing. Ask
    /// [`Screen::shows_moved`] first.
    pub fn show_moved(&mut self, video: Option<(Video<'_>, u16)>, moved: Moved<'_>) -> io::Result<()> {
        let slide = self.buffer_with(moved.slide, &[])?;
        let object = self.buffer_with(moved.object, &[slide])?;
        let above = moved.above.map(|above| self.buffer_with(above, &[slide, object])).transpose()?;
        let (bottom, picture) = match video {
            Some((video, alpha)) => {
                let (bottom, picture) = self.video_below(&video)?;
                ((bottom, if self.fades_video() { alpha } else { SOLID }), Some(picture))
            }
            None => ((Below::Whole(slide), SOLID), None),
        };
        let (middle, top) = match above {
            Some(above) => (Some(Middle::Slide(object, moved.alpha)), (above, SOLID)),
            None => (picture.is_some().then_some(Middle::Slide(slide, SOLID)), (object, moved.alpha)),
        };
        let look = Look { bottom, middle, top: Some(top), see_through: true, moved: Some((object, moved.by)) };
        self.post(look, picture)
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
        let middle = kept.filter(|_| self.has_middle).map(Middle::Video);
        let look =
            Look { bottom: (bottom, video_alpha), middle, top: Some((at, SOLID)), see_through: true, moved: None };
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
        let look = Look {
            bottom: (bottom, video_alpha),
            middle: None,
            top: Some((at, SOLID)),
            see_through: true,
            moved: None,
        };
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
        let at = self.free_buffer(&[], |at| self.buffers[at].has(&from) || self.buffers[at].has(&to))?;
        let scanout = &mut self.buffers[at];
        scanout.holds = None;
        let pitch = scanout.buffer.pitch() as usize;
        let mut map = self.card.0.node.map_dumb_buffer(&mut scanout.buffer)?;
        plan::mix_rows(from.bytes, to.bytes, &mut map, plan::Rows { w, h, pitch, swap: self.format.swap }, mix);
        drop(map);
        // The key's mirror of the mix, from the two slides (`plan::mirror_mix_rows` says why
        // not from the mix itself).
        if !self.key_solid
            && let Some(mirror) = self.mirrors.get_mut(at)
        {
            let mirror_pitch = mirror.buffer.pitch() as usize;
            let mut into = self.card.0.node.map_dumb_buffer(&mut mirror.buffer)?;
            plan::mirror_mix_rows(from.bytes, to.bytes, &mut into, w, h, mirror_pitch, mix);
        }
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
    /// the display nor `beside` (the other pictures of the same step), filled with it now.
    fn buffer_with(&mut self, picture: Pixels<'_>, beside: &[usize]) -> io::Result<usize> {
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
        // The key's mirror of it, made at the same moment: the one extra copy a key costs.
        if !self.key_solid
            && let Some(mirror) = self.mirrors.get_mut(at)
        {
            let pitch = mirror.buffer.pitch() as usize;
            let mut into = self.card.0.node.map_dumb_buffer(&mut mirror.buffer)?;
            plan::mirror_rows(picture.bytes, w * 4, &mut into, w, h, pitch);
        }
        self.buffers[at].holds = Some(Arc::downgrade(picture.held));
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
        let now = Instant::now();
        let before = state.came.filter(|_| state.waiting.is_of(Some(feed)));
        let nth = before.map_or(1, |(_, nth, _)| nth.saturating_add(1));
        let apart = before.filter(|_| nth > 2).map(|(at, ..)| now.saturating_duration_since(at));
        state.came = Some((now, nth, apart));
        let Flips { waiting, wanted, shown, pass_over, crowded, .. } = &mut *state;
        let look = wanted.as_ref().map(|(look, _)| look).or(shown.as_ref());
        // (A picture of another size than the look places is left to the screens' thread,
        // which places it anew.)
        let follows = |feed: u64| matches!(look, Some(Look { bottom: (Below::Video { feed: Some(follows), size: placed, .. }, _), .. }) if *follows == feed && *placed == size);
        let followed = follows(feed);
        // (One asked to be passed over, of the video shown: another video's picture ends the
        // asking.)
        let passed_over = match pass_over.take() {
            Some(asked) if asked == feed && followed => 1,
            _ => {
                let passed_over = waiting.put(picture, feed, follows, WAITING);
                *crowded |= passed_over > 0;
                passed_over
            }
        };
        state.video_missed += passed_over as u64;
        state.give_up_if_late(&card);
        state.pump(&card);
        Some(followed)
    }
}

impl VideoTap {
    /// Whether the screen's display has a picture of the video `feed` on its plane (one that
    /// reached it); and with that, when the display's last refresh was and how long one
    /// lasts, unless that refresh is too long ago to say the next ones from. For the video's
    /// sound, which starts with a refresh.
    ///
    /// The sound card's thread asks it, and never waits: `Pending` while another thread is busy
    /// with the screen (it hands the display a picture, say), to be asked again.
    pub fn shown(&self, feed: u64) -> Poll<Option<Option<(Instant, Duration)>>> {
        let Some(stage) = self.stage.upgrade() else { return Poll::Ready(None) };
        let Some(state) = stage.try_lock() else { return Poll::Pending };
        let on_plane = state.on_plane.as_ref().is_some_and(|picture| picture.feed == Some(feed));
        if !on_plane || (state.fresh && state.in_flight.is_some()) {
            return Poll::Ready(None);
        }
        let refresh = state.flipped_at.filter(|at| at.elapsed() <= REFRESH_KNOWN);
        Poll::Ready(Some(refresh.map(|at| (at, state.period))))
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
            let Flips { request, setup, bottom, middle, top, key, .. } = &mut *state;
            request.clear();
            // The connector's CRTC, the CRTC's mode and that it is on: all let go, the key's
            // output with the fill's.
            for &(object, property, _) in setup[..3].iter().chain(key.iter().flat_map(|key| &key.setup[..3])) {
                request.set(object, property, 0);
            }
            let fills = std::iter::once(&*bottom).chain(middle.as_ref()).chain(top.as_ref());
            for layer in fills.chain(key.iter().flat_map(KeySide::layers)) {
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
        release(node, &mut self.mirrors);
        release(node, &mut self.white);
        self.card.chip_sweep();
        let _ = node.destroy_property_blob(self.mode_blob);
        let mut taken = self.card.0.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let mine = {
            let state = self.stage.lock();
            let id = |layer: &Option<Layer>| layer.as_ref().map_or(0, |layer| layer.id);
            [u32::from(self.crtc), state.bottom.id, id(&state.middle), id(&state.top)]
        };
        taken.retain(|id| !mine.contains(id) && !self.key_ids.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen with nothing on its planes, on no card.
    fn stage() -> Arc<Stage> {
        let bottom = Layer {
            id: 0,
            fb: 0,
            crtc: 0,
            place: [0; 8],
            alpha: None,
            zpos: None,
            encoding: None,
            range: None,
            premultiplied: None,
            sent: None,
        };
        let flips = Flips {
            crtc: 0,
            pipe: 0,
            size: (1920, 1080),
            period: Duration::from_micros(16_667),
            key: None,
            bottom,
            middle: None,
            top: None,
            fbs: Vec::new(),
            setup: Vec::new(),
            request: Request::default(),
            shown: None,
            on_glass: None,
            in_flight: None,
            flips: 0,
            flipped_at: None,
            reached_last: false,
            came: None,
            wanted: None,
            posted: 0,
            taken: 0,
            refused: None,
            refuse_next: false,
            asked_flips: plan::AskedFlips::default(),
            on_plane: None,
            leaving: None,
            kept: plan::Between::default(),
            fresh: false,
            waiting: plan::Waiting::default(),
            pass_over: None,
            crowded: false,
            video_fbs: Vec::new(),
            video_error: None,
            reached: VecDeque::new(),
            video_reached: 0,
            video_missed: 0,
            held_up: [0; 4],
        };
        Arc::new(Stage { state: Mutex::new(flips), changed: Condvar::new() })
    }

    /// The sound card's thread asks whether a display has a video's picture on it, while another
    /// thread hands that display a picture: it is told to ask again, at once.
    #[test]
    fn whoever_asks_what_a_busy_screen_shows_never_waits_for_it() {
        let stage = stage();
        let flipped = Instant::now();
        {
            let mut state = stage.lock();
            let hold = Hold::new(&Arc::new(Shown::new(1)), 0);
            state.on_plane = Some(Pic { fb: 1, size: (1920, 1080), hold, feed: Some(7), due: None, live: false });
            state.flipped_at = Some(flipped);
        }
        let tap = VideoTap { card: Weak::new(), stage: Arc::downgrade(&stage) };
        let (has_it, taken) = std::sync::mpsc::channel();
        let (let_go, may_go) = std::sync::mpsc::channel::<()>();
        let (stage, over) = (&stage, &std::sync::atomic::AtomicBool::new(false));
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let state = stage.lock();
                has_it.send(()).unwrap();
                // (Not for ever, so that one that waits for it fails and doesn't hang.)
                let _ = may_go.recv_timeout(Duration::from_secs(2));
                over.store(true, std::sync::atomic::Ordering::SeqCst);
                drop(state);
            });
            taken.recv().unwrap();
            let told = tap.shown(7);
            assert!(!over.load(std::sync::atomic::Ordering::SeqCst), "it waited until the screen was free");
            assert_eq!(told, Poll::Pending);
            drop(let_go);
        });
        assert_eq!(tap.shown(7), Poll::Ready(Some(Some((flipped, Duration::from_micros(16_667))))));
        assert_eq!(tap.shown(8), Poll::Ready(None), "another video's");
    }

    /// A step writes into a buffer the display doesn't read: none of a look's three planes'.
    #[test]
    fn a_look_has_the_buffers_of_all_its_planes() {
        let look = |bottom, middle, top| Look { bottom: (bottom, SOLID), middle, top, see_through: true, moved: None };
        let video = Below::Video {
            placed: Placed { source: [0; 4], onto: [0; 4] },
            colours: (0, 0),
            feed: None,
            size: (1920, 1080),
        };
        let has = |look: Look| (0..4).filter(|&at| look.has(at)).collect::<Vec<_>>();
        assert_eq!(has(look(video, Some(Middle::Slide(2, SOLID)), Some((1, 7)))), [1, 2]);
        // (A video's picture between the planes is in no buffer of the screen's.)
        assert_eq!(has(look(video, Some(Middle::Video(2)), Some((1, 7)))), [1]);
        assert_eq!(has(look(Below::Whole(0), None, Some((3, 7)))), [0, 3]);
        assert_eq!(has(look(Below::Whole(0), Some(Middle::Slide(1, 9)), Some((3, 7)))), [0, 1, 3]);
    }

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
