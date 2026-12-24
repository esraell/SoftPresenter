//! How late a screen's pictures are, and what is done about it.
//!
//! Pictures that wait before FFmpeg (in the network, in its pipe, in FFmpeg itself) can't be
//! left out there: each is made from the one before. So after a stall FFmpeg gets them all, as
//! fast as it takes them, and what comes out late with a newer one right behind it is not
//! handed on ([`Lateness::pass_over`]): the room sees a jerk, not seconds of the past played
//! fast, and the sound, which follows the pictures shown, stays where it was.
//!
//! How late a picture is comes from the sender's own time for it, so every wait on the way
//! counts, wherever it was.

use std::time::{Duration, Instant};

/// A picture this much later than the pictures usually are is late.
const LATE: Duration = Duration::from_millis(150);
/// Late or not, one is handed on this often: a computer that never catches up still shows them.
const AT_LEAST: Duration = Duration::from_millis(250);
/// How fast the two clocks may drift apart, for each second: more than any two really do.
const DRIFT: f64 = 0.0002;
/// This far off, the sender began its clock again.
const OTHER_CLOCK: f64 = 60.0;

/// How long after its own time a thing comes, against the soonest any did.
#[derive(Debug, Default)]
pub struct Lateness {
    /// A time of the sender's (nanoseconds) and one here, as close as they ever were.
    soonest: Option<(u64, Instant)>,
    /// When one was last handed on.
    handed: Option<Instant>,
}

impl Lateness {
    /// How late the thing of this time is at `now`. (`0`: the sender gave none.)
    pub fn of(&mut self, stamp: u64, now: Instant) -> Duration {
        if stamp == 0 {
            return Duration::ZERO;
        }
        let late = self.soonest.map(|(first, at)| {
            let here = now.saturating_duration_since(at).as_secs_f64();
            let there = (i128::from(stamp) - i128::from(first)) as f64 / 1e9;
            here - there - here * DRIFT
        });
        match late {
            Some(late) if late > 0.0 && late < OTHER_CLOCK => Duration::from_secs_f64(late),
            _ => {
                self.soonest = Some((stamp, now));
                Duration::ZERO
            }
        }
    }

    /// Whether a picture that just came out is left out: it is late, and a newer one is already
    /// on its way out (`newer`). The last of them is always handed on.
    pub fn pass_over(&mut self, stamp: u64, now: Instant, newer: bool) -> bool {
        let late = self.of(stamp, now) >= LATE;
        if late && newer && self.handed.is_some_and(|at| now.saturating_duration_since(at) < AT_LEAST) {
            return true;
        }
        self.handed = Some(now);
        false
    }
}

/// Says in the log where pictures were held up, once each time it is over: only waits longer
/// than [`HeldUp::MOST`], and only the first [`HeldUp::SAID`] of a stream.
#[derive(Debug)]
pub struct HeldUp {
    place: &'static str,
    began: Instant,
    /// When this one began, how many pictures it held, and the longest.
    now: Option<(Instant, u32, Duration)>,
    said: u32,
}

impl HeldUp {
    const MOST: Duration = Duration::from_millis(200);
    const SAID: u32 = 12;

    pub fn new(place: &'static str) -> HeldUp {
        HeldUp { place, began: Instant::now(), now: None, said: 0 }
    }

    /// A picture came through after waiting this long: the words for the log, when that ends a
    /// time of being held up.
    fn came(&mut self, waited: Duration, now: Instant) -> Option<String> {
        if waited > Self::MOST {
            let (_, count, longest) = self.now.get_or_insert((now, 0, Duration::ZERO));
            *count += 1;
            *longest = waited.max(*longest);
            return None;
        }
        let (since, count, longest) = self.now.take()?;
        self.said += 1;
        (self.said <= Self::SAID).then(|| {
            format!(
                "pictures were held up {}: {count} of them, {} ms at most, from {:.1} to {:.1} s into the stream",
                self.place,
                longest.as_millis(),
                since.saturating_duration_since(self.began).as_secs_f64(),
                now.saturating_duration_since(self.began).as_secs_f64(),
            )
        })
    }

    pub fn note(&mut self, waited: Duration) {
        if let Some(words) = self.came(waited, Instant::now()) {
            crate::events::log(words);
        }
    }
}

impl Drop for HeldUp {
    /// The stream ended while they were.
    fn drop(&mut self) {
        self.note(Duration::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// A picture's time on a clock that began long before.
    fn stamp(ms: u64) -> u64 {
        50_000_000_000 + ms * 1_000_000
    }

    #[test]
    fn after_a_stall_the_late_pictures_are_left_out_down_to_the_newest() {
        let (mut late, start) = (Lateness::default(), Instant::now());
        // Thirty a second, each 8 ms after its time.
        for n in 0..90 {
            assert!(!late.pass_over(stamp(n * 33), start + MS * (n * 33 + 8) as u32, false));
        }
        // Then nothing for three seconds, and what waited comes out within 180 ms.
        let after = start + MS * 6000;
        let shown: Vec<u64> =
            (0..90).filter(|n| !late.pass_over(stamp(2970 + n * 33), after + MS * (n * 2) as u32, *n < 89)).collect();
        // One at once (nothing was shown for so long), and then those that are not late.
        assert_eq!(shown[0], 0);
        assert!(shown.len() < 10 && shown[1..].iter().all(|n| *n >= 80), "{shown:?}");
        assert_eq!(shown.last(), Some(&89));
    }

    #[test]
    fn a_computer_that_never_catches_up_still_shows_some_and_the_last_always() {
        let (mut late, start) = (Lateness::default(), Instant::now());
        assert!(!late.pass_over(stamp(0), start, true));
        // Each takes twice as long as it lasts.
        let shown = (1..300).filter(|n| !late.pass_over(stamp(n * 33), start + MS * (n * 66) as u32, true)).count();
        assert!((60..110).contains(&shown), "{shown} of 299 in 20 seconds");
        assert!(!late.pass_over(stamp(300 * 33), start + MS * 300 * 66, false));
    }

    #[test]
    fn clocks_that_drift_or_begin_again_are_not_late_pictures() {
        let (mut late, start) = (Lateness::default(), Instant::now());
        // An hour, with this computer's clock 100 millionths fast.
        for second in 0..3600_u64 {
            let here = start + Duration::from_micros(second * 1_000_100);
            assert!(late.of(stamp(second * 1000), here) < LATE, "{second}");
        }
        let after = start + Duration::from_secs(3700);
        assert_eq!(late.of(5, after), Duration::ZERO);
        assert_eq!(late.of(5 + 1_000_000_000, after + MS * 1100).as_millis(), 99);
        // The sender gave no time: nothing is known of it.
        assert_eq!(late.of(0, after), Duration::ZERO);
    }

    #[test]
    fn being_held_up_is_said_once_when_it_is_over() {
        let mut held = HeldUp::new("in the test");
        let start = held.began;
        assert_eq!(held.came(MS * 200, start), None);
        assert_eq!(held.came(MS * 900, start + MS * 1000), None);
        assert_eq!(held.came(MS * 3100, start + MS * 2000), None);
        let said = held.came(MS * 10, start + MS * 4500).unwrap();
        assert_eq!(
            said,
            "pictures were held up in the test: 2 of them, 3100 ms at most, from 1.0 to 4.5 s into the stream"
        );
        assert_eq!(held.came(MS * 10, start + MS * 4600), None);
        for _ in 0..50 {
            held.came(MS * 900, start);
            held.came(MS, start);
        }
        held.came(MS * 900, start);
        assert_eq!(held.came(MS, start), None, "no more than a few lines a stream");
    }
}
