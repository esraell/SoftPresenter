//! What every output's thread is built on: its mailbox ([`Inbox`]), which the feed only puts into,
//! and how it is doing ([`Status`]), which its list reads.
//!
//! The mailbox keeps the latest `now` in place of the one before (an output wants what is on
//! screen, not each step to it) and the events in a line of at most [`MOST_WAITING`]: past that
//! the oldest is left out, counted, and said once until the line empties again.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::Hub;
use super::config::{Kind, OutputConfig};
use crate::i18n::{t, tf};

/// The most events that wait for an output that is behind.
pub const MOST_WAITING: usize = 256;

/// Milliseconds since 1970, by the wall clock, as the `now` set's times are.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// A timer's times at `at_ms`, worked out from its entry in `now.timers`: `counted_ms` is the time
/// banked, `started_at` when it last started (while it runs), and `total_ms` what a countdown
/// counts down from (when it is one). A countdown to a time of day has none: what is left of it goes
/// by the computer's time of day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerTimes {
    pub name: String,
    pub elapsed_ms: i64,
    /// `total_ms` less the time elapsed (below zero past the end), for a countdown.
    pub left_ms: Option<i64>,
    pub running: bool,
}

pub fn timer_times(timer: &Value, at_ms: u64) -> TimerTimes {
    let counted = timer.get("counted_ms").and_then(Value::as_i64).unwrap_or(0);
    let started = timer.get("started_at").and_then(Value::as_u64);
    let since = started.map_or(0, |started| i64::try_from(at_ms.saturating_sub(started)).unwrap_or(i64::MAX));
    let elapsed_ms = counted.saturating_add(since);
    TimerTimes {
        name: timer.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        elapsed_ms,
        left_ms: to_time_of_day(timer, at_ms)
            .or_else(|| timer.get("total_ms").and_then(Value::as_i64).map(|total| total.saturating_sub(elapsed_ms))),
        running: started.is_some(),
    }
}

/// What is left of a countdown to a time of day, as the window works it out (`timers::ms_left`): until
/// that time comes, over midnight too, or within the day for one with `days`, while it runs (`local_offset_seconds` is the computer's clock less UTC), standing at zero after
/// it unless it may run over; and what it was stopped at. `None` for any other timer.
fn to_time_of_day(timer: &Value, at_ms: u64) -> Option<i64> {
    const DAY: i64 = 24 * 3600 * 1000;
    let time = |ms: i64| std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0));
    let kind = timer.get("kind").filter(|kind| kind.get("type").and_then(Value::as_str) == Some("countdown_to"))?;
    let part = |name: &str| kind.get(name).and_then(Value::as_i64).unwrap_or(0);
    let Some(offset) = timer.get("local_offset_seconds").and_then(Value::as_i64) else {
        return timer.get("held_seconds").and_then(Value::as_i64).map(|held| held * 1000);
    };
    let into_day = i64::try_from(at_ms).ok()?.saturating_add(offset * 1000).rem_euclid(DAY);
    let target = (part("hour") * 3600 + part("minute") * 60 + part("second")) * 1000;
    let has_days = timer.get("days").and_then(Value::as_array).is_some_and(|days| !days.is_empty());
    let left = crate::timers::ms_left(time(target), time(into_day), has_days);
    let over = timer.get("overrun").and_then(Value::as_bool) == Some(true);
    Some(if over { left } else { left.max(0) })
}

/// Whether a timer in `now` is running at `at_ms`, so its times change without a new `now`. One that
/// counts because it is its day (`by_itself`) is followed only while a screen shows it
/// (`on_screen`), and until it stands at zero (its next day comes with a new `now`): nothing is
/// woken for hours for one nobody sees, or that stands still. Asked with the time of the last times
/// sent, so that the zero is sent too.
pub fn timers_running(now: &Value, at_ms: u64) -> bool {
    now.get("timers").and_then(Value::as_object).is_some_and(|timers| {
        let is = |timer: &Value, key: &str| timer.get(key).and_then(Value::as_bool) == Some(true);
        let stands = |timer: &Value| !is(timer, "overrun") && to_time_of_day(timer, at_ms) == Some(0);
        timers.values().any(|timer| {
            timer.get("started_at").is_some_and(|at| !at.is_null())
                && (!is(timer, "by_itself") || (is(timer, "on_screen") && !stands(timer)))
        })
    })
}

/// What an output's thread takes from its mailbox at once.
#[derive(Default)]
pub struct Taken {
    /// The latest `now`, if one came since the last look.
    pub now: Option<Arc<Value>>,
    pub events: Vec<Arc<Value>>,
    /// How many events were left out, the line being full, since the last look.
    pub dropped: u64,
    /// Everything is to be sent again (the output started, or was asked to).
    pub again: bool,
}

#[derive(Default)]
struct Pending {
    now: Option<Arc<Value>>,
    events: VecDeque<Arc<Value>>,
    dropped: u64,
    again: bool,
    stop: bool,
}

/// One output's mailbox.
pub struct Inbox {
    /// The events it sends: `None` for all, else names and starts of names (`timer.*`); none
    /// at all for a files output.
    events: Option<Vec<String>>,
    pending: Mutex<Pending>,
    ready: Condvar,
}

impl Inbox {
    pub fn new(config: &OutputConfig) -> Inbox {
        let events = match config.kind {
            Kind::Files => Some(Vec::new()),
            Kind::Osc | Kind::Webhook => config.events.clone(),
        };
        Inbox { events, pending: Mutex::new(Pending { again: true, ..Pending::default() }), ready: Condvar::new() }
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether it sends events named `name`.
    pub fn takes_event(&self, name: &str) -> bool {
        match &self.events {
            None => true,
            Some(patterns) => patterns.iter().any(|pattern| super::config::pattern_matches(pattern, name)),
        }
    }

    pub fn put_now(&self, now: Arc<Value>) {
        self.pending().now = Some(now);
        self.ready.notify_all();
    }

    /// Puts an event in the line, leaving out the oldest when it is full.
    pub fn put_event(&self, event: Arc<Value>) {
        let mut pending = self.pending();
        if pending.events.len() >= MOST_WAITING {
            pending.events.pop_front();
            pending.dropped += 1;
        }
        pending.events.push_back(event);
        drop(pending);
        self.ready.notify_all();
    }

    /// Asks for everything to be sent again.
    pub fn again(&self) {
        self.pending().again = true;
        self.ready.notify_all();
    }

    /// Stops the thread at its next look; what waits is dropped.
    pub fn stop(&self) {
        let mut pending = self.pending();
        pending.stop = true;
        pending.events.clear();
        pending.now = None;
        drop(pending);
        self.ready.notify_all();
    }

    /// Waits until something comes or `until` passes (forever without it), then takes what is
    /// there, or `None` once stopped.
    pub fn wait(&self, until: Option<Instant>) -> Option<Taken> {
        let mut pending = self.pending();
        loop {
            if pending.stop {
                return None;
            }
            if pending.now.is_some() || !pending.events.is_empty() || pending.again {
                break;
            }
            match until {
                None => pending = self.ready.wait(pending).unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else {
                        break;
                    };
                    pending = self.ready.wait_timeout(pending, left).unwrap_or_else(PoisonError::into_inner).0;
                }
            }
        }
        Some(Taken {
            now: pending.now.take(),
            events: pending.events.drain(..).collect(),
            dropped: std::mem::take(&mut pending.dropped),
            again: std::mem::take(&mut pending.again),
        })
    }

    /// Waits for the next event alone (a webhook sends them one at a time), leaving the rest in the
    /// line; `None` once stopped. A `now` is dropped: a webhook sends events only.
    pub fn next_event(&self) -> Option<(Arc<Value>, u64)> {
        let mut pending = self.pending();
        loop {
            if pending.stop {
                return None;
            }
            pending.now = None;
            pending.again = false;
            if let Some(event) = pending.events.pop_front() {
                return Some((event, std::mem::take(&mut pending.dropped)));
            }
            pending = self.ready.wait(pending).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Waits `time`, or less once stopped: `true` when stopped.
    pub fn sleep(&self, time: Duration) -> bool {
        let until = Instant::now() + time;
        let mut pending = self.pending();
        while !pending.stop {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) else {
                return false;
            };
            pending = self.ready.wait_timeout(pending, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        true
    }

    /// Whether the line is empty now.
    pub fn idle(&self) -> bool {
        self.pending().events.is_empty()
    }
}

/// Why an output couldn't send, as a code for programs and words for people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "each kind of output gives some of these")]
pub enum Trouble {
    /// Its name wasn't found on the network.
    NotFound,
    /// Its name resolves outside the local network, and it sends there only.
    NotLocal,
    /// Its name resolves to an address no output sends to.
    Never,
    /// Its name resolves to this computer, and a remote page set it up.
    ThisComputer,
    /// Nothing listens there.
    Refused,
    /// The network or the address can't be reached.
    Unreached,
    TimedOut,
    /// The secure connection failed (its certificate, say).
    Tls,
    /// It answered with a redirect, which isn't followed.
    Redirect,
    /// It answered with this HTTP status.
    Status(u16),
    /// The folder couldn't be written.
    Folder,
    /// The webhook's secret couldn't be read from the system's store.
    Secret,
    /// What was to be sent is too big, and was left out.
    TooBig,
    /// Something else on the network.
    Network,
}

impl Trouble {
    pub fn code(self) -> &'static str {
        match self {
            Trouble::NotFound => "not_found",
            Trouble::NotLocal => "not_local",
            Trouble::Never => "never",
            Trouble::ThisComputer => "this_computer",
            Trouble::Refused => "refused",
            Trouble::Unreached => "unreached",
            Trouble::TimedOut => "timed_out",
            Trouble::Tls => "tls",
            Trouble::Redirect => "redirect",
            Trouble::Status(_) => "status",
            Trouble::Folder => "folder",
            Trouble::Secret => "secret",
            Trouble::TooBig => "too_big",
            Trouble::Network => "network",
        }
    }

    pub fn words(self) -> String {
        match self {
            Trouble::NotFound => t("outputs.trouble.not_found", "its address wasn't found on the network").to_owned(),
            Trouble::NotLocal => t("outputs.trouble.not_local", "its address is outside the local network").to_owned(),
            Trouble::Never => t("outputs.trouble.never", "its address is one nothing is ever sent to").to_owned(),
            Trouble::ThisComputer => t(
                "outputs.trouble.this_computer",
                "its address is this computer, which an output set up from the remote page never sends to",
            )
            .to_owned(),
            Trouble::Refused => t("outputs.trouble.refused", "nothing is listening there").to_owned(),
            Trouble::Unreached => t("outputs.trouble.unreached", "it can't be reached").to_owned(),
            Trouble::TimedOut => t("outputs.trouble.timed_out", "it didn't answer in time").to_owned(),
            Trouble::Tls => t("outputs.trouble.tls", "its secure connection failed").to_owned(),
            Trouble::Redirect => {
                t("outputs.trouble.redirect", "it answered with a redirect, which isn't followed").to_owned()
            }
            Trouble::Status(status) => {
                tf("outputs.trouble.status", "it answered {status}", &[("status", &status.to_string())])
            }
            Trouble::Folder => t("outputs.trouble.folder", "the folder couldn't be written").to_owned(),
            Trouble::Secret => {
                t("outputs.trouble.secret", "its secret couldn't be read from the system's store").to_owned()
            }
            Trouble::TooBig => t("outputs.trouble.too_big", "what it had to send was too big").to_owned(),
            Trouble::Network => t("outputs.trouble.network", "a network problem").to_owned(),
        }
    }
}

impl From<super::reach::Refusal> for Trouble {
    fn from(refusal: super::reach::Refusal) -> Trouble {
        match refusal {
            super::reach::Refusal::Never => Trouble::Never,
            super::reach::Refusal::NotLocal => Trouble::NotLocal,
            super::reach::Refusal::ThisComputer => Trouble::ThisComputer,
        }
    }
}

/// How an output is doing, as its list shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Counts {
    pub trouble: Option<Trouble>,
    pub sent: u64,
    pub dropped: u64,
    /// When it last sent, in milliseconds since 1970.
    pub last_sent_at: Option<u64>,
}

#[derive(Default)]
pub struct Status {
    counts: Mutex<Counts>,
    /// A full line was said, and isn't again until the line empties.
    told_dropping: AtomicBool,
    /// When its trouble was last said in the window.
    told_at: Mutex<Option<Instant>>,
}

/// The least time between two of an output's trouble notices: one that keeps failing and
/// working again doesn't fill the window's list.
const NOTICE_GAP: Duration = Duration::from_secs(60);

impl Status {
    pub fn counts(&self) -> Counts {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// What an output's thread works with.
pub struct Ctx {
    pub config: OutputConfig,
    pub inbox: Arc<Inbox>,
    pub status: Arc<Status>,
    pub hub: Arc<Hub>,
    /// Where a webhook's secret is kept.
    pub secrets: crate::secrets::Store,
}

impl Ctx {
    /// `count` messages (or files, or requests) went out: any trouble is over.
    pub fn sent(&self, count: u64) {
        let mut counts = self.status.counts.lock().unwrap_or_else(PoisonError::into_inner);
        counts.sent += count;
        counts.last_sent_at = Some(now_ms());
        if counts.trouble.take().is_some() {
            drop(counts);
            crate::applog::event("outputs", &format!("{} sends again", self.config.id));
        }
    }

    /// It couldn't send: said in the window once until it sends again.
    pub fn trouble(&self, trouble: Trouble) {
        let mut counts = self.status.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let before = counts.trouble.replace(trouble);
        drop(counts);
        let first = before.is_none();
        let mut told_at = self.status.told_at.lock().unwrap_or_else(PoisonError::into_inner);
        let say = first && told_at.is_none_or(|at| at.elapsed() >= NOTICE_GAP);
        if say {
            *told_at = Some(Instant::now());
        }
        drop(told_at);
        if say {
            self.hub.say(tf(
                "outputs.trouble",
                "The output {id} couldn't send: {why}.",
                &[("id", &self.config.id), ("why", &trouble.words())],
            ));
        } else if before != Some(trouble) {
            // Logged when the trouble changes, not at each try.
            crate::applog::event("outputs", &format!("{} can't send: {}", self.config.id, trouble.code()));
        }
    }

    /// `count` events were left out: said once until the line empties.
    pub fn dropped(&self, count: u64) {
        if count > 0 {
            self.status.counts.lock().unwrap_or_else(PoisonError::into_inner).dropped += count;
            if !self.status.told_dropping.swap(true, Ordering::Relaxed) {
                self.hub.say(tf(
                    "outputs.dropped",
                    "The output {id} fell behind: the oldest events waiting for it were left out.",
                    &[("id", &self.config.id)],
                ));
            }
        } else if self.inbox.idle() {
            self.status.told_dropping.store(false, Ordering::Relaxed);
        }
    }

    /// One event that couldn't be sent was given up on: counted, and said as trouble is.
    pub fn gave_up(&self, trouble: Trouble) {
        self.status.counts.lock().unwrap_or_else(PoisonError::into_inner).dropped += 1;
        self.trouble(trouble);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(kind: Kind, events: Option<Vec<&str>>) -> OutputConfig {
        let mut config = OutputConfig::new(format!("{}-1", kind.word()), kind, String::new());
        config.events = events.map(|events| events.into_iter().map(str::to_owned).collect());
        config
    }

    #[test]
    fn the_latest_now_wins_and_events_wait_in_a_bounded_line() {
        let inbox = Inbox::new(&config(Kind::Osc, None));
        let first = inbox.wait(None).expect("not stopped");
        assert!(first.again, "a new output sends everything");
        inbox.put_now(Arc::new(json!({"slide": 1})));
        inbox.put_now(Arc::new(json!({"slide": 2})));
        for seq in 0..MOST_WAITING + 5 {
            inbox.put_event(Arc::new(json!({"seq": seq})));
        }
        let taken = inbox.wait(None).expect("not stopped");
        assert_eq!(taken.now.as_deref(), Some(&json!({"slide": 2})));
        assert_eq!(taken.events.len(), MOST_WAITING);
        assert_eq!(taken.events[0]["seq"], 5, "the oldest were left out");
        assert_eq!(taken.dropped, 5);
        assert!(!taken.again);
        // Nothing new: a wait with an end comes back empty at it.
        let empty = inbox.wait(Some(Instant::now() + Duration::from_millis(20))).expect("not stopped");
        assert!(empty.now.is_none() && empty.events.is_empty());
        inbox.put_event(Arc::new(json!({"seq": "left"})));
        inbox.stop();
        assert!(inbox.wait(None).is_none());
        assert!(inbox.next_event().is_none());
        assert!(inbox.sleep(Duration::from_secs(60)), "a stop ends a sleep");
    }

    #[test]
    fn an_output_takes_the_events_it_names() {
        let all = Inbox::new(&config(Kind::Webhook, None));
        assert!(all.takes_event("slide.changed") && all.takes_event("anything"));
        let some = Inbox::new(&config(Kind::Webhook, Some(vec!["timer.*", "slide.changed"])));
        assert!(some.takes_event("timer.zero") && some.takes_event("slide.changed"));
        assert!(!some.takes_event("slide.cleared") && !some.takes_event("timerx"));
        let none = Inbox::new(&config(Kind::Osc, Some(vec![])));
        assert!(!none.takes_event("slide.changed"));
        let files = Inbox::new(&config(Kind::Files, None));
        assert!(!files.takes_event("slide.changed"), "a files output writes what is on screen only");
    }

    #[test]
    fn timers_are_worked_out_from_now() {
        let at = 1_700_000_010_000;
        let running = json!({"name": "Sermon", "started_at": at - 4_000, "counted_ms": 6_000, "total_ms": 30_000});
        assert_eq!(
            timer_times(&running, at),
            TimerTimes { name: "Sermon".into(), elapsed_ms: 10_000, left_ms: Some(20_000), running: true }
        );
        let stopped = json!({"name": "Up", "started_at": null, "counted_ms": 65_000, "total_ms": null});
        assert_eq!(
            timer_times(&stopped, at),
            TimerTimes { name: "Up".into(), elapsed_ms: 65_000, left_ms: None, running: false }
        );
        let over = json!({"name": "", "started_at": at - 40_000, "counted_ms": 0, "total_ms": 30_000});
        assert_eq!(timer_times(&over, at).left_ms, Some(-10_000), "past the end");
        assert!(timers_running(&json!({"timers": {"a": stopped, "b": running}}), at));
        assert!(!timers_running(&json!({"timers": {"a": stopped}}), at));
        let mut weekly = running.clone();
        weekly["by_itself"] = json!(true);
        assert!(!timers_running(&json!({"timers": {"a": weekly}}), at), "one that counts because it is its day");
        weekly["on_screen"] = json!(true);
        assert!(timers_running(&json!({"timers": {"a": weekly}}), at), "a screen shows it");
        assert!(!timers_running(&json!({"song": "x"}), at));
    }

    /// What is left until 10:00, an hour behind UTC; not the time since it was started.
    #[test]
    fn a_countdown_to_a_time_of_day_gives_what_is_left() {
        let day = 1_700_006_400_000; // Midnight UTC.
        let at = |hour: u64, minute: u64| day + ((hour + 1) * 60 + minute) * 60_000;
        let mut timer = json!({
            "name": "Service", "started_at": at(8, 0), "counted_ms": 0, "total_ms": null, "overrun": false,
            "kind": {"type": "countdown_to", "hour": 10, "minute": 0, "second": 0},
            "held_seconds": null, "local_offset_seconds": -3600,
        });
        assert_eq!(timer_times(&timer, at(9, 30)).left_ms, Some(30 * 60_000));
        assert_eq!(timer_times(&timer, at(9, 30)).elapsed_ms, 90 * 60_000);
        assert_eq!(timer_times(&timer, at(10, 5)).left_ms, Some(0));
        // Twelve hours after its time it counts to the next day's; one with days stands at zero.
        assert_eq!(timer_times(&timer, at(22, 30)).left_ms, Some(690 * 60_000));
        let mut with_days = timer.clone();
        with_days["days"] = json!(["sun"]);
        assert_eq!(timer_times(&with_days, at(9, 30)).left_ms, Some(30 * 60_000));
        assert_eq!(timer_times(&with_days, at(22, 30)).left_ms, Some(0));
        // One that counts by itself is followed to its zero, and on only if it may run over; one
        // somebody started is followed on, for it counts to the next day's time later.
        let followed = |timer: &Value, ms| timers_running(&json!({"timers": {"a": timer}}), ms);
        let mut weekly = with_days.clone();
        (weekly["by_itself"], weekly["on_screen"]) = (json!(true), json!(true));
        assert!(followed(&weekly, at(10, 0) - 1));
        assert!(!followed(&weekly, at(10, 0)) && !followed(&weekly, at(10, 5)));
        assert!(followed(&timer, at(10, 5)));
        weekly["overrun"] = json!(true);
        assert!(followed(&weekly, at(10, 0)) && followed(&weekly, at(10, 5)));
        timer["overrun"] = json!(true);
        assert_eq!(timer_times(&timer, at(10, 5)).left_ms, Some(-5 * 60_000));
        for (key, value) in
            [("started_at", json!(null)), ("local_offset_seconds", json!(null)), ("held_seconds", json!(90))]
        {
            timer[key] = value;
        }
        assert_eq!(timer_times(&timer, at(11, 0)).left_ms, Some(90_000), "stopped");
    }

    #[test]
    fn a_webhook_takes_one_event_at_a_time() {
        let inbox = Inbox::new(&config(Kind::Webhook, None));
        inbox.put_now(Arc::new(json!({"slide": 1})));
        inbox.put_event(Arc::new(json!({"seq": 1})));
        inbox.put_event(Arc::new(json!({"seq": 2})));
        let (event, dropped) = inbox.next_event().expect("an event");
        assert_eq!((event["seq"].as_u64(), dropped), (Some(1), 0));
        assert!(!inbox.idle());
        assert_eq!(inbox.next_event().expect("an event").0["seq"], 2);
        assert!(inbox.idle());
    }
}
