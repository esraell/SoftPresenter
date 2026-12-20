//! Whether the sound's output is running, found out on a thread of its own before the system's
//! player is made for a video with sound (or told to play it again after a pause).
//!
//! When the output macOS sends sound to can't start (a display's speakers over HDMI while the
//! display sleeps, a TV switched off), the system's player, asked to play a video with sound,
//! waits in its own queue for the output's first cycle, for about 25 seconds, and then gives up
//! for good. Meanwhile its notifications to the main thread wait on that queue too, and the
//! app can't move them: on a Late 2014 Mac mini (macOS 11.6) the whole window froze for 15 to
//! 25 s at such videos, and the video never played.
//!
//! So the player is made only once the output is seen running: a thread starts the output
//! itself, with silence, and waits for its first cycle (12 ms on that Mac when the display is
//! on). Until then the video waits, its sound and its pictures together, and nothing waits on
//! the main thread. Not made before: starting an output that can't start holds the process's
//! lock on that device for 10 s, and a player made meanwhile waits on that lock while holding
//! its own, which its notifications to the main thread need (seen on that Mac: 10 s frozen at
//! every such video). A start that is stuck goes on once the output can run (the display
//! wakes), and the video plays then. If the output can't even be asked (there is none, or it
//! refuses), the video plays as it always did.
//!
//! One thread serves every video waiting. It keeps the output running a moment after its first
//! cycle, so the output doesn't stop just before the player starts it again.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};
use objc2_core_foundation::{CFRetained, CFString};

type ObjectId = u32;
type Status = i32;
type IoProc = unsafe extern "C-unwind" fn(
    ObjectId,
    *const AudioTimeStamp,
    *const AudioBufferList,
    *const AudioTimeStamp,
    *mut AudioBufferList,
    *const AudioTimeStamp,
    *mut c_void,
) -> Status;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C-unwind" {
    fn AudioObjectGetPropertyData(
        object: ObjectId,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> Status;
    fn AudioDeviceCreateIOProcID(device: ObjectId, io: IoProc, client: *mut c_void, id: *mut Option<IoProc>) -> Status;
    fn AudioDeviceStart(device: ObjectId, id: Option<IoProc>) -> Status;
    fn AudioDeviceStop(device: ObjectId, id: Option<IoProc>) -> Status;
    fn AudioDeviceDestroyIOProcID(device: ObjectId, id: Option<IoProc>) -> Status;
}

const SYSTEM: ObjectId = 1;
const fn code(four: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*four)
}
const DEFAULT_OUTPUT: u32 = code(b"dOut");
const NAME: u32 = code(b"lnam");
const GLOBAL: u32 = code(b"glob");

/// How long the output is kept running after its first cycle, for the player to take it over.
const KEEP_RUNNING: Duration = Duration::from_secs(1);
/// How often the thread looks for the output's first cycle.
const LOOK_EVERY: Duration = Duration::from_millis(10);
/// How often the thread, still waiting, asks again which output macOS sends sound to: the
/// operator may choose another while a video waits.
const ASK_OUTPUT_EVERY: Duration = Duration::from_secs(1);

/// The output's cycles, counted by every check's callback: any cycle says the output runs.
static CYCLES: AtomicU64 = AtomicU64::new(0);

/// What every video waiting, and the thread, know.
#[derive(Default)]
struct Shared {
    /// When the output was last seen running.
    ran_at: Option<Instant>,
    /// When a check last ended without finding out, and why.
    unknown: Option<(Instant, String)>,
    /// A thread is checking.
    checking: bool,
    /// How many videos wait for the answer; with none, the thread stops.
    waiting: usize,
    /// The output's name, as macOS gives it ("HDMI"), once read.
    name: Option<String>,
}

static SHARED: Mutex<Shared> =
    Mutex::new(Shared { ran_at: None, unknown: None, checking: false, waiting: 0, name: None });

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a video waiting is told.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Answer {
    /// The output has run since the video began to wait: it may play.
    Running,
    /// Not yet: how long it has waited.
    Waiting(Duration),
    /// The output couldn't be asked (why): the video plays as it always did.
    CantTell(String),
}

impl Shared {
    fn answer(&self, asked: Instant, now: Instant) -> Answer {
        if self.ran_at.is_some_and(|at| at >= asked) {
            return Answer::Running;
        }
        if let Some((at, why)) = &self.unknown
            && *at >= asked
        {
            return Answer::CantTell(why.clone());
        }
        Answer::Waiting(now.saturating_duration_since(asked))
    }

    /// Whether the thread goes on, at `now`: while videos wait, and a moment after the output
    /// first ran (`first`). Decided under the lock, so a video that begins to wait meanwhile
    /// either is seen here or starts a thread of its own.
    fn keep_on(&mut self, first: Option<Instant>, now: Instant) -> bool {
        let keep = self.waiting > 0 || first.is_some_and(|first| now.saturating_duration_since(first) < KEEP_RUNNING);
        if !keep {
            self.checking = false;
        }
        keep
    }
}

/// A video waiting for the output to be seen running. Let go once it may play, or when it is
/// paused or let go itself.
pub(super) struct Wait {
    asked: Instant,
}

impl Wait {
    /// Begins to wait, starting the thread that checks if none is.
    pub(super) fn begin() -> Wait {
        let asked = Instant::now();
        let mut shared = shared();
        shared.waiting += 1;
        if !shared.checking {
            shared.checking = true;
            let started = std::thread::Builder::new().name("sound output check".to_owned()).spawn(check);
            if let Err(e) = started {
                shared.checking = false;
                shared.unknown = Some((Instant::now(), format!("its check could not start: {e}")));
            }
        }
        Wait { asked }
    }

    pub(super) fn answer(&self) -> Answer {
        shared().answer(self.asked, Instant::now())
    }

    /// The output's name, as macOS gives it, once the check has read it.
    pub(super) fn output_name() -> Option<String> {
        shared().name.clone()
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        let mut shared = shared();
        shared.waiting = shared.waiting.saturating_sub(1);
    }
}

/// The output macOS sends sound to now.
fn default_output() -> Result<ObjectId, String> {
    let address = Address { selector: DEFAULT_OUTPUT, scope: GLOBAL, element: 0 };
    let mut device: ObjectId = 0;
    let mut size = size_of::<ObjectId>() as u32;
    // SAFETY: the address and the place for the answer are valid for the call, and the place
    // is the size given.
    let status = unsafe {
        AudioObjectGetPropertyData(SYSTEM, &address, 0, std::ptr::null(), &mut size, (&raw mut device).cast())
    };
    if status != 0 || device == 0 {
        return Err(format!("macOS names no sound output (status {status})"));
    }
    Ok(device)
}

fn name_of(device: ObjectId) -> Option<String> {
    let address = Address { selector: NAME, scope: GLOBAL, element: 0 };
    let mut name: *const CFString = std::ptr::null();
    let mut size = size_of::<*const CFString>() as u32;
    // SAFETY: as in `default_output`; the answer is a CFString the caller owns.
    let status =
        unsafe { AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, (&raw mut name).cast()) };
    // SAFETY: a name the system handed over is let go once, when the CFRetained is dropped.
    let name = unsafe { NonNull::new(name.cast_mut()).filter(|_| status == 0).map(|name| CFRetained::from_raw(name)) }?;
    Some(name.to_string())
}

/// Counts the output's cycles, and gives it silence. On the system's sound thread: nothing here
/// waits, locks or asks for memory.
unsafe extern "C-unwind" fn silence(
    _device: ObjectId,
    _now: *const AudioTimeStamp,
    _input: *const AudioBufferList,
    _input_time: *const AudioTimeStamp,
    output: *mut AudioBufferList,
    _output_time: *const AudioTimeStamp,
    _client: *mut c_void,
) -> Status {
    CYCLES.fetch_add(1, Ordering::Relaxed);
    if let Some(list) = NonNull::new(output) {
        // SAFETY: the system's buffer list for this cycle: its count followed by that many
        // buffers, each with its data and size, valid to write for the length of the call.
        unsafe {
            let list = list.as_ptr();
            let buffers = std::slice::from_raw_parts_mut(
                (&raw mut (*list).mBuffers).cast::<objc2_core_audio_types::AudioBuffer>(),
                (*list).mNumberBuffers as usize,
            );
            for buffer in buffers {
                if !buffer.mData.is_null() {
                    std::ptr::write_bytes(buffer.mData.cast::<u8>(), 0, buffer.mDataByteSize as usize);
                }
            }
        }
    }
    0
}

/// The output, started by the check with silence; stopped when this is let go.
struct Started {
    device: ObjectId,
    id: Option<IoProc>,
}

impl Started {
    /// Starts it. This may wait: 10 s on a display asleep.
    fn start(device: ObjectId) -> Result<Started, String> {
        let mut id: Option<IoProc> = None;
        // SAFETY: a callback of the type asked for, which uses no client data; `id` is written.
        let status = unsafe { AudioDeviceCreateIOProcID(device, silence, std::ptr::null_mut(), &mut id) };
        if status != 0 || id.is_none() {
            return Err(format!("the sound output refused to be started (status {status})"));
        }
        let started = Started { device, id };
        // SAFETY: the callback made above, on its device.
        let status = unsafe { AudioDeviceStart(device, id) };
        if status != 0 {
            return Err(format!("the sound output refused to start (status {status})"));
        }
        Ok(started)
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: the callback made in `start`, on its device: stopped (if it was started), then
        // let go, after which the system calls it no more.
        unsafe {
            AudioDeviceStop(self.device, self.id);
            AudioDeviceDestroyIOProcID(self.device, self.id);
        }
    }
}

/// The thread: finds out whether the output runs, and keeps looking while videos wait.
fn check() {
    if let Err(why) = objc2::rc::autoreleasepool(|_| watch()) {
        let mut shared = shared();
        shared.unknown = Some((Instant::now(), why));
        shared.checking = false;
    }
}

fn watch() -> Result<(), String> {
    loop {
        let device = default_output()?;
        let name = name_of(device);
        shared().name.clone_from(&name);
        // Started even when it runs already, for another program: its first cycle then comes at
        // once, and the time it is seen running goes on being said while the thread lasts.
        let started = Started::start(device)?;
        let (mut seen, mut first, mut asked_output) = (CYCLES.load(Ordering::Relaxed), None, Instant::now());
        loop {
            let now = Instant::now();
            let cycles = CYCLES.load(Ordering::Relaxed);
            let mut shared = shared();
            if cycles != seen {
                seen = cycles;
                first.get_or_insert(now);
                shared.ran_at = Some(now);
            }
            if !shared.keep_on(first, now) {
                drop(shared);
                drop(started);
                return Ok(());
            }
            drop(shared);
            // Still not running: another output chosen meanwhile is checked instead.
            if first.is_none() && now.saturating_duration_since(asked_output) >= ASK_OUTPUT_EVERY {
                asked_output = now;
                if default_output().is_ok_and(|now_output| now_output != device) {
                    break;
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
        drop(started);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A video may play once the output has run since it began to wait, never on an older run;
    /// one the output couldn't be asked for plays as before; otherwise it waits, and says how
    /// long it has.
    #[test]
    fn a_video_plays_once_the_output_has_run_since_it_began_to_wait() {
        let start = Instant::now();
        let asked = start + Duration::from_secs(10);
        let mut shared = Shared::default();
        assert_eq!(shared.answer(asked, asked + Duration::from_secs(3)), Answer::Waiting(Duration::from_secs(3)));
        // A run before it began to wait (the output may have gone to sleep since) isn't enough.
        shared.ran_at = Some(start + Duration::from_secs(9));
        assert_eq!(shared.answer(asked, asked), Answer::Waiting(Duration::ZERO));
        shared.ran_at = Some(asked + Duration::from_millis(12));
        assert_eq!(shared.answer(asked, asked + Duration::from_millis(20)), Answer::Running);
        // A check that couldn't find out before it began to wait says nothing to it either.
        let mut shared = Shared { unknown: Some((start, "none".to_owned())), ..Shared::default() };
        assert_eq!(shared.answer(asked, asked), Answer::Waiting(Duration::ZERO));
        shared.unknown = Some((asked + Duration::from_millis(5), "none".to_owned()));
        assert_eq!(shared.answer(asked, asked), Answer::CantTell("none".to_owned()));
    }

    /// The thread goes on while any video waits and a moment after the output first ran, and
    /// says it stops in the same step as it decides to.
    #[test]
    fn the_check_goes_on_while_videos_wait_and_a_moment_after_the_output_runs() {
        let start = Instant::now();
        let mut shared = Shared { checking: true, waiting: 1, ..Shared::default() };
        assert!(shared.keep_on(None, start + Duration::from_secs(60)), "a video waits, however long");
        shared.waiting = 0;
        let first = start + Duration::from_secs(61);
        assert!(shared.keep_on(Some(first), first + Duration::from_millis(500)));
        assert!(shared.checking);
        assert!(!shared.keep_on(Some(first), first + KEEP_RUNNING));
        assert!(!shared.checking, "stopping is said as it is decided");
        // Nobody waits and it never ran: it stops at once.
        let mut shared = Shared { checking: true, ..Shared::default() };
        assert!(!shared.keep_on(None, start));
        assert!(!shared.checking);
    }
}
