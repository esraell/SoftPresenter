//! The sound the app plays, gathered into one mix for whoever sends it on beside the pictures
//! (the NDI screens).
//!
//! What the speakers play is not changed, and nothing is decoded twice: every sound output the
//! app opens ([`Output`], for the videos FFmpeg plays and for the audio playlists) is tapped
//! where its samples leave for the device, after the volume, pauses and fades the operator
//! chose, and the videos the Mac's own player plays hand over the samples that player is about
//! to play (a [`Feed`] of their own). Each is an *input* of the mix.
//!
//! The mix is stereo at [`RATE`] samples a second, made once in blocks of [`BLOCK`] samples
//! (20 ms) on a thread of its own, and each block is handed to every listener ([`listen`]) at
//! the moment its sound is heard, with the time its first sample is heard: a receiver lines
//! sound and pictures up by when each was sent or by the times they carry, so a block must
//! not go early or late, and its time must not move when the thread is held up a moment. While any listener wants sound the blocks
//! never stop: silence is sent when nothing plays, so a receiver's sound is ready the moment
//! something does. While none wants it (no NDI screen with its sound on, or nobody watching
//! one) nothing is copied, mixed or sent, and the thread sleeps.
//!
//! # Keeping in step
//!
//! Every chunk of samples comes with the time it is heard. An input's samples are laid end to
//! end from where its first chunk belongs, so nothing is lost or doubled between chunks,
//! however unevenly they come (a sound card asks for them in bursts). The sound card's clock
//! and the computer's are not quite the same, though, so sample by sample an input creeps
//! away from the times its chunks say. The mix follows it: about once a second it moves its
//! own clock by however much the input's chunks have come late or early, so the blocks go out
//! at the sound card's pace and no sample is ever dropped or made up to catch up. Only a
//! real break (a pause, a seek, sound that stopped and started, an input that ran out) lays
//! an input's samples down afresh at the time they say.

mod card;
mod ring;
#[cfg(target_os = "linux")]
mod shared;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, TryLockError};
use std::time::{Duration, Instant, SystemTime};

#[cfg(target_os = "linux")]
pub use card::{SoundWay, follow_display, sound_way};

/// Samples a second, of each of the mix's two channels.
pub const RATE: u32 = 48_000;

/// Samples of each channel in one block of the mix: 20 ms.
pub const BLOCK: usize = 960;

const BLOCK_FRAMES: i64 = BLOCK as i64;

/// A chunk that comes this much later than its place in its input says is the start of
/// something new (the sound stopped for a while), not a late piece of the same sound: 100 ms.
const BREAK: i64 = RATE as i64 / 10;

/// A chunk this far ahead of its place means the clock jumped: one second.
const AHEAD: i64 = RATE as i64;

/// How much sound, at most, waits in an input for its time: three seconds.
const WAITING: usize = RATE as usize * 3;

/// How often the mix's clock is moved to an input's pace: once for each second of its sound.
const PACE_EVERY: usize = RATE as usize;

/// The mix falls this far behind the clock (its thread was held up) before it gives up what
/// it missed rather than send it late: five blocks.
const BEHIND: f64 = BLOCK as f64 * 5.0;

/// How long after a rodio output hands samples to the sound card they count as heard. The
/// card plays them a little later than it takes them, and the pictures reach NDI a little
/// after they are drawn; a block also can't go out before it is full. Measured on a Mac with
/// a clip that beeps on a flash and sp-ndi's `sync` example: at this, the beep reaches a
/// receiver within a few milliseconds of its flash on average (a picture's time either way,
/// from one flash to the next). Another system's pictures may take longer or less.
const OUTPUT_DELAY: Duration = Duration::from_millis(60);

/// How long a chunk from a tapped output is: 10 ms.
const CHUNKS_A_SECOND: u32 = 100;

/// A tapped output that has played nothing for this many chunks (a second) stops handing its
/// silence over, until it plays again.
const QUIET_CHUNKS: u32 = CHUNKS_A_SECOND;

/// Makes one input's samples stereo at [`RATE`]: one channel goes to both sides, the first two
/// of several are kept, and another rate is brought to the mix's by drawing a straight line
/// between each two samples.
#[derive(Debug)]
struct Conform {
    rate: u32,
    channels: u16,
    /// The frame before the next to come, and how far past it the next output sample lies,
    /// as a part of the way to that next frame.
    before: Option<[f32; 2]>,
    along: f64,
}

impl Conform {
    fn new(rate: u32, channels: u16) -> Conform {
        Conform { rate, channels, before: None, along: 0.0 }
    }

    fn feed(&mut self, samples: &[f32], out: &mut VecDeque<[f32; 2]>) {
        let channels = usize::from(self.channels.max(1));
        let frames = samples.chunks_exact(channels).map(|frame| [frame[0], *frame.get(1).unwrap_or(&frame[0])]);
        if self.rate == RATE {
            out.extend(frames);
            return;
        }
        let step = f64::from(self.rate) / f64::from(RATE);
        for frame in frames {
            let Some(before) = self.before.replace(frame) else { continue };
            while self.along < 1.0 {
                let along = self.along as f32;
                out.push_back([before[0] + (frame[0] - before[0]) * along, before[1] + (frame[1] - before[1]) * along]);
                self.along += step;
            }
            self.along -= 1.0;
        }
    }
}

/// One source of sound in the mix: its samples waiting for their time.
#[derive(Debug)]
struct Input {
    id: u64,
    /// How loud it goes into the mix (an `f32`'s bits), read as each block is made.
    gain: Arc<AtomicU32>,
    conform: Conform,
    waiting: VecDeque<[f32; 2]>,
    /// Where in the mix the first waiting sample goes; with none waiting, where the next goes.
    front: i64,
    /// False until its first chunk, and again once it has run out or been flushed: the next
    /// chunk starts afresh, at the time it says.
    running: bool,
    /// How late its chunks have come at the worst since the mix's clock was last moved, in
    /// samples (negative: all early), and how much sound that was.
    latest: Option<i64>,
    since_paced: usize,
}

/// The mix, apart from the threads and the clock: told the time, so it can be tested alone.
/// Times are counted from when the mix was made.
#[derive(Debug)]
pub struct Mix {
    inputs: Vec<Input>,
    /// How many samples have gone out: where the next block starts.
    sent: i64,
    /// The sample that goes out at time zero: a moment's place is its seconds times [`RATE`]
    /// plus this, which moves as the mix follows the pace of the sound card.
    shift: f64,
}

impl Default for Mix {
    fn default() -> Mix {
        Mix::new()
    }
}

impl Mix {
    pub fn new() -> Mix {
        Mix { inputs: Vec::new(), sent: 0, shift: 0.0 }
    }

    /// Where in the mix the sound heard at a moment goes.
    fn place(&self, at: Duration) -> f64 {
        at.as_secs_f64() * f64::from(RATE) + self.shift
    }

    /// Begins at a moment, with nothing waiting: for when somebody starts to listen.
    pub fn begin(&mut self, now: Duration) {
        self.inputs.clear();
        self.shift = 0.0;
        self.sent = self.place(now).floor() as i64;
    }

    /// When the next block is due: when the last of its sound is heard.
    pub fn due(&self) -> Duration {
        Duration::from_secs_f64((((self.sent + BLOCK_FRAMES) as f64 - self.shift) / f64::from(RATE)).max(0.0))
    }

    /// Takes a chunk of an input's sound: `samples` with its channels side by side, at `rate`,
    /// the first of them heard at `heard`. `gain` is how loud the input goes into the mix,
    /// which may change afterwards.
    pub fn feed(&mut self, id: u64, gain: &Arc<AtomicU32>, rate: u32, channels: u16, samples: &[f32], heard: Duration) {
        if rate == 0 || channels == 0 {
            return;
        }
        let want = self.place(heard).round() as i64;
        let sent = self.sent;
        let at = match self.inputs.iter().position(|input| input.id == id) {
            Some(at) => at,
            None => {
                self.inputs.push(Input {
                    id,
                    gain: gain.clone(),
                    conform: Conform::new(rate, channels),
                    waiting: VecDeque::new(),
                    front: want,
                    running: false,
                    latest: None,
                    since_paced: 0,
                });
                self.inputs.len() - 1
            }
        };
        // The first input with sound sets the pace; the others follow it.
        let leads = !self.inputs[..at].iter().any(|input| input.running);
        let input = &mut self.inputs[at];
        if input.conform.rate != rate || input.conform.channels != channels {
            input.conform = Conform::new(rate, channels);
        }
        let next = input.front + input.waiting.len() as i64;
        let late = want - next;
        if !input.running || !(-AHEAD..=BREAK).contains(&late) {
            // Afresh, at the time it says. What waited before a jump back is let go; a gap
            // before a jump on is left silent.
            if want < next {
                input.waiting.clear();
                input.front = want.max(sent);
            } else if input.waiting.is_empty() {
                input.front = want.max(sent);
            } else {
                input.waiting.extend(std::iter::repeat_n([0.0; 2], (want - next) as usize));
            }
            input.conform = Conform::new(rate, channels);
            input.running = true;
            input.latest = None;
            input.since_paced = 0;
        } else if leads {
            input.latest = Some(input.latest.map_or(late, |latest| latest.max(late)));
        } else {
            // It follows another's pace for now; should it come to lead, it starts counting then.
            input.latest = None;
            input.since_paced = 0;
        }
        let before = input.waiting.len();
        input.conform.feed(samples, &mut input.waiting);
        input.since_paced += input.waiting.len() - before;
        if input.waiting.len() > WAITING {
            let over = input.waiting.len() - WAITING;
            input.waiting.drain(..over);
            input.front += over as i64;
        }
        if leads
            && input.since_paced >= PACE_EVERY
            && let Some(latest) = input.latest.take()
        {
            // The clock moves to where this input's latest chunk was exactly on time: the
            // blocks then go out at the pace its samples come, and none is lost or made up.
            input.since_paced = 0;
            self.shift -= latest as f64;
        }
    }

    /// Lets go of what waits of an input's sound: it was paused or moved, and what was handed
    /// over ahead of its time will not be heard.
    pub fn flush(&mut self, id: u64) {
        if let Some(input) = self.inputs.iter_mut().find(|input| input.id == id) {
            input.waiting.clear();
            input.running = false;
        }
    }

    /// An input has gone.
    pub fn forget(&mut self, id: u64) {
        self.inputs.retain(|input| input.id != id);
    }

    /// Only the inputs `still` says are still there are kept.
    pub fn keep(&mut self, still: impl Fn(u64) -> bool) {
        self.inputs.retain(|input| still(input.id));
    }

    /// The next block, once its time has come: when its first sample is heard, and the left
    /// channel's [`BLOCK`] samples and then the right's, every input's sound for that time
    /// added together, silence where there is none. `None` while it is not due yet.
    pub fn block(&mut self, now: Duration) -> Option<(Duration, Vec<f32>)> {
        // (A thousandth of a sample's leeway, for a time that is the block's end to the last
        // figure a clock keeps.)
        let reached = self.place(now) + 0.001;
        if reached < (self.sent + BLOCK_FRAMES) as f64 {
            return None;
        }
        if reached - self.sent as f64 > BEHIND {
            self.sent = reached.floor() as i64 - BLOCK_FRAMES;
        }
        let sent = self.sent;
        let mut planar = vec![0.0f32; BLOCK * 2];
        for input in &mut self.inputs {
            // What should have gone out already is too late to send.
            let stale = usize::try_from(sent - input.front).unwrap_or(0).min(input.waiting.len());
            input.waiting.drain(..stale);
            input.front += stale as i64;
            let Ok(skip) = usize::try_from(input.front - sent) else { continue };
            if skip >= BLOCK {
                continue;
            }
            let take = (BLOCK - skip).min(input.waiting.len());
            let gain = f32::from_bits(input.gain.load(Ordering::Relaxed));
            for (at, [left, right]) in input.waiting.drain(..take).enumerate() {
                planar[skip + at] += left * gain;
                planar[BLOCK + skip + at] += right * gain;
            }
            input.front += take as i64;
            // Run out: it has stopped, or fallen behind. Whatever comes next starts afresh,
            // and meanwhile another input sets the pace.
            if input.waiting.is_empty() {
                input.running = false;
            }
        }
        let heard = Duration::from_secs_f64(((sent as f64 - self.shift) / f64::from(RATE)).max(0.0));
        self.sent += BLOCK_FRAMES;
        Some((heard, planar))
    }
}

/// Somebody the mix is handed to, block by block: an NDI screen's sound.
pub trait Listener: Send + Sync {
    /// Whether a block handed over now would be used. Asked often; must not wait.
    fn wanted(&self) -> bool;
    /// One block, at the moment its sound has been heard: the left channel's [`BLOCK`] samples
    /// and then the right's, at [`RATE`], and the time by the computer's clock at which the
    /// first of them was heard (20 ms ago, give or take how punctually the thread ran).
    /// Called on the mix's thread; must not wait long.
    fn play(&self, planar: &[f32], heard: SystemTime);
}

/// How often the mix's thread looks whether any listener wants sound, while none does.
const LOOK_EVERY: Duration = Duration::from_millis(500);

/// How often, at least, the mix's thread takes what the inputs have handed over: twice in
/// each block's time, well inside the time their sound is held before it is due.
const TAKE_EVERY: Duration = Duration::from_millis(10);

/// Room in each input's ring: about a second of stereo sound at 48,000 samples a second.
const RING_WORDS: usize = 1 << 17;

/// The moment the mix's times are counted from.
fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

/// What an input and the mix's thread share: the ring its samples cross in, how loud it goes
/// into the mix, and how many times it has been flushed.
#[derive(Debug)]
struct Crossing {
    id: u64,
    gain: Arc<AtomicU32>,
    flushes: AtomicU32,
    ring: ring::Ring,
}

/// The app's one mix: its inputs, its listeners, and the way to wake its thread.
struct Hub {
    wake: Sender<()>,
    /// The other end, until the thread is started (by the first listener) and takes it.
    woken: Mutex<Option<Receiver<()>>>,
    /// Whether any listener wants sound now: the taps copy nothing while it is false.
    wanted: AtomicBool,
    listeners: Mutex<Vec<(u64, Arc<dyn Listener>)>>,
    /// Every input there is. Added to and taken from where inputs are made and dropped,
    /// never on a thread that plays sound.
    inputs: Mutex<Vec<Arc<Crossing>>>,
    /// Whether a listener is expected, said ahead of its coming ([`expect`]).
    expected: AtomicBool,
    ids: AtomicU64,
}

fn hub() -> &'static Hub {
    static HUB: OnceLock<Hub> = OnceLock::new();
    HUB.get_or_init(|| {
        let (wake, woken) = channel();
        epoch();
        Hub {
            wake,
            woken: Mutex::new(Some(woken)),
            wanted: AtomicBool::new(false),
            listeners: Mutex::new(Vec::new()),
            inputs: Mutex::new(Vec::new()),
            expected: AtomicBool::new(false),
            ids: AtomicU64::new(1),
        }
    })
}

/// A listener being handed the mix; dropping it stops that.
#[must_use = "the listener is handed the mix only while this is kept"]
pub struct Listening(u64);

impl Drop for Listening {
    fn drop(&mut self) {
        let hub = hub();
        if let Ok(mut listeners) = hub.listeners.lock() {
            listeners.retain(|(id, _)| *id != self.0);
        }
        let _ = hub.wake.send(());
    }
}

/// Hands the mix to a listener from now on, until what this returns is dropped. The first
/// listener starts the mix's thread; before that, nothing here costs anything.
pub fn listen(listener: impl Listener + 'static) -> Listening {
    let hub = hub();
    let id = hub.ids.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut listeners) = hub.listeners.lock() {
        listeners.push((id, Arc::new(listener)));
    }
    if let Some(woken) = hub.woken.lock().ok().and_then(|mut woken| woken.take()) {
        let started = std::thread::Builder::new().name("sound mix".to_owned()).spawn(move || run(hub, &woken));
        if let Err(problem) = started {
            crate::say_err(format_args!("The sound for NDI could not be started: {problem}"));
        }
    }
    let _ = hub.wake.send(());
    Listening(id)
}

/// Whether anybody is being handed the mix at all, wanted this moment or not (an NDI screen
/// has its sound on), or is expected to be. A player that must go out of its way to hand its
/// sound over only does so when this says there is someone to hand it to.
pub fn listened() -> bool {
    let hub = hub();
    hub.expected.load(Ordering::Relaxed) || hub.listeners.lock().is_ok_and(|listeners| !listeners.is_empty())
}

/// Says whether a listener is on its way (a screen is set to send sound, and its source is
/// being started on another thread), so that a player opened meanwhile hands its sound over.
pub fn expect(listener: bool) {
    hub().expected.store(listener, Ordering::Relaxed);
}

/// What the mix's thread knows of an input: how many flushes it has acted on, and how many
/// pieces it has seen left out of the ring.
struct Seen {
    id: u64,
    flushes: u32,
    lost: u64,
}

/// Takes what every input has handed over into the mix, in the order each handed it over;
/// lets go of what a flushed input had waiting, and of inputs that have gone. With `keep`
/// false everything waiting is let go instead (the mix is only beginning).
fn take_in(hub: &Hub, mix: &mut Mix, seen: &mut Vec<Seen>, samples: &mut Vec<f32>, keep: bool) {
    let inputs: Vec<Arc<Crossing>> = hub.inputs.lock().map(|inputs| inputs.clone()).unwrap_or_default();
    seen.retain(|seen| inputs.iter().any(|input| input.id == seen.id));
    mix.keep(|id| inputs.iter().any(|input| input.id == id));
    for input in &inputs {
        let flushes = input.flushes.load(Ordering::Relaxed);
        let at = seen.iter().position(|seen| seen.id == input.id).unwrap_or_else(|| {
            seen.push(Seen { id: input.id, flushes, lost: input.ring.lost() });
            seen.len() - 1
        });
        if !keep || seen[at].flushes != flushes {
            seen[at].flushes = flushes;
            input.ring.clear();
            mix.flush(input.id);
            continue;
        }
        while let Some(piece) = input.ring.take(samples) {
            mix.feed(input.id, &input.gain, piece.rate, piece.channels, samples, Duration::from_micros(piece.heard));
        }
        // Pieces left out (this thread was held up too long): the sound starts afresh after
        // the hole, rather than closing it up and running early.
        let lost = input.ring.lost();
        if lost != seen[at].lost {
            seen[at].lost = lost;
            mix.flush(input.id);
        }
    }
}

/// The mix's thread: sleeps while nobody wants sound, and otherwise hands every listener that
/// does a block each 20 ms.
fn run(hub: &Hub, woken: &Receiver<()>) {
    let began = epoch();
    let mut mix = Mix::new();
    let mut mixing = false;
    let (mut seen, mut samples) = (Vec::new(), Vec::new());
    loop {
        // The listeners as they are now, asked and handed their blocks without holding the
        // list: whoever adds or takes one away (the thread drawing the screens) never waits
        // for a block being sent.
        let listeners: Vec<Arc<dyn Listener>> = hub
            .listeners
            .lock()
            .map(|listeners| listeners.iter().map(|(_, listener)| listener.clone()).collect())
            .unwrap_or_default();
        let (any, wanted) = (!listeners.is_empty(), listeners.iter().any(|listener| listener.wanted()));
        hub.wanted.store(wanted, Ordering::Relaxed);
        if !wanted {
            mixing = false;
            // With no listener at all there is nothing to look for until one is added.
            let told = if any { woken.recv_timeout(LOOK_EVERY).map_err(|_| ()) } else { woken.recv().map_err(|_| ()) };
            if told.is_ok() {
                while woken.try_recv().is_ok() {}
            }
            continue;
        }
        if !mixing {
            mixing = true;
            mix.begin(began.elapsed());
            // Whatever the inputs handed over when sound was last wanted is long gone by.
            take_in(hub, &mut mix, &mut seen, &mut samples, false);
        }
        match woken.recv_timeout(mix.due().saturating_sub(began.elapsed()).min(TAKE_EVERY)) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        take_in(hub, &mut mix, &mut seen, &mut samples, true);
        while let Some((heard, block)) = mix.block(began.elapsed()) {
            // The block's time by the computer's clock, worked out from what that clock says
            // now: the pictures' times are read off the same clock as they are sent.
            let (now, clock) = (began.elapsed(), SystemTime::now());
            let heard = if heard <= now { clock - (now - heard) } else { clock + (heard - now) };
            for listener in listeners.iter().filter(|listener| listener.wanted()) {
                listener.play(&block, heard);
            }
        }
    }
}

/// One input of the mix: something that plays sound hands its samples over here as it plays
/// them, from the very thread that plays them. Cheap to keep while nobody listens. Dropping
/// it takes its sound out.
///
/// [`Feed::wanted`] and [`Feed::push`] are made for a sound card's thread: they never wait,
/// take no lock, ask for no memory and call nothing in the system but its clock's reading.
/// What is pushed crosses to the mix's thread in a ring of fixed size (see `ring`); should
/// the ring be full, the piece is left out of the mix and the thread goes straight on.
/// One thread at a time pushes to a feed. Making, flushing and dropping one are for other
/// threads.
#[derive(Debug)]
pub struct Feed {
    crossing: Arc<Crossing>,
}

impl Default for Feed {
    fn default() -> Feed {
        Feed::new()
    }
}

impl Feed {
    pub fn new() -> Feed {
        let hub = hub();
        let crossing = Arc::new(Crossing {
            id: hub.ids.fetch_add(1, Ordering::Relaxed),
            gain: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            flushes: AtomicU32::new(0),
            ring: ring::Ring::new(RING_WORDS),
        });
        if let Ok(mut inputs) = hub.inputs.lock() {
            inputs.push(crossing.clone());
        }
        Feed { crossing }
    }

    /// Whether anybody wants sound now. While nobody does, there is no need to copy samples
    /// to hand over. Never waits: asked from the threads that play the sound.
    pub fn wanted() -> bool {
        hub().wanted.load(Ordering::Relaxed)
    }

    /// Hands over samples, their channels side by side, at `rate`, the first of them heard at
    /// `heard` (now, or a little ahead). Never waits (see [`Feed`]). They are added to the
    /// mix as they are but for [`Feed::set_gain`]: hand over what is heard, after the
    /// operator's volume.
    pub fn push(&self, rate: u32, channels: u16, heard: Instant, samples: impl ExactSizeIterator<Item = f32>) {
        if !Feed::wanted() {
            return;
        }
        let heard = u64::try_from(heard.saturating_duration_since(epoch()).as_micros()).unwrap_or(u64::MAX);
        self.crossing.ring.put(ring::Piece { rate, channels, heard }, samples);
    }

    /// How loud this input goes into the mix from now on (1 as it is, 0 silent), for a
    /// player whose volume is applied after its samples are handed over. It takes hold at
    /// once, for samples handed over ahead of their time too.
    pub fn set_gain(&self, gain: f32) {
        self.crossing.gain.store(gain.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// What was handed over ahead of its time will not be heard after all (the player was
    /// paused or moved): it is let go.
    pub fn flush(&self) {
        self.crossing.flushes.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Ok(mut inputs) = hub().inputs.lock() {
            inputs.retain(|input| input.id != self.crossing.id);
        }
    }
}

/// The computer's sound output, opened for something to play through, and tapped: what it
/// plays is also an input of the mix. The speakers get the same samples as without the tap.
///
/// It is the output the computer sends its sound to, whichever that is: a keeper on a thread of
/// its own ([`Keeper`]) opens it, moves what plays over when the computer's choice changes, and
/// opens another when the one in use goes away (a TV switched off, a mixer unplugged) or breaks.
/// On Linux every `Output` is a part of one opening, shared while any is held ([`shared`]).
/// The mixer and its rate stay the same all along, so whatever plays notices none of it.
pub struct Output {
    /// Dropped, it ends the keeper, which closes the output (on Linux once nothing else plays
    /// through it).
    _hold: Box<dyn std::any::Any + Send + Sync>,
    mixer: rodio::mixer::Mixer,
    rate: u32,
    gone: Gone,
    heard: HeardNow,
}

/// Since when an output has had nothing to play through, while it hasn't.
type Gone = Arc<Mutex<Option<Instant>>>;

/// Holds the thread that keeps an output: let go, that ends, and closes the output.
struct Hold {
    end: Option<std::sync::mpsc::SyncSender<()>>,
    keeper: std::thread::Thread,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.end = None;
        self.keeper.unpark();
    }
}

/// Whether the [`Hold`] with the other end of `held` was let go.
fn let_go(held: &Receiver<()>) -> bool {
    held.try_recv() == Err(TryRecvError::Disconnected)
}

/// What the log is told of streams that stopped and went on by themselves: how many since the last
/// line, and when that was.
#[derive(Default)]
struct Stops {
    unsaid: u32,
    said: Option<Instant>,
}

impl Stops {
    fn say(&mut self, missed: Duration) {
        if self.said.is_some_and(|at| at.elapsed() < SAID_APART) {
            self.unsaid += 1;
            return;
        }
        let more = match std::mem::take(&mut self.unsaid) {
            0 => String::new(),
            more => format!("; {more} times more since the last line"),
        };
        self.said = Some(Instant::now());
        say(&format!("the sound output stopped for {} ms and went on by itself{more}", missed.as_millis()));
    }
}

/// How long after the sound card's thread takes sound it is heard, where that is known (see
/// [`Output::heard_after`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    /// A sample's, on average.
    pub mean: Duration,
    /// The first sample's of a block the card takes.
    pub block: Duration,
}

impl Heard {
    /// For a card opened with a buffer of `buffer` frames at `rate`, taken a quarter at a
    /// time: the card wakes its thread when a quarter has room, which fills the buffer again,
    /// so the first sample of a block waits three quarters of the buffer, and the samples of a
    /// block half a quarter more on average.
    pub fn of_buffer(buffer: u32, rate: u32) -> Heard {
        Heard::of(buffer, buffer / 4, rate)
    }

    /// For a card opened with a buffer of `buffer` frames at `rate`, taken `period` frames at a
    /// time, its thread woken when that much has room: the first sample of a block waits the
    /// rest of the buffer, and the samples of a block half a block more on average.
    pub fn of(buffer: u32, period: u32, rate: u32) -> Heard {
        let seconds = |frames: f64| Duration::from_secs_f64(frames.max(0.0) / f64::from(rate.max(1)));
        let (buffer, period) = (f64::from(buffer), f64::from(period));
        Heard { mean: seconds(buffer - period / 2.0), block: seconds(buffer - period) }
    }
}

/// [`Output::heard_after`] as it is now, for a thread that doesn't hold the output. It takes no
/// lock.
#[derive(Clone)]
pub struct HeardNow(Arc<AtomicU64>);

/// Not known: longer than any time a [`HeardNow`] holds (each of the two in microseconds, the
/// mean in the upper half).
const NOT_KNOWN: u64 = u64::MAX;

impl Default for HeardNow {
    fn default() -> HeardNow {
        HeardNow(Arc::new(AtomicU64::new(NOT_KNOWN)))
    }
}

impl HeardNow {
    pub fn get(&self) -> Option<Heard> {
        let packed = self.0.load(Ordering::Relaxed);
        let time = |micros: u64| Duration::from_micros(micros & u64::from(u32::MAX));
        (packed != NOT_KNOWN).then(|| Heard { mean: time(packed >> 32), block: time(packed) })
    }

    #[cfg(any(target_os = "linux", test))]
    fn set(&self, heard: Option<Heard>) {
        let micros = |time: Duration| u64::try_from(time.as_micros()).map_or(0, |us| us.min(u64::from(u32::MAX) - 1));
        self.0
            .store(heard.map_or(NOT_KNOWN, |heard| micros(heard.mean) << 32 | micros(heard.block)), Ordering::Relaxed);
    }
}

/// The sound card's buffer on a display's planes (a Room box), in frames: 2048, 43 ms at
/// 48 kHz, taken a quarter at a time. ALSA's usual for the app (cpal's) is 100 ms taken
/// 25 ms at a time, which a Raspberry Pi's HDMI played 69 to 99 ms after the app handed it
/// over: a video's sound came that much after its pictures, and a live source's after its own.
/// A quarter (10.7 ms) is still three quarters of the buffer, 32 ms, ahead of the card when the
/// thread that fills it is woken.
pub const ROOM_BUFFER: u32 = 2048;

impl Output {
    /// Opens the sound output the computer uses now. A computer that has none, or one that can't
    /// be opened, is no error: what plays is heard once there is one (see [`Output::gone`]).
    /// On a Room box with only keys on displays it is: no sound is to be heard there.
    pub fn open() -> Result<Output, String> {
        #[cfg(test)]
        if let Some(fake) = tests::STAND_IN.with_borrow(Clone::clone) {
            return Output::on(move || fake);
        }
        #[cfg(target_os = "linux")]
        {
            shared::open()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Output::on(System::default)
        }
    }

    /// Opens the output of a computer made on the keeper's own thread.
    #[cfg(any(not(target_os = "linux"), test))]
    fn on<C: Computer>(computer: impl FnOnce() -> C + Send + 'static) -> Result<Output, String> {
        let (tell, answer) = std::sync::mpsc::sync_channel(1);
        let (hold, held) = std::sync::mpsc::sync_channel::<()>(0);
        let keeper = std::thread::Builder::new()
            .name("sound-output".to_owned())
            .spawn(move || {
                let (mut keeper, mixer) = Keeper::start(computer());
                if tell.send((mixer, keeper.kept.rate, keeper.gone.clone())).is_ok() {
                    keeper.run(&held);
                }
            })
            .map_err(|problem| format!("could not start the sound output's thread: {problem}"))?;
        let (mixer, rate, gone) = answer.recv().map_err(|_| "the sound output's thread ended".to_owned())?;
        let hold = Hold { end: Some(hold), keeper: keeper.thread().clone() };
        Ok(Output { _hold: Box::new(hold), mixer, rate, gone, heard: HeardNow::default() })
    }

    /// Where to add a source made at this output's rate.
    pub fn mixer(&self) -> &rodio::mixer::Mixer {
        &self.mixer
    }

    /// The rate the output was first opened at: samples a second. A source made at this rate is
    /// played as it is, with nothing converted on the sound card's thread, for as long as the
    /// output in use takes that rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How long nothing has been heard for want of a sound output (the computer has none now, or
    /// none that opens); `None` while there is one.
    pub fn gone(&self) -> Option<Duration> {
        gone_for(&self.gone)
    }

    /// Whether that is so on purpose, and no output is missing: a Room box with only keys on
    /// displays, whose cards never carry the sound.
    pub fn withheld(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.gone().is_some() && shared::withheld()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// How long after the sound card's thread takes sound it is heard, where that is known:
    /// on a display's planes (a Room box), where the card is opened with a buffer of a known
    /// size ([`ROOM_BUFFER`]). `None` elsewhere. It is the card's in use now; with none, the
    /// last one's, or what one will have.
    pub fn heard_after(&self) -> Option<Heard> {
        self.heard.get()
    }
}

fn gone_for(gone: &Gone) -> Option<Duration> {
    gone.lock().unwrap_or_else(PoisonError::into_inner).map(|since| since.elapsed())
}

/// Notes that there is nothing to play through (since when, if that isn't new), or that there is.
fn set_gone(gone: &Gone, now: bool) {
    let mut since = gone.lock().unwrap_or_else(PoisonError::into_inner);
    *since = if now { since.or_else(|| Some(Instant::now())) } else { None };
}

/// Runs `open`, where a sound library that panics (on Windows, over the name of an output that
/// went away just as it was opened) is an output that can't be opened, and not the end of the
/// thread that keeps it.
fn catch_panic<T>(open: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(open))
        .unwrap_or_else(|_| Err("the sound library gave up on it".to_owned()))
}

/// The time as an output's keeper, its stream and a video's clock take it: a test may set it.
pub(crate) fn now() -> Instant {
    #[cfg(test)]
    if let Some(at) = tests::OWN_TIME.get() {
        return at;
    }
    Instant::now()
}

#[cfg(any(not(target_os = "linux"), test))]
fn since(at: Instant) -> Duration {
    now().saturating_duration_since(at)
}

/// What the app does with a line about the sound outputs (it goes in its log).
static LOG: OnceLock<fn(&str)> = OnceLock::new();

/// Sends the lines about the sound outputs (opened, gone, moved to another) to the app's log.
pub fn log_with(log: fn(&str)) {
    let _ = LOG.set(log);
}

fn say(line: &str) {
    match LOG.get() {
        Some(log) => log(line),
        None => crate::say_err(line),
    }
}

/// A wait for the computer's sound output to be seen running, before an audio track opens it
/// ([`Output::open`]). On a Mac whose output can't start (its display asleep, a TV switched off),
/// opening it holds the thread that opens it in `AudioDeviceStart` for seconds, and nothing is
/// heard after: so it is opened once the output check that videos with sound wait on has seen it
/// running (`mac::OutputWait`). Elsewhere it never waits.
pub struct OutputWait {
    #[cfg(target_os = "macos")]
    wait: crate::mac::OutputWait,
}

impl OutputWait {
    pub fn begin() -> OutputWait {
        OutputWait {
            #[cfg(target_os = "macos")]
            wait: crate::mac::OutputWait::begin_sound(),
        }
    }

    /// Whether the output may be opened now for the track named `name`: `None` once it has been
    /// seen running (or that can't be found out; at once off a Mac), otherwise how soon to look
    /// again. And what to put in the log, once each: that it waits, after a moment, and when it
    /// stops.
    #[cfg(target_os = "macos")]
    pub fn look(&mut self, name: &str) -> (Option<Duration>, Option<String>) {
        self.wait.look(name)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn look(&mut self, _name: &str) -> (Option<Duration>, Option<String>) {
        (None, None)
    }
}

/// What the sound library's thread said was wrong with a stream since its keeper last looked:
/// the first of it, and how many times it told of something.
type Broken = Arc<Mutex<Told>>;

#[derive(Default)]
struct Told {
    first: Option<String>,
    times: u32,
}

/// How often an output's keeper looks how its stream does.
const KEEPER_LOOKS: Duration = Duration::from_millis(100);

/// How often it looks while there is no stream: it takes the sound in the output's place then
/// ([`Kept::keep_up`]), a little at a time.
const KEEPER_STANDS_IN: Duration = Duration::from_millis(10);

/// How often an output's keeper asks which output the computer sends its sound to.
#[cfg(any(not(target_os = "linux"), test))]
const DEFAULT_LOOKS: Duration = Duration::from_millis(500);

/// This many looks in a row with nothing taken, and no output for the computer to send its sound
/// to, and the stream's own is gone.
const GONE_LOOKS: u32 = 5;

/// The least time from one opening of an output to the next.
const OPENED_AGAIN_APART: Duration = Duration::from_secs(1);

/// The most time from one opening of an output to the next, for one that can't be opened (see
/// [`wait_after`]).
const OPENED_AGAIN_MOST: Duration = Duration::from_secs(30);

/// The same while another output plays meanwhile: only the computer's own is tried then, which
/// costs little, and the room should hear the sound where it belongs again soon.
#[cfg(any(not(target_os = "linux"), test))]
const BACK_WITHIN: Duration = Duration::from_secs(5);

/// How long the computer's own output has to open again after it broke, before another takes the
/// sound: one held up for a moment (its driver starting again) never sends it elsewhere.
#[cfg(any(not(target_os = "linux"), test))]
const ANOTHER_AFTER: Duration = Duration::from_secs(2);

/// A line of one kind about an output that keeps breaking is written out at most once in this
/// long.
const SAID_APART: Duration = Duration::from_secs(60);

/// The most of what was missed that is let go of at once (see [`Kept::keep_up`]). Of more than this
/// (a computer that slept) the rest is let go of the next time, a few milliseconds on.
const CATCH_UP_MOST: Duration = Duration::from_secs(60);

/// The most of what was missed that is let go of at all: of a computer that slept for hours the
/// rest is forgotten, as reading hours of sound would keep it busy, and silent, long after it woke.
const MISSED_MOST: Duration = Duration::from_secs(600);

/// A video's sound doesn't begin in a stretch longer than this that is let go at once: its first
/// sample, and its clock, would be that far from the present.
const BEGINS_WITHIN: Duration = Duration::from_millis(30);

/// How long sound takes to fade out before it moves to another output, and to come in on one
/// opened after the first, so that neither clicks.
pub(crate) const FADE: Duration = Duration::from_millis(10);

/// How long an output being left has to fade out: one that takes no more sound never does.
#[cfg(any(not(target_os = "linux"), test))]
const LEAVES_WITHIN: Duration = Duration::from_millis(200);

/// A stream that asks for sound this much later than it was due had stopped, and goes on by itself
/// (a display with the speakers in it asleep, a computer held up, an output on its way to
/// another). One a little late plays from its buffer meanwhile; this late, it has run dry.
const STOPPED: Duration = Duration::from_millis(100);

/// The frames asked for from which a stream has begun to take sound: a converter to its rate takes
/// a few ahead as it is made.
const BEGUN: u64 = 32;

/// What is asked for closer together than this is of one part, taken at once.
const ONE_PART: Duration = Duration::from_millis(2);

/// How far ahead of a stream the sound is taken for it to begin in. More than most ask for at a
/// time, and with the time between two looks ([`KEEPER_STANDS_IN`]) less than [`BEGINS_WITHIN`], so
/// that it goes into the mix as ever.
const OFFERED_AHEAD: Duration = Duration::from_millis(15);

/// How long an output opened to take over has to begin taking sound before the one in use leaves,
/// and before a video that starts meanwhile goes by the clock, unheard.
pub(crate) const STARTS_WITHIN: Duration = Duration::from_secs(1);

/// How long an output that was left stays open, to play what it had already taken.
#[cfg(any(not(target_os = "linux"), test))]
const PLAYS_OUT: Duration = Duration::from_millis(100);

/// The channels and rate for what plays when there was no output to go by.
const FORM_WITHOUT_OUTPUT: Form = Form { channels: 2, rate: RATE };

/// How many channels sound has, and its samples a second.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Form {
    channels: u16,
    rate: u32,
}

/// What an output's keeper asks of the computer: [`System`], or a test's stand-in.
#[cfg(any(not(target_os = "linux"), test))]
trait Computer {
    /// An open output, playing; closed when it is dropped.
    type Stream;
    /// Which output the computer sends its sound to.
    type Id: Clone + PartialEq;
    /// Told of this many errors while they keep coming, look after look, a stream is broken.
    /// Fewer, followed by a look with none, are errors it went on from by itself.
    const ERRORS_END: u32;
    /// A stream that took nothing for this many looks is broken though nothing was told.
    const STALLED_LOOKS: Option<u32>;

    /// Its speakers get silence, whatever plays.
    fn silent(&self) -> bool;

    fn default_output(&mut self) -> Option<Self::Id>;

    /// Whether the default output may be opened now, or has to be seen running first.
    fn may_open(&mut self) -> bool;

    /// Nothing is to be opened after all.
    fn stays(&mut self);

    /// Opens the default output, in this `form` if it can, otherwise in its own; or, with `any`,
    /// another output if the default can't be opened. Errors told of it later go to `broken`.
    fn open(&mut self, form: Option<Form>, any: bool, broken: &Broken) -> Result<Opened<Self::Stream>, String>;

    fn play(stream: &Self::Stream, what: Reader);

    /// [`Computer::open`], a panic in it caught.
    fn try_open(&mut self, form: Option<Form>, any: bool, broken: &Broken) -> Result<Opened<Self::Stream>, String> {
        catch_panic(|| self.open(form, any, broken))
    }
}

#[cfg(any(not(target_os = "linux"), test))]
struct Opened<S> {
    stream: S,
    form: Form,
    name: String,
    /// It is the default output, not another in its place.
    default: bool,
}

/// The computer's own outputs, through the sound library.
#[cfg(not(target_os = "linux"))]
#[derive(Default)]
struct System {
    /// Holds the output running, once seen to run, until it is opened.
    #[cfg(target_os = "macos")]
    wait: Option<crate::mac::OutputWait>,
}

/// The computer's default output, told apart from another by the system's own name for it.
#[cfg(windows)]
#[derive(Clone)]
struct DefaultOutput(rodio::cpal::Device);

#[cfg(windows)]
impl PartialEq for DefaultOutput {
    fn eq(&self, other: &DefaultOutput) -> bool {
        use rodio::cpal::platform::DeviceInner::Wasapi;
        let (Wasapi(one), Wasapi(other)) = (self.0.as_inner(), other.0.as_inner());
        one == other
    }
}

#[cfg(not(target_os = "linux"))]
impl Computer for System {
    type Stream = rodio::OutputStream;

    #[cfg(target_os = "macos")]
    type Id = u32;
    #[cfg(windows)]
    type Id = DefaultOutput;

    /// On Windows the library's thread tells of one error (the output was unplugged, or its
    /// format changed) and ends; on a Mac an output taken away is told of once.
    const ERRORS_END: u32 = 1;

    #[cfg(windows)]
    const STALLED_LOOKS: Option<u32> = Some(20);
    /// A Mac's output takes nothing while its display sleeps, and goes on by itself: closing it
    /// then would wait on the display.
    #[cfg(not(windows))]
    const STALLED_LOOKS: Option<u32> = None;

    /// A test copy (`SOFTPRESENTER_QUIET`) is never heard in the room.
    fn silent(&self) -> bool {
        std::env::var_os("SOFTPRESENTER_QUIET").is_some()
    }

    #[cfg(target_os = "macos")]
    fn default_output(&mut self) -> Option<u32> {
        crate::mac::default_sound_output()
    }

    #[cfg(windows)]
    fn default_output(&mut self) -> Option<DefaultOutput> {
        use rodio::cpal::traits::HostTrait;
        rodio::cpal::default_host().default_output_device().map(DefaultOutput)
    }

    /// A Mac's output that can't start (a display asleep) holds whoever opens it, and the
    /// system's player with it, for seconds: it is opened once it has been seen running.
    #[cfg(target_os = "macos")]
    fn may_open(&mut self) -> bool {
        let wait = self.wait.get_or_insert_with(crate::mac::OutputWait::begin_sound);
        let (again, note) = wait.look("What plays");
        if let Some(note) = note {
            say(&note);
        }
        again.is_none()
    }

    #[cfg(not(target_os = "macos"))]
    fn may_open(&mut self) -> bool {
        true
    }

    fn stays(&mut self) {
        #[cfg(target_os = "macos")]
        {
            self.wait = None;
        }
    }

    fn open(&mut self, form: Option<Form>, any: bool, broken: &Broken) -> Result<Opened<Self::Stream>, String> {
        use rodio::OutputStreamBuilder;
        use rodio::cpal::traits::{DeviceTrait, HostTrait};

        let told = broken.clone();
        let tells = move |problem: rodio::cpal::StreamError| {
            let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
            told.first.get_or_insert_with(|| problem.to_string());
            told.times += 1;
        };
        let host = rodio::cpal::default_host();
        let default = host.default_output_device().ok_or_else(|| "the computer has no sound output".to_owned());
        let opened = default.and_then(|device| {
            let builder = || OutputStreamBuilder::from_device(device.clone());
            let own = builder().map_err(|problem| problem.to_string())?.with_error_callback(tells.clone());
            let asked = form.and_then(|form| {
                let builder = builder().ok()?.with_channels(form.channels).with_sample_rate(form.rate);
                builder.with_error_callback(tells.clone()).open_stream().ok()
            });
            let stream = asked.map_or_else(|| own.open_stream().map_err(|problem| problem.to_string()), Ok)?;
            Ok((stream, device.name().unwrap_or_default(), true))
        });
        // The other ways and then the other outputs, as the sound library's own opening of "the
        // default output" goes.
        let (mut stream, name, default) = opened.or_else(|first| {
            let fallback = |device: rodio::cpal::Device| {
                let builder = OutputStreamBuilder::from_device(device.clone()).ok()?;
                let stream = builder.with_error_callback(tells.clone()).open_stream_or_fallback().ok()?;
                Some((stream, device.name().unwrap_or_default()))
            };
            if !any {
                return Err(first);
            }
            if let Some((stream, name)) = host.default_output_device().and_then(fallback) {
                return Ok((stream, name, true));
            }
            let mut others = host.output_devices().ok().into_iter().flatten();
            others.find_map(fallback).map(|(stream, name)| (stream, name, false)).ok_or(first)
        })?;
        #[cfg(target_os = "macos")]
        {
            self.wait = None;
        }
        stream.log_on_drop(false);
        let form = Form { channels: stream.config().channel_count(), rate: stream.config().sample_rate() };
        Ok(Opened { stream, form, name, default })
    }

    fn play(stream: &Self::Stream, what: Reader) {
        stream.mixer().add(what);
    }
}

/// Keeps something to play through open for as long as an [`Output`] is held.
///
/// - The computer sends its sound to another output now: that one is opened beside the one in
///   use, which fades out, hands what plays over where it stands, and is closed. If it can't be
///   opened, the one in use plays on.
/// - The output in use went away or broke: it is closed, and the computer's present one opened.
///   Should that one not open, it has [`ANOTHER_AFTER`]; then any other takes the sound, and it
///   goes back as soon as the computer's own opens ([`BACK_WITHIN`]).
/// - There is none, or none that opens: it is tried again less and less often ([`wait_after`]),
///   and as soon as the computer has another. Meanwhile the keeper takes the sound in its place,
///   as fast as it would have been played ([`Kept::keep_up`]).
#[cfg(any(not(target_os = "linux"), test))]
struct Keeper<C: Computer> {
    computer: C,
    kept: Kept,
    gone: Gone,
    open: Option<Open<C>>,
    /// Which output the computer sends its sound to, and when that was asked.
    default: Option<C::Id>,
    asked: Instant,
    /// The default when an opening was last tried, when that one ended, and the wait after it.
    tried: Option<C::Id>,
    tried_at: Option<Instant>,
    apart: Duration,
    /// The failure since the last opening that worked has been said.
    said: bool,
    /// Openings that worked since the last written out, and when that was; and when an error a
    /// stream went on from was.
    unsaid: u32,
    opened_said: Option<Instant>,
    went_on_said: Option<Instant>,
    stops: Stops,
}

/// What the log says of an output that isn't the default.
#[cfg(any(not(target_os = "linux"), test))]
const INSTEAD: &str = "; it isn't the computer's own, which could not be opened and is tried again";

#[cfg(any(not(target_os = "linux"), test))]
struct Open<C: Computer> {
    /// Held, and never asked anything: the output is closed as it is dropped.
    _stream: C::Stream,
    broken: Broken,
    /// The default it is; `None` for another opened in its place, so that it is still looked for.
    default: Option<C::Id>,
    /// Errors told by the look before, short of a broken stream yet.
    seen: u32,
    /// How many chunks had been taken at the look before, and the looks since one was.
    chunks: u64,
    idle: u32,
}

#[cfg(any(not(target_os = "linux"), test))]
impl<C: Computer> Open<C> {
    fn new(stream: C::Stream, broken: Broken, default: Option<C::Id>) -> Open<C> {
        Open { _stream: stream, broken, default, seen: 0, chunks: 0, idle: 0 }
    }
}

#[cfg(any(not(target_os = "linux"), test))]
impl<C: Computer> Keeper<C> {
    /// Opens the default output, and gives the mixer for what plays in it.
    fn start(mut computer: C) -> (Keeper<C>, rodio::mixer::Mixer) {
        let default = computer.default_output();
        let broken = Broken::default();
        let opened = computer.try_open(None, true, &broken);
        let form = opened.as_ref().map_or(FORM_WITHOUT_OUTPUT, |opened| opened.form);
        let (mixer, mixed) = rodio::mixer::mixer(form.channels, form.rate);
        let tap = Tap::new(mixed, form.channels, form.rate, computer.silent());
        let kept = Kept::new(tap, form.channels, form.rate);
        let mut keeper = Keeper {
            computer,
            kept,
            gone: Gone::default(),
            open: None,
            default: default.clone(),
            asked: now(),
            tried: default.clone(),
            tried_at: None,
            apart: OPENED_AGAIN_APART,
            said: false,
            unsaid: 0,
            opened_said: None,
            went_on_said: None,
            stops: Stops::default(),
        };
        match opened {
            Ok(Opened { stream, name, default: is_default, .. }) => {
                C::play(&stream, keeper.kept.next_reader());
                let instead = if is_default { "" } else { INSTEAD };
                say(&format!("sound output opened: {name}, {} Hz, {} channels{instead}", form.rate, form.channels));
                keeper.open = Some(Open::new(stream, broken, default.filter(|_| is_default)));
                keeper.tried_at = (!is_default).then(now);
            }
            Err(problem) => {
                keeper.kept.nobody_reads();
                keeper.tried_at = Some(now());
                keeper.said = true;
                set_gone(&keeper.gone, true);
                say(&format!("no sound output could be opened, so nothing is heard until one can: {problem}"));
            }
        }
        (keeper, mixer)
    }

    /// Looks after the output until its holder lets it go (`held` loses its other end).
    fn run(&mut self, held: &Receiver<()>) {
        // A stream that finds it had stopped wakes it.
        let _ = self.kept.turn.keeper.set(std::thread::current());
        let mut looked = now();
        loop {
            let rest = crate::pass(|| self.round(&mut looked));
            std::thread::park_timeout(rest);
            if let_go(held) {
                return;
            }
        }
    }

    /// Sees to the output once, after the last look at `looked`: gives how long it may rest then.
    fn round(&mut self, looked: &mut Instant) -> Duration {
        if let Some(missed) = self.kept.stand_in() {
            self.stops.say(missed);
        }
        if self.open.is_none() || since(*looked) >= KEEPER_LOOKS {
            *looked = now();
            self.kept.turn.away.store(true, Ordering::Release);
            self.look();
            self.kept.turn.away.store(false, Ordering::Release);
        }
        let plays = self.open.is_some() && self.kept.turn.offered.load(Ordering::Relaxed) == 0;
        if plays { KEEPER_LOOKS } else { KEEPER_STANDS_IN }
    }

    fn look(&mut self) {
        if since(self.asked) >= DEFAULT_LOOKS {
            self.default = self.computer.default_output();
            self.asked = now();
        }
        if let Some(why) = self.broke() {
            // Closed first, which ends its thread: a sound card may be open to one at a time.
            self.kept.nobody_reads();
            self.open = None;
            set_gone(&self.gone, true);
            // Which output the computer has now decides what is opened.
            self.default = self.computer.default_output();
            self.asked = now();
            self.reopen(&why);
        } else if self.open.as_ref().is_none_or(|open| self.default.is_some() && open.default != self.default) {
            self.reopen("");
        } else {
            if let Some(open) = self.open.as_ref().filter(|open| open.idle >= GONE_LOOKS) {
                self.kept.stands_still(open.chunks);
            }
            self.computer.stays();
        }
    }

    /// Why the stream that was open plays no more, if it doesn't.
    fn broke(&mut self) -> Option<String> {
        let open = self.open.as_mut()?;
        let chunks = self.kept.turn.chunks.load(Ordering::Relaxed);
        open.idle = if chunks == open.chunks { open.idle + 1 } else { 0 };
        open.chunks = chunks;
        let stalled = C::STALLED_LOOKS.is_some_and(|most| open.idle >= most);
        let mut told = open.broken.lock().unwrap_or_else(PoisonError::into_inner);
        if told.times >= C::ERRORS_END {
            return Some(std::mem::take(&mut *told).first.unwrap_or_default());
        }
        if stalled || (self.default.is_none() && open.idle >= GONE_LOOKS) {
            return Some("it took no more sound".to_owned());
        }
        // Still coming, they are counted on: a thread telling of the same one without end, held
        // up itself, may tell of fewer than that in one look.
        if told.times > open.seen {
            open.seen = told.times;
            return None;
        }
        open.seen = 0;
        let went_on = std::mem::take(&mut *told).first;
        if let Some(what) = went_on
            && self.went_on_said.is_none_or(|said| said.elapsed() >= SAID_APART)
        {
            self.went_on_said = Some(Instant::now());
            say(&format!("the sound output told of an error and went on: {what}"));
        }
        None
    }

    /// Opens the computer's present output if it is time to, and moves what plays to it: from
    /// the stream still open, or (`why` it broke, if it just did) from none.
    fn reopen(&mut self, why: &str) {
        let moves = self.open.is_some();
        if !moves {
            self.kept.keep_up();
        }
        if self.default.is_none() {
            // One that comes back is another.
            self.tried = None;
            self.computer.stays();
            if !why.is_empty() {
                say(&format!("the sound output has gone, and the computer has no other now ({why})"));
                self.said = true;
            }
            return;
        }
        let apart = if self.tried == self.default { self.apart } else { OPENED_AGAIN_APART };
        if self.tried_at.is_some_and(|at| since(at) < apart) || !self.computer.may_open() {
            return;
        }
        let broken = Broken::default();
        let wanted = Form { channels: self.kept.channels, rate: self.kept.rate };
        let any = !moves && gone_for(&self.gone).is_some_and(|gone| gone >= ANOTHER_AFTER);
        let opened = self.computer.try_open(Some(wanted), any, &broken);
        self.kept.turn.away.store(false, Ordering::Release);
        self.tried = self.default.clone();
        self.apart = wait_after(apart, opened.is_ok(), if moves { BACK_WITHIN } else { OPENED_AGAIN_MOST });
        match opened {
            Ok(Opened { stream, form, mut name, default }) => {
                let reader = self.kept.next_reader();
                let id = reader.id;
                C::play(&stream, reader);
                let old = self.open.take();
                // The one in use plays on until the new one takes sound, which can be some
                // tenths of a second after it is opened.
                let asked = Instant::now();
                while old.is_some()
                    && self.kept.turn.begun.load(Ordering::Relaxed) < id
                    && asked.elapsed() < STARTS_WITHIN
                {
                    std::thread::sleep(Duration::from_millis(2));
                    // It may stop meanwhile, and go on.
                    self.kept.stand_in();
                }
                if old.is_some() {
                    self.kept.fade_out(LEAVES_WITHIN);
                }
                // What the room missed is let go before anything is heard again.
                let missed = self.kept.offer(id, Duration::ZERO);
                set_gone(&self.gone, false);
                self.open = Some(Open::new(stream, broken, self.default.clone().filter(|_| default)));
                if let Some(old) = old {
                    let left = Instant::now();
                    while left.elapsed() < PLAYS_OUT {
                        std::thread::sleep(KEEPER_STANDS_IN);
                        self.kept.stand_in();
                    }
                    self.kept.turn.away.store(true, Ordering::Release);
                    drop(old);
                }
                if !default {
                    name.push_str(INSTEAD);
                    // Always said: the sound is not where it is looked for.
                    self.said = true;
                }
                self.say_opened(moves, &name, form, wanted, missed, why);
            }
            Err(problem) => {
                if !std::mem::replace(&mut self.said, true) {
                    say(&if moves {
                        format!(
                            "the computer's sound output could not be opened yet ({problem}): the one in use plays on"
                        )
                    } else {
                        format!("the sound output stopped working ({why}) and none could be opened yet: {problem}")
                    });
                }
            }
        }
        self.tried_at = Some(now());
    }

    fn say_opened(&mut self, moved: bool, name: &str, form: Form, wanted: Form, missed: Duration, why: &str) {
        let was_said = std::mem::take(&mut self.said);
        if !moved && !was_said && self.opened_said.is_some_and(|at| at.elapsed() < SAID_APART) {
            self.unsaid += 1;
            return;
        }
        let what = if moved {
            format!("the sound moved to {name}, the computer's sound output now")
        } else {
            let why = if why.is_empty() { String::new() } else { format!(" ({why})") };
            format!("the sound output was opened again{why}: {name}, {} ms after the last sound", missed.as_millis())
        };
        let converted = if form == wanted {
            String::new()
        } else {
            let (Form { channels, rate }, Form { channels: to_channels, rate: to_rate }) = (wanted, form);
            format!("; converted from {rate} Hz, {channels} channels to {to_rate} Hz, {to_channels} channels")
        };
        let more = match std::mem::take(&mut self.unsaid) {
            0 => String::new(),
            more => format!("; {more} times more since the last line"),
        };
        self.opened_said = Some(Instant::now());
        say(&format!("{what}{converted}{more}"));
    }
}

/// The wait from one opening of an output to the next, given the wait `before` this one and
/// whether this one `worked`. [`OPENED_AGAIN_APART`] after one that worked, so an output that
/// plays but breaks often has its sound back within a second each time; twice the wait before,
/// up to `most`, after one that failed, so an output that can't be opened doesn't keep a
/// processor busy (each opening can try every output in turn).
fn wait_after(before: Duration, worked: bool, most: Duration) -> Duration {
    if worked { OPENED_AGAIN_APART } else { (before * 2).min(most) }
}

/// An output's [`Tap`], which outlives the streams it plays into: a stream opened later plays
/// the same tap on. One reads it at a time, a stream (its [`Reader`]) or the keeper, so its lock
/// is not waited for on the sound card's thread.
#[derive(Clone)]
struct Kept {
    played: Arc<Mutex<Played>>,
    turn: Arc<Turn>,
    channels: u16,
    rate: u32,
}

/// Which reader has the tap now.
struct Turn {
    /// The reader's number; 0 for none.
    reader: AtomicU64,
    /// The next reader's.
    next: AtomicU64,
    /// The one that has it is to fade out and give it up.
    leaves: AtomicBool,
    /// Grows with each chunk a reader takes, and as one takes its turn or finds its stream had
    /// stopped: a stream that has just gone on isn't one that takes nothing.
    chunks: AtomicU64,
    /// The latest reader whose stream has begun to take sound, silent until its turn, and when it
    /// plays the next frame it asks for: in nanoseconds after `epoch`, as `offered_at` is.
    begun: AtomicU64,
    plays_at: AtomicU64,
    epoch: Instant,
    /// The reader that found its stream had stopped, and gave up its turn until the keeper has let
    /// go of what was missed ([`Kept::stand_in`]); 0 for none.
    stopped: AtomicU64,
    /// The keeper is busy with an output, for as long as that takes (some take seconds to open), and
    /// can't stand in: what plays goes on as it can, and a stop is made good after.
    away: AtomicBool,
    keeper: OnceLock<std::thread::Thread>,
    /// The reader whose turn it is once its stream plays what comes next, and when that is due; 0
    /// for none.
    offered: AtomicU64,
    offered_at: AtomicU64,
}

struct Played {
    tap: Tap,
    /// The sound has been taken up to `since` samples after this moment: what comes next is due
    /// then. It is the moment the stream plays it ([`Clock`]), and not when it was handed over.
    at: Instant,
    since: u64,
    /// The channel of the next sample.
    channel: u16,
    /// How loud it is, moving to 1, or to 0 for a reader that leaves, by `step` each frame.
    level: f32,
    step: f32,
    /// A stream opened or gone on takes the sound over by then: a video's sound that hasn't begun
    /// doesn't begin in what the keeper takes for it until it does ([`waits_to_begin`]).
    begins_by: Option<Instant>,
}

impl Played {
    fn next(&mut self, channels: u16) -> f32 {
        self.since += 1;
        self.channel = (self.channel + 1) % channels.max(1);
        self.tap.next().unwrap_or(0.0)
    }

    /// Up to when the sound has been taken.
    fn taken_to(&self, channels: u16, rate: u32) -> Instant {
        self.at + Duration::from_secs_f64(self.since as f64 / (f64::from(rate) * f64::from(channels)))
    }
}

/// When a stream plays what it asks for, told from how many frames it has asked for: they are
/// played one after another from when it began, however many it takes at a time and however far
/// ahead. So the next stream goes on with the very frame that is due, and nothing adds up from one
/// to the next. What an output holds back itself (a display, a wireless speaker) can't be told.
#[derive(Default)]
struct Clock {
    /// When the first of `frames` was played.
    began: Option<Instant>,
    frames: u64,
    asked: Option<Instant>,
    /// How far ahead of their playing the stream usually asks for frames, in seconds, from how many
    /// looks, and since when.
    usual: f64,
    looks: u32,
    since: Option<Instant>,
}

impl Clock {
    /// How long the stream's usual lead is learned for.
    const LEARNS: Duration = Duration::from_secs(1);

    fn plays_at(&self, rate: u32) -> Option<Instant> {
        Some(self.began? + Duration::from_secs_f64(self.frames as f64 / f64::from(rate)))
    }

    /// The stream asks for more `now`: whether it had stopped, in which case it plays from now.
    /// What counts is how much later than due it asks, and not how long ago it last did: one that
    /// takes large parts asks for each as the one before runs out, and is on time. The clocks of a
    /// sound card and the computer differ a little, by far less than a part in two thousand: so
    /// much, at most, of the time gone by is taken off however far it is from its usual lead.
    fn asks(&mut self, now: Instant, rate: u32) -> bool {
        let gone_by = self.asked.replace(now).map(|asked| now.saturating_duration_since(asked));
        if gone_by.is_some_and(|gone_by| gone_by < ONE_PART) {
            return false;
        }
        let (Some(plays_at), Some(gone_by)) = (self.plays_at(rate), gone_by) else {
            self.begins(now);
            return false;
        };
        let lead = plays_at.saturating_duration_since(now).as_secs_f64()
            - now.saturating_duration_since(plays_at).as_secs_f64();
        if lead <= self.usual.min(0.0) - STOPPED.as_secs_f64() {
            self.begins(now);
            return true;
        }
        if self.looks < 3 || self.since.is_some_and(|since| now.saturating_duration_since(since) < Self::LEARNS) {
            self.looks += 1;
            self.usual += (lead - self.usual) / f64::from(self.looks);
            return false;
        }
        let gone_by = gone_by.as_secs_f64();
        let off = ((lead - self.usual) * gone_by / 10.0).clamp(-gone_by / 2000.0, gone_by / 2000.0);
        let by = Duration::from_secs_f64(off.abs());
        self.began = self.began.map(|began| if off > 0.0 { began - by } else { began + by });
        false
    }

    fn begins(&mut self, now: Instant) {
        *self = Clock { began: Some(now), asked: Some(now), since: Some(now), ..Clock::default() };
    }

    /// Before a frame is asked for: whether the stream had stopped. Asked at each, so that it is
    /// known at the first one after a stop, before anything is heard.
    fn look(&mut self, rate: u32) -> bool {
        let now = now();
        // What was taken as the stream was made was asked for before it began.
        if self.frames == BEGUN && self.looks == 0 {
            self.began = now.checked_sub(Duration::from_secs_f64(BEGUN as f64 / f64::from(rate)));
            self.asked = Some(now);
        }
        self.asks(now, rate)
    }
}

impl Kept {
    /// The first reader ([`Kept::next_reader`]) has it from the start.
    fn new(tap: Tap, channels: u16, rate: u32) -> Kept {
        let step = 1.0 / (FADE.as_secs_f32() * rate as f32).max(1.0);
        let played = Played { tap, at: now(), since: 0, channel: 0, level: 1.0, step, begins_by: None };
        let turn = Turn {
            reader: AtomicU64::new(1),
            next: AtomicU64::new(1),
            leaves: AtomicBool::new(false),
            chunks: AtomicU64::new(0),
            begun: AtomicU64::new(0),
            plays_at: AtomicU64::new(0),
            epoch: now(),
            stopped: AtomicU64::new(0),
            away: AtomicBool::new(false),
            keeper: OnceLock::new(),
            offered: AtomicU64::new(0),
            offered_at: AtomicU64::new(0),
        };
        Kept { played: Arc::new(Mutex::new(played)), turn: Arc::new(turn), channels, rate }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Played> {
        self.played.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A reader for a stream: silent until it has its turn ([`Kept::offer`]).
    fn next_reader(&self) -> Reader {
        let id = self.turn.next.fetch_add(1, Ordering::Relaxed);
        Reader { kept: self.clone(), id, channel: 0, reads: false, clock: Clock::default(), stopped: false }
    }

    /// Has the reader `id` read it from here on, whenever that is.
    #[cfg(test)]
    fn read_by(&self, id: u64) {
        self.turn.reader.store(id, Ordering::Release);
    }

    /// Takes the tap from whoever reads it; the next one comes in from silence.
    fn nobody_reads(&self) {
        let mut played = self.lock();
        self.turn.reader.store(0, Ordering::Release);
        self.turn.leaves.store(false, Ordering::Relaxed);
        self.turn.stopped.store(0, Ordering::Relaxed);
        self.turn.offered.store(0, Ordering::Relaxed);
        played.level = 0.0;
        played.begins_by = None;
    }

    /// Has the reader `id` read it from the frame its stream plays when that is due. What the room
    /// missed is let go first, up to `lead` from now ([`Kept::keep_up_ahead`]): gives how much.
    fn offer(&self, id: u64, lead: Duration) -> Duration {
        let mut played = self.lock();
        played.begins_by = Some(now() + STARTS_WITHIN);
        let missed = self.catch_up(&mut played, now() + lead);
        self.take_ahead(&mut played);
        self.turn.offered.store(id, Ordering::Release);
        missed
    }

    /// Keeps the sound ahead of the stream it is offered to, for it to begin in, however long that
    /// takes to ask for any.
    fn take_ahead(&self, played: &mut Played) {
        let plays_at = self.turn.epoch + Duration::from_nanos(self.turn.plays_at.load(Ordering::Relaxed));
        let next = plays_at.max(now());
        if played.taken_to(self.channels, self.rate) < next {
            self.catch_up(played, next + OFFERED_AHEAD);
        }
        let due = played.taken_to(self.channels, self.rate).saturating_duration_since(self.turn.epoch);
        self.turn.offered_at.store(due.as_nanos() as u64, Ordering::Release);
    }

    /// The stream takes no sound at all just now: the keeper stands in for it until it does, so
    /// however long that is, nothing piles up. Not if it has taken some since `chunks` of them had
    /// been: it has just gone on, and would be cut off.
    fn stands_still(&self, chunks: u64) {
        let mut played = self.lock();
        // It takes sound holding the lock.
        if self.turn.chunks.load(Ordering::Relaxed) != chunks {
            return;
        }
        let id = self.turn.reader.swap(0, Ordering::AcqRel);
        if id != 0 {
            played.level = 0.0;
            // Nobody knows for how long: a video that begins meanwhile goes by the clock.
            played.begins_by = None;
            self.take_ahead(&mut played);
            self.turn.offered.store(id, Ordering::Release);
        }
    }

    /// Until the reader it is offered to begins, keeps the sound up with the clock. Of a stream that
    /// stopped and goes on, what the room missed is let go first, as before another stream's turn,
    /// and its reader is offered it again: gives how much that was.
    fn stand_in(&self) -> Option<Duration> {
        let stopped = self.turn.stopped.swap(0, Ordering::Acquire);
        if stopped != 0 {
            return Some(self.offer(stopped, Duration::ZERO));
        }
        if self.turn.offered.load(Ordering::Acquire) != 0 {
            let mut played = self.lock();
            // Not taken meanwhile: it is taken holding the lock.
            if self.turn.offered.load(Ordering::Acquire) != 0 {
                self.take_ahead(&mut played);
            }
        }
        None
    }

    /// Has the reader fade out and give the tap up, for at most `within`: then it is taken.
    #[cfg(any(not(target_os = "linux"), test))]
    fn fade_out(&self, within: Duration) {
        let asked = Instant::now();
        self.turn.leaves.store(true, Ordering::Relaxed);
        while self.turn.reader.load(Ordering::Acquire) != 0 && asked.elapsed() < within {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.nobody_reads();
    }

    /// Takes, unheard, what the room would have heard up to now: called while no stream reads
    /// the tap. What plays then goes on from where it would have been, as a video's pictures did
    /// meanwhile by the computer's clock, so the video's sound stays with them; what has no
    /// pictures to keep to waits where it is ([`unheard`]). A little at a time it goes into the
    /// mix for the screens as ever; a longer stretch at once doesn't (its time has passed), nor
    /// does a video's sound begin in it ([`catching_up`]). Gives how much there was.
    #[cfg(any(not(target_os = "linux"), test))]
    fn keep_up(&self) -> Duration {
        self.keep_up_ahead(Duration::ZERO)
    }

    /// The same for an output known to play what it takes `lead` later: that far ahead, as it would
    /// have been taken.
    fn keep_up_ahead(&self, lead: Duration) -> Duration {
        self.catch_up(&mut self.lock(), now() + lead)
    }

    fn catch_up(&self, played: &mut Played, to: Instant) -> Duration {
        let stopped = to.saturating_duration_since(played.taken_to(self.channels, self.rate));
        let missed = stopped.min(MISSED_MOST);
        played.at += stopped - missed;
        // To the end of the frame a stream stopped in, so no channel takes another's place.
        let rest = u64::from((self.channels - played.channel) % self.channels);
        let samples = missed_samples(missed, self.rate, self.channels) + rest;
        UNHEARD.set(true);
        SOON_HEARD.set(played.begins_by.is_some_and(|by| now() < by));
        if missed <= BEGINS_WITHIN {
            for _ in 0..samples {
                played.next(self.channels);
            }
        } else {
            while_catching_up(|| {
                for _ in 0..samples {
                    played.tap.mixed.next();
                }
            });
            played.channel = 0;
            played.tap.at = 0;
            // Of more than is let go of at once, the rest is still due: it is next time's.
            played.since += samples;
        }
        SOON_HEARD.set(false);
        UNHEARD.set(false);
        stopped
    }
}

/// How many samples of `channels` channels at `rate` a second were missed in `missed`, up to
/// [`CATCH_UP_MOST`]: whole frames, so no channel takes another's place.
fn missed_samples(missed: Duration, rate: u32, channels: u16) -> u64 {
    (missed.min(CATCH_UP_MOST).as_secs_f64() * f64::from(rate)) as u64 * u64::from(channels)
}

thread_local! {
    /// True on a thread while it lets go of a stretch of sound missed ([`Kept::keep_up`]).
    static CATCHING_UP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// True on a thread while it takes sound nobody hears, for want of an output.
    static UNHEARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// True on a thread while it takes sound for a stream that is about to take it over.
    static SOON_HEARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `catch_up` with [`catching_up`] true on this thread.
#[doc(hidden)]
pub fn while_catching_up<T>(catch_up: impl FnOnce() -> T) -> T {
    CATCHING_UP.set(true);
    let done = catch_up();
    CATCHING_UP.set(false);
    done
}

/// Whether this thread is letting go of a stretch of sound missed at once ([`Kept::keep_up`]). A
/// video's sound that hasn't begun doesn't begin then, nor its clock with it: it begins with
/// what is played after, or its beginning would be let go too. So on every system: a system on
/// which this were always false would lose the start of a video that begins just then.
#[doc(hidden)]
pub fn catching_up() -> bool {
    CATCHING_UP.get()
}

/// Whether a video's sound that hasn't begun is to wait, as what is taken on this thread now is
/// heard by nobody and a moment later it will be: a stretch let go of at once ([`catching_up`]),
/// or what is taken for a stream that takes the sound over within the second. The second only if
/// it `is_heard` then: a muted one has nothing to wait for, and its pictures move at once.
#[doc(hidden)]
pub fn waits_to_begin(is_heard: bool) -> bool {
    catching_up() || (is_heard && SOON_HEARD.get())
}

/// Runs `take` as what is taken for a stream that is about to take the sound over, for the tests
/// of what plays.
#[cfg(test)]
pub(crate) fn while_soon_heard<T>(take: impl FnOnce() -> T) -> T {
    SOON_HEARD.set(true);
    let taken = take();
    SOON_HEARD.set(false);
    taken
}

/// Whether the sound being taken on this thread is heard by nobody, there being no sound output
/// just now. Sound with no pictures to keep up with (a track) stays where it is meanwhile, and
/// goes on from there.
pub fn unheard() -> bool {
    UNHEARD.get()
}

/// Runs `take` with [`unheard`] true on this thread, for the tests of what plays.
#[doc(hidden)]
pub fn while_unheard<T>(take: impl FnOnce() -> T) -> T {
    UNHEARD.set(true);
    let done = take();
    UNHEARD.set(false);
    done
}

/// What a stream plays of a [`Kept`] tap: silence until it has its turn, and after.
struct Reader {
    kept: Kept,
    id: u64,
    /// The channel of its next sample: it begins to read with a whole frame.
    channel: u16,
    reads: bool,
    clock: Clock,
    /// Its stream had stopped while the keeper was away: it plays late until the keeper is back.
    stopped: bool,
}

impl Reader {
    /// Silent for want of its turn: tells the keeper when its stream plays the next frame, and
    /// takes the turn it is offered if that is the frame due then. The keeper has the lock for a
    /// moment now and then: it isn't waited for here, but asked for again at the next frame.
    fn takes_turn(&mut self, plays_at: Instant) -> bool {
        /// A frame lasts far less, in nanoseconds.
        const DUE_WITHIN: u64 = 1_000_000;
        let turn = &self.kept.turn;
        let next = plays_at.saturating_duration_since(turn.epoch).as_nanos() as u64;
        if self.clock.frames >= BEGUN && turn.begun.fetch_max(self.id, Ordering::Relaxed) <= self.id {
            turn.plays_at.store(next, Ordering::Relaxed);
        }
        // How late it is for what comes next. With the keeper away, late is better than silent.
        let late = || {
            let late = next.checked_sub(turn.offered_at.load(Ordering::Acquire))?;
            let takes = late < DUE_WITHIN || turn.away.load(Ordering::Acquire);
            (turn.offered.load(Ordering::Acquire) == self.id && takes).then_some(late)
        };
        if late().is_none() {
            return false;
        }
        let mut played = match self.kept.played.try_lock() {
            Ok(played) => played,
            Err(TryLockError::Poisoned(played)) => played.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        // Taken back since, or not.
        let Some(late) = late() else { return false };
        turn.offered.store(0, Ordering::Relaxed);
        turn.chunks.fetch_add(1, Ordering::Relaxed);
        turn.reader.store(self.id, Ordering::Release);
        let stopped = late >= DUE_WITHIN;
        if !stopped {
            (played.at, played.since) = (plays_at, 0);
        }
        drop(played);
        self.stopped = stopped;
        true
    }
}

impl Iterator for Reader {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let (first, rate) = (self.channel == 0, self.kept.rate);
        self.channel = (self.channel + 1) % self.kept.channels.max(1);
        let mut stops = false;
        if first {
            stops = self.clock.look(rate);
            self.reads = self.kept.turn.reader.load(Ordering::Acquire) == self.id;
            if !self.reads
                && let Some(plays_at) = self.clock.plays_at(rate)
            {
                (stops, self.stopped) = (false, false);
                self.reads = self.takes_turn(plays_at);
            }
            self.clock.frames += 1;
        }
        if !self.reads {
            return Some(0.0);
        }
        let turn = &self.kept.turn;
        let mut played = self.kept.lock();
        // Taken from it since (the keeper does so holding the lock).
        if turn.reader.load(Ordering::Acquire) != self.id {
            self.reads = false;
            return Some(0.0);
        }
        if first {
            if stops {
                // Nothing was heard for as long as it stopped, so it comes in from silence.
                played.level = 0.0;
                self.stopped = true;
                turn.chunks.fetch_add(1, Ordering::Relaxed);
            }
            let gives_up = self.stopped && !turn.away.load(Ordering::Acquire);
            if gives_up || turn.leaves.load(Ordering::Relaxed) {
                played.level = (played.level - played.step).max(0.0);
                if played.level <= 0.0 {
                    turn.reader.store(0, Ordering::Release);
                    if gives_up {
                        // What was missed is let go of by the keeper, not on the sound card's thread.
                        turn.stopped.store(self.id, Ordering::Release);
                        if let Some(keeper) = turn.keeper.get() {
                            keeper.unpark();
                        }
                    }
                    self.reads = false;
                    return Some(0.0);
                }
            } else if played.level < 1.0 {
                played.level = (played.level + played.step).min(1.0);
            }
        }
        if played.tap.at == 0 {
            turn.chunks.fetch_add(1, Ordering::Relaxed);
            #[cfg(target_os = "linux")]
            shared::ahead_of_the_rest();
            // The clock is one frame on already.
            if first
                && !self.stopped
                && let Some(plays_at) = self.clock.plays_at(rate)
            {
                (played.at, played.since) = (plays_at - Duration::from_secs_f64(1.0 / f64::from(rate)), 0);
            }
        }
        let sample = played.next(self.kept.channels);
        Some(if played.level < 1.0 { sample * played.level } else { sample })
    }
}

impl rodio::Source for Reader {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.kept.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.kept.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// What an [`Output`] plays, on its way to the sound card: every sample is passed on as it
/// is, and copied for the mix, a chunk at a time, while anybody wants it. It runs on the
/// sound card's own thread, so the copying never waits, takes no lock and asks for no memory:
/// each sample goes into room kept from the start, and each full chunk into its feed's ring.
struct Tap {
    mixed: rodio::mixer::MixerSource,
    channels: u16,
    rate: u32,
    feed: Feed,
    chunk: Vec<f32>,
    chunk_len: usize,
    /// How many samples of the chunk have passed, and when its first did.
    at: usize,
    began: Instant,
    /// Whether this chunk is being copied: decided at its first sample.
    copying: bool,
    /// How many chunks in a row have been silent (counted up to [`QUIET_CHUNKS`]).
    quiet: u32,
    /// A test copy (`SOFTPRESENTER_QUIET`) sends silence to the speakers: what plays is still
    /// mixed, timed and copied for the mix (and so for NDI), but nothing is heard in the room.
    speakers_silent: bool,
}

impl Tap {
    fn new(mixed: rodio::mixer::MixerSource, channels: u16, rate: u32, speakers_silent: bool) -> Tap {
        Tap {
            mixed,
            channels,
            rate,
            feed: Feed::new(),
            // Room for a whole chunk from the start: it is filled again and again, and never
            // grows on the sound card's thread.
            chunk: Vec::with_capacity((rate / CHUNKS_A_SECOND).max(1) as usize * usize::from(channels)),
            chunk_len: (rate / CHUNKS_A_SECOND).max(1) as usize * usize::from(channels),
            at: 0,
            began: Instant::now(),
            copying: false,
            quiet: QUIET_CHUNKS,
            speakers_silent,
        }
    }
}

impl Iterator for Tap {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        // With nothing playing the mixer has no sample to give; the output stays open, silent.
        let sample = self.mixed.next().unwrap_or(0.0);
        if self.at == 0 {
            self.copying = Feed::wanted();
            if self.copying {
                self.began = Instant::now();
                self.chunk.clear();
            }
        }
        if self.copying {
            self.chunk.push(sample);
        }
        self.at += 1;
        if self.at == self.chunk_len {
            self.at = 0;
            if self.copying {
                let silent = self.chunk.iter().all(|sample| *sample == 0.0);
                self.quiet = if silent { (self.quiet + 1).min(QUIET_CHUNKS) } else { 0 };
                // An output playing nothing hands nothing over: the mix is silent without it.
                if self.quiet < QUIET_CHUNKS {
                    let heard = self.began + OUTPUT_DELAY;
                    self.feed.push(self.rate, self.channels, heard, self.chunk.iter().copied());
                }
            }
        }
        Some(if self.speakers_silent { 0.0 } else { sample })
    }
}

impl rodio::Source for Tap {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{RwLock, RwLockReadGuard};

    use super::*;

    /// The computer's outputs, for a test: which there are, which it sends sound to, which
    /// refuse to open, and what each has played.
    #[derive(Default)]
    struct Outputs {
        /// The longest its outputs weren't played for, between two goes of [`Fake::play_on`].
        longest_wait: Duration,
        default: Option<u32>,
        refuse: Vec<u32>,
        /// One that opens when any may, in the default's place.
        another: Option<u32>,
        /// How long an opening takes, and whether one is under way.
        slow: Duration,
        opening: bool,
        /// The library panics over this many openings.
        panics: u32,
        /// How long an output that was opened takes to begin taking sound, and how much of it one
        /// takes at a time (none: a little every few milliseconds).
        late: Duration,
        part: Duration,
        /// How much more than that it takes at first, to have some in hand from then on.
        ahead: Duration,
        /// Runs as the next opening is nearly over.
        while_opening: Option<Box<dyn FnOnce() + Send>>,
        /// None of them takes sound just now, and none tells of anything.
        stopped: bool,
        /// The rate of an output that takes only its own.
        only: std::collections::HashMap<u32, u32>,
        open: Vec<FakeOpen>,
        opened: Vec<(u32, Instant)>,
        closed: Vec<u32>,
        /// Each frame played: on which output, the frame, and in which opening (its serial).
        heard: Vec<(u32, [f32; 2], usize)>,
    }

    /// In place of a frame, where an output was stopped: what is heard on either side of it isn't
    /// joined.
    const STOPPED_HERE: [f32; 2] = [f32::NAN; 2];

    struct FakeOpen {
        serial: usize,
        device: u32,
        broken: Broken,
        reader: Option<Box<dyn Iterator<Item = f32> + Send>>,
        form: Form,
        /// Gone: it takes no more sound.
        dead: bool,
        /// Played since it was opened, in frames.
        at: Instant,
        frames: u64,
        /// It has been stopped since it last played.
        was_stopped: bool,
    }

    /// The same outputs on a system that isn't asked to say when one takes no more sound.
    struct Linux(Fake);
    impl Computer for Linux {
        type Stream = FakeStream;
        type Id = u32;
        const ERRORS_END: u32 = 3;
        const STALLED_LOOKS: Option<u32> = None;
        fn silent(&self) -> bool {
            false
        }
        fn default_output(&mut self) -> Option<u32> {
            self.0.default_output()
        }
        fn may_open(&mut self) -> bool {
            true
        }
        fn stays(&mut self) {}
        fn open(&mut self, form: Option<Form>, any: bool, broken: &Broken) -> Result<Opened<FakeStream>, String> {
            self.0.open(form, any, broken)
        }
        fn play(stream: &FakeStream, what: Reader) {
            Fake::play(stream, what);
        }
    }

    #[derive(Clone, Default)]
    pub(crate) struct Fake(Arc<Mutex<Outputs>>);

    thread_local! {
        /// The outputs [`Output::open`] finds on this thread, in place of the computer's.
        pub(crate) static STAND_IN: std::cell::RefCell<Option<Fake>> = const { std::cell::RefCell::new(None) };
    }

    /// The app's one mix takes what every [`Tap`] of this program plays, whichever test's it is.
    /// A test that plays something shares this; the one that listens to the mix has it alone.
    static MIX: RwLock<()> = RwLock::new(());

    /// For a test that plays into the app's one mix, as long as it does.
    pub(crate) fn plays_into_the_mix() -> RwLockReadGuard<'static, ()> {
        MIX.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the stand-in's outputs ([`Fake::play_on`]) as it is dropped, so that a test that
    /// fails says so, and doesn't wait for good for the thread playing them.
    pub(crate) struct Stops<'a>(pub(crate) &'a AtomicBool);

    impl Drop for Stops<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    pub(super) struct FakeStream(Fake, usize);

    impl Drop for FakeStream {
        fn drop(&mut self) {
            let mut outputs = self.0.outputs();
            let at = outputs.open.iter().position(|open| open.serial == self.1).expect("open");
            let closed = outputs.open.remove(at);
            outputs.closed.push(closed.device);
        }
    }

    impl Computer for Fake {
        type Stream = FakeStream;
        type Id = u32;
        const ERRORS_END: u32 = 1;
        const STALLED_LOOKS: Option<u32> = Some(20);

        /// The tests listen to what it plays, and run with `SOFTPRESENTER_QUIET` set.
        fn silent(&self) -> bool {
            false
        }

        fn default_output(&mut self) -> Option<u32> {
            self.outputs().default
        }

        fn may_open(&mut self) -> bool {
            true
        }

        fn stays(&mut self) {}

        fn open(&mut self, form: Option<Form>, any: bool, broken: &Broken) -> Result<Opened<FakeStream>, String> {
            // The outputs that are open play on meanwhile.
            let slow = {
                let mut outputs = self.outputs();
                outputs.opening = true;
                outputs.slow
            };
            pass(slow);
            let meanwhile = self.outputs().while_opening.take();
            if let Some(meanwhile) = meanwhile {
                meanwhile();
            }
            let mut outputs = self.outputs();
            outputs.opening = false;
            let mut device = outputs.default.ok_or("there is none")?;
            outputs.opened.push((device, Instant::now()));
            if outputs.panics > 0 {
                outputs.panics -= 1;
                drop(outputs);
                panic!("a test's panic over an output that went away: it is meant to be caught");
            }
            let default = !outputs.refuse.contains(&device);
            if !default {
                device = outputs.another.filter(|_| any).ok_or("it refuses")?;
                outputs.opened.push((device, Instant::now()));
            }
            let own = outputs.only.get(&device).map(|rate| Form { channels: 2, rate: *rate });
            let form = own.or(form).unwrap_or(Form { channels: 2, rate: RATE });
            let serial = outputs.opened.len();
            let (broken, at) = (broken.clone(), now());
            outputs.open.push(FakeOpen {
                serial,
                device,
                broken,
                reader: None,
                form,
                dead: false,
                at,
                frames: 0,
                was_stopped: false,
            });
            Ok(Opened { stream: FakeStream(self.clone(), serial), form, name: format!("output {device}"), default })
        }

        fn play(stream: &FakeStream, what: Reader) {
            let mut outputs = stream.0.outputs();
            let open = outputs.open.iter_mut().find(|open| open.serial == stream.1).expect("open");
            // As the sound library adds it: through its mixer, converted if it must be.
            let (mixer, mixed) = rodio::mixer::mixer(open.form.channels, open.form.rate);
            mixer.add(what);
            open.reader = Some(Box::new(mixed));
        }
    }

    impl Outputs {
        /// Plays every open output up to now.
        fn play(&mut self) {
            let mut heard = Vec::new();
            let (late, part, stopped) = (self.late, self.part, self.stopped);
            let ahead = self.ahead.as_secs_f64();
            for open in self.open.iter_mut().filter(|open| !open.dead) {
                let due = ((since(open.at).as_secs_f64() + ahead) * f64::from(open.form.rate)) as u64;
                let Some(reader) = open.reader.as_mut() else { continue };
                if stopped || since(open.at) < late {
                    // It makes nothing up later.
                    (open.frames, open.was_stopped) = (due, stopped);
                    continue;
                }
                if ((due - open.frames) as f64) < part.as_secs_f64() * f64::from(open.form.rate) {
                    continue;
                }
                if std::mem::take(&mut open.was_stopped) {
                    heard.push((open.device, STOPPED_HERE, open.serial));
                }
                for _ in open.frames..due {
                    let frame = [reader.next().unwrap_or(0.0), reader.next().unwrap_or(0.0)];
                    heard.push((open.device, frame, open.serial));
                }
                open.frames = due;
            }
            self.heard.extend(heard);
        }
    }

    thread_local! {
        /// The time on this thread, for a test that lets it pass itself ([`InOwnTime`]).
        pub(crate) static OWN_TIME: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    }

    /// Lets this much time pass.
    pub(crate) fn pass(time: Duration) {
        match OWN_TIME.get() {
            Some(now) => OWN_TIME.set(Some(now + time)),
            None => std::thread::sleep(time),
        }
    }

    /// An output's keeper and its stand-in outputs on one thread, in a time of their own, so that
    /// how busy this computer is changes nothing. Not for an output left for another: its keeper
    /// waits for that one in the computer's time.
    struct InOwnTime<C: Computer> {
        fake: Fake,
        keeper: Keeper<C>,
        mixer: rodio::mixer::Mixer,
        looked: Instant,
        /// When the keeper sees to the output next.
        next: Instant,
    }

    impl InOwnTime<Linux> {
        fn new(fake: &Fake) -> InOwnTime<Linux> {
            InOwnTime::on(fake, Linux(fake.clone()))
        }
    }

    impl<C: Computer> InOwnTime<C> {
        fn on(fake: &Fake, computer: C) -> InOwnTime<C> {
            let began = Instant::now();
            OWN_TIME.set(Some(began));
            let (keeper, mixer) = Keeper::start(computer);
            InOwnTime { fake: fake.clone(), keeper, mixer, looked: began, next: began }
        }

        /// Lets `time` pass; with `held`, the keeper is held up all the while.
        fn pass(&mut self, time: Duration, held: bool) {
            for step in 0..time.as_millis() {
                pass(Duration::from_millis(1));
                if step % 5 == 0 {
                    self.fake.outputs().play();
                }
                let woken = self.keeper.kept.turn.stopped.load(Ordering::Relaxed) != 0;
                if !held && (woken || now() >= self.next) {
                    self.next = now() + self.keeper.round(&mut self.looked);
                }
            }
        }
    }

    impl<C: Computer> Drop for InOwnTime<C> {
        fn drop(&mut self) {
            OWN_TIME.set(None);
        }
    }

    impl Fake {
        /// The outputs, also after a test failed while it held them.
        fn outputs(&self) -> std::sync::MutexGuard<'_, Outputs> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// Plays every open output up to now, as sound cards do, until told to stop.
        pub(crate) fn play_on(&self, stop: &AtomicBool) {
            let mut before = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                {
                    let mut outputs = self.outputs();
                    let now = Instant::now();
                    outputs.longest_wait = outputs.longest_wait.max(now - std::mem::replace(&mut before, now));
                    outputs.play();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// How many frames an output has played.
        pub(crate) fn played(&self, device: u32) -> usize {
            self.0.lock().unwrap().heard.iter().filter(|(on, ..)| *on == device).count()
        }

        /// The outputs change; `gone` takes no more sound and tells of one error, as Windows does.
        pub(crate) fn change(&self, default: Option<u32>, gone: Option<u32>) {
            let mut outputs = self.0.lock().unwrap();
            outputs.default = default;
            for open in outputs.open.iter_mut().filter(|open| Some(open.device) == gone) {
                open.dead = true;
                *open.broken.lock().unwrap() = Told { first: Some("no longer there".to_owned()), times: 1 };
            }
        }
    }

    /// Counts its frames in the left channel, the right a steady 1: whatever the loudness, which
    /// frame was heard can be told. A track holds its place while nobody hears it; the sound of a
    /// video doesn't, and begins only where its clock may ([`waits_to_begin`]).
    pub(super) struct Counted {
        pub(super) frame: Arc<AtomicU64>,
        video: bool,
        pub(super) began: Arc<Mutex<Option<Instant>>>,
        right: Option<f32>,
    }

    impl Iterator for Counted {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if let Some(right) = self.right.take() {
                return Some(right);
            }
            let mut began = self.began.lock().unwrap();
            if (!self.video && unheard()) || (self.video && began.is_none() && waits_to_begin(true)) {
                self.right = Some(0.0);
                return Some(0.0);
            }
            began.get_or_insert_with(now);
            self.right = Some(1.0);
            Some(self.frame.fetch_add(1, Ordering::Relaxed) as f32)
        }
    }

    impl rodio::Source for Counted {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> rodio::ChannelCount {
            2
        }
        fn sample_rate(&self) -> rodio::SampleRate {
            RATE
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    impl Counted {
        pub(super) fn new(video: bool) -> Counted {
            Counted { frame: Arc::default(), video, began: Arc::default(), right: None }
        }

        /// How far the sound is behind the clock, in seconds, as a video's pictures see it.
        pub(super) fn behind(frame: &AtomicU64, began: &Mutex<Option<Instant>>) -> f64 {
            let began = began.lock().unwrap().expect("it began");
            since(began).as_secs_f64() - frame.load(Ordering::Relaxed) as f64 / f64::from(RATE)
        }

        /// That the sound is with its clock ([`WITH_ITS_CLOCK`]) in at least 90 of a hundred looks over
        /// 0.4 s: a busy computer alone plays a moment late now and then; sound out of step stays so.
        fn keeps_to_its_clock(what: &str, frame: &AtomicU64, began: &Mutex<Option<Instant>>) {
            let looks = [(); 100].map(|()| {
                std::thread::sleep(Duration::from_millis(4));
                Counted::behind(frame, began)
            });
            let with_it = looks.iter().filter(|behind| behind.abs() < WITH_ITS_CLOCK).count();
            assert!(with_it >= 90, "the video {what}: with its clock in {with_it} of 100 looks, {looks:.3?} s behind");
        }
    }

    /// Runs `script` with an output kept open on the computer's stand-in, its outputs playing.
    fn with_keeper(fake: &Fake, script: impl FnOnce(&rodio::mixer::Mixer, &Gone)) {
        with_keeper_on(fake, fake.clone(), script);
    }

    fn with_keeper_on(fake: &Fake, computer: impl Computer + Send, script: impl FnOnce(&rodio::mixer::Mixer, &Gone)) {
        let _plays = plays_into_the_mix();
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let stops = Stops(&stop);
            scope.spawn(|| fake.play_on(&stop));
            let (tell, answer) = std::sync::mpsc::sync_channel(1);
            let (hold, held) = std::sync::mpsc::sync_channel::<()>(0);
            let keeper = scope.spawn(move || {
                let (mut keeper, mixer) = Keeper::start(computer);
                tell.send((mixer, keeper.gone.clone())).unwrap();
                keeper.run(&held);
            });
            let (mixer, gone) = answer.recv().unwrap();
            script(&mixer, &gone);
            drop(hold);
            keeper.join().unwrap();
            drop(stops);
        });
        let outputs = fake.0.lock().unwrap();
        assert!(outputs.open.is_empty(), "let go, every output is closed");
    }

    /// A script that fails, here while it holds the outputs, ends the test and says why.
    #[test]
    #[should_panic(expected = "failed on purpose")]
    fn a_script_that_fails_ends_its_test() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |_, _| {
            let outputs = fake.0.lock().unwrap();
            assert!(outputs.open.is_empty(), "failed on purpose");
        });
    }

    pub(super) fn until(what: &str, mut done: impl FnMut() -> bool) {
        let asked = Instant::now();
        while !done() {
            assert!(asked.elapsed() < Duration::from_secs(8), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How far a video's sound may be from its clock, in seconds: more would be heard.
    const WITH_ITS_CLOCK: f64 = 0.08;

    fn some_time() {
        std::thread::sleep(Duration::from_millis(400));
    }

    /// The frames heard, each with its output and loudness, and that no two next to each other
    /// in one opening of an output differ by more in loudness than a fade of all `sources`
    /// playing together does (nothing clicks).
    fn frames_heard(fake: &Fake, sources: u8) -> Vec<(u32, u64, f32)> {
        let outputs = fake.0.lock().unwrap();
        let step = f32::from(sources) * 1.5 / (FADE.as_secs_f32() * RATE as f32);
        let mut first = true;
        for opening in 1..=outputs.opened.len() {
            let heard = outputs.heard.iter().filter(|(.., serial)| *serial == opening);
            let loud: Vec<f32> = heard.map(|(_, frame, _)| frame[1]).collect();
            // From the first frame with sound in it: a source's own beginning, on the first
            // output that plays, is no click. Every later one has to come in from silence.
            let Some(begins) = loud.iter().position(|loud| *loud > 0.0) else { continue };
            assert!(std::mem::take(&mut first) || loud[begins] <= step, "opening {opening} comes in with a click");
            // After a stop it comes in from silence too.
            let joined = |two: &[f32]| match two {
                [_, after] if after.is_nan() => true,
                [before, after] => (after - if before.is_nan() { 0.0 } else { *before }).abs() <= step,
                _ => true,
            };
            assert!(loud[begins..].windows(2).all(joined), "opening {opening} clicks");
        }
        assert!(!first, "nothing was heard at all");
        let heard = outputs.heard.iter().filter(|(_, frame, _)| frame[1] > 0.0);
        heard.map(|(on, frame, _)| (*on, f64::from(frame[0] / frame[1]).round() as u64, frame[1])).collect()
    }

    /// An output stops for a while and goes on by itself, telling of nothing (a display with the
    /// speakers in it asleep): a video's sound is with its clock again right after.
    #[test]
    fn a_videos_sound_is_with_its_clock_after_the_output_stopped_and_went_on() {
        for stopped in [200, 1000, 10_000].map(Duration::from_millis) {
            let fake = Fake::default();
            fake.change(Some(1), None);
            with_keeper_on(&fake, Linux(fake.clone()), |mixer, _| {
                let video = Counted::new(true);
                let (frame, began) = (video.frame.clone(), video.began.clone());
                mixer.add(video);
                some_time();
                fake.outputs().stopped = true;
                std::thread::sleep(stopped);
                fake.outputs().stopped = false;
                some_time();
                Counted::keeps_to_its_clock(&format!("after {stopped:?}"), &frame, &began);
            });
            assert_eq!(fake.outputs().opened.len(), 1, "it went on by itself");
        }
    }

    /// The same for a track: it goes on from the frame it stopped at, coming in from silence.
    #[test]
    fn a_track_misses_nothing_when_the_output_stops_and_goes_on() {
        for stopped in [200, 1000, 10_000].map(Duration::from_millis) {
            let fake = Fake::default();
            fake.change(Some(1), None);
            with_keeper_on(&fake, Linux(fake.clone()), |mixer, _| {
                mixer.add(Counted::new(false));
                some_time();
                fake.outputs().stopped = true;
                std::thread::sleep(stopped);
                fake.outputs().stopped = false;
                some_time();
            });
            let heard = frames_heard(&fake, 1);
            // What faded in is heard too softly for its number at first.
            assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1), "none missing, none twice");
            assert!(heard.last().unwrap().1 > u64::from(RATE) / 2, "it went on");
        }
    }

    /// An output hiccups for a moment while the next one takes 3 s to open: it plays on meanwhile, and
    /// a video's sound is with its clock after.
    #[test]
    fn a_hiccup_while_another_output_opens_is_no_silence_until_it_is_open() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, _| {
            let video = Counted::new(true);
            let (frame, began) = (video.frame.clone(), video.began.clone());
            mixer.add(video);
            some_time();
            fake.outputs().slow = Duration::from_secs(3);
            fake.change(Some(2), None);
            until("the next one opens", || fake.outputs().opening);
            some_time();
            fake.outputs().stopped = true;
            std::thread::sleep(Duration::from_millis(200));
            fake.outputs().stopped = false;
            some_time();
            let loud = || fake.outputs().heard.iter().filter(|(_, frame, _)| frame[1] > 0.9).count();
            let before = loud();
            std::thread::sleep(Duration::from_secs(1));
            let heard = loud() - before;
            assert!(fake.outputs().opening, "it is still being opened");
            assert!(heard > RATE as usize / 2, "only {heard} frames were heard in a second of it");
            until("it has moved", || !fake.outputs().closed.is_empty());
            Counted::keeps_to_its_clock("moved after a hiccup", &frame, &began);
        });
        frames_heard(&fake, 1);
    }

    /// An output that rests and plays, again and again, longer than the keeper waits before it stands
    /// in: each time it plays it has its turn back at once, and for as long as it plays. A track
    /// misses nothing and has nothing twice; a video's sound is with its clock. A keeper held up as
    /// a rest ends gives it back that much later, and nothing else is lost. No two rests are as
    /// long, so that the keeper's looks fall at other places in what plays after each.
    #[test]
    fn an_output_that_rests_and_plays_again_and_again_has_its_turn_back_once_each_time() {
        let _plays = plays_into_the_mix();
        for (video, held) in [(false, 0), (true, 0), (false, 100), (true, 100)] {
            let fake = Fake::default();
            fake.change(Some(1), None);
            let mut time = InOwnTime::new(&fake);
            let sound = Counted::new(video);
            let (frame, began) = (sound.frame.clone(), sound.began.clone());
            time.mixer.add(sound);
            time.pass(Duration::from_millis(400), false);
            for at in 0..20 {
                fake.outputs().stopped = true;
                time.pass(Duration::from_millis(570 + 16 * at), false);
                time.pass(Duration::from_millis(30), held > 0);
                fake.outputs().stopped = false;
                time.pass(Duration::from_millis(held), true);
                time.pass(Duration::from_millis(300 - held), false);
            }
            if video {
                let behind = Counted::behind(&frame, &began);
                assert!(behind.abs() < 0.02, "{behind:.3} s behind its clock after twenty rests");
            }
            let heard = frames_heard(&fake, 1);
            if !video {
                assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1), "none missing, none twice");
            }
            assert!(heard.windows(2).all(|two| two[1].1 > two[0].1), "none twice");
            // Sound and silence by turns, from one rest to the next.
            let outputs = fake.outputs();
            let plays: Vec<_> = outputs.heard.split(|(_, frame, _)| frame[1].is_nan()).skip(1).collect();
            assert_eq!(plays.len(), 20);
            let within = (held as usize + 30) * RATE as usize / 1000;
            for (at, play) in plays.into_iter().enumerate() {
                let begins = play.iter().position(|(_, frame, _)| frame[1] > 0.0);
                assert!(begins.is_some_and(|at| at < within), "held {held} ms, play {at} begins at {begins:?}");
                let rest = &play[begins.unwrap()..];
                assert!(rest.iter().all(|(_, frame, _)| frame[1] > 0.0), "play {at} is silent again part way");
            }
        }
    }

    /// The keeper looks just as an output has gone on after a rest, part way into a chunk: it isn't
    /// taken for still resting, and plays on with no click.
    #[test]
    fn an_output_that_has_just_gone_on_is_not_cut_off_by_the_keepers_look() {
        let _plays = plays_into_the_mix();
        let fake = Fake::default();
        fake.change(Some(1), None);
        let mut time = InOwnTime::new(&fake);
        time.mixer.add(Counted::new(false));
        time.pass(Duration::from_millis(400), false);
        fake.outputs().stopped = true;
        time.pass(Duration::from_millis(700), false);
        let kept = time.keeper.kept.clone();
        let has_turn = || kept.turn.reader.load(Ordering::Relaxed) != 0;
        assert!(!has_turn(), "the keeper stands in for it");
        // The turn is offered for a moment still to come, and the chunk is part way there.
        let ahead = || {
            let offered_at = kept.turn.epoch + Duration::from_nanos(kept.turn.offered_at.load(Ordering::Relaxed));
            offered_at.saturating_duration_since(now())
        };
        for _ in 0..40 {
            if ahead() < Duration::from_millis(10) {
                time.pass(Duration::from_millis(1), false);
            }
        }
        assert!(ahead() >= Duration::from_millis(10), "it is offered {:?} ahead", ahead());
        while kept.lock().tap.at != 200 {
            kept.lock().tap.next();
        }
        fake.outputs().stopped = false;
        for _ in 0..30 {
            if !has_turn() {
                pass(Duration::from_millis(1));
                fake.outputs().play();
            }
        }
        assert!(has_turn(), "it goes on");
        assert!(kept.lock().tap.at > 200, "in the same chunk");
        time.keeper.look();
        assert!(has_turn(), "cut off just as it went on");
        time.pass(Duration::from_millis(100), false);
        frames_heard(&fake, 1);
    }

    /// A video that starts as an output is opened is heard from its first frame, however soon or
    /// late that output begins to take sound, and with its clock. One that takes none within a
    /// second holds it up no longer: its pictures go on, by the clock.
    #[test]
    fn a_video_waits_for_an_output_just_opened_and_not_for_one_that_takes_no_sound() {
        let _plays = plays_into_the_mix();
        for (slow, late) in [(900, 0), (10, 0), (900, 40), (10, 40), (900, 400), (900, 1500)] {
            let fake = Fake::default();
            let mut time = InOwnTime::new(&fake);
            time.pass(Duration::from_millis(500), false);
            let video = Counted::new(true);
            let (frame, began) = (video.frame.clone(), video.began.clone());
            {
                let mixer = time.mixer.clone();
                let mut outputs = fake.outputs();
                outputs.while_opening = Some(Box::new(move || mixer.add(video)));
                (outputs.slow, outputs.late) = (Duration::from_millis(slow), Duration::from_millis(late));
            }
            fake.change(Some(1), None);
            time.pass(Duration::from_secs(5), false);
            let opened = fake.outputs().open.first().expect("it is open").at;
            let began_after = began.lock().unwrap().expect("it began").saturating_duration_since(opened);
            let behind = Counted::behind(&frame, &began);
            assert!(behind.abs() < 0.02, "{behind:.3} s behind its clock, on one {late} ms late, opened in {slow} ms");
            let heard = frames_heard(&fake, 1);
            assert!(
                heard.windows(2).all(|two| two[1].1 - two[0].1 == 1),
                "none missing, on one {late} ms late, opened in {slow} ms"
            );
            if late < 1000 {
                assert_eq!(heard[0].1, 0, "heard from its first frame, on one {late} ms late, opened in {slow} ms");
                let most = Duration::from_millis(late + 40);
                assert!(began_after < most, "it began {began_after:?} after an opening of {slow} ms, {late} ms late");
            } else {
                assert!(began_after < Duration::from_millis(1050), "it waited {began_after:?}");
            }
        }
    }

    /// Of a stop far longer than is let go of at once, nothing is forgotten: the rest is let go
    /// after it, so a video's sound comes to its place all the same.
    #[test]
    fn however_long_an_output_stopped_all_that_was_missed_is_let_go() {
        let _plays = plays_into_the_mix();
        let (mixer, mixed) = rodio::mixer::mixer(2, RATE);
        let video = Counted::new(true);
        let frame = video.frame.clone();
        mixer.add(video);
        let kept = Kept::new(Tap::new(mixed, 2, RATE, false), 2, RATE);
        let began = Instant::now();
        kept.next_reader().take(960).for_each(drop);
        let stopped = CATCH_UP_MOST * 3 + Duration::from_secs(1);
        {
            let mut played = kept.lock();
            played.at = played.at.checked_sub(stopped).expect("the clock goes back that far");
        }
        kept.stands_still(kept.turn.chunks.load(Ordering::Relaxed));
        for _ in 0..6 {
            kept.stand_in();
        }
        let due = (stopped + began.elapsed()).as_secs_f64();
        let let_go = frame.load(Ordering::Relaxed) as f64 / f64::from(RATE);
        assert!((let_go - due).abs() < 1.0, "{let_go} s let go of {due}");
    }

    /// Eight hours, as a computer that slept: only the last ten minutes are read through, a minute
    /// at a time, and then what comes next is due now.
    #[test]
    fn of_a_night_asleep_only_the_last_minutes_are_let_go_one_by_one() {
        let _plays = plays_into_the_mix();
        let (mixer, mixed) = rodio::mixer::mixer(2, RATE);
        let video = Counted::new(true);
        let frame = video.frame.clone();
        mixer.add(video);
        let kept = Kept::new(Tap::new(mixed, 2, RATE, false), 2, RATE);
        kept.next_reader().take(960).for_each(drop);
        let woke = Instant::now() + Duration::from_secs(8 * 3600);
        let mut played = kept.lock();
        for _ in 0..=MISSED_MOST.as_secs() / CATCH_UP_MOST.as_secs() {
            kept.catch_up(&mut played, woke);
        }
        let short = woke.saturating_duration_since(played.taken_to(2, RATE));
        assert!(short < Duration::from_millis(1), "{short:?} is still to be let go of");
        let let_go = frame.load(Ordering::Relaxed) as f64 / f64::from(RATE);
        assert!((let_go - MISSED_MOST.as_secs_f64()).abs() < 1.0, "{let_go} s were read");
    }

    /// An output that takes its sound a large part at a time asks for nothing in between, and
    /// hasn't stopped: nothing is let go, and nothing is silent.
    #[test]
    fn an_output_that_takes_large_parts_is_not_one_that_stopped() {
        for part in [100, 120, 250].map(Duration::from_millis) {
            let played_in_time = (0..5).any(|_| {
                let fake = Fake::default();
                fake.change(Some(1), None);
                fake.outputs().part = part;
                with_keeper(&fake, |mixer, _| {
                    mixer.add(Counted::new(true));
                    std::thread::sleep(Duration::from_secs(2));
                });
                // A computer so busy that the sound came late is another matter: once more then.
                if fake.outputs().longest_wait >= STOPPED / 2 {
                    return false;
                }
                let heard = frames_heard(&fake, 1);
                assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1), "parts of {part:?}: some let go");
                let all = fake.outputs().heard.iter().skip_while(|(_, frame, _)| frame[1] == 0.0).count();
                assert_eq!(all, heard.len(), "parts of {part:?}: some silent");
                true
            });
            if !played_in_time {
                crate::skipped_in_part("an output that takes large parts: this computer is too busy to play in time");
            }
        }
    }

    /// Eight moves in a row, between outputs that take 22 ms of sound first and then 10 ms at a time,
    /// as on Windows, or 100 ms at a time: a video's sound is heard as far from its clock after them as before, told from
    /// the frames the outputs themselves played; and a track misses no frame.
    #[test]
    fn nothing_adds_up_over_eight_moves() {
        for (part, in_hand) in [(10, 12), (100, 0)] {
            nothing_adds_up(part, in_hand);
        }
    }

    fn nothing_adds_up(part: u64, in_hand: u64) {
        let in_time = (0..5).any(|_| {
            let fake = Fake::default();
            let video = Counted::new(true);
            let began = video.began.clone();
            moves_eight_times(&fake, video, part, in_hand);
            if fake.outputs().longest_wait >= Duration::from_millis(30) {
                return false;
            }
            let began = began.lock().unwrap().expect("it began");
            let outputs = fake.outputs();
            let after = |at: Instant| {
                at.saturating_duration_since(began).as_secs_f64() - began.saturating_duration_since(at).as_secs_f64()
            };
            // How far ahead of its clock each output played the video, in ms.
            let ahead: Vec<f64> = (1..=outputs.opened.len())
                .map(|opening| {
                    let opened = after(outputs.opened[opening - 1].1);
                    let heard = outputs.heard.iter().filter(|(.., serial)| *serial == opening).enumerate();
                    let mut ahead: Vec<f64> = heard
                        .filter(|(_, (_, frame, _))| frame[1] > 0.9)
                        .map(|(at, (_, frame, _))| {
                            1000.0 * ((f64::from(frame[0] / frame[1]) - at as f64) / f64::from(RATE) - opened)
                        })
                        .collect();
                    ahead.sort_by(f64::total_cmp);
                    ahead[ahead.len() / 2]
                })
                .collect();
            assert_eq!(ahead.len(), 9, "it moved eight times");
            let step = a_move(&ahead);
            assert!(step.abs() < 1.5, "parts of {part} ms: {step:.2} ms a move: {ahead:.1?} ms ahead of its clock");
            // One output the stand-in looked at late is let be, and told of; two, or one by 30 ms, are
            // not. A start out of place by itself is also told, in its own time, by
            // `a_video_waits_for_an_output_just_opened_and_not_for_one_that_takes_no_sound`.
            let off = out_of_place(&ahead);
            assert!(
                off.len() < 2 && off.iter().all(|(_, by)| by.abs() < 30.0),
                "parts of {part} ms: out of place, and by how many ms: {off:.1?}, of {ahead:.1?} ms ahead of its clock"
            );
            if let [(at, by)] = off[..] {
                crate::skipped_in_part(&format!(
                    "the place of output {at} of eight moves, {by:.1} ms from the others', in parts of {part} ms: looked at late"
                ));
            }
            true
        });
        if !in_time {
            crate::skipped_in_part("eight moves in a row: this computer is too busy to play in time");
        }
        let fake = Fake::default();
        moves_eight_times(&fake, Counted::new(false), part, in_hand);
        let heard = frames_heard(&fake, 1);
        assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1), "none missing, none twice");
    }

    /// How much is added at each move: the middle one of the steps between every two outputs. A
    /// busy computer can put one output's place wrong (a stand-in output looked at 20 ms late has it
    /// wrong by as much, less than the wait allowed above). Told from the first and the last alone,
    /// one such place was 2.6 ms a move with the eight after it level (26 December).
    fn a_move(ahead: &[f64]) -> f64 {
        let mut steps: Vec<f64> = (0..ahead.len())
            .flat_map(|at| (at + 1..ahead.len()).map(move |to| (ahead[to] - ahead[at]) / (to - at) as f64))
            .collect();
        steps.sort_by(f64::total_cmp);
        steps[steps.len() / 2]
    }

    /// The outputs more than 15 ms from the middle one's place, counted from 0, and by how much.
    fn out_of_place(ahead: &[f64]) -> Vec<(usize, f64)> {
        let mut sorted = ahead.to_vec();
        sorted.sort_by(f64::total_cmp);
        let middle = sorted[sorted.len() / 2];
        ahead.iter().map(|ahead| ahead - middle).enumerate().filter(|(_, by)| by.abs() > 15.0).collect()
    }

    #[test]
    fn what_adds_up_is_told_from_one_output_that_was_late() {
        let late_at_first = [24.6, 4.5, 1.5, 3.8, 1.7, 3.9, 6.4, 3.7, 3.5];
        assert!(a_move(&late_at_first).abs() < 0.5, "{}", a_move(&late_at_first));
        let off = out_of_place(&late_at_first);
        assert!(matches!(off[..], [(0, by)] if (20.0..22.0).contains(&by)), "{off:?}");
        assert_eq!(out_of_place(&[4.0, 4.0, 24.0, 4.0, 4.0, 4.0, -16.0, 4.0, 4.0]), [(2, 20.0), (6, -20.0)]);
        for each in [2.0, -2.0] {
            for late in 0..9 {
                let mut ahead: Vec<f64> = (0..9).map(|at| 4.0 + each * f64::from(at)).collect();
                ahead[late] += 25.0;
                assert!((a_move(&ahead) - each).abs() < 0.5, "{each} a move, output {late} late: {}", a_move(&ahead));
            }
        }
    }

    fn moves_eight_times(fake: &Fake, plays: Counted, part: u64, in_hand: u64) {
        fake.change(Some(1), None);
        fake.outputs().part = Duration::from_millis(part);
        fake.outputs().ahead = Duration::from_millis(in_hand);
        with_keeper(fake, |mixer, _| {
            mixer.add(plays);
            some_time();
            for at in 0..8 {
                let closed = fake.outputs().closed.len();
                fake.change(Some(2 - at % 2), None);
                until("it has moved", || fake.outputs().closed.len() > closed);
                some_time();
            }
        });
    }

    /// An hour of sound cards a little fast or slow, asking now early and now late, in parts of 10 to
    /// 250 ms, some with more in hand: none has stopped, and when they play is still told rightly.
    /// One that asks 150 ms late has.
    #[test]
    fn a_stream_that_is_only_uneven_has_not_stopped() {
        let first = Instant::now();
        for (chunks, in_hand) in [(1, 0), (1, 12), (2, 0), (10, 0), (12, 100), (25, 0)] {
            for fast in [0.0, 0.0002, -0.0002] {
                let what = format!("{chunks} chunks at a time, {in_hand} ms in hand, {fast} faster");
                let mut clock = Clock::default();
                let (part, in_hand) = (f64::from(chunks) * 0.01, f64::from(in_hand) / 1000.0);
                let parts = (3600.0 / part) as u32;
                let asks_at = |part_at: u32| {
                    let uneven = f64::from(part_at * 7 % 5) / 1000.0;
                    first
                        + Duration::from_secs_f64(
                            (f64::from(part_at) * part * (1.0 - fast) - in_hand).max(0.0) + uneven,
                        )
                };
                for part_at in 0..parts {
                    for _ in 0..chunks {
                        assert!(!clock.asks(asks_at(part_at), RATE), "{what}: it stopped at part {part_at}");
                        clock.frames += u64::from(RATE / CHUNKS_A_SECOND);
                    }
                }
                let plays_at = clock.plays_at(RATE).unwrap();
                let truly = first + Duration::from_secs_f64(f64::from(parts) * part * (1.0 - fast));
                let off = plays_at.max(truly) - plays_at.min(truly);
                assert!(off < Duration::from_millis(10), "{what}: {off:?} off");
                assert!(clock.asks(truly + Duration::from_millis(150), RATE), "{what}: a stop goes unseen");
            }
        }
    }

    /// The output to move to takes no sound for some tenths of a second after it is opened, as on a
    /// Mac: the one in use plays on until it does, and a video's sound is with its clock after it,
    /// also after several moves in a row.
    #[test]
    fn the_output_in_use_plays_on_until_the_next_one_takes_sound() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, _| {
            let video = Counted::new(true);
            let (frame, began) = (video.frame.clone(), video.began.clone());
            mixer.add(video);
            some_time();
            fake.outputs().late = Duration::from_millis(280);
            for next in [2, 1, 2] {
                let closed = fake.outputs().closed.len();
                fake.change(Some(next), None);
                until("it has moved", || fake.outputs().closed.len() > closed);
                Counted::keeps_to_its_clock("moved", &frame, &began);
            }
        });
        let heard = frames_heard(&fake, 1);
        for two in heard.windows(2).filter(|two| two[0].0 != two[1].0) {
            let missed = two[1].1 - two[0].1;
            assert!(missed < u64::from(RATE) / 10, "{missed} frames missed from {} to {}", two[0].0, two[1].0);
        }
    }

    /// The computer sends its sound to another output (a TV switched on after the app): what
    /// plays moves over, with no frame lost, none heard twice, and no click, and the output left
    /// is closed.
    #[test]
    fn the_sound_moves_to_the_computers_new_output_losing_and_doubling_nothing() {
        // An output that isn't played for as long as it has to fade out is left with a click, as it must
        // be: a run in which this computer was that busy says nothing, and another is made.
        for _ in 0..5 {
            let fake = Fake::default();
            fake.change(Some(1), None);
            with_keeper(&fake, |mixer, gone| {
                mixer.add(Counted::new(false));
                some_time();
                fake.change(Some(2), None);
                until("the old output is closed", || fake.0.lock().unwrap().closed == [1]);
                some_time();
                assert_eq!(gone_for(gone), None, "never without one");
            });
            let longest_wait = fake.0.lock().unwrap().longest_wait;
            if longest_wait * 2 < LEAVES_WITHIN {
                return moved_losing_and_doubling_nothing(&fake);
            }
        }
        crate::skipped_in_part("the sound moving to another output: this computer is too busy to play in time");
    }

    fn moved_losing_and_doubling_nothing(fake: &Fake) {
        let heard = frames_heard(fake, 1);
        let moved = heard.iter().position(|(on, ..)| *on == 2).expect("heard on the new output");
        assert!(moved > 10_000 && heard.len() - moved > 10_000, "{moved} of {}", heard.len());
        assert!(heard[moved..].iter().all(|(on, ..)| *on == 2), "only on the new one from then on");
        // Only the frames the fade makes silent are missing.
        assert!(heard.windows(2).all(|two| (1..=2).contains(&(two[1].1 - two[0].1))), "in order, none missing");
        assert!(heard[moved - 1].2 < 0.01 && heard[moved].2 < 0.01, "out of one and into the other");
        assert_eq!(fake.0.lock().unwrap().opened.len(), 2);
    }

    /// The output in use goes away with one error told, as on Windows, and the computer has no
    /// other: a track waits where it is, a video's sound stays with its clock, one that begins
    /// meanwhile begins, and all are heard on the next output, with no restart. In a time of its own: a
    /// busy computer wakes the keeper late, which says nothing of how it keeps the sound with its clock.
    #[test]
    fn an_output_that_goes_away_is_replaced_by_the_next_with_every_sound_in_its_place() {
        let _plays = plays_into_the_mix();
        let fake = Fake::default();
        fake.change(Some(1), None);
        let mut time = InOwnTime::on(&fake, fake.clone());
        let gone = time.keeper.gone.clone();
        let since_when = || *gone.lock().unwrap();
        // In every look over 0.4 s, not only in most: nothing here is ever late by chance.
        let keeps_to_its_clock = |time: &mut InOwnTime<Fake>, what: &str, frame: &AtomicU64, began: &Mutex<_>| {
            for look in 0..100 {
                time.pass(Duration::from_millis(4), false);
                let behind = Counted::behind(frame, began);
                assert!(behind.abs() < 0.03, "the video {what}: {behind:.3} s behind its clock at look {look}");
            }
        };
        let (track, video) = (Counted::new(false), Counted::new(true));
        let (track_at, frame, began) = (track.frame.clone(), video.frame.clone(), video.began.clone());
        time.mixer.add(track);
        time.mixer.add(video);
        time.pass(Duration::from_millis(400), false);
        assert!(since_when().is_none());
        fake.change(None, Some(1));
        time.pass(Duration::from_millis(200), false);
        let went = since_when().expect("the output is known to be gone");
        assert_eq!(fake.outputs().closed, [1]);
        let held = track_at.load(Ordering::Relaxed);
        assert!(held > 10_000, "the track had played");
        // A video begun meanwhile: its clock is its sound's, so its pictures would stand.
        let later = Counted::new(true);
        let (later_frame, later_began) = (later.frame.clone(), later.began.clone());
        time.mixer.add(later);
        time.pass(Duration::from_millis(100), false);
        assert!(later_began.lock().unwrap().is_some(), "a video begun with no output begins");
        time.pass(Duration::from_millis(1500), false);
        assert_eq!(since_when(), Some(went), "it is gone since it went");
        assert_eq!(track_at.load(Ordering::Relaxed), held, "the track waits");
        for (what, frame, began) in [("playing", &frame, &began), ("begun", &later_frame, &later_began)] {
            keeps_to_its_clock(&mut time, &format!("{what} with no output"), frame, began);
        }
        fake.change(Some(2), None);
        time.pass(Duration::from_millis(1100), false);
        assert!(since_when().is_none(), "the sound is back");
        for (what, frame, began) in [("playing", &frame, &began), ("begun", &later_frame, &later_began)] {
            keeps_to_its_clock(&mut time, &format!("{what}, after"), frame, began);
        }
        assert!(track_at.load(Ordering::Relaxed) > held + 10_000, "the track goes on");
        assert!(frames_heard(&fake, 3).iter().any(|(on, ..)| *on == 2));
    }

    /// A track alone goes on from the very frame it stopped at.
    #[test]
    fn a_track_goes_on_from_where_its_output_went_away() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            // Unplugged, and Windows chooses another at once.
            fake.change(Some(2), Some(1));
            until("it plays on the other", || {
                fake.0.lock().unwrap().heard.iter().any(|(on, f, _)| *on == 2 && f[1] > 0.5)
            });
            assert_eq!(gone_for(gone), None);
            // Plugged in again, chosen again: it goes back.
            fake.change(Some(1), None);
            until("it goes back", || fake.0.lock().unwrap().closed == [1, 2]);
            some_time();
        });
        let heard = frames_heard(&fake, 1);
        assert!(heard.windows(2).all(|two| (1..=2).contains(&(two[1].1 - two[0].1))), "in order, none missing");
        assert_eq!(heard.last().map(|(on, ..)| *on), Some(1));
    }

    /// Nothing at all to play through as the first track is asked for: no error, and it is heard
    /// once the TV is switched on.
    #[test]
    fn an_output_asked_for_before_the_computer_has_one_is_opened_when_it_has() {
        let fake = Fake::default();
        with_keeper(&fake, |mixer, gone| {
            assert!(gone_for(gone).is_some());
            mixer.add(Counted::new(false));
            some_time();
            fake.change(Some(2), None);
            until("it plays", || fake.0.lock().unwrap().heard.iter().any(|(_, frame, _)| frame[1] > 0.5));
            assert_eq!(gone_for(gone), None);
        });
        assert!(frames_heard(&fake, 1).iter().take(3).any(|(_, frame, _)| *frame <= 1), "from its beginning");
    }

    /// A new output that refuses to open costs nothing: the one in use plays on, and the new one
    /// is tried again, not before a second has passed, until it takes the sound.
    #[test]
    fn a_new_output_that_cannot_be_opened_leaves_the_sound_where_it_is() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        fake.0.lock().unwrap().refuse = vec![2];
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            fake.change(Some(2), None);
            until("tried", || fake.0.lock().unwrap().opened.len() == 2);
            some_time();
            assert_eq!(gone_for(gone), None);
            assert!(fake.0.lock().unwrap().closed.is_empty());
            fake.0.lock().unwrap().refuse.clear();
            until("it moves", || fake.0.lock().unwrap().closed == [1]);
            some_time();
        });
        let opened = fake.0.lock().unwrap().opened.clone();
        assert!(opened[2].1 - opened[1].1 >= OPENED_AGAIN_APART, "{:?} apart", opened[2].1 - opened[1].1);
        let heard = frames_heard(&fake, 1);
        assert!(heard.windows(2).all(|two| (1..=2).contains(&(two[1].1 - two[0].1))), "in order, none missing");
    }

    /// The mixer breaks and can't be opened for some seconds (another program holds it, its driver
    /// starts again), and stays the output the computer sends its sound to. Another output plays
    /// meanwhile, but not before the mixer has had its time to come back, and the sound goes back
    /// to the mixer once it opens, with nothing lost.
    #[test]
    fn sound_that_another_output_took_over_goes_back_to_the_computers_own() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            {
                let mut outputs = fake.0.lock().unwrap();
                (outputs.refuse, outputs.another) = (vec![1], Some(2));
            }
            fake.change(Some(1), Some(1));
            until("another plays", || fake.played(2) > 10_000);
            assert_eq!(gone_for(gone), None);
            let tries = fake.0.lock().unwrap().opened.len();
            until("its own is tried again", || fake.0.lock().unwrap().opened.len() > tries);
            assert_eq!(fake.0.lock().unwrap().closed, [1], "the other plays on meanwhile");
            fake.0.lock().unwrap().refuse.clear();
            until("it goes back", || fake.0.lock().unwrap().closed == [1, 2]);
            some_time();
            assert_eq!(fake.0.lock().unwrap().open.len(), 1);
        });
        let heard = frames_heard(&fake, 1);
        assert_eq!(heard.last().map(|(on, ..)| *on), Some(1));
        assert!(heard.windows(2).all(|two| (1..=2).contains(&(two[1].1 - two[0].1))), "in order, none missing");
        let opened = fake.0.lock().unwrap().opened.clone();
        let (broke, other) = (opened[1].1, opened.iter().find(|(on, _)| *on == 2).expect("opened").1);
        assert!(other - broke >= Duration::from_millis(1900), "its own had {:?} to come back", other - broke);
        assert_eq!(opened.iter().filter(|(on, _)| *on == 2).count(), 1, "the other is opened once");
    }

    /// While another output plays, trying the computer's own again costs what plays nothing, though
    /// the opening takes long: the sound goes on during it, every frame in its place.
    #[test]
    fn trying_the_computers_own_output_again_costs_what_plays_nothing() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        {
            let mut outputs = fake.0.lock().unwrap();
            (outputs.refuse, outputs.another) = (vec![1], Some(2));
        }
        with_keeper(&fake, |mixer, _| {
            mixer.add(Counted::new(false));
            until("another plays", || fake.played(2) > 1_000);
            fake.0.lock().unwrap().slow = Duration::from_millis(900);
            for _ in 0..2 {
                until("a try begins", || fake.0.lock().unwrap().opening);
                let before = fake.played(2);
                std::thread::sleep(Duration::from_millis(500));
                assert!(fake.0.lock().unwrap().opening, "still trying");
                let played = fake.played(2) - before;
                assert!(played > 20_000, "it went on during the try: {played} frames in half a second");
                until("the try ends", || !fake.0.lock().unwrap().opening);
            }
        });
        // Nothing clicked, and past the fade it was as loud as ever, with no frame missing.
        let heard = frames_heard(&fake, 1);
        assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1 && two[1].2 >= two[0].2), "without a gap");
        assert_eq!(fake.0.lock().unwrap().closed, [2], "closed only as it is let go");
    }

    /// Somebody chooses the TV as the computer's output while the mixer is away and the TV plays
    /// in its place: the TV is where the sound belongs then, and it stays there when the mixer
    /// could be opened again.
    #[test]
    fn an_output_chosen_while_it_stood_in_for_another_keeps_the_sound() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            {
                let mut outputs = fake.0.lock().unwrap();
                (outputs.refuse, outputs.another) = (vec![1], Some(2));
            }
            fake.change(Some(1), Some(1));
            until("the TV plays", || fake.played(2) > 1_000);
            fake.change(Some(2), None);
            some_time();
            some_time();
            fake.0.lock().unwrap().refuse.clear();
            let opened = fake.0.lock().unwrap().opened.len();
            // Longer than the longest wait for another try.
            std::thread::sleep(BACK_WITHIN + Duration::from_millis(1500));
            let outputs = fake.0.lock().unwrap();
            assert!(outputs.opened[opened..].iter().all(|(on, _)| *on == 2), "{:?}", &outputs.opened[opened..]);
            assert!(outputs.open.iter().all(|open| open.device == 2) && outputs.open.len() == 1);
            drop(outputs);
            assert_eq!(gone_for(gone), None);
        });
        let heard = frames_heard(&fake, 1);
        assert_eq!(heard.last().map(|(on, ..)| *on), Some(2));
        assert!(heard.windows(2).all(|two| (1..=2).contains(&(two[1].1 - two[0].1))), "in order, none missing");
    }

    /// One that comes back at once keeps the sound: no other output is opened.
    #[test]
    fn an_output_held_up_for_a_moment_keeps_the_sound() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            {
                let mut outputs = fake.0.lock().unwrap();
                (outputs.refuse, outputs.another) = (vec![1], Some(2));
            }
            fake.change(Some(1), Some(1));
            until("tried", || fake.0.lock().unwrap().opened.len() == 2);
            fake.0.lock().unwrap().refuse.clear();
            until("it plays again", || gone_for(gone).is_none());
        });
        assert!(fake.0.lock().unwrap().opened.iter().all(|(on, _)| *on == 1));
    }

    /// The computer's own output can't be opened as the first thing plays: another takes it at
    /// once, and it goes to its own as soon as that opens.
    #[test]
    fn sound_that_began_on_another_output_goes_to_the_computers_own() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        {
            let mut outputs = fake.0.lock().unwrap();
            (outputs.refuse, outputs.another) = (vec![1], Some(2));
        }
        with_keeper(&fake, |mixer, _| {
            mixer.add(Counted::new(false));
            until("another plays", || fake.played(2) > 10_000);
            fake.0.lock().unwrap().refuse.clear();
            until("it goes to its own", || fake.0.lock().unwrap().closed == [2]);
            some_time();
        });
        assert_eq!(frames_heard(&fake, 1).last().map(|(on, ..)| *on), Some(1));
    }

    /// The sound library panics over an output that went away as it was opened, as on Windows: it
    /// is tried again, and the sound is back without starting the app again.
    #[test]
    fn a_sound_library_that_panics_as_an_output_opens_ends_nothing() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            fake.0.lock().unwrap().panics = 1;
            fake.change(Some(2), Some(1));
            until("the library panics", || fake.0.lock().unwrap().panics == 0);
            until("the sound is back", || gone_for(gone).is_none() && fake.played(2) > 1_000);
        });
    }

    /// An output that breaks at once each time is opened again, but never within a second; an
    /// error a stream went on from, where that can be, closes nothing; and an output that takes
    /// no more sound without a word is broken too.
    #[test]
    fn a_sound_output_that_broke_is_closed_and_opened_again() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            mixer.add(Counted::new(false));
            some_time();
            assert_eq!(fake.0.lock().unwrap().opened.len(), 1, "nothing told: nothing is opened");
            for openings in [2, 3] {
                fake.change(Some(1), Some(1));
                until("opened again", || fake.0.lock().unwrap().opened.len() == openings);
                until("playing", || gone_for(gone).is_none());
            }
            // Silent, with nothing told.
            fake.0.lock().unwrap().open[0].dead = true;
            until("opened again", || fake.0.lock().unwrap().opened.len() == 4);
        });
        let outputs = fake.0.lock().unwrap();
        for two in outputs.opened[1..].windows(2) {
            assert!(two[1].1 - two[0].1 >= OPENED_AGAIN_APART, "{:?} apart", two[1].1 - two[0].1);
        }
        assert_eq!(outputs.closed, [1, 1, 1, 1]);
    }

    /// Where it takes three, an error or two followed by a look with none is one the stream went on
    /// from.
    #[test]
    fn an_error_a_stream_went_on_from_closes_nothing_where_it_takes_three() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        let (mut keeper, _mixer) = Keeper::start(Linux(fake.clone()));
        let tell = |times| {
            let broken = fake.0.lock().unwrap().open[0].broken.clone();
            let mut told = broken.lock().unwrap();
            told.first.get_or_insert_with(|| "a short write".to_owned());
            told.times += times;
        };
        tell(1);
        keeper.look();
        keeper.look();
        tell(1);
        keeper.look();
        keeper.look();
        assert_eq!(fake.0.lock().unwrap().opened.len(), 1, "one now and then is no harm");
        // Coming look after look, fewer than three in each.
        for _ in 0..3 {
            tell(1);
            keeper.look();
        }
        assert_eq!(fake.0.lock().unwrap().opened.len(), 2, "without end, it is broken");
        assert_eq!(fake.0.lock().unwrap().closed, [1]);
    }

    /// An output that takes only another rate than what plays was made for keeps the sound's
    /// pace: ten minutes of it take ten minutes of sound, to the frame.
    #[test]
    fn sound_moved_to_an_output_of_another_rate_keeps_its_pace() {
        let _plays = plays_into_the_mix();
        let (mixer, mixed) = rodio::mixer::mixer(2, RATE);
        let kept = Kept::new(Tap::new(mixed, 2, RATE, false), 2, RATE);
        let counted = Counted::new(false);
        let frame = counted.frame.clone();
        mixer.add(counted);
        for (rate, channels) in [(44_100, 2), (96_000, 8)] {
            let (mixer, mut mixed) = rodio::mixer::mixer(channels, rate);
            let reader = kept.next_reader();
            kept.read_by(reader.id);
            mixer.add(reader);
            let before = frame.load(Ordering::Relaxed);
            for _ in 0..u64::from(rate) * 600 * u64::from(channels) {
                mixed.next();
            }
            let taken = frame.load(Ordering::Relaxed) - before;
            assert!(taken.abs_diff(u64::from(RATE) * 600) <= 3, "{taken} frames in ten minutes at {rate} Hz");
        }
    }

    /// The keeper is held up opening the next output, and lets go of what was missed at once: a
    /// video that starts meanwhile doesn't start in that, but on the output, from its first frame,
    /// and in step with its clock.
    #[test]
    fn a_video_that_starts_as_the_next_output_opens_is_heard_from_its_first_frame() {
        let fake = Fake::default();
        fake.change(Some(1), None);
        with_keeper(&fake, |mixer, gone| {
            some_time();
            fake.0.lock().unwrap().slow = Duration::from_millis(900);
            fake.change(Some(2), Some(1));
            until("the next output is being opened", || {
                let outputs = fake.0.lock().unwrap();
                outputs.opening && outputs.closed == [1]
            });
            std::thread::sleep(Duration::from_millis(200));
            assert!(fake.0.lock().unwrap().opening, "still opening");
            let video = Counted::new(true);
            let (frame, began) = (video.frame.clone(), video.began.clone());
            mixer.add(video);
            until("it is open", || gone_for(gone).is_none());
            some_time();
            Counted::keeps_to_its_clock("begun as the next output opens", &frame, &began);
        });
        let heard = frames_heard(&fake, 1);
        assert_eq!((heard[0].0, heard[0].1), (2, 0), "from its first frame, on the next output");
        assert!(heard.windows(2).all(|two| two[1].1 - two[0].1 == 1), "with none missing");
    }

    #[test]
    fn how_long_after_it_is_heard_is_told_to_another_thread_as_it_changes() {
        let (one, other) = (HeardNow::default(), super::Heard::of_buffer(ROOM_BUFFER, 48_000));
        let theirs = one.clone();
        assert_eq!(theirs.get(), None);
        one.set(Some(other));
        let told = theirs.get().expect("known now");
        assert_eq!((told.block.as_micros(), told.mean.as_micros()), (32_000, 37_333));
        one.set(None);
        assert_eq!(theirs.get(), None);
    }

    #[test]
    fn a_room_cards_delay_is_three_quarters_of_its_buffer_for_a_block_and_more_for_a_sample() {
        let heard = super::Heard::of_buffer(ROOM_BUFFER, 44_100);
        assert_eq!(heard.block.as_micros(), 34_829, "1536 frames");
        assert_eq!(heard.mean.as_micros(), 40_634, "1792 frames");
        // At 48 kHz, as a Room box's card is opened by name, and as `of` says for a quarter.
        let heard = super::Heard::of(ROOM_BUFFER, ROOM_BUFFER / 4, 48_000);
        assert_eq!(heard, super::Heard::of_buffer(ROOM_BUFFER, 48_000));
        assert_eq!(heard.block.as_micros(), 32_000, "1536 frames");
        assert_eq!(heard.mean.as_micros(), 37_333, "1792 frames");
        // A card that gave another block: the rest of its buffer for a block's first sample.
        let heard = super::Heard::of(2048, 1024, 48_000);
        assert_eq!((heard.block.as_micros(), heard.mean.as_micros()), (21_333, 32_000));
    }

    /// An output that can't be opened again is tried less and less often, up to half a minute
    /// apart; one that opened is tried again a second after it breaks, however often it does.
    #[test]
    fn a_sound_output_that_cannot_be_opened_is_tried_less_and_less_often() {
        let second = Duration::from_secs(1);
        let most = OPENED_AGAIN_MOST;
        assert_eq!(wait_after(second, false, most), second * 2, "failed");
        assert_eq!(wait_after(second * 2, false, most), second * 4, "failed again");
        assert_eq!(wait_after(second * 20, false, most), most, "never longer than that");
        assert_eq!(wait_after(second * 4, false, BACK_WITHIN), BACK_WITHIN, "sooner while another plays");
        assert_eq!(wait_after(most, true, most), OPENED_AGAIN_APART, "opened: back to a second");
        assert_eq!(wait_after(OPENED_AGAIN_APART, true, most), OPENED_AGAIN_APART, "and so each time it breaks");
    }

    /// What a broken output's stream missed is let go before the next stream plays on, so a
    /// source in it is where it would have been had the sound not stopped (a video's sound
    /// with its pictures). Whole frames only, and only so much of a long gap.
    #[test]
    fn what_a_broken_output_missed_is_let_go_so_its_sound_keeps_its_place() {
        let _plays = plays_into_the_mix();
        struct Counting(Arc<AtomicU64>);
        impl Iterator for Counting {
            type Item = f32;
            fn next(&mut self) -> Option<f32> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Some(0.5)
            }
        }
        impl rodio::Source for Counting {
            fn current_span_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> rodio::ChannelCount {
                2
            }
            fn sample_rate(&self) -> rodio::SampleRate {
                RATE
            }
            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }
        let (mixer, mixed) = rodio::mixer::mixer(2, RATE);
        let taken = Arc::new(AtomicU64::new(0));
        mixer.add(Counting(taken.clone()));
        let kept = Kept::new(Tap::new(mixed, 2, RATE, true), 2, RATE);
        let mut playing = kept.next_reader();
        for _ in 0..1000 {
            playing.next();
        }
        drop(playing);
        let before = taken.load(Ordering::Relaxed);
        let stopped = Duration::from_millis(300);
        {
            let mut played = kept.played.lock().unwrap();
            played.at = played.at.checked_sub(stopped).expect("the clock goes back that far");
        }
        kept.nobody_reads();
        let missed = kept.keep_up();
        let let_go = taken.load(Ordering::Relaxed) - before;
        // Less the thousand samples (10 ms) taken already of what was due.
        assert!(missed >= stopped - Duration::from_millis(11), "{missed:?}");
        let expected = missed_samples(missed, RATE, 2);
        assert!(let_go.abs_diff(expected) <= 8, "{let_go} let go, {expected} missed in {missed:?}");
        assert!(!catching_up(), "only while letting go");
        assert_eq!(kept.played.lock().unwrap().tap.at, 0, "the next chunk for the mix starts afresh");
        assert_eq!(missed_samples(Duration::from_millis(250), 44_100, 2), 22_050, "whole frames");
        assert_eq!(missed_samples(CATCH_UP_MOST * 3, 48_000, 1), missed_samples(CATCH_UP_MOST, 48_000, 1));
    }

    fn gain(of: f32) -> Arc<AtomicU32> {
        Arc::new(AtomicU32::new(of.to_bits()))
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Every block due by `until`, each taken as it falls due, end to end: the left channel
    /// and the right.
    fn blocks(mix: &mut Mix, until: Duration) -> (Vec<f32>, Vec<f32>) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        while mix.due() <= until {
            let (heard, block) = mix.block(mix.due()).unwrap();
            // Each block's time is where the one before it ended: the times advance with
            // the samples (but for the clock following the sound card, a few samples a second).
            let since = heard.as_secs_f64() - (mix.due().as_secs_f64() - 0.040);
            assert!(since.abs() < 1e-6, "a block's time is 20 ms before it is due");
            assert_eq!(block.len(), BLOCK * 2);
            left.extend_from_slice(&block[..BLOCK]);
            right.extend_from_slice(&block[BLOCK..]);
        }
        (left, right)
    }

    #[test]
    fn a_block_is_20_ms_of_both_channels_and_goes_out_when_its_sound_has_been_heard() {
        let mut mix = Mix::new();
        mix.begin(ms(1000));
        // Not before its last sample's time; then one block for each 20 ms, never two at once.
        assert_eq!(mix.due(), ms(1020));
        assert!(mix.block(ms(1019)).is_none());
        let (heard, first) = mix.block(ms(1020)).unwrap();
        assert_eq!(heard, ms(1000), "its time is when its first sample is heard");
        assert_eq!(first.len(), BLOCK * 2);
        assert!(mix.block(ms(1020)).is_none());
        assert_eq!(mix.due(), ms(1040));
        // Silence when nothing plays, and it keeps coming: a block for every 20 ms that pass.
        assert!(first.iter().all(|sample| *sample == 0.0));
        let (left, _) = blocks(&mut mix, ms(2020));
        assert_eq!(left.len(), BLOCK * 50);
        assert_eq!(mix.due(), ms(2040));
    }

    #[test]
    fn sound_goes_out_at_the_time_it_is_heard_left_and_right_apart() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // Stereo at the mix's rate, heard from 50 ms on: left counts up, right is its negative.
        let samples: Vec<f32> = (1..=480).flat_map(|n| [n as f32, -(n as f32)]).collect();
        mix.feed(1, &gain(1.0), RATE, 2, &samples, ms(50));
        let (left, right) = blocks(&mut mix, ms(100));
        let from = 50 * 48;
        assert!(left[..from].iter().all(|sample| *sample == 0.0));
        assert_eq!(left[from..from + 480], (1..=480).map(|n| n as f32).collect::<Vec<_>>());
        assert_eq!(right[from..from + 480], (1..=480).map(|n| -(n as f32)).collect::<Vec<_>>());
        assert!(left[from + 480..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn chunks_that_come_in_bursts_are_laid_end_to_end() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // A sound card that asks for 4,096 samples at a time: eight chunks at the same moment,
        // each saying it is heard then. They follow one another all the same.
        let mut n = 0;
        for burst in 0..4u64 {
            let now = Duration::from_secs_f64(0.1 + burst as f64 * 4096.0 / 48000.0);
            for _ in 0..8 {
                let chunk: Vec<f32> = (0..512)
                    .map(|_| {
                        n += 1;
                        n as f32
                    })
                    .collect();
                mix.feed(1, &gain(1.0), RATE, 1, &chunk, now);
            }
        }
        let (left, right) = blocks(&mut mix, ms(1000));
        let heard: Vec<f32> = left.iter().copied().filter(|sample| *sample != 0.0).collect();
        assert_eq!(heard, (1..=4 * 4096).map(|n| n as f32).collect::<Vec<_>>());
        // One channel goes to both sides.
        assert_eq!(left, right);
        // And with no gap inside: the first to the last are next to one another.
        let first = left.iter().position(|sample| *sample != 0.0).unwrap();
        assert_eq!(first, 100 * 48);
        assert_eq!(left[first + 4 * 4096 - 1], (4 * 4096) as f32);
    }

    /// Feeds ten minutes of a sound card whose clock is not the computer's, in 10 ms chunks
    /// as its samples are asked for, taking the blocks as they fall due. Gives every sample
    /// that came out.
    fn ten_minutes_at(card_rate: f64) -> Vec<f32> {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        let mut out = Vec::new();
        let mut n = 0u32;
        for chunk in 0..60_000u32 {
            // The card takes 480 samples every 480 of its own samples' time.
            let now = Duration::from_secs_f64(1.0 + f64::from(chunk) * 480.0 / card_rate);
            out.extend(blocks(&mut mix, now).0);
            let samples: Vec<f32> = (0..480)
                .map(|_| {
                    n += 1;
                    n as f32
                })
                .collect();
            // Heard a moment after the card takes them, as a tapped output's are.
            mix.feed(1, &gain(1.0), RATE, 1, &samples, now + OUTPUT_DELAY);
        }
        out.extend(blocks(&mut mix, Duration::from_secs(700)).0);
        out
    }

    #[test]
    fn a_sound_card_a_little_fast_or_slow_loses_no_sample_and_gains_none_in_ten_minutes() {
        // 48,000.5 and 47,999.5 samples a second: 300 samples out by the end, far more than a
        // block's room, and one a great deal worse (a cheap USB card: 100 parts in a million).
        for card_rate in [48_000.5, 47_999.5, 48_004.8, 47_995.2] {
            let out = ten_minutes_at(card_rate);
            let first = out.iter().position(|sample| *sample != 0.0).unwrap();
            let all = 60_000 * 480;
            for (at, sample) in out[first..first + all].iter().enumerate() {
                assert_eq!(*sample, (at + 1) as f32, "at {card_rate}, sample {at}");
            }
            assert!(out[first + all..].iter().all(|sample| *sample == 0.0));
        }
    }

    #[test]
    fn the_blocks_keep_to_the_sound_cards_pace() {
        // Ten minutes at a fast card, which plays 2,880 samples more than the computer's clock
        // counts: the mix sends as many as the card played, so what waits to go out is still
        // only the last few moments' (the 60 ms a tapped output's sound is held, and the block
        // being filled), not those and 2,880 more. The sound never falls behind its pictures,
        // which follow the same card.
        let mut mix = Mix::new();
        mix.begin(ms(0));
        let card_rate = 48_004.8;
        for chunk in 0..60_000u32 {
            let now = Duration::from_secs_f64(1.0 + f64::from(chunk) * 480.0 / card_rate);
            while mix.block(now).is_some() {}
            mix.feed(1, &gain(1.0), RATE, 1, &[0.5; 480], now + OUTPUT_DELAY);
            let waiting = mix.inputs[0].waiting.len();
            assert!(
                chunk < 100 || (2 * BLOCK..=5 * BLOCK).contains(&waiting),
                "{waiting} samples wait after chunk {chunk}"
            );
        }
    }

    #[test]
    fn an_input_that_has_run_out_leaves_the_pace_to_the_one_playing() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // The music stopped a while ago; its output is still open, handing nothing over.
        mix.feed(1, &gain(1.0), RATE, 1, &[0.5; 480], ms(20));
        let _ = blocks(&mut mix, ms(1000));
        assert!(!mix.inputs[0].running);
        // A video's sound, on a card a little fast (48,100 samples a second): the mix follows
        // it, though the music's input came first.
        for chunk in 0..300u32 {
            let now = Duration::from_secs_f64(1.0 + f64::from(chunk) * 480.0 / 48_100.0);
            while mix.block(now).is_some() {}
            mix.feed(2, &gain(1.0), RATE, 1, &[0.25; 480], now + OUTPUT_DELAY);
        }
        assert!(mix.shift > 150.0, "the clock moved {} samples on", mix.shift);
        assert!(mix.inputs[1].waiting.len() <= 5 * BLOCK);
    }

    #[test]
    fn sound_that_stops_and_starts_again_is_heard_when_it_starts_again() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        mix.feed(1, &gain(1.0), RATE, 1, &[1.0; 480], ms(100));
        // Paused for two seconds: the next chunk is not a late piece of the first.
        let _ = blocks(&mut mix, ms(2000));
        mix.feed(1, &gain(1.0), RATE, 1, &[2.0; 480], ms(2100));
        let (left, _) = blocks(&mut mix, ms(2200));
        let from = 100 * 48;
        assert!(left[..from].iter().all(|sample| *sample == 0.0));
        assert!(left[from..from + 480].iter().all(|sample| *sample == 2.0));
    }

    #[test]
    fn two_inputs_are_added_together_each_at_its_own_loudness() {
        for rate in [RATE, 44_100] {
            let mut mix = Mix::new();
            mix.begin(ms(0));
            let (video, music) = (gain(1.0), gain(0.5));
            let frames = rate as usize / 50;
            // Conversion of the 44.1 kHz feeds needs the next frame for interpolation.
            let first = frames + usize::from(rate != RATE);
            let video_samples = vec![0.25; first * 2];
            let music_samples = vec![0.5; first];
            mix.feed(1, &video, rate, 2, &video_samples, ms(20));
            mix.feed(2, &music, rate, 1, &music_samples, ms(20));
            let (left, right) = blocks(&mut mix, ms(40));
            assert!(left[BLOCK..].iter().chain(&right[BLOCK..]).all(|sample| *sample == 0.5));
            // An input that goes takes its sound with it.
            mix.feed(1, &video, rate, 2, &video_samples[..frames * 2], ms(40));
            mix.feed(2, &music, rate, 1, &music_samples[..frames], ms(40));
            mix.forget(1);
            let (left, _) = blocks(&mut mix, ms(60));
            assert!(left.iter().all(|sample| *sample == 0.25));
        }
    }

    #[test]
    fn muting_takes_hold_at_once_for_sound_handed_over_ahead_of_its_time() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // A player that hands its sound over half a second before it is heard.
        let volume = gain(1.0);
        mix.feed(1, &volume, RATE, 1, &vec![0.5; 48_000], ms(500));
        let (left, _) = blocks(&mut mix, ms(600));
        assert!(left[..500 * 48].iter().all(|sample| *sample == 0.0));
        assert!(left[500 * 48..].iter().all(|sample| *sample == 0.5));
        volume.store(0.0f32.to_bits(), Ordering::Relaxed);
        let (left, _) = blocks(&mut mix, ms(700));
        assert!(left.iter().all(|sample| *sample == 0.0), "muted");
        volume.store(0.5f32.to_bits(), Ordering::Relaxed);
        let (left, _) = blocks(&mut mix, ms(800));
        assert!(left.iter().all(|sample| *sample == 0.25), "half as loud");
        // Paused: what was handed over ahead is not heard.
        mix.flush(1);
        let (left, _) = blocks(&mut mix, ms(1000));
        assert!(left.iter().all(|sample| *sample == 0.0));
        // And what comes after the pause starts afresh at its own time.
        mix.feed(1, &volume, RATE, 1, &[1.0; 480], ms(1100));
        let (left, _) = blocks(&mut mix, ms(1200));
        assert_eq!(left.iter().position(|sample| *sample != 0.0), Some(100 * 48));
    }

    #[test]
    fn another_rate_is_brought_to_48000_keeping_its_pitch_and_loudness() {
        // One second of a 441 Hz tone at 44,100 samples a second: 100 samples a cycle.
        let tone: Vec<f32> = (0..44_100).map(|n| (n as f32 * std::f32::consts::TAU / 100.0).sin() * 0.5).collect();
        let mut conform = Conform::new(44_100, 1);
        let mut out = VecDeque::new();
        // In uneven pieces, as it would come.
        for piece in tone.chunks(441) {
            conform.feed(piece, &mut out);
        }
        // A second of sound is a second of sound: 48,000 samples, give or take the last one.
        assert!((47_998..=48_000).contains(&out.len()), "{} samples", out.len());
        // The same tone: 441 cycles in the second, as loud as it was.
        let left: Vec<f32> = out.iter().map(|frame| frame[0]).collect();
        let crossings = left.windows(2).filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0).count();
        assert!((440..=441).contains(&crossings), "{crossings} cycles");
        let peak = left.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!((0.49..=0.5).contains(&peak), "peak {peak}");
        assert!(out.iter().all(|frame| frame[0] == frame[1]));
        // Every sample close to the tone itself at that moment.
        for (n, sample) in left.iter().enumerate().step_by(97) {
            let exact = (n as f32 / 48_000.0 * 441.0 * std::f32::consts::TAU).sin() * 0.5;
            assert!((sample - exact).abs() < 0.002, "sample {n}: {sample} for {exact}");
        }
    }

    #[test]
    fn the_mix_takes_sound_at_another_rate_and_with_more_channels() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // Half a second at 44,100, six channels: the first two are kept.
        let samples: Vec<f32> = (0..22_050).flat_map(|_| [0.5, -0.5, 9.0, 9.0, 9.0, 9.0]).collect();
        mix.feed(1, &gain(1.0), 44_100, 6, &samples, ms(100));
        let (left, right) = blocks(&mut mix, ms(1000));
        let sounding = left.iter().filter(|sample| **sample == 0.5).count();
        assert!((23_998..=24_000).contains(&sounding), "{sounding} samples");
        assert_eq!(right.iter().filter(|sample| **sample == -0.5).count(), sounding);
    }

    #[test]
    fn a_mix_held_up_gives_up_what_it_missed_rather_than_send_it_late() {
        let mut mix = Mix::new();
        mix.begin(ms(0));
        // Nothing asked for two seconds (the computer slept): one block comes, the newest.
        assert!(mix.block(ms(2000)).is_some());
        assert!(mix.block(ms(2000)).is_none());
        assert_eq!(mix.due(), ms(2020));
    }

    #[test]
    fn the_tap_passes_every_sample_on_as_it_is_and_plays_silence_when_nothing_does() {
        let _plays = plays_into_the_mix();
        // What an output plays goes through the tap on its way to the sound card: the very
        // same samples come out, in order, whether or not anybody wants a copy.
        let (mixer, mixed) = rodio::mixer::mixer(2, 44_100);
        let mut tap = Tap::new(mixed, 2, 44_100, false);
        // Nothing playing yet: silence, never the end of the sound.
        assert_eq!(tap.by_ref().take(10).collect::<Vec<f32>>(), [0.0; 10]);
        let played: Vec<f32> = (0..9000).map(|n| ((n % 200) as f32 - 100.0) / 128.0).collect();
        mixer.add(rodio::buffer::SamplesBuffer::new(2, 44_100, played.clone()));
        assert_eq!(tap.by_ref().take(9000).collect::<Vec<f32>>(), played);
        assert_eq!(tap.by_ref().take(2000).collect::<Vec<f32>>(), [0.0; 2000]);
        assert_eq!((rodio::Source::channels(&tap), rodio::Source::sample_rate(&tap)), (2, 44_100));
    }

    #[test]
    fn a_test_copys_speakers_get_silence_while_the_sound_still_plays_through() {
        let _plays = plays_into_the_mix();
        // In a test copy the sound card hears nothing, though the sound plays on as before:
        // the mixer is read sample by sample, at the same pace, and nothing is left behind.
        let (mixer, mixed) = rodio::mixer::mixer(2, 44_100);
        let mut tap = Tap::new(mixed, 2, 44_100, true);
        let played: Vec<f32> = (0..9000).map(|n| ((n % 200) as f32 - 100.0) / 128.0).collect();
        mixer.add(rodio::buffer::SamplesBuffer::new(2, 44_100, played));
        assert_eq!(tap.by_ref().take(9000).collect::<Vec<f32>>(), vec![0.0; 9000]);
        assert_eq!(tap.mixed.next(), None, "every sample was taken from the mixer");
    }

    /// Runs `work`, and gives with what it returns how late, at the most, a timed wait of
    /// `wait` (on a channel, as the mix's thread waits) woke on another thread meanwhile: how
    /// late this computer wakes such a wait now, and so the mix's thread's. How late depends
    /// on how long the wait is, so the wait is the mix's.
    fn with_latest_wake<T>(wait: Duration, work: impl FnOnce() -> T) -> (T, Duration) {
        let done = Arc::new(AtomicBool::new(false));
        let theirs = done.clone();
        let waiting = std::thread::spawn(move || {
            let (_keep, never) = channel::<()>();
            let mut latest = Duration::ZERO;
            while !theirs.load(Ordering::Relaxed) {
                let began = Instant::now();
                let _ = never.recv_timeout(wait);
                latest = latest.max(began.elapsed().saturating_sub(wait));
            }
            latest
        });
        let done_with = work();
        done.store(true, Ordering::Relaxed);
        (done_with, waiting.join().unwrap_or_default())
    }

    /// Says that a part of a test was not judged here and why, where it is seen though the test
    /// passes (straight to the standard error, which the test harness doesn't hold back), and
    /// on GitHub as a notice on the run.
    fn say_skipped(what: &str, why: &str) {
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), "sp-video: skipped {what}: {why}");
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            let _ = writeln!(std::io::stdout(), "::notice title=Timing not judged::{what}: {why}");
        }
    }

    struct Heard {
        on: Arc<AtomicBool>,
        blocks: Sender<(Vec<f32>, SystemTime)>,
    }

    impl Listener for Heard {
        fn wanted(&self) -> bool {
            self.on.load(Ordering::Relaxed)
        }
        fn play(&self, planar: &[f32], heard: SystemTime) {
            let _ = self.blocks.send((planar.to_vec(), heard));
        }
    }

    #[test]
    fn listeners_are_handed_the_mix_while_they_want_it_and_nothing_is_copied_while_none_does() {
        // The app's one mix, with its thread: this is the only test that listens to it, and
        // nothing else may play into it meanwhile.
        let _alone = MIX.write().unwrap_or_else(PoisonError::into_inner);
        let (on, (tx, heard)) = (Arc::new(AtomicBool::new(false)), channel());
        let feed = Feed::new();
        assert!(!Feed::wanted(), "nobody listens yet");
        let listening = listen(Heard { on: on.clone(), blocks: tx });
        // Switched off: nothing is asked of the taps, and nothing comes.
        std::thread::sleep(ms(100));
        assert!(!Feed::wanted());
        feed.push(RATE, 1, Instant::now(), [0.5; 480].into_iter());
        assert!(heard.recv_timeout(ms(100)).is_err());
        // Switched on: blocks come, steadily, silent until something plays.
        let block = Duration::from_secs_f64(BLOCK as f64 / f64::from(RATE));
        let switched_on = SystemTime::now();
        on.store(true, Ordering::Relaxed);
        let (first, first_at) = heard.recv_timeout(ms(2000)).unwrap();
        let came = SystemTime::now();
        assert!(Feed::wanted());
        // Its time is the computer's clock's, when its first sample was heard: after it was
        // switched on, and a block's time before it came (it goes once its sound has been
        // heard), however late the thread woke to send it. (A couple of milliseconds for the
        // clock's own steps.)
        assert!(first_at + ms(2) >= switched_on, "its time {first_at:?} is before it was switched on, {switched_on:?}");
        assert!(
            first_at + block <= came + ms(2),
            "its time {first_at:?} is less than a block before it came, {came:?}"
        );
        assert_eq!(first.len(), BLOCK * 2);
        assert!(first.iter().all(|sample| *sample == 0.0));
        // A thread held up longer than this gives up what it missed (`Mix::block`, and
        // `a_mix_held_up_gives_up_what_it_missed_rather_than_send_it_late`).
        let behind = Duration::from_secs_f64(BEHIND / f64::from(RATE));
        let ((gave_up, took), late) = with_latest_wake(block, || {
            let began = Instant::now();
            let mut before = first_at;
            let mut gave_up = 0;
            for _ in 0..25 {
                let (_, at) = heard.recv_timeout(ms(2000)).unwrap();
                // Each block's time is 20 ms on from the one before, however late the thread
                // woke to send it (the blocks due then go at once, one after another); unless
                // it was held up past `behind`, when the next is the block of a moment ago.
                // Never anything between.
                let step = at.duration_since(before).unwrap_or_default();
                if step >= behind {
                    gave_up += 1;
                } else {
                    assert!(step > ms(15) && step < ms(25), "{step:?}");
                }
                before = at;
            }
            (gave_up, began.elapsed())
        });
        // 25 blocks are half a second of sound, and none goes before its sound has been heard.
        assert!(took > ms(400), "{took:?}");
        // Where the thread wakes in time they come at its pace, none given up. Each wake is a
        // timed wait of up to a block's time, and a block is given up only when one wakes more
        // than `behind` less a block late: where a wait of a block's time wakes over half that
        // late (on GitHub's virtual Macs up to 150 ms), the pace is not the mix's doing, and
        // isn't judged.
        let paced = took < ms(1500) && gave_up == 0;
        if !paced && late > (behind - block) / 2 {
            say_skipped(
                "listeners_are_handed_the_mix_while_they_want_it_and_nothing_is_copied_while_none_does: the pace",
                &format!(
                    "25 blocks took {took:.0?}, {gave_up} of them after a hold-up given up, the thread's waits waking late here (a wait of {block:.0?} woke up to {late:.0?} late)"
                ),
            );
        } else {
            assert!(
                paced,
                "25 blocks took {took:?}, {gave_up} given up (a wait of {block:?} woke up to {late:?} late here)"
            );
        }
        // What is handed over is heard, at its loudness: half a second of it, so that a
        // hold-up given up meanwhile can't take all of it.
        feed.set_gain(0.5);
        feed.push(RATE, 1, Instant::now() + ms(50), [0.5; 24_000].into_iter());
        let sounded = (0..100).any(|_| heard.recv_timeout(ms(2000)).unwrap().0.contains(&0.25));
        assert!(sounded);
        // Switched off again: once the thread has seen it, the blocks stop.
        on.store(false, Ordering::Relaxed);
        let began = Instant::now();
        while Feed::wanted() {
            assert!(began.elapsed() < ms(5000), "the mix's thread never saw nobody wants it");
            std::thread::sleep(ms(10));
        }
        while heard.try_recv().is_ok() {}
        assert!(heard.recv_timeout(ms(200)).is_err());
        drop(listening);
    }
}
