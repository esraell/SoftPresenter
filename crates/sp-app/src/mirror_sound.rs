//! The sound of a screen shown by AirPlay: played the way an NDI source's is
//! (`audio::live`), on the computer's sound output, in step with its pictures.
//!
//! The helper hands over each piece of sound and each picture with its time on the device's own
//! clock ([`SenderClock`] puts both on this computer's, one that never jumps: setting the time of
//! day changes nothing). Sound needs a little waiting so that a late packet makes no gap, a picture
//! none: while the sound is heard, each picture is held until its sound can be
//! ([`DeviceSound::picture`]), at most [`HELD_MOST`]. When pictures are then handed to the screens
//! is measured, and the sound's pace steered to that. What decides the hold is only how late
//! things come and how long the card takes, never the hold itself or how much sound waits.
//!
//! It is heard only while the app says so ([`DeviceSound::sync`]): the device's screen is on the
//! audience's screens, as the Media layer's input or in a box on the slide. Anything else that
//! comes is thrown away.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::audio::live::{Live, MOST_TRIM, Writer};

/// The most samples (of each channel) in one piece: far more than the helper sends.
const FRAMES_MOST: usize = 48_000;
/// How long after its time, on this computer's clock, the first thing a device sends is taken to
/// come. Only the difference between pictures and sound matters; this keeps both behind their
/// times, as what is measured must be.
const FIRST_AFTER: f64 = 0.100;
/// A picture that comes sooner after its time than this, or later, moves the clock.
const SOONEST: f64 = 0.020;
const LATEST: f64 = 2.0;
/// What is this far from its time has another clock altogether: the device started its clock again.
const OTHER_CLOCK: f64 = 10.0;
/// How many pictures say when pictures are shown: the middle one does. One that was held up for a
/// second does not drag the sound along, and pictures that all come sooner or later from now on
/// (what was behind is left out) take it along once they are the more, half a second of them.
const LATELY: usize = 31;
/// The most a picture is held after it came, in seconds.
const HELD_MOST: f64 = 0.100;
/// How much later pictures may be shown from one second to the next, in seconds: no faster than the
/// sound follows by its pace; but at once after a gap in the sound, which went on later at once too,
/// when whatever held up the sound held up the pictures. Sooner again is no hurry: the sound is
/// steered by a tenth of what it is off each second (`audio::live`), so it is behind a picture that
/// moves by ten seconds of that, 5 ms. (Of a still screen's long time between two pictures, so much
/// counts.)
const LATER: f64 = MOST_TRIM;
const SOONER: f64 = MOST_TRIM / 6.0;
const BETWEEN_MOST: f64 = 10.0;

/// The device's clock on this computer's ([`Instant`], which never jumps): one moment of each,
/// which the rest are counted from. Pictures and sound share it, so whatever it is off by, they
/// are together.
#[derive(Debug, Default)]
struct SenderClock {
    same: Option<(u64, Instant)>,
    /// How long after its time each of the last pictures came, and was handed to the screens, in
    /// seconds.
    lately: VecDeque<f64>,
    handed: VecDeque<f64>,
    /// How long after its time a picture is to be handed to the screens, in seconds, and since when;
    /// none while they are not held.
    held: Option<(f64, Instant)>,
    /// How far pictures have moved it, in seconds, and that it was begun again, since the sound
    /// was last told.
    moved: f64,
    begun: bool,
}

impl SenderClock {
    /// How long after its time a picture comes now, in seconds; and is handed to the screens.
    fn comes(&self) -> Option<f64> {
        middle(&self.lately)
    }

    fn shown(&self) -> Option<f64> {
        middle(&self.handed)
    }

    /// A picture was handed to the screens.
    fn hand(&mut self, stamp: u64, now: Instant) {
        if let Some((_, late)) = self.at(stamp, now).filter(|(_, late)| stamp != 0 && late.abs() < OTHER_CLOCK) {
            keep(&mut self.handed, late);
        }
    }

    /// How long after its time a picture that comes now is to be handed to the screens, in seconds,
    /// for sound that can be heard `needs` after its own, and just had a gap or not. `None`: at once.
    fn hold(&mut self, needs: Option<f64>, gap: bool, now: Instant) -> Option<f64> {
        let (Some(needs), Some(comes)) = (needs, self.comes()) else {
            self.held = None;
            return None;
        };
        let want = needs.clamp(comes, comes + HELD_MOST);
        let held = self.held.map_or(want, |(held, at)| {
            let since = now.saturating_duration_since(at).as_secs_f64().min(BETWEEN_MOST);
            let later = if gap { HELD_MOST } else { LATER * since };
            held + (want - held).clamp(-SOONER * since, later)
        });
        self.held = Some((held, now));
        (held - comes > 0.0005).then_some(held)
    }

    /// This time of the device's, and how long ago that was at `now`, in seconds.
    fn at(&self, stamp: u64, now: Instant) -> Option<(Instant, f64)> {
        let (first, at) = self.same?;
        let after = Duration::from_nanos(stamp.abs_diff(first));
        let at = if stamp >= first { at.checked_add(after) } else { at.checked_sub(after) }?;
        let late = match now.checked_duration_since(at) {
            Some(late) => late.as_secs_f64(),
            None => -at.duration_since(now).as_secs_f64(),
        };
        Some((at, late))
    }

    fn forget(&mut self) {
        self.lately.clear();
        self.handed.clear();
        self.held = None;
    }

    fn begin(&mut self, stamp: u64, now: Instant) -> Option<Instant> {
        let at = now.checked_sub(Duration::from_secs_f64(FIRST_AFTER))?;
        self.same = Some((stamp, at));
        self.begun = true;
        Some(at)
    }

    /// Tells the sound what became of the clock.
    fn tell(&mut self, writer: &mut Writer) {
        if std::mem::take(&mut self.begun) {
            writer.clock_moved(None);
        } else if self.moved != 0.0 {
            writer.clock_moved(Some(self.moved));
        }
        self.moved = 0.0;
    }

    /// When a piece of sound belongs. (`0`: the device did not say.)
    fn sound(&mut self, stamp: u64, now: Instant) -> Option<Instant> {
        if stamp == 0 {
            return None;
        }
        match self.at(stamp, now) {
            Some((at, late)) if late.abs() < OTHER_CLOCK => Some(at),
            _ => {
                self.forget();
                self.begin(stamp, now)
            }
        }
    }

    /// When a picture that comes now belongs.
    fn picture(&mut self, stamp: u64, now: Instant) -> Option<Instant> {
        if stamp == 0 {
            return None;
        }
        let (at, late) = match self.at(stamp, now) {
            Some((at, late)) if late.abs() < OTHER_CLOCK => {
                // The clocks have drifted this far apart, or the first thing came late. What is
                // known moves with the clock, so the sound stays beside the pictures. (One picture
                // held up for seconds says nothing of the clock: the middle one then has not followed.)
                let ahead = if late < SOONEST {
                    late - FIRST_AFTER
                } else if late > LATEST {
                    self.comes().unwrap_or(late) - FIRST_AFTER
                } else {
                    0.0
                };
                let moved = Duration::from_secs_f64(ahead.abs());
                let at = if ahead >= 0.0 { at.checked_add(moved) } else { at.checked_sub(moved) }?;
                if ahead != 0.0 {
                    self.same = Some((stamp, at));
                    self.moved += ahead;
                    self.lately.iter_mut().chain(&mut self.handed).for_each(|after| *after -= ahead);
                    if let Some((held, _)) = &mut self.held {
                        *held -= ahead;
                    }
                }
                (at, late - ahead)
            }
            _ => {
                self.forget();
                (self.begin(stamp, now)?, FIRST_AFTER)
            }
        };
        keep(&mut self.lately, late);
        Some(at)
    }
}

/// The middle one of these.
fn middle(of: &VecDeque<f64>) -> Option<f64> {
    let mut of: Vec<f64> = of.iter().copied().collect();
    let middle = of.len() / 2;
    (!of.is_empty()).then(|| *of.select_nth_unstable_by(middle, f64::total_cmp).1)
}

fn keep(lately: &mut VecDeque<f64>, late: f64) {
    if lately.len() == LATELY {
        lately.pop_front();
    }
    lately.push_back(late);
}

/// How long after their times the display says its pictures reach it, where it says so.
fn reached() -> Option<Duration> {
    sp_video::shown_after(true).filter(|_| crate::ndi_in::planes_route())
}

#[derive(Default)]
struct Sounding {
    clock: SenderClock,
    /// Whose sound and pictures these are: the helper's number for the device's session.
    session: u32,
    /// Where the sound is written while it is heard.
    writer: Option<Writer>,
    /// The loudest on each side since last asked.
    peaks: [f32; 2],
    /// Left and right, taken apart.
    sides: [Vec<f32>; 2],
    traced: Traced,
}

/// Testing aid (`SOFTPRESENTER_TRACE_SYNC`): how long after their own times the pieces of sound
/// came, the soonest and the latest in each second. The space between is what they waited: in the
/// network, in the helper, and behind a picture in the pipe.
#[derive(Default)]
struct Traced {
    since: Option<Instant>,
    pieces: u32,
    soonest: f64,
    latest: f64,
}

impl Traced {
    fn came(&mut self, late: f64, now: Instant, clock: &SenderClock) {
        if self.pieces == 0 {
            (self.soonest, self.latest) = (late, late);
        }
        self.pieces += 1;
        self.soonest = self.soonest.min(late);
        self.latest = self.latest.max(late);
        if now.duration_since(*self.since.get_or_insert(now)) >= Duration::from_secs(1) {
            sp_video::trace_sync(format!(
                "sync airplay {} pieces of sound came {:.1} to {:.1} ms after their times, pictures are shown {} after \
                 theirs, held {:.1} ms",
                self.pieces,
                self.soonest * 1000.0,
                self.latest * 1000.0,
                clock.shown().map_or("(none) ".to_owned(), |shown| format!("{:.1} ms", shown * 1000.0)),
                clock.held.zip(clock.comes()).map_or(0.0, |((held, _), comes)| (held - comes) * 1000.0)
            ));
            *self = Traced { since: Some(now), ..Traced::default() };
        }
    }
}

/// The device's sound, shared by the thread that reads the helper and the app.
#[derive(Default)]
pub struct DeviceSound(Mutex<Sounding>);

impl DeviceSound {
    fn of(&self, session: u32) -> Option<std::sync::MutexGuard<'_, Sounding>> {
        let mut now = self.0.lock().ok()?;
        if now.session != session {
            // Another device: another clock, and nothing of the last one's sound. Whether it is
            // heard stays as the app last said.
            let mut writer = now.writer.take();
            if let Some(writer) = &mut writer {
                writer.next_sender();
            }
            *now = Sounding { session, writer, ..Sounding::default() };
        }
        Some(now)
    }

    /// A picture came: when it belongs, on this computer's clock, and until when it is to be held;
    /// none while the sound isn't heard, or none comes.
    pub fn picture(&self, session: u32, stamp: u64, now: Instant) -> (Option<Instant>, Option<Instant>) {
        let Some(mut sounding) = self.of(session) else { return (None, None) };
        let Sounding { clock, writer, .. } = &mut *sounding;
        let Some(at) = clock.picture(stamp, now) else { return (None, None) };
        let Some(writer) = writer else {
            clock.held = None;
            return (Some(at), None);
        };
        clock.tell(writer);
        // From where it is handed over a picture may take a while yet, to be decoded and to reach
        // a display that says when it did.
        let way = reached().zip(clock.shown()).map_or(0.0, |(reached, shown)| (reached.as_secs_f64() - shown).max(0.0));
        let held = clock.hold(writer.needs(now).map(|needs| needs - way), writer.had_a_gap(now), now);
        let most = now + Duration::from_secs_f64(HELD_MOST);
        let until = held.and_then(|held| at.checked_add(Duration::try_from_secs_f64(held).ok()?));
        (Some(at), until.map(|until| until.min(most)).filter(|until| *until > now))
    }

    /// A picture is handed to the screens.
    pub fn handed(&self, session: u32, stamp: u64, now: Instant) {
        if let Some(mut sounding) = self.0.lock().ok().filter(|sounding| sounding.session == session) {
            sounding.clock.hand(stamp, now);
        }
    }

    /// A piece of sound came: 32-bit floats, left and right in turn; with none, what waits is to
    /// be forgotten.
    pub fn piece(&self, session: u32, rate: u32, stamp: u64, bytes: &[u8], came: Instant) {
        let Some(mut now) = self.of(session) else { return };
        let Sounding { clock, writer, peaks, sides, traced, .. } = &mut *now;
        let pairs = bytes.as_chunks::<8>().0;
        if pairs.is_empty() || pairs.len() > FRAMES_MOST {
            if let Some(writer) = writer {
                writer.forget();
            }
            return;
        }
        let at = clock.sound(stamp, came);
        if let Some(writer) = writer {
            clock.tell(writer);
        }
        if sp_video::sync_tracing()
            && let Some((_, late)) = clock.at(stamp, came)
        {
            traced.came(late, came, clock);
        }
        sides.iter_mut().for_each(Vec::clear);
        for [a, b, c, d, e, f, g, h] in pairs {
            for (side, four) in [[*a, *b, *c, *d], [*e, *f, *g, *h]].into_iter().enumerate() {
                let sample = f32::from_le_bytes(four);
                let sample = if sample.is_finite() { sample.clamp(-4.0, 4.0) } else { 0.0 };
                peaks[side] = peaks[side].max(sample.abs());
                sides[side].push(sample);
            }
        }
        if let Some(writer) = writer {
            // Where a display says when its pictures reached it, by that: later than when they
            // were handed to the screens. (What it said last may be another source's, sooner.)
            let shown = clock.shown().and_then(|shown| Duration::try_from_secs_f64(shown).ok());
            let shown = shown.map(|shown| reached().map_or(shown, |reached| reached.max(shown)));
            writer.stamped((rate, [&sides[0], &sides[1]]), came, at, shown);
        }
    }

    /// The loudest on each side since last asked, heard or not.
    pub fn take_peaks(&self) -> [f32; 2] {
        self.0.lock().map(|mut now| std::mem::take(&mut now.peaks)).unwrap_or_default()
    }

    /// Whether its sound goes to the sound output now.
    pub fn is_heard(&self) -> bool {
        self.0.lock().is_ok_and(|now| now.writer.is_some())
    }

    /// Whether the device's sound is heard: `play` starts it on `live`, or stops it. Asked again
    /// at each look, since the sound output may still be opening.
    pub fn sync(&self, live: &mut Live, play: bool) {
        live.reap();
        let Ok(mut now) = self.0.lock() else { return };
        match (play, now.writer.is_some()) {
            (true, false) => match live.start_in_step() {
                Ok(writer) => now.writer = writer,
                Err(problem) => crate::applog::event("mirror", &format!("could not play AirPlay sound: {problem}")),
            },
            (false, true) => {
                now.writer = None;
                live.stop();
            }
            _ => {}
        }
    }
}

/// Whether any of these objects is an AirPlay box that is shown with its sound on.
pub fn heard_in(objects: &[sp_model::Object]) -> bool {
    objects
        .iter()
        .any(|object| !object.hidden && matches!(object.kind, sp_model::ObjectKind::Mirror { sound: true, .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;

    /// A tone, `count` pieces of 480 samples, 0.5 loud on the left and 0.25 on the right.
    fn piece(n: u64) -> Vec<u8> {
        (0..480)
            .flat_map(|at| {
                let turn = std::f64::consts::TAU * 441.0 * (n * 480 + at) as f64 / f64::from(RATE);
                [turn.sin() as f32 * 0.5, turn.sin() as f32 * 0.25].map(f32::to_le_bytes)
            })
            .flatten()
            .collect()
    }

    fn loudest(deck: &mut impl Iterator<Item = f32>, frames: usize) -> f32 {
        deck.take(frames * 2).fold(0.0, |most, sample| most.max(sample.abs()))
    }

    fn send(sound: &DeviceSound, session: u32, from: u64, count: u64) {
        for n in from..from + count {
            sound.piece(session, RATE, 1 + n * 480 * 1_000_000_000 / u64::from(RATE), &piece(n), Instant::now());
        }
    }

    #[test]
    fn a_devices_sound_is_heard_only_while_the_app_says_so() {
        let (mut live, mut deck) = Live::without_a_card(RATE);
        let sound = DeviceSound::default();
        // It comes, and is not on the screens: thrown away, though the meter shows it.
        send(&sound, 1, 0, 20);
        assert_eq!(loudest(&mut deck, 9600), 0.0);
        let [left, right] = sound.take_peaks();
        assert!((left - 0.5).abs() < 0.01 && (right - 0.25).abs() < 0.01);
        assert_eq!(sound.take_peaks(), [0.0; 2]);
        sound.sync(&mut live, true);
        send(&sound, 1, 20, 20);
        assert!(loudest(&mut deck, 9600) > 0.45, "heard");
        // Cleared, muted or gone: it fades within a few hundredths of a second, and what still
        // comes is not heard.
        send(&sound, 1, 40, 20);
        sound.sync(&mut live, false);
        loudest(&mut deck, 1000);
        send(&sound, 1, 60, 20);
        assert_eq!(loudest(&mut deck, 9600), 0.0);
        // And heard again when it is put on again.
        sound.sync(&mut live, true);
        sound.sync(&mut live, true);
        send(&sound, 1, 80, 20);
        assert!(loudest(&mut deck, 9600) > 0.45);
    }

    #[test]
    fn a_box_is_heard_unless_it_is_hidden_or_its_sound_is_off() {
        let shown = sp_model::Object::mirror();
        let hidden = sp_model::Object { hidden: true, ..shown.clone() };
        // A song from before a device's sound was heard: its box says nothing of sound.
        let mut json = serde_json::to_value(&shown).unwrap();
        assert_eq!(
            json["kind"]
                .as_object_mut()
                .and_then(|kind| kind.remove("sound"))
                .or_else(|| { json.as_object_mut().and_then(|object| object.remove("sound")) }),
            Some(serde_json::json!(true))
        );
        let older: sp_model::Object = serde_json::from_value(json).unwrap();
        assert!(heard_in(&[sp_model::Object::ndi(String::new()), shown]));
        assert!(!heard_in(&[hidden, older]));
    }

    #[test]
    fn an_output_still_opening_is_asked_again() {
        let (mut live, open) = Live::opening();
        let sound = DeviceSound::default();
        sound.sync(&mut live, true);
        send(&sound, 1, 0, 20);
        let mut deck = open(RATE);
        sound.sync(&mut live, true);
        send(&sound, 1, 20, 20);
        assert!(loudest(&mut deck, 9600) > 0.45);
    }

    #[test]
    fn a_paused_device_leaves_nothing_playing_on_and_rubbish_is_silence() {
        let (mut live, mut deck) = Live::without_a_card(RATE);
        let sound = DeviceSound::default();
        sound.sync(&mut live, true);
        send(&sound, 1, 0, 60);
        assert!(loudest(&mut deck, 4800) > 0.45);
        sound.piece(1, RATE, 0, &[], Instant::now());
        loudest(&mut deck, 1000);
        assert_eq!(loudest(&mut deck, 9600), 0.0, "what waited was forgotten");
        let rubbish: Vec<u8> = [f32::NAN, f32::INFINITY, -f32::INFINITY, 0.0].map(f32::to_le_bytes).concat();
        for _ in 0..2000 {
            sound.piece(1, RATE, u64::MAX, &rubbish, Instant::now());
        }
        assert_eq!(loudest(&mut deck, 9600), 0.0);
        sound.piece(1, RATE, 5, &[1, 2, 3], Instant::now());
        sound.piece(1, 0, 5, &rubbish, Instant::now());
        sound.piece(1, u32::MAX, 5, &rubbish, Instant::now());
    }

    /// A picture that comes and is handed to the screens at once.
    fn shown(clock: &mut SenderClock, stamp: u64, now: Instant) -> Instant {
        let at = clock.picture(stamp, now).unwrap();
        clock.hand(stamp, now);
        at
    }

    /// Pictures and sound of the same moments, on a clock that began at any number: the sound's
    /// own time and the pictures' are the same moment here, whatever happens to either clock.
    #[test]
    fn pictures_and_sound_share_one_clock_through_drift_stalls_and_a_clock_begun_again() {
        let second = 1_000_000_000_u64;
        let began = Instant::now() + Duration::from_secs(100);
        let mut clock = SenderClock::default();
        // Pictures shown 45 ms after they were taken, the device's clock 300 parts in a million
        // slow, for five hours: far more than the room the clock leaves.
        let mut moved = 0;
        let mut same = None;
        for n in 0..180_000_u64 {
            let now = began + Duration::from_millis(n * 100);
            let taken = 7 * second + (n * 100_000_000) / 1_000_000 * 999_700;
            let picture = shown(&mut clock, taken, now);
            assert_eq!(clock.sound(taken, now), Some(picture));
            let late = now.duration_since(picture).as_secs_f64();
            let shown = clock.shown().unwrap();
            assert!((late - shown).abs() < 0.001, "{late} {shown} at {n}");
            moved += u32::from(same.replace(clock.same.unwrap().0) != same);
        }
        assert!((2..8).contains(&moved), "moved {moved} times");
        // Pictures held up for a second, fewer than half of the last, hardly move it.
        let now = began + Duration::from_secs(18_000);
        let taken = 7 * second + 180_000 * 100_000_000 / 1_000_000 * 999_700;
        let shown_at =
            |clock: &SenderClock| clock.at(taken, now).unwrap().0 + Duration::from_secs_f64(clock.shown().unwrap());
        let before = shown_at(&clock);
        for _ in 0..15 {
            shown(&mut clock, taken, now + Duration::from_secs(1));
        }
        let after = shown_at(&clock);
        assert!(after.max(before) - after.min(before) < Duration::from_millis(1));
        // One more, and that is when pictures are shown now; and back as soon.
        for _ in 0..16 {
            shown(&mut clock, taken, now + Duration::from_secs(1));
        }
        assert!(shown_at(&clock) - before > Duration::from_millis(990));
        for _ in 0..16 {
            shown(&mut clock, taken, now);
        }
        let again = shown_at(&clock);
        assert!(again.max(before) - again.min(before) < Duration::from_millis(60));
        // The device begins its clock again.
        assert_eq!(clock.sound(3, now), now.checked_sub(Duration::from_secs_f64(FIRST_AFTER)));
        assert!(clock.shown().is_none());
        assert!(clock.sound(u64::MAX, now).is_some());
        assert_eq!((clock.sound(0, now), clock.picture(0, now)), (None, None));
    }

    /// Another device's session: its clock is its own.
    #[test]
    fn the_next_device_begins_afresh() {
        let (mut live, mut deck) = Live::without_a_card(RATE);
        let sound = DeviceSound::default();
        // Half a second of the first one's sound still waits.
        sound.sync(&mut live, true);
        send(&sound, 1, 0, 50);
        assert!(sound.picture(1, 5_000_000_000, Instant::now()).0.is_some());
        sound.handed(1, 5_000_000_000, Instant::now());
        assert!(sound.0.lock().unwrap().clock.shown().is_some());
        send(&sound, 2, 0, 1);
        assert!(sound.0.lock().unwrap().clock.shown().is_none());
        assert!(deck.by_ref().take(48_000).filter(|sample| sample.abs() > 0.45).count() < 960, "only the second's");
    }

    #[test]
    fn pictures_are_held_as_long_as_the_sound_needs_and_no_longer_once_it_does_not() {
        let began = Instant::now() + Duration::from_secs(100);
        let mut clock = SenderClock::default();
        let mut hold = |n: u64, needs: Option<f64>, gap: bool| {
            // They come 30 ms after their times, every 40 ms.
            let now = began + Duration::from_millis(n * 40);
            let at = shown(&mut clock, 1_000_000_000 + n * 40_000_000, now);
            let comes = now.duration_since(at).as_secs_f64();
            (clock.hold(needs.map(|needs| comes + needs), gap, now))
                .map(|held| ((held - comes) * 1000.0).round() as i64)
        };
        let mut after =
            |pictures: std::ops::RangeInclusive<u64>, needs| pictures.fold(None, |_, n| hold(n, needs, false));
        // Not while no sound is heard; then at once what it needs; never more than a tenth.
        assert_eq!(after(0..=0, None), None);
        assert_eq!(after(1..=1, Some(0.020)), Some(20));
        // More of it no faster than the sound can follow: 3 ms a second.
        assert_eq!(after(2..=2, Some(0.060)), Some(20));
        assert_eq!(after(3..=27, Some(0.060)), Some(23));
        assert_eq!(after(28..=500, Some(0.060)), Some(60));
        assert_eq!(after(501..=1500, Some(5.0)), Some(100));
        // And down again, however long it was; sound that comes ahead of its pictures holds none.
        assert_eq!(after(1501..=6500, Some(0.010)), Some(10));
        assert_eq!(after(6501..=7500, Some(-2.0)), None);
        assert_eq!(after(7501..=7501, None), None);
        // After a gap in the sound, at once; never more than the most, and never sooner for it.
        assert_eq!(hold(7502, Some(0.020), false), Some(20));
        assert_eq!(hold(7503, Some(0.060), true), Some(60));
        assert_eq!(hold(7504, Some(5.0), true), Some(100));
        assert_eq!(hold(7505, Some(0.010), true), Some(100));
    }
}
