//! A separate deck for the live Media layer, with the same mixer and fades as file audio.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant, SystemTime};

use super::deck::{Controls, Deck, Order};
use super::resample::{Frame, Resampler, fold};
use super::ring::EDGE;
use super::stream::{AHEAD_KEEP, LIVE_KEEP, Shared};

#[derive(Default)]
pub struct Live {
    /// The computer's sound output being opened, or open, on a thread of its own.
    output: Option<Opening>,
    deck: Option<LiveDeck>,
    current: Option<Arc<Shared>>,
    // Keep a reference until the deck releases each track so it never frees the ring.
    held: Vec<Arc<Shared>>,
}

struct LiveDeck {
    rate: u32,
    /// How long after the card takes a sample it is heard, where that is known (a Room box):
    /// the sound is then timed by its sender's stamps (see [`Align`]).
    heard_after: Option<Duration>,
    orders: SyncSender<Order>,
    returned: Receiver<Arc<Shared>>,
}

impl LiveDeck {
    fn new(rate: u32) -> (Self, Deck) {
        let (orders, receive) = sync_channel(32);
        let (returned_out, returned) = sync_channel(64);
        let deck = Deck::new(rate, receive, returned_out, Arc::new(Controls::default()));
        (Self { rate, heard_after: None, orders, returned }, deck)
    }
}

/// The computer's sound output, opened and held on a thread of its own, as a video's is: opening
/// it can keep the computer waiting, and the window's thread never waits. The thread holds it
/// until this is let go.
struct Opening {
    /// The deck in it, once it is open, or why it couldn't be.
    answer: Receiver<Result<LiveDeck, String>>,
    /// Dropped, the thread lets the output go and ends.
    _hold: SyncSender<()>,
}

impl Opening {
    fn start() -> Opening {
        let (tell, answer) = sync_channel(1);
        let (hold, held) = sync_channel::<()>(0);
        let opened = std::thread::Builder::new().name("ndi-sound-output".to_owned()).spawn(move || {
            match sp_video::sound::Output::open() {
                Ok(output) => {
                    let (mut control, deck) = LiveDeck::new(output.rate());
                    control.heard_after = output.heard_after().map(|heard| heard.mean);
                    output.mixer().add(deck);
                    if tell.send(Ok(control)).is_ok() {
                        // Nothing is ever sent: this waits until the sender is dropped.
                        let _ = held.recv();
                    }
                }
                Err(problem) => {
                    let _ = tell.send(Err(problem));
                }
            }
        });
        if let Err(problem) = opened {
            crate::applog::event("ndi", &format!("could not start opening the sound output: {problem}"));
        }
        Opening { answer, _hold: hold }
    }
}

impl Live {
    /// A writer for a new live track, the one before it fading out. The sound output is opened
    /// the first time on a thread of its own: `Ok(None)` while it opens (ask again).
    pub fn start(&mut self) -> Result<Option<Writer>, String> {
        self.start_kept(false)
    }

    /// The same for sound that is put in step with its pictures on every computer, whatever it
    /// takes (AirPlay's): timed by its stamps also where the card's delay isn't known, held until
    /// its time when it comes early, and moved at once when it is far off.
    pub fn start_in_step(&mut self) -> Result<Option<Writer>, String> {
        self.start_kept(true)
    }

    fn start_kept(&mut self, in_step: bool) -> Result<Option<Writer>, String> {
        self.stop();
        if self.deck.is_none() {
            let opening = self.output.get_or_insert_with(Opening::start);
            match opening.answer.try_recv() {
                Ok(Ok(control)) => self.deck = Some(control),
                Err(TryRecvError::Empty) => return Ok(None),
                Ok(Err(problem)) => {
                    self.output = None;
                    return Err(problem);
                }
                Err(TryRecvError::Disconnected) => {
                    self.output = None;
                    return Err("the sound output's thread ended".to_owned());
                }
            }
        }
        let Some(deck) = self.deck.as_ref() else { return Ok(None) };
        let keep = if in_step { AHEAD_KEEP } else { LIVE_KEEP };
        let stream = Arc::new(Shared::live(deck.rate, keep));
        // A card's delay that isn't known counts as none, as it does for a video's sound: a
        // picture handed to the screens then takes about as long to be seen.
        let align = match (deck.heard_after, in_step) {
            (heard, true) => Some(Align::moving(heard.unwrap_or_default())),
            (heard, false) => heard.map(Align::new),
        };
        deck.orders
            .try_send(Order::Play { stream: stream.clone(), fade: Duration::ZERO })
            .map_err(|e| e.to_string())?;
        self.held.push(stream.clone());
        self.current = Some(stream.clone());
        Ok(Some(Writer {
            stream,
            resampler: None,
            input: Vec::new(),
            output: Vec::new(),
            last: None,
            packet: 0,
            traced: None,
            keep,
            align,
            trimmed: Vec::new(),
            end: [0.0; 2],
            joined: Vec::new(),
        }))
    }

    /// Live sound that plays on no sound card, and its deck, which plays it as it is asked for.
    #[cfg(test)]
    pub(crate) fn without_a_card(rate: u32) -> (Live, impl Iterator<Item = f32>) {
        let (control, deck) = LiveDeck::new(rate);
        (Live { deck: Some(control), ..Live::default() }, deck)
    }

    /// Live sound whose output is still opening: `open` with a rate opens it, on no sound card,
    /// and gives its deck.
    #[cfg(test)]
    pub(crate) fn opening() -> (Live, impl FnOnce(u32) -> Deck) {
        let (tell, answer) = sync_channel(1);
        let (hold, _held) = sync_channel::<()>(0);
        let live = Live { output: Some(Opening { answer, _hold: hold }), ..Live::default() };
        let open = move |rate| {
            let (control, deck) = LiveDeck::new(rate);
            let _ = tell.send(Ok(control));
            deck
        };
        (live, open)
    }

    pub fn stop(&mut self) {
        self.reap();
        if let Some(stream) = self.current.take() {
            if let Some(deck) = &self.deck {
                let _ = deck.orders.try_send(Order::Stop);
            }
            // A fading live track may have fewer than 10 ms left, or none at all.
            stream.mark_decoded();
        }
    }

    pub fn reap(&mut self) {
        if let Some(deck) = &self.deck {
            while deck.returned.try_recv().is_ok() {}
        }
        self.held.retain(|stream| !stream.released.load(Ordering::Acquire));
    }
}

/// Owned by the receive side while it converts borrowed planar samples to card-rate frames.
pub struct Writer {
    stream: Arc<Shared>,
    resampler: Option<(u32, Resampler)>,
    input: Vec<Frame>,
    output: Vec<Frame>,
    last: Option<Instant>,
    /// The longest packet yet, in frames at the card's rate.
    packet: usize,
    /// When the sync trace last said how much sound waits (`SOFTPRESENTER_TRACE_SYNC`).
    traced: Option<Instant>,
    /// Where the card's own delay is known: the sound timed by its sender's stamps.
    align: Option<Align>,
    trimmed: Vec<Frame>,
    /// The most kept waiting.
    keep: Duration,
    /// The last frame put in the ring.
    end: Frame,
    joined: Vec<Frame>,
}

impl Writer {
    pub fn frame(&mut self, frame: &sp_ndi::Audio<'_>) {
        let now = Instant::now();
        let stamped = frame.timestamp().and_then(|stamp| sp_video::stamp_instant(stamp, now, SystemTime::now()));
        self.push(frame.rate, frame.channels(), now, stamped, sp_video::shown_after(true));
    }

    /// Sound whose stamps are on this computer's clock already, one slice for each channel;
    /// `picture` is how long after their stamps the pictures beside it are shown, `None` with
    /// none.
    pub fn stamped(&mut self, rate: u32, channels: [&[f32]; 2], stamped: Option<Instant>, picture: Option<Duration>) {
        self.push(rate, channels.into_iter(), Instant::now(), stamped, picture);
    }

    /// What waits to be played is not: its sender paused, or went elsewhere in its music.
    pub fn forget(&mut self) {
        let ring = &self.stream.ring;
        ring.set_cap(1);
        ring.put_latest(&[[0.0; 2]]);
        ring.set_cap((self.keep.as_secs_f64() * f64::from(self.stream.rate)).round() as usize);
        (self.end, self.resampler) = ([0.0; 2], None);
        if let Some(align) = &mut self.align {
            (align.off, align.trim) = (None, Trim::default());
        }
    }

    fn push<'a>(
        &mut self,
        rate: u32,
        channels: impl Iterator<Item = &'a [f32]>,
        now: Instant,
        stamped: Option<Instant>,
        picture: Option<Duration>,
    ) {
        // Bound work even if the sender supplies malformed rates or very long packets.
        if !(8_000..=384_000).contains(&rate) {
            return;
        }
        let mut planes = [&[][..]; 8];
        let mut count = 0;
        let mut channels = channels;
        for (slot, plane) in planes.iter_mut().zip(channels.by_ref()) {
            *slot = plane;
            count += 1;
        }
        // More than eight channels is no surround layout `fold` knows: a converter that sends
        // sixteen (a Magewell box's sixteen embedded channels) has its programme on the first
        // two, and folding the first eight as 7.1 left it about 10 dB quieter. Its first two
        // are taken as the stereo pair. (The `zip` above stops at the eighth slot without
        // taking a ninth channel, so one left here means there are more.)
        if count == planes.len() && channels.next().is_some() {
            count = 2;
        }
        let Some(frames) = planes[..count].iter().map(|plane| plane.len()).min() else { return };
        if self.last.replace(now).is_some_and(|last| now.duration_since(last) > Duration::from_millis(100)) {
            self.resampler = None;
        }
        // The whole packet is kept: up to a second of it, all the ring has room for, so a
        // malformed one can't make endless work.
        let start = frames.saturating_sub(rate as usize);
        self.input.clear();
        let mut samples = [0.0; 8];
        for at in start..frames {
            for (sample, plane) in samples.iter_mut().zip(&planes[..count]) {
                let value = plane[at];
                *sample = if value.is_finite() { value } else { 0.0 };
            }
            self.input.push(fold(&samples[..count]));
        }
        let frames = if rate == self.stream.rate {
            self.resampler = None;
            &self.input
        } else {
            if self.resampler.as_ref().is_none_or(|(from, _)| *from != rate) {
                self.resampler = Some((rate, Resampler::new(rate, self.stream.rate)));
            }
            let Some((_, resampler)) = self.resampler.as_mut() else { return };
            self.output.clear();
            resampler.push(&self.input, &mut self.output);
            &self.output
        };
        // Timed by its stamps, where the card's delay is known: lined up with the picture
        // through a small change of pace (see `Align`).
        let waiting = self.stream.ring.len();
        let dry = self.stream.dry_runs.load(Ordering::Relaxed);
        let frames = match self.align.as_mut() {
            Some(align) => {
                let step = align.step(self.stream.rate, (waiting, dry), frames.len(), now, stamped, picture);
                self.trimmed.clear();
                align.trim.push(frames, step, &mut self.trimmed);
                let silence = match align.far_off(self.stream.rate, waiting) {
                    Move::Stay => 0,
                    Move::Skip(frames) => {
                        self.stream.ring.leave_out(frames);
                        0
                    }
                    Move::Wait(frames) => frames,
                };
                self.joined.clear();
                if silence > 0 {
                    // The last frame faded to nothing, the silence, and the sound faded in.
                    self.joined.extend((0..silence).map(|at| {
                        let level = 1.0 - (at + 1).min(EDGE) as f32 / EDGE as f32;
                        self.end.map(|sample| sample * level)
                    }));
                    self.joined.extend(self.trimmed.iter().enumerate().map(|(at, frame)| {
                        let level = at.min(EDGE) as f32 / EDGE as f32;
                        frame.map(|sample| sample * level)
                    }));
                    &self.joined
                } else {
                    &self.trimmed
                }
            }
            None => frames,
        };
        if let Some(end) = frames.last() {
            self.end = *end;
        }
        // The ring keeps `LIVE_KEEP` waiting, or two packets above the start level for a sender
        // whose packets are long: one is never cut short to make room for the next. Only what is
        // more than that goes, the oldest first, so the sound stays that close to the picture.
        if frames.len() > self.packet {
            self.packet = frames.len();
            let keep = (self.keep.as_secs_f64() * f64::from(self.stream.rate)).round() as usize;
            self.stream.ring.set_cap(keep.max(self.stream.start_level + 2 * self.packet));
        }
        let block = frames.len();
        self.stream.ring.put_latest(frames);
        // Testing aid: how much sound waits to be played once a block is in, which is how far
        // behind its arrival the sound is heard (with the sound card's own buffer after it).
        if sp_video::sync_tracing() && self.traced.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(1)) {
            self.traced = Some(now);
            let ms = |frames: usize| frames as f64 * 1000.0 / f64::from(self.stream.rate.max(1));
            sp_video::trace_sync(format!(
                "sync live sound {:.1} ms waiting to be played after a block of {:.1} ms came",
                ms(self.stream.ring.len()),
                ms(block)
            ));
            if let Some(align) = &self.align {
                let dry = self.stream.dry_runs.load(Ordering::Relaxed);
                sp_video::trace_sync(align.words(dry));
            }
        }
    }
}

/// Live sound timed by its sender's stamps, where the sound card's own delay is known (a
/// Room box, `sp_video::sound::Output::heard_after`), against when the source's pictures reach
/// the display (`sp_video::shown_after`): played by arrival, NDI's sound waited 10 to 88 ms in
/// the ring and then the card's 70 to 100 ms, and came some tens of milliseconds after its
/// pictures, more or less as the two computers' clocks drifted.
///
/// For each block that comes, when its first sample will be heard is known: after what waits
/// in the ring, and the card's delay. Less its stamp, that is how far behind its sender the
/// sound is heard; less how far behind the pictures reach the display, it is how far the sound
/// is from its picture. Smoothed over about a second, that steers the pace the sound is played
/// at by at most [`MOST_TRIM`] (a twentieth of a semitone), so the ring drains or fills until
/// the two are together, and stays so as the clocks drift, with nothing cut or repeated. The
/// ring is never let fall below [`FLOOR`], which a late packet or the card taking a block at
/// once needs: where the picture is shown sooner than that allows, the sound stays that much
/// behind it.
///
/// Sound that must be in step on every computer ([`Live::start_in_step`]) is moved at once when it
/// is more than [`FAR`] off its picture, what waits thrown away where it is late: at the pace alone that would take most of a minute. It is
/// always the sound that moves, never the picture: a picture held back would show whoever holds
/// the phone a lag.
struct Align {
    /// The card's delay.
    heard_after: Duration,
    /// Moved at once when far off; and the most sound kept waiting, in seconds.
    moves: bool,
    ceiling: f64,
    /// The least kept waiting; and, of sound that is moved, the least that waited in the last
    /// second or two and in this one, since when this one is, and how often it had run dry, and
    /// when it last did or the floor was last let down.
    floor: f64,
    low: (f64, f64, Option<Instant>),
    dry: u64,
    dry_at: Option<Instant>,
    /// How long without a gap lets the floor down a step, and whether the last change was that.
    patience: Duration,
    let_down: bool,
    /// How far the sound is from its picture, smoothed, in seconds (behind it when more than 0).
    off: Option<f64>,
    /// The last figures, for the trace: when the sound is heard after its stamp, when the
    /// picture is shown after its, what waits, and the pace.
    said: (f64, f64, f64, f64),
    trim: Trim,
}

/// How long the smoothing of [`Align`] looks back.
const SMOOTH: f64 = 1.0;
/// How much the pace changes for each second the sound is off its picture: 20 ms off, 0.2%.
const GAIN: f64 = 0.1;
/// The most the pace changes: 0.3%, a twentieth of a semitone.
const MOST_TRIM: f64 = 0.003;
/// The least sound kept waiting in the ring, in seconds, and the most.
const FLOOR: f64 = 0.020;
const CEILING: f64 = 0.150;
/// The most kept waiting of sound held until its time.
const HELD_CEILING: f64 = 2.8;
/// The least kept waiting of sound that is moved, at its lowest in a second: its small packets and
/// the card's blocks come and go at paces of their own, so the ring's level swings by a block. Each
/// time it runs dry all the same (a busy computer, a poor network), that much more is kept, to a
/// most: a few milliseconds later are not noticed, a gap is. After a while with none, it is a step
/// less again, down to the least a steady link needs: one bad minute does not leave the sound late
/// for the evening. Where that made it run dry again, the next try is twice as long in coming.
const LOWEST: f64 = 0.010;
const LOWEST_LEAST: f64 = 0.005;
const LOWEST_MORE: f64 = 0.010;
const LOWEST_MOST: f64 = 0.080;
const LOWEST_LESS: Duration = Duration::from_mins(3);
const LOWEST_LESS_MOST: Duration = Duration::from_hours(1);
/// How far off its picture sound is moved at once, in seconds; and the farthest it is held for
/// (a stamp further ahead is no sound's of now).
const FAR: f64 = 0.060;
const HELD_MOST: f64 = 2.5;
/// What is left waiting above the floor when some is left out, in seconds: the packets do not come
/// evenly.
const LIVE_MARGIN: f64 = 0.010;
/// The least that is worth leaving out, in seconds.
const LEAST_SKIP: f64 = 0.020;

/// What is done at once with sound far off its picture, in frames.
#[derive(Debug, PartialEq)]
enum Move {
    Stay,
    /// Late: this much is left out.
    Skip(usize),
    /// Early: this much silence goes before it.
    Wait(usize),
}

impl Align {
    fn new(heard_after: Duration) -> Align {
        let said = (0.0, 0.0, 0.0, 1.0);
        Align {
            heard_after,
            moves: false,
            ceiling: CEILING,
            floor: FLOOR,
            low: (f64::MAX, f64::MAX, None),
            dry: 0,
            dry_at: None,
            patience: LOWEST_LESS,
            let_down: false,
            off: None,
            said,
            trim: Trim::default(),
        }
    }

    fn moving(heard_after: Duration) -> Align {
        Align { moves: true, ceiling: HELD_CEILING, floor: LOWEST, ..Align::new(heard_after) }
    }

    /// The level the floor is held against, with `waits` seconds waiting now and `dry` the times
    /// the ring has run dry.
    fn level(&mut self, waits: f64, dry: u64, now: Instant) -> f64 {
        if !self.moves {
            return waits;
        }
        if dry > self.dry {
            self.dry = dry;
            self.floor = (self.floor + LOWEST_MORE).min(LOWEST_MOST);
            self.dry_at = Some(now);
            if std::mem::take(&mut self.let_down) {
                self.patience = (self.patience * 2).min(LOWEST_LESS_MOST);
            }
            // It fills up anew: what waited before that says nothing any more.
            self.low = (waits, waits, Some(now));
        }
        if now.duration_since(*self.dry_at.get_or_insert(now)) >= self.patience {
            self.dry_at = Some(now);
            self.let_down |= self.floor > LOWEST_LEAST;
            self.floor = (self.floor - LOWEST_MORE).max(LOWEST_LEAST);
        }
        let (before, this, since) = &mut self.low;
        *this = this.min(waits);
        if now.duration_since(*since.get_or_insert(now)) >= Duration::from_secs(1) {
            (*before, *this, *since) = (*this, waits, Some(now));
        }
        before.min(*this)
    }

    /// Whether the sound is so far off its picture that it is moved at once, with `waiting` frames
    /// in the ring: late sound can be brought forward by no more than that, less the floor.
    fn far_off(&mut self, rate: u32, waiting: usize) -> Move {
        let (true, Some(off)) = (self.moves, self.off) else { return Move::Stay };
        // By how far off it is now: the smoothed one has only begun to follow a jump.
        let by = (self.said.0 - self.said.1) / 1000.0;
        let frames = |seconds: f64| (seconds * f64::from(rate)) as usize;
        if off > FAR {
            let most = waiting as f64 / f64::from(rate.max(1)) - self.floor - LIVE_MARGIN;
            let skip = by.min(most);
            if skip >= LEAST_SKIP {
                self.off = None;
                return Move::Skip(frames(skip));
            }
        } else if off < -FAR && (-HELD_MOST..0.0).contains(&by) {
            self.off = None;
            return Move::Wait(frames(-by));
        }
        Move::Stay
    }

    /// How many frames coming in make one going out (1 plays at the pace it comes), for a
    /// block of `block` frames at `rate` that came `now`, stamped `stamped`, with `waiting`
    /// frames before it in the ring, which has run `dry` so often; `picture` is how long after
    /// their stamps the pictures reach the display.
    fn step(
        &mut self,
        rate: u32,
        (waiting, dry): (usize, u64),
        block: usize,
        now: Instant,
        stamped: Option<Instant>,
        picture: Option<Duration>,
    ) -> f64 {
        let seconds = |frames: usize| frames as f64 / f64::from(rate.max(1));
        let waits = seconds(waiting);
        let low = self.level(waits, dry, now);
        // The ring is kept between its floor and ceiling whatever else.
        let keep = if low < self.floor {
            GAIN * (low - self.floor)
        } else if waits > self.ceiling {
            GAIN * (waits - self.ceiling)
        } else {
            0.0
        };
        let (Some(stamped), Some(picture)) = (stamped, picture) else {
            self.said.2 = waits * 1000.0;
            return 1.0 + keep.clamp(-MOST_TRIM, MOST_TRIM);
        };
        let heard = now + Duration::from_secs_f64(waits) + self.heard_after;
        let behind = heard
            .checked_duration_since(stamped)
            .map_or_else(|| -stamped.duration_since(heard).as_secs_f64(), |behind| behind.as_secs_f64());
        let off_now = behind - picture.as_secs_f64();
        let weight = (seconds(block) / SMOOTH).min(1.0);
        let off = self.off.map_or(off_now, |off| off + weight * (off_now - off));
        self.off = Some(off);
        let mut trim = GAIN * off;
        if low < self.floor {
            trim = trim.min(keep);
        } else if waits > self.ceiling {
            trim = trim.max(keep);
        }
        let step = 1.0 + trim.clamp(-MOST_TRIM, MOST_TRIM);
        self.said = (behind * 1000.0, picture.as_secs_f64() * 1000.0, waits * 1000.0, step);
        step
    }

    /// The trace's line.
    fn words(&self, dry: u64) -> String {
        let (behind, picture, waits, step) = self.said;
        format!(
            "sync live sound heard {behind:.1} ms after its stamp (the card's {:.1} ms in that), the picture shown {picture:.1} \
             ms after its; sound {:+.1} ms on the picture, smoothed {:+.1}; {waits:.1} ms waiting, pace {:+.0} ppm, ran dry {dry} \
             times",
            self.heard_after.as_secs_f64() * 1000.0,
            behind - picture,
            self.off.unwrap_or(0.0) * 1000.0,
            (step - 1.0) * 1e6,
        )
    }
}

/// Plays stereo frames a little faster or slower than they come (a step of 1.003 plays 1003
/// frames' worth in 1000): each frame going out is read between the four coming in around its
/// place (a Catmull-Rom curve), which at these steps keeps the sound as it was to well above
/// what is heard. At a step of exactly 1 each frame goes out as it came, two frames later.
#[derive(Default)]
struct Trim {
    /// The frames still needed: one before the next frame out's place, and those after it.
    kept: Vec<Frame>,
    /// The next frame out's place in `kept`.
    at: f64,
}

impl Trim {
    fn push(&mut self, input: &[Frame], step: f64, out: &mut Vec<Frame>) {
        if self.kept.is_empty() {
            // A silent frame before the first, so every frame out has one before it.
            self.kept.push([0.0; 2]);
            self.at = 1.0;
        }
        self.kept.extend_from_slice(input);
        let step = step.clamp(0.9, 1.1);
        while (self.at as usize) + 2 < self.kept.len() {
            let at = self.at as usize;
            let t = (self.at - at as f64) as f32;
            let [p0, p1, p2, p3] = [self.kept[at - 1], self.kept[at], self.kept[at + 1], self.kept[at + 2]];
            let curve = |c: usize| {
                let (a, b, c2, d) = (p0[c], p1[c], p2[c], p3[c]);
                b + 0.5 * t * (c2 - a + t * (2.0 * a - 5.0 * b + 4.0 * c2 - d + t * (3.0 * (b - c2) + d - a)))
            };
            out.push([curve(0), curve(1)]);
            self.at += step;
        }
        let used = (self.at as usize).saturating_sub(1);
        self.kept.drain(..used);
        self.at -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig(rate: u32) -> (Live, Deck) {
        let (control, deck) = LiveDeck::new(rate);
        (Live { deck: Some(control), ..Live::default() }, deck)
    }

    fn take(deck: &mut Deck, count: usize) -> Vec<Frame> {
        (0..count).map(|_| [deck.next().unwrap(), deck.next().unwrap()]).collect()
    }

    #[test]
    fn live_ndi_sound_reaches_the_deck_fades_on_mute_and_drains_to_silence() {
        let (mut live, mut deck) = rig(48_000);
        assert!(take(&mut deck, 512).iter().all(|frame| *frame == [0.0; 2]));
        let mut writer = live.start().unwrap().expect("open");
        writer.push(48_000, std::iter::once(&[0.5; 2048][..]), Instant::now(), None, None);
        let entering = take(&mut deck, 512);
        assert_eq!(entering[0], [0.0; 2]);
        assert!(entering[240][0] > 0.0 && entering[240][0] < 0.5);
        assert_eq!(entering[511], [0.5; 2]);

        drop(writer);
        live.stop();
        let leaving = take(&mut deck, 512);
        assert_eq!(leaving[0], [0.5; 2]);
        assert!(leaving[240][0] > 0.0 && leaving[240][0] < 0.5);
        assert_eq!(leaving[511], [0.0; 2]);
        assert!(take(&mut deck, 512).iter().all(|frame| *frame == [0.0; 2]));

        let mut writer = live.start().unwrap().expect("open");
        // 43 ms: more than a live track begins with.
        writer.push(48_000, std::iter::once(&[-0.25; 2048][..]), Instant::now(), None, None);
        let resumed = take(&mut deck, 2048);
        assert_eq!(resumed[0], [0.0; 2]);
        assert_eq!(resumed[2047], [-0.25; 2]);
        // The receiver is still selected but no packets arrive.
        assert!(take(&mut deck, 4800).iter().all(|frame| *frame == [0.0; 2]));
    }

    /// 10 ms at 48 kHz, as many senders send.
    const PACKET: usize = 480;

    /// Plays `steps` of 10 ms: before each, the packets due then arrive (`due` says how many),
    /// each 10 ms of a steady 0.5; then the card plays 10 ms. Returns what it played.
    fn play(writer: &mut Writer, deck: &mut Deck, steps: usize, due: impl Fn(usize) -> usize) -> Vec<Frame> {
        let mut played = Vec::new();
        for step in 0..steps {
            for _ in 0..due(step) {
                writer.push(48_000, std::iter::once(&[0.5; PACKET][..]), Instant::now(), None, None);
            }
            played.extend(take(deck, PACKET));
        }
        played
    }

    #[test]
    fn nothing_plays_until_the_start_level_is_waiting() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        // 30 ms come, then 10 ms more: the card waits for 35 ms before it plays anything.
        let played = play(&mut writer, &mut deck, 3, |_| 1);
        assert!(played.iter().all(|frame| *frame == [0.0; 2]), "silent with 30 ms waiting");
        assert_eq!(writer.stream.ring.len(), 3 * PACKET, "nothing taken");
        let played = play(&mut writer, &mut deck, 1, |_| 1);
        assert!(played.iter().any(|frame| frame[0] > 0.0), "it begins at 40 ms");
    }

    #[test]
    fn a_packet_late_by_twenty_milliseconds_makes_no_gap() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        // A packet every 10 ms; the ones due at 200 and 210 ms come with the one at 220 ms.
        let played = play(&mut writer, &mut deck, 60, |step| match step {
            20 | 21 => 0,
            22 => 3,
            _ => 1,
        });
        let began = played.iter().position(|frame| frame[0] > 0.0).expect("it plays");
        // After its 10 ms fade in, every frame is the sound: no gap, no click.
        let after_fade = began + 480;
        let gaps = played[after_fade..].iter().filter(|frame| **frame != [0.5; 2]).count();
        assert_eq!(gaps, 0, "{gaps} frames of {} were not the sound", played.len() - after_fade);
        assert!(after_fade < 10 * PACKET, "it began at {began}");
    }

    #[test]
    fn a_hundred_millisecond_packet_is_kept_whole() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        let packet: Vec<f32> = (0..4800).map(|at| at as f32 / 4800.0).collect();
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now(), None, None);
        assert_eq!(writer.stream.ring.len(), 4800);
        // The next one waits whole behind it: two such packets above the start level are kept.
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now(), None, None);
        assert_eq!(writer.stream.ring.len(), 9600);
        let played = take(&mut deck, 9600);
        // After the fade in, sample for sample as sent, twice.
        for (at, frame) in played.iter().enumerate().skip(480) {
            let sent = packet[at % 4800];
            assert_eq!(*frame, [sent; 2], "frame {at}");
        }
    }

    #[test]
    fn sixteen_channels_play_their_first_two_and_eight_are_folded_as_surround() {
        // Sixteen: the programme on the first two, the rest silent but for a quiet hiss on the
        // last four (as a Magewell converter sends it). Taken as it is, louder than folding.
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        let (left, right, silent, hiss) = ([0.5f32; 2048], [-0.25f32; 2048], [0.0f32; 2048], [0.01f32; 2048]);
        let sixteen: Vec<&[f32]> = (0..16)
            .map(|at| match at {
                0 => &left[..],
                1 => &right[..],
                12.. => &hiss[..],
                _ => &silent[..],
            })
            .collect();
        writer.push(48_000, sixteen.iter().copied(), Instant::now(), None, None);
        let played = take(&mut deck, 2048);
        assert_eq!(played[2047], [0.5, -0.25], "the first two, as they are");
        // Eight: 7.1, folded as before (the centre and surrounds at -3 dB into each side).
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        let eight: Vec<&[f32]> = (0..8).map(|at| if at < 2 { &left[..] } else { &silent[..] }).collect();
        writer.push(48_000, eight.iter().copied(), Instant::now(), None, None);
        let played = take(&mut deck, 2048);
        let folded = super::fold(&[0.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(played[2047], folded);
        assert!(folded[0] < 0.5 * 0.5, "folded as 7.1 it is quieter: {folded:?}");
    }

    #[test]
    fn the_trim_passes_frames_as_they_are_at_a_step_of_one_and_plays_a_tone_faster_unchanged() {
        let mut trim = Trim::default();
        let frames: Vec<Frame> = (0..1000).map(|at| [at as f32, -(at as f32)]).collect();
        let mut out = Vec::new();
        trim.push(&frames[..500], 1.0, &mut out);
        trim.push(&frames[500..], 1.0, &mut out);
        // Each as it came, the last two kept back for the curve after them.
        assert_eq!(out.len(), 998);
        assert_eq!(&out[..], &frames[..998]);
        // A 1 kHz tone played 0.3% faster: 0.3% fewer frames, each the tone at its new place.
        let rate = 48_000.0;
        let tone = |at: f64| (std::f64::consts::TAU * 1000.0 * at / rate).sin() as f32 * 0.5;
        let frames: Vec<Frame> = (0..48_000).map(|at| [tone(at as f64); 2]).collect();
        let (mut trim, mut out) = (Trim::default(), Vec::new());
        for piece in frames.chunks(480) {
            trim.push(piece, 1.003, &mut out);
        }
        assert!((out.len() as f64 - 48_000.0 / 1.003).abs() < 3.0, "{} frames", out.len());
        let worst = out.iter().enumerate().skip(10).map(|(at, frame)| (frame[0] - tone(at as f64 * 1.003)).abs());
        let worst = worst.fold(0.0f32, f32::max);
        assert!(worst < 0.002, "off by {worst} of 0.5");
    }

    #[test]
    fn the_pace_steers_the_sound_onto_its_picture_but_keeps_the_ring_off_its_floor() {
        let ms = Duration::from_millis;
        let now = Instant::now();
        let stamped = now.checked_sub(ms(20));
        let mut align = Align::new(ms(40));
        // 60 ms waiting: heard 120 ms after its stamp, the picture shown 45 ms after its: late.
        let step = align.step(48_000, (2880, 0), 480, now, stamped, Some(ms(45)));
        assert_eq!(step, 1.0 + MOST_TRIM, "played faster, as fast as it may");
        // Early: slower.
        let mut align = Align::new(ms(40));
        assert!(align.step(48_000, (2880, 0), 480, now, stamped, Some(ms(150))) < 1.0);
        // Late, but the ring at 10 ms, under its floor: slower all the same, to fill it.
        let mut align = Align::new(ms(40));
        assert!(align.step(48_000, (480, 0), 480, now, stamped, Some(ms(45))) < 1.0);
        // No stamp: kept between floor and ceiling only.
        let mut align = Align::new(ms(40));
        assert_eq!(align.step(48_000, (2880, 0), 480, now, None, Some(ms(45))), 1.0);
        assert!(align.step(48_000, (9600, 0), 480, now, None, Some(ms(45))) > 1.0);
    }

    /// Sound stamped 20 ms before it comes, in 10 ms packets, into a card heard 40 ms after it
    /// takes each sample, whose picture is shown 100 ms after its stamp, for two minutes of a
    /// card that plays 100 parts in a million faster than the sender sends: the sound ends
    /// heard with its picture (within 3 ms), never runs dry, and plays continuously.
    #[test]
    fn stamped_live_sound_comes_onto_its_picture_and_stays_there_with_nothing_cut() {
        let (mut live, mut deck) = rig(48_000);
        if let Some(deck) = live.deck.as_mut() {
            deck.heard_after = Some(Duration::from_millis(40));
        }
        let picture = Some(Duration::from_millis(100));
        let mut writer = live.start().unwrap().expect("open");
        let began = Instant::now();
        let (mut played, mut taken) = (Vec::new(), 0usize);
        for step in 0..12_000u64 {
            let now = began + Duration::from_millis(step * 10);
            writer.push(
                48_000,
                std::iter::once(&[0.5; PACKET][..]),
                now,
                now.checked_sub(Duration::from_millis(20)),
                picture,
            );
            // The card's 480.048 frames in each 10 ms.
            let due = ((step + 1) * 480_048 / 1000) as usize;
            let frames = take(&mut deck, due - taken);
            taken = due;
            if step >= 11_000 {
                played.extend(frames);
            }
        }
        let align = writer.align.as_ref().expect("timed by its stamps");
        let off = align.off.expect("measured") * 1000.0;
        assert!(off.abs() < 3.0, "the sound is {off:.1} ms from its picture: {}", align.words(0));
        assert_eq!(writer.stream.dry_runs.load(Ordering::Relaxed), 0, "{}", align.words(0));
        let gaps = played.iter().filter(|frame| (frame[0] - 0.5).abs() > 1e-4).count();
        assert_eq!(gaps, 0, "{gaps} frames of the last ten seconds were not the sound");
    }

    /// A device's sound, stamped on this computer's clock, in packets of 10 ms: `late(n)` is how
    /// long after its stamp packet `n` comes, `shown` when its picture is shown after its own.
    /// Gives what the card played and how far off the sound was at the end, in milliseconds.
    fn beside(shown: u64, packets: u64, late: impl Fn(u64) -> i64, card: u64) -> (Vec<Frame>, f64) {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start_in_step().unwrap().expect("open");
        let began = Instant::now() + Duration::from_secs(10);
        let tone = |at: u64| (std::f64::consts::TAU * 100.0 * at as f64 / 48_000.0).sin() as f32 * 0.5;
        let (mut played, mut taken) = (Vec::new(), 0);
        for n in 0..packets {
            let now = began + Duration::from_millis(n * 10);
            let samples: Vec<f32> = (0..480).map(|at| tone(n * 480 + at)).collect();
            let stamped = match late(n) {
                late @ 0.. => now - Duration::from_millis(late as u64),
                early => now + Duration::from_millis(early.unsigned_abs()),
            };
            let picture = Some(Duration::from_millis(shown));
            writer.push(48_000, [&samples[..], &samples[..]].into_iter(), now, Some(stamped), picture);
            let due = ((n + 1) * 480 * (1_000_000 + card) / 1_000_000) as usize;
            played.extend(take(&mut deck, due - taken));
            taken = due;
        }
        assert_eq!(writer.stream.dry_runs.load(Ordering::Relaxed), 0);
        let off = writer.align.as_ref().and_then(|align| align.off).expect("measured");
        (played, off * 1000.0)
    }

    /// A step between two frames that the tone itself never makes: what a click is.
    fn clicks(played: &[Frame]) -> usize {
        played.windows(2).filter(|pair| (pair[0][0] - pair[1][0]).abs() > 0.02).count()
    }

    #[test]
    fn sound_that_comes_early_is_held_until_its_picture_is_shown() {
        // Two seconds before its time, as music comes, with its picture shown 80 ms after its own.
        let (played, off) = beside(80, 600, |_| -2000, 0);
        let first = played.iter().position(|frame| frame[0].abs() > 0.1).expect("heard") as f64 / 48.0;
        assert!((2070.0..2130.0).contains(&first), "heard after {first} ms");
        assert!(off.abs() < 30.0, "{off}");
        assert_eq!(clicks(&played), 0);
    }

    #[test]
    fn sound_far_behind_its_picture_is_brought_forward_at_once_without_a_click() {
        // The pictures fell behind, and from the third second they come sooner: what was behind
        // is left out. Then once more behind, and the sound waits for them again.
        for (behind, soon) in [(300, 100), (2000, 80)] {
            let (mut live, mut deck) = rig(48_000);
            let mut writer = live.start_in_step().unwrap().expect("open");
            let began = Instant::now();
            let tone = |at: u64| (std::f64::consts::TAU * 100.0 * at as f64 / 48_000.0).sin() as f32 * 0.5;
            let (mut played, mut back) = (Vec::new(), None);
            for n in 0..1600 {
                let now = began + Duration::from_millis(n * 10);
                let samples: Vec<f32> = (0..480).map(|at| tone(n * 480 + at)).collect();
                let picture = Duration::from_millis(if (300..900).contains(&n) { soon } else { behind });
                writer.push(48_000, [&samples[..], &samples[..]].into_iter(), now, Some(now), Some(picture));
                played.extend(take(&mut deck, 480));
                let off = writer.align.as_ref().unwrap().off.unwrap_or(f64::MAX);
                if n > 300 && back.is_none() && off.abs() < 0.05 {
                    back = Some((n - 300) * 10);
                }
                assert!(!matches!(n, 290 | 890 | 1590) || off.abs() < 0.05, "{off} s off at {n}, {behind} ms");
            }
            let back = back.expect("back on the picture");
            assert!(back <= 500, "{behind} ms behind took {back} ms");
            assert_eq!(writer.stream.dry_runs.load(Ordering::Relaxed), 0);
            assert_eq!(clicks(&played), 0);
            assert!(played.iter().all(|frame| frame[0].abs() <= 0.51), "no louder than it was");
        }
    }

    #[test]
    fn ten_minutes_of_clocks_apart_leave_a_devices_sound_on_its_picture() {
        // The card plays 200 parts in a million fast, then slow; the packets come unevenly.
        for card in [200, 0] {
            let (played, off) = beside(120, 60_000, |n| 20 + (n % 7) as i64, card);
            assert!(off.abs() < 5.0, "{off} ms off with the card {card} fast");
            assert_eq!(clicks(&played), 0);
        }
    }

    #[test]
    fn sound_that_runs_dry_is_kept_a_little_longer_until_it_does_not() {
        // Its pictures are shown at once, so the least is kept waiting; the card takes blocks of
        // 512 at its own pace, and every third second the sound comes 30 ms late.
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start_in_step().unwrap().expect("open");
        let began = Instant::now();
        let (mut taken, mut held, mut dry) = (0, 0, Vec::new());
        for n in 0..6000_u64 {
            let now = began + Duration::from_millis(n * 10);
            while (taken + 512) * 1000 <= n * 10 * 48_000 {
                take(&mut deck, 512);
                taken += 512;
            }
            held += 1;
            if n % 300 < 3 {
                continue;
            }
            for back in (0..std::mem::take(&mut held)).rev() {
                let stamped = now - Duration::from_millis(back * 10);
                let sound = [&[0.5; 480][..], &[0.5; 480]];
                writer.push(48_000, sound.into_iter(), now, Some(stamped), Some(Duration::ZERO));
            }
            if n % 1000 == 999 {
                dry.push(writer.stream.dry_runs.load(Ordering::Relaxed));
            }
        }
        assert!(dry[0] > 0, "the test makes it run dry: {dry:?}");
        assert_eq!(dry[2], dry[5], "it goes on running dry: {dry:?}");
        assert!(writer.stream.ring.len() < 48 * 80, "and it stays close: {}", writer.stream.ring.len());
        // Seven even minutes later it waits less again, and still never runs dry.
        let floor = |writer: &Writer| writer.align.as_ref().unwrap().floor;
        let more = floor(&writer);
        for n in 6000..48_000_u64 {
            let now = began + Duration::from_millis(n * 10);
            while (taken + 512) * 1000 <= n * 10 * 48_000 {
                take(&mut deck, 512);
                taken += 512;
            }
            writer.push(48_000, [&[0.5; 480][..], &[0.5; 480]].into_iter(), now, Some(now), Some(Duration::ZERO));
        }
        assert!(floor(&writer) < more && more >= LOWEST, "{more} to {}", floor(&writer));
        assert!(writer.stream.dry_runs.load(Ordering::Relaxed) <= dry[5] + 1);
    }

    #[test]
    fn a_step_less_that_ran_dry_is_tried_again_only_after_twice_as_long() {
        let mut align = Align::moving(Duration::ZERO);
        let began = Instant::now();
        let mut at = |minutes: u64, dry: u64| {
            align.level(0.1, dry, began + Duration::from_mins(minutes));
            (align.floor * 1000.0).round() as u32
        };
        // Steady from the start: the least. It runs dry there, and is tried again after six minutes.
        assert_eq!([at(0, 0), at(2, 0), at(3, 0), at(60, 0)], [10, 10, 5, 5]);
        assert_eq!([at(61, 1), at(64, 1), at(67, 1)], [15, 15, 5]);
        assert_eq!([at(68, 2), at(79, 2), at(80, 2)], [15, 15, 5]);
        // Many at once are one bad while: the next try is not put off for each.
        assert_eq!([at(81, 3), at(81, 4), at(81, 5), at(104, 5), at(105, 5)], [15, 25, 35, 35, 25]);
    }

    #[test]
    fn what_waits_is_forgotten_when_the_sender_says_so() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start_in_step().unwrap().expect("open");
        let now = Instant::now();
        for _ in 0..100 {
            writer.push(48_000, [&[0.5; 480][..], &[0.5; 480]].into_iter(), now, None, None);
        }
        let waits = writer.stream.ring.len();
        assert!((47_900..48_200).contains(&waits), "a second of it is kept: {waits}");
        writer.forget();
        assert!(take(&mut deck, 4800).iter().all(|frame| *frame == [0.0; 2]));
        // And what comes after is heard.
        for _ in 0..5 {
            writer.push(48_000, [&[0.5; 480][..], &[0.5; 480]].into_iter(), now, None, None);
        }
        assert!(take(&mut deck, 1200).iter().any(|frame| frame[0] > 0.4));
    }

    #[test]
    fn planar_ndi_stereo_and_mono_play_at_the_card_rate() {
        for (sender, card, stereo) in [(44_100, 48_000, true), (48_000, 44_100, false)] {
            let (mut live, mut deck) = rig(card);
            let mut writer = live.start().unwrap().expect("open");
            let tone =
                |at: usize, rate: u32| (std::f64::consts::TAU * 1000.0 * at as f64 / f64::from(rate)).sin() as f32;
            let left: Vec<_> = (0..sender as usize / 20).map(|at| tone(at, sender) * 0.4).collect();
            let right: Vec<_> = left.iter().map(|sample| -sample * 0.5).collect();
            let now = Instant::now();
            for (left, right) in left.chunks(367).zip(right.chunks(367)) {
                let planes = [left, right];
                writer.push(sender, planes.into_iter().take(if stereo { 2 } else { 1 }), now, None, None);
            }
            let filter_lookahead = (32.0 * f64::from(sender) / f64::from(sender.min(card))).ceil() as usize;
            let expected = ((left.len() - filter_lookahead) * card as usize).div_ceil(sender as usize);
            assert_eq!(writer.stream.ring.len(), expected);
            let out = take(&mut deck, expected);
            for (at, frame) in out.iter().enumerate().skip(512) {
                let left = tone(at, card) * 0.4;
                let right = if stereo { -left * 0.5 } else { left };
                assert!((frame[0] - left).abs() < 0.0001 && (frame[1] - right).abs() < 0.0001);
            }
        }
    }
}
