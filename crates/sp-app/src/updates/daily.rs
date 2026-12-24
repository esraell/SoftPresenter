//! The check a public copy makes by itself, once a day, unless Settings › About turns it off:
//! never while anything is on the screens, and not until they have been clear for a while (a
//! service has gaps between songs), so it is never part of a show. It asks what any check asks
//! and sends only the User-Agent with the version.
//!
//! When a check was made last (by itself or asked for) is kept in the updates folder, so a copy
//! started every Sunday doesn't check at each start. A check that couldn't be made is tried
//! again an hour later; nothing about it is said but in the Updates row. A version said yes to
//! that the last run didn't put in is looked for without waiting out the day.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// How long the screens must have been clear before a check by itself (at the start too).
pub const QUIET: i64 = 10 * 60;
/// How long after a check the next is made.
pub const DAY: i64 = 24 * 60 * 60;
/// How long after a check that couldn't be made it is tried again.
pub const RETRY: i64 = 60 * 60;

/// When the last check was made, and whether it could be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    pub at: i64,
    pub ok: bool,
}

/// What the daily check keeps track of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Daily {
    /// Since when the screens have been clear (`None`: something is on them now).
    pub clear_since: Option<i64>,
    /// The last check.
    pub last: Option<Last>,
}

impl Daily {
    /// As a run starts, with the last check an earlier one made. With a version said yes to still
    /// to go in (`yes_waits`), that check counts for nothing.
    fn at_start(last: Option<Last>, yes_waits: bool) -> Daily {
        Daily { clear_since: None, last: last.filter(|_| !yes_waits) }
    }

    /// Looked at each time the window's loop comes round (`now` in seconds since 1970, `live`:
    /// something is on the screens): whether to check now. A check begun is counted at once, so
    /// it isn't begun again while it runs.
    pub fn tick(&mut self, now: i64, live: bool) -> bool {
        if live {
            self.clear_since = None;
            return false;
        }
        let clear_since = *self.clear_since.get_or_insert(now);
        if !due(now, clear_since, self.last) {
            return false;
        }
        self.last = Some(Last { at: now, ok: true });
        true
    }
}

/// Whether a check is due at `now`, with the screens clear since `clear_since` and the last
/// check `last`: the screens clear for [`QUIET`], and a day since the last check (an hour after
/// one that couldn't be made). A clock set back before the last check makes one due.
pub fn due(now: i64, clear_since: i64, last: Option<Last>) -> bool {
    if now.saturating_sub(clear_since) < QUIET {
        return false;
    }
    match last {
        None => true,
        Some(Last { at, ok }) => now < at || now.saturating_sub(at) >= if ok { DAY } else { RETRY },
    }
}

static DAILY: Mutex<Option<Daily>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    super::fetch::folder().map(|folder| folder.join("daily.json"))
}

/// The window's loop came round: whether a check by itself is to begin now.
pub fn tick(now: i64, live: bool) -> bool {
    let mut daily = DAILY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let daily = daily.get_or_insert_with(|| {
        let last = file().and_then(|file| std::fs::read(file).ok());
        Daily::at_start(
            last.and_then(|bytes| serde_json::from_slice(&bytes).ok()),
            super::fetch::yes_waiting().is_some(),
        )
    });
    daily.tick(now, live)
}

/// A check (by itself or asked for) has its answer: the next by itself is a day from now, or an
/// hour when it couldn't be made.
pub fn checked(now: i64, ok: bool) {
    let last = Last { at: now, ok };
    DAILY.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_or_insert_with(Daily::default).last =
        Some(last);
    if let Some(file) = file()
        && let Some(folder) = file.parent()
        && std::fs::create_dir_all(folder).is_ok()
        && let Ok(json) = serde_json::to_vec(&last)
    {
        let _ = std::fs::write(file, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: i64 = 1_800_000_000;

    /// Runs the loop once a minute from `from` for `minutes`, with the screens as `live` says at
    /// each minute; the minutes a check began.
    fn run(daily: &mut Daily, from: i64, minutes: i64, live: impl Fn(i64) -> bool) -> Vec<i64> {
        (0..minutes).filter(|minute| daily.tick(from + minute * 60, live(*minute))).collect()
    }

    #[test]
    fn the_first_check_comes_once_the_screens_have_been_clear_for_a_while_after_the_start() {
        let mut daily = Daily::default();
        assert_eq!(run(&mut daily, START, 60, |_| false), [10], "ten minutes after the start");
    }

    #[test]
    fn then_once_a_day() {
        let mut daily = Daily::default();
        let began = run(&mut daily, START, 3 * 24 * 60, |_| false);
        assert_eq!(began, [10, 10 + 24 * 60, 10 + 2 * 24 * 60]);
    }

    #[test]
    fn a_check_made_recently_by_an_earlier_run_waits_out_its_day() {
        // Checked an hour before this run began: the next is 23 hours on.
        let mut daily = Daily { clear_since: None, last: Some(Last { at: START - 3600, ok: true }) };
        assert_eq!(run(&mut daily, START, 24 * 60, |_| false), [23 * 60]);
        // One that couldn't be made is tried again an hour after it.
        let mut daily = Daily { clear_since: None, last: Some(Last { at: START - 30 * 60, ok: false }) };
        assert_eq!(run(&mut daily, START, 60, |_| false), [30]);
    }

    #[test]
    fn no_check_while_anything_is_on_the_screens_and_one_once_they_have_been_clear_a_while() {
        // On screen for the first two hours (a service): nothing; then ten minutes clear, a check.
        let mut daily = Daily::default();
        assert_eq!(run(&mut daily, START, 180, |minute| minute < 120), [130]);
        // A service with gaps between songs shorter than the quiet time: nothing during it.
        let mut daily = Daily::default();
        let songs = |minute: i64| minute < 120 && minute % 8 != 0;
        assert_eq!(run(&mut daily, START, 180, songs), [130]);
        // Due for hours, but something has been on screen all along.
        let mut daily = Daily { clear_since: None, last: Some(Last { at: START - 3 * DAY, ok: true }) };
        assert!(run(&mut daily, START, 300, |_| true).is_empty());
    }

    #[test]
    fn a_version_said_yes_to_is_looked_for_the_same_day_but_never_with_anything_on_the_screens() {
        let last = Some(Last { at: START - 3600, ok: true });
        assert!(run(&mut Daily::at_start(last, false), START, 180, |_| false).is_empty(), "the day isn't over");
        // On screen for the first two hours, then clear.
        let mut daily = Daily::at_start(last, true);
        assert_eq!(run(&mut daily, START, 24 * 60, |minute| minute < 120), [130], "once, ten minutes after");
    }

    #[test]
    fn a_clock_set_back_makes_a_check_due() {
        assert!(due(START, START - QUIET, Some(Last { at: START + DAY, ok: true })));
        assert!(!due(START, START - QUIET + 1, None), "not before the screens have been clear long enough");
    }
}
