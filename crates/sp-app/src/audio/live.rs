//! A separate deck for the live Media layer, with the same mixer and fades as file audio.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant, SystemTime};

use super::deck::{Controls, Deck, Order};
use super::resample::{Frame, Resampler, fold};
use super::stream::{LIVE_KEEP, Shared};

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
        let mut deck = Deck::new(rate, receive, returned_out, Arc::new(Controls::default()));
        deck.live = true;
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
        let stream = Arc::new(Shared::live(deck.rate));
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
            align: deck.heard_after.map(Align::new),
            trimmed: Vec::new(),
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
}

impl Writer {
    pub fn frame(&mut self, frame: &sp_ndi::Audio<'_>) {
        let now = Instant::now();
        let stamped = frame.timestamp().and_then(|stamp| sp_video::stamp_instant(stamp, now, SystemTime::now()));
        self.push(frame.rate, frame.channels(), now, stamped);
    }

    fn push<'a>(
        &mut self,
        rate: u32,
        channels: impl Iterator<Item = &'a [f32]>,
        now: Instant,
        stamped: Option<Instant>,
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
        let frames = match self.align.as_mut() {
            Some(align) => {
                let picture = sp_video::shown_after(true);
                let step = align.step(self.stream.rate, waiting, frames.len(), now, stamped, picture);
                self.trimmed.clear();
                align.trim.push(frames, step, &mut self.trimmed);
                &self.trimmed
            }
            None => frames,
        };
        // The ring keeps `LIVE_KEEP` waiting, or two packets above the start level for a sender
        // whose packets are long: one is never cut short to make room for the next. Only what is
        // more than that goes, the oldest first, so the sound stays that close to the picture.
        if frames.len() > self.packet {
            self.packet = frames.len();
            let keep = (LIVE_KEEP.as_secs_f64() * f64::from(self.stream.rate)).round() as usize;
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
struct Align {
    /// The card's delay.
    heard_after: Duration,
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

impl Align {
    fn new(heard_after: Duration) -> Align {
        Align { heard_after, off: None, said: (0.0, 0.0, 0.0, 1.0), trim: Trim::default() }
    }

    /// How many frames coming in make one going out (1 plays at the pace it comes), for a
    /// block of `block` frames at `rate` that came `now`, stamped `stamped`, with `waiting`
    /// frames before it in the ring; `picture` is how long after their stamps the pictures
    /// reach the display.
    fn step(
        &mut self,
        rate: u32,
        waiting: usize,
        block: usize,
        now: Instant,
        stamped: Option<Instant>,
        picture: Option<Duration>,
    ) -> f64 {
        let seconds = |frames: usize| frames as f64 / f64::from(rate.max(1));
        let waits = seconds(waiting);
        // The ring is kept between its floor and ceiling whatever else.
        let keep = if waits < FLOOR {
            GAIN * (waits - FLOOR)
        } else if waits > CEILING {
            GAIN * (waits - CEILING)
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
        if waits < FLOOR {
            trim = trim.min(keep);
        } else if waits > CEILING {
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
        writer.push(48_000, std::iter::once(&[0.5; 2048][..]), Instant::now(), None);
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
        writer.push(48_000, std::iter::once(&[-0.25; 2048][..]), Instant::now(), None);
        let resumed = take(&mut deck, 2048);
        assert_eq!(resumed[0], [0.0; 2]);
        assert_eq!(resumed[2047], [-0.25; 2]);
        // The receiver is still selected but no packets arrive.
        assert!(take(&mut deck, 4800).iter().all(|frame| *frame == [0.0; 2]));
    }

    /// 10 ms at 48 kHz, as many senders send.
    const PACKET: usize = 480;

    /// The sound output goes for a second, and live sound goes by unheard as it comes: heard on
    /// the next output, it is no further behind what comes than it was before.
    #[test]
    fn live_sound_is_no_older_after_a_second_with_no_sound_output() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        // Each packet is a little louder than the one before, which tells which is heard.
        let mut packet = 0;
        let mut step = |heard: bool| {
            packet += 1;
            writer.push(48_000, std::iter::once(&[packet as f32 / 1000.0; PACKET][..]), Instant::now(), None);
            let mut taken = || take(&mut deck, PACKET);
            let frames = if heard { taken() } else { sp_video::sound::while_unheard(taken) };
            packet - (frames[PACKET - 1][0] * 1000.0).round() as i32
        };
        let before = (0..50).map(|_| step(true)).last().unwrap();
        assert!((0..10).contains(&before), "{before} packets behind to begin with");
        for _ in 0..100 {
            step(false);
        }
        // Past the fade it may come in with.
        let after = (0..5).map(|_| step(true)).last().unwrap();
        assert!(after <= before, "{after} packets behind after it, {before} before");
    }

    /// The sound output takes nothing for a while and goes on by itself, as one in a display that
    /// slept does: the sound is as far behind what comes as it was before, and has no gap.
    #[test]
    fn live_sound_is_as_old_as_before_after_the_sound_output_stopped_for_a_while() {
        // How many packets of 10 ms wait at first, and how many come while it is stopped.
        for (waiting, stopped) in [(0, 15), (0, 100), (8, 15), (8, 100)] {
            let (mut live, mut deck) = rig(48_000);
            let mut writer = live.start().unwrap().expect("open");
            let mut packet = 0;
            let mut step = |taken: bool| {
                packet += 1;
                writer.push(48_000, std::iter::once(&[packet as f32 / 1000.0; PACKET][..]), Instant::now(), None);
                super::super::deck::TIME.set(super::super::deck::TIME.get() + Duration::from_millis(10));
                let heard = if taken { take(&mut deck, PACKET)[PACKET - 1][0] } else { 0.0 };
                packet - (heard * 1000.0).round() as i32
            };
            for _ in 0..waiting {
                step(false);
            }
            let before = (0..50).map(|_| step(true)).last().unwrap();
            assert!((0..12).contains(&before), "{before} packets behind to begin with");
            for _ in 0..stopped {
                step(false);
            }
            // The first fades in.
            step(true);
            for _ in 0..50 {
                let after = step(true);
                assert!(
                    (before - 1..=before).contains(&after),
                    "{after} packets behind after {stopped} missed, {before} before"
                );
            }
        }
    }

    /// An output that takes its sound in parts of 120 ms asks for nothing between them, and hasn't
    /// stopped: nothing is let go.
    #[test]
    fn an_output_that_takes_large_parts_is_not_one_that_stopped() {
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        let mut frames = 0;
        let mut heard = Vec::new();
        for part in 0..20 {
            // Four packets more at first, which wait from then on.
            for _ in 0..if part == 0 { 16 } else { 12 } {
                let packet: Vec<f32> = (1..=PACKET).map(|at| (frames + at) as f32).collect();
                frames += PACKET;
                writer.push(48_000, std::iter::once(&packet[..]), Instant::now(), None);
            }
            super::super::deck::TIME.set(super::super::deck::TIME.get() + Duration::from_millis(120));
            heard.extend(take(&mut deck, 12 * PACKET));
        }
        // Past its fade in.
        let steady = &heard[2 * PACKET..];
        let lost = steady.windows(2).filter(|two| two[1][0] - two[0][0] != 1.0).count();
        assert_eq!(lost, 0, "sound was let go, or silent, {lost} times");
    }

    /// Plays `steps` of 10 ms: before each, the packets due then arrive (`due` says how many),
    /// each 10 ms of a steady 0.5; then the card plays 10 ms. Returns what it played.
    fn play(writer: &mut Writer, deck: &mut Deck, steps: usize, due: impl Fn(usize) -> usize) -> Vec<Frame> {
        let mut played = Vec::new();
        for step in 0..steps {
            for _ in 0..due(step) {
                writer.push(48_000, std::iter::once(&[0.5; PACKET][..]), Instant::now(), None);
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
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now(), None);
        assert_eq!(writer.stream.ring.len(), 4800);
        // The next one waits whole behind it: two such packets above the start level are kept.
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now(), None);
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
        writer.push(48_000, sixteen.iter().copied(), Instant::now(), None);
        let played = take(&mut deck, 2048);
        assert_eq!(played[2047], [0.5, -0.25], "the first two, as they are");
        // Eight: 7.1, folded as before (the centre and surrounds at -3 dB into each side).
        let (mut live, mut deck) = rig(48_000);
        let mut writer = live.start().unwrap().expect("open");
        let eight: Vec<&[f32]> = (0..8).map(|at| if at < 2 { &left[..] } else { &silent[..] }).collect();
        writer.push(48_000, eight.iter().copied(), Instant::now(), None);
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
        let step = align.step(48_000, 2880, 480, now, stamped, Some(ms(45)));
        assert_eq!(step, 1.0 + MOST_TRIM, "played faster, as fast as it may");
        // Early: slower.
        let mut align = Align::new(ms(40));
        assert!(align.step(48_000, 2880, 480, now, stamped, Some(ms(150))) < 1.0);
        // Late, but the ring at 10 ms, under its floor: slower all the same, to fill it.
        let mut align = Align::new(ms(40));
        assert!(align.step(48_000, 480, 480, now, stamped, Some(ms(45))) < 1.0);
        // No stamp: kept between floor and ceiling only.
        let mut align = Align::new(ms(40));
        assert_eq!(align.step(48_000, 2880, 480, now, None, Some(ms(45))), 1.0);
        assert!(align.step(48_000, 9600, 480, now, None, Some(ms(45))) > 1.0);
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
        sp_video::set_shown_after(true, Duration::from_millis(100));
        let mut writer = live.start().unwrap().expect("open");
        let began = Instant::now();
        let (mut played, mut taken) = (Vec::new(), 0usize);
        for step in 0..12_000u64 {
            let now = began + Duration::from_millis(step * 10);
            writer.push(48_000, std::iter::once(&[0.5; PACKET][..]), now, now.checked_sub(Duration::from_millis(20)));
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
                writer.push(sender, planes.into_iter().take(if stereo { 2 } else { 1 }), now, None);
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
