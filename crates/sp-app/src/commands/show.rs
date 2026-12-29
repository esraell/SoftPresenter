//! The show's live moves on plan and apply (`commands::perform`): `next` and `previous` (with
//! `--aim ITEM` too), `first`, `last`, `go`, `select`, `hotkey`, `words hide`, `show-all`, `clear`,
//! `audience`, `stage`, `continuous`, `view` and `announce stop`.
//!
//! Each plan reads its words as their handler always did, with the same refusals, and says what
//! the screens would show after the move; it changes nothing. Next and Previous are decided where
//! the keys decide them (`App::decide_step`), and the slide a move puts on is read from the show
//! (`Show::next_on_screen` and its kin), so a plan never says other than the key does. Carrying
//! it out makes just that move, through the functions its command always used, and answers in
//! the words it always did. A plan carried out once what it was found against has moved (what is
//! on screen and where the show stands, the open item and the playlist in front, or the song it
//! names) is refused (`changed`), never carried out from wherever the show is now.
//!
//! The rest of the show's moves aren't on plan and apply yet; `perform`'s table says why.

use serde_json::{Value, json};
use sp_engine::{Command, Show, SlideRef};
use sp_model::Uuid;

use super::codes::Code;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::{Aim, Clearing, Reply, VIEWS, aim_words, clearing, go_words, on_off, view_numbered};
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::key_table::KeyAction;
use crate::running::{Do, End, Stop};

/// The show rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A show row's plan: the move, what it was found against, and what it does on screen.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    against: Against,
    does: Does,
    /// The slide on screen after it, as `status` names it in `live`.
    after: After,
}

/// What a show row does, all of it found.
#[derive(Clone, Debug)]
enum Change {
    /// Next (`forward`) or Previous, as `App::decide_step` decided it (`None`: the app isn't
    /// ready), with the item of the playlist in front it is aimed at.
    Step {
        forward: bool,
        aim: Option<usize>,
        decided: Option<Do>,
        /// A page aimed it at an item the show has left since the state it had
        /// (`App::aim_as_seen`): it goes on from the one on screen now.
        on_from_now: bool,
        /// The item it was aimed at has just come off, unseen by the page: it isn't put on again.
        left: bool,
    },
    /// First, or Last.
    Edge {
        last: bool,
    },
    /// The slide `slide` of the song at `song` on screen, the window as it is; `word` is the slide
    /// as typed, found again in the song if its file is read again first.
    Go {
        song: usize,
        word: Option<String>,
        slide: usize,
    },
    Select {
        song: usize,
    },
    HotKey {
        at: SlideRef,
    },
    /// Hide the Words; `already` when they are hidden, which changes nothing.
    HideWords {
        already: bool,
    },
    /// All of the slide on screen, as after its last click; `already` when nothing is left to come.
    ShowAll {
        already: bool,
    },
    /// What `clear` takes off, and its word as typed, which the reply names.
    Clear {
        clearing: Clearing,
        what: String,
    },
    Audience(bool),
    Stage(bool),
    Continuous(bool),
    View(usize),
    AnnounceStop,
}

/// What a plan was found against.
#[derive(Clone, Debug, PartialEq)]
enum Against {
    /// Nothing: the switches, and the clears, do the same whatever the show is doing.
    Nothing,
    /// Where the show stands, and the window as the keys read it.
    Position(Option<Box<Position>>),
    /// The song named, by its place among the presentations and its id, and its title.
    Song { at: usize, id: Uuid, title: String },
}

/// Where the show stands, and what the keys that run it read from the window: a step decided
/// from it is decided again the same from it.
#[derive(Clone, Debug, PartialEq)]
struct Position {
    /// Everything what Next does is worked out from, as the line that says it is kept by
    /// (`NextLineFrom`): the show, the songs, the window's view, open item and pick, the playlist
    /// in front, and what a command put up.
    next: crate::NextLineFrom,
    /// The place in the song's order, and the song `first`, `last` and `group` go by when a
    /// command put one up.
    step: Option<usize>,
    put_up: Option<usize>,
}

impl Against {
    fn position(show: &Show, state: Option<&HomeState>) -> Against {
        Against::Position(Position::of(show, state).map(Box::new))
    }
}

impl Position {
    /// `None` before the app is ready: no step is decided then.
    fn of(show: &Show, state: Option<&HomeState>) -> Option<Position> {
        let state = state?;
        Some(Position {
            next: crate::NextLineFrom::of(show, state),
            step: show.step(),
            put_up: state.put_up_by_command(show),
        })
    }
}

/// A slide, named as `status` names the one on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    song: String,
    /// From 1.
    slide: usize,
    slides: usize,
    group: Option<String>,
    kind: &'static str,
    id: Option<Uuid>,
    /// Where it is among the presentations.
    at: SlideRef,
}

impl Shown {
    fn of(app: &crate::App, at: SlideRef) -> Option<Shown> {
        let song = app.show.presentations().get(at.presentation)?;
        Some(Shown {
            song: song.title.clone(),
            slide: at.slide + 1,
            slides: song.slide_count(),
            group: song.slide(at.slide).map(|(group, _)| group.name.clone()).filter(|name| !name.is_empty()),
            kind: app.kind_of(at.presentation),
            id: (!app.app_made(at.presentation)).then_some(song.id),
            at,
        })
    }

    /// The song, and the slide's group after it, as `live_words` names them: "Amazing Grace
    /// (Chorus)".
    fn named(&self) -> String {
        match &self.group {
            Some(group) => format!("{} ({group})", self.song),
            None => self.song.clone(),
        }
    }

    fn put_on(&self) -> String {
        tf(
            "control.plan.show.slide",
            "Show slide {slide} of {song} on the audience screens.",
            &[("slide", &self.slide.to_string()), ("song", &self.named())],
        )
    }

    fn json(&self) -> Value {
        json!({
            "song": self.song,
            "slide": self.slide,
            "slides": self.slides,
            "group": self.group,
            "kind": self.kind,
            "id": self.id,
        })
    }
}

/// What a move does on screen, for the plan's words and data.
#[derive(Clone, Debug)]
enum Does {
    /// This slide on screen (or back on, its words with it).
    Slide(Shown),
    /// The slide on screen's next build set going (`forward`), or its last taken back.
    Build {
        forward: bool,
    },
    /// An item of a playlist (`list`, by its place) started: its place from 0 and title, whether it
    /// plays on the Announcements layer, and the slide it puts on when that is known before it
    /// starts.
    /// For a passage, made into slides only as it starts, what happens instead when it can't be
    /// (`otherwise`), and the slide on screen then.
    Start {
        list: usize,
        item: usize,
        title: String,
        announced: bool,
        slide: Option<Shown>,
        otherwise: Option<Box<(Does, Option<Shown>)>>,
    },
    /// Nothing changes on screen.
    Nothing,
    /// Nothing changes on screen, and the window says this.
    Say(String),
    /// Nothing changes: the show is at an end of what it steps through.
    Stay(End),
    /// The words taken off this slide, its background and media left.
    HideWords(Shown),
    HiddenAlready,
    /// All of the slide on screen, which has so many clicks.
    ShowAll(usize),
    /// This song's slides shown in the window.
    Select(String),
    Clear(Clearing),
    Audience(bool),
    Stage(bool),
    Continuous(bool),
    View(usize),
}

/// The slide on screen after a move: `Known(None)` when nothing is; `Unknown` for a passage,
/// made into slides only as it starts.
#[derive(Clone, Debug)]
enum After {
    Known(Option<Shown>),
    Unknown,
}

impl Planned {
    pub fn words(&self) -> String {
        said(&self.does)
    }

    /// What it does (`does`), and the slide on screen after it (`live`, as `status` names it;
    /// `null` when nothing is, and left out when it can't be known before: a passage, made into
    /// slides as it starts); with an item it starts (`item`, its number from 1 and title, and for
    /// a passage what happens instead when it can't be made into slides: `otherwise`, with its
    /// own `does` and `live`), an end it stays at (`at_end`), what it clears (`layer`), what it
    /// switches (`on`) or the view.
    pub fn data(&self) -> Value {
        let mut data = json!({ "does": word(&self.does) });
        if let After::Known(live) = &self.after {
            data["live"] = live.as_ref().map_or(Value::Null, Shown::json);
        }
        match &self.does {
            Does::Start { item, title, announced, otherwise, .. } => {
                data["item"] = json!({ "number": item + 1, "title": title });
                data["announced"] = json!(announced);
                if let Some(otherwise) = otherwise {
                    let (does, live) = otherwise.as_ref();
                    data["otherwise"] = json!({ "does": word(does), "live": live.as_ref().map(Shown::json) });
                }
            }
            Does::Stay(_) => data["at_end"] = json!(true),
            Does::Clear(clearing) => data["layer"] = json!(clearing_word(*clearing)),
            Does::Audience(on) | Does::Stage(on) | Does::Continuous(on) => data["on"] = json!(on),
            Does::View(at) => data["view"] = json!(VIEWS[*at].to_lowercase()),
            _ => {}
        }
        data
    }
}

/// A plan's words for what it does on screen.
fn said(does: &Does) -> String {
    match does {
        Does::Slide(shown) => shown.put_on(),
        Does::Build { forward: true } => {
            t("control.plan.show.build_next", "Set the next build of the slide on screen going.").to_owned()
        }
        Does::Build { forward: false } => {
            t("control.plan.show.build_back", "Take back the last build of the slide on screen.").to_owned()
        }
        Does::Start { item, title, announced, slide, otherwise, .. } => {
            let number = (item + 1).to_string();
            let started = if *announced {
                tf(
                    "control.plan.show.start_announced",
                    "Start item {number}, {title}, on the Announcements layer.",
                    &[("number", &number), ("title", title)],
                )
            } else {
                tf("control.plan.show.start", "Start item {number}, {title}.", &[("number", &number), ("title", title)])
            };
            let started = match slide {
                Some(shown) => format!("{started} {}", shown.put_on()),
                None => started,
            };
            match otherwise.as_deref() {
                Some((Does::Nothing, _)) => format!(
                    "{started} {}",
                    t(
                        "control.plan.show.passage_or_nothing",
                        "If its passage can't be made into slides, nothing changes on screen."
                    )
                ),
                Some((instead, _)) => format!(
                    "{started} {}",
                    tf(
                        "control.plan.show.passage_or",
                        "If its passage can't be made into slides: {instead}",
                        &[("instead", &said(instead))]
                    )
                ),
                None => started,
            }
        }
        Does::Nothing => t("control.plan.show.nothing", "Change nothing on screen.").to_owned(),
        Does::Say(words) => {
            tf("control.plan.show.say", "Change nothing on screen, and say: {words}", &[("words", words)])
        }
        Does::Stay(end) => tf("control.plan.show.stay", "Change nothing on screen: {why}", &[("why", &end.words())]),
        Does::HideWords(shown) => tf(
            "control.plan.show.hide_words",
            "Take the words off slide {slide} of {song}; its background and media stay.",
            &[("slide", &shown.slide.to_string()), ("song", &shown.named())],
        ),
        Does::HiddenAlready => {
            t("control.plan.show.hidden_already", "The words are hidden already; change nothing on screen.").to_owned()
        }
        Does::ShowAll(_) => "Show everything on the slide on screen, all its steps at once.".to_owned(),
        Does::Select(song) => tf(
            "control.plan.show.select",
            "Show {song}'s slides in the window; nothing changes on screen.",
            &[("song", song)],
        ),
        Does::Clear(Clearing::All) => t("control.plan.show.clear_all", "Take everything off the screens.").to_owned(),
        Does::Clear(Clearing::Layer(layer)) => tf(
            "control.plan.show.clear_layer",
            "Take the {layer} layer off the screens.",
            &[("layer", &layer_word(*layer))],
        ),
        Does::Clear(Clearing::Announcements) => {
            t("control.plan.show.clear_announcements", "Take the Announcements layer off the screens.").to_owned()
        }
        Does::Audience(true) => t("control.plan.show.audience_on", "Switch the audience screens on.").to_owned(),
        Does::Audience(false) => t("control.plan.show.audience_off", "Switch the audience screens off.").to_owned(),
        Does::Stage(true) => t("control.plan.show.stage_on", "Switch the stage screens on.").to_owned(),
        Does::Stage(false) => t("control.plan.show.stage_off", "Switch the stage screens off.").to_owned(),
        Does::Continuous(true) => t(
            "control.plan.show.continuous_on",
            "Switch Continuous on: after a song's last slide, Next goes on to the playlist's next item.",
        )
        .to_owned(),
        Does::Continuous(false) => {
            t("control.plan.show.continuous_off", "Switch Continuous off: Next stops at a song's last slide.")
                .to_owned()
        }
        Does::View(at) => {
            tf("control.plan.show.view", "Switch the window to the {view} view.", &[("view", VIEWS[*at])])
        }
    }
}

/// What a plan does, in a word (`data.does`).
fn word(does: &Does) -> &'static str {
    match does {
        Does::Slide(_) => "slide",
        Does::Build { forward: true } => "build_next",
        Does::Build { forward: false } => "build_back",
        Does::Start { .. } => "start",
        Does::Nothing | Does::HiddenAlready => "nothing",
        Does::Say(_) => "say",
        Does::Stay(_) => "stay",
        Does::HideWords(_) => "hide_words",
        Does::ShowAll(_) => "show_all",
        Does::Select(_) => "select",
        Does::Clear(_) => "clear",
        Does::Audience(_) => "audience",
        Does::Stage(_) => "stage",
        Does::Continuous(_) => "continuous",
        Does::View(_) => "view",
    }
}

/// A layer as `clear` names it.
fn layer_word(layer: sp_engine::Layer) -> String {
    format!("{layer:?}").to_lowercase()
}

fn clearing_word(clearing: Clearing) -> String {
    match clearing {
        Clearing::All => "all".to_owned(),
        Clearing::Layer(layer) => layer_word(layer),
        Clearing::Announcements => "announcements".to_owned(),
    }
}

/// The item Next or Previous is aimed at, of the words after it (`rest`; `word` is the command as
/// typed). With `--going-on` it is refused here, before anything is decided, unless a slide is on
/// the audience's layer: a page's word for a press that goes on in what is on screen, which starts
/// nothing when a clear came before it. A picture, a video or a countdown up there is no slide.
fn step_words(show: &Show, word: &str, rest: &[String], remote: bool) -> Result<Option<Aim>, Refusal> {
    let refuse = |text: String| Refusal::of(text, word);
    let (words, aim) = aim_words(rest).map_err(refuse)?;
    let going_on = match words.as_slice() {
        [] => false,
        [only] if only == "--going-on" => true,
        _ => return Err(refuse(format!("{word} [--aim ITEM [--rev REV]] [--going-on]"))),
    };
    if going_on && show.live().is_none() {
        return Err(Refusal(Reply::refused(Code::NothingDone, crate::home::nothing_to_go_on_from(remote))));
    }
    Ok(aim)
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let id = parsed.spec.id;
    // The command's first word as typed (`prev`, `back`), as its usage line starts with it.
    let word = parsed.words.first().map(|word| word.to_lowercase()).unwrap_or_default();
    let refuse = |text: String| Refusal::of(text, &word);
    let switch = |change: Change, does: Does| Planned {
        change,
        against: Against::Nothing,
        does,
        after: After::Known(app.show.live().and_then(|at| Shown::of(app, at))),
    };
    let planned = match id {
        "next" | "next.aim" | "previous" | "previous.aim" => {
            let forward = id.starts_with("next");
            let aim = step_words(&app.show, &word, parsed.rest(), app.remote_call)?;
            let aimed = aim.map(|aim| app.aimed_item(&aim)).transpose().map_err(refuse)?;
            let (aim, left) = aimed.map_or((None, false), |item| app.aim_as_seen(item));
            let decided = app.decide_step(forward, aim, left);
            let (does, after) = foreseen_step(app, decided.as_ref());
            let against = Against::position(&app.show, state(app));
            Planned {
                change: Change::Step { forward, aim, decided, on_from_now: aim != aimed, left },
                against,
                does,
                after,
            }
        }
        "first" | "last" => {
            let last = id == "last";
            let plain = if last { Command::Last } else { Command::First };
            let command = state(app).map_or(plain, |state| state.end_command(&app.show, last));
            let (does, after) = foreseen(app, command);
            Planned { change: Change::Edge { last }, against: Against::position(&app.show, state(app)), does, after }
        }
        "go" => go_plan(app, parsed, refuse)?,
        "select" => select_plan(app, parsed, refuse)?,
        "hotkey" => hotkey_plan(app, parsed, refuse)?,
        "words.hide" => {
            let Some(live) = app.show.live() else {
                return Err(refuse("Nothing is on screen: there are no words to hide.".to_owned()));
            };
            let already = app.show.words_hidden();
            let shown = Shown::of(app, live);
            let does = match (&shown, already) {
                (Some(shown), false) => Does::HideWords(shown.clone()),
                _ => Does::HiddenAlready,
            };
            let against = Against::position(&app.show, state(app));
            Planned { change: Change::HideWords { already }, against, does, after: After::Known(shown) }
        }
        "show-all" => {
            let Some(live) = app.show.live() else {
                return Err(refuse("Nothing is on screen: there are no steps to show.".to_owned()));
            };
            let already = !app.show.builds_left();
            let does = if already { Does::Nothing } else { Does::ShowAll(app.click_now().1) };
            let against = Against::position(&app.show, state(app));
            Planned { change: Change::ShowAll { already }, against, does, after: After::Known(Shown::of(app, live)) }
        }
        "clear" => {
            let what = parsed.rest().first().cloned().unwrap_or_else(|| "all".to_owned());
            let clearing = clearing(&what).map_err(refuse)?;
            let slides_off = matches!(clearing, Clearing::All | Clearing::Layer(sp_engine::Layer::Slides));
            let after = After::Known(app.show.live().filter(|_| !slides_off).and_then(|at| Shown::of(app, at)));
            Planned {
                change: Change::Clear { clearing, what },
                against: Against::Nothing,
                does: Does::Clear(clearing),
                after,
            }
        }
        "audience" => {
            let on = on_off(parsed.rest().first()).map_err(refuse)?;
            switch(Change::Audience(on), Does::Audience(on))
        }
        "stage" => {
            let on = on_off(parsed.rest().first()).map_err(refuse)?;
            switch(Change::Stage(on), Does::Stage(on))
        }
        "continuous" => {
            let on = on_off(parsed.rest().first()).map_err(refuse)?;
            switch(Change::Continuous(on), Does::Continuous(on))
        }
        "view" => {
            let at = view_numbered(parsed.rest().first().map(String::as_str).unwrap_or("")).map_err(refuse)?;
            app.view_stays(at).map_err(refuse)?;
            switch(Change::View(at), Does::View(at))
        }
        "announce.stop" => switch(Change::AnnounceStop, Does::Clear(Clearing::Announcements)),
        other => return Err(Refusal(Reply::failed(format!("{other} has no plan in the show's rows.")))),
    };
    Ok(Plan { id, step: Step::Show(Box::new(planned)) })
}

// The rows open to Buttons that take any words after them (`go`, `select`, `hotkey`): what
// their words are told apart by is pinned for Buttons (`remote::policy`'s tests), from these.

/// `go SONG [SLIDE]`: the song, then its slide, read as the command always read them.
fn go_plan(app: &crate::App, parsed: &Parsed, refuse: impl Fn(String) -> Refusal) -> Result<Planned, Refusal> {
    // `--rev` without `--aim` is refused before the song is looked for, as `control()` refuses
    // it (`--aim` is `go.aim`'s).
    aim_words(parsed.rest()).map_err(&refuse)?;
    let (song_words, slide_word) = go_words(&parsed.words);
    let at = app.find_song_as_is(&song_words).map_err(&refuse)?;
    let slide = app.go_slide(at, slide_word.as_deref()).map_err(&refuse)?;
    let (does, after) = foreseen(app, Command::GoTo(SlideRef { presentation: at, slide }));
    Ok(Planned {
        change: Change::Go { song: at, word: slide_word, slide },
        against: song_against(app, at),
        does,
        after,
    })
}

/// `select SONG`: the song whose slides the window shows.
fn select_plan(app: &crate::App, parsed: &Parsed, refuse: impl Fn(String) -> Refusal) -> Result<Planned, Refusal> {
    let typed = parsed.rest().join(" ");
    let at = app.find_song_as_is(&typed).map_err(refuse)?;
    let title = app.show.presentations().get(at).map(|song| song.title.clone()).unwrap_or_default();
    let after = After::Known(app.show.live().and_then(|at| Shown::of(app, at)));
    Ok(Planned {
        change: Change::Select { song: at },
        against: song_against(app, at),
        does: Does::Select(title),
        after,
    })
}

/// `hotkey KEY`: the slide with that hot key, found as pressing the key finds it.
fn hotkey_plan(app: &crate::App, parsed: &Parsed, refuse: impl Fn(String) -> Refusal) -> Result<Planned, Refusal> {
    let at = app.hotkey_slide(&parsed.words).map_err(refuse)?;
    let (does, after) = foreseen(app, Command::GoTo(at));
    let against = Against::position(&app.show, state(app));
    Ok(Planned { change: Change::HotKey { at }, against, does, after })
}

fn state(app: &crate::App) -> Option<&HomeState> {
    app.running.as_ref().map(|running| &running.home_state)
}

fn song_against(app: &crate::App, at: usize) -> Against {
    match app.show.presentations().get(at) {
        Some(song) => Against::Song { at, id: song.id, title: song.title.clone() },
        None => Against::Nothing,
    }
}

/// What a step `App::decide_step` decided does on screen when it is carried out
/// (`App::carry_out_step`), and the slide on screen after it.
fn foreseen_step(app: &crate::App, decided: Option<&Do>) -> (Does, After) {
    let live = || After::Known(app.show.live().and_then(|at| Shown::of(app, at)));
    let Some(decided) = decided else { return (Does::Nothing, live()) };
    match decided {
        // With Continuous on, the show's own Next at the end of a song goes on into the next
        // item (`App::continue_playlist`, which `App::apply` asks).
        Do::Show(Command::Next) => match app.goes_on_into() {
            // As `App::start_commands` starts it; for anything else it starts nothing, and Next
            // steps as ever.
            Some((item, stops))
                if match stops.get(item) {
                    Some(Stop::Song { at, .. }) => start_step(app, *at, false).is_some(),
                    Some(Stop::Passage | Stop::Media(Some(_))) => true,
                    _ => false,
                } =>
            {
                started(app, front_at(app), item, false, &stops, false)
            }
            _ => foreseen(app, Command::Next),
        },
        Do::Show(command) => foreseen(app, *command),
        Do::Start { item, last } => started(app, front_at(app), *item, *last, &app.playlist_stops().0, true),
        Do::Say(words) => (Does::Say(words.clone()), live()),
        Do::Stay(end) => (Does::Stay(end.clone()), live()),
    }
}

/// What a command given to the show does on screen ([`moves`]), and the slide on screen after.
fn foreseen(app: &crate::App, command: Command) -> (Does, After) {
    let live = || After::Known(app.show.live().and_then(|at| Shown::of(app, at)));
    match moves(&app.show, command) {
        Moves::Slide(at) => match Shown::of(app, at) {
            Some(shown) => (Does::Slide(shown.clone()), After::Known(Some(shown))),
            None => (Does::Nothing, live()),
        },
        Moves::Build { forward } => (Does::Build { forward }, live()),
        Moves::Nothing => (Does::Nothing, live()),
    }
}

/// What a command does on screen, as `Show::apply` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moves {
    /// This slide on screen (or back on, its words with it).
    Slide(SlideRef),
    /// The slide on screen's next build set going (`forward`), or its last taken back.
    Build { forward: bool },
    /// No slide put on: nowhere to go, or nothing that can be shown.
    Nothing,
}

/// What `command` does on screen, read from the show as it is, as `Show::apply` then does it.
/// The moves a live row makes (Next, Previous, First, Last, a slide or a step of a song's
/// order); `Nothing` for any other.
fn moves(show: &Show, command: Command) -> Moves {
    let slide = |at: Option<SlideRef>| at.filter(|at| show.can_show(*at)).map_or(Moves::Nothing, Moves::Slide);
    match command {
        Command::Next if show.builds_left() => Moves::Build { forward: true },
        Command::Next => slide(show.next_on_screen()),
        Command::Previous if show.live().is_some() && show.build_step() > 0 => Moves::Build { forward: false },
        Command::Previous => slide(show.previous_on_screen()),
        Command::First => slide(show.edge_on_screen(false)),
        Command::Last => slide(show.edge_on_screen(true)),
        Command::GoTo(at) => slide(Some(at)),
        Command::GoToStep { presentation, step } => {
            let at = show.presentations().get(presentation).and_then(|song| song.order().get(step).copied());
            slide(at.map(|slide| SlideRef { presentation, slide }))
        }
        _ => Moves::Nothing,
    }
}

/// The step a song started from the playlist begins at (`running::edge_step`).
fn start_step(app: &crate::App, at: usize, last: bool) -> Option<usize> {
    crate::running::edge_step(app.show.presentations().get(at)?, last)
}

/// Why a picture, video or media playlist started from a playlist can't play now, in the words
/// its start is then refused with (`App::start_item_as`); `None` when it can.
fn start_refused(app: &crate::App, list: usize, item: usize, stops: &[Stop]) -> Option<String> {
    if let Some((what, from)) = app.announced_item_of(list, item, stops) {
        return app.place_to_announce(what, from).err();
    }
    let Some(Stop::Media(Some(at))) = stops.get(item) else { return None };
    state(app)?.media_refusal(app.show.media().get(*at)?)
}

/// The playlist in front, by its place.
fn front_at(app: &crate::App) -> usize {
    state(app).map_or(0, |state| state.services.front_at())
}

/// An item of a playlist (`list`; `stops`, as `App::playlist_stops_of` gives them), started as
/// `App::start_item_as` starts one of the playlist in front (`whole`), or as
/// Next going on into it starts it (`App::continue_playlist`, which plays nothing on the
/// Announcements layer): what it does on screen, and the slide on screen after. A picture or
/// video, and a media playlist, leave the slide on screen as it is.
fn started(app: &crate::App, list: usize, item: usize, last: bool, stops: &[Stop], whole: bool) -> (Does, After) {
    let title = state(app)
        .and_then(|state| state.services.list.get(list)?.items.get(item).map(|item| item.title().to_owned()))
        .unwrap_or_default();
    let now = || app.show.live().and_then(|at| Shown::of(app, at));
    let live = || After::Known(now());
    let start = |announced: bool, slide: Option<Shown>| Does::Start {
        list,
        item,
        title: title.clone(),
        announced,
        slide,
        otherwise: None,
    };
    // It is refused, and nothing changes: the window says why.
    if whole && let Some(why) = start_refused(app, list, item, stops) {
        return (Does::Say(why), live());
    }
    if whole && app.announced_item_of(list, item, stops).is_some() {
        return (start(true, None), live());
    }
    match stops.get(item) {
        Some(Stop::Song { at, .. }) => {
            let slide = start_step(app, *at, last).and_then(|step| {
                let slide = app.show.presentations().get(*at)?.order().get(step).copied()?;
                Shown::of(app, SlideRef { presentation: *at, slide })
            });
            match slide {
                Some(shown) => (start(false, Some(shown.clone())), After::Known(Some(shown))),
                None => (Does::Nothing, live()),
            }
        }
        Some(Stop::Media(Some(_))) => (start(false, None), live()),
        // Made into slides only as it starts (`App::open_passage_now`); when it can't be (none
        // of its translations installed, its verses not found), nothing starts: started whole,
        // nothing changes on screen, and going on into it Next steps as it would have
        // (`App::continue_playlist`).
        Some(Stop::Passage) => {
            let (instead, after) = if whole { (Does::Nothing, live()) } else { foreseen(app, Command::Next) };
            let after = match after {
                After::Known(shown) => shown,
                After::Unknown => now(),
            };
            let does = Does::Start {
                list,
                item,
                title: title.clone(),
                announced: false,
                slide: None,
                otherwise: Some(Box::new((instead, after))),
            };
            (does, After::Unknown)
        }
        Some(Stop::MediaPlaylist(true)) if whole => (start(false, None), live()),
        _ => (Does::Nothing, live()),
    }
}

/// Whether what a plan was found against has moved since: its refusal, `changed`, naming what
/// moved (`data.moved`).
fn moved(show: &Show, state: Option<&HomeState>, against: &Against) -> Option<Refusal> {
    let (part, what) = match against {
        Against::Nothing => return None,
        Against::Position(was) => {
            if Position::of(show, state).as_ref() == was.as_deref() {
                return None;
            }
            ("show", t("control.plan.show.on_screen", "What is on screen").to_owned())
        }
        Against::Song { at, id, title } => {
            if show.presentations().get(*at).map(|song| song.id) == Some(*id) {
                return None;
            }
            ("song", title.clone())
        }
    };
    let text = tf(
        "control.plan.moved",
        "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
        &[("what", &what)],
    );
    let mut reply = Reply::refused(Code::Changed, text);
    reply.put("moved", json!([part]));
    Some(Refusal(reply))
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Show(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't one of the show's rows.", plan.id))));
    };
    if let Some(refused) = moved(&app.show, state(app), &planned.against) {
        return Err(refused);
    }
    Ok(match planned.change {
        Change::Step { forward, aim, decided, on_from_now, left } => {
            app.note_page_step(on_from_now, left);
            let said = match decided {
                Some(decided) => app
                    .carry_out_step(decided, aim)
                    .map_err(|text| Refusal::of(text, if forward { "next" } else { "previous" }))?,
                None => None,
            };
            app.step_reply(said)
        }
        Change::Edge { last } => {
            let before = app.show.live();
            app.go_to_end(last);
            app.moved_slide_leads(before);
            app.step_reply(None)
        }
        Change::Go { song, word, slide } => {
            // Its file read again first if it changed outside, as finding it by name always did;
            // the slide is then found again in the song as read.
            let slide = if app.freshen(song, false) {
                app.go_slide(song, word.as_deref()).map_err(|text| Refusal::of(text, "go"))?
            } else {
                slide
            };
            app.go_song(song, slide)
        }
        Change::Select { song } => {
            app.freshen(song, false);
            app.select_song(song)
        }
        Change::HotKey { at } => app.show_slide(at),
        Change::HideWords { already: true } => {
            Reply::done(format!("The words are hidden already. {}", app.live_words()))
        }
        Change::HideWords { already: false } => {
            app.key_action(KeyAction::HideWords);
            if !app.show.words_hidden() {
                return Err(Refusal::of("The words could not be hidden.".to_owned(), "words"));
            }
            Reply::done(format!("The words are hidden; the background and media stay. {}", app.live_words()))
        }
        Change::ShowAll { already: true } => shown_already(app),
        Change::ShowAll { already: false } => {
            app.apply(vec![Command::ShowAll]);
            let (click, clicks) = app.click_now();
            Reply::with(all_shown(clicks, &app.live_words()), json!({ "click": click, "clicks": clicks }))
        }
        Change::Clear { clearing, what } => app.clear(clearing, &what),
        Change::Audience(on) => app.audience_on(on),
        Change::Stage(on) => app.stage_on(on),
        Change::Continuous(on) => app.set_continuous(on),
        Change::View(at) => {
            app.view_stays(at).map_err(|text| Refusal::of(text, "view"))?;
            app.switch_view(at)
        }
        Change::AnnounceStop => app.announce_stop(),
    })
}

/// `show-all`'s words once it has shown the slide's steps, so many of them (none: what was still to
/// come by itself): "All 7 steps are shown. On screen: …"
fn all_shown(clicks: usize, live_words: &str) -> String {
    match clicks {
        0 => format!("Everything on the slide is shown. {live_words}"),
        1 => format!("The slide's one step is shown. {live_words}"),
        _ => format!("All {clicks} steps are shown. {live_words}"),
    }
}

/// `show-all`'s reply when nothing on the slide is left to come. Hidden words stay hidden.
fn shown_already(app: &crate::App) -> Reply {
    let said = match app.show.words_hidden() {
        false => "Everything on the slide is shown already.",
        true => "The slide has no steps left to show, and its words are hidden (words show brings them back).",
    };
    let (click, clicks) = app.click_now();
    Reply::with(format!("{said} {}", app.live_words()), json!({ "click": click, "clicks": clicks }))
}

/// What a command that moves the show, or a pick in it, would do if it were carried out now:
/// what the question Live lock asks says (`mcp::outlook`), and what the yes is tied to.
pub(crate) struct Foreseen {
    does: Does,
    after: After,
    /// The slide a pick would be on.
    pick: Option<Shown>,
    /// The slide of a passage it puts on, by its number: made only as it starts.
    verse: Option<usize>,
    id: &'static str,
}

/// What these words would do, for the rows that move the show or its pick, on plan and apply or
/// not; decided where the command itself decides it, and nothing is changed. `None` for any other
/// row ([`foresees`]), and for what can't be known before it is carried out (an item with nothing
/// to show). `Err`: the command's own refusal.
pub(crate) fn foresee(app: &crate::App, parsed: &Parsed) -> Option<Result<Foreseen, Refusal>> {
    let id = parsed.spec.id;
    let refuse = |text: String| Refusal::of(text, parsed.spec.words[0]);
    let of = |(does, after): (Does, After)| Foreseen { does, after, pick: None, verse: None, id };
    let picked = |at: SlideRef| Foreseen { pick: Shown::of(app, at), ..of(foreseen(app, Command::HideWords)) };
    let found = match id {
        "words.show" => match (app.show.shown_again(), app.show.live()) {
            (Some(at), _) => Ok(of(foreseen(app, Command::GoTo(at)))),
            // On screen already.
            (None, Some(_)) => Ok(of((Does::Nothing, After::Unknown))),
            (None, None) => Err("Nothing to show again: no slide was taken off that can come back.".to_owned()),
        },
        "show-picked" => match app.enter_decides() {
            Some(decided) => Ok(of(foreseen_step(app, Some(&decided)))),
            None if state(app).is_some_and(HomeState::bible_view_now) => {
                Err("No verse is picked: pick one first (pick VERSE).".to_owned())
            }
            None => Err("Nothing is picked, and nothing is open to put on screen.".to_owned()),
        },
        "group" => crate::show_cli::group_words(&parsed.words).and_then(|(name, song)| {
            let at = match song {
                Some(song) => app.find_song_as_is(&song)?,
                None => app.group_song(),
            };
            Ok(of(foreseen(app, Command::GoTo(app.group_slide(&name, at)?))))
        }),
        "pick.slide" => app.pick_source().and_then(|(presentation, _)| {
            let number = parsed.rest().first().and_then(|word| word.parse::<usize>().ok()).unwrap_or_default();
            let song = &app.show.presentations()[presentation];
            if !(1..=song.slide_count()).contains(&number) {
                return Err(crate::control::no_such_slide(&song.title, song.slide_count(), &number.to_string()));
            }
            Ok(picked(SlideRef { presentation, slide: number - 1 }))
        }),
        "pick.step" => {
            let forward = parsed.rest().first().is_some_and(|word| word.eq_ignore_ascii_case("next"));
            let state = state(app)?;
            // None: at an end, or nothing picked; the command says which.
            let (to, _) = crate::pick_moved(&app.show, state, forward)?;
            Ok(picked(to))
        }
        "go.aim" => {
            let (words, aim) = match aim_words(parsed.rest()) {
                Ok(read) => read,
                Err(text) => return Some(Err(refuse(text))),
            };
            match app.aimed_item(&aim?) {
                Ok(item) => match app.aimed_slide(item, &words) {
                    Ok(slide) => {
                        let (seen, verse) = item_foreseen(app, front_at(app), item, slide)?;
                        seen.map(|seen| Foreseen { verse, ..of(seen) })
                    }
                    Err(text) => Err(text),
                },
                Err(text) => Err(text),
            }
        }
        "playlist.go" => {
            let services = &state(app)?.services;
            let read = crate::show_cli::playlist_go_words(parsed.rest()).and_then(|(item, slide, list)| {
                let list = app.playlist_at_for_cli(list.as_deref())?;
                Ok((list, crate::service_cli::item_in(&services.list[list], &item)?, slide))
            });
            match read {
                Ok((list, item, None)) => {
                    // Left unopened, something being unfinished in the window: refused.
                    if let Some((_, refusal)) = app.item_kept_unopened(&services.list[list].items[item]) {
                        return Some(Err(refuse(refusal)));
                    }
                    let title = services.list[list].items[item].title().to_owned();
                    Ok(of((Does::Select(title), After::Unknown)))
                }
                // Of whichever playlist it is in: the command brings that one to the front first.
                Ok((list, item, slide)) => {
                    let (seen, verse) = item_foreseen(app, list, item, slide)?;
                    seen.map(|seen| Foreseen { verse, ..of(seen) })
                }
                Err(text) => Err(text),
            }
        }
        "next" | "next.aim" | "previous" | "previous.aim" | "first" | "last" | "go" | "select" | "hotkey"
        | "words.hide" | "show-all" | "clear" | "audience" | "stage" | "continuous" | "view" | "announce.stop" => {
            return Some(plan(app, parsed).map(|plan| match plan.step {
                Step::Show(planned) => of((planned.does, planned.after)),
                _ => of((Does::Nothing, After::Unknown)),
            }));
        }
        _ => return None,
    };
    Some(found.map_err(refuse))
}

/// What `go --aim` or `playlist go` puts on from an item of a playlist, by its place: its slide
/// `slide` (from 1), or it started; and the slide's number for a passage, whose words are made
/// only as it starts. `None` when it has nothing to show.
#[allow(clippy::type_complexity)]
fn item_foreseen(
    app: &crate::App,
    list: usize,
    item: usize,
    slide: Option<usize>,
) -> Option<(Result<(Does, After), String>, Option<usize>)> {
    let (stops, titles) = app.playlist_stops_of(list);
    let song = match (stops.get(item)?, slide) {
        (Stop::Song { at, .. }, Some(number)) => (*at, number),
        (Stop::Passage, Some(number)) => {
            return Some((Ok(started(app, list, item, false, &stops, true)), Some(number)));
        }
        (Stop::Nothing | Stop::Media(None) | Stop::MediaPlaylist(false), _) => return None,
        (_, None | Some(1)) => return Some((Ok(started(app, list, item, false, &stops, true)), None)),
        _ => return None,
    };
    let (presentation, number) = song;
    let count = app.show.presentations().get(presentation).map_or(0, |song| song.slide_count());
    if !(1..=count).contains(&number) {
        let title = titles.get(item).map(String::as_str).unwrap_or_default();
        return Some((Err(crate::control::no_such_slide(title, count, &number.to_string())), None));
    }
    Some((Ok(foreseen(app, Command::GoTo(SlideRef { presentation, slide: number - 1 }))), None))
}

/// Whether a row's effect on the show is worked out by [`foresee`]: where that gives nothing, it
/// can't be known before.
pub(crate) fn foresees(id: &str) -> bool {
    matches!(
        id,
        "words.show"
            | "show-picked"
            | "group"
            | "pick.slide"
            | "pick.step"
            | "go.aim"
            | "playlist.go"
            | "next"
            | "next.aim"
            | "previous"
            | "previous.aim"
            | "first"
            | "last"
            | "go"
            | "select"
            | "hotkey"
            | "words.hide"
            | "show-all"
            | "clear"
            | "audience"
            | "stage"
            | "continuous"
            | "view"
            | "announce.stop"
    )
}

/// The words of a slide as one line, its texts and lines parted by a slash.
pub(crate) fn slide_line(show: &Show, at: SlideRef) -> String {
    let slide = show.presentations().get(at.presentation).and_then(|song| song.slide(at.slide));
    slide.map(|(_, slide)| words_line(slide)).unwrap_or_default()
}

/// The words of a slide, a song's or a prop's, as one line, as [`slide_line`] gives them.
pub(crate) fn words_line(slide: &sp_model::Slide) -> String {
    let texts: Vec<String> = slide.texts().into_iter().map(|(_, text)| text).collect();
    let lines = texts.iter().flat_map(|text| text.lines()).map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" / ")
}

impl Foreseen {
    /// What the question says of it, in the window's language, for a volunteer: what would go up
    /// or come off, by its title, the slide's number and its first words. Every name and word
    /// that isn't the app's own is quoted (`quoted`), so it can't pass for the app's.
    pub fn asked(&self, app: &crate::App, quoted: impl Fn(&str) -> String) -> String {
        let named = |shown: &Shown| quoted(&shown.named());
        let slide = |shown: &Shown| {
            let words = slide_line(&app.show, shown.at);
            let words = match words.is_empty() {
                true => t("mcp.confirm.no_words", "(no words)").to_owned(),
                false => quoted(&words),
            };
            tf(
                "mcp.confirm.slide",
                "Show slide {slide} of {song} on the audience screens: {words}",
                &[("slide", &shown.slide.to_string()), ("song", &named(shown)), ("words", &words)],
            )
        };
        if let Some(shown) = &self.pick {
            return tf(
                "mcp.confirm.pick",
                "Pick slide {slide} of {song} to go on screen next.",
                &[("slide", &shown.slide.to_string()), ("song", &named(shown))],
            );
        }
        match &self.does {
            Does::Slide(shown) => slide(shown),
            Does::Start { slide: Some(shown), .. } => slide(shown),
            Does::Start { title, .. } if let Some(number) = self.verse => tf(
                "mcp.confirm.passage_slide",
                "Show slide {slide} of {passage} on the audience screens.",
                &[("slide", &number.to_string()), ("passage", &quoted(title))],
            ),
            Does::Start { title, announced: true, .. } => {
                tf("mcp.confirm.announce", "Play {item} on the Announcements layer.", &[("item", &quoted(title))])
            }
            Does::Start { title, .. } => {
                tf("mcp.confirm.start", "Start {item} on the audience screens.", &[("item", &quoted(title))])
            }
            Does::HideWords(shown) => tf(
                "mcp.confirm.hide_words",
                "Take the words off slide {slide} of {song}.",
                &[("slide", &shown.slide.to_string()), ("song", &named(shown))],
            ),
            Does::Select(title) => tf("mcp.confirm.open", "Open {item} in the window.", &[("item", &quoted(title))]),
            // The rest name nothing: the plan's own words.
            other => said(other),
        }
    }

    /// What a yes is tied to of what would come of it: each slide by its song's id and revision
    /// and its place, an item by the playlist's revision and its place.
    pub fn tie(&self, app: &crate::App) -> Value {
        let slide = |shown: &Option<Shown>| {
            shown.as_ref().map(|shown| {
                let song = app.show.presentations().get(shown.at.presentation);
                json!([shown.json(), song.map(|song| [song.id.to_string(), crate::control::revs::song_rev(song)])])
            })
        };
        let after = match &self.after {
            After::Known(shown) => json!(slide(shown)),
            After::Unknown => json!("unknown"),
        };
        let item = match &self.does {
            Does::Start { list, item, .. } => {
                state(app).and_then(|state| Some((*item, state.services.list.get(*list)?.rev())))
            }
            _ => None,
        };
        json!({"does": word(&self.does), "said": said(&self.does), "after": after, "item": item, "pick": slide(&self.pick)})
    }

    /// The slide it puts on screen, whose own actions and macros are then done too.
    pub fn puts_on(&self) -> Option<SlideRef> {
        match &self.does {
            Does::Slide(shown) | Does::Start { slide: Some(shown), .. } => Some(shown.at),
            _ => None,
        }
    }

    /// Whether what goes up isn't seen in it whole: an item started that isn't a song's slide (a
    /// passage, made into slides as it starts; a picture, a video, a media playlist).
    pub fn starts_unseen(&self) -> bool {
        matches!(self.does, Does::Start { slide: None, .. })
    }

    /// What a step (or `show-all`) would do, for `sp mcp`'s own question (`mcp_control`'s check of
    /// one): the slide it would put on with its words, the item it would start, or the reply when it
    /// would change nothing. `None` for a command that isn't a step.
    pub fn step(&self, app: &crate::App) -> Option<Value> {
        if !STEPS.contains(&self.id) && self.id != "show-all" {
            return None;
        }
        let slide = match &self.does {
            Does::Slide(shown) | Does::Start { slide: Some(shown), .. } => {
                let mut slide = shown.json();
                slide["words"] = json!(slide_line(&app.show, shown.at));
                Some(slide)
            }
            _ => None,
        };
        let item = match &self.does {
            Does::Start { title, .. } => Some(title),
            _ => None,
        };
        let nothing = self.nothing(app).map(|reply| reply.text);
        Some(json!({"does": word(&self.does), "slide": slide, "item": item, "nothing": nothing}))
    }

    /// The reply when it would change nothing: a step at an end of what it steps through, or
    /// words hidden or on screen already. The command isn't carried out, and nobody is asked.
    pub fn nothing(&self, app: &crate::App) -> Option<Reply> {
        let now = if STEPS.contains(&self.id) { app.up_words() } else { app.live_words() };
        match &self.does {
            Does::Stay(end) => {
                Some(app.with_click(Reply::with(format!("{} {now}", end.words()), json!({ "at_end": true }))))
            }
            Does::Say(words) => Some(app.with_click(Reply::done(format!("{words} {now}")))),
            Does::HiddenAlready => Some(Reply::done(format!("The words are hidden already. {now}"))),
            Does::Nothing if self.id == "words.show" => {
                Some(Reply::done(format!("The words are on screen already. {now}")))
            }
            Does::Nothing if self.id == "show-all" => Some(shown_already(app)),
            Does::Nothing if STEPS.contains(&self.id) => Some(app.with_click(Reply::done(now))),
            _ => None,
        }
    }
}

/// The rows that step the show: when they have nowhere to go, they do nothing.
const STEPS: [&str; 6] = ["next", "next.aim", "previous", "previous.aim", "first", "last"];

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sp_model::parse_song_text;

    use super::*;

    fn a_show() -> Show {
        Show::new(vec![
            Arc::new(parse_song_text("One", "[Verse 1]\nA\n\n[Chorus]\nB\n\n[Ending]\nC\n")),
            Arc::new(parse_song_text("Two", "[Verse 1]\nD\n\n[Ending]\nE\n")),
        ])
    }

    fn at(presentation: usize, slide: usize) -> SlideRef {
        SlideRef { presentation, slide }
    }

    /// A plan found against where the show stands is carried out while it still stands there,
    /// and refused (`changed`, naming the show) once anything a step is decided from has moved:
    /// the slide on screen, a build, the words hidden, the song shown, a song changed, or in the
    /// window the open item, the playlist listed or in front, the Bible page, Continuous or the
    /// pick. Nothing is carried out from wherever the show is now.
    #[test]
    fn a_plan_carried_out_after_the_show_moved_is_refused() {
        let mut show = a_show();
        show.apply(Command::GoTo(at(0, 1)));
        let mut state = HomeState::default();
        let against = Against::position(&show, Some(&state));
        assert!(moved(&show, Some(&state), &against).is_none(), "nothing moved");
        type Moves = fn(&mut Show, &mut HomeState);
        let changes: [(&str, Moves); 10] = [
            ("the next slide", |show, _| _ = show.apply(Command::Next)),
            ("a clear", |show, _| _ = show.apply(Command::Clear(sp_engine::Layer::Slides))),
            ("the words hidden", |show, _| _ = show.apply(Command::HideWords)),
            ("another song shown", |show, _| _ = show.apply(Command::Select(1))),
            ("a song changed", |show, _| _ = show.replace_presentation(1, Arc::new(parse_song_text("Two", "F\n")))),
            ("the open item", |_, state| state.services.chosen = Some(0)),
            ("the playlist listed", |_, state| state.playlist_open = !state.playlist_open),
            ("the Bible page", |_, state| state.bible_open = !state.bible_open),
            ("Continuous", |_, state| state.continuous = !state.continuous),
            ("a song a command put up", |_, state| state.show_by_command(1)),
        ];
        for (what, change) in changes {
            let (mut show, mut state) = (a_show(), HomeState::default());
            show.apply(Command::GoTo(at(0, 1)));
            let against = Against::position(&show, Some(&state));
            change(&mut show, &mut state);
            let Some(Refusal(refused)) = moved(&show, Some(&state), &against) else { panic!("{what}: not refused") };
            assert_eq!(refused.code.as_deref(), Some("changed"), "{what}");
            assert_eq!(refused.data["moved"], json!(["show"]), "{what}");
            assert!(
                refused.text.starts_with("What is on screen changed since this was planned"),
                "{what}: {}",
                refused.text
            );
        }
        // A song named is found again by its id: moved, or another in its place, is refused.
        let against = Against::Song { at: 1, id: show.presentations()[1].id, title: "Two".to_owned() };
        assert!(moved(&show, Some(&state), &against).is_none());
        show.replace_presentation(1, Arc::new(parse_song_text("Two", "D\n")));
        let Some(Refusal(refused)) = moved(&show, Some(&state), &against) else { panic!("another song in its place") };
        assert_eq!((refused.code.as_deref(), &refused.data["moved"]), (Some("changed"), &json!(["song"])));
        // A switch, or a clear, does the same whatever the show is doing.
        state.continuous = !state.continuous;
        assert!(moved(&show, Some(&state), &Against::Nothing).is_none());
    }

    /// `--going-on` lets Next and Previous by only while a slide is on the audience's layer: refused
    /// before anything has been shown and right after a clear, with a reply that says so and a code
    /// of its own, where the bare words, and an aim without it, are let by as before.
    #[test]
    fn going_on_is_refused_unless_a_slide_is_on_screen() {
        let read = |show: &Show, word: &str, rest: &[&str]| {
            let rest: Vec<String> = rest.iter().map(|word| (*word).to_owned()).collect();
            step_words(show, word, &rest, false)
                .map_err(|Refusal(reply)| (reply.code.as_deref().unwrap_or_default().to_owned(), reply.text))
        };
        let nothing = "Nothing is on screen to go on from, so nothing was put on screen.";
        let refused = Err(("nothing_done".to_owned(), nothing.to_owned()));
        let aimed = Aim { item: "2".to_owned(), rev: None };
        let mut show = a_show();
        for word in ["next", "previous", "back"] {
            show.apply(Command::Clear(sp_engine::Layer::Slides));
            assert_eq!(read(&show, word, &["--going-on"]), refused, "{word} with nothing on screen");
            assert_eq!(read(&show, word, &["--aim", "2", "--going-on"]), refused, "{word} aimed");
            assert_eq!(read(&show, word, &[]), Ok(None), "{word} alone is as it was");
            assert_eq!(read(&show, word, &["--aim", "2"]), Ok(Some(aimed.clone())), "{word} aimed alone is as it was");
            show.apply(Command::GoTo(at(0, 1)));
            assert_eq!(read(&show, word, &["--going-on"]), Ok(None), "{word} with a slide on screen");
            assert_eq!(read(&show, word, &["--going-on", "--aim", "2"]), Ok(Some(aimed.clone())), "{word} aimed");
            // The slide is still there, without its words.
            show.apply(Command::HideWords);
            assert_eq!(read(&show, word, &["--going-on"]), Ok(None), "{word} with the words hidden");
        }
        show.apply(Command::Clear(sp_engine::Layer::Slides));
        assert_eq!(read(&show, "next", &["--going-on"]), refused, "right after a clear");
        let usage = Err(("usage".to_owned(), "next [--aim ITEM [--rev REV]] [--going-on]".to_owned()));
        assert_eq!(read(&show, "next", &["--going-on", "--going-on"]), usage);
        assert_eq!(read(&show, "next", &["zzz"]), usage);
    }

    /// What each move is said to put on screen is what `Show::apply` then puts there, from each
    /// place a show can stand: in a song, at either end, after a clear, with the words hidden,
    /// with a build to set going or take back, past a switched-off slide, and a slide or step
    /// that isn't there.
    #[test]
    fn each_move_puts_on_screen_what_it_said_it_would() {
        fn check(show: &mut Show, command: Command, why: &str) {
            let said = moves(show, command);
            let before = show.live();
            let changes = show.apply(command);
            match said {
                Moves::Slide(at) => assert_eq!(show.live(), Some(at), "{why}: {command:?}"),
                Moves::Build { .. } => {
                    assert!(changes.builds, "{why}: {command:?} set no build going");
                    assert_eq!(show.live(), before, "{why}: {command:?}");
                }
                Moves::Nothing => {
                    assert_eq!(show.live(), before, "{why}: {command:?}");
                    assert!(!changes.builds, "{why}: {command:?}");
                }
            }
        }
        let every = [
            Command::Next,
            Command::Previous,
            Command::First,
            Command::Last,
            Command::GoTo(at(0, 1)),
            Command::GoTo(at(1, 1)),
            Command::GoTo(at(0, 9)),
            Command::GoTo(at(5, 0)),
            Command::GoToStep { presentation: 0, step: 2 },
            Command::GoToStep { presentation: 1, step: 7 },
        ];
        // Each move from each place.
        type Place = fn(&mut Show);
        let places: [(&str, Place); 7] = [
            ("nothing shown yet", |_| {}),
            ("in a song", |show| _ = show.apply(Command::GoTo(at(0, 1)))),
            ("at its end", |show| _ = show.apply(Command::GoTo(at(0, 2)))),
            ("at its start", |show| _ = show.apply(Command::GoTo(at(0, 0)))),
            ("cleared at its end", |show| {
                show.apply(Command::GoTo(at(0, 2)));
                show.apply(Command::Clear(sp_engine::Layer::Slides));
            }),
            ("its words hidden at its end", |show| {
                show.apply(Command::GoTo(at(0, 2)));
                show.apply(Command::HideWords);
            }),
            ("another song shown", |show| {
                show.apply(Command::GoTo(at(0, 1)));
                show.apply(Command::Select(1));
            }),
        ];
        for (why, place) in places {
            for command in every {
                let mut show = a_show();
                place(&mut show);
                check(&mut show, command, why);
            }
        }
        // A switched-off slide is passed over, and goes on nowhere itself.
        let mut song = parse_song_text("Off", "[Verse 1]\nA\n\n[Verse 2]\nB\n\n[Ending]\nC\n");
        song.groups[1].slides[0].enabled = false;
        for command in every.into_iter().chain([Command::GoTo(at(0, 1))]) {
            let mut show = Show::new(vec![Arc::new(song.clone())]);
            show.apply(Command::GoTo(at(0, 0)));
            check(&mut show, command, "a switched-off slide");
        }
        // A click build: Next sets it going, Previous takes it back.
        let mut song = parse_song_text("Song", "A\n\nB\n");
        let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
        song.groups[0].slides[0].objects[0].build_in = Some(click);
        let mut show = Show::new(vec![Arc::new(song)]);
        show.apply(Command::GoTo(at(0, 0)));
        assert_eq!(moves(&show, Command::Next), Moves::Build { forward: true });
        check(&mut show, Command::Next, "a build left");
        assert_eq!(moves(&show, Command::Previous), Moves::Build { forward: false });
        check(&mut show, Command::Previous, "a build to take back");
        check(&mut show, Command::Next, "the build again");
        check(&mut show, Command::Next, "then the slide after");
    }

    #[test]
    fn show_all_says_how_many_steps_are_shown() {
        let on = "On screen: Talk, slide 2 of 5.";
        assert_eq!(all_shown(7, on), "All 7 steps are shown. On screen: Talk, slide 2 of 5.");
        assert_eq!(all_shown(1, on), "The slide's one step is shown. On screen: Talk, slide 2 of 5.");
        assert_eq!(all_shown(0, on), "Everything on the slide is shown. On screen: Talk, slide 2 of 5.");
        assert!(foresees("show-all"));
        assert_eq!(word(&Does::ShowAll(7)), "show_all");
        assert!(said(&Does::ShowAll(7)).contains("all its steps at once"));
    }

    /// Working out a plan's position reads the show and the window and changes neither.
    #[test]
    fn finding_where_the_show_stands_changes_nothing() {
        let mut show = a_show();
        show.apply(Command::GoTo(at(0, 2)));
        show.apply(Command::HideWords);
        let state = HomeState::default();
        let before = (show.live(), show.cursor(), show.step(), show.words_hidden(), show.version());
        let first = Position::of(&show, Some(&state));
        assert_eq!(Position::of(&show, Some(&state)), first, "the same each time");
        assert_eq!((show.live(), show.cursor(), show.step(), show.words_hidden(), show.version()), before);
    }
}
