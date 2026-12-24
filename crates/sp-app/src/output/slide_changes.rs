//! What a change of slide costs the video playing behind it, for the log: the pictures of the
//! video lost around each change, beside those lost in the rest of the same play (one play loses
//! more than another whatever is shown, so only the same play can be compared), and how long after
//! the change the screens' thread next looked at the video.
//!
//! What the line doesn't hold: a change is counted from when its drawing began, not from the
//! operator's key, so waiting behind the thread's work before it isn't in it; and a video that
//! stood for a second or more counts as paused, so a stall that long is left out (the video's own
//! line has its longest gap).

use std::time::{Duration, Instant};

use sp_video::Taken;

/// How long after its transition has ended a change still counts.
const AFTER: Duration = Duration::from_millis(500);
/// How long the counting goes on before it is said.
const SAY_EVERY: Duration = Duration::from_secs(60);
/// A video that gave no picture for longer than this was paused, or looked for in another place.
const STOOD: Duration = Duration::from_secs(1);
/// The most changes the line lists one by one: over a paused video any number can come.
const LISTED: usize = 60;

/// One part of a play: how long it lasted, and the pictures lost in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Part {
    time: Duration,
    lost: u64,
    /// Of those, the ones the thread didn't look for while they were due.
    not_looked_for: u64,
}

impl Part {
    fn add(&mut self, time: Duration, lost: u64, not_looked_for: u64) {
        self.time += time;
        self.lost += lost;
        self.not_looked_for += not_looked_for;
    }
}

#[derive(Default)]
pub(super) struct SlideChanges {
    video: Option<sp_video::Frames>,
    counts: Counts,
}

impl SlideChanges {
    /// The video that plays now (none, or another than before): what was counted of the one before
    /// is given, to be said in the log.
    pub(super) fn follow(&mut self, video: Option<&sp_video::Frames>) -> Option<String> {
        let video = video.filter(|video| video.taken_so_far().is_some());
        let same = match (&self.video, video) {
            (Some(before), Some(now)) => before.same(now),
            (None, None) => true,
            _ => false,
        };
        if same {
            return None;
        }
        let so_far = video.and_then(sp_video::Frames::taken_so_far).unwrap_or_default();
        self.video = video.cloned();
        std::mem::replace(&mut self.counts, Counts { so_far, ..Counts::default() }).words()
    }

    /// What is on screen changes: the thread heard of it at `heard`, and it goes on for `lasts`.
    pub(super) fn changed(&mut self, heard: Instant, lasts: Duration) {
        if self.video.is_some() {
            self.counts.changed(heard, lasts);
        }
    }

    /// The thread looked at the video at `now`. Gives what was counted once that has gone on long
    /// enough to say it.
    pub(super) fn looked(&mut self, now: Instant) -> Option<String> {
        let so_far = self.video.as_ref()?.taken_so_far()?;
        self.counts.looked(now, so_far)
    }
}

#[derive(Default)]
struct Counts {
    since: Option<Instant>,
    so_far: Taken,
    /// When the picture before was taken.
    taken: Option<Instant>,
    /// Until when the last change counts.
    until: Option<Instant>,
    /// When the change was heard of whose first look is still to come.
    waits: Option<Instant>,
    first_looks: Vec<Duration>,
    /// The pictures lost around each change.
    lost_in_each: Vec<u64>,
    changing: Part,
    quiet: Part,
}

impl Counts {
    fn changed(&mut self, heard: Instant, lasts: Duration) {
        self.waits.get_or_insert(heard);
        self.until = Some(heard + lasts + AFTER);
        self.lost_in_each.push(0);
    }

    fn looked(&mut self, now: Instant, so_far: Taken) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        if let Some(heard) = self.waits.take() {
            self.first_looks.push(now.saturating_duration_since(heard));
        }
        let before = std::mem::replace(&mut self.so_far, so_far);
        if so_far.shown == before.shown {
            return None;
        }
        // The time between two pictures belongs to the change if it began before the change was over
        // (a change's own beginning, most of all).
        let last = self.taken.replace(now);
        let gap = last.map(|last| now.saturating_duration_since(last)).filter(|gap| *gap < STOOD);
        if let (Some(last), Some(gap)) = (last, gap) {
            let lost = so_far.skipped.saturating_sub(before.skipped);
            let not_looked_for = so_far.not_looked_for.saturating_sub(before.not_looked_for);
            if self.until.is_some_and(|until| last < until) {
                self.changing.add(gap, lost, not_looked_for);
                if let Some(each) = self.lost_in_each.last_mut() {
                    *each += lost;
                }
            } else {
                self.quiet.add(gap, lost, not_looked_for);
            }
        }
        // Not in the middle of a change: its pictures are said with it.
        let over = self.until.is_none_or(|until| until <= now);
        if !over || now.saturating_duration_since(since) < SAY_EVERY {
            return None;
        }
        let words = self.words();
        *self = Counts { so_far, taken: Some(now), since: Some(now), ..Counts::default() };
        words
    }

    /// The log's line; `None` when nothing changed.
    fn words(&self) -> Option<String> {
        if self.lost_in_each.is_empty() {
            return None;
        }
        let each: Vec<String> = self.lost_in_each.iter().take(LISTED).map(u64::to_string).collect();
        let part = |part: &Part| {
            format!(
                "{} in {:.1} s ({} not looked for while due)",
                part.lost,
                part.time.as_secs_f64(),
                part.not_looked_for
            )
        };
        let mut looks = self.first_looks.clone();
        looks.sort_unstable();
        let looked = match (looks.get(looks.len() / 2), looks.last()) {
            (Some(middle), Some(most)) => {
                let ms = |time: &Duration| time.as_secs_f64() * 1000.0;
                format!(
                    "; from the start of its drawing to the next look at the video: middle {:.1} ms, most {:.1}",
                    ms(middle),
                    ms(most)
                )
            }
            _ => String::new(),
        };
        Some(format!(
            "What was on screen changed {} times over the video. Its pictures lost around the changes: {}, by change {}; in \
             the rest of the play: {}{looked}",
            self.lost_in_each.len(),
            part(&self.changing),
            each.join(" "),
            part(&self.quiet)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A video of 25 pictures a second: two are lost as a slide changes, one long after it.
    #[test]
    fn losses_around_a_change_are_told_from_the_rest_of_the_play() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let taken = |shown, skipped, not_looked_for| Taken { shown, skipped, not_looked_for };
        let mut counts = Counts::default();
        assert_eq!(counts.looked(at(0), taken(1, 0, 0)), None);
        assert_eq!(counts.looked(at(40), taken(2, 0, 0)), None);
        // A cut, heard of at 50 ms: the next look is at 160 ms, two pictures gone by.
        counts.changed(at(50), Duration::ZERO);
        assert_eq!(counts.looked(at(160), taken(3, 2, 2)), None);
        // A look that finds nothing new, and a picture while the change still counts.
        assert_eq!(counts.looked(at(168), taken(3, 2, 2)), None);
        assert_eq!(counts.looked(at(560), taken(4, 2, 2)), None);
        // Past half a second after it: the rest of the play.
        assert_eq!(counts.looked(at(640), taken(5, 3, 2)), None);
        // Paused for longer than a second: no part of either.
        assert_eq!(counts.looked(at(5000), taken(6, 9, 9)), None);
        assert_eq!(counts.lost_in_each, [2]);
        assert_eq!(counts.changing, Part { time: Duration::from_millis(520), lost: 2, not_looked_for: 2 });
        assert_eq!(counts.quiet, Part { time: Duration::from_millis(120), lost: 1, not_looked_for: 0 });
        let words = counts.looked(at(60_040), taken(7, 9, 9)).expect("a minute has passed");
        assert!(
            words.contains("changed 1 times") && words.contains("2 in 0.5 s (2 not looked for while due), by change 2"),
            "{words}"
        );
        assert!(words.contains("middle 110.0 ms, most 110.0"), "{words}");
        // Counted afresh, and nothing said of a minute with no change.
        assert_eq!(counts.looked(at(120_100), taken(8, 9, 9)), None);
    }
}
