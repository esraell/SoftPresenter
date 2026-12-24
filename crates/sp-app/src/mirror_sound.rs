//! The sound of a screen shown by AirPlay: played the way an NDI source's is
//! (`audio::live`), on the computer's sound output, in step with its pictures.
//!
//! The helper hands over each piece of sound and each picture with its time on the device's own
//! clock ([`SenderClock`] puts both on this computer's, one that never jumps: setting the time of
//! day changes nothing). How long after its time a picture is shown is measured as it is handed
//! to the screens, and the sound is moved to that; never the picture, which would show whoever
//! holds the phone a lag.
//!
//! It is heard only while the app says so ([`DeviceSound::sync`]): the device's screen is on the
//! audience's screens, as the Media layer's input or in a box on the slide. Anything else that
//! comes is thrown away.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::audio::live::{Live, Writer};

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

/// The device's clock on this computer's ([`Instant`], which never jumps): one moment of each,
/// which the rest are counted from. Pictures and sound share it, so whatever it is off by, they
/// are together.
#[derive(Debug, Default)]
struct SenderClock {
    same: Option<(u64, Instant)>,
    /// How long after its time each of the last pictures was shown, in seconds.
    lately: VecDeque<f64>,
    /// How far pictures have moved it, in seconds, and that it was begun again, since the sound
    /// was last told.
    moved: f64,
    begun: bool,
}

impl SenderClock {
    /// How long after its time a picture is shown now, in seconds.
    fn shown(&self) -> Option<f64> {
        let mut lately: Vec<f64> = self.lately.iter().copied().collect();
        let middle = lately.len() / 2;
        (!lately.is_empty()).then(|| *lately.select_nth_unstable_by(middle, f64::total_cmp).1)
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
                self.lately.clear();
                self.begin(stamp, now)
            }
        }
    }

    /// When a picture belongs, being handed to the screens now.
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
                    self.shown().unwrap_or(late) - FIRST_AFTER
                } else {
                    0.0
                };
                let moved = Duration::from_secs_f64(ahead.abs());
                let at = if ahead >= 0.0 { at.checked_add(moved) } else { at.checked_sub(moved) }?;
                if ahead != 0.0 {
                    self.same = Some((stamp, at));
                    self.moved += ahead;
                    self.lately.iter_mut().for_each(|shown| *shown -= ahead);
                }
                (at, late - ahead)
            }
            _ => {
                self.lately.clear();
                (self.begin(stamp, now)?, FIRST_AFTER)
            }
        };
        if self.lately.len() == LATELY {
            self.lately.pop_front();
        }
        self.lately.push_back(late);
        Some(at)
    }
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
    fn came(&mut self, late: f64, now: Instant, shown: Option<f64>) {
        if self.pieces == 0 {
            (self.soonest, self.latest) = (late, late);
        }
        self.pieces += 1;
        self.soonest = self.soonest.min(late);
        self.latest = self.latest.max(late);
        if now.duration_since(*self.since.get_or_insert(now)) >= Duration::from_secs(1) {
            sp_video::trace_sync(format!(
                "sync airplay {} pieces of sound came {:.1} to {:.1} ms after their times, pictures are shown {} after theirs",
                self.pieces,
                self.soonest * 1000.0,
                self.latest * 1000.0,
                shown.map_or("(none) ".to_owned(), |shown| format!("{:.1} ms", shown * 1000.0))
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

    /// A picture is handed to the screens: when it belongs, on this computer's clock.
    pub fn picture(&self, session: u32, stamp: u64) -> Option<Instant> {
        let mut now = self.of(session)?;
        let Sounding { clock, writer, .. } = &mut *now;
        let at = clock.picture(stamp, Instant::now());
        if let Some(writer) = writer {
            clock.tell(writer);
        }
        at
    }

    /// A piece of sound came: 32-bit floats, left and right in turn; with none, what waits is to
    /// be forgotten.
    pub fn piece(&self, session: u32, rate: u32, stamp: u64, bytes: &[u8]) {
        let Some(mut now) = self.of(session) else { return };
        let Sounding { clock, writer, peaks, sides, traced, .. } = &mut *now;
        let pairs = bytes.as_chunks::<8>().0;
        if pairs.is_empty() || pairs.len() > FRAMES_MOST {
            if let Some(writer) = writer {
                writer.forget();
            }
            return;
        }
        let came = Instant::now();
        let at = clock.sound(stamp, came);
        if let Some(writer) = writer {
            clock.tell(writer);
        }
        if sp_video::sync_tracing()
            && let Some((_, late)) = clock.at(stamp, came)
        {
            traced.came(late, came, clock.shown());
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
            let reached = sp_video::shown_after(true).filter(|_| crate::ndi_in::planes_route());
            let shown = clock.shown().and_then(|shown| Duration::try_from_secs_f64(shown).ok());
            let shown = shown.map(|shown| reached.map_or(shown, |reached| reached.max(shown)));
            writer.stamped(rate, [&sides[0], &sides[1]], at, shown);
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
            sound.piece(session, RATE, 1 + n * 480 * 1_000_000_000 / u64::from(RATE), &piece(n));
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
        sound.piece(1, RATE, 0, &[]);
        loudest(&mut deck, 1000);
        assert_eq!(loudest(&mut deck, 9600), 0.0, "what waited was forgotten");
        let rubbish: Vec<u8> = [f32::NAN, f32::INFINITY, -f32::INFINITY, 0.0].map(f32::to_le_bytes).concat();
        for _ in 0..2000 {
            sound.piece(1, RATE, u64::MAX, &rubbish);
        }
        assert_eq!(loudest(&mut deck, 9600), 0.0);
        sound.piece(1, RATE, 5, &[1, 2, 3]);
        sound.piece(1, 0, 5, &rubbish);
        sound.piece(1, u32::MAX, 5, &rubbish);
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
            let picture = clock.picture(taken, now).unwrap();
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
            clock.picture(taken, now + Duration::from_secs(1));
        }
        let after = shown_at(&clock);
        assert!(after.max(before) - after.min(before) < Duration::from_millis(1));
        // One more, and that is when pictures are shown now; and back as soon.
        for _ in 0..16 {
            clock.picture(taken, now + Duration::from_secs(1));
        }
        assert!(shown_at(&clock) - before > Duration::from_millis(990));
        for _ in 0..16 {
            clock.picture(taken, now);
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
        assert!(sound.picture(1, 5_000_000_000).is_some());
        assert!(sound.0.lock().unwrap().clock.shown().is_some());
        send(&sound, 2, 0, 1);
        assert!(sound.0.lock().unwrap().clock.shown().is_none());
        assert!(deck.by_ref().take(48_000).filter(|sample| sample.abs() > 0.45).count() < 960, "only the second's");
    }
}
