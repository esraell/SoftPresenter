//! Timers: counting down from a length of time, counting down to a time of day, or counting
//! up. Their settings are kept in `timers.json`; whether each is running is not kept.
//!
//! A countdown to a time of day may have days of the week ([`Days`]). On such a day it counts by
//! itself, from midnight (or from when the app is started) to its time, and stands at zero after
//! it until the day is over ([`keep_days`]). It counts within its day only, where one without days
//! counts over midnight ([`beside`]), here and on the pages. Nothing is put on a screen by it, and
//! while it is on none, nobody is woken each second for it.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use jiff::civil::{Date, DateTime, Weekday};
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

/// Days of the week, each once. Kept as their short English names (`["sun", "wed"]`); a name not
/// known is left out, so it never makes the file unreadable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Vec<String>", into = "Vec<String>")]
pub struct Days(u8);

/// The week as the commands and the file have it: each day and its English name.
const WEEK: [(Weekday, &str); 7] = [
    (Weekday::Sunday, "Sunday"),
    (Weekday::Monday, "Monday"),
    (Weekday::Tuesday, "Tuesday"),
    (Weekday::Wednesday, "Wednesday"),
    (Weekday::Thursday, "Thursday"),
    (Weekday::Friday, "Friday"),
    (Weekday::Saturday, "Saturday"),
];

impl From<Vec<String>> for Days {
    fn from(names: Vec<String>) -> Days {
        names.iter().filter_map(|name| day_named(name)).fold(Days::default(), Days::toggled_on)
    }
}

impl From<Days> for Vec<String> {
    fn from(days: Days) -> Vec<String> {
        days.names().map(|name| name[..3].to_lowercase()).collect()
    }
}

/// Whether a countdown to a time of day would never count by itself: it counts within its day, and
/// at 00:00 that has nothing before it. One without days counts when somebody starts it.
pub fn never_counts(kind: Kind, days: Days) -> bool {
    kind == Kind::CountdownTo { hour: 0, minute: 0, second: 0 } && !days.is_empty()
}

/// The day an English name stands for, or its first letters, three or more (`sun`, `Thurs`).
fn day_named(typed: &str) -> Option<Weekday> {
    let typed = typed.trim().to_lowercase();
    let fits = |name: &str| typed.len() >= 3 && name.to_lowercase().starts_with(&typed);
    WEEK.iter().find(|(_, name)| fits(name)).map(|(day, _)| *day)
}

/// A day's name in the app's language.
pub fn day_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Sunday => t("tools.day.sun", "Sunday"),
        Weekday::Monday => t("tools.day.mon", "Monday"),
        Weekday::Tuesday => t("tools.day.tue", "Tuesday"),
        Weekday::Wednesday => t("tools.day.wed", "Wednesday"),
        Weekday::Thursday => t("tools.day.thu", "Thursday"),
        Weekday::Friday => t("tools.day.fri", "Friday"),
        Weekday::Saturday => t("tools.day.sat", "Saturday"),
    }
}

impl Days {
    fn bit(day: Weekday) -> u8 {
        1 << day.to_sunday_zero_offset()
    }

    fn toggled_on(self, day: Weekday) -> Days {
        Days(self.0 | Days::bit(day))
    }

    pub fn toggled(self, day: Weekday) -> Days {
        Days(self.0 ^ Days::bit(day))
    }

    pub fn has(self, day: Weekday) -> bool {
        self.0 & Days::bit(day) != 0
    }

    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }

    /// The week in the order the app's language has it: from Sunday in English, else from Monday.
    pub fn week() -> [Weekday; 7] {
        let mut week = WEEK.map(|(day, _)| day);
        if crate::i18n::current() != crate::i18n::Language::English {
            week.rotate_left(1);
        }
        week
    }

    /// The days in the app's language, each as `name` says it ("Sunday, Wednesday").
    pub fn listed(self, name: impl Fn(Weekday) -> &'static str) -> String {
        Days::week().into_iter().filter(|day| self.has(*day)).map(name).collect::<Vec<_>>().join(", ")
    }

    /// Their English names, for the commands' replies and the file.
    fn names(self) -> impl Iterator<Item = &'static str> {
        WEEK.into_iter().filter(move |(day, _)| self.has(*day)).map(|(_, name)| name)
    }

    /// The days in English, as the commands' replies are.
    pub fn in_english(self) -> String {
        self.names().collect::<Vec<_>>().join(", ")
    }

    /// Days as a command gives them: `sunday`, `sun,wed`, `Sun Wed`.
    pub fn read(words: &[String]) -> Result<Days, String> {
        let mut days = Days::default();
        for word in words.iter().flat_map(|word| word.split([',', ' '])).filter(|word| !word.is_empty()) {
            let day = day_named(word)
                .ok_or_else(|| format!("{word} isn't a day of the week: say sunday, or several as sun,wed."))?;
            days = days.toggled_on(day);
        }
        if days.is_empty() { Err("Say which days: sunday, or several as sun,wed.".to_owned()) } else { Ok(days) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: Uuid,
    pub name: String,
    pub kind: Kind,
    /// Keep counting past the end (shown with a minus sign), rather than stopping there.
    #[serde(default)]
    pub allow_overrun: bool,
    /// The days of the week a countdown to a time of day counts by itself on; none for one that
    /// only counts when it is started, and for every other kind.
    #[serde(default, skip_serializing_if = "Days::is_empty")]
    pub days: Days,
    /// What shows this countdown on the screens is taken off after it reaches zero ([`AtZero`]).
    /// It does nothing for a count up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clear_after_zero: bool,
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
    /// Started by the clock on one of its days ([`keep_days`]), and by nobody since.
    by_clock: bool,
    /// The day the clock last looked at a countdown with days.
    day: Option<Date>,
    /// Stopped or reset by somebody on that day: the clock leaves it so until the day is over.
    held: bool,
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

/// The same for a countdown with days of the week, which counts within its day: down to its time,
/// then at zero until midnight. By [`beside`] one for Sunday would count to Monday on Sunday night.
fn within_its_day(target: Duration, into_day: Duration) -> Beside {
    match into_day.checked_sub(target) {
        Some(since) => Beside::After { since, stands: DAY.saturating_sub(into_day) },
        None => Beside::Before(target.saturating_sub(into_day)),
    }
}

fn clock_beside(target: Duration, into_day: Duration, has_days: bool) -> Beside {
    if has_days { within_its_day(target, into_day) } else { beside(target, into_day) }
}

/// How many milliseconds are left of a running countdown to a time of day, or, below zero, how long
/// ago its time came: for the outputs, which have only what the pages are sent.
pub fn ms_left(target: Duration, into_day: Duration, has_days: bool) -> i64 {
    let ms = |time: Duration| i64::try_from(time.as_millis()).unwrap_or(i64::MAX);
    match clock_beside(target, into_day, has_days) {
        Beside::Before(left) => ms(left),
        Beside::After { since, .. } => -ms(since),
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
            days: Days::default(),
            clear_after_zero: false,
            run: Run::default(),
        }
    }

    pub fn running(&self) -> bool {
        self.run.started.is_some()
    }

    /// Whether it runs because it is one of its days, and nobody started it. Such a one is shown
    /// only where it is asked for by name, and wakes nobody while it isn't shown.
    pub fn by_clock(&self) -> bool {
        self.running() && self.run.by_clock
    }

    /// Whether what shows it leaves the screens after it reaches zero.
    pub fn clears(&self) -> bool {
        self.clear_after_zero && self.is_countdown()
    }

    pub fn is_countdown(&self) -> bool {
        !matches!(self.kind, Kind::Elapsed { .. })
    }

    /// The time counted at `now`.
    fn counted(&self, now: Instant) -> Duration {
        self.run.banked + self.run.started.map_or(Duration::ZERO, |started| now.saturating_duration_since(started))
    }

    /// Starts it (said to readers as `timer.started`, whoever started it). One the clock started
    /// runs on, as started by whoever does this.
    pub fn start(&mut self, now: Instant) {
        self.run.by_clock = false;
        if self.run.started.is_none() {
            self.run.started = Some(now);
            self.say("timer.started");
        }
    }

    pub fn stop(&mut self, now: Instant, seconds_into_day: u32) {
        if self.running() {
            self.run.banked = self.counted(now);
            self.run.started = None;
            (self.run.by_clock, self.run.held) = (false, true);
            self.hold_wall_time(seconds_into_day);
            self.say("timer.stopped");
        }
    }

    /// Back to the start, stopped (said as `timer.reset` when it had counted anything).
    pub fn reset(&mut self, seconds_into_day: u32) {
        let counted = self.running() || !self.run.banked.is_zero();
        self.run = Run { day: self.run.day, held: true, ..Run::default() };
        self.hold_wall_time(seconds_into_day);
        if counted {
            self.say("timer.reset");
        }
    }

    /// Takes a new kind or length, as the timer's settings in the window give it (and `timer
    /// set`): with the same kind it keeps running, or keeps what it has counted (a countdown given
    /// a new length goes on from where it is); another kind, or another time of day for a
    /// countdown to one while it is stopped, starts it again from the beginning, stopped. Returns
    /// whether it started again. A countdown to a time of day that has days counts by itself
    /// again from then on, on its day; another kind has none.
    pub fn set_kind(&mut self, kind: Kind, seconds_into_day: u32) -> bool {
        let reset = std::mem::discriminant(&kind) != std::mem::discriminant(&self.kind)
            || (kind != self.kind && matches!(kind, Kind::CountdownTo { .. }) && !self.running());
        let changed = kind != self.kind;
        self.kind = kind;
        if reset {
            self.reset(seconds_into_day);
        }
        if changed {
            self.run.held = false;
        }
        if !matches!(kind, Kind::CountdownTo { .. }) {
            self.days = Days::default();
        }
        reset
    }

    /// Takes the days a countdown to a time of day counts by itself on (another kind has none). One
    /// running because of its days stops when none is left; one somebody started runs on.
    pub fn set_days(&mut self, days: Days, seconds_into_day: u32) {
        let days = if matches!(self.kind, Kind::CountdownTo { .. }) { days } else { Days::default() };
        if days == self.days {
            return;
        }
        self.days = days;
        if days.is_empty() && self.run.by_clock {
            self.reset(seconds_into_day);
        }
        self.run.held = false;
    }

    /// What the clock does with a countdown that has days, at `now`, which is `at` on the
    /// computer's clock (see [`keep_days`]).
    fn keep_day(&mut self, now: Instant, at: DateTime) {
        let Kind::CountdownTo { hour, minute, second } = self.kind else { return };
        if self.days.is_empty() {
            return;
        }
        let target = u32::from(hour) * 3600 + u32::from(minute) * 60 + u32::from(second);
        let today = at.date();
        if self.run.day != Some(today) {
            // One of its days is over (or the clock was set to another date), whoever started it.
            if self.running() && self.run.day.is_some_and(|before| self.days.has(before.weekday())) {
                self.rest(target);
            }
            (self.run.day, self.run.held) = (Some(today), false);
        }
        let its_day = self.days.has(today.weekday());
        if self.run.by_clock && !its_day {
            self.rest(target);
        }
        if self.running() || self.run.held {
            return;
        }
        if its_day && crate::when::seconds_into_day(at.time()) < target {
            self.run = Run { started: Some(now), by_clock: true, day: self.run.day, ..Run::default() };
            self.say_by_clock("timer.started");
        } else if self.run.stopped_at != target {
            // Its time has passed, or it is another day: nothing is left to count.
            self.run.stopped_at = target;
        }
    }

    /// Stopped by the clock, with nothing left (`target`: its time, in seconds into the day).
    fn rest(&mut self, target: u32) {
        self.run = Run { stopped_at: target, day: self.run.day, ..Run::default() };
        self.say_by_clock("timer.stopped");
    }

    fn say_by_clock(&self, event: &str) {
        let data = serde_json::json!({"id": self.id.to_string(), "name": self.name});
        crate::showstate::emit_by(event, data, &crate::showstate::Who::Clock);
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

    /// Where the clock stands beside the time of day it counts down to, if it does.
    fn beside(&self, into_day: Duration) -> Option<Beside> {
        Some(clock_beside(self.time_of_day()?, into_day, !self.days.is_empty()))
    }

    /// When a running countdown to a time of day that stands at zero, or runs over, counts again:
    /// to the next time that time comes ([`beside`]), or, with days, at midnight.
    pub fn counts_again(&self, now: Instant, into_day: Duration) -> Option<Instant> {
        match self.beside(into_day).filter(|_| self.running())? {
            Beside::After { stands, .. } => Some(now + stands + crate::clock::LATE),
            Beside::Before(_) => None,
        }
    }

    /// When the displayed count next changes. A countdown to a time of day follows the wall
    /// clock (`into_day`: how long the day has lasted): it changes as each of its seconds
    /// begins, and while it stands at zero not until it counts again ([`Self::counts_again`]).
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
                match self.beside(Duration::from_secs(u64::from(day))) {
                    Some(Beside::Before(left)) => whole_seconds(left),
                    Some(Beside::After { since, .. }) => -whole_seconds(since),
                    None => 0,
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
            Kind::CountdownTo { .. } => match self.beside(into_day)? {
                Beside::Before(left) => Some(left),
                Beside::After { .. } => None,
            },
            Kind::Elapsed { .. } => None,
        };
        remaining.filter(|time| !time.is_zero())
    }

    /// What the timer counts, in words, as the tooltip on its card says it: "Counts down from
    /// 30:00", "Counts down to 11:00 AM", "Counts up"; and its days, if it has any: "Counts down to
    /// 11:00 AM (Sunday, Wednesday)".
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
                if self.days.is_empty() { said } else { format!("{said} ({})", self.days.listed(day_name)) }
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

/// How long a countdown that clears after zero stands at 00:00 before what shows it leaves.
const STANDS_AT_ZERO: Duration = Duration::from_secs(1);

/// The countdowns that clear after zero, as the loop has seen them count: what tells something
/// shown while one was counting, which leaves once it has reached zero, from what somebody put up
/// after that, which stays.
#[derive(Debug, Default)]
pub struct AtZero(HashMap<Uuid, Count>);

#[derive(Clone, Copy, Debug)]
struct Count {
    /// When it was last seen counting, with time left, and what it counted then.
    counting: Instant,
    set_to: (Kind, Days),
    /// When it was first seen with none left after that.
    zero: Option<Instant>,
}

impl AtZero {
    /// Looks at the timers, on every pass of the loop. One that starts to count again, or is
    /// given more time, is on its way to zero anew; one never seen counting reaches no zero, nor
    /// does one with nothing left only because somebody set it to another time (its time stepped
    /// through an hour that has passed).
    pub fn look(&mut self, timers: &[Timer], now: Instant, seconds_into_day: u32) {
        self.0.retain(|id, _| timers.iter().any(|timer| timer.id == *id && timer.clears()));
        for timer in timers.iter().filter(|timer| timer.clears()) {
            let set_to = (timer.kind, timer.days);
            if timer.value(now, seconds_into_day) <= 0 {
                match self.0.get_mut(&timer.id) {
                    Some(count) if count.set_to == set_to => {
                        count.zero.get_or_insert(now);
                    }
                    Some(_) => {
                        self.0.remove(&timer.id);
                    }
                    None => {}
                }
            } else if timer.running() {
                self.0.insert(timer.id, Count { counting: now, set_to, zero: None });
            } else {
                self.0.remove(&timer.id);
            }
        }
    }

    /// When something that shows this timer, up `since` then, leaves the screens; `None` while the
    /// timer counts, and for what somebody put up after it reached zero.
    pub fn leaves(&self, timer: Uuid, since: Instant) -> Option<Instant> {
        let count = self.0.get(&timer).filter(|count| since <= count.counting)?;
        Some(count.zero? + STANDS_AT_ZERO)
    }
}

/// The slide on screen, since when somebody has it up, and the timers whose boxes have left it
/// after their zero. Another slide, or this one put up again, starts without any.
#[derive(Clone, Debug)]
pub struct SlideUp {
    pub slide: Uuid,
    pub since: Instant,
    pub gone: HashMap<Uuid, Gone>,
}

/// A countdown whose box has left the slide.
#[derive(Clone, Copy, Debug)]
pub struct Gone {
    /// The last look at which it had nothing left to count, and what it counted then.
    pub at: Instant,
    pub kind: Kind,
}

impl Gone {
    /// Whether the box comes back, looked at on every pass of the loop: the countdown counts again
    /// because somebody started it, or gave it a time still to come. Not one that counts again by
    /// itself, to the next day's time or because the computer's clock was set back, nor for what was done to
    /// it while it had nothing left: that is forgotten here.
    pub fn comes_back(&mut self, timer: &Timer, now: Instant, seconds_into_day: u32) -> bool {
        if timer.is_countdown() && timer.value(now, seconds_into_day) <= 0 {
            *self = Gone { at: now, kind: timer.kind };
            return false;
        }
        let started = timer.run.started.is_some_and(|started| started > self.at) && !timer.by_clock();
        timer.running() && (timer.kind != self.kind || started)
    }
}

/// Has each countdown with days do what the clock says: on one of its days it counts by itself, if
/// its time hasn't passed and nobody stopped or reset it that day; when the day is over it stops,
/// with nothing left. Done on every pass of the loop, and only looks where nothing is to change.
/// It goes by the date and the time alone (`clock`, asked only when a timer has days), so a
/// computer that slept, a clock set anew and daylight saving are right at the next pass.
pub fn keep_days(timers: &mut [Timer], now: Instant, clock: impl FnOnce() -> DateTime) {
    if timers.iter().any(|timer| !timer.days.is_empty()) {
        let at = clock();
        for timer in timers {
            timer.keep_day(now, at);
        }
    }
}

/// When the loop is woken next for the timers: when the time shown by a running one changes, but
/// for one that counts because it is its day only while something up shows it (`up`), for it runs
/// for hours; and, with any that have days, to look at the date ([`keep_days`]): at midnight, but
/// within the hour, for a wait begun before the computer slept isn't over when the night is.
pub fn next_wake(timers: &[Timer], up: &HashSet<Uuid>, now: Instant, into_day: Duration) -> Option<Instant> {
    let tick = next_change(timers.iter().filter(|timer| !timer.by_clock() || up.contains(&timer.id)), now, into_day);
    let midnight = DAY.saturating_sub(into_day) + crate::clock::LATE;
    let look = timers.iter().any(|timer| !timer.days.is_empty()).then(|| now + midnight.min(HOUR));
    tick.into_iter().chain(look).min()
}

/// When the time shown by any of the running timers next changes: the one moment everything that
/// shows them (the top bar, the Timers tab, the loop for the rest) is drawn again at. `None` when
/// none runs, or those that do stand still.
pub fn next_change<'a>(
    timers: impl IntoIterator<Item = &'a Timer>,
    now: Instant,
    into_day: Duration,
) -> Option<Instant> {
    timers.into_iter().filter_map(|timer| timer.next_tick(now, into_day)).min()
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

    fn clock(hour: u32, minute: u32, second: u32) -> u32 {
        hour * 3600 + minute * 60 + second
    }

    /// What a countdown to a time of day shows at a time on the wall, running, stopped then and
    /// set back then, for a target in the morning, by day, in the evening and at night, before and
    /// after midnight. The phone page's check (`remotetest.js`) has most of the same rows.
    #[test]
    fn a_countdown_to_a_time_of_day_counts_over_midnight_and_stands_at_zero_after_it() {
        let now = Instant::now();
        for (target, time, over) in [
            ((0, 0, 0), clock(23, 0, 0), "01:00:00"),
            ((0, 0, 0), clock(23, 59, 59), "00:00:01"),
            ((0, 0, 0), clock(0, 0, 0), "00:00:00"),
            ((0, 0, 0), clock(0, 0, 5), "-00:00:05"),
            ((0, 0, 0), clock(5, 59, 59), "-05:59:59"),
            ((0, 0, 0), clock(6, 0, 0), "18:00:00"),
            ((23, 59, 59), clock(0, 0, 5), "-00:00:06"),
            ((23, 59, 59), clock(8, 0, 0), "15:59:59"),
            ((0, 30, 0), clock(23, 45, 0), "00:45:00"),
            ((11, 0, 0), clock(10, 30, 0), "00:30:00"),
            ((11, 0, 0), clock(11, 0, 0), "00:00:00"),
            ((11, 0, 0), clock(11, 20, 0), "-00:20:00"),
            ((11, 0, 0), clock(20, 0, 0), "-09:00:00"),
            ((11, 0, 0), clock(22, 59, 59), "-11:59:59"),
            ((11, 0, 0), clock(23, 0, 0), "12:00:00"),
            ((11, 0, 0), clock(23, 30, 0), "11:30:00"),
            ((11, 0, 0), clock(0, 0, 0), "11:00:00"),
            ((9, 0, 0), clock(22, 0, 0), "11:00:00"),
            ((19, 0, 0), clock(6, 30, 0), "12:30:00"),
            ((19, 0, 0), clock(0, 30, 0), "-05:30:00"),
            ((19, 0, 0), clock(1, 0, 0), "18:00:00"),
            // Where the two lengths meet: 6:00 AM is by day, 6:00 PM is in the evening.
            ((6, 0, 0), clock(17, 59, 59), "-11:59:59"),
            ((6, 0, 0), clock(18, 0, 0), "12:00:00"),
            ((5, 59, 59), clock(11, 59, 58), "-05:59:59"),
            ((5, 59, 59), clock(11, 59, 59), "18:00:00"),
            ((17, 59, 59), clock(5, 59, 58), "-11:59:59"),
            ((17, 59, 59), clock(5, 59, 59), "12:00:00"),
            ((18, 0, 0), clock(23, 59, 59), "-05:59:59"),
            ((18, 0, 0), clock(0, 0, 0), "18:00:00"),
        ] {
            let mut timer = to(target.0, target.1, target.2);
            timer.allow_overrun = true;
            let stands = if over.starts_with('-') { "00:00:00" } else { over };
            let said = format!("to {target:?} at {}", clock_text(i64::from(time)));
            timer.start(now);
            assert_eq!(timer.text(now, time), over, "{said}, which may run over");
            assert_eq!(timer.start_value(time), timer.value(now, time), "{said}, at rest");
            timer.allow_overrun = false;
            assert_eq!(timer.text(now, time), stands, "{said}");
            let left = timer.countdown_remaining(now, Duration::from_secs(u64::from(time)));
            let counts = u64::try_from(timer.value(now, time)).ok().filter(|left| *left > 0);
            assert_eq!(left, counts.map(Duration::from_secs), "{said}, what is left");
            // Stopped it holds that, whatever the clock says later; going on, it is the clock's.
            timer.stop(now, time);
            assert_eq!(timer.text(now, clock(3, 0, 0)), stands, "{said}, stopped");
            timer.start(now);
            assert_eq!(timer.text(now, time), stands, "{said}, going on");
            timer.reset(time);
            assert_eq!((timer.text(now, clock(3, 0, 0)).as_str(), timer.running()), (stands, false), "{said}, reset");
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
        assert_eq!(eleven.text(now, clock(10, 30, 0)), "00:30:00");
        assert_eq!(eleven.text(now, clock(10, 31, 0)), "00:29:00", "the clock put on by a minute");
        assert_eq!(eleven.text(now, clock(10, 29, 0)), "00:31:00", "and back by one");
        assert_eq!(started(to(0, 0, 0)).text(now, clock(23, 59, 0)), "00:01:00", "put back over midnight");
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

    /// One with days counts within its day: at zero from its time to midnight however early or late
    /// that time is, where one without goes on to the next day's after 12 or 6 hours.
    #[test]
    fn one_with_days_counts_within_its_day_and_one_without_over_midnight() {
        let now = Instant::now();
        let sundays = Days::read(&["sunday".to_owned()]).unwrap();
        for (target, time, with_days, without) in [
            ((10, 0, 0), clock(0, 0, 0), "10:00:00", "10:00:00"),
            ((10, 0, 0), clock(9, 59, 59), "00:00:01", "00:00:01"),
            ((10, 0, 0), clock(10, 0, 0), "00:00:00", "00:00:00"),
            ((10, 0, 0), clock(10, 0, 5), "-00:00:05", "-00:00:05"),
            ((10, 0, 0), clock(22, 0, 0), "-12:00:00", "12:00:00"),
            ((10, 0, 0), clock(23, 59, 59), "-13:59:59", "10:00:01"),
            ((19, 0, 0), clock(0, 0, 0), "19:00:00", "-05:00:00"),
            ((19, 0, 0), clock(0, 59, 59), "18:00:01", "-05:59:59"),
            ((19, 0, 0), clock(1, 0, 0), "18:00:00", "18:00:00"),
            ((0, 10, 0), clock(6, 10, 0), "-06:00:00", "18:00:00"),
        ] {
            for (days, over) in [(sundays, with_days), (Days::default(), without)] {
                let mut timer = Timer { days, allow_overrun: true, ..to(target.0, target.1, target.2) };
                let said = format!("to {target:?} at {}, with days: {}", clock_text(i64::from(time)), !days.is_empty());
                timer.start(now);
                assert_eq!(timer.text(now, time), over, "{said}, which may run over");
                assert_eq!(timer.start_value(time), timer.value(now, time), "{said}, at rest");
                let into_day = Duration::from_secs(u64::from(time));
                let ms = ms_left(timer.time_of_day().unwrap(), into_day, !days.is_empty());
                assert_eq!(ms, timer.value(now, time) * 1000, "{said}, for the outputs");
                timer.allow_overrun = false;
                let shown = if over.starts_with('-') { "00:00:00" } else { over };
                assert_eq!(timer.text(now, time), shown, "{said}");
                let left = u64::try_from(timer.value(now, time)).ok().filter(|left| *left > 0);
                assert_eq!(timer.countdown_remaining(now, into_day), left.map(Duration::from_secs), "{said}, left");
                timer.stop(now, time);
                assert_eq!(timer.text(now, clock(3, 0, 0)), shown, "{said}, stopped");
            }
        }
        // At zero nothing changes until it counts again: at midnight, or 12 hours after its time.
        let eleven = Duration::from_secs(11 * 3600);
        for (days, hours) in [(sundays, 13), (Days::default(), 11)] {
            let mut timer = Timer { days, ..to(10, 0, 0) };
            timer.start(now);
            let again = Some(now + HOUR * hours + crate::clock::LATE);
            assert_eq!((timer.counts_again(now, eleven), timer.next_tick(now, eleven)), (again, again));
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

    // Countdowns with days, on a given clock. 20 December 2026 is a Sunday.

    fn at(day: i8, hour: i8, minute: i8, second: i8) -> DateTime {
        jiff::civil::date(2026, 12, day).at(hour, minute, second, 0)
    }

    /// A countdown to 10:00 on `days`, not looked at by the clock yet.
    fn weekly(days: &str) -> Timer {
        let kind = Kind::CountdownTo { hour: 10, minute: 0, second: 0 };
        Timer { kind, days: Days::read(&[days.to_owned()]).unwrap(), ..Timer::new("Service".to_owned()) }
    }

    /// What the clock makes of it at `at`: whether it runs, and what it shows.
    fn looked(timer: &mut Timer, at: DateTime) -> (bool, String) {
        let now = Instant::now();
        keep_days(std::slice::from_mut(timer), now, || at);
        (timer.running(), timer.text(now, crate::when::seconds_into_day(at.time())))
    }

    fn shows(runs: bool, text: &str) -> (bool, String) {
        (runs, text.to_owned())
    }

    #[test]
    fn a_countdown_with_days_counts_by_itself_on_its_day() {
        let mut timer = weekly("sunday");
        assert_eq!(looked(&mut timer, at(19, 23, 59, 59)), shows(false, "00:00:00"), "Saturday");
        assert_eq!(looked(&mut timer, at(20, 0, 0, 0)), shows(true, "10:00:00"), "midnight");
        assert!(timer.by_clock());
        assert_eq!(looked(&mut timer, at(20, 9, 59, 59)), shows(true, "00:00:01"));
    }

    /// A second after its time it stands at zero, never at the time left until next week.
    #[test]
    fn after_its_time_it_stands_at_zero_until_the_day_is_over() {
        let mut timer = weekly("sunday");
        looked(&mut timer, at(20, 9, 0, 0));
        for late in [at(20, 10, 0, 0), at(20, 10, 0, 1), at(20, 23, 59, 59)] {
            assert_eq!(looked(&mut timer, late), shows(true, "00:00:00"), "{late}");
        }
        assert_eq!(looked(&mut timer, at(21, 0, 0, 0)), shows(false, "00:00:00"), "Monday");
        assert_eq!(looked(&mut timer, at(27, 9, 30, 0)), shows(true, "00:30:00"), "the next Sunday");
    }

    #[test]
    fn one_that_may_run_over_runs_over_until_its_day_is_over() {
        let mut timer = Timer { allow_overrun: true, ..weekly("sunday") };
        looked(&mut timer, at(20, 9, 0, 0));
        assert_eq!(looked(&mut timer, at(20, 10, 0, 12)), shows(true, "-00:00:12"));
        assert_eq!(looked(&mut timer, at(21, 0, 0, 0)), shows(false, "00:00:00"));
    }

    #[test]
    fn the_app_opened_after_its_time_leaves_it_at_zero_until_the_next_day_of_two() {
        let mut timer = weekly("sun,wed");
        assert_eq!(looked(&mut timer, at(20, 10, 0, 1)), shows(false, "00:00:00"));
        assert_eq!(looked(&mut timer, at(22, 9, 0, 0)), shows(false, "00:00:00"), "Tuesday");
        assert_eq!(looked(&mut timer, at(23, 9, 0, 0)), shows(true, "01:00:00"), "Wednesday");
    }

    /// Two chosen days one after the other: the first ends at midnight and the second begins.
    #[test]
    fn two_days_in_a_row_each_count_for_themselves() {
        let mut timer = weekly("sat,sun");
        looked(&mut timer, at(19, 9, 0, 0));
        assert_eq!(looked(&mut timer, at(20, 0, 0, 1)), shows(true, "09:59:59"));
        assert!(timer.by_clock());
    }

    /// The computer slept from Sunday morning to Sunday a week later, or to its Monday.
    #[test]
    fn a_computer_that_slept_is_right_at_the_next_look() {
        for (woke, expected) in [
            (at(20, 9, 45, 0), shows(true, "00:15:00")),
            (at(20, 11, 0, 0), shows(true, "00:00:00")),
            (at(21, 9, 0, 0), shows(false, "00:00:00")),
            (at(27, 9, 0, 0), shows(true, "01:00:00")),
        ] {
            let mut timer = weekly("sunday");
            looked(&mut timer, at(20, 8, 0, 0));
            assert_eq!(looked(&mut timer, woke), expected, "{woke}");
        }
    }

    #[test]
    fn a_clock_set_anew_is_followed() {
        // Set back past its time, running or not started because it had passed.
        for first in [at(20, 9, 0, 0), at(20, 11, 0, 0)] {
            let mut timer = weekly("sunday");
            looked(&mut timer, first);
            looked(&mut timer, at(20, 11, 0, 0));
            assert_eq!(looked(&mut timer, at(20, 8, 0, 0)), shows(true, "02:00:00"), "{first}");
        }
        // Set to another date.
        let mut timer = weekly("sunday");
        looked(&mut timer, at(20, 9, 0, 0));
        assert_eq!(looked(&mut timer, at(18, 9, 0, 0)), shows(false, "00:00:00"));
    }

    /// Where summer time begins the clock goes from 1:59 to 3:00, and it still reaches zero at 10:00.
    #[test]
    fn it_reaches_zero_at_its_time_when_the_clocks_change() {
        let sunday = |hour, minute, second| jiff::civil::date(2027, 3, 14).at(hour, minute, second, 0);
        let mut timer = weekly("sunday");
        looked(&mut timer, sunday(1, 59, 59));
        assert_eq!(looked(&mut timer, sunday(3, 0, 0)), shows(true, "07:00:00"));
        assert_eq!(looked(&mut timer, sunday(9, 59, 59)), shows(true, "00:00:01"));
        assert_eq!(looked(&mut timer, sunday(10, 0, 0)), shows(true, "00:00:00"));
    }

    #[test]
    fn stopped_or_reset_on_its_day_it_stays_so_until_its_next_day() {
        let nine = 9 * 3600;
        for reset in [false, true] {
            let mut timer = weekly("sunday");
            looked(&mut timer, at(20, 9, 0, 0));
            if reset {
                timer.reset(nine)
            } else {
                timer.stop(Instant::now(), nine)
            }
            assert_eq!(looked(&mut timer, at(20, 9, 30, 0)), shows(false, "01:00:00"), "reset: {reset}");
            assert_eq!(looked(&mut timer, at(27, 9, 30, 0)), shows(true, "00:30:00"), "reset: {reset}");
        }
    }

    #[test]
    fn one_somebody_started_on_another_day_counts_on_and_ends_with_its_day() {
        let mut timer = weekly("sunday");
        looked(&mut timer, at(19, 9, 0, 0));
        timer.start(Instant::now());
        assert_eq!(looked(&mut timer, at(19, 9, 0, 1)), shows(true, "00:59:59"), "to 10:00 that day");
        assert_eq!(looked(&mut timer, at(20, 9, 0, 0)), shows(true, "01:00:00"));
        assert!(!timer.by_clock(), "somebody started it");
        assert_eq!(looked(&mut timer, at(21, 9, 0, 0)), shows(false, "00:00:00"));
    }

    #[test]
    fn new_days_and_times_are_followed_at_once() {
        let nine = 9 * 3600;
        let days = |days: &str| Days::read(&[days.to_owned()]).unwrap();
        let mut timer = Timer { days: Days::default(), ..weekly("sunday") };
        looked(&mut timer, at(20, 9, 0, 0));
        assert!(!timer.running(), "no days");
        timer.set_days(days("sunday"), nine);
        assert_eq!(looked(&mut timer, at(20, 9, 0, 0)), shows(true, "01:00:00"));
        timer.set_kind(Kind::CountdownTo { hour: 11, minute: 0, second: 0 }, nine);
        assert_eq!(looked(&mut timer, at(20, 9, 0, 0)), shows(true, "02:00:00"));
        timer.set_days(days("monday"), nine);
        assert_eq!(looked(&mut timer, at(20, 9, 0, 0)), shows(false, "00:00:00"), "not its day any more");
        timer.set_days(days("sunday"), nine);
        looked(&mut timer, at(20, 9, 0, 0));
        timer.set_days(Days::default(), nine);
        assert_eq!(looked(&mut timer, at(20, 9, 0, 0)), shows(false, "02:00:00"), "as Reset leaves it");
        timer.set_days(days("sunday"), nine);
        timer.set_kind(Kind::Countdown { seconds: 60 }, nine);
        assert!(timer.days.is_empty(), "only a time of day has days");
    }

    // Clear after zero.

    /// What shows a countdown leaves a second after its zero, if it was up while it counted; what
    /// is put up later stays, until the countdown has counted to zero once more.
    #[test]
    fn what_showed_a_countdown_leaves_a_second_after_zero_and_once_only() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut timer = Timer::new("Break".to_owned());
        (timer.kind, timer.clear_after_zero) = (Kind::Countdown { seconds: 5 }, true);
        timer.start(start);
        let id = timer.id;
        let (mut timers, mut zero) = ([timer], AtZero::default());
        zero.look(&timers, at(4900), 0);
        assert_eq!(zero.leaves(id, start), None, "still counting");
        zero.look(&timers, at(5000), 0);
        assert_eq!(zero.leaves(id, start), Some(at(6000)));
        zero.look(&timers, at(5500), 0);
        assert_eq!(zero.leaves(id, start), Some(at(6000)), "its zero stays where it was");
        assert_eq!(zero.leaves(id, at(7000)), None, "shown again after zero");
        // Started again from the beginning, it takes that off at its next zero.
        timers[0].reset(0);
        zero.look(&timers, at(8000), 0);
        timers[0].start(at(8000));
        zero.look(&timers, at(8000), 0);
        assert_eq!(zero.leaves(id, at(7000)), None);
        zero.look(&timers, at(13_000), 0);
        assert_eq!(zero.leaves(id, at(7000)), Some(at(14_000)));
    }

    #[test]
    fn one_that_wasnt_seen_counting_or_isnt_set_so_takes_nothing_off() {
        let start = Instant::now();
        let later = start + Duration::from_secs(9);
        let kind = Kind::Countdown { seconds: 5 };
        let clears = Timer { kind, clear_after_zero: true, ..Timer::new("Break".to_owned()) };
        let up = Kind::Elapsed { start: 0, end: Some(5) };
        for (mut timer, seen, why) in [
            (Timer { clear_after_zero: false, ..clears.clone() }, true, "off, as at first"),
            (Timer { kind: up, ..clears.clone() }, true, "a count up"),
            (clears.clone(), false, "at zero before the setting was put on"),
        ] {
            timer.start(start);
            let mut zero = AtZero::default();
            if seen {
                zero.look(std::slice::from_ref(&timer), start, 0);
            }
            zero.look(std::slice::from_ref(&timer), later, 0);
            assert_eq!(zero.leaves(timer.id, start), None, "{why}");
        }
        // Stopped with time left, it reaches no zero.
        let mut timer = clears;
        timer.start(start);
        let mut zero = AtZero::default();
        zero.look(std::slice::from_ref(&timer), start, 0);
        timer.stop(start + Duration::from_secs(1), 0);
        zero.look(std::slice::from_ref(&timer), later, 0);
        assert_eq!(zero.leaves(timer.id, start), None, "stopped");
    }

    /// The time stepped through an hour that has passed, on its way to a later one, and days taken
    /// off a countdown that counts by itself, are no zero.
    #[test]
    fn a_time_set_by_hand_to_one_that_has_passed_is_no_zero() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let nine = 9 * 3600;
        let mut timers = [Timer { clear_after_zero: true, days: Days::default(), ..weekly("sunday") }];
        timers[0].start(start);
        let mut zero = AtZero::default();
        zero.look(&timers, start, nine);
        timers[0].set_kind(Kind::CountdownTo { hour: 8, minute: 0, second: 0 }, nine);
        for seconds in [1, 5] {
            zero.look(&timers, at(seconds), nine);
            assert_eq!(zero.leaves(timers[0].id, start), None, "{seconds}");
        }
        // Set to a later time, it counts to that one's zero.
        timers[0].set_kind(Kind::CountdownTo { hour: 9, minute: 1, second: 0 }, nine);
        zero.look(&timers, at(6), nine);
        zero.look(&timers, at(66), nine + 60);
        assert_eq!(zero.leaves(timers[0].id, start), Some(at(67)));

        let mut timers = [Timer { clear_after_zero: true, ..weekly("sunday") }];
        let mut zero = AtZero::default();
        for days in ["sunday", "monday"] {
            timers[0].set_days(Days::read(&[days.to_owned()]).unwrap(), nine);
            keep_days(&mut timers, start, || self::at(20, 9, 0, 0));
            zero.look(&timers, start, nine);
        }
        assert!(!timers[0].running());
        assert_eq!(zero.leaves(timers[0].id, start), None);
    }

    #[test]
    fn a_countdown_to_midnight_has_nothing_to_count_on_its_days() {
        let at = |hour, minute| Kind::CountdownTo { hour, minute, second: 0 };
        let days = weekly("sunday").days;
        assert!(never_counts(at(0, 0), days));
        assert!(!never_counts(at(0, 0), Days::default()), "started by hand");
        assert!(!never_counts(at(0, 1), days));
    }

    /// A computer that slept past the time of a countdown to a time of day, and one with days that
    /// slept past its whole day: what showed it leaves at the first look.
    #[test]
    fn a_zero_slept_through_counts() {
        for woke in [at(20, 10, 30, 0), at(21, 9, 0, 0)] {
            let start = Instant::now();
            let later = start + Duration::from_secs(60);
            let mut timers = [Timer { clear_after_zero: true, ..weekly("sunday") }];
            let mut zero = AtZero::default();
            for (now, clock) in [(start, at(20, 9, 0, 0)), (later, woke)] {
                keep_days(&mut timers, now, || clock);
                zero.look(&timers, now, crate::when::seconds_into_day(clock.time()));
            }
            assert_eq!(zero.leaves(timers[0].id, start), Some(later + STANDS_AT_ZERO), "{woke}");
        }
    }

    /// Saved only where it is on, and read as off from a file without it.
    #[test]
    fn clear_after_zero_is_off_unless_it_is_put_on() {
        let mut saved = serde_json::to_value(Timer::new("T".to_owned())).unwrap();
        assert!(saved.get("clear_after_zero").is_none(), "{saved}");
        assert!(!serde_json::from_value::<Timer>(saved.clone()).unwrap().clear_after_zero);
        saved["clear_after_zero"] = serde_json::json!(true);
        let timer: Timer = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(serde_json::to_value(&timer).unwrap(), saved);
    }

    /// Hours of counting on no screen wake the app once an hour and at midnight, not each second.
    #[test]
    fn one_nobody_shows_wakes_the_app_only_to_look_at_the_date() {
        let now = Instant::now();
        let mut timer = weekly("sunday");
        keep_days(std::slice::from_mut(&mut timer), now, || at(20, 9, 0, 0));
        let (id, nine) = (timer.id, Duration::from_secs(9 * 3600));
        let wait = |timers: &[Timer], up: &[Uuid], into_day| {
            next_wake(timers, &up.iter().copied().collect(), now, into_day).map(|at| at - now)
        };
        let timers = [timer];
        assert_eq!(wait(&timers, &[], nine), Some(Duration::from_secs(3600)));
        assert_eq!(wait(&timers, &[id], nine), Some(Duration::from_secs(1) + crate::clock::LATE), "shown");
        let midnight = wait(&timers, &[], Duration::from_secs(24 * 3600 - 60)).unwrap();
        assert_eq!(midnight, Duration::from_secs(60) + crate::clock::LATE);
        // With no days in any, as ever: nothing unless one runs.
        assert_eq!(wait(&[Timer::new("T".to_owned())], &[], nine), None);
    }

    /// A timer without days is saved as 1.1 saves it. One with days is read by an older version,
    /// which knows no such field, as a countdown to a time of day; and days not known here do no harm.
    #[test]
    fn days_are_saved_so_that_an_older_version_reads_the_file() {
        /// A timer as 1.0 to 1.1 read it.
        #[derive(Deserialize)]
        struct Older {
            name: String,
            kind: Kind,
        }
        let plain = serde_json::to_value(Timer::new("T".to_owned())).unwrap();
        assert!(plain.get("days").is_none(), "{plain}");
        let timer = weekly("wed,sun");
        let saved = serde_json::to_value(&timer).unwrap();
        assert_eq!(saved["days"], serde_json::json!(["sun", "wed"]));
        let older: Older = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!((older.name.as_str(), older.kind), ("Service", timer.kind));
        let mut again: Timer = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(again.days, timer.days);
        assert_eq!(looked(&mut again, at(20, 9, 0, 0)), shows(true, "01:00:00"), "read back, it counts by itself");
        let mut newer = saved;
        newer["days"] = serde_json::json!(["sun", "holiday"]);
        assert_eq!(serde_json::from_value::<Timer>(newer).unwrap().days, Days::read(&["sun".to_owned()]).unwrap());
    }

    #[test]
    fn its_days_are_said_in_the_apps_language() {
        use crate::i18n::{Language, with_language};
        let timer = weekly("sun,wed");
        let said = |language| with_language(language, || timer.describe(&TimeForm::default()));
        assert_eq!(said(Language::English), "Counts down to 10:00 (Sunday, Wednesday)");
        assert_eq!(said(Language::German), "Countdown bis 10:00 (Mittwoch, Sonntag)", "the week begins on Monday");
    }
}
