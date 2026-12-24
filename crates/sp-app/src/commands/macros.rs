//! The macros on plan and apply (`commands::perform`): `macro new`, `add`, `step`, `move`,
//! `remove`, `startup` and `delete`. `macro run` isn't: what its steps do depends on what the
//! steps before them did (`perform`'s table says more).
//!
//! Each plan reads its words as the command always did, with the same refusals: an AI
//! assistant's change to the steps of a macro that runs when SoftPresenter opens among them.
//! Its steps are found, by their names, as they are planned, and nothing is changed. Carrying
//! it out finds the macro again by its id, and is refused (`changed`) when anything of it isn't
//! as the plan found it.
//!
//! Words no row fits (`macro`, `macro foo`) come through the same two halves
//! (`App::ctl_macro`), so there is one way of reading them.

use serde_json::{Value, json};
use sp_model::{ShowAction, Uuid};

use super::codes::Code;
use super::ids::find as find_by_id;
use super::perform::{Outcome, Plan, Refusal, Run, Step as PlanStep};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::home::HomeState;
use crate::i18n::tf;
use crate::macros::Macro;
use crate::make_cli::{parse_move, step_place, step_texts, steps_start, wants_yes};

/// The macro rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A macro row's plan.
#[derive(Clone, Debug)]
pub struct Planned {
    /// The macro as it was found; `None` for a new one.
    made: Option<Box<Macro>>,
    change: Change,
}

#[derive(Clone, Debug)]
enum Change {
    New {
        name: String,
    },
    Add {
        steps: Vec<Step>,
    },
    /// The step at `place` does `now` instead of what it `was`.
    Step {
        place: usize,
        now: Step,
        was: Step,
    },
    /// The step at `from` goes to `to`; no change when they are the same.
    Move {
        from: usize,
        to: usize,
        step: Step,
    },
    Remove {
        place: usize,
        step: Step,
    },
    Startup(bool),
    Delete,
}

/// A step, and what it does in words: in the window's language for the plan, and in English for
/// the reply.
#[derive(Clone, Debug)]
pub(crate) struct Step {
    action: ShowAction,
    said: String,
    replied: String,
}

/// What a macro's words are read against.
pub(crate) trait Desk {
    fn state(&self) -> Option<&HomeState>;
    /// Whether an AI assistant sent the command.
    fn assistant(&self) -> bool;
    /// One step typed in the words `macro add` takes.
    fn step(&self, typed: &str) -> Result<ShowAction, String>;
    /// What a step does, in words: in the window's language, and in English.
    fn said(&self, step: &ShowAction) -> (String, String);
}

impl Desk for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn assistant(&self) -> bool {
        self.mcp_call
    }

    fn step(&self, typed: &str) -> Result<ShowAction, String> {
        self.parse_step(typed)
    }

    fn said(&self, step: &ShowAction) -> (String, String) {
        (self.action_said(step), self.action_words(step))
    }
}

impl Planned {
    pub fn words(&self) -> String {
        let name = match (&self.made, &self.change) {
            (_, Change::New { name }) => name.as_str(),
            (Some(made), _) => made.name.as_str(),
            (None, _) => "",
        };
        match &self.change {
            Change::New { .. } => tf("control.plan.macro.new", "Make the macro {macro}.", &[("macro", name)]),
            Change::Add { steps } => {
                let steps: Vec<&str> = steps.iter().map(|step| step.said.as_str()).collect();
                tf(
                    "control.plan.macro.add",
                    "Add to the macro {macro}: {steps}.",
                    &[("macro", name), ("steps", &steps.join("; "))],
                )
            }
            Change::Step { place, now, was } => tf(
                "control.plan.macro.step",
                "Step {number} of the macro {macro} does this instead: {now} (it was {was}).",
                &[("macro", name), ("number", &(place + 1).to_string()), ("now", &now.said), ("was", &was.said)],
            ),
            Change::Move { from, to, step } if from == to => tf(
                "control.plan.macro.there_already",
                "Step {number} of the macro {macro} ({step}) is there already; change nothing.",
                &[("macro", name), ("number", &(from + 1).to_string()), ("step", &step.said)],
            ),
            Change::Move { from, to, step } => tf(
                "control.plan.macro.move",
                "Move step {number} of the macro {macro} ({step}) to place {to}.",
                &[
                    ("macro", name),
                    ("number", &(from + 1).to_string()),
                    ("step", &step.said),
                    ("to", &(to + 1).to_string()),
                ],
            ),
            Change::Remove { place, step } => tf(
                "control.plan.macro.remove",
                "Take step {number} out of the macro {macro}: {step}.",
                &[("macro", name), ("number", &(place + 1).to_string()), ("step", &step.said)],
            ),
            Change::Startup(true) => tf(
                "control.plan.macro.startup_on",
                "Run the macro {macro} when SoftPresenter opens.",
                &[("macro", name)],
            ),
            Change::Startup(false) => tf(
                "control.plan.macro.startup_off",
                "Don't run the macro {macro} when SoftPresenter opens.",
                &[("macro", name)],
            ),
            Change::Delete => tf("control.plan.macro.delete", "Delete the macro {macro}.", &[("macro", name)]),
        }
    }

    /// The macro (`id`, `name`; a new one's name alone), what is done with it (`does`), the
    /// number of the step it is done to (`step`) or it goes `to`, the `steps` added or put in
    /// its place, and whether it runs when the app opens (`on`).
    pub fn data(&self) -> Value {
        let made = match (&self.made, &self.change) {
            (_, Change::New { name }) => json!({"name": name}),
            (Some(made), _) => json!({"id": made.id, "name": made.name}),
            (None, _) => Value::Null,
        };
        let mut data = match &self.change {
            Change::New { .. } => json!({"does": "new"}),
            Change::Add { steps } => {
                let steps: Vec<&str> = steps.iter().map(|step| step.said.as_str()).collect();
                json!({"does": "add", "steps": steps})
            }
            Change::Step { place, now, .. } => json!({"does": "step", "step": place + 1, "steps": [now.said]}),
            Change::Move { from, to, .. } => {
                json!({"does": if from == to { "nothing" } else { "move" }, "step": from + 1, "to": to + 1})
            }
            Change::Remove { place, .. } => json!({"does": "remove", "step": place + 1}),
            Change::Startup(on) => json!({"does": "startup", "on": on}),
            Change::Delete => json!({"does": "delete"}),
        };
        data["macro"] = made;
        data
    }
}

/// Whether these are the words of `macro run`, which isn't on plan.
pub(crate) fn runs(args: &[String]) -> bool {
    args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("run"))
}

/// What a `macro` command but `macro run` would do, from its words (`macro` first) and the
/// macros as they are; or its refusal. Any words: those of a row, and those no row fits.
pub(crate) fn read(desk: &impl Desk, args: &[String]) -> Result<Planned, Refusal> {
    let refuse = |text: String| Refusal::of(text, "macro");
    let state = desk.state().ok_or_else(|| refuse("The app isn't ready.".to_owned()))?;
    let words = args.get(2..).unwrap_or_default();
    // The macro a name, a number or an id stands for.
    let found = |typed: &str| {
        let (names, ids): (Vec<String>, Vec<Uuid>) =
            state.macros.iter().map(|made| (made.name.clone(), made.id)).unzip();
        find_by_id("macro", &names, &ids, typed).map(|at| &state.macros[at]).map_err(refuse)
    };
    // The same, for a change to its steps: not an assistant's, when it runs at the start.
    let found_to_change = |typed: &str| {
        let made = found(typed)?;
        if desk.assistant() && made.on_startup { Err(kept(made)) } else { Ok(made) }
    };
    let step = |typed: &str| {
        let action = desk.step(typed).map_err(refuse)?;
        if desk.assistant() {
            may_send(&action, typed)?;
        }
        Ok::<Step, Refusal>(said(desk, action))
    };
    let place = |made: &Macro, number: usize| step_place(&made.name, made.actions.len(), number).map_err(refuse);
    let of = |made: &Macro, change: Change| Planned { made: Some(Box::new(made.clone())), change };
    let sub = args.get(1).map(|word| word.to_lowercase()).unwrap_or_default();
    Ok(match (sub.as_str(), words) {
        ("new", _) => {
            let name = words.join(" ").trim().to_owned();
            if name.is_empty() {
                return Err(refuse("macro new NAME".to_owned()));
            }
            if taken(state, &name) {
                return Err(refuse(format!("There is a macro called {name} already.")));
            }
            Planned { made: None, change: Change::New { name } }
        }
        // `macro add NAME STEP [; STEP…]`
        ("add", _) => {
            let usage = "macro add NAME STEP [then STEP…]   steps: clear all|slide|media|props|messages|audio|announcements, show|hide message NAME, \
                     show|hide prop NAME, start|stop|reset timer NAME, audience on|off, song SONG, media ITEM, \
                     announce SONG|media ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual";
            let at = steps_start(words, &names(state), false).ok_or_else(|| refuse(usage.to_owned()))?;
            let made = found_to_change(&words[..at].join(" "))?;
            let steps = step_texts(&words[at..]).iter().map(|typed| step(typed)).collect::<Result<Vec<_>, _>>()?;
            if steps.is_empty() {
                return Err(refuse(usage.to_owned()));
            }
            of(made, Change::Add { steps })
        }
        // `macro step NAME N STEP`: step N does this instead, at the same point.
        ("step", _) => {
            let usage = || refuse("macro step NAME N STEP   (STEP in the words macro add takes)".to_owned());
            let at = steps_start(words, &names(state), true).ok_or_else(usage)?;
            let number = words[at - 1].parse::<usize>().map_err(|_| usage())?;
            let made = found_to_change(&words[..at - 1].join(" "))?;
            let place = place(made, number)?;
            let now = match step_texts(&words[at..]).as_slice() {
                [typed] => step(typed)?,
                [] => return Err(usage()),
                _ => return Err(refuse("macro step changes one step; add more with macro add.".to_owned())),
            };
            of(made, Change::Step { place, now, was: said(desk, made.actions[place].clone()) })
        }
        // `macro move NAME N to M`: step N becomes step M, the steps between closing up.
        ("move", _) => {
            let (name, from, to) = parse_move(words).ok_or_else(|| refuse("macro move NAME N to M".to_owned()))?;
            let made = found_to_change(&name)?;
            let (from, to) = (place(made, from)?, place(made, to)?);
            of(made, Change::Move { from, to, step: said(desk, made.actions[from].clone()) })
        }
        // `macro startup NAME on|off`: run it when SoftPresenter opens, or not.
        ("startup", [name @ .., on])
            if !name.is_empty() && (on.eq_ignore_ascii_case("on") || on.eq_ignore_ascii_case("off")) =>
        {
            of(found(&name.join(" "))?, Change::Startup(on.eq_ignore_ascii_case("on")))
        }
        ("startup", _) => return Err(refuse("macro startup NAME on|off".to_owned())),
        // `macro remove NAME N`
        ("remove", [name @ .., number]) if !name.is_empty() => {
            let number = number.parse::<usize>().map_err(|_| refuse("macro remove NAME N".to_owned()))?;
            let made = found_to_change(&name.join(" "))?;
            let place = place(made, number)?;
            of(made, Change::Remove { place, step: said(desk, made.actions[place].clone()) })
        }
        ("remove", _) => return Err(refuse("macro remove NAME N".to_owned())),
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        ("delete", _) => {
            let (_, name) = wants_yes(words);
            let made = found_to_change(&name.join(" "))?;
            state.leaves_open_item(made.id, &made.name).map_err(refuse)?;
            of(made, Change::Delete)
        }
        _ => return Err(refuse("macro run NAME".to_owned())),
    })
}

/// An AI assistant's change to a macro that runs when SoftPresenter opens, refused: its steps,
/// or deleting it, would change what happens at the next start, after the assistant's grant
/// has ended (and Undo with it), with no Hold or rate to stop it (as `macro startup` is on
/// agents' never-list, `mcp::grant`). The person sets it at the computer; an assistant may
/// change a macro that doesn't run then.
fn kept(made: &Macro) -> Refusal {
    Refusal(Reply::refused(
        Code::RefusedHere,
        format!(
            "{} runs when SoftPresenter opens, so its steps are set at the computer, not by an AI assistant: they would run after its full control has ended.",
            made.name
        ),
    ))
}

/// Whether an AI assistant may send what a step does as a command of its own; else its refusal. A
/// macro gives nobody more than they have: a step an assistant couldn't send itself, it can't put
/// in a macro and run. (One a person put there on purpose, an assistant may run.)
fn may_send(step: &ShowAction, typed: &str) -> Result<(), Refusal> {
    crate::mcp::policy::decide_full(&command_of(step)).map(|_| ()).map_err(|(code, why)| {
        let text = format!(
            "An AI assistant can't put the step \u{201c}{typed}\u{201d} in a macro: it may not send that itself. {why}"
        );
        Refusal(Reply::refused(code, text))
    })
}

/// The command that does what a step does, for who may send it: its shape alone counts, so what it
/// names is given by its id, or as one word.
fn command_of(step: &ShowAction) -> Vec<String> {
    use sp_model::{Announced, ClearWhat, TimerDo};
    let words = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
    let shown = |show: bool| if show { "show" } else { "hide" };
    match step {
        ShowAction::Clear { what } => words(&[
            "clear",
            match what {
                ClearWhat::All => "all",
                ClearWhat::Slide => "slide",
                ClearWhat::Media => "media",
                ClearWhat::Props => "props",
                ClearWhat::Messages => "messages",
                ClearWhat::Audio => "audio",
                ClearWhat::Announcements => "announcements",
            },
        ]),
        ShowAction::Message { id, show } => words(&["message", shown(*show), &format!("#{id}")]),
        ShowAction::Prop { id, show } => words(&["prop", shown(*show), &format!("#{id}")]),
        ShowAction::Timer { id, act } => {
            let act = match act {
                TimerDo::Start => "start",
                TimerDo::Stop => "stop",
                TimerDo::Reset => "reset",
            };
            words(&["timer", act, &format!("#{id}")])
        }
        ShowAction::Audience { on } => words(&["audience", if *on { "on" } else { "off" }]),
        ShowAction::Song { .. } => words(&["go", "1"]),
        ShowAction::Media { id } => words(&["media", "show", &format!("#{id}")]),
        ShowAction::Announce { what: Announced::Song { .. } } => words(&["announce", "1"]),
        ShowAction::Announce { what: Announced::Media { id } } => words(&["announce", "media", &format!("#{id}")]),
        ShowAction::Announce { what: Announced::MediaPlaylist { id } } => {
            words(&["announce", "media-playlist", &format!("#{id}")])
        }
        ShowAction::CanvaSync => words(&["canva", "sync"]),
        ShowAction::Version { id: None, .. } => words(&["version", "off"]),
        ShowAction::Version { id: Some(id), keep: false } => words(&["version", "use", &format!("#{id}")]),
        ShowAction::Version { id: Some(id), keep: true } => words(&["version", "use", &format!("#{id}"), "--keep"]),
    }
}

fn said(desk: &impl Desk, action: ShowAction) -> Step {
    let (said, replied) = desk.said(&action);
    Step { action, said, replied }
}

fn names(state: &HomeState) -> Vec<String> {
    state.macros.iter().map(|made| made.name.clone()).collect()
}

fn taken(state: &HomeState, name: &str) -> bool {
    state.macros.iter().any(|made| made.name.eq_ignore_ascii_case(name))
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    read(app, &parsed.words).map(|planned| Plan { id: parsed.spec.id, step: PlanStep::Macro(planned) })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    match plan.step {
        PlanStep::Macro(planned) => carry_out(app, planned),
        _ => Err(Refusal(Reply::failed(format!("{} isn't a macro row.", plan.id)))),
    }
}

/// Carries out what [`read`] found, and its reply.
pub(crate) fn carry_out(app: &mut crate::App, planned: Planned) -> Outcome {
    match app.running.as_mut() {
        Some(running) => change(&mut running.home_state, planned),
        None => Err(Refusal::of("The app isn't ready.".to_owned(), "macro")),
    }
}

/// Changes the list of macros as planned.
fn change(state: &mut HomeState, planned: Planned) -> Outcome {
    let (was, change) = match (planned.made, planned.change) {
        (_, Change::New { name }) => {
            if taken(state, &name) {
                return Err(Refusal::moved("macro", &name));
            }
            state.macros.push(Macro::new(name.clone()));
            state.macros_changed = true;
            return Ok(Reply::done(format!("Made the macro {name}; give it steps with macro add {name} STEP.")));
        }
        (Some(was), change) => (was, change),
        (None, _) => return Err(Refusal(Reply::failed("No macro was planned."))),
    };
    let at = state.macros.iter().position(|made| *made == *was).ok_or_else(|| Refusal::moved("macro", &was.name))?;
    if matches!(change, Change::Delete) {
        state.leaves_open_item(was.id, &was.name).map_err(|text| Refusal::of(text, "macro"))?;
        let gone = state.delete_macro(at).ok_or_else(|| Refusal::of("That macro is gone.".to_owned(), "macro"))?;
        return Ok(Reply::done(format!("Deleted the macro {}.", gone.name)));
    }
    let made = &mut state.macros[at];
    let name = made.name.clone();
    let reply = match change {
        Change::New { .. } | Change::Delete => return Err(Refusal(Reply::failed("Nothing was left to change."))),
        Change::Add { steps } => {
            let said: Vec<String> = steps.iter().map(|step| step.replied.clone()).collect();
            made.actions.extend(steps.into_iter().map(|step| step.action));
            format!("{name}: added {}.", said.join("; "))
        }
        Change::Step { place, now, was } => {
            made.replace_step(place, now.action).ok_or_else(|| Refusal::moved("macro", &name))?;
            format!("{name}: step {} is now {} (it was {}).", place + 1, now.replied, was.replied)
        }
        Change::Move { from, to, step } => {
            if !made.move_step(from, to) {
                return Ok(Reply::done(format!("{name}: step {} is there already.", from + 1)));
            }
            format!("{name}: {} is now step {}.", step.replied, to + 1)
        }
        Change::Remove { place, .. } => {
            made.actions.remove(place);
            format!("Took step {} out of {name}.", place + 1)
        }
        Change::Startup(on) => {
            made.on_startup = on;
            if on {
                format!("{name} runs when SoftPresenter opens.")
            } else {
                format!("{name} no longer runs when SoftPresenter opens.")
            }
        }
    };
    state.macros_changed = true;
    Ok(Reply::done(reply))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};
    use sp_model::ClearWhat;

    /// The macros without the app: a step is `clear slide` or `clear all`.
    struct Bench {
        state: HomeState,
        assistant: bool,
    }

    impl Desk for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn assistant(&self) -> bool {
            self.assistant
        }

        fn step(&self, typed: &str) -> Result<ShowAction, String> {
            match typed {
                "clear slide" => Ok(ShowAction::Clear { what: ClearWhat::Slide }),
                "clear all" => Ok(ShowAction::Clear { what: ClearWhat::All }),
                "canva sync" => Ok(ShowAction::CanvaSync),
                other => Err(format!("{other}? Say clear all.")),
            }
        }

        fn said(&self, step: &ShowAction) -> (String, String) {
            (format!("window's {step:?}"), format!("{step:?}"))
        }
    }

    /// Start (two steps, run when the app opens) and Other (none).
    fn a_bench() -> Bench {
        let mut start = Macro::new("Start".to_owned());
        start.actions = vec![ShowAction::Clear { what: ClearWhat::All }, ShowAction::Audience { on: true }];
        start.on_startup = true;
        let state = HomeState { macros: vec![start, Macro::new("Other".to_owned())], ..HomeState::default() };
        Bench { state, assistant: false }
    }

    const ROWS: &[(&str, &[&str], &str)] = &[
        ("macro.new", &["macro", "new", "Closing"], "Make the macro Closing."),
        ("macro.add", &["macro", "add", "Other", "clear", "slide"], "Add to the macro Other: window's"),
        (
            "macro.step",
            &["macro", "step", "Start", "2", "clear", "slide"],
            "Step 2 of the macro Start does this instead",
        ),
        ("macro.move", &["macro", "move", "Start", "2", "to", "1"], "Move step 2 of the macro Start"),
        ("macro.move", &["macro", "move", "Start", "2", "to", "2"], "Step 2 of the macro Start"),
        ("macro.remove", &["macro", "remove", "Start", "1"], "Take step 1 out of the macro Start"),
        ("macro.startup", &["macro", "startup", "Other", "on"], "Run the macro Other when SoftPresenter opens."),
        ("macro.startup", &["macro", "startup", "Start", "off"], "Don't run the macro Start when SoftPresenter opens."),
        ("macro.delete", &["macro", "delete", "Start"], "Delete the macro Start."),
    ];

    /// Each row's plan says what it would do and changes nothing; carried out, it changes the
    /// macros, but for a step moved to where it is.
    #[test]
    fn a_macro_row_is_planned_and_then_carried_out() {
        let mut tried = std::collections::BTreeSet::new();
        for (id, words, says) in ROWS {
            let mut bench = a_bench();
            let before = bench.state.macros.clone();
            let parsed = resolved(words);
            assert_eq!(parsed.spec.id, *id, "{words:?}");
            let planned = read(&bench, &parsed.words).unwrap_or_else(|refused| panic!("{words:?}: {}", refused.0.text));
            assert!(planned.words().starts_with(says), "{words:?}: {}", planned.words());
            assert!(planned.data()["does"].is_string(), "{words:?}: {}", planned.data());
            assert!(
                bench.state.macros == before && !bench.state.macros_changed,
                "{words:?}: the plan changed something"
            );
            let reply = change(&mut bench.state, planned).unwrap_or_else(|refused| panic!("{}", refused.0.text));
            let stays = words.ends_with(&["2", "to", "2"]);
            assert_eq!(bench.state.macros == before, stays, "{words:?}: {}", reply.text);
            tried.insert(*id);
        }
        assert_eq!(tried, area_on_plan("macro."), "each macro row on plan and apply is tried here");
    }

    /// A plan made from the macros as they were is refused once they changed, and does nothing.
    #[test]
    fn a_stale_macro_plan_is_refused() {
        for (_, words, _) in ROWS {
            let mut bench = a_bench();
            let planned = read(&bench, &resolved(words).words).unwrap_or_else(|_| panic!("{words:?}"));
            for made in &mut bench.state.macros {
                made.actions.push(ShowAction::Audience { on: false });
            }
            bench.state.macros.push(Macro::new("Closing".to_owned()));
            let now = bench.state.macros.clone();
            let Err(Refusal(reply)) = change(&mut bench.state, planned) else { panic!("{words:?}: done") };
            assert_eq!(reply.code.as_deref(), Some("changed"), "{words:?}: {}", reply.text);
            assert!(bench.state.macros == now, "{words:?}: nothing done");
        }
    }

    /// A macro whose name is being typed isn't deleted by a command; another is.
    #[test]
    fn a_macro_being_named_is_not_deleted_by_a_command() {
        let mut bench = a_bench();
        let planned = |bench: &Bench, name: &str| read(bench, &resolved(&["macro", "delete", name]).words);
        let early = planned(&bench, "Start").unwrap_or_else(|refused| panic!("{}", refused.0.text));
        bench.state.typing_field = Some(egui::Id::unique(("macro name", bench.state.macros[0].id)));
        for refused in [planned(&bench, "Start").err(), change(&mut bench.state, early).err()] {
            assert_eq!(refused.expect("refused").0.code.as_deref(), Some("editing_at_computer"));
        }
        let other = planned(&bench, "Other").unwrap_or_else(|refused| panic!("{}", refused.0.text));
        assert!(change(&mut bench.state, other).is_ok());
        assert_eq!(bench.state.macros.len(), 1);
    }

    /// The steps of a macro that runs when the app opens are the computer's to set: an
    /// assistant's plan is refused as its command is. (Which macros do is on its never-list.)
    #[test]
    fn an_assistants_plan_leaves_a_start_up_macro_alone() {
        let bench = Bench { assistant: true, ..a_bench() };
        for words in [
            &["macro", "add", "Start", "clear", "all"][..],
            &["macro", "step", "Start", "1", "clear", "all"],
            &["macro", "remove", "Start", "1"],
            &["macro", "delete", "Start"],
        ] {
            let Err(Refusal(reply)) = read(&bench, &resolved(words).words) else { panic!("{words:?}: planned") };
            assert_eq!(reply.code.as_deref(), Some("refused_here"), "{words:?}: {}", reply.text);
        }
        assert!(read(&bench, &resolved(&["macro", "add", "Other", "clear", "all"]).words).is_ok());
    }

    /// An assistant puts no step in a macro that it may not send itself, alone or among others, in
    /// a new place or another step's; a person may, and what they put there stays.
    #[test]
    fn an_assistant_adds_no_step_it_may_not_send_itself() {
        let mut bench = Bench { assistant: true, ..a_bench() };
        bench.state.macros[1].actions = vec![ShowAction::CanvaSync];
        for words in [
            &["macro", "add", "Other", "canva", "sync"][..],
            &["macro", "add", "Other", "clear", "all", "then", "canva", "sync"],
            &["macro", "step", "Other", "1", "canva", "sync"],
        ] {
            let Err(Refusal(reply)) = read(&bench, &resolved(words).words) else { panic!("{words:?}: planned") };
            let sent = crate::mcp::policy::decide_full(&["canva".to_owned(), "sync".to_owned()]).expect_err("refused");
            assert_eq!(reply.code.as_deref(), Some(sent.0.word()), "{words:?}: {}", reply.text);
            assert!(reply.text.contains("canva sync"), "{}", reply.text);
        }
        bench.assistant = false;
        assert!(read(&bench, &resolved(&["macro", "add", "Other", "canva", "sync"]).words).is_ok());
    }

    /// No macro sets which camera opens a microphone, on the sound desk or in the switcher's own
    /// mixer, whoever makes it: a step is none of their commands.
    #[test]
    fn no_step_sets_which_camera_opens_a_microphone() {
        for assistant in [true, false] {
            let mut bench = a_bench();
            bench.assistant = assistant;
            for step in [&["mixer", "follow", "1", "unmute", "1"][..], &["atem", "audio", "2", "afv"]] {
                let words = [&["macro", "add", "Other"][..], step].concat();
                assert!(read(&bench, &resolved(&words).words).is_err(), "{words:?}");
            }
        }
    }

    /// What each step does is a command the table has, so who may send it is asked of a row; and
    /// who may change a macro's steps from a page may send each of them there too.
    #[test]
    fn each_steps_command_is_a_row_whoever_changes_macros_may_send() {
        use crate::commands::policy::{Principal, decide};
        use crate::remote::policy::{Role, Via};
        use sp_model::{Announced, TimerDo};
        let id = Uuid::new_v4();
        let mut steps: Vec<ShowAction> = ClearWhat::ALL.into_iter().map(|what| ShowAction::Clear { what }).collect();
        steps.extend([
            ShowAction::Message { id, show: true },
            ShowAction::Message { id, show: false },
            ShowAction::Prop { id, show: true },
            ShowAction::Prop { id, show: false },
            ShowAction::Timer { id, act: TimerDo::Start },
            ShowAction::Timer { id, act: TimerDo::Stop },
            ShowAction::Timer { id, act: TimerDo::Reset },
            ShowAction::Audience { on: true },
            ShowAction::Audience { on: false },
            ShowAction::Song { key: "River".to_owned() },
            ShowAction::Media { id },
            ShowAction::Announce { what: Announced::Song { key: "River".to_owned() } },
            ShowAction::Announce { what: Announced::Media { id } },
            ShowAction::Announce { what: Announced::MediaPlaylist { id } },
            ShowAction::CanvaSync,
            ShowAction::Version { id: None, keep: false },
            ShowAction::Version { id: Some(id), keep: false },
            ShowAction::Version { id: Some(id), keep: true },
        ]);
        let add = ["macro", "add", "Other", "clear", "all"].map(str::to_owned);
        for step in &steps {
            let words = command_of(step);
            let row = crate::commands::resolve::resolve(&words).unwrap_or_else(|| panic!("{words:?} is no row's"));
            assert!(crate::commands::structured::params_of(row.spec, &row.words).is_ok(), "{words:?}: {}", row.spec.id);
            for role in [Role::Control, Role::Buttons, Role::Room] {
                let who = Principal::Page { role, via: Via::Paired };
                if decide(who, &add).is_ok() {
                    assert!(decide(who, &words).is_ok(), "{role:?} may add {words:?}, not send it");
                }
            }
            assert!(!matches!(row.spec.words[0], "mixer" | "atem"), "{words:?} reaches the desk or the switcher");
            let assistant = may_send(step, "it").is_ok();
            assert_eq!(assistant, !matches!(step, ShowAction::CanvaSync), "{words:?}");
        }
    }
}
