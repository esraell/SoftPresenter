//! The timers on plan and apply (`commands::perform`): `timer start`, `stop` and `reset`,
//! `new`, `set`, `rename` and `delete`.
//!
//! Each plan reads its words as the command always did, with the same refusals, and changes
//! nothing: no clock is read for it and no timer touched. Carrying it out finds the timer again
//! by its id, and is refused (`changed`) when the timer isn't as the plan found it, or when the
//! name it gives has been taken since. What only the change itself settles stays with it: a new
//! timer's id, and whether a timer given another kind starts again.
//!
//! Words no row fits (`timer`, `timer foo`) come through the same two halves (`App::ctl_timer`),
//! so there is one way of reading a timer command.

use serde_json::{Value, json};
use sp_model::{ShowAction, TimerDo, Uuid};

use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::clock::TimeForm;
use crate::control::Reply;
use crate::home::HomeState;
use crate::i18n::tf;
use crate::make_cli::{counts_words, parse_counts, split_at_word, wants_yes};
use crate::timers::{Days, Kind, Timer, day_name, never_counts, seconds_into_day};

/// The timer rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A timer row's plan.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    /// How the window shows a time of day, for the plan's words.
    form: TimeForm,
}

#[derive(Clone, Debug)]
enum Change {
    /// Started, stopped or set back to its start: the timer's id and name.
    Do {
        id: Uuid,
        name: String,
        act: TimerDo,
    },
    New {
        name: String,
        kind: Kind,
        days: Days,
    },
    /// `timer set`: the timer as it was found, and what is set.
    Set {
        timer: Found,
        setting: Setting,
    },
    /// `timer rename`, with the messages that show it.
    Rename {
        timer: Found,
        name: String,
    },
    Delete {
        timer: Found,
    },
}

#[derive(Clone, Debug)]
enum Setting {
    /// What it counts, and its days where they are said (else it keeps those it has).
    Kind(Kind, Option<Days>),
    /// The days it counts by itself on, or none.
    Days(Days),
    Overrun(bool),
    /// Whether what shows it leaves the screens after zero.
    Clear(bool),
    Name(String),
}

/// A timer as a plan found it: what is kept of it, not whether it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    id: Uuid,
    name: String,
    kind: Kind,
    days: Days,
    allow_overrun: bool,
    clear_after_zero: bool,
}

impl Found {
    fn of(timer: &Timer) -> Found {
        Found {
            id: timer.id,
            name: timer.name.clone(),
            kind: timer.kind,
            days: timer.days,
            allow_overrun: timer.allow_overrun,
            clear_after_zero: timer.clear_after_zero,
        }
    }
}

impl Planned {
    pub fn words(&self) -> String {
        match &self.change {
            Change::Do { name, act, .. } => {
                let with = [("timer", name.as_str())];
                match act {
                    TimerDo::Start => tf("control.plan.timer.start", "Start the timer {timer}.", &with),
                    TimerDo::Stop => tf("control.plan.timer.stop", "Stop the timer {timer}.", &with),
                    TimerDo::Reset => tf("control.plan.timer.reset", "Set the timer {timer} back to its start.", &with),
                }
            }
            Change::New { name, kind, days } => {
                let made = tf("control.plan.timer.new", "Make the timer {timer}.", &[("timer", name)]);
                format!("{made} {}", self.counts(kind, *days))
            }
            Change::Set { timer, setting: Setting::Kind(kind, days) } => {
                let set = tf("control.plan.timer.set", "Set the timer {timer}.", &[("timer", &timer.name)]);
                format!("{set} {}", self.counts(kind, days.unwrap_or_default()))
            }
            Change::Set { timer, setting: Setting::Days(days) } if days.is_empty() => tf(
                "control.plan.timer.no_days",
                "The timer {timer} no longer counts by itself on any day.",
                &[("timer", &timer.name)],
            ),
            Change::Set { timer, setting: Setting::Days(days) } => {
                let set = tf("control.plan.timer.set", "Set the timer {timer}.", &[("timer", &timer.name)]);
                format!("{set} {}", on_days(*days))
            }
            Change::Set { timer, setting: Setting::Overrun(true) } => tf(
                "control.plan.timer.overrun_on",
                "The timer {timer} keeps counting past its end.",
                &[("timer", &timer.name)],
            ),
            Change::Set { timer, setting: Setting::Overrun(false) } => {
                tf("control.plan.timer.overrun_off", "The timer {timer} stops at its end.", &[("timer", &timer.name)])
            }
            Change::Set { timer, setting: Setting::Clear(true) } => tf(
                "control.plan.timer.clear_on",
                "What shows the timer {timer} leaves the screens after it reaches zero.",
                &[("timer", &timer.name)],
            ),
            Change::Set { timer, setting: Setting::Clear(false) } => tf(
                "control.plan.timer.clear_off",
                "What shows the timer {timer} stays on the screens after zero.",
                &[("timer", &timer.name)],
            ),
            Change::Set { timer, setting: Setting::Name(name) } | Change::Rename { timer, name } => tf(
                "control.plan.timer.rename",
                "Rename the timer {timer} to {name}.",
                &[("timer", &timer.name), ("name", name.trim())],
            ),
            Change::Delete { timer } => {
                tf("control.plan.timer.delete", "Delete the timer {timer}.", &[("timer", &timer.name)])
            }
        }
    }

    /// What a timer of this kind counts, as a sentence, and one more for its days.
    fn counts(&self, kind: &Kind, days: Days) -> String {
        let length = |seconds: u32| format!("{}:{:02}", seconds / 60, seconds % 60);
        let counts = match kind {
            Kind::Countdown { seconds } => {
                tf("control.plan.timer.counts_down", "It counts down from {time}.", &[("time", &length(*seconds))])
            }
            Kind::CountdownTo { hour, minute, second } => tf(
                "control.plan.timer.counts_to",
                "It counts down to {time}.",
                &[("time", &self.form.time_of_day(*hour, *minute, *second))],
            ),
            Kind::Elapsed { end: Some(end), .. } => {
                tf("control.plan.timer.counts_up_to", "It counts up to {time}.", &[("time", &length(*end))])
            }
            Kind::Elapsed { end: None, .. } => {
                crate::i18n::t("control.plan.timer.counts_up", "It counts up.").to_owned()
            }
        };
        if days.is_empty() { counts } else { format!("{counts} {}", on_days(days)) }
    }

    /// The timer (`id`, `name`; a new one's name alone), what is done with it (`does`), and what
    /// it is given: `counts` (its kind and time), `days`, `overrun`, `clear`, or its new name
    /// (`to`).
    pub fn data(&self) -> Value {
        let named = |found: &Found| json!({"id": found.id, "name": found.name});
        match &self.change {
            Change::Do { id, name, act } => {
                let does = match act {
                    TimerDo::Start => "start",
                    TimerDo::Stop => "stop",
                    TimerDo::Reset => "reset",
                };
                json!({"does": does, "timer": {"id": id, "name": name}})
            }
            Change::New { name, kind, days } => {
                json!({"does": "new", "timer": {"name": name}, "counts": kind, "days": days})
            }
            Change::Set { timer, setting: Setting::Kind(kind, None) } => {
                json!({"does": "set", "timer": named(timer), "counts": kind})
            }
            Change::Set { timer, setting: Setting::Kind(kind, Some(days)) } => {
                json!({"does": "set", "timer": named(timer), "counts": kind, "days": days})
            }
            Change::Set { timer, setting: Setting::Days(days) } => {
                json!({"does": "set", "timer": named(timer), "days": days})
            }
            Change::Set { timer, setting: Setting::Clear(on) } => {
                json!({"does": "set", "timer": named(timer), "clear": on})
            }
            Change::Set { timer, setting: Setting::Overrun(on) } => {
                json!({"does": "set", "timer": named(timer), "overrun": on})
            }
            Change::Set { timer, setting: Setting::Name(name) } | Change::Rename { timer, name } => {
                json!({"does": "rename", "timer": named(timer), "to": name.trim()})
            }
            Change::Delete { timer } => json!({"does": "delete", "timer": named(timer)}),
        }
    }
}

/// The days a countdown counts by itself on, as a sentence.
fn on_days(days: Days) -> String {
    tf("control.plan.timer.days", "It counts by itself every week on: {days}.", &[("days", &days.listed(day_name))])
}

/// What a `timer` command would do, from its words (`timer` first) and the timers as they are;
/// or what to say instead. Any words: those of a row, and those no row fits.
pub(crate) fn read(state: &HomeState, args: &[String]) -> Result<Planned, String> {
    let words = args.get(2..).unwrap_or_default();
    let form = state.clock.known();
    let change = match args.get(1).map(|word| word.to_lowercase()).as_deref() {
        Some("start") => done_with(state, words, TimerDo::Start)?,
        Some("stop") => done_with(state, words, TimerDo::Stop)?,
        Some("reset") => done_with(state, words, TimerDo::Reset)?,
        Some("new") => new(state, words, form)?,
        Some("set") => set(state, words, form)?,
        // `timer rename OLD to NEW`: the messages that show it are changed with it.
        Some("rename") => match split_at_word(words, "to") {
            (old, Some(name)) if !old.is_empty() => {
                let at = found(state, &old.join(" "))?;
                state.may_rename_timer(at, &name)?;
                Change::Rename { timer: Found::of(&state.timers[at]), name }
            }
            _ => return Err("timer rename OLD to NEW".to_owned()),
        },
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        Some("delete") => {
            let (_, name) = wants_yes(words);
            let timer = &state.timers[found(state, &name.join(" "))?];
            state.leaves_open_item(timer.id, &timer.name)?;
            Change::Delete { timer: Found::of(timer) }
        }
        _ => return Err("timer start|stop|reset NAME".to_owned()),
    };
    Ok(Planned { change, form: form.clone() })
}

/// The timer a name, a number or an id stands for.
fn found(state: &HomeState, typed: &str) -> Result<usize, String> {
    let (names, ids): (Vec<String>, Vec<Uuid>) =
        state.timers.iter().map(|timer| (timer.name.clone(), timer.id)).unzip();
    find_by_id("timer", &names, &ids, typed)
}

fn done_with(state: &HomeState, words: &[String], act: TimerDo) -> Result<Change, String> {
    let timer = &state.timers[found(state, &words.join(" "))?];
    Ok(Change::Do { id: timer.id, name: timer.name.clone(), act })
}

/// `timer new NAME countdown 5:00 | to 10:30 [on sun,wed] | up [to M:SS]`.
fn new(state: &HomeState, words: &[String], form: &TimeForm) -> Result<Change, String> {
    // The name is the words before the first place the rest reads as a kind, so a timer may have
    // "to" or "up" in its name ("Walk to Church countdown 5:00").
    let usage = "timer new NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS]";
    let read = (1..words.len()).find_map(|at| parse_counts(&words[at..], form).ok().map(|counts| (at, counts)));
    let Some((at, (kind, days))) = read else {
        // Say what was wrong with the last kind typed, if there was one.
        let keywords = ["countdown", "down", "to", "until", "up", "elapsed"];
        let last = words.iter().rposition(|w| keywords.contains(&w.to_lowercase().as_str())).filter(|at| *at > 0);
        return Err(last.and_then(|at| parse_counts(&words[at..], form).err()).unwrap_or_else(|| usage.to_owned()));
    };
    if never_counts(kind, days.unwrap_or_default()) {
        return Err(NOTHING_TO_COUNT.to_owned());
    }
    let name = words[..at].join(" ");
    if taken(state, &name) {
        return Err(format!("There is a timer called {name} already."));
    }
    Ok(Change::New { name, kind, days: days.unwrap_or_default() })
}

/// Said of 00:00 on days of the week.
const NOTHING_TO_COUNT: &str =
    "A countdown on set days counts from midnight, so 00:00 leaves it nothing to count: say a later time.";

fn taken(state: &HomeState, name: &str) -> bool {
    state.timers.iter().any(|timer| timer.name.eq_ignore_ascii_case(name))
}

/// `timer set NAME countdown 5:00 | to 10:30 [on sun] | up | days sun,wed|off | overrun on|off |
/// clear on|off | name NEW`.
fn set(state: &HomeState, words: &[String], form: &TimeForm) -> Result<Change, String> {
    let usage = "timer set NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS] | days DAYS|off | overrun on|off | clear on|off | name NEW";
    // As for timer new: the first place the rest reads as a setting.
    let setting = |rest: &[String]| match rest.first().map(|w| w.to_lowercase()).as_deref() {
        Some("overrun") => match rest.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("on") => Some(Setting::Overrun(true)),
            Some("off") => Some(Setting::Overrun(false)),
            _ => None,
        },
        Some("clear") => match rest.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("on") => Some(Setting::Clear(true)),
            Some("off") => Some(Setting::Clear(false)),
            _ => None,
        },
        Some("days") => match rest.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("off" | "none") if rest.len() == 2 => Some(Setting::Days(Days::default())),
            _ => Days::read(&rest[1..]).ok().map(Setting::Days),
        },
        Some("name") => (rest.len() > 1).then(|| Setting::Name(rest[1..].join(" "))),
        _ => parse_counts(rest, form).ok().map(|(kind, days)| Setting::Kind(kind, days)),
    };
    // Said of a day that isn't one, where a day was to come.
    let wrong_day = || {
        let last = |word: &str| words.iter().rposition(|w| w.eq_ignore_ascii_case(word)).filter(|at| *at > 0);
        if let Some(days) = last("days") {
            return Days::read(&words[days + 1..]).err();
        }
        let to = last("to").or(last("until")).filter(|to| last("on").is_some_and(|on| on > *to))?;
        parse_counts(&words[to..], form).err()
    };
    let (at, setting) = (1..words.len())
        .find_map(|at| setting(&words[at..]).map(|set| (at, set)))
        .ok_or_else(|| wrong_day().unwrap_or_else(|| usage.to_owned()))?;
    let index = found(state, &words[..at].join(" "))?;
    if matches!(setting, Setting::Days(_)) && !matches!(state.timers[index].kind, Kind::CountdownTo { .. }) {
        let name = &state.timers[index].name;
        return Err(format!(
            "Only a countdown to a time of day has days: say timer set {name} to 10:00 on sunday, with your time."
        ));
    }
    let timer = &state.timers[index];
    let (kind, days) = match setting {
        Setting::Kind(kind, days) => (kind, days.unwrap_or(timer.days)),
        Setting::Days(days) => (timer.kind, days),
        _ => (timer.kind, Days::default()),
    };
    if never_counts(kind, days) {
        return Err(NOTHING_TO_COUNT.to_owned());
    }
    if matches!(setting, Setting::Clear(_)) && !state.timers[index].is_countdown() {
        return Err(format!("Only a countdown clears after zero: the timer {} counts up.", state.timers[index].name));
    }
    if let Setting::Name(name) = &setting {
        if name.trim().is_empty() {
            return Err(usage.to_owned());
        }
        state.may_rename_timer(index, name)?;
    }
    Ok(Change::Set { timer: Found::of(&state.timers[index]), setting })
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let refuse = |text: String| Refusal::of(text, "timer");
    let running = app.running.as_ref().ok_or_else(|| refuse("The app isn't ready.".to_owned()))?;
    let planned = read(&running.home_state, &parsed.words).map_err(refuse)?;
    Ok(Plan { id: parsed.spec.id, step: Step::Timer(planned) })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    match plan.step {
        Step::Timer(planned) => carry_out(app, planned),
        _ => Err(Refusal(Reply::failed(format!("{} isn't a timer row.", plan.id)))),
    }
}

/// Carries out what [`read`] found, and its reply.
pub(crate) fn carry_out(app: &mut crate::App, planned: Planned) -> Outcome {
    let Some(running) = app.running.as_mut() else {
        return Err(Refusal::of("The app isn't ready.".to_owned(), "timer"));
    };
    let state = &mut running.home_state;
    // Started, stopped or set back as a slide or a macro does it.
    if let Change::Do { id, name, act } = planned.change {
        let name = still_there(state, id, &name)?;
        app.run_action(ShowAction::Timer { id, act }).map_err(|text| Refusal::of(text, "timer"))?;
        let done = match act {
            TimerDo::Start => "Started",
            TimerDo::Stop => "Stopped",
            TimerDo::Reset => "Reset",
        };
        return Ok(Reply::done(format!("{done} the timer {name}.")));
    }
    change(state, planned.change)
}

/// The name of the timer to start, stop or set back, found by its id alone: whether it runs,
/// and what is left of it, change by themselves, and never refuse a plan.
fn still_there(state: &HomeState, id: Uuid, was: &str) -> Result<String, Refusal> {
    let timer = state.timers.iter().find(|timer| timer.id == id);
    timer.map(|timer| timer.name.clone()).ok_or_else(|| Refusal::moved("timer", was))
}

/// Changes the list of timers as planned.
fn change(state: &mut HomeState, change: Change) -> Outcome {
    let refuse = |text: String| Refusal::of(text, "timer");
    // The timer as it was found, at its place now.
    let place = |state: &HomeState, was: &Found| {
        state.timers.iter().position(|timer| Found::of(timer) == *was).ok_or_else(|| Refusal::moved("timer", &was.name))
    };
    let rename = |state: &mut HomeState, at: usize, was: &Found, name: &str| {
        if state.may_rename_timer(at, name).is_err() {
            return Err(Refusal::moved("timer", &was.name));
        }
        state.rename_timer(at, name).map_err(refuse)
    };
    match change {
        Change::Do { name, .. } => Err(Refusal(Reply::failed(format!("{name} is started by the app.")))),
        Change::New { name, kind, days } => {
            if taken(state, &name) {
                return Err(Refusal::moved("timer", &name));
            }
            let mut timer = Timer::new(name.clone());
            timer.kind = kind;
            timer.set_days(days, 0);
            timer.reset(seconds_into_day());
            state.timers.push(timer);
            state.timers_changed = true;
            let counts = counts_words(&kind, days, state.clock.known());
            Ok(Reply::done(format!("Made the timer {name}: it {counts}.")))
        }
        Change::Rename { timer, name } => {
            let at = place(state, &timer)?;
            let was = rename(state, at, &timer, &name)?;
            Ok(Reply::done(format!("Renamed the timer {was} to {}.", name.trim())))
        }
        Change::Delete { timer } => {
            let at = place(state, &timer)?;
            state.leaves_open_item(state.timers[at].id, &timer.name).map_err(refuse)?;
            let gone = state.delete_timer(at).ok_or_else(|| refuse("That timer is gone.".to_owned()))?;
            Ok(Reply::done(format!("Deleted the timer {}.", gone.name)))
        }
        Change::Set { timer, setting } => {
            let at = place(state, &timer)?;
            let said = match setting {
                Setting::Overrun(on) => {
                    state.timers[at].allow_overrun = on;
                    format!("{} past its end", if on { "keeps counting" } else { "stops" })
                }
                Setting::Clear(on) => {
                    state.timers[at].clear_after_zero = on;
                    if on { "leaves the screens after zero" } else { "stays on the screens after zero" }.to_owned()
                }
                Setting::Days(days) => {
                    state.timers[at].set_days(days, seconds_into_day());
                    if days.is_empty() {
                        "no longer counts by itself on any day".to_owned()
                    } else {
                        format!("counts by itself every week on {}", days.in_english())
                    }
                }
                // Renamed with the messages that show it, as in the window.
                Setting::Name(name) => {
                    rename(state, at, &timer, &name)?;
                    format!("is now called {}", name.trim())
                }
                // As the timer's settings in the window: a new length keeps it running.
                Setting::Kind(kind, days) => {
                    let timer = &mut state.timers[at];
                    let was_running = timer.running();
                    let again = timer.set_kind(kind, seconds_into_day());
                    if let Some(days) = days {
                        timer.set_days(days, seconds_into_day());
                    }
                    let said = counts_words(&kind, timer.days, state.clock.known());
                    match (was_running, again) {
                        (true, false) => format!("{said}, and keeps running"),
                        (true, true) => format!("{said}, stopped at its start"),
                        (false, _) => said,
                    }
                }
            };
            state.timers_changed = true;
            Ok(Reply::done(format!("The timer {} {said}.", timer.name)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};

    fn a_state() -> HomeState {
        let kind = Kind::CountdownTo { hour: 9, minute: 0, second: 0 };
        let morning = Timer { kind, ..Timer::new("Morning".to_owned()) };
        let timers = vec![Timer::new("Countdown".to_owned()), Timer::new("Service".to_owned()), morning];
        HomeState { timers, clock: crate::clock::SystemClock::answered(TimeForm::default()), ..HomeState::default() }
    }

    const ROWS: &[(&str, &[&str], &str)] = &[
        ("timer.start", &["timer", "start", "Countdown"], "Start the timer Countdown."),
        ("timer.stop", &["timer", "stop", "2"], "Stop the timer Service."),
        ("timer.reset", &["timer", "reset", "Countdown"], "Set the timer Countdown back to its start."),
        ("timer.new", &["timer", "new", "Walk-in", "up"], "Make the timer Walk-in. It counts up."),
        (
            "timer.set",
            &["timer", "set", "Countdown", "countdown", "8:00"],
            "Set the timer Countdown. It counts down from 8:00.",
        ),
        (
            "timer.set",
            &["timer", "set", "Countdown", "overrun", "on"],
            "The timer Countdown keeps counting past its end.",
        ),
        (
            "timer.set",
            &["timer", "set", "Countdown", "clear", "on"],
            "What shows the timer Countdown leaves the screens after it reaches zero.",
        ),
        (
            "timer.new",
            &["timer", "new", "Sunday", "to", "10:30", "on", "sun,wed"],
            "Make the timer Sunday. It counts down to 10:30. It counts by itself every week on: Sunday, Wednesday.",
        ),
        (
            "timer.set",
            &["timer", "set", "Morning", "days", "sunday"],
            "Set the timer Morning. It counts by itself every week on: Sunday.",
        ),
        ("timer.set", &["timer", "set", "Countdown", "name", "Clock"], "Rename the timer Countdown to Clock."),
        ("timer.rename", &["timer", "rename", "Service", "to", "Clock"], "Rename the timer Service to Clock."),
        ("timer.delete", &["timer", "delete", "Countdown"], "Delete the timer Countdown."),
    ];

    /// Each row's plan says what it would do and changes nothing; carried out, the timers are as
    /// it said. Starting, stopping and resetting are the app's own actions (`App::run_action`).
    #[test]
    fn a_timer_row_is_planned_and_then_carried_out() {
        let mut tried = std::collections::BTreeSet::new();
        for (id, words, says) in ROWS {
            let mut state = a_state();
            let before = format!("{:?}", state.timers);
            let parsed = resolved(words);
            assert_eq!(parsed.spec.id, *id, "{words:?}");
            let planned = read(&state, &parsed.words).unwrap_or_else(|refused| panic!("{words:?}: {refused}"));
            assert_eq!(planned.words(), *says, "{words:?}");
            assert!(planned.data()["does"].is_string(), "{words:?}: {}", planned.data());
            assert!(
                format!("{:?}", state.timers) == before && !state.timers_changed,
                "{words:?}: a plan changes nothing"
            );
            tried.insert(*id);
            if matches!(*id, "timer.start" | "timer.stop" | "timer.reset") {
                continue;
            }
            let done = change(&mut state, planned.change).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            assert!(done.ok, "{words:?}: {}", done.text);
            assert!(format!("{:?}", state.timers) != before && state.timers_changed, "{words:?}: {}", done.text);
        }
        assert_eq!(tried, area_on_plan("timer."), "each timer row on plan and apply is tried here");
    }

    fn said(state: &mut HomeState, words: &[&str]) -> Result<String, String> {
        let planned = read(state, &resolved(words).words)?;
        change(state, planned.change).map(|reply| reply.text).map_err(|refused| refused.0.text)
    }

    /// The days are set with the time or alone, and stay when only the time is set.
    #[test]
    fn a_countdown_takes_days_with_its_time_or_alone() {
        let mut state = a_state();
        let days = |words: &str| Days::read(&[words.to_owned()]).unwrap();
        let reply = said(&mut state, &["timer", "set", "Morning", "to", "10:30", "on", "sunday", "wed"]).unwrap();
        assert_eq!(reply, "The timer Morning counts down to 10:30 on Sunday, Wednesday.");
        assert_eq!(state.timers[2].days, days("sun,wed"));
        let reply = said(&mut state, &["timer", "set", "Morning", "to", "11:00"]).unwrap();
        assert_eq!(reply, "The timer Morning counts down to 11:00 on Sunday, Wednesday.");
        assert_eq!(state.timers[2].days, days("wed,sun"), "a new time keeps them");
        let reply = said(&mut state, &["timer", "set", "Morning", "days", "off"]).unwrap();
        assert_eq!(reply, "The timer Morning no longer counts by itself on any day.");
        assert!(state.timers[2].days.is_empty());
    }

    #[test]
    fn a_countdown_is_set_to_clear_after_zero_and_a_count_up_isnt() {
        let mut state = a_state();
        let reply = said(&mut state, &["timer", "set", "Countdown", "clear", "on"]).unwrap();
        assert_eq!(reply, "The timer Countdown leaves the screens after zero.");
        assert!(state.timers[0].clear_after_zero);
        let reply = said(&mut state, &["timer", "set", "Countdown", "clear", "off"]).unwrap();
        assert_eq!(reply, "The timer Countdown stays on the screens after zero.");
        assert!(!state.timers[0].clear_after_zero);
        said(&mut state, &["timer", "set", "Service", "up"]).unwrap();
        let why = said(&mut state, &["timer", "set", "Service", "clear", "on"]).expect_err("refused");
        assert_eq!(why, "Only a countdown clears after zero: the timer Service counts up.");
        assert!(!state.timers[1].clear_after_zero);
    }

    #[test]
    fn a_day_that_isnt_one_is_named_in_the_refusal() {
        let mut state = a_state();
        for words in [
            &["timer", "set", "Morning", "days", "someday"][..],
            &["timer", "set", "Morning", "to", "10:30", "on", "someday"],
            &["timer", "new", "Evening", "to", "18:30", "on", "someday"],
        ] {
            let why = said(&mut state, words).expect_err("refused");
            assert!(why.starts_with("someday isn't a day of the week"), "{words:?}: {why}");
        }
        assert_eq!(state.timers.len(), 3, "nothing made");
    }

    #[test]
    fn a_countdown_to_midnight_is_refused_its_days() {
        let mut state = a_state();
        for words in [
            &["timer", "new", "Watch", "to", "0:00", "on", "sun"][..],
            &["timer", "set", "Morning", "to", "0:00", "on", "sun"],
        ] {
            assert_eq!(said(&mut state, words).expect_err("refused"), NOTHING_TO_COUNT, "{words:?}");
        }
        said(&mut state, &["timer", "set", "Morning", "days", "sun"]).unwrap();
        let why = said(&mut state, &["timer", "set", "Morning", "to", "0:00"]).expect_err("it keeps its days");
        assert_eq!(why, NOTHING_TO_COUNT);
        said(&mut state, &["timer", "set", "Morning", "days", "off"]).unwrap();
        said(&mut state, &["timer", "set", "Morning", "to", "0:00"]).unwrap();
        let why = said(&mut state, &["timer", "set", "Morning", "days", "sun"]).expect_err("refused");
        assert_eq!(why, NOTHING_TO_COUNT);
    }

    #[test]
    fn only_a_countdown_to_a_time_of_day_takes_days() {
        let mut state = a_state();
        let why = said(&mut state, &["timer", "set", "Service", "days", "sun"]).expect_err("refused");
        assert!(why.starts_with("Only a countdown to a time of day has days"), "{why}");
        assert!(state.timers[1].days.is_empty());
    }

    /// A timer whose name or time is being typed isn't deleted by a command; another is.
    #[test]
    fn a_timer_being_named_is_not_deleted_by_a_command() {
        let mut state = a_state();
        let planned = |state: &HomeState, name: &str| read(state, &resolved(&["timer", "delete", name]).words);
        let early = planned(&state, "Countdown").expect("planned").change;
        state.typing_field = Some(egui::Id::unique(("timer name", state.timers[0].id)));
        let why = planned(&state, "Countdown").expect_err("refused");
        assert!(why.starts_with("Countdown is being edited at the computer"), "{why}");
        let Err(Refusal(refused)) = change(&mut state, early) else { panic!("done") };
        assert_eq!((refused.text, refused.code.as_deref()), (why, Some("editing_at_computer")));
        let other = planned(&state, "Service").expect("planned").change;
        assert!(change(&mut state, other).is_ok());
        assert_eq!(state.timers.len(), 2);
    }

    /// A plan for a timer renamed or gone since, or for a name taken since, does nothing.
    #[test]
    fn a_stale_timer_plan_is_refused() {
        for (id, words, _) in ROWS {
            if matches!(*id, "timer.start" | "timer.stop" | "timer.reset") {
                continue;
            }
            let mut state = a_state();
            let planned = read(&state, &resolved(words).words).unwrap_or_else(|refused| panic!("{refused}"));
            let taken = ["Walk-in", "Clock", "Sunday"];
            state.timers = taken.map(|name| Timer::new(name.to_owned())).to_vec();
            let now = format!("{:?}", state.timers);
            let Err(Refusal(reply)) = change(&mut state, planned.change) else { panic!("{words:?}: done") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{words:?}: {}", reply.text);
            assert_eq!(format!("{:?}", state.timers), now, "{words:?}: nothing done");
        }
    }

    /// A timer that runs out between the plan and its being carried out is the same timer:
    /// nothing planned for it is refused. One deleted since is.
    #[test]
    fn a_timer_that_ends_meanwhile_refuses_nothing() {
        for (id, words, _) in ROWS.iter().filter(|(id, ..)| *id != "timer.new") {
            let mut state = a_state();
            let start = std::time::Instant::now();
            // (Days are for the one that counts to a time of day, which never finishes.)
            if words.contains(&"Morning") {
                continue;
            }
            for timer in &mut state.timers {
                timer.set_kind(Kind::Countdown { seconds: 1 }, 0);
                timer.start(start);
            }
            assert!(state.timers.iter().all(|timer| timer.running() && !timer.finished(start)));
            let planned = read(&state, &resolved(words).words).unwrap_or_else(|refused| panic!("{refused}"));
            let ended = start + std::time::Duration::from_secs(2);
            for timer in &mut state.timers {
                timer.stop(ended, 0);
            }
            assert!(state.timers.iter().all(|timer| timer.finished(ended) && !timer.running()), "at zero, stopped");
            let refused = match &planned.change {
                Change::Do { id, name, .. } => {
                    assert_eq!(still_there(&state, *id, name).ok().as_ref(), Some(name));
                    let gone = HomeState::default();
                    assert!(still_there(&gone, *id, name).is_err(), "deleted since");
                    None
                }
                _ => change(&mut state, planned.change).err(),
            };
            assert!(refused.is_none(), "{id} {words:?}: {}", refused.map(|refused| refused.0.text).unwrap_or_default());
        }
    }
}
