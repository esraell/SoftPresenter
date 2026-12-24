//! Pictures from a camera or a capture card on this computer, as they come: the lowest delay a
//! live picture can have, with nothing sent over a network on the way.
//!
//! The system's own capture framework does the work: Media Foundation on Windows, AVFoundation
//! on a Mac. On Linux nothing is listed yet. Each device being received has a thread of its
//! own, which also waits for a device that isn't there (unplugged, or not plugged in yet) and
//! opens it by itself when it comes; a device another program holds, or one the person hasn't
//! allowed, is tried again the same way, and says which it is meanwhile.
//!
//! # A camera can see a room
//!
//! So a test never opens one by accident. In a test copy (one with a data folder of its own,
//! `SOFTPRESENTER_DATA`) and in a quiet run (`SOFTPRESENTER_QUIET`), no device of this computer
//! is listed or opened unless the test copy's `SOFTPRESENTER_CAPTURE_ALLOW` names it exactly
//! (names apart by `|`). `SOFTPRESENTER_PRETEND_CAPTURE` lists made-up devices instead, which
//! send a moving pattern (see [`pretend`]).

mod convert;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac;
pub mod pretend;
#[cfg(test)]
#[path = "../../sp-app/src/test_folder.rs"]
mod test_folder;
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub use convert::{Matrix, Pixels, to_rgba};
#[cfg(target_os = "macos")]
pub use mac::Surface;
#[cfg(windows)]
pub use windows::log_errors_with;

/// How a device is connected to this computer, as far as the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Over USB: a camera, or a capture device with a camera or a mixer plugged into it.
    Usb,
    /// A card inside the computer, or in a box on Thunderbolt.
    Card,
    /// The computer's own camera.
    BuiltIn,
    /// Anything else: another program's camera, a phone used as one.
    Other,
}

/// A capture device found on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// What the system knows it by. For a USB device this may change with the socket it is
    /// plugged into (see [`resolve`]).
    pub id: String,
    /// Its name, as the system gives it: "USB Capture HDMI".
    pub name: String,
    pub how: How,
    /// The system ties a sound input to this device's picture (the same physical device).
    pub sound: bool,
}

/// Why a device that is there gives no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Another program holds it.
    InUse,
    /// The person, or the computer's settings, doesn't let this app use cameras.
    Refused,
    /// Whoever manages this computer doesn't let this app use cameras, and the person at it
    /// can't change that.
    Restricted,
    /// The system is asking the person now whether this app may use cameras.
    NotAnswered,
    /// Windows couldn't find the device's details.
    DetailsNotFound,
    /// The device disappeared before it could be opened.
    MissingDevice,
    /// The device doesn't offer pictures the app can read.
    UnsupportedFormat,
    /// This copy has no system support for opening the device.
    Unavailable,
    /// This Windows came without Media Foundation, which every camera and capture card is read
    /// through (an "N" edition without the Media Feature Pack).
    NoMediaFoundation,
    /// Windows' own error text and code.
    Windows(String),
    /// Another system's diagnostic, for the log.
    Other(String),
}

/// Whether this app may use this computer's cameras, as far as is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    /// The system doesn't say (Linux), or nobody has looked.
    #[default]
    Unknown,
    /// The person hasn't been asked yet.
    NotAsked,
    /// The system is asking the person now.
    Asking,
    Allowed,
    /// Refused, by the person or in the computer's settings, where they can change it.
    Refused,
    /// Refused by whoever manages the computer: the person can't change it.
    Restricted,
}

impl Access {
    /// The person has to do something before a camera gives a picture, or can't.
    pub fn blocked(self) -> bool {
        matches!(self, Access::Refused | Access::Restricted)
    }

    /// Why a device can't be opened, where this is why.
    pub fn problem(self) -> Option<Problem> {
        match self {
            Access::Refused => Some(Problem::Refused),
            Access::Restricted => Some(Problem::Restricted),
            Access::Asking | Access::NotAsked => Some(Problem::NotAnswered),
            Access::Unknown | Access::Allowed => None,
        }
    }
}

/// What an [`Incoming`] is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Looking for the device.
    Starting,
    /// The device isn't on this computer now: unplugged, or not plugged in yet.
    NotConnected,
    /// The device is open and no picture has come from it yet.
    Open,
    /// Pictures are coming.
    Receiving,
    /// The device is there and can't be used; it is tried again by itself.
    Failed(Problem),
}

/// One of the formats a device offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    /// Pictures a second, as a fraction.
    pub rate: (u32, u32),
    /// Its pixels come as they are (not as JPEG pictures or a video stream to decode).
    pub uncompressed: bool,
}

/// Which of a device's formats to ask it for: the largest picture the screens can use (1080
/// rows; a larger one only if it has nothing else), then the smoothest (50 a second or more,
/// else 24 or more), then an uncompressed format over a compressed one where it offers both,
/// then the most pictures a second.
pub fn choose(formats: &[Format]) -> Option<usize> {
    let per_second = |format: &Format| f64::from(format.rate.0) / f64::from(format.rate.1.max(1));
    let score = |format: &Format| {
        let fits = format.width <= 1920 && format.height <= 1080;
        let area = u64::from(format.width) * u64::from(format.height);
        let size = if fits { area as i64 } else { -(area as i64) };
        let rate = per_second(format);
        let smooth = if rate >= 49.0 {
            2
        } else if rate >= 23.0 {
            1
        } else {
            0
        };
        (fits, size, smooth, format.uncompressed, (rate.min(60.0) * 1000.0) as i64)
    };
    (0..formats.len())
        .filter(|at| formats[*at].width > 0 && formats[*at].height > 0)
        .max_by_key(|at| score(&formats[*at]))
}

/// A picture as its device gives it, borrowed for one call of a receiver's `on_video`.
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels<'a>,
    pub matrix: Matrix,
    pub full_range: bool,
    /// Why a device on macOS is using an alternative to the IOSurface path.
    pub fallback: Option<&'static str>,
    /// Pictures a second, as the device says, as a fraction.
    pub rate: Option<(u32, u32)>,
    /// When this program was handed the picture.
    pub arrived: Instant,
    /// How long before that the device's driver says it took the picture; `None` when it
    /// doesn't say.
    pub age: Option<Duration>,
    /// The device's name for its pixels: `YUY2`, `NV12`, `MJPG` (decoded by the system).
    pub format: &'static str,
}

impl Picture<'_> {
    /// The picture as rows of red, green, blue and a full fourth byte.
    pub fn rgba(&self) -> Option<Vec<u8>> {
        convert::rgba(self.pixels, self.width, self.height, self.matrix, self.full_range)
    }
}

/// What reading an open device brought.
pub(crate) enum Read {
    /// A picture came, and was handed on.
    Picture,
    /// Nothing came this time.
    Nothing,
    /// The device has gone: unplugged, or closed under us.
    Gone,
    Failed(Problem),
}

/// Lets a read that is waiting go, from another thread.
pub(crate) type Stopper = Box<dyn Fn() + Send + Sync>;

/// A device open for reading, on the thread that opened it.
pub(crate) trait Source {
    /// Waits for the next picture (never much longer than a second without one, unless only its
    /// stopper can end the wait) and hands it to `on`.
    fn read(&mut self, on: &mut dyn FnMut(&Picture<'_>)) -> Read;
    fn stopper(&self) -> Stopper;
}

/// A computer's capture devices: the system's, or made-up ones.
pub(crate) trait System: Send + Sync + 'static {
    /// Why no device can be found on this computer at all, where something of the system's is
    /// missing: said of a device not found, which else would only be "not connected".
    fn lacks(&self) -> Option<Problem> {
        None
    }
    /// Whether the app may use cameras, asking the person nothing. Where only opening a camera
    /// tells (Windows), one is opened for a moment if `try_one`, and nothing is known otherwise.
    fn access(&self, _try_one: bool) -> Access {
        Access::Unknown
    }
    /// Has the system ask the person, where it hasn't yet: once, ever. ([`answered`] once they have.)
    fn ask(&self) {}
    fn devices(&self) -> Vec<Device>;
    fn open(&self, device: &Device) -> Result<Box<dyn Source>, Problem>;
}

/// A testing switch's value (`SOFTPRESENTER_…`), honoured only in a test copy: one started with
/// a data folder of its own (`SOFTPRESENTER_DATA`), so a switch left set on a church's computer
/// does nothing there (sp-app's `testing_aids` lists them all).
pub(crate) fn testing_aid(name: &str) -> Option<String> {
    if test_copy() { std::env::var(name).ok() } else { None }
}

fn test_copy() -> bool {
    std::env::var_os("SOFTPRESENTER_DATA").is_some_and(|data| !data.is_empty())
}

/// Whether this copy mustn't see this computer's cameras unless told which: a test copy, or a
/// quiet run. Someone may be in front of one.
fn guarded() -> bool {
    test_copy() || std::env::var_os("SOFTPRESENTER_QUIET").is_some_and(|quiet| !quiet.is_empty() && quiet != "0")
}

/// The devices a guarded copy may see and open, by their exact names.
fn allowed() -> Vec<String> {
    // Testing aid: SOFTPRESENTER_CAPTURE_ALLOW names the devices of this computer a test copy
    // may list and open ("NDI Webcam Video|Other"); every other one stays shut.
    let names = testing_aid("SOFTPRESENTER_CAPTURE_ALLOW").unwrap_or_default();
    names.split('|').filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

/// Whether `name` may be listed and opened here, given the guard and what is allowed.
fn may_use(name: &str, guarded: bool, allowed: &[String]) -> bool {
    !guarded || allowed.iter().any(|allowed| allowed == name)
}

/// This computer's devices behind the guard, with the made-up ones a test copy asks for.
struct Guarded<S: System> {
    real: S,
    pretend: Option<pretend::Pretend>,
    guarded: bool,
    allowed: Vec<String>,
}

impl<S: System> System for Guarded<S> {
    fn lacks(&self) -> Option<Problem> {
        // As with the devices: a guarded copy with nothing allowed doesn't ask the system.
        if !self.guarded || !self.allowed.is_empty() { self.real.lacks() } else { None }
    }

    fn access(&self, try_one: bool) -> Access {
        match &self.pretend {
            Some(pretend) => pretend.access(try_one),
            // (A guarded copy opens only the cameras named, never one to see whether it may.)
            None if !self.guarded || !self.allowed.is_empty() => self.real.access(try_one && !self.guarded),
            None => Access::Unknown,
        }
    }

    /// A guarded copy never brings up the system's question: only a camera it was told by name
    /// it may open does, as it is opened.
    fn ask(&self) {
        match &self.pretend {
            Some(pretend) => pretend.ask(),
            None if !self.guarded => self.real.ask(),
            None => {}
        }
    }

    fn devices(&self) -> Vec<Device> {
        let mut found = self.pretend.as_ref().map(System::devices).unwrap_or_default();
        // A guarded copy with nothing allowed doesn't even ask the system.
        if !self.guarded || !self.allowed.is_empty() {
            found.extend(self.real.devices().into_iter().filter(|d| may_use(&d.name, self.guarded, &self.allowed)));
        }
        found
    }

    fn open(&self, device: &Device) -> Result<Box<dyn Source>, Problem> {
        if pretend::is_pretend(&device.id) {
            return match &self.pretend {
                Some(pretend) => pretend.open(device),
                None => Err(Problem::MissingDevice),
            };
        }
        // The one door to a real camera.
        if !may_use(&device.name, self.guarded, &self.allowed) {
            return Err(Problem::Refused);
        }
        self.real.open(device)
    }
}

#[cfg(windows)]
type Real = windows::Windows;
#[cfg(target_os = "macos")]
type Real = mac::Mac;
#[cfg(not(any(windows, target_os = "macos")))]
type Real = Nothing;

/// A system with no capture devices: Linux, until it is built.
#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Default)]
struct Nothing;

#[cfg(not(any(windows, target_os = "macos")))]
impl System for Nothing {
    fn devices(&self) -> Vec<Device> {
        Vec::new()
    }

    fn open(&self, _: &Device) -> Result<Box<dyn Source>, Problem> {
        Err(Problem::Unavailable)
    }
}

fn system() -> Arc<dyn System> {
    static SYSTEM: std::sync::OnceLock<Arc<dyn System>> = std::sync::OnceLock::new();
    Arc::clone(SYSTEM.get_or_init(|| {
        Arc::new(Guarded {
            real: Real::default(),
            pretend: pretend::Pretend::asked(),
            guarded: guarded(),
            allowed: allowed(),
        })
    }))
}

/// Whether this system has capture devices at all (Linux has none yet).
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

/// Whether any device could ever be listed here: on a system with capture devices, or in a
/// test copy that asks for made-up ones. Where none could, nothing need look for them.
pub fn possible() -> bool {
    static POSSIBLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *POSSIBLE.get_or_init(|| SUPPORTED || pretend::Pretend::asked().is_some())
}

/// The capture devices on this computer now. Opens none of them. It asks the system, which can
/// take some hundredths of a second: call it off the window's thread ([`Finder`] does).
pub fn devices() -> Vec<Device> {
    system().devices()
}

/// Whether this app may use this computer's cameras. `ask` has the system ask the person first,
/// where it never has; `try_one` opens a camera for a moment where only that tells (Windows: do
/// it only after a refusal). It asks the system: call it off the window's thread.
pub fn access(ask: bool, try_one: bool) -> Access {
    let system = system();
    drained(|| {
        if ask {
            system.ask();
        }
        system.access(try_one)
    })
}

static ANSWERED: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>> = std::sync::OnceLock::new();

/// Has `tell` called, on any thread, each time the person has answered the system's question about
/// the cameras. (The first call counts.)
pub fn when_answered(tell: impl Fn() + Send + Sync + 'static) {
    let _ = ANSWERED.set(Box::new(tell));
}

/// The person has answered.
pub(crate) fn answered() {
    if let Some(tell) = ANSWERED.get() {
        tell();
    }
}

/// The device a saved input means among those `found`: the one with its id; or, when none has
/// (a USB device plugged into another socket has another id), the only one with its name. Two
/// alike of which neither has the id can't be told apart, so neither is taken.
pub fn resolve<'a>(id: &str, name: &str, found: &'a [Device]) -> Option<&'a Device> {
    if let Some(device) = found.iter().find(|device| device.id == id) {
        return Some(device);
    }
    let mut named = found.iter().filter(|device| device.name == name);
    let first = named.next()?;
    named.next().is_none().then_some(first)
}

/// How often a device that isn't there, or can't be used, is looked for again.
const RETRY: Duration = Duration::from_secs(1);

/// Asks the system with what it autoreleases meanwhile let go of at the end. The finder and
/// each receiver ask on a thread of their own, and macOS empties such a thread's own pool only
/// when the thread ends: a finder asking once a second kept every list the system made it, a
/// few kilobytes a look, for as long as sources were looked for. A receiver reads each of its
/// pictures in this way too.
#[cfg(target_os = "macos")]
fn drained<T>(ask: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| ask())
}

#[cfg(not(target_os = "macos"))]
fn drained<T>(ask: impl FnOnce() -> T) -> T {
    ask()
}

struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
    /// Wakes the wait between two tries when the receiver is let go.
    wake: Condvar,
    waiting: Mutex<()>,
    stopper: Mutex<Option<Stopper>>,
    pictures: AtomicU64,
}

impl Shared {
    fn set(&self, now: State) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if *state != now {
            *state = now;
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Waits for the next try, or until the receiver is let go.
    fn rest(&self, long: Duration) {
        let guard = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.stopped() {
            let _ = self.wake.wait_timeout(guard, long);
        }
    }
}

/// One device's pictures, received on a thread of its own while this is held. Dropping it
/// closes the device.
pub struct Incoming {
    shared: Arc<Shared>,
}

impl Incoming {
    /// Starts receiving the device a saved input means (`id`, `name`: see [`resolve`]).
    /// `on_video` is called on the receiver's thread with each picture as it arrives, and
    /// should only take what it needs and return.
    pub fn start(id: &str, name: &str, on_video: impl FnMut(&Picture<'_>) + Send + 'static) -> Incoming {
        Self::start_on(system(), id, name, RETRY, on_video)
    }

    fn start_on(
        system: Arc<dyn System>,
        id: &str,
        name: &str,
        retry: Duration,
        mut on_video: impl FnMut(&Picture<'_>) + Send + 'static,
    ) -> Incoming {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::Starting),
            stop: AtomicBool::new(false),
            wake: Condvar::new(),
            waiting: Mutex::new(()),
            stopper: Mutex::new(None),
            pictures: AtomicU64::new(0),
        });
        let own = Arc::clone(&shared);
        let (id, name) = (id.to_owned(), name.to_owned());
        let _ = std::thread::Builder::new().name("capture-receive".to_owned()).spawn(move || {
            while !own.stopped() {
                let found = drained(|| system.devices());
                let Some(device) = resolve(&id, &name, &found) else {
                    own.set(system.lacks().map_or(State::NotConnected, State::Failed));
                    own.rest(retry);
                    continue;
                };
                if own.stopped() {
                    break;
                }
                let mut source = match drained(|| system.open(device)) {
                    Ok(source) => source,
                    Err(problem) => {
                        own.set(State::Failed(problem));
                        own.rest(retry);
                        continue;
                    }
                };
                *own.stopper.lock().unwrap_or_else(PoisonError::into_inner) = Some(source.stopper());
                own.set(State::Open);
                // Let go between the open and the stopper being there: the read below would wait.
                while !own.stopped() {
                    match drained(|| source.read(&mut on_video)) {
                        Read::Picture => {
                            own.pictures.fetch_add(1, Ordering::Relaxed);
                            own.set(State::Receiving);
                        }
                        Read::Nothing => {}
                        Read::Gone => {
                            own.set(State::NotConnected);
                            break;
                        }
                        Read::Failed(problem) => {
                            own.set(State::Failed(problem));
                            break;
                        }
                    }
                }
                *own.stopper.lock().unwrap_or_else(PoisonError::into_inner) = None;
                drop(source);
                own.rest(retry);
            }
        });
        Incoming { shared }
    }

    pub fn state(&self) -> State {
        self.shared.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// How many pictures have come since it started.
    pub fn pictures(&self) -> u64 {
        self.shared.pictures.load(Ordering::Relaxed)
    }

    /// One that receives nothing and starts nothing: for tests of what holds a receiver.
    pub fn idle() -> Incoming {
        Incoming {
            shared: Arc::new(Shared {
                state: Mutex::new(State::Starting),
                stop: AtomicBool::new(true),
                wake: Condvar::new(),
                waiting: Mutex::new(()),
                stopper: Mutex::new(None),
                pictures: AtomicU64::new(0),
            }),
        }
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        {
            let _guard = self.shared.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            self.shared.stop.store(true, Ordering::Relaxed);
        }
        self.shared.wake.notify_all();
        if let Some(stop) = self.shared.stopper.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
            stop();
        }
    }
}

/// How often the finder asks the system for its devices.
const LOOK_EVERY: Duration = Duration::from_secs(1);

struct Finding {
    found: Mutex<Option<Vec<Device>>>,
    stop: AtomicBool,
    wake: Condvar,
    waiting: Mutex<()>,
}

/// Looks for this computer's capture devices about once a second, on a thread of its own,
/// while it is held: a device plugged in shows by itself, and one taken out goes.
pub struct Finder {
    shared: Arc<Finding>,
}

impl Finder {
    pub fn start() -> Finder {
        Self::start_on(system(), LOOK_EVERY)
    }

    fn start_on(system: Arc<dyn System>, every: Duration) -> Finder {
        let shared = Arc::new(Finding {
            found: Mutex::new(None),
            stop: AtomicBool::new(false),
            wake: Condvar::new(),
            waiting: Mutex::new(()),
        });
        let own = Arc::clone(&shared);
        let _ = std::thread::Builder::new().name("capture-find".to_owned()).spawn(move || {
            while !own.stop.load(Ordering::Relaxed) {
                let found = drained(|| system.devices());
                *own.found.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
                let guard = own.waiting.lock().unwrap_or_else(PoisonError::into_inner);
                if !own.stop.load(Ordering::Relaxed) {
                    let _ = own.wake.wait_timeout(guard, every);
                }
            }
        });
        Finder { shared }
    }

    /// The devices found at the last look; `None` until the first look is done.
    pub fn devices(&self) -> Option<Vec<Device>> {
        self.shared.found.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        {
            let _guard = self.shared.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            self.shared.stop.store(true, Ordering::Relaxed);
        }
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn device(id: &str, name: &str) -> Device {
        Device { id: id.to_owned(), name: name.to_owned(), how: How::Usb, sound: false }
    }

    #[test]
    fn a_saved_input_is_found_by_its_id_or_else_by_its_name_if_only_one_has_it() {
        let found = [device("a", "USB Capture HDMI"), device("b", "USB Capture HDMI"), device("c", "Camera")];
        assert_eq!(resolve("b", "USB Capture HDMI", &found).map(|d| d.id.as_str()), Some("b"));
        // Plugged into another socket: another id, the same name, and the only one of it.
        assert_eq!(resolve("old", "Camera", &found).map(|d| d.id.as_str()), Some("c"));
        // Two alike, and neither is the one saved: not guessed.
        assert_eq!(resolve("old", "USB Capture HDMI", &found), None);
        assert_eq!(resolve("old", "Gone", &found), None);
    }

    #[test]
    fn the_format_asked_for_is_the_largest_that_fits_then_smooth_then_uncompressed() {
        let format = |width, height, rate, uncompressed| Format { width, height, rate: (rate, 1), uncompressed };
        // A capture device with both at 1080p60: the uncompressed one.
        let both = [format(1920, 1080, 60, false), format(1920, 1080, 60, true), format(1280, 720, 60, true)];
        assert_eq!(choose(&both), Some(1));
        // A webcam whose uncompressed 1080p is 5 a second: its JPEG 1080p30 is the usable one.
        let webcam = [format(640, 480, 30, true), format(1920, 1080, 5, true), format(1920, 1080, 30, false)];
        assert_eq!(choose(&webcam), Some(2));
        // 4K offered too: 1080p is what the screens use.
        let large = [format(3840, 2160, 30, true), format(1920, 1080, 30, true)];
        assert_eq!(choose(&large), Some(1));
        // Nothing but 4K: that, then.
        assert_eq!(choose(&[format(3840, 2160, 30, false)]), Some(0));
        // 59.94 and 60 are both smooth; the uncompressed one wins before the rate does.
        let rates = [
            Format { width: 1920, height: 1080, rate: (60, 1), uncompressed: false },
            Format { width: 1920, height: 1080, rate: (60000, 1001), uncompressed: true },
        ];
        assert_eq!(choose(&rates), Some(1));
        assert_eq!(choose(&[]), None);
        assert_eq!(choose(&[format(0, 0, 30, true)]), None);
    }

    #[test]
    fn a_guarded_copy_sees_and_opens_only_the_devices_it_is_told_it_may() {
        let allowed = vec!["NDI Webcam Video".to_owned()];
        assert!(may_use("NDI Webcam Video", true, &allowed));
        assert!(!may_use("Room Camera", true, &allowed));
        assert!(!may_use("NDI Webcam Video 2", true, &allowed), "the exact name only");
        assert!(!may_use("FaceTime HD Camera", true, &[]));
        // The owner's own copy, not quiet: every device.
        assert!(may_use("FaceTime HD Camera", false, &[]));

        // Through the guard: a room's camera is neither listed nor opened, and the system isn't
        // even asked when nothing is allowed.
        let (script, real) = pretend::Scripted::new(&[("room", "Room Camera"), ("virtual", "NDI Webcam Video")]);
        let system = Guarded { real, pretend: None, guarded: true, allowed: Vec::new() };
        assert!(system.devices().is_empty());
        assert_eq!(script.asked(), 0, "the system wasn't asked");
        let (script, real) = pretend::Scripted::new(&[("room", "Room Camera"), ("virtual", "NDI Webcam Video")]);
        let system = Guarded { real, pretend: None, guarded: true, allowed };
        assert_eq!(system.devices(), [device("virtual", "NDI Webcam Video")]);
        assert!(matches!(system.open(&device("room", "Room Camera")), Err(Problem::Refused)));
        assert_eq!(script.opened(), 0, "the room's camera was never opened");
        assert!(system.open(&device("virtual", "NDI Webcam Video")).is_ok());
        assert_eq!(script.opened(), 1);
    }

    /// A system that autoreleases an object each time it is asked, as the Mac's capture
    /// framework does a little of when it lists the devices or opens one. Without `opens` it
    /// lists none, and each list says whether the list before's object was let go by then;
    /// with it, it lists one that can't be opened, and each open says the same of the open
    /// before. `seen` is 1 once an object was let go, 2 once one was still alive.
    #[cfg(target_os = "macos")]
    struct Autoreleasing {
        opens: bool,
        seen: Arc<std::sync::atomic::AtomicU8>,
    }

    #[cfg(target_os = "macos")]
    impl Autoreleasing {
        fn autorelease_one(&self) {
            use objc2::rc::{Retained, Weak};
            use objc2::runtime::NSObject;
            thread_local! {
                static BEFORE: std::cell::RefCell<Option<Weak<NSObject>>> = const { std::cell::RefCell::new(None) };
            }
            let made = NSObject::new();
            let before = BEFORE.with(|before| before.replace(Some(Weak::from_retained(&made))));
            let _ = Retained::autorelease_ptr(made);
            if let Some(before) = before {
                let alive = before.load().is_some();
                let _ = self.seen.compare_exchange(0, if alive { 2 } else { 1 }, Ordering::Relaxed, Ordering::Relaxed);
            }
        }
    }

    #[cfg(target_os = "macos")]
    impl System for Autoreleasing {
        fn devices(&self) -> Vec<Device> {
            if self.opens {
                return vec![device("usb-1", "Camera")];
            }
            self.autorelease_one();
            Vec::new()
        }

        fn open(&self, _: &Device) -> Result<Box<dyn Source>, Problem> {
            self.autorelease_one();
            Err(Problem::InUse)
        }
    }

    /// What the second ask of `look` (a finder's, or a receiver's) found of the first ask's
    /// object: let go, or still alive.
    #[cfg(target_os = "macos")]
    fn second_look<T>(opens: bool, look: impl FnOnce(Arc<dyn System>) -> T) -> (T, u8) {
        let seen = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let held = look(Arc::new(Autoreleasing { opens, seen: Arc::clone(&seen) }));
        let start = Instant::now();
        while seen.load(Ordering::Relaxed) == 0 {
            assert!(start.elapsed() < Duration::from_secs(5), "no second look");
            std::thread::sleep(Duration::from_millis(2));
        }
        (held, seen.load(Ordering::Relaxed))
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_the_finder_autoreleases_in_a_look_is_let_go_before_its_next() {
        // The finder's thread lives as long as it looks (for hours while a source is wanted);
        // its own autorelease pool empties only when the thread ends.
        let (finder, seen) = second_look(false, |system| Finder::start_on(system, Duration::from_millis(1)));
        drop(finder);
        assert_eq!(seen, 1, "the first look's object was still alive at the second look");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_a_receiver_waiting_for_its_device_autoreleases_is_let_go_before_its_next_look() {
        let receive = |system| Incoming::start_on(system, "usb-1", "Camera", Duration::from_millis(1), |_| {});
        let (incoming, seen) = second_look(false, receive);
        drop(incoming);
        assert_eq!(seen, 1, "the first look's object was still alive at the second look");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_a_receiver_autoreleases_opening_its_device_is_let_go_before_it_tries_again() {
        let receive = |system| Incoming::start_on(system, "usb-1", "Camera", Duration::from_millis(1), |_| {});
        let (incoming, seen) = second_look(true, receive);
        drop(incoming);
        assert_eq!(seen, 1, "the first try's object was still alive at the second try");
    }

    /// A system with one device, which opens, and autoreleases an object each time it is read.
    #[cfg(target_os = "macos")]
    struct AutoreleasingReads(Arc<std::sync::atomic::AtomicU8>);

    #[cfg(target_os = "macos")]
    impl System for AutoreleasingReads {
        fn devices(&self) -> Vec<Device> {
            vec![device("usb-1", "Camera")]
        }

        fn open(&self, _: &Device) -> Result<Box<dyn Source>, Problem> {
            Ok(Box::new(AutoreleasingReads(Arc::clone(&self.0))))
        }
    }

    #[cfg(target_os = "macos")]
    impl Source for AutoreleasingReads {
        fn read(&mut self, _: &mut dyn FnMut(&Picture<'_>)) -> Read {
            Autoreleasing { opens: true, seen: Arc::clone(&self.0) }.autorelease_one();
            std::thread::sleep(Duration::from_millis(1));
            Read::Nothing
        }

        fn stopper(&self) -> Stopper {
            Box::new(|| {})
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn what_a_receiver_autoreleases_reading_a_picture_is_let_go_before_the_next() {
        let seen = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let system = Arc::new(AutoreleasingReads(Arc::clone(&seen)));
        let incoming = Incoming::start_on(system, "usb-1", "Camera", Duration::from_millis(1), |_| {});
        let start = Instant::now();
        while seen.load(Ordering::Relaxed) == 0 {
            assert!(start.elapsed() < Duration::from_secs(5), "no second read");
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(incoming);
        assert_eq!(seen.load(Ordering::Relaxed), 1, "the first read's object was still alive at the second");
    }

    /// Waits until the receiver says `want`, for at most five seconds.
    fn until(incoming: &Incoming, want: &State) {
        let start = Instant::now();
        while incoming.state() != *want {
            assert!(start.elapsed() < Duration::from_secs(5), "still {:?}, not {want:?}", incoming.state());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_device_taken_out_is_not_connected_and_comes_back_by_itself_on_another_socket() {
        let (script, system) = pretend::Scripted::new(&[("usb-1", "USB Capture HDMI")]);
        let (told, pictures) = mpsc::channel();
        let incoming = Incoming::start_on(
            Arc::new(system),
            "usb-1",
            "USB Capture HDMI",
            Duration::from_millis(5),
            move |picture| {
                let _ = told.send((picture.width, picture.height, picture.rgba().map(|rgba| rgba.len())));
            },
        );
        until(&incoming, &State::Open);
        script.picture();
        until(&incoming, &State::Receiving);
        assert_eq!(pictures.recv_timeout(Duration::from_secs(5)), Ok((4, 2, Some(32))));
        // Taken out.
        script.unplug("usb-1");
        until(&incoming, &State::NotConnected);
        // Plugged into another socket: another id, the same name. It is opened again by itself.
        script.plug("usb-7", "USB Capture HDMI");
        until(&incoming, &State::Open);
        script.picture();
        until(&incoming, &State::Receiving);
        assert!(pictures.recv_timeout(Duration::from_secs(5)).is_ok());
        assert_eq!(incoming.pictures(), 2);
        assert_eq!(script.opened(), 2);
        // Let go: the device is closed, though its read was waiting for a picture.
        drop(incoming);
        script.until_closed();
    }

    #[test]
    fn a_device_another_program_holds_says_so_and_is_received_once_it_is_free() {
        let (script, system) = pretend::Scripted::new(&[("usb-1", "Camera")]);
        script.fail_open(Some(Problem::InUse));
        let incoming = Incoming::start_on(Arc::new(system), "usb-1", "Camera", Duration::from_millis(5), |_| {});
        until(&incoming, &State::Failed(Problem::InUse));
        script.fail_open(None);
        until(&incoming, &State::Open);
        script.picture();
        until(&incoming, &State::Receiving);
        // Refused by the person, or by the computer's settings: said, and tried again.
        drop(incoming);
        let (script, system) = pretend::Scripted::new(&[("usb-1", "Camera")]);
        script.fail_open(Some(Problem::Refused));
        let incoming = Incoming::start_on(Arc::new(system), "usb-1", "Camera", Duration::from_millis(5), |_| {});
        until(&incoming, &State::Failed(Problem::Refused));
        assert!(script.asked() >= 1 && script.opened() == 0);
        script.fail_open(None);
        until(&incoming, &State::Open);
    }

    /// A Windows "N" edition lists no device, as what lists them isn't there: a saved camera says
    /// so, not that it isn't connected, and is received once it is there.
    #[test]
    fn a_computer_without_what_cameras_are_read_through_says_so_instead_of_not_connected() {
        let (script, system) = pretend::Scripted::new(&[]);
        script.lack(Some(Problem::NoMediaFoundation));
        let incoming = Incoming::start_on(Arc::new(system), "usb-1", "Camera", Duration::from_millis(5), |_| {});
        until(&incoming, &State::Failed(Problem::NoMediaFoundation));
        script.lack(None);
        until(&incoming, &State::NotConnected);
        script.plug("usb-1", "Camera");
        until(&incoming, &State::Open);
        // Behind the guard, a copy that may use no device asks the computer nothing.
        let guarded = |allowed: Vec<String>| {
            let (script, real) = pretend::Scripted::new(&[]);
            script.lack(Some(Problem::NoMediaFoundation));
            Guarded { real, pretend: None, guarded: true, allowed }.lacks()
        };
        assert_eq!(guarded(Vec::new()), None);
        assert_eq!(guarded(vec!["Camera".to_owned()]), Some(Problem::NoMediaFoundation));
    }

    #[test]
    fn the_finder_lists_a_device_plugged_in_and_drops_one_taken_out() {
        let (script, system) = pretend::Scripted::new(&[("usb-1", "Camera")]);
        let finder = Finder::start_on(Arc::new(system), Duration::from_millis(5));
        let wait = |want: &[&str]| {
            let start = Instant::now();
            loop {
                let names: Option<Vec<String>> =
                    finder.devices().map(|found| found.into_iter().map(|device| device.name).collect());
                if names.as_deref().is_some_and(|names| names == want) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(5), "{names:?}, not {want:?}");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        wait(&["Camera"]);
        script.plug("usb-2", "USB Capture HDMI");
        wait(&["Camera", "USB Capture HDMI"]);
        script.unplug("usb-1");
        wait(&["USB Capture HDMI"]);
        assert_eq!(script.opened(), 0, "looking opens nothing");
    }

    /// A made-up computer whose camera's answer is `said`, in a folder of its own.
    fn answering(said: &str) -> (std::path::PathBuf, Guarded<pretend::Scripted>) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let at = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = crate::test_folder::folder().join(format!("sp-camera-access-{}-{at}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("access"), said).unwrap();
        let pretend = pretend::Pretend::of(&["Desk"], folder.clone());
        let (_, real) = pretend::Scripted::new(&[]);
        (folder, Guarded { real, pretend: Some(pretend), guarded: true, allowed: Vec::new() })
    }

    #[test]
    fn a_camera_refused_then_allowed_opens_by_itself() {
        let (folder, system) = answering("refused");
        assert_eq!(system.access(false), Access::Refused);
        let system: Arc<dyn System> = Arc::new(system);
        let incoming = Incoming::start_on(system, "pretend:Desk", "Desk", Duration::from_millis(5), |_| {});
        let until = |wanted: State| {
            let start = Instant::now();
            while incoming.state() != wanted {
                assert!(start.elapsed() < Duration::from_secs(5), "{:?}, not {wanted:?}", incoming.state());
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        until(State::Failed(Problem::Refused));
        std::fs::write(folder.join("access"), "restricted").unwrap();
        until(State::Failed(Problem::Restricted));
        std::fs::write(folder.join("access"), "allowed").unwrap();
        until(State::Receiving);
        drop(incoming);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn looking_asks_nothing_and_opening_a_camera_asks_once() {
        let (folder, system) = answering("not-asked");
        let device = system.devices().remove(0);
        assert_eq!(system.access(true), Access::NotAsked, "a look brings up no question");
        assert_eq!(system.open(&device).err(), Some(Problem::NotAnswered));
        assert_eq!(system.access(false), Access::Asking, "opening one does");
        assert_eq!(system.open(&device).err(), Some(Problem::NotAnswered));
        std::fs::write(folder.join("access"), "refused").unwrap();
        system.ask();
        assert_eq!(system.access(false), Access::Refused, "answered, it is never asked again");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_test_copy_never_brings_up_the_systems_question() {
        let (script, real) = pretend::Scripted::new(&[]);
        let guarded = |guarded, allowed: &[&str]| Guarded {
            real: real.clone(),
            pretend: None,
            guarded,
            allowed: allowed.iter().map(|&name| name.to_owned()).collect(),
        };
        guarded(true, &[]).ask();
        guarded(true, &["Desk"]).ask();
        assert_eq!(script.questions(), 0);
        assert_eq!(guarded(true, &[]).access(true), Access::Unknown, "nor asks the system anything");
        guarded(false, &[]).ask();
        assert_eq!(script.questions(), 1);
    }
}
