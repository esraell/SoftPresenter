//! `settings set key=value…`: the choices kept between runs, the main theme's end of song look,
//! the church's languages, the app's language and Live Edit.
//!
//! The words are read once, all of them before anything is set, into a list of settings, each
//! with the value it has and the one asked for ([`read`]). One plan covers them all, and setting
//! them is one function ([`give`]). `start_at_login=` is the computer's own setting, whose answer
//! only the system gives: it isn't planned, and its handler (`App::ctl_settings`) sets it with
//! any others typed beside it, through the same two functions.

use serde_json::{Value, json};
use sp_model::{EndLook, Theme, Transition};

use super::moved;
use crate::commands::codes::Code;
use crate::commands::perform::Outcome;
use crate::control::Reply;
use crate::home::{HomeState, SlideView};
use crate::i18n::{Choice, t, tf};
use crate::interface_size::InterfaceSize;
use crate::screen_cli::{SLIDE_SIZE_NAMES, interface_size_typed, on_off, slide_size_words, view_words};
use crate::service::CopyrightShow;
use crate::service_cli::{parse_transition, transition_words};
use crate::settings_cli::{church_languages_typed, end_look_set, end_look_value};

pub(crate) const USAGE: &str = "settings | settings set transition=KIND[:SECONDS] media_transition=… copyright=never|first|last|every \
     end_look_mark=star|dash|degree|bullet|dot|small-square|square end_look_size=40-160 \
     end_look_colour=words|#RRGGBB end_look_place=under|bottom end_look_under=each|last \
     church_languages=CODE,… \
     ccli_licence=TEXT continuous=on|off end_mark=on|off view=grid|words|table \
     slide_size=small|medium|large columns=2-7 \
     language=auto|en|es|ru|uk|de interface_size=auto|80|90|100|125|150|175 room_name=NAME \
     keys_on_buttons=on|off live_edit=on|off start_at_login=on|off";

/// What the settings are read from and set in: the app, or a test's bench.
pub(crate) trait Desk {
    /// The window's own choices; none before the app is ready.
    fn state(&self) -> Option<&HomeState>;
    fn state_mut(&mut self) -> Option<&mut HomeState>;
    /// The main theme, whose end of song look is the one set.
    fn main_theme(&self) -> Option<&Theme>;
    fn language(&self) -> Choice;
    fn set_language(&mut self, choice: Choice);
    /// The main theme's look given as its window gives it (`App::give_end_look`).
    fn give_end_look(&mut self, look: EndLook);
    /// The church's languages kept as the setup keeps them (`App::keep_church_languages`).
    fn keep_church_languages(&mut self, languages: Vec<String>);
    /// The window drawn again.
    fn redraw(&mut self);
}

impl Desk for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn state_mut(&mut self) -> Option<&mut HomeState> {
        self.running.as_mut().map(|running| &mut running.home_state)
    }

    fn main_theme(&self) -> Option<&Theme> {
        self.themes.get(self.songs_theme)
    }

    fn language(&self) -> Choice {
        crate::i18n::choice()
    }

    fn set_language(&mut self, choice: Choice) {
        crate::i18n::set_choice(choice);
    }

    fn give_end_look(&mut self, look: EndLook) {
        crate::App::give_end_look(self, look);
    }

    fn keep_church_languages(&mut self, languages: Vec<String>) {
        crate::App::keep_church_languages(self, languages);
    }

    fn redraw(&mut self) {
        if let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
    }
}

/// One setting with a value.
#[derive(Clone, Debug, PartialEq)]
enum Setting {
    Transition(Transition),
    MediaTransition(Transition),
    Copyright(CopyrightShow),
    CcliLicence(String),
    Continuous(bool),
    EndMark(bool),
    KeysOnButtons(bool),
    LiveEdit(bool),
    View(SlideView),
    /// How big the slides are: the size View › Size chose, else so many across.
    Slides {
        size: Option<u16>,
        columns: usize,
    },
    Language(Choice),
    InterfaceSize(InterfaceSize),
    RoomName(String),
    EndLook(EndLook),
    ChurchLanguages(Vec<String>),
}

impl Setting {
    /// Its name, as it is typed (`slides` for `slide_size` and `columns`, `end_look` for the
    /// parts of the look).
    fn name(&self) -> &'static str {
        match self {
            Setting::Transition(_) => "transition",
            Setting::MediaTransition(_) => "media_transition",
            Setting::Copyright(_) => "copyright",
            Setting::CcliLicence(_) => "ccli_licence",
            Setting::Continuous(_) => "continuous",
            Setting::EndMark(_) => "end_mark",
            Setting::KeysOnButtons(_) => "keys_on_buttons",
            Setting::LiveEdit(_) => "live_edit",
            Setting::View(_) => "view",
            Setting::Slides { .. } => "slides",
            Setting::Language(_) => "language",
            Setting::InterfaceSize(_) => "interface_size",
            Setting::RoomName(_) => "room_name",
            Setting::EndLook(_) => "end_look",
            Setting::ChurchLanguages(_) => "church_languages",
        }
    }

    /// Its value, as `settings` says it; empty when nothing is set.
    fn value(&self) -> String {
        match self {
            Setting::Transition(transition) | Setting::MediaTransition(transition) => {
                transition_words(Some(transition))
            }
            Setting::Copyright(show) => match show {
                CopyrightShow::Never => "never",
                CopyrightShow::FirstSlide => "first",
                CopyrightShow::LastSlide => "last",
                CopyrightShow::EverySlide => "every",
            }
            .to_owned(),
            Setting::CcliLicence(text) | Setting::RoomName(text) => text.clone(),
            Setting::Continuous(on) | Setting::EndMark(on) | Setting::KeysOnButtons(on) | Setting::LiveEdit(on) => {
                on_or_off(*on).to_owned()
            }
            Setting::View(view) => view_words(view_kept(*view)).to_owned(),
            Setting::Slides { size, columns } => slide_size_words(*size, *columns),
            Setting::Language(choice) => choice.code().to_owned(),
            Setting::InterfaceSize(InterfaceSize::Automatic) => "auto".to_owned(),
            Setting::InterfaceSize(InterfaceSize::Percent(n)) => format!("{n}%"),
            Setting::EndLook(look) => end_look_value(look),
            Setting::ChurchLanguages(languages) => languages.join(", "),
        }
    }

    /// The same setting as `desk` has it.
    fn now(&self, desk: &impl Desk, state: &HomeState) -> Setting {
        match self {
            Setting::Transition(_) => Setting::Transition(state.transition),
            Setting::MediaTransition(_) => Setting::MediaTransition(state.media_transition),
            Setting::Copyright(_) => Setting::Copyright(state.copyright_show),
            Setting::CcliLicence(_) => Setting::CcliLicence(state.ccli_licence.clone()),
            Setting::Continuous(_) => Setting::Continuous(state.continuous),
            Setting::EndMark(_) => Setting::EndMark(state.end_mark),
            Setting::KeysOnButtons(_) => Setting::KeysOnButtons(state.keys_on_buttons),
            Setting::LiveEdit(_) => Setting::LiveEdit(state.live_edit),
            Setting::View(_) => Setting::View(state.slide_view),
            Setting::Slides { .. } => Setting::Slides { size: state.slide_size, columns: state.columns },
            Setting::Language(_) => Setting::Language(desk.language()),
            Setting::InterfaceSize(_) => Setting::InterfaceSize(state.interface_size),
            Setting::RoomName(_) => Setting::RoomName(state.room_name.clone()),
            Setting::EndLook(_) => Setting::EndLook(look_of(desk)),
            Setting::ChurchLanguages(_) => Setting::ChurchLanguages(state.church_languages.clone()),
        }
    }
}

fn on_or_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// The word the settings keep the slides' view by.
fn view_kept(view: SlideView) -> &'static str {
    match view {
        SlideView::Grid => "grid",
        SlideView::Easy => "easy",
        SlideView::Table => "table",
    }
}

/// The main theme's end of song look.
fn look_of(desk: &impl Desk) -> EndLook {
    desk.main_theme().map(|theme| theme.end_look).unwrap_or_default()
}

/// A setting to be set: the value it has, and the one asked for.
#[derive(Clone, Debug)]
pub(crate) struct Set {
    was: Setting,
    to: Setting,
}

/// What the words after `settings set` ask for, read whole: nothing is set.
#[derive(Clone, Debug, Default)]
pub(crate) struct Asked {
    /// Each setting once, with the last value typed for it.
    pub(crate) sets: Vec<Set>,
    /// What the reply says of each word typed, in order.
    pub(crate) said: Vec<String>,
    /// Start when this computer starts (`start_at_login=`), the system's own.
    pub(crate) start_at_login: Option<bool>,
}

impl Asked {
    /// The value typed so far for a setting like `like`, else the one it has.
    fn so_far(&self, desk: &impl Desk, state: &HomeState, like: &Setting) -> Setting {
        let typed = self.sets.iter().find(|set| set.to.name() == like.name());
        typed.map_or_else(|| like.now(desk, state), |set| set.to.clone())
    }

    fn set(&mut self, desk: &impl Desk, state: &HomeState, to: Setting, said: String) {
        match self.sets.iter_mut().find(|set| set.to.name() == to.name()) {
            Some(set) => set.to = to,
            None => self.sets.push(Set { was: to.now(desk, state), to }),
        }
        self.said.push(said);
    }
}

/// Reads `key=value…`, the words after `settings set`, each refused as the command says it.
pub(crate) fn read(desk: &impl Desk, words: &[String]) -> Result<Asked, String> {
    let state = desk.state().ok_or("The app isn't ready.")?;
    if words.is_empty() {
        return Err(USAGE.to_owned());
    }
    let mut asked = Asked::default();
    for setting in words {
        let (key, value) = setting.split_once('=').ok_or_else(|| format!("{setting} isn't key=value. {USAGE}"))?;
        let (to, said) = match key.to_lowercase().as_str() {
            "transition" | "media_transition" => {
                let words: Vec<String> = value.split([':', ' ']).filter(|w| !w.is_empty()).map(str::to_owned).collect();
                let media = key.eq_ignore_ascii_case("media_transition");
                // The direction not typed is the one it has, as Settings › Slides keeps it.
                let was = if media { state.media_transition } else { state.transition };
                let transition = parse_transition(&words, Some(was))?.unwrap_or_default();
                let words = transition_words(Some(&transition));
                if media {
                    (Setting::MediaTransition(transition), format!("media transition {words}"))
                } else {
                    (Setting::Transition(transition), format!("transition {words}"))
                }
            }
            "copyright" => {
                let show = match value.to_lowercase().as_str() {
                    "never" | "off" => CopyrightShow::Never,
                    "first" => CopyrightShow::FirstSlide,
                    "last" => CopyrightShow::LastSlide,
                    "every" | "all" => CopyrightShow::EverySlide,
                    other => return Err(format!("copyright is never, first, last or every, not {other}.")),
                };
                (Setting::Copyright(show), format!("copyright line {}", show.name().to_lowercase()))
            }
            // Any text on one line, as Settings › Slides' field takes it (a licence may have
            // letters: CSPL-12345).
            "ccli_licence" | "ccli" | "licence" | "license" => {
                if value.contains(['\n', '\r']) {
                    let said = "A CCLI licence is one line.";
                    crate::control::note_refusal(said, Code::BadRequest, json!({}));
                    return Err(said.to_owned());
                }
                let value = value.trim().to_owned();
                let said = format!("CCLI licence {value}");
                (Setting::CcliLicence(value), said)
            }
            "start_audience" => {
                return Err("Starting with the audience screens off is a macro step now: macro new NAME, macro \
                            add NAME audience off, then macro startup NAME on."
                    .to_owned());
            }
            "continuous" => {
                let on = on_off(key, value)?;
                (Setting::Continuous(on), format!("continuous {}", on_or_off(on)))
            }
            "end_mark" => {
                let on = on_off(key, value)?;
                (Setting::EndMark(on), format!("end mark {}", on_or_off(on)))
            }
            // Settings › Keys › Show keys on buttons (and the switch at the foot of the key
            // list): a small tag beside each button with its key, all the time.
            "keys_on_buttons" => {
                let on = on_off(key, value)?;
                (Setting::KeysOnButtons(on), format!("keys on buttons {}", on_or_off(on)))
            }
            // The Edit view's Live Edit checkbox, which follows it: with it on, a change to a
            // slide on screen (from the window, `sp`, a page or an assistant) shows there at
            // once; off, when the slide is next shown. Off again at every start, as the
            // checkbox is.
            "live_edit" => {
                let on = on_off(key, value)?;
                (Setting::LiveEdit(on), format!("Live Edit {}", on_or_off(on)))
            }
            "start_with" => {
                return Err("What plays when SoftPresenter opens is a macro now: macro new NAME, macro add NAME \
                            announce SONG (or announce media ITEM, announce media-playlist NAME), then macro \
                            startup NAME on."
                    .to_owned());
            }
            "view" => {
                let view = match value.to_lowercase().as_str() {
                    "grid" => SlideView::Grid,
                    // `easy` is the old word for Words Only, kept for scripts.
                    "words" | "easy" => SlideView::Easy,
                    "table" => SlideView::Table,
                    other => return Err(format!("view is grid, words or table, not {other}.")),
                };
                (Setting::View(view), view_words(view_kept(view)).to_owned())
            }
            // As View › Size: the slides' size, so as many go across as fit.
            "slide_size" => {
                let typed = value.to_lowercase();
                let step = SLIDE_SIZE_NAMES
                    .iter()
                    .position(|name| *name == typed)
                    .ok_or_else(|| format!("slide_size is small, medium or large, not {value}."))?;
                let size = Some(crate::media_row::SLIDE_SIZES[step]);
                let mut slides = asked.so_far(desk, state, &Setting::Slides { size, columns: 0 });
                if let Setting::Slides { size: chosen, .. } = &mut slides {
                    *chosen = size;
                }
                (slides, format!("{typed} slides"))
            }
            "columns" => {
                // The slides are drawn two to seven across, whatever is kept.
                let columns =
                    value.parse::<usize>().ok().filter(|c| (2..=7).contains(c)).ok_or("columns is 2 to 7.")?;
                // So many across, whatever size View › Size had chosen.
                (Setting::Slides { size: None, columns }, format!("{columns} slides across"))
            }
            // As Settings › Language: the app's own words, now (remote pages are
            // sent the change, in their words too).
            "language" => {
                let typed = value.to_lowercase();
                let choice = Choice::ALL
                    .into_iter()
                    .find(|choice| choice.code() == typed)
                    .ok_or_else(|| format!("language is auto, en, es, ru, uk or de, not {value}."))?;
                (Setting::Language(choice), format!("language {}", choice.code()))
            }
            // As Settings › Slides › In your window: how large the windows draw everything.
            "interface_size" | "size" => {
                let size = interface_size_typed(value)?;
                let said = match size {
                    InterfaceSize::Automatic => "interface size automatic".to_owned(),
                    InterfaceSize::Percent(n) => format!("interface size {n}%"),
                };
                (Setting::InterfaceSize(size), said)
            }
            // The name on the waiting screen of a copy that runs its screens only.
            "room_name" | "room" => {
                let name = crate::room_screen::name_typed(value)?;
                let said =
                    if name.is_empty() { "room name the computer's".to_owned() } else { format!("room name {name}") };
                (Setting::RoomName(name), said)
            }
            // As Settings › Slides › Change how it looks…: the main theme's look.
            look if look.starts_with("end_look_") => {
                let so_far = match asked.so_far(desk, state, &Setting::EndLook(EndLook::default())) {
                    Setting::EndLook(look) => look,
                    _ => look_of(desk),
                };
                let set = end_look_set(so_far, look, value);
                let (changed, words) = set.unwrap_or_else(|| Err(format!("{look} isn't a setting. {USAGE}")))?;
                (Setting::EndLook(changed), words)
            }
            // As the setup's Languages step: the church's languages, top first.
            "church_languages" => {
                let languages = church_languages_typed(value)?;
                let said = format!("church languages {}", languages.join(", "));
                (Setting::ChurchLanguages(languages), said)
            }
            // Settings › About › Start when this computer starts: the computer's sign-in
            // items, which a test copy, or one not installed, leaves as they are.
            "start_at_login" => {
                asked.start_at_login = Some(on_off(key, value)?);
                continue;
            }
            other => return Err(format!("{other} isn't a setting. {USAGE}")),
        };
        asked.set(desk, state, to, said);
    }
    Ok(asked)
}

/// Sets what was asked for: the window's own choices first, then the main theme's look, then the
/// church's languages.
pub(crate) fn give(desk: &mut impl Desk, sets: Vec<Set>) {
    let (mut look, mut church) = (None, None);
    for Set { to, .. } in sets {
        if let Setting::Language(choice) = to {
            desk.set_language(choice);
            continue;
        }
        let Some(state) = desk.state_mut() else { break };
        match to {
            Setting::Transition(transition) => state.transition = transition,
            Setting::MediaTransition(transition) => state.media_transition = transition,
            Setting::Copyright(show) => state.copyright_show = show,
            Setting::CcliLicence(text) => state.ccli_licence = text,
            Setting::Continuous(on) => state.continuous = on,
            Setting::EndMark(on) => state.end_mark = on,
            Setting::KeysOnButtons(on) => state.keys_on_buttons = on,
            Setting::LiveEdit(on) => state.live_edit = on,
            Setting::View(view) => state.slide_view = view,
            Setting::Slides { size, columns } => (state.slide_size, state.columns) = (size, columns),
            Setting::InterfaceSize(size) => state.interface_size = size,
            Setting::RoomName(name) => state.room_name = name,
            Setting::EndLook(changed) => look = Some(changed),
            Setting::ChurchLanguages(languages) => church = Some(languages),
            // Set above.
            Setting::Language(_) => {}
        }
    }
    desk.redraw();
    if let Some(look) = look {
        desk.give_end_look(look);
    }
    if let Some(languages) = church {
        desk.keep_church_languages(languages);
    }
}

/// The reply once they are set.
pub(crate) fn reply(said: &[String]) -> Reply {
    Reply::done(format!("Settings: {}.", said.join(", ")))
}

/// The plan of `settings set`: what is asked for, and the main theme as it would be when its end
/// of song look is set.
#[derive(Clone, Debug)]
pub struct Planned {
    asked: Asked,
    theme: Option<Box<Theme>>,
}

impl Planned {
    pub(super) fn words(&self) -> String {
        let each: Vec<String> = self
            .asked
            .sets
            .iter()
            .map(|Set { was, to }| {
                let said = |setting: &Setting| {
                    let value = setting.value();
                    if value.is_empty() { t("control.plan.settings.nothing", "nothing").to_owned() } else { value }
                };
                let words = [("setting", to.name()), ("value", &said(to)), ("now", &said(was))];
                if was == to {
                    tf("control.plan.settings.same", "{setting} to {value} (as it is already)", &words[..2])
                } else {
                    tf("control.plan.settings.one", "{setting} to {value} (now {now})", &words)
                }
            })
            .collect();
        tf("control.plan.settings.set", "Set {settings}.", &[("settings", &each.join(", "))])
    }

    /// `settings`: each one set, by name, with its value now and the one it would have.
    pub(super) fn data(&self) -> Value {
        let each: Vec<Value> = self
            .asked
            .sets
            .iter()
            .map(|Set { was, to }| json!({"setting": to.name(), "now": was.value(), "to": to.value()}))
            .collect();
        json!({ "settings": each })
    }

    /// The main theme with the revision it would have, when its look would change.
    pub(super) fn changed(&self) -> Vec<Value> {
        let looks = self.asked.sets.iter().any(|set| matches!(set.to, Setting::EndLook(_)) && set.was != set.to);
        self.theme
            .iter()
            .filter(|_| looks)
            .map(|theme| {
                let rev = crate::control::revs::rev_of(theme.as_ref());
                json!({"kind": "theme", "id": theme.id.to_string(), "name": theme.name, "rev": rev})
            })
            .collect()
    }
}

/// The plan of the words after `settings set`.
pub(crate) fn plan_on(desk: &impl Desk, words: &[String]) -> Result<Planned, String> {
    let asked = read(desk, words)?;
    if asked.start_at_login.is_some() {
        // Its own row, which isn't planned.
        return Err("start_at_login is set by the computer itself, so it can't be planned.".to_owned());
    }
    let look = asked.sets.iter().find_map(|set| match set.to {
        Setting::EndLook(look) => Some(look),
        _ => None,
    });
    let theme = look.and_then(|look| {
        let theme = desk.main_theme()?;
        Some(Box::new(Theme { end_look: look, ..theme.clone() }))
    });
    Ok(Planned { asked, theme })
}

/// The plan carried out: refused, with nothing set, when a setting it names has changed since it
/// was found, or another theme is the main one.
pub(crate) fn apply_on(desk: &mut impl Desk, planned: Planned) -> Outcome {
    let Planned { asked, theme } = planned;
    let Some(state) = desk.state() else {
        return Err(crate::commands::perform::Refusal::of("The app isn't ready.".to_owned(), "settings"));
    };
    if let Some(set) = asked.sets.iter().find(|set| set.to.now(desk, state) != set.was) {
        return Err(moved(set.to.name(), set.to.name()));
    }
    if theme.is_some_and(|theme| desk.main_theme().map(|now| now.id) != Some(theme.id)) {
        return Err(moved("end_look", "end_look"));
    }
    give(desk, asked.sets);
    Ok(reply(&asked.said))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::Refusal;
    use crate::commands::resolve::resolve;

    /// The window's choices, the main theme and the app's language, without the app. `redrawn`:
    /// how many times the window was drawn again.
    struct Bench {
        state: HomeState,
        theme: Theme,
        language: Choice,
        redrawn: usize,
    }

    impl Desk for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn state_mut(&mut self) -> Option<&mut HomeState> {
            Some(&mut self.state)
        }

        fn main_theme(&self) -> Option<&Theme> {
            Some(&self.theme)
        }

        fn language(&self) -> Choice {
            self.language
        }

        fn set_language(&mut self, choice: Choice) {
            self.language = choice;
        }

        fn give_end_look(&mut self, look: EndLook) {
            self.theme.end_look = look;
        }

        fn keep_church_languages(&mut self, languages: Vec<String>) {
            self.state.church_languages = languages;
        }

        fn redraw(&mut self) {
            self.redrawn += 1;
        }
    }

    fn a_bench() -> Bench {
        Bench {
            state: HomeState::default(),
            theme: Theme::builtin(),
            language: Choice::Is(crate::i18n::Language::English),
            redrawn: 0,
        }
    }

    /// The words of `settings set …`, as its row on plan gives them.
    fn plan(bench: &Bench, words: &[&str]) -> Result<Planned, String> {
        let words: Vec<String> = ["settings", "set"].iter().chain(words).map(|word| (*word).to_owned()).collect();
        let parsed = resolve(&words).unwrap_or_else(|| panic!("{words:?} is a row"));
        assert!(parsed.spec.run.is_some(), "{words:?} is on plan");
        plan_on(bench, parsed.rest())
    }

    /// Everything a setting could touch.
    fn seen(bench: &Bench) -> Value {
        json!([
            bench.state.prefs(),
            bench.state.live_edit,
            bench.state.church_languages,
            bench.state.interface_size.code(),
            bench.theme.end_look,
            bench.language.code(),
            bench.redrawn,
        ])
    }

    /// Each setting: its words, what the plan says of it and what the reply says once it is set,
    /// which is what the command always said.
    #[test]
    fn a_plan_says_what_each_setting_would_be_and_setting_it_does_just_that() {
        for (words, planned, reply) in [
            (&["continuous=on"][..], "Set continuous to on (now off).", "Settings: continuous on."),
            (&["CONTINUOUS=Yes"], "Set continuous to on (now off).", "Settings: continuous on."),
            (&["continuous=no"], "Set continuous to off (as it is already).", "Settings: continuous off."),
            (
                &["copyright=every"],
                "Set copyright to every (now never).",
                "Settings: copyright line on every slide of a song.",
            ),
            (&["copyright=off"], "Set copyright to never (as it is already).", "Settings: copyright line never."),
            (&["ccli=CSPL-1"], "Set ccli_licence to CSPL-1 (now nothing).", "Settings: CCLI licence CSPL-1."),
            (&["live_edit=on"], "Set live_edit to on (now off).", "Settings: Live Edit on."),
            (&["keys_on_buttons=on"], "Set keys_on_buttons to on (now off).", "Settings: keys on buttons on."),
            (&["view=words"], "Set view to Words Only (now grid view).", "Settings: Words Only."),
            (&["view=easy"], "Set view to Words Only (now grid view).", "Settings: Words Only."),
            (&["size=125"], "Set interface_size to 125% (now auto).", "Settings: interface size 125%."),
            (&["room=Hall"], "Set room_name to Hall (now nothing).", "Settings: room name Hall."),
            (&["room_name="], "Set room_name to nothing (as it is already).", "Settings: room name the computer's."),
            (
                &["church_languages=ru,en"],
                "Set church_languages to ru, en (now nothing).",
                "Settings: church languages ru, en.",
            ),
            (&["language=de"], "Set language to de (now en).", "Settings: language de."),
            (
                &["end_look_mark=bullet", "end_look_size=120"],
                "Set end_look to bullet, 120%, the words' colour, under the words, under each language's words (now star, 80%, the words' colour, under the words, under each language's words).",
                "Settings: end mark bullet, end mark size 120%.",
            ),
        ] {
            let mut bench = a_bench();
            bench.state.live_edit = false;
            let before = seen(&bench);
            let plan = plan(&bench, words).unwrap_or_else(|why| panic!("{words:?}: {why}"));
            assert_eq!(plan.words(), planned, "{words:?}");
            assert_eq!(seen(&bench), before, "{words:?}: a plan sets nothing");
            let said = apply_on(&mut bench, plan).unwrap_or_else(|refusal| panic!("{words:?}: {refusal:?}"));
            assert_eq!((said.text.as_str(), said.ok), (reply, true), "{words:?}");
            assert_eq!(bench.redrawn, 1, "{words:?}");
            // As it said: planned again, each is as it would be set.
            let again = plan_on(&bench, &words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>()).unwrap();
            assert!(again.asked.sets.iter().all(|set| set.was == set.to), "{words:?}: {again:?}");
        }
    }

    /// Settings typed together: the last value of one typed twice, and the parts of one taken
    /// one after another, as they always were.
    #[test]
    fn settings_typed_together_are_set_as_typed_in_order() {
        let set = |words: &[&str]| {
            let mut bench = a_bench();
            let plan = plan(&bench, words).unwrap();
            let data = plan.data();
            let reply = apply_on(&mut bench, plan).unwrap();
            (bench, data, reply.text)
        };
        let (bench, data, text) = set(&["continuous=on", "end_mark=off", "continuous=off"]);
        assert!(!bench.state.continuous && !bench.state.end_mark);
        assert_eq!(text, "Settings: continuous on, end mark off, continuous off.");
        assert_eq!(data["settings"].as_array().map(Vec::len), Some(2), "{data}");
        assert_eq!(data["settings"][0], json!({"setting": "continuous", "now": "off", "to": "off"}));
        // `columns` takes the size's place; a size chosen after it leaves how many across.
        let (bench, _, text) = set(&["slide_size=large", "columns=3"]);
        assert_eq!((bench.state.slide_size, bench.state.columns), (None, 3));
        assert_eq!(text, "Settings: large slides, 3 slides across.");
        let (bench, ..) = set(&["columns=3", "slide_size=large"]);
        assert_eq!((bench.state.slide_size, bench.state.columns), (Some(crate::media_row::SLIDE_SIZES[2]), 3));
        // The direction not typed is the one the setting has, not one typed beside it.
        let (bench, ..) = set(&["transition=push:0.6:from-right", "transition=push:0.6"]);
        let (alone, ..) = set(&["transition=push:0.6"]);
        assert_eq!(bench.state.transition, alone.state.transition);
    }

    /// A word that can't be read refuses them all, with nothing set, in the words it always had.
    #[test]
    fn one_setting_refused_sets_none_of_them() {
        for (words, said) in [
            (&["continuous=on", "columns=9"][..], "columns is 2 to 7."),
            (&["continuous=maybe"], "continuous is on or off, not maybe."),
            (&["copyright=twice"], "copyright is never, first, last or every, not twice."),
            (&["view=pile"], "view is grid, words or table, not pile."),
            (&["slide_size=Vast"], "slide_size is small, medium or large, not Vast."),
            (&["language=fr"], "language is auto, en, es, ru, uk or de, not fr."),
            (&["ccli_licence=12\n34"], "A CCLI licence is one line."),
            (&["continuous"], "continuous isn't key=value. settings | settings set "),
            (&["ai_assistants=full"], "ai_assistants isn't a setting. settings | settings set "),
            (&["end_look_shape=round"], "end_look_shape isn't a setting. settings | settings set "),
            (&["start_audience=off"], "Starting with the audience screens off is a macro step now"),
            (&["start_with=Song"], "What plays when SoftPresenter opens is a macro now"),
        ] {
            let bench = a_bench();
            let before = seen(&bench);
            let refused = plan(&bench, words).expect_err("refused");
            assert!(refused.starts_with(said), "{words:?}: {refused}");
            assert_eq!(seen(&bench), before, "{words:?}");
        }
    }

    /// The end of song look is the main theme's, so the plan names that theme with the revision
    /// it then has; the same look again changes nothing, and names nothing.
    #[test]
    fn the_end_of_song_look_names_the_main_theme_it_changes() {
        let mut bench = a_bench();
        let planned = plan(&bench, &["end_look_mark=bullet"]).unwrap();
        let changed = planned.changed();
        apply_on(&mut bench, planned).unwrap();
        let rev = crate::control::revs::rev_of(&bench.theme);
        let theme = json!({"kind": "theme", "id": bench.theme.id.to_string(), "name": bench.theme.name, "rev": rev});
        assert_eq!(changed, [theme]);
        assert!(plan(&bench, &["end_look_mark=bullet"]).unwrap().changed().is_empty());
        assert!(plan(&bench, &["continuous=on"]).unwrap().changed().is_empty());
    }

    /// A plan whose setting changed since is refused, and nothing is set; a setting it doesn't
    /// name may change.
    #[test]
    fn a_plan_whose_setting_changed_since_is_refused() {
        let mut bench = a_bench();
        let planned = plan(&bench, &["continuous=on", "ccli_licence=1"]).unwrap();
        bench.state.end_mark = !bench.state.end_mark;
        bench.state.ccli_licence = "2".to_owned();
        let before = seen(&bench);
        let Err(Refusal(refused)) = apply_on(&mut bench, planned.clone()) else { panic!("refused") };
        assert_eq!((refused.code.as_deref(), &refused.data["moved"]), (Some("changed"), &json!(["ccli_licence"])));
        assert_eq!(seen(&bench), before, "nothing was set");
        bench.state.ccli_licence.clear();
        assert!(apply_on(&mut bench, planned).is_ok());
        // Another theme is the main one, with the same look.
        let planned = plan(&bench, &["end_look_mark=dot"]).unwrap();
        bench.theme.id = sp_model::Uuid::new_v4();
        let Err(Refusal(refused)) = apply_on(&mut bench, planned) else { panic!("refused") };
        assert_eq!(refused.data["moved"], json!(["end_look"]));
    }

    /// Start when this computer starts is the system's, and isn't planned, alone or with others.
    #[test]
    fn start_at_login_is_never_planned() {
        for words in [&["start_at_login=on"][..], &["continuous=on", "start_at_login=off"]] {
            let words: Vec<String> = ["settings", "set"].iter().chain(words).map(|word| (*word).to_owned()).collect();
            assert!(crate::commands::perform::planned(&words).is_none(), "{words:?}");
            assert!(plan_on(&a_bench(), &words[2..]).is_err());
            let asked = read(&a_bench(), &words[2..]).unwrap();
            assert!(asked.start_at_login.is_some());
        }
    }
}
