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
    /// For a countdown to a time of day: the days of the week it repeats on, a bit for each with
    /// Monday the lowest. None chosen is the one time today, as it always was. With some chosen it
    /// counts to the next of those times, however many hours away, and then to the one after.
    #[serde(default, skip_serializing_if = "is_no_days")]
    pub days: u8,
    /// For a countdown: how many seconds after it gets to zero it clears, being put back to its
    /// start and taken off the screens (the message that shows it comes down). `None` leaves it at
    /// zero until it is cleared. A timer that runs over never clears itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_after: Option<u32>,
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

impl Timer {
    /// A new timer, as the + adds one: a five-minute countdown named "Timer".
    pub fn new(name: String) -> Timer {
        Timer {
            id: Uuid::new_v4(),
            name,
            kind: Kind::Countdown { seconds: 5 * 60 },
            allow_overrun: false,
            days: 0,
            clear_after: None,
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

    pub fn start(&mut self, now: Instant) {
        if self.run.started.is_none() {
            self.run.started = Some(now);
        }
    }

    pub fn stop(&mut self, now: Instant, seconds_into_day: u32) {
        if self.running() {
            self.run.banked = self.counted(now);
            self.run.started = None;
            self.hold_wall_time(seconds_into_day);
        }
    }

    /// Back to the start, stopped.
    pub fn reset(&mut self, seconds_into_day: u32) {
        self.run = Run::default();
        self.hold_wall_time(seconds_into_day);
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

    /// When the displayed count next changes. A countdown to a time of day follows the wall
    /// clock, which the operator's clock already redraws.
    pub fn next_tick(&self, now: Instant) -> Option<Instant> {
        if !self.running() || self.finished(now) || matches!(self.kind, Kind::CountdownTo { .. }) {
            return None;
        }
        let fraction = self.counted(now).subsec_nanos();
        Some(now + Duration::from_nanos(u64::from(1_000_000_000 - fraction)))
    }

    /// Whether it is a countdown to a time of day that repeats on chosen days.
    pub fn repeats(&self) -> bool {
        matches!(self.kind, Kind::CountdownTo { .. }) && self.days != 0
    }

    /// For a countdown to a time of day that repeats: the seconds to its next time and the
    /// seconds since its last. `None` for any other timer.
    fn repeat_distances(&self) -> Option<(i64, i64)> {
        let Kind::CountdownTo { hour, minute, second } = self.kind else {
            return None;
        };
        let target = i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
        distances(self.days, target, i64::from(seconds_into_week()))
    }

    /// The seconds a repeating countdown holds at zero, which is as long as it clears after: none
    /// but the second it gets there, if it does not clear.
    fn hold(&self) -> i64 {
        i64::from(self.clear_after.unwrap_or(0))
    }

    /// How many whole seconds a countdown has been at zero: `None` before it gets there, while it
    /// is not running, for one that runs over and for a count up. For one that repeats on chosen
    /// days, the seconds since its last time.
    pub fn seconds_at_zero(&self, now: Instant, seconds_into_day: u32) -> Option<u64> {
        if let Some((_, since)) = self.repeat_distances() {
            return u64::try_from(since).ok();
        }
        if !self.running() || self.allow_overrun {
            return None;
        }
        match self.kind {
            Kind::Countdown { seconds } => self.counted(now).as_secs().checked_sub(u64::from(seconds)),
            Kind::CountdownTo { hour, minute, second } => {
                let target = u32::from(hour) * 3600 + u32::from(minute) * 60 + u32::from(second);
                seconds_into_day.checked_sub(target).map(u64::from)
            }
            Kind::Elapsed { .. } => None,
        }
    }

    /// True when it was told to clear after it gets to zero and has been at zero that long. One that
    /// repeats is due for a moment only, so it clears its message once, not all week.
    pub fn due_to_clear(&self, now: Instant, seconds_into_day: u32) -> bool {
        let Some(after) = self.clear_after.map(u64::from) else {
            return false;
        };
        self.seconds_at_zero(now, seconds_into_day).is_some_and(|at| at >= after && (!self.repeats() || at < after + 2))
    }

    /// The timer's value in seconds at `now`: what is left for a countdown (below zero once it
    /// has run over, if it may), or what has passed for a count up. `seconds_into_day` is the
    /// wall clock, for counting down to a time of day.
    pub fn value(&self, now: Instant, seconds_into_day: u32) -> i64 {
        let counted = i64::try_from(self.counted(now).as_secs()).unwrap_or(i64::MAX);
        let value = match self.kind {
            Kind::Countdown { seconds } => i64::from(seconds) - counted,
            Kind::CountdownTo { hour, minute, second } => {
                // On chosen days it counts to the next of them, however far away, running or not.
                if let Some((to, since)) = self.repeat_distances() {
                    // It holds at zero for the seconds it clears after (none: just the second it gets
                    // there), then goes on to the next time.
                    return if since <= self.hold() { 0 } else { to };
                }
                let target = i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
                let day = if self.running() { seconds_into_day } else { self.run.stopped_at };
                target - i64::from(day)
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
        let mut reset = self.clone();
        reset.reset(seconds_into_day);
        reset.value(Instant::now(), seconds_into_day)
    }

    /// Time left before a countdown reaches zero, if it is still approaching zero.
    pub fn countdown_remaining(&self, now: Instant, into_day: Duration) -> Option<Duration> {
        let remaining = match self.kind {
            Kind::Countdown { seconds } => Duration::from_secs(u64::from(seconds)).checked_sub(self.counted(now)),
            Kind::CountdownTo { .. } if self.days != 0 => {
                self.repeat_distances().map(|(to, _)| Duration::from_secs(u64::try_from(to).unwrap_or(0)))
            }
            Kind::CountdownTo { hour, minute, second } => {
                let target = u64::from(hour) * 3600 + u64::from(minute) * 60 + u64::from(second);
                Duration::from_secs(target).checked_sub(into_day)
            }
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
                let said = if hour == 1 || (form.twelve && hour == 13) {
                    tf("tools.timer.down_to.one", "Counts down to {time}", &[("time", &time)])
                } else {
                    tf("tools.timer.down_to", "Counts down to {time}", &[("time", &time)])
                };
                if self.days == 0 {
                    said
                } else {
                    format!("{said}{}", tf("tools.timer.on_days", " ({days})", &[("days", &day_names(self.days))]))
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

/// The seconds since Monday began on the computer's clock, for counting to a time on chosen days.
pub fn seconds_into_week() -> u32 {
    let now = crate::when::now();
    let weekday = u32::from(now.weekday().to_monday_zero_offset().unsigned_abs());
    weekday * 86_400 + crate::when::seconds_into_day(now.time())
}

const WEEK: i64 = 7 * 86_400;

fn is_no_days(days: &u8) -> bool {
    *days == 0
}

/// The days, Monday first, as the short names the cards and the tooltip give them.
pub fn day_names(days: u8) -> String {
    let names = [
        t("tools.timer.day.mon", "Mon"),
        t("tools.timer.day.tue", "Tue"),
        t("tools.timer.day.wed", "Wed"),
        t("tools.timer.day.thu", "Thu"),
        t("tools.timer.day.fri", "Fri"),
        t("tools.timer.day.sat", "Sat"),
        t("tools.timer.day.sun", "Sun"),
    ];
    names
        .iter()
        .enumerate()
        .filter(|&(bit, _)| days >> bit & 1 == 1)
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// How far on from `now` (seconds into the week, Monday's start being 0) is the next time the
/// clock reads `target` seconds into a day on one of `days`, and how far back was the last. Both
/// are zero at that second. `None` when no day is chosen.
fn distances(days: u8, target: i64, now: i64) -> Option<(i64, i64)> {
    let now = now.rem_euclid(WEEK);
    (0..7_u32)
        .filter(|&day| days >> day & 1 == 1)
        .map(|day| {
            let at = i64::from(day) * 86_400 + target;
            ((at - now).rem_euclid(WEEK), (now - at).rem_euclid(WEEK))
        })
        .fold(None, |best, (to, since)| match best {
            None => Some((to, since)),
            Some((nearest, latest)) => Some((nearest.min(to), latest.min(since))),
        })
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
        assert_eq!(timer.next_tick(start), None);
        timer.start(start);
        assert_eq!(timer.next_tick(start + Duration::from_millis(800)), Some(start + Duration::from_secs(1)));
        assert_eq!(timer.next_tick(start + Duration::from_millis(1500)), Some(start + Duration::from_secs(2)));
        assert_eq!(timer.next_tick(start + Duration::from_secs(3)), None);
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
