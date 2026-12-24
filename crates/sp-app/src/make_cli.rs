//! Command-line commands for making things: timers, messages, props, macros, audio tracks and
//! playlists, and media playlists. Each changes what the window's own editors change, marks it
//! to be saved as they do, and says what it did.

use std::path::PathBuf;

use sp_model::{ClearWhat, ShowAction, TimerDo};

use crate::clock::TimeForm;
use crate::commands::ids::find as find_by_id;
use crate::control::Reply;

/// Splits `words … KEYWORD more words` at the last KEYWORD.
pub(crate) fn split_at_word<'a>(words: &'a [String], keyword: &str) -> (&'a [String], Option<String>) {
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
pub(crate) fn parse_kind(words: &[String], form: &TimeForm) -> Result<crate::timers::Kind, String> {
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

/// The same with the days of the week a countdown to a time of day may have: `to 10:00 on sun,wed`.
/// `None` for the days when none are said.
pub(crate) fn parse_counts(
    words: &[String],
    form: &TimeForm,
) -> Result<(crate::timers::Kind, Option<crate::timers::Days>), String> {
    let to = words.first().is_some_and(|word| ["to", "until"].contains(&word.to_lowercase().as_str()));
    match words.iter().position(|word| word.eq_ignore_ascii_case("on")).filter(|_| to) {
        Some(on) => Ok((parse_kind(&words[..on], form)?, Some(crate::timers::Days::read(&words[on + 1..])?))),
        None => Ok((parse_kind(words, form)?, None)),
    }
}

/// What a timer counts, in English: "counts down to 10:30 on Sunday, Wednesday".
pub(crate) fn counts_words(kind: &crate::timers::Kind, days: crate::timers::Days, form: &TimeForm) -> String {
    let said = kind_words(kind, form);
    if days.is_empty() { said } else { format!("{said} on {}", days.in_english()) }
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

pub(crate) fn wants_yes(words: &[String]) -> (bool, Vec<String>) {
    (words.iter().any(|w| w == "--yes"), words.iter().filter(|w| *w != "--yes").cloned().collect())
}

/// How `prop new` is used.
pub(crate) const PROP_NEW_USAGE: &str = "prop new NAME [PICTURE]   (words of its name, or a picture filling it)";

/// The refusal of a new prop whose name another has, whatever its case; `None` when none has.
pub(crate) fn prop_name_taken(state: &crate::home::HomeState, name: &str) -> Option<String> {
    let taken = state.props.iter().any(|prop| prop.name.eq_ignore_ascii_case(name));
    taken.then(|| format!("There is a prop called {name} already."))
}

/// What `prop new` answers.
pub(crate) fn prop_made(name: &str, showing: &str) -> String {
    format!("Made the prop {name}, showing {showing}.")
}

/// What `prop set` sets: which prop (its place), a new name, whether it clears itself after so
/// many seconds (`None` inside: it stays), and a picture.
pub(crate) type PropSettings<P> = (usize, Option<String>, Option<Option<u32>>, Option<P>);

/// `prop set`'s words, `PROP key=value…`, read and checked in the order they are typed, so a wrong
/// one changes nothing: the prop is found with `named`, and each `picture=` with `picture`.
pub(crate) fn prop_settings<P>(
    words: &[String],
    named: impl Fn(&str) -> Result<usize, String>,
    picture: impl Fn(&str) -> Result<P, String>,
) -> Result<PropSettings<P>, String> {
    let usage = "prop set PROP name=NAME | clears=SECONDS|on|off | picture=ITEM   (quote a setting with spaces)";
    let at = words.iter().position(|w| crate::commands::objects::is_setting(w)).filter(|at| *at > 0).ok_or(usage)?;
    let index = named(&words[..at].join(" "))?;
    let (mut name, mut clears, mut shows) = (None, None, None);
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
            "picture" if !value.trim().is_empty() => shows = Some(picture(value.trim())?),
            other => return Err(format!("{other} isn't a prop setting: name, clears, picture.")),
        }
    }
    Ok((index, name, clears, shows))
}

/// Puts a prop's new name and when it clears itself, to be saved: what each did, in words.
pub(crate) fn prop_settled(
    state: &mut crate::home::HomeState,
    at: usize,
    name: Option<String>,
    clears: Option<Option<u32>>,
) -> Vec<String> {
    let Some(prop) = state.props.get_mut(at) else { return Vec::new() };
    let mut said = Vec::new();
    if let Some(name) = name {
        said.push(format!("now called {name}"));
        prop.name = name;
    }
    if let Some(clears) = clears {
        prop.auto_clear = clears;
        said.push(clears.map_or("stays until it is hidden".to_owned(), |s| format!("clears itself after {s} s")));
    }
    state.props_changed = true;
    said
}

/// What `prop set` answers for the prop with this id, called `was` before: what was done, and
/// that a prop on screen shows it only when it is next shown.
pub(crate) fn prop_set_reply(state: &crate::home::HomeState, id: sp_model::Uuid, was: &str, said: &[String]) -> Reply {
    let mut text = format!("The prop {was}: {}.", said.join(", "));
    if state.props_live.iter().any(|(shown, _)| shown.id == id) {
        text.push_str(" It is on screen: it shows the change when it is next shown.");
    }
    Reply::done(text)
}

/// `prop set PROP picture=ITEM …` carried out, once the picture is there; `picture` gives it (its file
/// is kept only then). Refused, with nothing changed, when the picture would take away what is typed
/// in, picked or renamed of the prop in the editor.
fn prop_set_to_picture(
    state: &mut crate::home::HomeState,
    id: sp_model::Uuid,
    name: Option<String>,
    clears: Option<Option<u32>>,
    picture: impl FnOnce() -> crate::images::Imported,
) -> Result<Reply, String> {
    use crate::placing::{Onto, Put, put_media_in};
    let index = state.props.iter().position(|prop| prop.id == id).ok_or("That prop is gone.")?;
    let was = state.props[index].name.clone();
    // The picture becomes all the prop shows: every object it has now goes.
    state.keeps_box_of_item(id, &was, &sp_model::Slide::new(Vec::new()))?;
    if put_media_in(state, Onto::WholeProp(id), false, None, || vec![picture()]) != Put::Done {
        return Err("That prop is gone.".to_owned());
    }
    let mut said = prop_settled(state, index, name, clears);
    said.push("shows the picture".to_owned());
    Ok(prop_set_reply(state, id, &was, &said))
}

/// The first words of the steps `macro add` and `macro step` take.
const STEP_WORDS: [&str; 12] =
    ["clear", "show", "hide", "start", "stop", "reset", "audience", "song", "media", "announce", "canva", "version"];

/// Where the steps begin in `macro add NAME STEP…`, or in `macro step NAME N STEP…` when
/// `numbered` (N just before them): the place of the first step's first word. The name is at
/// least one word, and may hold a step word or a number itself ("Start service", "Macro 1"): a
/// place where the words before it are a macro's name (among `names`) is taken first, then the
/// first place that fits.
pub(crate) fn steps_start(words: &[String], names: &[String], numbered: bool) -> Option<usize> {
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
pub(crate) fn step_texts(words: &[String]) -> Vec<String> {
    let joined = words
        .iter()
        .map(|w| if w.eq_ignore_ascii_case("then") { ";" } else { w.as_str() })
        .collect::<Vec<_>>()
        .join(" ");
    joined.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// `macro move NAME N to M`: the macro's name, the step's number now and the number it is to
/// have.
pub(crate) fn parse_move(words: &[String]) -> Option<(String, usize, usize)> {
    match words {
        [name @ .., from, to, place] if !name.is_empty() && to.eq_ignore_ascii_case("to") => {
            Some((name.join(" "), from.parse().ok()?, place.parse().ok()?))
        }
        _ => None,
    }
}

/// The place (counting from 0) of step `number` (counting from 1) in a macro of `count` steps,
/// or what to say when it has no such step.
pub(crate) fn step_place(name: &str, count: usize, number: usize) -> Result<usize, String> {
    if (1..=count).contains(&number) {
        return Ok(number - 1);
    }
    let plural = if count == 1 { "" } else { "s" };
    Err(format!("{name} has {count} step{plural}; there is no step {number}."))
}

impl crate::App {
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
            "message" => state.messages.iter().map(|message| message.id).collect(),
            "prop" => state.props.iter().map(|prop| prop.id).collect(),
            "media playlist" => state.media_playlists.iter().map(|playlist| playlist.id).collect(),
            _ => Vec::new(),
        };
        find_by_id(kind, &names(state), &ids, typed)
    }

    /// `message set NAME key=value…`: a message's words, how long it stays, its name, its look.
    pub(crate) fn message_set(&mut self, words: &[String]) -> Result<Reply, String> {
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

    /// The prop commands not on plan and apply: `prop new NAME PICTURE` and `prop set PROP
    /// picture=ITEM`, and words that fit no row of the rest (`commands::props`; `prop link PROP
    /// OBJECT …` is in `commands::values`); `None` for another word.
    pub(crate) fn ctl_prop_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            // A picture's prop, or a name of several words, which could end in a picture's file.
            "new" if words.len() > 1 => self.prop_new(words),
            // `picture=`, which copies the picture into the app as it reads it.
            "set" => self.prop_set(words),
            "new" | "delete" | "rename" | "duplicate" | "move" | "show" | "hide" => {
                crate::commands::props::without_a_row(self, args)
            }
            _ => return None,
        };
        Some(result)
    }

    /// The prop the words name, at its place in the list.
    pub(crate) fn prop_named(&self, typed: &str) -> Result<usize, String> {
        self.with_named("prop", typed, |state| state.props.iter().map(|p| p.name.clone()).collect())
    }

    /// `prop set PROP key=value…`: the Props tab's settings for a prop: `name=`, `clears=SECONDS|off`
    /// (Clears itself; `on` is the switch's 30 seconds) and `picture=ITEM`, a picture of the media
    /// bin that becomes all the prop shows (one step for undo, as the tab's Picture is). Nothing is
    /// changed when one setting is wrong. A prop on screen shows the change when it is next shown.
    fn prop_set(&mut self, words: &[String]) -> Result<Reply, String> {
        let named = |typed: &str| self.prop_named(typed);
        let (index, name, clears, picture) = prop_settings(words, named, |typed| {
            let media = self.show.media();
            let item = crate::control::find_media(media, typed)?;
            if crate::media::is_video(&media[item].path) {
                return Err(format!("{} is a video: a prop's picture is a picture.", media[item].name));
            }
            Ok(media[item].clone())
        })?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let prop = state.props.get(index).ok_or("That prop is gone.")?;
        let (id, was) = (prop.id, prop.name.clone());
        let Some(item) = picture else {
            let said = prop_settled(state, index, name, clears);
            return Ok(prop_set_reply(state, id, &was, &said));
        };
        state.keeps_box_of_item(id, &was, &sp_model::Slide::new(Vec::new()))?;
        // Copied into the library while the window goes on: all of it is changed once it is there,
        // and the reply waits for it.
        let (called, by) = (item.name.clone(), self.history.by.clone());
        let job = self.bringing.start(
            vec![called.clone()],
            move || crate::images::bring(&item.path, Some(&item.name)),
            move |app, job, brought| {
                let set = app.changed_by(by, |app| app.prop_set_with_picture(job, id, name, clears, brought));
                app.answer_brought(job, set);
            },
        );
        self.with_state(|state| {
            state.picture_choices.insert(id, job);
            state.prop_pictures.coming.insert(id, called);
        });
        self.bringing.reply_due = Some(crate::bringing::Due::copy(job));
        Ok(crate::bringing::being_copied())
    }

    /// `prop set PROP picture=ITEM …` once the picture has come.
    fn prop_set_with_picture(
        &mut self,
        job: u64,
        id: sp_model::Uuid,
        name: Option<String>,
        clears: Option<Option<u32>>,
        brought: Result<crate::images::Brought, String>,
    ) -> Result<Reply, String> {
        let running = self.running.as_mut().ok_or("The app isn't ready.")?;
        running.home_window.request_redraw();
        let state = &mut running.home_state;
        if state.picture_choices.get(&id) != Some(&job) {
            return Err("Another picture was chosen for the prop meanwhile, so nothing was changed.".to_owned());
        }
        state.picture_choices.remove(&id);
        state.prop_pictures.coming.remove(&id);
        let brought = brought?;
        prop_set_to_picture(state, id, name, clears, || brought.keep())
    }

    fn prop_new(&mut self, words: &[String]) -> Result<Reply, String> {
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
            return Err(PROP_NEW_USAGE.to_owned());
        }
        let prop = crate::props::Prop::new(name.trim().to_owned());
        let Some(path) = picture else { return self.add_new_prop(prop, "its name in words") };
        if !crate::media::is_media(&path) || crate::media::is_video(&path) {
            return Err(format!("{} isn't a picture.", path.display()));
        }
        self.no_prop_called(&prop.name)?;
        // Copied into the library while the window goes on: the prop is made once it is there, and
        // the reply waits for it.
        let file = crate::images::source_file_name(&path).into_iter().collect();
        let job = self.bringing.start(
            file,
            move || crate::images::bring(&path, None),
            move |app, job, brought| {
                let made = brought.and_then(|brought| {
                    app.no_prop_called(&prop.name)?;
                    let slide = sp_model::Slide::new(vec![brought.keep().object()]);
                    app.add_new_prop(crate::props::Prop { slide, ..prop }, "a picture")
                });
                if let Some(running) = app.running.as_ref() {
                    running.home_window.request_redraw();
                }
                app.answer_brought(job, made);
            },
        );
        self.bringing.reply_due = Some(crate::bringing::Due::copy(job));
        Ok(crate::bringing::being_copied())
    }

    fn no_prop_called(&self, name: &str) -> Result<(), String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        prop_name_taken(state, name).map_or(Ok(()), Err)
    }

    fn add_new_prop(&mut self, prop: crate::props::Prop, showing: &str) -> Result<Reply, String> {
        self.no_prop_called(&prop.name)?;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        let said = prop_made(&prop.name, showing);
        state.props.push(prop);
        state.props_changed = true;
        Ok(Reply::done(said))
    }

    /// One step of a macro, as words: the slide-action vocabulary.
    pub(crate) fn parse_step(&self, step: &str) -> Result<ShowAction, String> {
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
            // A step names the song alone.
            ("announce", _) if words.iter().any(|word| word.eq_ignore_ascii_case("--slide")) => {
                Err("A macro's step plays a song from its first slide: announce SONG.".to_owned())
            }
            ("announce", _) => {
                let at = self.find_song_as_is(&rest(1))?;
                let key = state.song_keys.get(at).cloned().ok_or("That song can't be played as announcements.")?;
                Ok(ShowAction::Announce { what: sp_model::Announced::Song { key } })
            }
            _ => Err(format!("{step}: not a step SoftPresenter knows.")),
        }
    }

    /// `audio add|next|previous|playlists`, and the usage lines of `audio playlist|track`; `None`
    /// for another word.
    pub(crate) fn ctl_audio_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let word = args.get(1)?.to_lowercase();
        let words = args.get(2..).unwrap_or_default();
        let result = match word.as_str() {
            "add" => self.audio_add(words),
            "next" => self.audio_step(true),
            "previous" | "prev" | "back" => self.audio_step(false),
            // What is left of `audio playlist …` and `audio track …` once their rows are carried
            // out by plan and apply (`commands::media`): their usage lines.
            "playlist" | "track" => match self.running {
                None => Err("The app isn't ready.".to_owned()),
                Some(_) if word == "playlist" => Err("audio playlist new NAME | audio playlist delete NAME | audio playlist use NAME | audio playlist rename NAME to NEW".to_owned()),
                Some(_) => Err("audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK".to_owned()),
            },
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
        // Forward as the Next key goes (with shuffle, the next of this time round's order);
        // back, the one before in the playlist.
        let pick = |count: usize| (sp_model::Uuid::new_v4().as_u128() % count as u128) as usize;
        let next = match forward {
            true => state.audio.next_by_hand(playing, pick),
            false => state.audio.before(playing),
        };
        let next = next.ok_or("The track playing isn't in a playlist.")?;
        let (id, name) = (next.id, next.name.clone());
        self.with_state(|state| state.audio_request = Some(crate::home::AudioRequest::Play(id)));
        self.handle_audio();
        self.audio_outcome(id)?;
        Ok(Reply::done(format!("Playing {name}.")))
    }

    /// `media-playlist items NAME`; `None` for another word. The rows that change a media playlist
    /// are carried out by plan and apply (`commands::media`).
    pub(crate) fn ctl_media_playlist_make(&mut self, args: &[String]) -> Option<Result<Reply, String>> {
        let words = args.get(2..).unwrap_or_default();
        let items = args.get(1)?.eq_ignore_ascii_case("items") && !words.is_empty();
        items.then(|| self.media_playlist_listed(&words.join(" ")))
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
        let layer = if playlist.announce { "; always plays on the Announcements layer" } else { "" };
        let text = format!("{}: each picture {seconds} s{layer}\n{}", playlist.name, crate::control::numbered(&lines));
        let data = serde_json::json!({
            "playlist": playlist.name, "seconds": seconds, "announce": playlist.announce, "items": items,
        });
        Ok(Reply::with(text, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_owned).collect()
    }

    /// A picture given to the prop open in the editor would take away the box typed in there: it
    /// is refused before anything changes, its name included. With nothing held the picture is what
    /// the editor shows, and other settings go on beside the typing.
    #[test]
    fn a_props_picture_never_takes_the_box_typed_in() {
        use crate::props::Prop;
        let mut state = crate::home::HomeState {
            props: ["Logo", "Banner"].into_iter().map(|name| Prop::new(name.to_owned())).collect(),
            ..Default::default()
        };
        let (id, typed) = (state.props[1].id, state.props[1].slide.objects[0].id);
        let picture = || crate::images::Imported {
            file: "picture.png".to_owned(),
            name: "Picture".to_owned(),
            file_name: None,
            width: 16,
            height: 9,
        };
        let sign = || Some("Sign".to_owned());
        let mut draft = crate::studio::prop_draft(&state, 1).expect("open");
        (draft.selected, draft.typing) = (Some(typed), Some(typed));
        state.editing = Some(draft);
        let before = state.props.clone();
        let why = prop_set_to_picture(&mut state, id, sign(), None, || panic!("the file is kept")).expect_err("typing");
        assert!(why.contains("is being edited at the computer"), "{why}");
        assert_eq!((&state.props, state.removed.len()), (&before, 0), "nothing changed, the name neither");
        assert_eq!(state.editing.as_ref().and_then(|draft| draft.typing), Some(typed), "still typing");

        assert_eq!(prop_settled(&mut state, 1, sign(), None), ["now called Sign"]);
        assert_eq!(state.editing.as_ref().and_then(|draft| draft.typing), Some(typed), "still typing");

        if let Some(draft) = state.editing.as_mut() {
            (draft.selected, draft.typing) = (None, None);
        }
        assert!(prop_set_to_picture(&mut state, id, sign(), None, picture).is_ok());
        let shown = state.editing.as_ref().map(|draft| draft.slide.objects.len());
        assert_eq!((shown, state.removed.len()), (Some(1), 1));
        assert_ne!(state.props[1].slide.objects[0].id, typed);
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
        // With days, which only a time of day has.
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let (kind, days) = parse_counts(&words("to 11:00 pm on Sat sunday"), &twelve).unwrap();
        assert_eq!(counts_words(&kind, days.unwrap(), &twelve), "counts down to 11:00 PM on Sunday, Saturday");
        assert_eq!(parse_counts(&words("to 11:00"), &twelve).unwrap().1, None);
        assert!(parse_counts(&words("to 11:00 on"), &twelve).is_err());
        assert!(parse_counts(&words("countdown 5:00 on sun"), &twelve).unwrap().1.is_none(), "as before");
        assert!(parse_time_of_day("25:00", &TimeForm::default()).is_err());
        assert!(parse_time_of_day("13pm", &TimeForm::default()).is_err());
    }
}
