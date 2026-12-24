//! A separate deck for the live Media layer, with the same mixer and fades as file audio.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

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
    orders: SyncSender<Order>,
    returned: Receiver<Arc<Shared>>,
}

impl LiveDeck {
    fn new(rate: u32) -> (Self, Deck) {
        let (orders, receive) = sync_channel(32);
        let (returned_out, returned) = sync_channel(64);
        let mut deck = Deck::new(rate, receive, returned_out, Arc::new(Controls::default()));
        deck.live = true;
        (Self { rate, orders, returned }, deck)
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
                    let (control, deck) = LiveDeck::new(output.rate());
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
        Ok(Some(Writer { stream, resampler: None, input: Vec::new(), output: Vec::new(), last: None, packet: 0 }))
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
}

impl Writer {
    pub fn frame(&mut self, frame: &sp_ndi::Audio<'_>) {
        self.push(frame.rate, frame.channels(), Instant::now());
    }

    fn push<'a>(&mut self, rate: u32, channels: impl Iterator<Item = &'a [f32]>, now: Instant) {
        // Bound work even if the sender supplies malformed rates or very long packets.
        if !(8_000..=384_000).contains(&rate) {
            return;
        }
        let mut planes = [&[][..]; 8];
        let mut count = 0;
        for (slot, plane) in planes.iter_mut().zip(channels) {
            *slot = plane;
            count += 1;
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
        // The ring keeps `LIVE_KEEP` waiting, or two packets above the start level for a sender
        // whose packets are long: one is never cut short to make room for the next. Only what is
        // more than that goes, the oldest first, so the sound stays that close to the picture.
        if frames.len() > self.packet {
            self.packet = frames.len();
            let keep = (LIVE_KEEP.as_secs_f64() * f64::from(self.stream.rate)).round() as usize;
            self.stream.ring.set_cap(keep.max(self.stream.start_level + 2 * self.packet));
        }
        self.stream.ring.put_latest(frames);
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
        writer.push(48_000, std::iter::once(&[0.5; 2048][..]), Instant::now());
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
        writer.push(48_000, std::iter::once(&[-0.25; 2048][..]), Instant::now());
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
            writer.push(48_000, std::iter::once(&[packet as f32 / 1000.0; PACKET][..]), Instant::now());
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
                writer.push(48_000, std::iter::once(&[packet as f32 / 1000.0; PACKET][..]), Instant::now());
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
                writer.push(48_000, std::iter::once(&packet[..]), Instant::now());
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
                writer.push(48_000, std::iter::once(&[0.5; PACKET][..]), Instant::now());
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
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now());
        assert_eq!(writer.stream.ring.len(), 4800);
        // The next one waits whole behind it: two such packets above the start level are kept.
        writer.push(48_000, std::iter::once(&packet[..]), Instant::now());
        assert_eq!(writer.stream.ring.len(), 9600);
        let played = take(&mut deck, 9600);
        // After the fade in, sample for sample as sent, twice.
        for (at, frame) in played.iter().enumerate().skip(480) {
            let sent = packet[at % 4800];
            assert_eq!(*frame, [sent; 2], "frame {at}");
        }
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
                writer.push(sender, planes.into_iter().take(if stereo { 2 } else { 1 }), now);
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
