//! Command-line commands for making things: timers, messages, props, macros, audio tracks and
//! playlists, and media playlists. Each changes what the window's own editors change, marks it
//! to be saved as they do, and says what it did.

use std::path::PathBuf;

use sp_model::{ClearWhat, ShowAction, TimerDo};

use crate::clock::TimeForm;
use crate::commands::codes::Code;
use crate::commands::ids::find as find_by_id;
use crate::control::Reply;

/// Splits `words … KEYWORD more words` at the last KEYWORD.
fn split_at_word<'a>(words: &'a [String], keyword: &str) -> (&'a [String], Option<String>) {
    match words.iter().rposition(|w| w.eq_ignore_ascii_case(keyword)) {
        Some(at) if at + 1 < words.len() => (&words[..at], Some(words[at + 1..].join(" "))),
        _ => (words, None),
    }
}

/// What a macro's `clear` step takes off, by the word after it (`all` when there is none).
fn clear_word(what: &str) -> Result<ClearWhat, String> {
    Ok(match what {
        "all" | "" => ClearWhat::All,
        "slide" | "slides" => ClearWhat::Slide,
        "media" => ClearWhat::Media,
        "props" | "prop" => ClearWhat::Props,
        "messages" | "message" => ClearWhat::Messages,
        "audio" => ClearWhat::Audio,
        "announcements" | "announcement" => ClearWhat::Announcements,
        other => {
            return Err(format!(
                "clear {other}? Say clear all, slide, media, props, messages, audio or announcements."
            ));
        }
    })
}

/// A length of time as typed: `M:SS`, `H:MM:SS`, or a number of minutes.
pub fn parse_length(typed: &str) -> Result<u32, String> {
    let bad = || format!("{typed} isn't a length of time: say 5:00 (minutes and seconds), 1:15:00, or 30 (minutes).");
    let parts: Vec<&str> = typed.trim().split(':').collect();
    let numbers: Vec<u32> = parts.iter().map(|p| p.parse::<u32>().map_err(|_| bad())).collect::<Result<_, _>>()?;
    let seconds = match numbers.as_slice() {
        [minutes] => minutes * 60,
        [minutes, seconds] if *seconds < 60 => minutes * 60 + seconds,
        [hours, minutes, seconds] if *minutes < 60 && *seconds < 60 => hours * 3600 + minutes * 60 + seconds,
        _ => return Err(bad()),
    };
    if seconds == 0 || seconds > 24 * 3600 {
        return Err(format!("A timer runs for more than nothing and at most a day, not {typed}."));
    }
    Ok(seconds)
}

/// A time of day as typed: `10:30`, `22:30`, `10:30pm`, `9am`.
fn parse_time_of_day(typed: &str, form: &TimeForm) -> Result<(u8, u8, u8), String> {
    form.parse_time_of_day(typed, None)
        .ok_or_else(|| format!("{typed} isn't a time of day: say 10:30, 22:30 or 10:30pm."))
}

/// A timer's kind from `countdown 5:00`, `to 10:30`, or `up [to 20:00]`.
fn parse_kind(words: &[String], form: &TimeForm) -> Result<crate::timers::Kind, String> {
    use crate::timers::Kind;
    let usage = "countdown M:SS | to HH:MM | up [to M:SS]";
    match words.first().map(|w| w.to_lowercase()).as_deref() {
        Some("countdown" | "down") => {
            let length = words.get(1).ok_or(usage)?;
            Ok(Kind::Countdown { seconds: parse_length(length)? })
        }
        Some("to" | "until") => {
            let (hour, minute, second) = parse_time_of_day(&words[1..].join(" "), form)?;
            Ok(Kind::CountdownTo { hour, minute, second })
        }
        Some("up" | "elapsed") => {
            let end = match words.get(1).map(|w| w.to_lowercase()).as_deref() {
                Some("to") => Some(parse_length(words.get(2).ok_or(usage)?)?),
                Some(_) => return Err(usage.to_owned()),
                None => None,
            };
            Ok(Kind::Elapsed { start: 0, end })
        }
        _ => Err(usage.to_owned()),
    }
}

pub(crate) fn kind_words(kind: &crate::timers::Kind, form: &TimeForm) -> String {
    use crate::timers::Kind;
    match kind {
        Kind::Countdown { seconds } => format!("counts down from {}:{:02}", seconds / 60, seconds % 60),
        Kind::CountdownTo { hour, minute, second } => {
            format!("counts down to {}", form.time_of_day(*hour, *minute, *second))
        }
        Kind::Elapsed { end: Some(end), .. } => format!("counts up to {}:{:02}", end / 60, end % 60),
        Kind::Elapsed { end: None, .. } => "counts up".to_owned(),
    }
}

fn wants_yes(words: &[String]) -> (bool, Vec<String>) {
    (words.iter().any(|w| w == "--yes"), words.iter().filter(|w| *w != "--yes").cloned().collect())
}

/// The first words of the steps `macro add` and `macro step` take.
const STEP_WORDS: [&str; 12] =
    ["clear", "show", "hide", "start", "stop", "reset", "audience", "song", "media", "announce", "canva", "version"];

/// Where the steps begin in `macro add NAME STEP…`, or in `macro step NAME N STEP…` when
/// `numbered` (N just before them): the place of the first step's first word. The name is at
/// least one word, and may hold a step word or a number itself ("Start service", "Macro 1"): a
/// place where the words before it are a macro's name (among `names`) is taken first, then the
/// first place that fits.
fn steps_start(words: &[String], names: &[String], numbered: bool) -> Option<usize> {
    let before = usize::from(numbered);
    let first_word = |at: usize| words[at].split_whitespace().next().unwrap_or_default().to_lowercase();
    let fits = |at: &usize| {
        *at > before
            && STEP_WORDS.contains(&first_word(*at).as_str())
            && (!numbered || words[*at - 1].parse::<usize>().is_ok())
    };
    let named = |at: &usize| {
        let name = words[..*at - before].join(" ");
        names.iter().any(|have| have.eq_ignore_ascii_case(name.trim()))
    };
    (0..words.len()).filter(fits).find(named).or_else(|| (0..words.len()).find(fits))
}

/// The steps in the words after a macro's name, each as its words: they are parted by ";" or by
/// the word "then" (which needs no quoting in a terminal).
fn step_texts(words: &[String]) -> Vec<String> {
    let joined = words
        .iter()
        .map(|w| if w.eq_ignore_ascii_case("then") { ";" } else { w.as_str() })
        .collect::<Vec<_>>()
        .join(" ");
    joined.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// `macro move NAME N to M`: the macro's name, the step's number now and the number it is to
/// have.
fn parse_move(words: &[String]) -> Option<(String, usize, usize)> {
    match words {
        [name @ .., from, to, place] if !name.is_empty() && to.eq_ignore_ascii_case("to") => {
            Some((name.join(" "), from.parse().ok()?, place.parse().ok()?))
        }
        _ => None,
    }
}

/// The place (counting from 0) of step `number` (counting from 1) in a macro of `count` steps,
/// or what to say when it has no such step.
fn step_place(name: &str, count: usize, number: usize) -> Result<usize, String> {
    if (1..=count).contains(&number) {
        return Ok(number - 1);
    }
    let plural = if count == 1 { "" } else { "s" };
    Err(format!("{name} has {count} step{plural}; there is no step {number}."))
}

impl crate::App {
    /// `timer new|set|delete …`; `None` for another word.
    pub(crate) fn ctl_timer_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            // `timer new NAME countdown 5:00 | to 10:30 | up [to M:SS]`
            "new" => {
                let form = self.running.as_ref().map(|r| r.home_state.clock.known()).cloned().unwrap_or_default();
                // The name is the words before the first place the rest reads as a kind, so a
                // timer may have "to" or "up" in its name ("Walk to Church countdown 5:00").
                let usage = "timer new NAME countdown M:SS | to HH:MM | up [to M:SS]";
                match (1..words.len()).find_map(|at| parse_kind(&words[at..], &form).ok().map(|kind| (at, kind))) {
                    Some((at, kind)) => self.timer_new(&words[..at].join(" "), kind),
                    None => {
                        // Say what was wrong with the last kind typed, if there was one.
                        let keywords = ["countdown", "down", "to", "until", "up", "elapsed"];
                        let last = words
                            .iter()
                            .rposition(|w| keywords.contains(&w.to_lowercase().as_str()))
                            .filter(|at| *at > 0);
                        Err(last
                            .and_then(|at| parse_kind(&words[at..], &form).err())
                            .unwrap_or_else(|| usage.to_owned()))
                    }
                }
            }
            // `timer set NAME countdown 5:00 | to 10:30 | up | overrun on|off | name NEW`
            "set" => self.timer_set(words),
            // `timer rename OLD to NEW`: the messages that show it are changed with it.
            "rename" => match split_at_word(words, "to") {
                (old, Some(new)) if !old.is_empty() => self.timer_rename(&old.join(" "), &new),
                _ => Err("timer rename OLD to NEW".to_owned()),
            },
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            "delete" => {
                let (_, name) = wants_yes(words);
                self.with_named("timer", &name.join(" "), |state| state.timers.iter().map(|t| t.name.clone()).collect())
                    .and_then(|at| {
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        let gone = state.delete_timer(at).ok_or("That timer is gone.")?;
                        Ok(Reply::done(format!("Deleted the timer {}.", gone.name)))
                    })
            }
            _ => return None,
        };
        Some(result)
    }

    /// Which of the window's list (named by `kind`) a name stands for.
    fn with_named(
        &self,
        kind: &str,
        typed: &str,
        names: impl FnOnce(&crate::home::HomeState) -> Vec<String>,
    ) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        // Each kind's ids, in the order of its names, so `#ID` names one too.
        let ids: Vec<sp_model::Uuid> = match kind {
            "timer" => state.timers.iter().map(|timer| timer.id).collect(),
            "message" => state.messages.iter().map(|message| message.id).collect(),
            "prop" => state.props.iter().map(|prop| prop.id).collect(),
            "macro" => state.macros.iter().map(|made| made.id).collect(),
            "media playlist" => state.media_playlists.iter().map(|playlist| playlist.id).collect(),
            _ => Vec::new(),
        };
        find_by_id(kind, &names(state), &ids, typed)
    }

    fn timer_new(&mut self, name: &str, kind: crate::timers::Kind) -> Result<Reply, String> {
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.timers.iter().any(|t| t.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a timer called {name} already."));
        }
        let mut timer = crate::timers::Timer::new(name.to_owned());
        timer.kind = kind;
        timer.reset(crate::timers::seconds_into_day());
        state.timers.push(timer);
        state.timers_changed = true;
        Ok(Reply::done(format!("Made the timer {name}: it {}.", kind_words(&kind, state.clock.known()))))
    }

    fn timer_rename(&mut self, old: &str, new: &str) -> Result<Reply, String> {
        let index = self.with_named("timer", old, |state| state.timers.iter().map(|t| t.name.clone()).collect())?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let was = state.rename_timer(index, new)?;
        Ok(Reply::done(format!("Renamed the timer {was} to {}.", new.trim())))
    }

    fn timer_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "timer set NAME countdown M:SS | to HH:MM | up [to M:SS] | overrun on|off | name NEW";
        let form = self.running.as_ref().map(|r| r.home_state.clock.known()).cloned().unwrap_or_default();
        // As for timer new: the first place the rest reads as a setting.
        let reads = |rest: &[String]| match rest.first().map(|w| w.to_lowercase()).as_deref() {
            Some("overrun") => matches!(rest.get(1).map(|w| w.to_lowercase()).as_deref(), Some("on" | "off")),
            Some("name") => rest.len() > 1,
            _ => parse_kind(rest, &form).is_ok(),
        };
        let at = (1..words.len()).find(|at| reads(&words[*at..])).ok_or(usage)?;
        let index = self.with_named("timer", &words[..at].join(" "), |state| {
            state.timers.iter().map(|t| t.name.clone()).collect()
        })?;
        let rest = &words[at..];
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let was = state.timers[index].name.clone();
        let said = match rest[0].to_lowercase().as_str() {
            "overrun" => {
                let on = match rest.get(1).map(|w| w.to_lowercase()).as_deref() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(usage.to_owned()),
                };
                state.timers[index].allow_overrun = on;
                format!("{} past its end", if on { "keeps counting" } else { "stops" })
            }
            // Renamed with the messages that show it, as in the window.
            "name" => {
                let new = rest[1..].join(" ");
                if new.trim().is_empty() {
                    return Err(usage.to_owned());
                }
                state.rename_timer(index, &new)?;
                format!("is now called {}", new.trim())
            }
            // As the timer's settings in the window: a new length keeps it running.
            _ => {
                let kind = parse_kind(rest, &form)?;
                let timer = &mut state.timers[index];
                let was_running = timer.running();
                let again = timer.set_kind(kind, crate::timers::seconds_into_day());
                let said = kind_words(&kind, state.clock.known());
                match (was_running, again) {
                    (true, false) => format!("{said}, and keeps running"),
                    (true, true) => format!("{said}, stopped at its start"),
                    (false, _) => said,
                }
            }
        };
        state.timers_changed = true;
        Ok(Reply::done(format!("The timer {was} {said}.")))
    }

    /// `message new|set|delete …` and `message show --text WORDS`; `None` for another word.
    pub(crate) fn ctl_message_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => match words {
                [name, text @ ..] => self.message_new(name, &text.join(" ")),
                [] => Err("message new NAME [WORDS]   (put a name with spaces in quotes)".to_owned()),
            },
            "set" => self.message_set(words),
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            "delete" => {
                let (_, name) = wants_yes(words);
                self.with_named("message", &name.join(" "), |state| {
                    state.messages.iter().map(|m| m.name.clone()).collect()
                })
                .and_then(|at| {
                    let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                    let gone = state.delete_message(at).ok_or("That message is gone.")?;
                    Ok(Reply::done(format!("Deleted the message {}.", gone.name)))
                })
            }
            // `message show --text WORDS`: words shown once, kept as the message "Quick message".
            "show" if words.first().is_some_and(|w| w == "--text") => self.message_quick(&words[1..].join(" ")),
            _ => return None,
        };
        Some(result)
    }

    fn message_new(&mut self, name: &str, text: &str) -> Result<Reply, String> {
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.messages.iter().any(|m| m.name.eq_ignore_ascii_case(name)) {
            return Err(format!("There is a message called {name} already."));
        }
        let mut message = crate::messages::Message::new(name.to_owned());
        message.text = text.replace("\\n", "\n");
        state.messages.push(message);
        state.messages_changed = true;
        let words =
            if text.trim().is_empty() { "no words yet".to_owned() } else { format!("\u{201c}{}\u{201d}", text.trim()) };
        Ok(Reply::done(format!("Made the message {name}: {words}.")))
    }

    fn message_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "message set NAME text=WORDS | leaves=SECONDS|never | name=NEW | look=band|box|lower_third   (quote a setting with spaces)";
        let at = words.iter().position(|w| w.contains('=')).filter(|at| *at > 0).ok_or(usage)?;
        let index = self.with_named("message", &words[..at].join(" "), |state| {
            state.messages.iter().map(|m| m.name.clone()).collect()
        })?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let was = state.messages[index].name.clone();
        let mut said = Vec::new();
        for setting in &words[at..] {
            let (key, value) = setting.split_once('=').ok_or(usage)?;
            let message = &mut state.messages[index];
            match key.to_lowercase().as_str() {
                "text" | "words" => {
                    message.text = value.replace("\\n", "\n");
                    said.push(format!("words \u{201c}{value}\u{201d}"));
                }
                "leaves" | "dismiss" => {
                    message.dismiss_after = match value.to_lowercase().as_str() {
                        "never" | "no" | "off" => None,
                        seconds => Some(
                            seconds
                                .parse::<u32>()
                                .ok()
                                .filter(|s| *s > 0)
                                .ok_or_else(|| format!("leaves is a number of seconds, or never, not {value}."))?,
                        ),
                    };
                    said.push(
                        message
                            .dismiss_after
                            .map_or("stays until cleared".to_owned(), |s| format!("leaves after {s} s")),
                    );
                }
                "name" => {
                    message.name = value.trim().to_owned();
                    said.push(format!("now called {}", value.trim()));
                }
                // The Messages tab's Look: the three it offers (a look saved before stays until
                // another is chosen).
                "look" => {
                    message.look = crate::messages::look_named(value)
                        .ok_or_else(|| format!("look is band, box or lower_third, not {value}."))?;
                    said.push(format!("look {}", crate::messages::look_word(message.look)));
                }
                other => return Err(format!("{other} isn't a message setting: text, leaves, name, look.")),
            }
        }
        state.messages_changed = true;
        let mut text = format!("The message {was}: {}.", said.join(", "));
        let id = state.messages[index].id;
        let looked = words[at..].iter().any(|w| w.to_lowercase().starts_with("look="));
        if looked && state.message_live.as_ref().is_some_and(|(live, _)| live.id == id) {
            text.push_str(" It is on screen: it shows the new look when it is next shown.");
        }
        Ok(Reply::done(text))
    }

    fn message_quick(&mut self, text: &str) -> Result<Reply, String> {
        if text.trim().is_empty() {
            return Err("message show --text WORDS".to_owned());
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        // As the Messages tab's field shows them: in the band, staying until taken off.
        let at = crate::messages::typed_message(&mut state.messages, &text.replace("\\n", "\n"));
        state.messages_changed = true;
        let (id, name) = (state.messages[at].id, state.messages[at].name.clone());
        self.run_action(ShowAction::Message { id, show: true });
        Ok(Reply::done(format!("Showing \u{201c}{}\u{201d} (kept as the message {name}).", text.trim())))
    }

    /// `prop new NAME [PICTURE]`, `prop delete NAME`, `prop rename|duplicate|move|set …`, `prop
    /// link PROP OBJECT …`; `None` for another word.
    pub(crate) fn ctl_prop_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => self.prop_new(words),
            "rename" | "duplicate" | "move" => self.prop_list_change(&word, words),
            "set" => self.prop_set(words),
            "link" => self.prop_link(words),
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            "delete" => {
                let (_, name) = wants_yes(words);
                self.with_named("prop", &name.join(" "), |state| state.props.iter().map(|p| p.name.clone()).collect())
                    .and_then(|at| {
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        let gone = state.delete_prop(at).ok_or("That prop is gone.")?;
                        Ok(Reply::done(format!("Deleted the prop {}.", gone.name)))
                    })
            }
            _ => return None,
        };
        Some(result)
    }

    /// The prop the words name, at its place in the list.
    fn prop_named(&self, typed: &str) -> Result<usize, String> {
        self.with_named("prop", typed, |state| state.props.iter().map(|p| p.name.clone()).collect())
    }

    /// `prop rename PROP to NAME`, `prop duplicate PROP`, `prop move PROP up|down|N`: the Props
    /// tab's Rename and Duplicate and the Edit view's list moves, through the window's own steps
    /// (`carry_out_prop_ask`). The prop open in the editor stays open, wherever it went; a copy
    /// isn't opened.
    fn prop_list_change(&mut self, verb: &str, words: &[String]) -> Result<Reply, String> {
        use crate::live_tabs::PropAsk;
        let usage = match verb {
            "rename" => "prop rename PROP to NAME",
            "duplicate" => "prop duplicate PROP",
            _ => "prop move PROP up|down|N",
        };
        let (typed, last) = match verb {
            "rename" => match split_at_word(words, "to") {
                (prop, Some(name)) if !prop.is_empty() && !name.trim().is_empty() => (prop.join(" "), name),
                _ => return Err(usage.to_owned()),
            },
            "move" => match words.split_last() {
                Some((place, prop)) if !prop.is_empty() => (prop.join(" "), place.to_lowercase()),
                _ => return Err(usage.to_owned()),
            },
            _ if !words.is_empty() => (words.join(" "), String::new()),
            _ => return Err(usage.to_owned()),
        };
        let at = self.prop_named(&typed)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let open = state.editing.as_ref().filter(|draft| draft.at.presentation == crate::props::PROP_SLOT);
        let open_id = open.and_then(|draft| state.props.get(draft.at.slide)).map(|prop| prop.id);
        let (was, count) = (state.props[at].name.clone(), state.props.len());
        let (said, changed) = match verb {
            "rename" => {
                let name = last.trim().to_owned();
                if name == was {
                    return Ok(Reply::done(format!("The prop is called {name} already.")));
                }
                // As the Props tab's Name row: the name typed, kept.
                state.props[at].name.clone_from(&name);
                state.props_changed = true;
                (format!("Renamed the prop {was} to {name}."), at)
            }
            "duplicate" => {
                let made =
                    crate::live_tabs::carry_out_prop_ask(state, at, PropAsk::Duplicate).ok_or("That prop is gone.")?;
                (format!("Made a copy of {was}: {}, number {}.", state.props[made].name, made + 1), made)
            }
            _ => {
                let to = match last.as_str() {
                    "up" => at.checked_sub(1),
                    "down" => (at + 1 < count).then_some(at + 1),
                    number => match number.parse::<usize>() {
                        Ok(n) if (1..=count).contains(&n) => Some(n - 1),
                        _ => return Err(usage.to_owned()),
                    },
                };
                let Some(to) = to.filter(|to| *to != at) else {
                    return Ok(Reply::done(format!("{was} is number {} of {count} already.", at + 1)));
                };
                // One place at a time, as the list's ↑ and ↓ move it.
                let mut now = at;
                while now != to {
                    let up = to < now;
                    now = crate::live_tabs::carry_out_prop_ask(state, now, PropAsk::Move(up))
                        .ok_or("That prop is gone.")?;
                }
                (format!("{was} is number {} of {count} now.", to + 1), to)
            }
        };
        // The prop open in the editor, wherever it went: its draft goes with it.
        if let Some(kept) = open_id.and_then(|id| state.props.iter().position(|prop| prop.id == id))
            && let Some(draft) = state.editing.as_mut()
        {
            draft.at.slide = kept;
        }
        let props: Vec<String> = state.props.iter().map(|prop| prop.name.clone()).collect();
        let prop = &state.props[changed];
        let data = serde_json::json!({
            "prop": {"name": prop.name, "number": changed + 1, "id": prop.id.to_string()},
            "props": props,
        });
        Ok(Reply::with(said, data))
    }

    /// `prop set PROP key=value…`: the Props tab's settings for a prop: `name=`, `clears=SECONDS|off`
    /// (Clears itself; `on` is the switch's 30 seconds) and `picture=ITEM`, a picture of the media
    /// bin that becomes all the prop shows (one step for undo, as the tab's Picture is). Nothing is
    /// changed when one setting is wrong. A prop on screen shows the change when it is next shown.
    fn prop_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "prop set PROP name=NAME | clears=SECONDS|on|off | picture=ITEM   (quote a setting with spaces)";
        let at =
            words.iter().position(|w| crate::commands::objects::is_setting(w)).filter(|at| *at > 0).ok_or(usage)?;
        let index = self.prop_named(&words[..at].join(" "))?;
        // Read and checked first, so a wrong one changes nothing.
        let mut name = None;
        let mut clears = None;
        let mut picture = None;
        for setting in &words[at..] {
            let (key, value) = setting.split_once('=').ok_or(usage)?;
            match key.to_lowercase().as_str() {
                "name" if !value.trim().is_empty() => name = Some(value.trim().to_owned()),
                "clears" | "clears_after" => {
                    clears = Some(match value.trim().to_lowercase().as_str() {
                        "off" | "never" | "no" => None,
                        // The switch turned on starts at 30 seconds, as the tab's does.
                        "on" | "yes" => Some(30),
                        seconds => Some(
                            seconds
                                .parse::<u32>()
                                .ok()
                                .filter(|s| *s > 0)
                                .ok_or_else(|| format!("clears is a number of seconds, on or off, not {value}."))?,
                        ),
                    });
                }
                "picture" if !value.trim().is_empty() => {
                    let media = self.show.media();
                    let item = crate::control::find_media(media, value.trim())?;
                    if crate::media::is_video(&media[item].path) {
                        return Err(format!("{} is a video: a prop's picture is a picture.", media[item].name));
                    }
                    picture = Some(crate::images::import_from_bin(&media[item])?);
                }
                other => return Err(format!("{other} isn't a prop setting: name, clears, picture.")),
            }
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let prop = state.props.get_mut(index).ok_or("That prop is gone.")?;
        let was = prop.name.clone();
        let mut said = Vec::new();
        if let Some(name) = name {
            said.push(format!("now called {name}"));
            prop.name = name;
        }
        if let Some(clears) = clears {
            prop.auto_clear = clears;
            said.push(clears.map_or("stays until it is hidden".to_owned(), |s| format!("clears itself after {s} s")));
        }
        let id = prop.id;
        if let Some(picture) = picture {
            // A picture chosen is one step for Undo, as the tab's Picture is.
            let was_slide = std::mem::replace(&mut prop.slide, sp_model::Slide::new(vec![picture.object()]));
            let (name, now) = (prop.name.clone(), prop.slide.clone());
            state.removed.push(crate::removed::Removed::PropDesign {
                prop: id,
                name,
                was: Box::new(was_slide),
                now: Box::new(now),
            });
            said.push("shows the picture".to_owned());
            // The editor open on it opens it again as it now is.
            let open_there = state
                .editing
                .as_ref()
                .is_some_and(|draft| draft.at.presentation == crate::props::PROP_SLOT && draft.at.slide == index);
            if open_there {
                state.editing = crate::studio::prop_draft(state, index);
            }
        }
        state.props_changed = true;
        let mut text = format!("The prop {was}: {}.", said.join(", "));
        if state.props_live.iter().any(|(shown, _)| shown.id == id) {
            text.push_str(" It is on screen: it shows the change when it is next shown.");
        }
        Ok(Reply::done(text))
    }

    fn prop_new(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "prop new NAME [PICTURE]   (words of its name, or a picture filling it)";
        // From a remote page every word is the name: the disk is never looked at.
        let files = !self.outside_call();
        let (name_words, picture) = match words.last() {
            Some(last) if files && words.len() > 1 && std::path::Path::new(last).is_file() => {
                (&words[..words.len() - 1], Some(PathBuf::from(last)))
            }
            // A last word that names a file that isn't there is a mistake, not part of the name.
            Some(last)
                if files
                    && words.len() > 1
                    && (last.contains('/') || crate::media::is_media(std::path::Path::new(last))) =>
            {
                return Err(format!("There is no file {last}."));
            }
            _ => (words, None),
        };
        let name = name_words.join(" ");
        if name.trim().is_empty() {
            return Err(usage.to_owned());
        }
        let mut prop = crate::props::Prop::new(name.trim().to_owned());
        let said = match &picture {
            Some(path) => {
                if !crate::media::is_media(path) || crate::media::is_video(path) {
                    return Err(format!("{} isn't a picture.", path.display()));
                }
                let imported = crate::images::import(path)?;
                let object = imported.object();
                prop.slide = sp_model::Slide::new(vec![object]);
                "a picture".to_owned()
            }
            None => "its name in words".to_owned(),
        };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if state.props.iter().any(|p| p.name.eq_ignore_ascii_case(name.trim())) {
            return Err(format!("There is a prop called {} already.", name.trim()));
        }
        state.props.push(prop);
        state.props_changed = true;
        Ok(Reply::done(format!("Made the prop {}, showing {said}.", name.trim())))
    }

    /// `prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off
    /// [WHAT]`: what live values change on one of a prop's objects, in the words and the one way
    /// `slide link` has (`slide_cli::Link`). Saved, and can be undone; a prop on screen shows it
    /// at once. PROP and OBJECT are each one word, or quoted; the object is named as `object …
    /// prop PROP` names it (`commands::objects::find`: its number, name, role or `#ID`).
    fn prop_link(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = format!("prop link PROP OBJECT {}", crate::slide_cli::LINK_WORDS);
        let [prop, object, what, rest @ ..] = words else { return Err(usage) };
        let link = crate::slide_cli::Link::parse(what, rest, &usage)?;
        let at = self.prop_named(prop)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let was = state.props[at].slide.clone();
        let mut slide = was.clone();
        let which = crate::commands::objects::find(&slide.objects, object, "This prop")?;
        let target = &mut slide.objects[which];
        link.put_on(target)?;
        let said =
            crate::slide_cli::follows(&crate::slide_cli::object_name(target), &crate::slide_cli::link_words(target));
        let name = state.props[at].name.clone();
        if slide != was {
            let id = state.props[at].id;
            let (was, now) = (Box::new(was), Box::new(slide.clone()));
            state.removed.push(crate::removed::Removed::PropLinks { prop: id, name: name.clone(), was, now });
            state.redesign_prop(at, slide, true);
        }
        Ok(Reply::done(format!("{name}: {said}")))
    }

    /// `macro new|add|step|move|startup|remove|delete …`; `None` for another word.
    pub(crate) fn ctl_macro_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => {
                let name = words.join(" ");
                let name = name.trim();
                match self.running.as_mut().map(|r| &mut r.home_state) {
                    _ if name.is_empty() => Err("macro new NAME".to_owned()),
                    Some(state) if state.macros.iter().any(|m| m.name.eq_ignore_ascii_case(name)) => {
                        Err(format!("There is a macro called {name} already."))
                    }
                    Some(state) => {
                        state.macros.push(crate::macros::Macro::new(name.to_owned()));
                        state.macros_changed = true;
                        Ok(Reply::done(format!("Made the macro {name}; give it steps with macro add {name} STEP.")))
                    }
                    None => Err("The app isn't ready.".to_owned()),
                }
            }
            // `macro add NAME STEP [; STEP…]`
            "add" => self.macro_add(words),
            // `macro step NAME N STEP`: step N does this instead, at the same point.
            "step" => self.macro_step(words),
            // `macro move NAME N to M`: step N becomes step M.
            "move" => match parse_move(words) {
                Some((name, from, to)) => self.macro_move(&name, from, to),
                None => Err("macro move NAME N to M".to_owned()),
            },
            // `macro startup NAME on|off`: run it when SoftPresenter opens, or not.
            "startup" => match words {
                [name @ .., on]
                    if !name.is_empty() && (on.eq_ignore_ascii_case("on") || on.eq_ignore_ascii_case("off")) =>
                {
                    let on = on.eq_ignore_ascii_case("on");
                    self.with_named("macro", &name.join(" "), |state| {
                        state.macros.iter().map(|m| m.name.clone()).collect()
                    })
                    .and_then(|at| {
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        state.macros[at].on_startup = on;
                        state.macros_changed = true;
                        let name = &state.macros[at].name;
                        Ok(Reply::done(if on {
                            format!("{name} runs when SoftPresenter opens.")
                        } else {
                            format!("{name} no longer runs when SoftPresenter opens.")
                        }))
                    })
                }
                _ => Err("macro startup NAME on|off".to_owned()),
            },
            // `macro remove NAME N`
            "remove" => match words {
                [name @ .., number] if !name.is_empty() => {
                    let number = number.parse::<usize>().map_err(|_| "macro remove NAME N".to_owned());
                    number.and_then(|number| {
                        let at = self.with_named("macro", &name.join(" "), |state| {
                            state.macros.iter().map(|m| m.name.clone()).collect()
                        })?;
                        if let Some(kept) = self.startup_macro_kept(at) {
                            return Ok(kept);
                        }
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        let place = step_place(&state.macros[at].name, state.macros[at].actions.len(), number)?;
                        state.macros[at].actions.remove(place);
                        state.macros_changed = true;
                        Ok(Reply::done(format!("Took step {number} out of {}.", state.macros[at].name)))
                    })
                }
                _ => Err("macro remove NAME N".to_owned()),
            },
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            "delete" => {
                let (_, name) = wants_yes(words);
                self.with_named("macro", &name.join(" "), |state| state.macros.iter().map(|m| m.name.clone()).collect())
                    .and_then(|at| {
                        if let Some(kept) = self.startup_macro_kept(at) {
                            return Ok(kept);
                        }
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        let gone = state.delete_macro(at).ok_or("That macro is gone.")?;
                        Ok(Reply::done(format!("Deleted the macro {}.", gone.name)))
                    })
            }
            _ => return None,
        };
        Some(result)
    }

    /// An AI assistant's change to a macro that runs when SoftPresenter opens, refused: its steps,
    /// or deleting it, would change what happens at the next start, after the assistant's grant
    /// has ended (and Undo with it), with no Hold or rate to stop it (as `macro startup` is on
    /// agents' never-list, `mcp::grant`). The person sets it at the computer; an assistant may
    /// change a macro that doesn't run then.
    fn startup_macro_kept(&self, at: usize) -> Option<Reply> {
        let made = self.running.as_ref()?.home_state.macros.get(at)?;
        (self.mcp_call && made.on_startup).then(|| {
            Reply::refused(
                Code::RefusedHere,
                format!(
                    "{} runs when SoftPresenter opens, so its steps are set at the computer, not by an AI assistant: they would run after its full control has ended.",
                    made.name
                ),
            )
        })
    }

    /// The macros' names, in order.
    fn macro_names(&self) -> Vec<String> {
        self.running.as_ref().map(|r| r.home_state.macros.iter().map(|m| m.name.clone()).collect()).unwrap_or_default()
    }

    fn macro_add(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "macro add NAME STEP [then STEP…]   steps: clear all|slide|media|props|messages|audio|announcements, show|hide message NAME, \
                     show|hide prop NAME, start|stop|reset timer NAME, audience on|off, song SONG, media ITEM, \
                     announce SONG|media ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual";
        let names = self.macro_names();
        let at = steps_start(words, &names, false).ok_or(usage)?;
        let index = self.with_named("macro", &words[..at].join(" "), |_| names.clone())?;
        if let Some(kept) = self.startup_macro_kept(index) {
            return Ok(kept);
        }
        let actions =
            step_texts(&words[at..]).iter().map(|step| self.parse_step(step)).collect::<Result<Vec<_>, _>>()?;
        if actions.is_empty() {
            return Err(usage.to_owned());
        }
        let said: Vec<String> = actions.iter().map(|action| self.action_words(action)).collect();
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        state.macros[index].actions.extend(actions);
        state.macros_changed = true;
        Ok(Reply::done(format!("{}: added {}.", state.macros[index].name, said.join("; "))))
    }

    /// `macro step NAME N STEP`: step N of the macro does STEP instead (in the words `macro add`
    /// takes), at the same point among its steps.
    fn macro_step(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "macro step NAME N STEP   (STEP in the words macro add takes)";
        let names = self.macro_names();
        let at = steps_start(words, &names, true).ok_or(usage)?;
        let number = words[at - 1].parse::<usize>().map_err(|_| usage.to_owned())?;
        let index = self.with_named("macro", &words[..at - 1].join(" "), |_| names.clone())?;
        if let Some(kept) = self.startup_macro_kept(index) {
            return Ok(kept);
        }
        let place = {
            let made = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state.macros[index];
            step_place(&made.name, made.actions.len(), number)?
        };
        let step = match step_texts(&words[at..]).as_slice() {
            [step] => self.parse_step(step)?,
            [] => return Err(usage.to_owned()),
            _ => return Err("macro step changes one step; add more with macro add.".to_owned()),
        };
        let now = self.action_words(&step);
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let was = state.macros[index].replace_step(place, step).ok_or(usage)?;
        state.macros_changed = true;
        let name = state.macros[index].name.clone();
        let was = self.action_words(&was);
        Ok(Reply::done(format!("{name}: step {number} is now {now} (it was {was}).")))
    }

    /// `macro move NAME N to M`: step N of the macro becomes step M, the steps between closing up.
    fn macro_move(&mut self, name: &str, from: usize, to: usize) -> Result<Reply, String> {
        let index = self.with_named("macro", name, |_| self.macro_names())?;
        if let Some(kept) = self.startup_macro_kept(index) {
            return Ok(kept);
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let made = &mut state.macros[index];
        let (count, name) = (made.actions.len(), made.name.clone());
        let (place, target) = (step_place(&name, count, from)?, step_place(&name, count, to)?);
        if !made.move_step(place, target) {
            return Ok(Reply::done(format!("{name}: step {from} is there already.")));
        }
        state.macros_changed = true;
        let step = state.macros[index].actions[target].clone();
        Ok(Reply::done(format!("{name}: {} is now step {to}.", self.action_words(&step))))
    }

    /// One step of a macro, as words: the slide-action vocabulary.
    fn parse_step(&self, step: &str) -> Result<ShowAction, String> {
        let words: Vec<&str> = step.split_whitespace().collect();
        let rest = |from: usize| words.get(from..).map(|w| w.join(" ")).unwrap_or_default();
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        // By its id (`#ID`) too: each is given its things' names and ids.
        let named = |kind: &str, (names, ids): (Vec<String>, Vec<sp_model::Uuid>), typed: String| {
            find_by_id(kind, &names, &ids, &typed)
        };
        let first = words.first().map(|w| w.to_lowercase()).unwrap_or_default();
        let second = words.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        match (first.as_str(), second.as_str()) {
            ("clear", what) => Ok(ShowAction::Clear { what: clear_word(what)? }),
            ("show" | "hide", "message") => {
                let at = named("message", state.messages.iter().map(|m| (m.name.clone(), m.id)).unzip(), rest(2))?;
                Ok(ShowAction::Message { id: state.messages[at].id, show: first == "show" })
            }
            ("show" | "hide", "prop") => {
                let at = named("prop", state.props.iter().map(|p| (p.name.clone(), p.id)).unzip(), rest(2))?;
                Ok(ShowAction::Prop { id: state.props[at].id, show: first == "show" })
            }
            ("start" | "stop" | "reset", "timer") => {
                let at = named("timer", state.timers.iter().map(|t| (t.name.clone(), t.id)).unzip(), rest(2))?;
                let act = match first.as_str() {
                    "start" => TimerDo::Start,
                    "stop" => TimerDo::Stop,
                    _ => TimerDo::Reset,
                };
                Ok(ShowAction::Timer { id: state.timers[at].id, act })
            }
            ("audience", "on" | "off") => Ok(ShowAction::Audience { on: second == "on" }),
            ("song", _) => {
                let at = self.find_song_as_is(&rest(1))?;
                let key = state.song_keys.get(at).cloned().ok_or("That song can't be gone to.")?;
                Ok(ShowAction::Song { key })
            }
            // A media item by its id, its number or its name, as the media commands take it.
            ("media", _) => {
                let at = crate::control::find_media(self.show.media(), &rest(1))?;
                Ok(ShowAction::Media { id: self.show.media()[at].id })
            }
            // `announce media ITEM`, `announce media-playlist NAME`, `announce SONG`.
            ("announce", "media") if words.len() > 2 => {
                let at = crate::control::find_media(self.show.media(), &rest(2))?;
                Ok(ShowAction::Announce { what: sp_model::Announced::Media { id: self.show.media()[at].id } })
            }
            ("announce", "media-playlist") => {
                let at = named(
                    "media playlist",
                    state.media_playlists.iter().map(|p| (p.name.clone(), p.id)).unzip(),
                    rest(2),
                )?;
                Ok(ShowAction::Announce {
                    what: sp_model::Announced::MediaPlaylist { id: state.media_playlists[at].id },
                })
            }
            ("canva", "sync") => Ok(ShowAction::CanvaSync),
            // `version usual`, `version NAME`, `version NAME keep` (kept until switched back).
            ("version", "usual" | "off") => Ok(ShowAction::Version { id: None, keep: false }),
            ("version", _) => {
                let keep = words.last().is_some_and(|w| w.eq_ignore_ascii_case("keep"));
                let name = words.get(1..words.len() - usize::from(keep)).map(|w| w.join(" ")).unwrap_or_default();
                let at = named("version", state.versions.iter().map(|v| (v.name.clone(), v.id)).unzip(), name)?;
                Ok(ShowAction::Version { id: Some(state.versions[at].id), keep })
            }
            ("announce", _) => {
                let at = self.find_song_as_is(&rest(1))?;
                let key = state.song_keys.get(at).cloned().ok_or("That song can't be played as announcements.")?;
                Ok(ShowAction::Announce { what: sp_model::Announced::Song { key } })
            }
            _ => Err(format!("{step}: not a step SoftPresenter knows.")),
        }
    }

    /// `audio add|next|previous|shuffle|through|crossfade|playlist …`; `None` for another word.
    pub(crate) fn ctl_audio_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "add" => self.audio_add(words),
            "next" => self.audio_step(true),
            "previous" | "prev" | "back" => self.audio_step(false),
            "shuffle" | "through" | "loop" => {
                let on = match words.first().map(|w| w.to_lowercase()).as_deref() {
                    Some("on") => Ok(true),
                    Some("off") => Ok(false),
                    _ => Err(format!("audio {word} on|off")),
                };
                on.and_then(|on| {
                    let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                    let said = match word.as_str() {
                        "shuffle" => {
                            state.audio.shuffle = on;
                            if on {
                                "Tracks play in a random order, each once before any plays again."
                            } else {
                                "Tracks play in order."
                            }
                        }
                        "loop" => {
                            state.audio.looping = on;
                            match (on, state.audio.through) {
                                (true, true) => "The playlist goes round: after the last track, the first plays again.",
                                (true, false) => {
                                    "The track playing plays again at its end (Play through is off, so it doesn't go on to the next)."
                                }
                                (false, true) => "The audio stops after the last track.",
                                (false, false) => "Each track stops at its end.",
                            }
                        }
                        _ => {
                            state.audio.through = on;
                            match (on, state.audio.looping) {
                                (true, true) => "After a track, the next one plays, and after the last, the first.",
                                (true, false) => "After a track, the next one plays, up to the last.",
                                (false, true) => "Each track plays again at its end (Loop is on).",
                                (false, false) => "Each track stops at its end.",
                            }
                        }
                    };
                    state.audio_changed = true;
                    Ok(Reply::done(said))
                })
            }
            "crossfade" => {
                let seconds = words
                    .first()
                    .and_then(|w| w.trim_end_matches('s').parse::<f32>().ok())
                    .filter(|s| (0.0..=12.0).contains(s));
                match seconds {
                    Some(seconds) => {
                        self.with_state(|state| {
                            state.audio.crossfade = seconds;
                            state.audio_changed = true;
                        });
                        Ok(Reply::done(if seconds == 0.0 {
                            "No crossfade: each track starts as the one before ends.".to_owned()
                        } else {
                            format!("The next track fades in over the last {seconds} s of the one before.")
                        }))
                    }
                    None => Err("audio crossfade SECONDS   (0 to 12)".to_owned()),
                }
            }
            "playlist" => match self.audio_playlist_more(words) {
                Some(done) => done,
                None => self.audio_playlist(words),
            },
            "track" => self.audio_track(words),
            "playlists" => {
                let state = self.running.as_ref().map(|r| &r.home_state);
                let names: Vec<String> = state
                    .map(|s| {
                        s.audio.playlists.iter().map(|p| format!("{} ({} tracks)", p.name, p.tracks.len())).collect()
                    })
                    .unwrap_or_default();
                Ok(Reply::with(crate::control::numbered(&names), serde_json::json!(names)))
            }
            _ => return None,
        };
        Some(result)
    }

    fn audio_add(&mut self, words: &[String]) -> Result<Reply, String> {
        self.only_at_the_computer(crate::remote::policy::AtComputer::AudioTracks)?;
        let (files, playlist) = split_at_word(words, "to");
        if files.is_empty() {
            return Err("audio add FILE… [to PLAYLIST]".to_owned());
        }
        let mut tracks = Vec::new();
        let mut refused = Vec::new();
        for file in files {
            let path = PathBuf::from(file);
            let name = path.file_name().map_or_else(|| file.clone(), |n| n.to_string_lossy().into_owned());
            if !path.is_file() {
                refused.push(format!("{name} isn't there"));
            } else if !crate::audio::is_audio(&path) {
                refused.push(format!("{name} isn't a sound"));
            } else {
                tracks.push(crate::audio::Track::of(path));
            }
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if tracks.is_empty() {
            return Err(refused.join("; ") + ".");
        }
        if state.audio.playlists.is_empty() {
            state.audio.playlists.push(crate::audio::Playlist::new(crate::audio::first_name()));
        }
        let at = match playlist {
            Some(typed) => {
                let names: Vec<String> = state.audio.playlists.iter().map(|p| p.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = state.audio.playlists.iter().map(|p| p.id).collect();
                find_by_id("audio playlist", &names, &ids, &typed)?
            }
            None => state.audio.current.min(state.audio.playlists.len() - 1),
        };
        let names: Vec<String> = tracks.iter().map(|t| t.name.clone()).collect();
        // Each is looked at as playing it would (several at once, FFmpeg's look being slower):
        // one that can't be played is added all the same, and said.
        let warnings: Vec<String> = tracks
            .chunks(8)
            .flat_map(|some| {
                std::thread::scope(|scope| {
                    let looks: Vec<_> =
                        some.iter().map(|track| scope.spawn(|| crate::audio::check(&track.path).err())).collect();
                    looks.into_iter().filter_map(|look| look.join().ok().flatten()).collect::<Vec<String>>()
                })
            })
            .collect();
        state.audio.playlists[at].tracks.extend(tracks);
        state.audio_changed = true;
        let mut text = format!("Added to {}: {}.", state.audio.playlists[at].name, names.join(", "));
        if !refused.is_empty() {
            text.push_str(&format!(" Not added: {}.", refused.join("; ")));
        }
        for warning in warnings {
            text.push_str(&format!(" Warning: {warning}"));
        }
        Ok(Reply::done(text))
    }

    fn audio_step(&mut self, forward: bool) -> Result<Reply, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let playing = state.audio_playing.track.ok_or("No track is playing.")?;
        // Back, as the Audio tab's Previous: more than three seconds in, the track starts again.
        let position = self.player.playing().position;
        if !forward && let Some(restart) = crate::home::AudioRequest::previous_restarts(position) {
            let name = state.audio.track(playing).map_or_else(|| "the track".to_owned(), |track| track.name.clone());
            self.with_state(|state| state.audio_request = Some(restart));
            self.handle_audio();
            return Ok(Reply::done(format!("Back to the start of {name}.")));
        }
        let (list, at) = state.audio.place_of(playing).ok_or("The track playing isn't in a playlist.")?;
        let tracks = &list.tracks;
        if tracks.is_empty() {
            return Err("The track playing isn't in a playlist.".to_owned());
        }
        // Forward as the Next key goes (with shuffle, the next of this time round's order);
        // back, the one before in the playlist.
        let pick = |count: usize| (sp_model::Uuid::new_v4().as_u128() % count as u128) as usize;
        let next = match forward {
            true => state.audio.next_by_hand(playing, pick),
            false => Some(&tracks[(at + tracks.len() - 1) % tracks.len()]),
        };
        let next = next.ok_or("The track playing isn't in a playlist.")?;
        let (id, name) = (next.id, next.name.clone());
        self.with_state(|state| state.audio_request = Some(crate::home::AudioRequest::Play(id)));
        self.handle_audio();
        self.audio_outcome(id)?;
        Ok(Reply::done(format!("Playing {name}.")))
    }

    fn audio_playlist(&mut self, words: &[String]) -> Result<Reply, String> {
        let usage = "audio playlist new NAME | audio playlist delete NAME | audio playlist use NAME | audio playlist rename NAME to NEW";
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        match words.first().map(|w| w.to_lowercase()).as_deref() {
            Some("new") => {
                let name = words[1..].join(" ");
                if name.trim().is_empty() {
                    return Err(usage.to_owned());
                }
                if state.audio.playlists.iter().any(|p| p.name.eq_ignore_ascii_case(name.trim())) {
                    return Err(format!("There is an audio playlist called {} already.", name.trim()));
                }
                state.audio.playlists.push(crate::audio::Playlist::new(name.trim().to_owned()));
                state.audio_changed = true;
                Ok(Reply::done(format!("Made the audio playlist {}.", name.trim())))
            }
            // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
            Some("delete") => {
                let (_, name) = wants_yes(&words[1..]);
                let names: Vec<String> = state.audio.playlists.iter().map(|p| p.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = state.audio.playlists.iter().map(|p| p.id).collect();
                let at = find_by_id("audio playlist", &names, &ids, &name.join(" "))?;
                if !state.delete_audio_playlist(at) {
                    return Err(format!("{} is the only audio playlist; there is always one.", names[at]));
                }
                Ok(Reply::done(format!("Deleted the audio playlist {}; the sound files stay.", names[at])))
            }
            _ => Err(usage.to_owned()),
        }
    }

    /// `media-playlist new|add|remove|items|off|on|seconds|item-seconds|follow|delete …`; `None`
    /// for another word.
    pub(crate) fn ctl_media_playlist_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "new" => {
                let name = words.join(" ");
                match self.running.as_mut().map(|r| &mut r.home_state) {
                    _ if name.trim().is_empty() => Err("media-playlist new NAME".to_owned()),
                    Some(state) if state.media_playlists.iter().any(|p| p.name.eq_ignore_ascii_case(name.trim())) => {
                        Err(format!("There is a media playlist called {} already.", name.trim()))
                    }
                    Some(state) => {
                        state.media_playlists.push(crate::media::Playlist::new(name.trim().to_owned()));
                        state.media_playlists_changed = true;
                        Ok(Reply::done(format!("Made the media playlist {}.", name.trim())))
                    }
                    None => Err("The app isn't ready.".to_owned()),
                }
            }
            "add" | "remove" => {
                let keyword = if word == "add" { "to" } else { "from" };
                match split_at_word(words, keyword) {
                    (items, Some(list)) if !items.is_empty() => self.media_playlist_items(items, &list, word == "add"),
                    _ => Err(format!(
                        "media-playlist {word} ITEM… {keyword} PLAYLIST   (media bin items by name; quote names with spaces)"
                    )),
                }
            }
            "items" if !words.is_empty() => self.media_playlist_listed(&words.join(" ")),
            "off" | "on" => match split_at_word(words, "in") {
                (items, Some(list)) if !items.is_empty() => self.media_playlist_switch(items, &list, word == "off"),
                _ => Err(format!(
                    "media-playlist {word} ITEM… in PLAYLIST   (media bin items by name; quote names with spaces)"
                )),
            },
            "seconds" => match words {
                [name @ .., seconds] if !name.is_empty() => self.media_playlist_seconds(&name.join(" "), &[], seconds),
                _ => Err("media-playlist seconds PLAYLIST N|usual   (how long it shows each picture)".to_owned()),
            },
            "item-seconds" => match words {
                [rest @ .., seconds] => match split_at_word(rest, "in") {
                    (items, Some(list)) if !items.is_empty() => self.media_playlist_seconds(&list, items, seconds),
                    _ => Err("media-playlist item-seconds ITEM… in PLAYLIST N|usual".to_owned()),
                },
                [] => Err("media-playlist item-seconds ITEM… in PLAYLIST N|usual".to_owned()),
            },
            "follow" => match words {
                [name @ .., folder] if !name.is_empty() => self.media_playlist_follow(&name.join(" "), folder),
                _ => Err("media-playlist follow PLAYLIST FOLDER|off".to_owned()),
            },
            "delete" => {
                let (yes, name) = wants_yes(words);
                self.with_named("media playlist", &name.join(" "), |state| state.media_playlists.iter().map(|p| p.name.clone()).collect())
                    .and_then(|at| {
                        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                        let name = state.media_playlists[at].name.clone();
                        if !yes {
                            return Err(format!("This deletes the media playlist {name} (its pictures and videos stay in the bin). Add --yes to do it."));
                        }
                        state.media_playlists.remove(at);
                        state.media_playlists_changed = true;
                        Ok(Reply::done(format!("Deleted the media playlist {name}.")))
                    })
            }
            _ => return None,
        };
        Some(result)
    }

    fn media_playlist_items(&mut self, items: &[String], list: &str, add: bool) -> Result<Reply, String> {
        let at = self.with_named("media playlist", list, |state| {
            state.media_playlists.iter().map(|p| p.name.clone()).collect()
        })?;
        let names: Vec<String> = self.show.media().iter().map(|m| m.name.clone()).collect();
        let mut picked = Vec::new();
        for typed in items {
            let index = crate::control::find_media(self.show.media(), typed)?;
            picked.push((self.show.media()[index].path.clone(), names[index].clone()));
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let playlist = &mut state.media_playlists[at];
        let mut done = Vec::new();
        for (path, name) in picked {
            if playlist.has(&path) != add {
                playlist.toggle(&path);
                done.push(name);
            }
        }
        let list = playlist.name.clone();
        if done.is_empty() {
            return Err(format!(
                "Nothing changed: {}.",
                if add { format!("in {list} already") } else { format!("not in {list}") }
            ));
        }
        state.media_playlists_changed = true;
        Ok(Reply::done(if add {
            format!("Added to {list}: {}.", done.join(", "))
        } else {
            format!("Took out of {list}: {}.", done.join(", "))
        }))
    }

    /// `media-playlist items NAME`: what is in it, in the order it plays, with what is switched
    /// off and how long each picture is shown, and each video with a time of its own.
    fn media_playlist_listed(&mut self, name: &str) -> Result<Reply, String> {
        let at = self.with_named("media playlist", name, |state| {
            state.media_playlists.iter().map(|p| p.name.clone()).collect()
        })?;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let playlist = &state.media_playlists[at];
        let (mut lines, mut items) = (Vec::new(), Vec::new());
        for place in crate::media::playlist_places(&playlist.files, self.show.media()) {
            let item = &self.show.media()[place];
            let (video, off) = (crate::media::is_video(&item.path), playlist.is_off(&item.path));
            // A picture's time (its own, or the playlist's); a video's own, without which it
            // plays to its end.
            let own = playlist.own_seconds(&item.path);
            let seconds = if video { own } else { Some(playlist.picture_seconds(&item.path)) };
            let time = match seconds {
                Some(seconds) if video => format!("{seconds} s, or to its end"),
                Some(seconds) => format!("{seconds} s"),
                None => "to its end".to_owned(),
            };
            lines.push(format!("{}  {time}{}", item.name, if off { "  (off)" } else { "" }));
            items.push(serde_json::json!({
                "name": item.name, "id": item.id, "kind": if video { "video" } else { "picture" },
                "off": off, "seconds": seconds, "own_seconds": own,
            }));
        }
        let seconds = playlist.seconds.unwrap_or(crate::media::PICTURE_SECONDS);
        let text = format!("{}: each picture {seconds} s\n{}", playlist.name, crate::control::numbered(&lines));
        Ok(Reply::with(text, serde_json::json!({"playlist": playlist.name, "seconds": seconds, "items": items})))
    }

    /// `media-playlist off|on ITEM… in NAME`: switches items of it off (passed over when it
    /// plays, and still in it) or on again.
    fn media_playlist_switch(&mut self, items: &[String], list: &str, off: bool) -> Result<Reply, String> {
        let at = self.with_named("media playlist", list, |state| {
            state.media_playlists.iter().map(|p| p.name.clone()).collect()
        })?;
        let mut picked = Vec::new();
        for typed in items {
            let index = crate::control::find_media(self.show.media(), typed)?;
            picked.push((self.show.media()[index].path.clone(), self.show.media()[index].name.clone()));
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let playlist = &mut state.media_playlists[at];
        let list = playlist.name.clone();
        if let Some((_, name)) = picked.iter().find(|(path, _)| !playlist.has(path)) {
            return Err(format!("{name} isn't in the media playlist {list}."));
        }
        let done: Vec<String> =
            picked.into_iter().filter(|(path, _)| playlist.set_off(path, off)).map(|(_, name)| name).collect();
        if done.is_empty() {
            return Err(format!("Nothing changed: {} in {list} already.", if off { "off" } else { "on" }));
        }
        state.media_playlists_changed = true;
        Ok(Reply::done(if off {
            format!("Off in {list} (passed over when it plays): {}.", done.join(", "))
        } else {
            format!("On again in {list}: {}.", done.join(", "))
        }))
    }

    /// `media-playlist seconds NAME N|usual` (how long the playlist shows each picture) and
    /// `media-playlist item-seconds ITEM… in NAME N|usual` (pictures and videos with a time of
    /// their own; `usual` gives a picture the playlist's time again and has a video play to its
    /// end).
    fn media_playlist_seconds(&mut self, list: &str, items: &[String], typed: &str) -> Result<Reply, String> {
        let longest = crate::media::LONGEST_PICTURE;
        let seconds = match typed.parse::<u32>() {
            _ if typed.eq_ignore_ascii_case("usual") => None,
            Ok(seconds) if (1..=longest).contains(&seconds) => Some(seconds),
            _ => {
                return Err(format!(
                    "An item's time is a whole number of seconds from 1 to {longest}, or usual, not {typed}."
                ));
            }
        };
        let at = self.with_named("media playlist", list, |state| {
            state.media_playlists.iter().map(|p| p.name.clone()).collect()
        })?;
        let mut picked = Vec::new();
        for typed in items {
            let index = crate::control::find_media(self.show.media(), typed)?;
            let item = &self.show.media()[index];
            picked.push((item.path.clone(), item.name.clone()));
        }
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let playlist = &mut state.media_playlists[at];
        let list = playlist.name.clone();
        if let Some((_, name)) = picked.iter().find(|(path, _)| !playlist.has(path)) {
            return Err(format!("{name} isn't in the media playlist {list}."));
        }
        if picked.is_empty() {
            playlist.seconds = seconds;
            state.media_playlists_changed = true;
            let seconds = seconds.unwrap_or(crate::media::PICTURE_SECONDS);
            return Ok(Reply::done(format!("{list} shows each picture for {seconds} seconds.")));
        }
        let usual = playlist.seconds.unwrap_or(crate::media::PICTURE_SECONDS);
        let names = |video: bool| -> Vec<String> {
            let of_kind = picked.iter().filter(|(path, _)| crate::media::is_video(path) == video);
            of_kind.map(|(_, name)| name.clone()).collect()
        };
        let (pictures, videos) = (names(false), names(true));
        for (path, _) in &picked {
            playlist.set_own_seconds(path, seconds);
        }
        state.media_playlists_changed = true;
        // Said for each kind picked: a video's time is the most it is shown.
        let mut said = Vec::new();
        match seconds {
            Some(seconds) => {
                if !pictures.is_empty() {
                    said.push(format!("In {list}, shown for {seconds} seconds: {}.", pictures.join(", ")));
                }
                if !videos.is_empty() {
                    let names = videos.join(", ");
                    said.push(format!(
                        "In {list}, shown for {seconds} seconds, or to its end if that comes first: {names}."
                    ));
                }
            }
            None => {
                if !pictures.is_empty() {
                    let names = pictures.join(", ");
                    said.push(format!("In {list}, shown for the playlist's {usual} seconds again: {names}."));
                }
                if !videos.is_empty() {
                    said.push(format!("In {list}, played to its end again: {}.", videos.join(", ")));
                }
            }
        }
        Ok(Reply::done(said.join(" ")))
    }

    fn media_playlist_follow(&mut self, name: &str, folder: &str) -> Result<Reply, String> {
        let at = self.with_named("media playlist", name, |state| {
            state.media_playlists.iter().map(|p| p.name.clone()).collect()
        })?;
        let following = if folder.eq_ignore_ascii_case("off") {
            None
        } else {
            self.only_at_the_computer(crate::remote::policy::AtComputer::FollowFolder)?;
            let path = PathBuf::from(folder);
            if !path.is_dir() {
                return Err(format!("There is no folder {folder}."));
            }
            Some(path)
        };
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let list = state.media_playlists[at].name.clone();
        state.media_playlists[at].folder = following.clone();
        state.media_playlists_changed = true;
        if following.is_some() {
            self.check_folders(true);
        }
        Ok(Reply::done(match following {
            Some(path) => format!(
                "{list} follows {}: its pictures and videos come and go with the folder's.",
                path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
            ),
            None => format!("{list} no longer follows a folder."),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn a_macros_name_is_told_from_its_steps() {
        let names: Vec<String> = ["Macro 1", "Start service", "Before service"].map(str::to_owned).to_vec();
        let at = |text: &str, numbered: bool| steps_start(&words(text), &names, numbered);
        // macro add NAME STEP…
        assert_eq!(at("Before service announce media-playlist Loop", false), Some(2));
        assert_eq!(at("Opening canva sync", false), Some(1));
        assert_eq!(at("Start service clear all then start timer Sermon", false), Some(2), "a step word in the name");
        assert_eq!(at("Macro 1 show prop Logo", false), Some(2));
        assert_eq!(at("clear all", false), None, "a name is needed");
        // macro step NAME N STEP: the number just before the step.
        assert_eq!(at("Macro 1 2 show prop Logo", true), Some(3), "a number in the name");
        assert_eq!(at("Start service 1 hide message Phones", true), Some(3));
        assert_eq!(at("Opening show prop Logo", true), None, "no step number");
        assert_eq!(at("3 show prop Logo", true), None, "no name");
        assert_eq!(step_texts(&words("clear all then start timer Sermon")), ["clear all", "start timer Sermon"]);
        assert_eq!(
            step_texts(&["audience off; song Amazing Grace".to_owned()]),
            ["audience off", "song Amazing Grace"]
        );
    }

    #[test]
    fn a_clear_step_can_stop_the_audio_and_take_the_announcements_off() {
        assert_eq!(clear_word(""), Ok(ClearWhat::All));
        assert_eq!(clear_word("audio"), Ok(ClearWhat::Audio));
        assert_eq!(clear_word("announcements"), Ok(ClearWhat::Announcements));
        assert_eq!(clear_word("announcement"), Ok(ClearWhat::Announcements));
        let said = clear_word("lights").unwrap_err();
        assert!(said.contains("audio or announcements"), "{said}");
    }

    #[test]
    fn macro_move_reads_which_step_and_where_it_goes() {
        assert_eq!(parse_move(&words("Macro 1 3 to 1")), Some(("Macro 1".to_owned(), 3, 1)));
        assert_eq!(parse_move(&words("Opening 1 TO 4")), Some(("Opening".to_owned(), 1, 4)));
        assert_eq!(parse_move(&words("Opening 3 1")), None, "to is needed");
        assert_eq!(parse_move(&words("3 to 1")), None, "a name is needed");
        assert_eq!(parse_move(&words("Opening three to 1")), None);
        assert_eq!(step_place("Opening", 3, 3), Ok(2));
        assert_eq!(step_place("Opening", 3, 4), Err("Opening has 3 steps; there is no step 4.".to_owned()));
        assert_eq!(step_place("Opening", 1, 0), Err("Opening has 1 step; there is no step 0.".to_owned()));
    }

    #[test]
    fn lengths_and_times_of_day_are_read_as_people_write_them() {
        assert_eq!(parse_length("5:00").unwrap(), 300);
        assert_eq!(parse_length("1:15:00").unwrap(), 4500);
        assert_eq!(parse_length("30").unwrap(), 1800);
        assert!(parse_length("5:75").is_err());
        assert!(parse_length("0").is_err());
        assert!(parse_length("soon").is_err());
        assert_eq!(parse_time_of_day("10:30", &TimeForm::default()).unwrap(), (10, 30, 0));
        assert_eq!(parse_time_of_day("10:30pm", &TimeForm::default()).unwrap(), (22, 30, 0));
        assert_eq!(parse_time_of_day("12am", &TimeForm::default()).unwrap(), (0, 0, 0));
        assert_eq!(parse_time_of_day("12:15pm", &TimeForm::default()).unwrap(), (12, 15, 0));
        let twelve = TimeForm { twelve: true, ..TimeForm::default() };
        let words = ["to", "11:00", "pm"].map(str::to_owned);
        let kind = parse_kind(&words, &twelve).unwrap();
        assert_eq!(kind, crate::timers::Kind::CountdownTo { hour: 23, minute: 0, second: 0 });
        assert_eq!(kind_words(&kind, &twelve), "counts down to 11:00 PM");
        assert_eq!(kind_words(&kind, &TimeForm::default()), "counts down to 23:00");
        assert!(parse_time_of_day("25:00", &TimeForm::default()).is_err());
        assert!(parse_time_of_day("13pm", &TimeForm::default()).is_err());
    }
}
