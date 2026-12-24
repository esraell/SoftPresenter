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
const OUTPUT: u32 = code(b"outp");
const MUTE: u32 = code(b"mute");
const VOLUME: u32 = code(b"volm");

/// How long the output is kept running after its first cycle, for the player to take it over.
const KEEP_RUNNING: Duration = Duration::from_secs(1);
/// How often the thread looks for the output's first cycle.
const LOOK_EVERY: Duration = Duration::from_millis(10);
/// How often the thread, with no cycle for that long, asks again which output macOS sends sound
/// to: the operator may choose another while a video waits, also after the first one ran and
/// stopped.
const ASK_OUTPUT_EVERY: Duration = Duration::from_secs(1);
/// A start that waited this long before it failed is an output that can't start yet (a display
/// asleep, on a macOS that says so after its wait), not one that can't be asked: the check tries
/// again after [`TRY_STUCK_AGAIN_AFTER`], and the videos go on waiting rather than play at once
/// into the wait that freezes the window.
const START_STUCK: Duration = Duration::from_secs(1);
/// How long after a stuck start the check tries again (another output chosen meanwhile is tried
/// at once). Each try holds the process's lock on the device for as long as it waits (10 s on
/// macOS 11.6): tried again at once, the lock would be held almost all the time a video waits.
const TRY_STUCK_AGAIN_AFTER: Duration = Duration::from_secs(10);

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
pub(super) fn default_output() -> Result<ObjectId, String> {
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

/// How the output macOS sends sound to stands, read without opening it: no sound is made, and
/// nothing is changed. `None` when there is no output.
pub(super) fn level() -> Option<crate::OutputLevel> {
    let device = default_output().ok()?;
    let muted = read_u32(device, MUTE).map(|muted| muted != 0);
    // The device's one level, or its left and right.
    let volume = read_f32(device, 0).or_else(|| match (read_f32(device, 1), read_f32(device, 2)) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (one, other) => one.or(other),
    });
    Some(crate::OutputLevel { name: name_of(device), muted, volume })
}

/// One of the output's whole numbers, for the whole device; `None` when it has none.
fn read_u32(device: ObjectId, selector: u32) -> Option<u32> {
    let address = Address { selector, scope: OUTPUT, element: 0 };
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: as in `default_output`: the address and the place for the answer are valid for the
    // call, and the place is the size given. Reading a property changes nothing.
    let status = unsafe {
        AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, (&raw mut value).cast())
    };
    (status == 0).then_some(value)
}

/// The output's level, 0 to 1, of the whole device (`channel` 0) or one channel.
fn read_f32(device: ObjectId, channel: u32) -> Option<f32> {
    let address = Address { selector: VOLUME, scope: OUTPUT, element: channel };
    let mut value = 0_f32;
    let mut size = size_of::<f32>() as u32;
    // SAFETY: as in `read_u32`, with a place for a 32-bit float, which this property is.
    let status = unsafe {
        AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, (&raw mut value).cast())
    };
    (status == 0).then_some(value)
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

/// Why a start failed.
#[derive(Debug, PartialEq)]
enum Failed {
    /// It can't be asked: the videos play as they always did.
    Refused(String),
    /// It waited, then failed: it can't start yet, and is tried again.
    Stuck,
}

/// What a failed start was: refused at once, or stuck (see [`START_STUCK`]).
fn failed(status: Status, took: Duration) -> Failed {
    if took >= START_STUCK {
        Failed::Stuck
    } else {
        Failed::Refused(format!("the sound output refused to start (status {status})"))
    }
}

impl Started {
    /// Starts it. This may wait: 10 s on a display asleep.
    fn start(device: ObjectId) -> Result<Started, Failed> {
        let mut id: Option<IoProc> = None;
        // SAFETY: a callback of the type asked for, which uses no client data; `id` is written.
        let status = unsafe { AudioDeviceCreateIOProcID(device, silence, std::ptr::null_mut(), &mut id) };
        if status != 0 || id.is_none() {
            return Err(Failed::Refused(format!("the sound output refused to be started (status {status})")));
        }
        let started = Started { device, id };
        let began = Instant::now();
        // SAFETY: the callback made above, on its device.
        let status = unsafe { AudioDeviceStart(device, id) };
        if status != 0 {
            return Err(failed(status, began.elapsed()));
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
    if let Err(why) = watch() {
        let mut shared = shared();
        shared.unknown = Some((Instant::now(), why));
        shared.checking = false;
    }
}

/// Whether to ask again which output macOS sends sound to, at `now`: when no cycle has come for
/// [`ASK_OUTPUT_EVERY`] (since `last_cycle`, or since the output was started), at most that
/// often (`asked`). So an output that ran and then stopped is let go for the one the operator
/// chooses, as one that never ran is.
fn ask_output_again(last_cycle: Instant, asked: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_cycle) >= ASK_OUTPUT_EVERY
        && now.saturating_duration_since(asked) >= ASK_OUTPUT_EVERY
}

/// Whether the check starts the output again, at `now`: another output was chosen (`changed`),
/// or a start stuck since `stuck_since` is tried again, [`TRY_STUCK_AGAIN_AFTER`] after.
fn start_again(changed: bool, stuck_since: Option<Instant>, now: Instant) -> bool {
    changed || stuck_since.is_some_and(|since| now.saturating_duration_since(since) >= TRY_STUCK_AGAIN_AFTER)
}

/// It goes on for as long as videos wait, so each asking of the system has a pool of its own, never
/// held while this sleeps.
fn watch() -> Result<(), String> {
    let mut first = None;
    loop {
        let device = crate::pass(default_output)?;
        let name = crate::pass(|| name_of(device));
        shared().name.clone_from(&name);
        // Started even when it runs already, for another program: its first cycle then comes at
        // once, and the time it is seen running goes on being said while the thread lasts.
        let started = match crate::pass(|| Started::start(device)) {
            Ok(started) => Some(started),
            Err(Failed::Refused(why)) => return Err(why),
            Err(Failed::Stuck) => None,
        };
        let (mut seen, mut last_cycle, mut asked) = (CYCLES.load(Ordering::Relaxed), Instant::now(), Instant::now());
        let stuck_since = started.is_none().then(Instant::now);
        loop {
            let now = Instant::now();
            let cycles = CYCLES.load(Ordering::Relaxed);
            let mut shared = shared();
            if started.is_some() && cycles != seen {
                seen = cycles;
                last_cycle = now;
                first.get_or_insert(now);
                shared.ran_at = Some(now);
            }
            if !shared.keep_on(first, now) {
                return Ok(());
            }
            drop(shared);
            // No cycle for a while: another output chosen meanwhile is checked instead, and a
            // start that got stuck is tried again a while after.
            if ask_output_again(last_cycle, asked, now) {
                asked = now;
                let changed = crate::pass(default_output).is_ok_and(|now_output| now_output != device);
                if start_again(changed, stuck_since, now) {
                    break;
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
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

    /// With no cycle for a second, which output macOS sends sound to is asked again (at most once
    /// a second), also after the output ran and then stopped: a video waiting on an output that
    /// stopped goes on to the one the operator chooses.
    #[test]
    fn the_output_is_asked_again_whenever_no_cycle_has_come_for_a_second() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // Never ran: asked again a second after it was started, then each second.
        assert!(!ask_output_again(start, start, at(900)));
        assert!(ask_output_again(start, start, at(1_000)));
        assert!(!ask_output_again(start, at(1_000), at(1_500)));
        assert!(ask_output_again(start, at(1_000), at(2_000)));
        // Running: never asked while its cycles come.
        assert!(!ask_output_again(at(59_990), at(1_000), at(60_000)));
        // Ran, then stopped: asked again a second after its last cycle.
        assert!(!ask_output_again(at(60_000), at(1_000), at(60_500)));
        assert!(ask_output_again(at(60_000), at(1_000), at(61_000)));
    }

    /// A stuck start is tried again only ten seconds after (each try holds the device's lock while
    /// it waits), and another output chosen meanwhile at once; a start that runs is never
    /// started again on its own output.
    #[test]
    fn a_stuck_start_is_tried_again_after_ten_seconds_another_output_at_once() {
        let stuck = Instant::now();
        assert!(!start_again(false, Some(stuck), stuck + Duration::from_secs(1)));
        assert!(!start_again(false, Some(stuck), stuck + Duration::from_millis(9_999)));
        assert!(start_again(false, Some(stuck), stuck + TRY_STUCK_AGAIN_AFTER));
        assert!(start_again(true, Some(stuck), stuck + Duration::from_secs(1)), "another output");
        assert!(start_again(true, None, stuck), "another output, from one that ran");
        assert!(!start_again(false, None, stuck + Duration::from_secs(60)), "started, on its own output");
    }

    /// A start refused at once means the output can't be asked: the videos play as before. One
    /// that waited before it failed is an output that can't start yet: the videos go on waiting.
    #[test]
    fn a_start_that_waited_before_it_failed_is_stuck_not_refused() {
        assert_eq!(
            failed(-50, Duration::from_millis(3)),
            Failed::Refused("the sound output refused to start (status -50)".to_owned())
        );
        assert_eq!(failed(1_852_797_029, Duration::from_secs(10)), Failed::Stuck);
        assert_eq!(failed(1_852_797_029, START_STUCK), Failed::Stuck);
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
