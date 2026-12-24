//! Timers: counting down from a length of time, counting down to a time of day, or counting
//! up. Their settings are kept in `timers.json`; whether each is running is not kept.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_model::{TimerFormat, Uuid};

use crate::clock::TimeForm;
use crate::i18n::{t, tf};

/// What a timer counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    /// Down from this many seconds.
    Countdown { seconds: u32 },
    /// Down to this time of day, stored as hour 0–23.
    CountdownTo { hour: u8, minute: u8, second: u8 },
    /// Up from `start` seconds, stopping at `end` if there is one.
    Elapsed { start: u32, end: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: Uuid,
    pub name: String,
    pub kind: Kind,
    /// Keep counting past the end (shown with a minus sign), rather than stopping there.
    #[serde(default)]
    pub allow_overrun: bool,
    /// Running or not, and the time counted so far. Not kept between runs.
    #[serde(skip)]
    pub run: Run,
}

/// Whether a timer is running, and how much it has counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// When it was last started, while it is running.
    pub started: Option<Instant>,
    /// What it had counted before it was last started.
    pub banked: Duration,
    /// The local time when a countdown to a time of day was stopped or reset.
    stopped_at: u32,
}

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// Where the computer's clock stands beside a time of day that a timer counts down to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    /// This long before it comes, today or tomorrow.
    Before(Duration),
    /// It came this long ago, and the timer stands at zero (or runs over) this much longer. Then
    /// it counts to the next time it comes.
    After { since: Duration, stands: Duration },
}

/// The one rule for a countdown to a time of day, `into_day` being how long the day has lasted.
/// Once its time has come it stands at zero for 12 hours (a time from 6:00 AM up to 6:00 PM) or 6
/// hours (one in the evening or the night); at any other moment it counts to the next time it
/// comes, over midnight too. So 12:00 AM counts from 6:00 AM on and stands at zero after midnight,
/// and 9:00 AM counts from 9:00 PM the evening before.
///
/// Only the clock on the wall says what it shows, not when it was started. So a clock set right
/// moves it by as much, and a timer left running from one week to the next goes on every day. On
/// the day the clocks change, it counts to its time on the wall: the time left shown is an hour
/// too long or too short until the change, and jumps by that hour as it comes.
///
/// `remoteTimes` in `remote-page/src/remote.js` and `timerNow` in `remote/overlay/overlay.js` work
/// out the same, and `docs/remote-api.md` says it for other programs.
fn beside(target: Duration, into_day: Duration) -> Beside {
    let since = into_day.checked_sub(target).unwrap_or_else(|| (into_day + DAY).saturating_sub(target));
    let stands = if (HOUR * 6..HOUR * 18).contains(&target) { HOUR * 12 } else { HOUR * 6 };
    match stands.checked_sub(since) {
        Some(stands) if !stands.is_zero() => Beside::After { since, stands },
        _ => Beside::Before(DAY.saturating_sub(since)),
    }
}

fn whole_seconds(time: Duration) -> i64 {
    i64::try_from(time.as_secs()).unwrap_or(i64::MAX)
}

impl Timer {
    /// A new timer, as the + adds one: a five-minute countdown named "Timer".
    pub fn new(name: String) -> Timer {
        Timer {
            id: Uuid::new_v4(),
            name,
            kind: Kind::Countdown { seconds: 5 * 60 },
            allow_overrun: false,
            run: Run::default(),
        }
    }

    pub fn running(&self) -> bool {
        self.run.started.is_some()
    }

    /// The time counted at `now`.
    fn counted(&self, now: Instant) -> Duration {
        self.run.banked + self.run.started.map_or(Duration::ZERO, |started| now.saturating_duration_since(started))
    }

    /// Starts it (said to readers as `timer.started`, whoever started it).
    pub fn start(&mut self, now: Instant) {
        if self.run.started.is_none() {
            self.run.started = Some(now);
            self.say("timer.started");
        }
    }

    pub fn stop(&mut self, now: Instant, seconds_into_day: u32) {
        if self.running() {
            self.run.banked = self.counted(now);
            self.run.started = None;
            self.hold_wall_time(seconds_into_day);
            self.say("timer.stopped");
        }
    }

    /// Back to the start, stopped (said as `timer.reset` when it had counted anything).
    pub fn reset(&mut self, seconds_into_day: u32) {
        let counted = self.running() || !self.run.banked.is_zero();
        self.run = Run::default();
        self.hold_wall_time(seconds_into_day);
        if counted {
            self.say("timer.reset");
        }
    }

    /// Takes a new kind or length, as the timer's settings in the window give it (and `timer
    /// set`): with the same kind it keeps running, or keeps what it has counted (a countdown given
    /// a new length goes on from where it is); another kind, or another time of day for a
    /// countdown to one while it is stopped, starts it again from the beginning, stopped. Returns
    /// whether it started again.
    pub fn set_kind(&mut self, kind: Kind, seconds_into_day: u32) -> bool {
        let reset = std::mem::discriminant(&kind) != std::mem::discriminant(&self.kind)
            || (kind != self.kind && matches!(kind, Kind::CountdownTo { .. }) && !self.running());
        self.kind = kind;
        if reset {
            self.reset(seconds_into_day);
        }
        reset
    }

    fn say(&self, event: &str) {
        crate::showstate::emit(event, serde_json::json!({"id": self.id.to_string(), "name": self.name}));
    }

    fn hold_wall_time(&mut self, seconds_into_day: u32) {
        if matches!(self.kind, Kind::CountdownTo { .. }) {
            self.run.stopped_at = seconds_into_day;
        }
    }

    /// Whether it has reached its end at `now`, running or stopped there: a countdown at zero,
    /// or a count up at the time it stops at (one that may not run over is still "running"
    /// there, but counts nothing more). One that may run over, a count up with no end and a
    /// countdown to a time of day never finish.
    pub fn finished(&self, now: Instant) -> bool {
        let counted = self.counted(now).as_secs();
        !self.allow_overrun
            && match self.kind {
                Kind::Countdown { seconds } => counted >= u64::from(seconds),
                Kind::Elapsed { start, end: Some(end) } => u64::from(start) + counted >= u64::from(end),
                Kind::Elapsed { end: None, .. } | Kind::CountdownTo { .. } => false,
            }
    }

    /// The time of day it counts down to, if it does, as how long the day has lasted then.
    fn time_of_day(&self) -> Option<Duration> {
        let Kind::CountdownTo { hour, minute, second } = self.kind else { return None };
        Some(Duration::from_secs(u64::from(hour) * 3600 + u64::from(minute) * 60 + u64::from(second)))
    }

    /// When a running countdown to a time of day that stands at zero, or runs over, counts again:
    /// to the next time that time comes ([`beside`]).
    pub fn counts_again(&self, now: Instant, into_day: Duration) -> Option<Instant> {
        match beside(self.time_of_day().filter(|_| self.running())?, into_day) {
            Beside::After { stands, .. } => Some(now + stands + crate::clock::LATE),
            Beside::Before(_) => None,
        }
    }

    /// When the displayed count next changes. A countdown to a time of day follows the wall
    /// clock (`into_day`: how long the day has lasted): it changes as each of its seconds
    /// begins, and while it stands at zero not until it counts again ([`beside`]).
    pub fn next_tick(&self, now: Instant, into_day: Duration) -> Option<Instant> {
        if !self.running() || self.finished(now) {
            return None;
        }
        if matches!(self.kind, Kind::CountdownTo { .. }) {
            if !self.allow_overrun
                && let Some(again) = self.counts_again(now, into_day)
            {
                return Some(again);
            }
            let left = Duration::from_nanos(u64::from(1_000_000_000 - into_day.subsec_nanos()));
            return Some(now + left + crate::clock::LATE);
        }
        let fraction = self.counted(now).subsec_nanos();
        Some(now + Duration::from_nanos(u64::from(1_000_000_000 - fraction)))
    }

    /// The timer's value in seconds at `now`: what is left for a countdown (below zero once it
    /// has run over, if it may), or what has passed for a count up. `seconds_into_day` is the
    /// wall clock, for counting down to a time of day.
    pub fn value(&self, now: Instant, seconds_into_day: u32) -> i64 {
        let counted = whole_seconds(self.counted(now));
        let value = match self.kind {
            Kind::Countdown { seconds } => i64::from(seconds) - counted,
            Kind::CountdownTo { .. } => {
                let day = if self.running() { seconds_into_day } else { self.run.stopped_at };
                match beside(self.time_of_day().unwrap_or_default(), Duration::from_secs(u64::from(day))) {
                    Beside::Before(left) => whole_seconds(left),
                    Beside::After { since, .. } => -whole_seconds(since),
                }
            }
            Kind::Elapsed { start, end } => {
                let value = i64::from(start) + counted;
                return match end {
                    Some(end) if !self.allow_overrun => value.min(i64::from(end)),
                    _ => value,
                };
            }
        };
        if self.allow_overrun { value } else { value.max(0) }
    }

    /// The value as the timer shows it: `00:05:00`, or `-00:00:12` once run over.
    pub fn text(&self, now: Instant, seconds_into_day: u32) -> String {
        clock_text(self.value(now, seconds_into_day))
    }

    /// The value it starts from, as if it had never been started: a countdown's length, a count
    /// up's start, or what is left until a time of day if reset now. For a picture that is not
    /// kept up to date, which then shows the same time however long the timer has run.
    pub fn start_value(&self, seconds_into_day: u32) -> i64 {
        // (Not `reset`, which tells the readers so: this one goes on as it was.)
        let mut fresh = Timer { run: Run::default(), ..self.clone() };
        fresh.hold_wall_time(seconds_into_day);
        fresh.value(Instant::now(), seconds_into_day)
    }

    /// Time left before a countdown reaches zero, if it is still approaching zero.
    pub fn countdown_remaining(&self, now: Instant, into_day: Duration) -> Option<Duration> {
        let remaining = match self.kind {
            Kind::Countdown { seconds } => Duration::from_secs(u64::from(seconds)).checked_sub(self.counted(now)),
            Kind::CountdownTo { .. } => match beside(self.time_of_day()?, into_day) {
                Beside::Before(left) => Some(left),
                Beside::After { .. } => None,
            },
            Kind::Elapsed { .. } => None,
        };
        remaining.filter(|time| !time.is_zero())
    }

    /// What the timer counts, in words, as the tooltip on its card says it: "Counts down from
    /// 30:00", "Counts down to 11:00 AM", "Counts up".
    pub fn describe(&self, form: &TimeForm) -> String {
        // A length under an hour is said in minutes and seconds.
        let short = |seconds: u32| {
            let text = clock_text(i64::from(seconds));
            text.strip_prefix("00:").map_or(text.clone(), str::to_owned)
        };
        match self.kind {
            Kind::Countdown { seconds } => {
                tf("tools.timer.down_from", "Counts down from {time}", &[("time", &short(seconds))])
            }
            Kind::CountdownTo { hour, minute, second } => {
                let time = form.time_of_day(hour, minute, second);
                // One o'clock has a word of its own in some languages ("la 1:00", "las 11:00").
                if hour == 1 || (form.twelve && hour == 13) {
                    tf("tools.timer.down_to.one", "Counts down to {time}", &[("time", &time)])
                } else {
                    tf("tools.timer.down_to", "Counts down to {time}", &[("time", &time)])
                }
            }
            Kind::Elapsed { start: 0, end: None } => t("tools.timer.up", "Counts up").to_owned(),
            Kind::Elapsed { start, end: None } => {
                tf("tools.timer.up_from", "Counts up from {start}", &[("start", &short(start))])
            }
            Kind::Elapsed { start, end: Some(end) } => tf(
                "tools.timer.up_from_to",
                "Counts up from {start}, stopping at {end}",
                &[("start", &short(start)), ("end", &short(end))],
            ),
        }
    }
}

/// When the time shown by any of the running timers next changes: the one moment everything that
/// shows them (the top bar, the Timers tab, the loop for the rest) is drawn again at. `None` when
/// none runs, or those that do stand still.
pub fn next_change(timers: &[Timer], now: Instant, into_day: Duration) -> Option<Instant> {
    timers.iter().filter_map(|timer| timer.next_tick(now, into_day)).min()
}

/// Has the window drawn again when the time of a running timer next changes ([`next_change`]).
pub fn draw_again(ctx: &egui::Context, timers: &[Timer], now: Instant, into_day: Duration) {
    if let Some(at) = next_change(timers, now, into_day) {
        ctx.request_repaint_after(at.saturating_duration_since(now));
    }
}

/// Seconds as `HH:MM:SS`, with a minus sign before a negative value.
pub fn clock_text(seconds: i64) -> String {
    let sign = if seconds < 0 { "-" } else { "" };
    let s = seconds.unsigned_abs();
    format!("{sign}{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Formats a timer's signed value. Minutes alone show whole minutes.
pub fn format_timer(seconds: i64, format: TimerFormat) -> String {
    let sign = if seconds < 0 { "-" } else { "" };
    let s = seconds.unsigned_abs();
    let (hours, minutes, second) = (s / 3600, s / 60, s % 60);
    match format {
        // Hours only while the time shown is an hour or more: `30:00`, `01:05:09`.
        TimerFormat::Automatic if hours == 0 => format!("{sign}{:02}:{second:02}", minutes % 60),
        TimerFormat::Automatic => format!("{sign}{hours:02}:{:02}:{second:02}", minutes % 60),
        TimerFormat::HoursMinutesSeconds => format!("{sign}{hours}:{:02}:{second:02}", minutes % 60),
        TimerFormat::MinutesSeconds => format!("{sign}{minutes}:{second:02}"),
        TimerFormat::MinutesOnly => (seconds / 60).to_string(),
        TimerFormat::SecondsOnly => format!("{sign}{s}"),
    }
}

/// Reads `HH:MM:SS`, `MM:SS` or a number of seconds.
pub fn parse_clock(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text.trim().split(':').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    match parts.as_slice() {
        [s] => Some(*s),
        [m, s] if *s < 60 => Some(m * 60 + s),
        [h, m, s] if *m < 60 && *s < 60 => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

/// The seconds since midnight on the computer's clock.
pub fn seconds_into_day() -> u32 {
    crate::when::seconds_into_day(crate::when::now().time())
}

fn file() -> Option<std::path::PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("timers.json"))
}

/// The timers as last saved; and a file there that couldn't be read, kept aside (`whole_file`).
pub fn load() -> (Vec<Timer>, Option<crate::whole_file::Unread>) {
    let (mut timers, unread) = file().map_or((Vec::new(), None), |path| load_from(&path));
    let day = seconds_into_day();
    for timer in &mut timers {
        timer.reset(day);
    }
    (timers, unread)
}

fn load_from(path: &std::path::Path) -> (Vec<Timer>, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::Timers, |text| {
        serde_json::from_str(text).map_err(|e| e.to_string())
    })
}

/// The timers' file and what goes in it, for the library's writer to write (`writer`), paced (`writer::Paced`). The
/// error is a plain sentence.
pub fn to_save(timers: &[Timer]) -> Result<crate::writer::Save, String> {
    let path = file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(to_save_at(path, timers))
}

fn to_save_at(path: std::path::PathBuf, timers: &[Timer]) -> crate::writer::Save {
    crate::whole_file::settings_save(
        path,
        crate::whole_file::What::Timers,
        serde_json::to_string_pretty(timers).unwrap_or_default().into_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_length_keeps_a_timer_running_and_another_kind_starts_it_again() {
        let t0 = Instant::now();
        let mut timer = Timer { kind: Kind::Countdown { seconds: 1800 }, ..Timer::new("Sermon".to_owned()) };
        timer.start(t0);
        assert!(!timer.set_kind(Kind::Countdown { seconds: 1200 }, 0), "the same kind, a new length");
        assert!(timer.running(), "it keeps running");
        assert_eq!(timer.kind, Kind::Countdown { seconds: 1200 });
        assert!(timer.set_kind(Kind::Elapsed { start: 0, end: None }, 0), "another kind");
        assert!(!timer.running(), "another kind starts again, stopped");
        // A countdown to a time of day: another time keeps it running while it runs, and starts
        // it again while it is stopped.
        let to = |hour| Kind::CountdownTo { hour, minute: 0, second: 0 };
        timer.set_kind(to(10), 0);
        timer.start(t0);
        assert!(!timer.set_kind(to(11), 0) && timer.running());
        timer.stop(t0, 0);
        assert!(timer.set_kind(to(12), 0));
        assert!(!timer.set_kind(to(12), 0), "the same time again changes nothing");
    }

    #[test]
    fn timer_formats_show_the_chosen_parts_at_each_boundary() {
        let formats = [
            TimerFormat::Automatic,
            TimerFormat::HoursMinutesSeconds,
            TimerFormat::MinutesSeconds,
            TimerFormat::MinutesOnly,
            TimerFormat::SecondsOnly,
        ];
        for (seconds, expected) in [
            (0, ["00:00", "0:00:00", "0:00", "0", "0"]),
            (59, ["00:59", "0:00:59", "0:59", "0", "59"]),
            (60, ["01:00", "0:01:00", "1:00", "1", "60"]),
            (1800, ["30:00", "0:30:00", "30:00", "30", "1800"]),
            (3599, ["59:59", "0:59:59", "59:59", "59", "3599"]),
            (3600, ["01:00:00", "1:00:00", "60:00", "60", "3600"]),
            (3909, ["01:05:09", "1:05:09", "65:09", "65", "3909"]),
            (90061, ["25:01:01", "25:01:01", "1501:01", "1501", "90061"]),
            (-3909, ["-01:05:09", "-1:05:09", "-65:09", "-65", "-3909"]),
            (-12, ["-00:12", "-0:00:12", "-0:12", "0", "-12"]),
            (-1, ["-00:01", "-0:00:01", "-0:01", "0", "-1"]),
            (-59, ["-00:59", "-0:00:59", "-0:59", "0", "-59"]),
            (-60, ["-01:00", "-0:01:00", "-1:00", "-1", "-60"]),
            (-61, ["-01:01", "-0:01:01", "-1:01", "-1", "-61"]),
        ] {
            for (format, expected) in formats.into_iter().zip(expected) {
                assert_eq!(format_timer(seconds, format), expected, "{seconds} seconds, {format:?}");
            }
        }
    }

    #[test]
    fn automatic_shows_hours_only_when_the_time_shown_has_hours() {
        // A countdown's own length does not matter, only what is left (or run over).
        let t0 = Instant::now();
        for total in [1800_u32, 7200] {
            let mut timer = Timer { kind: Kind::Countdown { seconds: total }, ..Timer::new("T".to_owned()) };
            timer.start(t0);
            for (elapsed, expected) in [(0, total), (1, total - 1), (total - 1800, 1800), (total - 1, 1)] {
                let left = timer.value(t0 + Duration::from_secs(u64::from(elapsed)), 0);
                assert_eq!(left, i64::from(expected));
                let shown = format_timer(left, TimerFormat::Automatic);
                assert_eq!(shown.matches(':').count(), if expected >= 3600 { 2 } else { 1 }, "{total}: {shown}");
            }
        }
        assert_eq!(format_timer(1800, TimerFormat::Automatic), "30:00");
        assert_eq!(format_timer(3599, TimerFormat::Automatic), "59:59");
        assert_eq!(format_timer(3600, TimerFormat::Automatic), "01:00:00");
        assert_eq!(format_timer(3909, TimerFormat::Automatic), "01:05:09");
        assert_eq!(format_timer(-12, TimerFormat::Automatic), "-00:12", "an overrun under an hour");
        assert_eq!(format_timer(-3909, TimerFormat::Automatic), "-01:05:09");
    }

    #[test]
    fn a_countdown_requests_the_next_changed_second_until_it_finishes() {
        let start = Instant::now();
        let mut timer = Timer { kind: Kind::Countdown { seconds: 3 }, ..Timer::new("T".to_owned()) };
        let next_tick = |timer: &Timer, now| timer.next_tick(now, Duration::ZERO);
        assert_eq!(next_tick(&timer, start), None);
        timer.start(start);
        assert_eq!(next_tick(&timer, start + Duration::from_millis(800)), Some(start + Duration::from_secs(1)));
        assert_eq!(next_tick(&timer, start + Duration::from_millis(1500)), Some(start + Duration::from_secs(2)));
        assert_eq!(next_tick(&timer, start + Duration::from_secs(3)), None);
    }

    /// A countdown to a time of day changes as each second of the wall clock begins (a little
    /// after, never before), and once it stands at zero not until it counts to the next day's; one
    /// that may run over goes on.
    #[test]
    fn a_countdown_to_a_time_of_day_changes_with_the_wall_clocks_seconds() {
        let now = Instant::now();
        let day = |hour: u64, minute: u64, ms: u64| Duration::from_millis((hour * 3600 + minute * 60) * 1000 + ms);
        let mut timer =
            Timer { kind: Kind::CountdownTo { hour: 11, minute: 0, second: 0 }, ..Timer::new("T".to_owned()) };
        assert_eq!(timer.next_tick(now, day(10, 0, 300)), None, "not running");
        timer.start(now);
        let wait = timer.next_tick(now, day(10, 0, 300)).expect("running") - now;
        assert!(wait >= Duration::from_millis(700) && wait < Duration::from_millis(750), "{wait:?}");
        let again = |hours: u64| Some(now + HOUR * u32::try_from(hours).unwrap() + crate::clock::LATE);
        assert_eq!(timer.next_tick(now, day(11, 0, 0)), again(12), "at zero it stands still");
        assert_eq!(timer.next_tick(now, day(20, 0, 0)), again(3));
        let elapsed = Timer { kind: Kind::Elapsed { start: 0, end: None }, ..Timer::new("U".to_owned()) };
        assert_eq!(next_change(&[timer.clone(), elapsed.clone()], now, day(11, 0, 0)), again(12), "none that moves");
        assert!(next_change(&[elapsed, timer.clone()], now, day(10, 0, 300)).is_some(), "the one that does");
        timer.allow_overrun = true;
        assert!(timer.next_tick(now, day(11, 0, 0)).is_some(), "running over");
    }

    fn to(hour: u8, minute: u8, second: u8) -> Timer {
        Timer { kind: Kind::CountdownTo { hour, minute, second }, ..Timer::new("To".to_owned()) }
    }

    fn at(hour: u32, minute: u32, second: u32) -> u32 {
        hour * 3600 + minute * 60 + second
    }

    /// What a countdown to a time of day shows at a time on the wall, running, stopped then and
    /// set back then, for a target in the morning, by day, in the evening and at night, before and
    /// after midnight. The phone page's check (`remotetest.js`) has most of the same rows.
    #[test]
    fn a_countdown_to_a_time_of_day_counts_over_midnight_and_stands_at_zero_after_it() {
        let now = Instant::now();
        for (target, clock, over) in [
            ((0, 0, 0), at(23, 0, 0), "01:00:00"),
            ((0, 0, 0), at(23, 59, 59), "00:00:01"),
            ((0, 0, 0), at(0, 0, 0), "00:00:00"),
            ((0, 0, 0), at(0, 0, 5), "-00:00:05"),
            ((0, 0, 0), at(5, 59, 59), "-05:59:59"),
            ((0, 0, 0), at(6, 0, 0), "18:00:00"),
            ((23, 59, 59), at(0, 0, 5), "-00:00:06"),
            ((23, 59, 59), at(8, 0, 0), "15:59:59"),
            ((0, 30, 0), at(23, 45, 0), "00:45:00"),
            ((11, 0, 0), at(10, 30, 0), "00:30:00"),
            ((11, 0, 0), at(11, 0, 0), "00:00:00"),
            ((11, 0, 0), at(11, 20, 0), "-00:20:00"),
            ((11, 0, 0), at(20, 0, 0), "-09:00:00"),
            ((11, 0, 0), at(22, 59, 59), "-11:59:59"),
            ((11, 0, 0), at(23, 0, 0), "12:00:00"),
            ((11, 0, 0), at(23, 30, 0), "11:30:00"),
            ((11, 0, 0), at(0, 0, 0), "11:00:00"),
            ((9, 0, 0), at(22, 0, 0), "11:00:00"),
            ((19, 0, 0), at(6, 30, 0), "12:30:00"),
            ((19, 0, 0), at(0, 30, 0), "-05:30:00"),
            ((19, 0, 0), at(1, 0, 0), "18:00:00"),
            // Where the two lengths meet: 6:00 AM is by day, 6:00 PM is in the evening.
            ((6, 0, 0), at(17, 59, 59), "-11:59:59"),
            ((6, 0, 0), at(18, 0, 0), "12:00:00"),
            ((5, 59, 59), at(11, 59, 58), "-05:59:59"),
            ((5, 59, 59), at(11, 59, 59), "18:00:00"),
            ((17, 59, 59), at(5, 59, 58), "-11:59:59"),
            ((17, 59, 59), at(5, 59, 59), "12:00:00"),
            ((18, 0, 0), at(23, 59, 59), "-05:59:59"),
            ((18, 0, 0), at(0, 0, 0), "18:00:00"),
        ] {
            let mut timer = to(target.0, target.1, target.2);
            timer.allow_overrun = true;
            let stands = if over.starts_with('-') { "00:00:00" } else { over };
            let said = format!("to {target:?} at {}", clock_text(i64::from(clock)));
            timer.start(now);
            assert_eq!(timer.text(now, clock), over, "{said}, which may run over");
            assert_eq!(timer.start_value(clock), timer.value(now, clock), "{said}, at rest");
            timer.allow_overrun = false;
            assert_eq!(timer.text(now, clock), stands, "{said}");
            let left = timer.countdown_remaining(now, Duration::from_secs(u64::from(clock)));
            let counts = u64::try_from(timer.value(now, clock)).ok().filter(|left| *left > 0);
            assert_eq!(left, counts.map(Duration::from_secs), "{said}, what is left");
            // Stopped it holds that, whatever the clock says later; going on, it is the clock's.
            timer.stop(now, clock);
            assert_eq!(timer.text(now, at(3, 0, 0)), stands, "{said}, stopped");
            timer.start(now);
            assert_eq!(timer.text(now, clock), stands, "{said}, going on");
            timer.reset(clock);
            assert_eq!((timer.text(now, at(3, 0, 0)).as_str(), timer.running()), (stands, false), "{said}, reset");
        }
    }

    /// Followed from one change to the next, as the window is, from before midnight to after it:
    /// each second is shown once, zero comes at midnight and stays, and the next change is when it
    /// counts to the next midnight.
    #[test]
    fn a_countdown_over_midnight_is_drawn_each_second_and_stands_at_zero_after_it() {
        let mut timer = to(0, 0, 0);
        let (mut now, mut day) = (Instant::now(), DAY - Duration::from_millis(3300));
        timer.start(now);
        let mut shown = Vec::new();
        for _ in 0..5 {
            shown.push(timer.text(now, u32::try_from(day.as_secs()).unwrap()));
            let next = timer.next_tick(now, day).expect("it changes again");
            day += next - now;
            day = day.checked_sub(DAY).unwrap_or(day);
            now = next;
        }
        assert_eq!(shown, ["00:00:04", "00:00:03", "00:00:02", "00:00:01", "00:00:00"]);
        // (Each change is looked at a little late, so the last is as much past six o'clock.)
        assert!(day >= HOUR * 6 && day < HOUR * 6 + Duration::from_millis(100), "{day:?}");
        assert_eq!(timer.text(now, u32::try_from(day.as_secs()).unwrap()), "18:00:00");
        // Less than a second before midnight there is something left, and none at it.
        let left = Duration::from_millis(400);
        assert_eq!(timer.countdown_remaining(now, DAY - left), Some(left));
        assert_eq!(timer.countdown_remaining(now, Duration::ZERO), None);
    }

    /// The time left is the wall clock's: as a clock set right by a minute, and one put forward or
    /// back for summer time, has it.
    #[test]
    fn a_countdown_to_a_time_of_day_follows_the_clock_set_right_and_summer_time() {
        let now = Instant::now();
        let started = |mut timer: Timer| {
            timer.start(now);
            timer
        };
        let eleven = started(to(11, 0, 0));
        assert_eq!(eleven.text(now, at(10, 30, 0)), "00:30:00");
        assert_eq!(eleven.text(now, at(10, 31, 0)), "00:29:00", "the clock put on by a minute");
        assert_eq!(eleven.text(now, at(10, 29, 0)), "00:31:00", "and back by one");
        assert_eq!(started(to(0, 0, 0)).text(now, at(23, 59, 0)), "00:01:00", "put back over midnight");
        // Chicago: on 8 March 2026 2:00 AM becomes 3:00, on 1 November 2:00 AM becomes 1:00.
        let chicago = jiff::tz::TimeZone::posix("CST6CDT,M3.2.0,M11.1.0").unwrap();
        let shows = |timer: &Timer, at: &str| {
            let local = at.parse::<jiff::Timestamp>().unwrap().to_zoned_datetime(chicago.clone());
            timer.text(now, crate::when::seconds_into_day(local.time()))
        };
        for (moment, left) in [
            ("2026-03-08T05:30:00Z", "11:30:00"), // 11:30 PM the evening before
            ("2026-03-08T07:59:59Z", "09:00:01"), // 1:59:59 AM
            ("2026-03-08T08:00:00Z", "08:00:00"), // 3:00 AM
            ("2026-03-08T15:59:59Z", "00:00:01"),
            ("2026-03-08T16:00:00Z", "00:00:00"), // 11:00 AM
            ("2026-11-01T06:59:59Z", "09:00:01"), // 1:59:59 AM
            ("2026-11-01T07:00:00Z", "10:00:00"), // 1:00 AM again
            ("2026-11-01T16:59:59Z", "00:00:01"),
            ("2026-11-01T17:00:00Z", "00:00:00"), // 11:00 AM
        ] {
            assert_eq!(shows(&eleven, moment), left, "{moment}");
        }
    }

    #[test]
    fn a_timers_file_that_cant_be_read_is_kept_aside_and_never_saved_over() {
        let good = serde_json::to_string_pretty(&vec![Timer::new("Sermon".to_owned())]).unwrap();
        crate::whole_file::tests::check_loader(
            "timers.json",
            crate::whole_file::What::Timers,
            good.as_bytes(),
            |path| load_from(path).1,
            |path| crate::whole_file::tests::written(to_save_at(path.to_owned(), &[])),
        );
    }

    #[test]
    fn a_countdown_runs_pauses_resets_and_stops_at_zero_unless_it_may_run_over() {
        let t0 = Instant::now();
        let mut timer = Timer::new("Sermon".to_owned());
        assert_eq!(timer.text(t0, 0), "00:05:00");
        timer.start(t0);
        assert_eq!(timer.text(t0 + Duration::from_secs(61), 0), "00:03:59");
        timer.stop(t0 + Duration::from_secs(61), 0);
        // Paused, it holds its value.
        assert_eq!(timer.text(t0 + Duration::from_secs(500), 0), "00:03:59");
        timer.start(t0 + Duration::from_secs(500));
        assert_eq!(timer.text(t0 + Duration::from_secs(1000), 0), "00:00:00");
        timer.allow_overrun = true;
        assert_eq!(timer.text(t0 + Duration::from_secs(500 + 239 + 12), 0), "-00:00:12");
        timer.reset(0);
        assert!(!timer.running());
        assert_eq!(timer.text(t0, 0), "00:05:00");
    }

    #[test]
    fn counting_down_to_a_time_of_day_and_counting_up() {
        let t0 = Instant::now();
        let mut to =
            Timer { kind: Kind::CountdownTo { hour: 11, minute: 0, second: 0 }, ..Timer::new("Start".to_owned()) };
        to.start(t0);
        // At 10:58:30, an eleven o'clock countdown has a minute and a half left.
        assert_eq!(to.text(t0, 10 * 3600 + 58 * 60 + 30), "00:01:30");
        assert_eq!(to.text(t0, 11 * 3600 + 5), "00:00:00");
        to.allow_overrun = true;
        assert_eq!(to.text(t0, 11 * 3600 + 5), "-00:00:05");
        let form = TimeForm { twelve: true, ..TimeForm::default() };
        assert_eq!(to.describe(&form), "Counts down to 11:00 AM");
        assert_eq!(Timer::new("T".to_owned()).describe(&form), "Counts down from 05:00");
        assert_eq!(
            Timer { kind: Kind::Elapsed { start: 0, end: None }, ..Timer::new("U".to_owned()) }.describe(&form),
            "Counts up"
        );
        let mut up = Timer { kind: Kind::Elapsed { start: 0, end: Some(90) }, ..Timer::new("Up".to_owned()) };
        up.start(t0);
        assert_eq!(up.text(t0 + Duration::from_secs(75), 0), "00:01:15");
        assert_eq!(up.text(t0 + Duration::from_secs(200), 0), "00:01:30", "stops at its end");
    }

    #[test]
    fn time_of_day_settings_and_description_follow_the_clock_form() {
        let day = TimeForm::default();
        let twelve = TimeForm { twelve: true, pad_hour: false, ..day.clone() };
        for (text, expected) in [("11:00 PM", (23, 0, 0)), ("12:00 AM", (0, 0, 0))] {
            assert_eq!(twelve.parse_time_of_day(text, None), Some(expected));
            let (hour, minute, second) = expected;
            assert_eq!(twelve.time_of_day(hour, minute, second), text);
        }
        assert_eq!(twelve.parse_time_of_day("11:00", Some(true)), Some((23, 0, 0)));
        assert_eq!(twelve.parse_time_of_day("23:00", Some(false)), Some((23, 0, 0)));
        assert_eq!(day.parse_time_of_day("23:00:05", None), Some((23, 0, 5)));
        assert_eq!(day.parse_time_of_day("11:00", None), Some((11, 0, 0)));
        assert_eq!(day.time_of_day(23, 0, 5), "23:00:05");
        let local = TimeForm {
            marker_first: true,
            separator: ".".into(),
            am: "오전".into(),
            pm: "오후".into(),
            ..twelve.clone()
        };
        assert_eq!(local.time_of_day(23, 0, 5), "오후 11.00.05");
        assert_eq!(local.parse_time_of_day("오후 11.00.05", None), Some((23, 0, 5)));
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let timer =
                Timer { kind: Kind::CountdownTo { hour: 23, minute: 0, second: 0 }, ..Timer::new("Start".into()) };
            assert_eq!(timer.describe(&twelve), "Counts down to 11:00 PM");
            assert_eq!(timer.describe(&day), "Counts down to 23:00");
        });
    }

    #[test]
    fn a_time_of_day_countdown_holds_at_reset_and_stop_and_resumes_from_the_wall_clock() {
        let now = Instant::now();
        let mut timer =
            Timer { kind: Kind::CountdownTo { hour: 11, minute: 0, second: 0 }, ..Timer::new("Start".into()) };
        let target = 11 * 3600;
        timer.reset(target - 180);
        assert_eq!(timer.text(now, target - 120), "00:03:00");
        timer.start(now);
        assert_eq!(timer.text(now, target - 120), "00:02:00");
        timer.stop(now, target - 110);
        let later = now + Duration::from_secs(60);
        timer.stop(later, target - 50);
        assert_eq!(timer.text(later, target - 50), "00:01:50");
        timer.start(later);
        assert_eq!(timer.text(later, target - 50), "00:00:50");
        timer.allow_overrun = true;
        timer.stop(later + Duration::from_secs(60), target + 10);
        assert_eq!(timer.text(later + Duration::from_secs(120), target + 70), "-00:00:10");
    }

    #[test]
    fn clock_text_reads_back() {
        assert_eq!(parse_clock("00:05:00"), Some(300));
        assert_eq!(parse_clock("5:00"), Some(300));
        assert_eq!(parse_clock("90"), Some(90));
        assert_eq!(parse_clock("1:75"), None);
        assert_eq!(parse_clock("words"), None);
        assert_eq!(clock_text(3725), "01:02:05");
        // Saved and read back, a timer keeps its settings but not whether it was running.
        let mut timer = Timer::new("T".to_owned());
        timer.start(Instant::now());
        let again: Vec<Timer> = serde_json::from_str(&serde_json::to_string(&vec![timer.clone()]).unwrap()).unwrap();
        assert_eq!((again[0].name.as_str(), again[0].kind), ("T", timer.kind));
        assert!(!again[0].running());
    }
    #[test]
    fn a_timer_has_finished_at_its_end_running_or_stopped_there_and_not_before() {
        let now = Instant::now();
        let later = |seconds: u64| now + Duration::from_secs(seconds);
        let mut down = Timer { kind: Kind::Countdown { seconds: 10 }, ..Timer::new("Down".to_owned()) };
        assert!(!down.finished(now), "never started");
        down.start(now);
        assert!(!down.finished(later(9)));
        assert!(down.finished(later(10)) && down.running(), "at zero, still running");
        // Stopped part-way it hasn't finished; stopped at zero it has.
        down.stop(later(4), 0);
        assert!(!down.finished(later(60)), "paused at 0:06");
        down.start(later(60));
        down.stop(later(80), 0);
        assert!(down.finished(later(90)), "stopped at zero");
        down.reset(0);
        assert!(!down.finished(later(90)), "reset");
        // One that may run over, a count up with no end and a countdown to a time of day never
        // finish; a count up with an end does at it.
        let mut over = Timer { allow_overrun: true, ..down.clone() };
        over.start(now);
        assert!(!over.finished(later(60)));
        let mut up = Timer { kind: Kind::Elapsed { start: 0, end: Some(5) }, ..Timer::new("Up".to_owned()) };
        up.start(now);
        assert!(!up.finished(later(4)) && up.finished(later(5)));
        up.kind = Kind::Elapsed { start: 0, end: None };
        assert!(!up.finished(later(5000)));
        let mut to = Timer { kind: Kind::CountdownTo { hour: 11, minute: 0, second: 0 }, ..Timer::new("To".into()) };
        to.start(now);
        assert!(!to.finished(later(86_400)));
    }
}
