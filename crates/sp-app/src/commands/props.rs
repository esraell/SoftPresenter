//! The prop rows on plan and apply (`commands::perform`): `prop show|hide`, and the Props tab's
//! list changed from the command line, `prop new|delete|rename|duplicate|move|set …`.
//!
//! Each plan reads its words as their handler always did, finds the prop they name with the same
//! refusals in the same order, and changes nothing. Showing and hiding a prop are live moves: the
//! plan finds the prop and no more, and carrying it out runs the action a button or a macro runs
//! (`App::run_action`). A change to the list keeps the props it was found among, and is refused
//! (`changed`) once any of them has changed; it is made through the window's own steps
//! (`live_tabs::carry_out_prop_ask`, `HomeState::delete_prop`), with the reply the command always
//! gave. Props have no revision, so `data.changed` names none, here as in the real call's reply.
//!
//! Not here, as `perform`'s table says why: a prop made with a picture, or given one.

use serde_json::{Value, json};
use sp_model::{ShowAction, Uuid};

use super::ids::find;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::live_tabs::{PropAsk, carry_out_prop_ask};
use crate::make_cli::{prop_settings, prop_settled, split_at_word, wants_yes};
use crate::props::Prop;

/// The prop rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A prop row's plan: what it does, to which prop, and the props it was found among.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    /// The prop it acts on: its id, name and number (from 1). For a new one, its number to be, and
    /// no id: it gets one as it is made.
    id: Option<Uuid>,
    name: String,
    number: usize,
    /// Whether the prop is on screen as the plan is made.
    on_screen: bool,
    /// The props as they were found, for a change to the list; not kept for a live move, which
    /// finds its prop again by its id.
    among: Vec<Prop>,
}

/// What a prop row does, all of it found. Places are from 0.
#[derive(Clone, Debug)]
enum Change {
    Show(bool),
    New,
    Delete,
    Rename(String),
    Duplicate,
    Move { to: usize },
    Set { name: Option<String>, clears: Option<Option<u32>> },
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let prop = ("prop", self.name.as_str());
        let mut said = match &self.change {
            Change::Show(true) => tf("control.plan.prop.show", "Show the prop {prop} on the screens.", &[prop]),
            Change::Show(false) if self.on_screen => {
                tf("control.plan.prop.hide", "Take the prop {prop} off the screens.", &[prop])
            }
            Change::Show(false) => tf(
                "control.plan.prop.hidden_already",
                "The prop {prop} isn't on the screens: nothing changes there.",
                &[prop],
            ),
            Change::New => tf("control.plan.prop.new", "Make the prop {prop}, which shows its name in words.", &[prop]),
            Change::Delete => tf("control.plan.prop.delete", "Delete the prop {prop}.", &[prop]),
            Change::Rename(name) if *name == self.name => {
                tf("control.plan.prop.named_already", "The prop is called {prop} already: nothing changes.", &[prop])
            }
            Change::Rename(name) => {
                tf("control.plan.prop.rename", "Rename the prop {prop} to {name}.", &[prop, ("name", name)])
            }
            Change::Duplicate => tf(
                "control.plan.prop.duplicate",
                "Make a copy of the prop {prop}, number {number} in the list.",
                &[prop, ("number", &(self.number + 1).to_string())],
            ),
            Change::Move { to } if to + 1 == self.number => tf(
                "control.plan.prop.there_already",
                "The prop {prop} is number {number} already: nothing changes.",
                &[prop, ("number", &self.number.to_string())],
            ),
            Change::Move { to } => tf(
                "control.plan.prop.move",
                "Move the prop {prop} from number {from} to number {to} in the list.",
                &[prop, ("from", &self.number.to_string()), ("to", &(to + 1).to_string())],
            ),
            Change::Set { name, clears } => {
                let mut parts = Vec::new();
                if let Some(name) = name {
                    parts.push(tf(
                        "control.plan.prop.rename",
                        "Rename the prop {prop} to {name}.",
                        &[prop, ("name", name)],
                    ));
                }
                match clears {
                    Some(Some(seconds)) => parts.push(tf(
                        "control.plan.prop.clears",
                        "The prop {prop} comes off the screens by itself after {seconds} s.",
                        &[prop, ("seconds", &seconds.to_string())],
                    )),
                    Some(None) => parts.push(tf(
                        "control.plan.prop.stays",
                        "The prop {prop} stays on the screens until it is hidden.",
                        &[prop],
                    )),
                    None => {}
                }
                parts.join(" ")
            }
        };
        if let Some(more) = self.screens().and_then(|screens| match (&self.change, screens) {
            (Change::Delete, _) => {
                Some(t("control.plan.prop.comes_off", "It is on the screens now, and comes off them."))
            }
            (Change::Set { .. }, _) => Some(t(
                "control.plan.prop.when_shown",
                "It is on the screens now, which show the change when it is next shown.",
            )),
            _ => None,
        }) {
            said.push(' ');
            said.push_str(more);
        }
        said
    }

    /// What the screens do once it is carried out: `now` (they show the prop, or show it as it
    /// now is), `taken_off`, `when_shown` (they keep it as it was until it is next shown), or
    /// nothing.
    fn screens(&self) -> Option<&'static str> {
        match &self.change {
            Change::Show(true) => Some("now"),
            Change::Show(false) | Change::Delete => self.on_screen.then_some("taken_off"),
            Change::Set { .. } => self.on_screen.then_some("when_shown"),
            _ => None,
        }
    }

    /// The same for a program: the prop it acts on (its id, name and number from 1; a new one's
    /// has no id, which it gets as it is made), what it does (`does`), with where to or what it
    /// sets, and what the screens do (`on_screen`: `now`, `when_shown`, `taken_off`, or null).
    pub fn data(&self) -> Value {
        let mut prop = json!({"name": self.name, "number": self.number});
        if let Some(id) = self.id {
            prop["id"] = json!(id.to_string());
        }
        let mut data = json!({"prop": prop, "on_screen": self.screens()});
        data["does"] = json!(match &self.change {
            Change::Show(true) => "show",
            Change::Show(false) => "hide",
            Change::New => "new",
            Change::Delete => "delete",
            Change::Rename(name) => {
                data["name"] = json!(name);
                "rename"
            }
            Change::Duplicate => {
                data["to"] = json!(self.number + 1);
                "duplicate"
            }
            Change::Move { to } => {
                data["to"] = json!(to + 1);
                "move"
            }
            Change::Set { name, clears } => {
                if let Some(name) = name {
                    data["name"] = json!(name);
                }
                if let Some(clears) = clears {
                    data["clears"] = json!(clears);
                }
                "set"
            }
        });
        data
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let state = app.running.as_ref().map(|running| &running.home_state);
    plan_on(state, &parsed.words)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Prop(planned) })
        .map_err(|text| Refusal::of(text, "prop"))
}

/// The plan of a prop row's words (`prop VERB …`), with the props as `state` has them (`None`
/// before the app is ready). Each refusal is the handler's, in its order.
pub(crate) fn plan_on(state: Option<&HomeState>, words: &[String]) -> Result<Planned, String> {
    let verb = words.get(1).map(|word| word.to_lowercase()).unwrap_or_default();
    let words = words.get(2..).unwrap_or_default();
    let named = |typed: &str| {
        let props = &state.ok_or("The app isn't ready.")?.props;
        let names: Vec<String> = props.iter().map(|prop| prop.name.clone()).collect();
        let ids: Vec<Uuid> = props.iter().map(|prop| prop.id).collect();
        find("prop", &names, &ids, typed)
    };
    let (at, change) = match verb.as_str() {
        "show" | "hide" => (Some(named(&words.join(" "))?), Change::Show(verb == "show")),
        "new" => return made(state, &words.join(" ")),
        // At once, as in the window: `sp undo` puts it back (an old --yes is let by).
        "delete" => (Some(named(&wants_yes(words).1.join(" "))?), Change::Delete),
        "rename" => match split_at_word(words, "to") {
            (prop, Some(name)) if !prop.is_empty() && !name.trim().is_empty() => {
                (Some(named(&prop.join(" "))?), Change::Rename(name.trim().to_owned()))
            }
            _ => return Err("prop rename PROP to NAME".to_owned()),
        },
        "duplicate" if !words.is_empty() => (Some(named(&words.join(" "))?), Change::Duplicate),
        "duplicate" => return Err("prop duplicate PROP".to_owned()),
        "move" => {
            let usage = "prop move PROP up|down|N";
            let (place, prop) = words.split_last().filter(|(_, prop)| !prop.is_empty()).ok_or(usage)?;
            let at = named(&prop.join(" "))?;
            let count = state.map_or(0, |state| state.props.len());
            let to = match place.to_lowercase().as_str() {
                "up" => at.saturating_sub(1),
                "down" => (at + 1).min(count.saturating_sub(1)),
                number => match number.parse::<usize>() {
                    Ok(n) if (1..=count).contains(&n) => n - 1,
                    _ => return Err(usage.to_owned()),
                },
            };
            (Some(at), Change::Move { to })
        }
        "set" => {
            let (at, name, clears, _) = prop_settings(words, named, |_| {
                // (Its row is `prop.set-picture`, which has no plan.)
                Err::<(), String>("picture isn't set by plan and apply.".to_owned())
            })?;
            (Some(at), Change::Set { name, clears })
        }
        other => return Err(format!("{other} isn't a prop command.")),
    };
    let state = state.ok_or("The app isn't ready.")?;
    let at = at.unwrap_or_default();
    let prop = state.props.get(at).ok_or("That prop is gone.")?;
    if matches!(change, Change::Delete) {
        state.leaves_open_item(prop.id, &prop.name)?;
    }
    let among = if matches!(change, Change::Show(_)) { Vec::new() } else { state.props.clone() };
    Ok(Planned {
        change,
        id: Some(prop.id),
        name: prop.name.clone(),
        number: at + 1,
        on_screen: state.props_live.iter().any(|(live, _)| live.id == prop.id),
        among,
    })
}

/// `prop new NAME`: a prop showing its name in words. The name is one word, or quoted: more words
/// could end in a picture's file, which is a row of its own.
fn made(state: Option<&HomeState>, typed: &str) -> Result<Planned, String> {
    let name = typed.trim().to_owned();
    if name.is_empty() {
        return Err(crate::make_cli::PROP_NEW_USAGE.to_owned());
    }
    let state = state.ok_or("The app isn't ready.")?;
    if let Some(taken) = crate::make_cli::prop_name_taken(state, &name) {
        return Err(taken);
    }
    Ok(Planned {
        change: Change::New,
        id: None,
        name,
        number: state.props.len() + 1,
        on_screen: false,
        among: state.props.clone(),
    })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Prop(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a prop plan.", plan.id), "prop"));
    };
    let Some(running) = app.running.as_mut() else {
        return Err(Refusal::of("The app isn't ready.".to_owned(), "prop"));
    };
    if let Some(refused) = moved(&running.home_state, &planned) {
        return Err(refused);
    }
    match (&planned.change, planned.id) {
        (Change::Show(show), Some(id)) => {
            app.run_action(ShowAction::Prop { id, show: *show }).map_err(|text| Refusal::of(text, "prop"))?;
            Ok(Reply::done(format!("{} the prop {}.", if *show { "Showing" } else { "Hid" }, planned.name)))
        }
        _ => carry_out(&mut running.home_state, &planned).map_err(|text| Refusal::of(text, "prop")),
    }
}

/// Words of a prop command that fit no row on plan and apply, whose handler refuses them: the
/// same plan's refusal, or the change made if they name one after all.
pub(crate) fn without_a_row(app: &mut crate::App, words: &[String]) -> Result<Reply, String> {
    let step = Step::Prop(plan_on(app.running.as_ref().map(|running| &running.home_state), words)?);
    let by = app.history.by.clone();
    Ok(apply(app, Plan { id: "prop", step }, &by).unwrap_or_else(|Refusal(reply)| reply))
}

/// The refusal (`changed`) of a plan whose prop, or the list it changes, isn't as it was found;
/// `None` while it is.
fn moved(state: &HomeState, planned: &Planned) -> Option<Refusal> {
    let still = match planned.change {
        Change::Show(_) => state.props.iter().any(|prop| planned.id == Some(prop.id) && prop.name == planned.name),
        _ => as_found(&state.props, &planned.among),
    };
    (!still).then(|| gone_stale(&planned.name, "prop"))
}

/// Whether things are still as a plan found them. A number that isn't one (NaN) is unlike itself:
/// with one among them, from the window or a file, `==` never holds, and every change would be
/// refused, the one that repairs it too. Written out, they are then the same.
pub(crate) fn as_found<T: PartialEq + std::fmt::Debug>(now: &[T], found: &[T]) -> bool {
    now == found || format!("{now:?}") == format!("{found:?}")
}

/// A plan refused because `what`, a thing of this kind, changed since it was made.
pub(crate) fn gone_stale(what: &str, kind: &str) -> Refusal {
    Refusal::moved(kind, what)
}

/// A change to the list of props, made: the Props tab's Rename, Duplicate and settings and the
/// Edit view's list moves, through the window's own steps. The prop open in the editor stays
/// open, wherever it went; a copy isn't opened.
fn carry_out(state: &mut HomeState, planned: &Planned) -> Result<Reply, String> {
    let at = planned.number - 1;
    let was = &planned.name;
    let open = state.editing.as_ref().filter(|draft| draft.at.presentation == crate::props::PROP_SLOT);
    let open_id = open.and_then(|draft| state.props.get(draft.at.slide)).map(|prop| prop.id);
    let (said, changed) = match &planned.change {
        Change::Show(_) => return Err("That is a live move, not a change to the props.".to_owned()),
        Change::New => {
            state.props.push(Prop::new(was.clone()));
            state.props_changed = true;
            return Ok(Reply::done(crate::make_cli::prop_made(was, "its name in words")));
        }
        Change::Delete => {
            if let Some(id) = planned.id {
                state.leaves_open_item(id, was)?;
            }
            let gone = state.delete_prop(at).ok_or("That prop is gone.")?;
            return Ok(Reply::done(format!("Deleted the prop {}.", gone.name)));
        }
        Change::Set { name, clears } => {
            let id = state.props.get(at).ok_or("That prop is gone.")?.id;
            let said = prop_settled(state, at, name.clone(), *clears);
            return Ok(crate::make_cli::prop_set_reply(state, id, was, &said));
        }
        Change::Rename(name) if name == was => {
            return Ok(Reply::done(format!("The prop is called {name} already.")));
        }
        Change::Rename(name) => {
            // As the Props tab's Name row: the name typed, kept.
            state.props[at].name.clone_from(name);
            state.props_changed = true;
            (format!("Renamed the prop {was} to {name}."), at)
        }
        Change::Duplicate => {
            let made = carry_out_prop_ask(state, at, PropAsk::Duplicate).ok_or("That prop is gone.")?;
            (format!("Made a copy of {was}: {}, number {}.", state.props[made].name, made + 1), made)
        }
        Change::Move { to } => {
            let (to, count) = (*to, state.props.len());
            if to == at {
                return Ok(Reply::done(format!("{was} is number {} of {count} already.", at + 1)));
            }
            // One place at a time, as the list's ↑ and ↓ move it.
            let mut now = at;
            while now != to {
                now = carry_out_prop_ask(state, now, PropAsk::Move(to < now)).ok_or("That prop is gone.")?;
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
    let data = json!({
        "prop": {"name": prop.name, "number": changed + 1, "id": prop.id.to_string()},
        "props": props,
    });
    Ok(Reply::with(said, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Logo (on screen), Banner and Clock.
    fn a_bench() -> HomeState {
        let mut state = HomeState {
            props: ["Logo", "Banner", "Clock"].into_iter().map(|name| Prop::new(name.to_owned())).collect(),
            ..HomeState::default()
        };
        state.props_live.push((state.props[0].clone(), std::time::Instant::now()));
        state
    }

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(|word| word.replace('_', " ")).collect()
    }

    fn planned(state: &HomeState, line: &str) -> Planned {
        plan_on(Some(state), &words(line)).unwrap_or_else(|refused| panic!("{line}: {refused}"))
    }

    fn names(state: &HomeState) -> Vec<&str> {
        state.props.iter().map(|prop| prop.name.as_str()).collect()
    }

    /// Each change to the list: its plan changes nothing and says what it would do, and carrying
    /// it out does that, in the words the command always answered with.
    #[test]
    fn a_plan_for_the_props_changes_nothing_and_carrying_it_out_does_what_it_said() {
        #[allow(clippy::type_complexity)]
        let rows: &[(&str, &str, &str, &[&str], Value)] = &[
            (
                "prop new Big_Sign",
                "Make the prop Big Sign, which shows its name in words.",
                "Made the prop Big Sign, showing its name in words.",
                &["Logo", "Banner", "Clock", "Big Sign"],
                json!({"does": "new", "number": 4, "screens": null}),
            ),
            (
                "prop delete Logo",
                "Delete the prop Logo. It is on the screens now, and comes off them.",
                "Deleted the prop Logo.",
                &["Banner", "Clock"],
                json!({"does": "delete", "number": 1, "screens": "taken_off"}),
            ),
            (
                "prop delete Banner --yes",
                "Delete the prop Banner.",
                "Deleted the prop Banner.",
                &["Logo", "Clock"],
                json!({"does": "delete", "number": 2, "screens": null}),
            ),
            (
                "prop rename Banner to Big Sign",
                "Rename the prop Banner to Big Sign.",
                "Renamed the prop Banner to Big Sign.",
                &["Logo", "Big Sign", "Clock"],
                json!({"does": "rename", "number": 2, "screens": null}),
            ),
            (
                "prop rename Banner to Banner",
                "The prop is called Banner already: nothing changes.",
                "The prop is called Banner already.",
                &["Logo", "Banner", "Clock"],
                json!({"does": "rename", "number": 2, "screens": null}),
            ),
            (
                "prop duplicate Logo",
                "Make a copy of the prop Logo, number 2 in the list.",
                "Made a copy of Logo: Logo copy, number 2.",
                &["Logo", "Logo copy", "Banner", "Clock"],
                json!({"does": "duplicate", "number": 1, "screens": null}),
            ),
            (
                "prop move Clock 1",
                "Move the prop Clock from number 3 to number 1 in the list.",
                "Clock is number 1 of 3 now.",
                &["Clock", "Logo", "Banner"],
                json!({"does": "move", "number": 3, "screens": null}),
            ),
            (
                "prop move Clock down",
                "The prop Clock is number 3 already: nothing changes.",
                "Clock is number 3 of 3 already.",
                &["Logo", "Banner", "Clock"],
                json!({"does": "move", "number": 3, "screens": null}),
            ),
            (
                "prop set Logo name=Crest clears=10",
                "Rename the prop Logo to Crest. The prop Logo comes off the screens by itself after 10 s. \
                 It is on the screens now, which show the change when it is next shown.",
                "The prop Logo: now called Crest, clears itself after 10 s. It is on screen: it shows the change \
                 when it is next shown.",
                &["Crest", "Banner", "Clock"],
                json!({"does": "set", "number": 1, "screens": "when_shown"}),
            ),
            (
                "prop set Clock clears=off",
                "The prop Clock stays on the screens until it is hidden.",
                "The prop Clock: stays until it is hidden.",
                &["Logo", "Banner", "Clock"],
                json!({"does": "set", "number": 3, "screens": null}),
            ),
        ];
        for (line, plan_words, reply, after, expected) in rows {
            let mut state = a_bench();
            let before = (state.props.clone(), state.props_live.len(), state.props_changed);
            let plan = planned(&state, line);
            assert_eq!(
                (state.props.clone(), state.props_live.len(), state.props_changed),
                before,
                "{line}: the plan changed nothing"
            );
            assert_eq!(plan.words(), *plan_words, "{line}");
            let data = plan.data();
            assert_eq!(
                json!({"does": data["does"], "number": data["prop"]["number"], "screens": data["on_screen"]}),
                *expected,
                "{line}: {data}"
            );
            assert!(moved(&state, &plan).is_none(), "{line}");
            let done = carry_out(&mut state, &plan).unwrap_or_else(|refused| panic!("{line}: {refused}"));
            assert!(done.ok, "{line}");
            assert_eq!(done.text, *reply, "{line}");
            assert_eq!(names(&state), *after, "{line}");
            // `prop set` has always saved, whatever it set.
            let saves = state.props != before.0 || line.starts_with("prop set");
            assert_eq!(state.props_changed, saves, "{line}: marked to be saved when it changed");
        }
    }

    /// Showing and hiding name the prop and what the screens do, and keep no copy of the props:
    /// a live move costs what finding its prop costs.
    #[test]
    fn a_live_move_finds_its_prop_and_no_more() {
        let state = a_bench();
        for (line, said, screens) in [
            ("prop show Banner", "Show the prop Banner on the screens.", json!("now")),
            ("prop hide logo", "Take the prop Logo off the screens.", json!("taken_off")),
            ("prop hide Clock", "The prop Clock isn't on the screens: nothing changes there.", json!(null)),
        ] {
            let plan = planned(&state, line);
            assert_eq!((plan.words().as_str(), &plan.data()["on_screen"]), (said, &screens), "{line}");
            assert!(plan.among.is_empty(), "{line}");
        }
        // The list changed around it: the prop is still the one named.
        let show = planned(&state, "prop show Banner");
        let mut state = state;
        state.props.swap(0, 1);
        assert!(moved(&state, &show).is_none());
        state.props.remove(0);
        assert!(moved(&state, &show).is_some(), "the prop named is gone");
    }

    /// A change planned before the list changed is refused, naming the prop, and changes nothing.
    #[test]
    fn a_plan_carried_out_after_the_props_changed_is_refused() {
        for line in ["prop new Sign", "prop delete Logo", "prop move Clock 1", "prop set Clock clears=5"] {
            let mut state = a_bench();
            let plan = planned(&state, line);
            state.props[1].auto_clear = Some(9);
            let Some(Refusal(refused)) = moved(&state, &plan) else { panic!("{line}: not refused") };
            assert_eq!((refused.code.as_deref(), &refused.data["moved"]), (Some("changed"), &json!(["prop"])));
            assert!(refused.text.starts_with(&format!("{} changed since", plan.name)), "{line}: {}", refused.text);
        }
    }

    /// A prop with a place that isn't a number, got in some other way, holds up no change: not to
    /// it, nor to another. A real change since still does.
    #[test]
    fn a_place_that_is_no_number_does_not_hold_up_the_props() {
        let mut state = a_bench();
        state.props[0].slide.objects[0].frame = Some(sp_model::SlideRect { x: f32::NAN, y: 0.0, w: 9.0, h: 9.0 });
        for line in ["prop set Clock clears=5", "prop delete Logo"] {
            let plan = planned(&state, line);
            assert!(moved(&state, &plan).is_none(), "{line}");
        }
        let plan = planned(&state, "prop delete Logo");
        state.props[1].auto_clear = Some(9);
        assert!(moved(&state, &plan).is_some());
    }

    /// The refusals, each as the command always gave it.
    #[test]
    fn a_prop_command_is_refused_as_it_always_was() {
        let state = a_bench();
        for (line, refusal) in [
            ("prop show Nowhere", "No prop called \u{201c}Nowhere\u{201d}."),
            ("prop new logo", "There is a prop called logo already."),
            ("prop new _", "prop new NAME [PICTURE]"),
            ("prop rename Logo", "prop rename PROP to NAME"),
            ("prop duplicate", "prop duplicate PROP"),
            ("prop move Logo", "prop move PROP up|down|N"),
            ("prop move Logo 4", "prop move PROP up|down|N"),
            ("prop set Logo", "prop set PROP name=NAME"),
            ("prop set Logo clears=soon", "clears is a number of seconds, on or off, not soon."),
            ("prop set Logo zzz=1", "zzz isn't a prop setting: name, clears, picture."),
        ] {
            let refused = plan_on(Some(&state), &words(line)).expect_err(line);
            assert!(refused.starts_with(refusal), "{line}: {refused}");
        }
        assert_eq!(plan_on(None, &words("prop show Logo")).expect_err("not ready"), "The app isn't ready.");
    }

    /// The prop open in the editor isn't deleted by a command, nor by an undo or a redo of one;
    /// another is, and the operator types on.
    #[test]
    fn the_prop_open_in_the_editor_is_not_deleted_by_a_command() {
        let mut state = a_bench();
        let typed = sp_model::Object::text(sp_model::Role::primary(), "Words being typed");
        let was = state.props[1].slide.clone();
        state.props[1].slide.objects.push(typed.clone());
        let (early, banner) = (planned(&state, "prop delete Banner"), state.props[1].clone());
        let mut draft = crate::studio::prop_draft(&state, 1).expect("open");
        (draft.selected, draft.typing) = (Some(typed.id), Some(typed.id));
        state.editing = Some(draft);
        let why =
            "Banner is open in the editor at the computer, so nothing was changed. Close it there, then try again.";
        assert_eq!(plan_on(Some(&state), &words("prop delete Banner")).expect_err("open"), why);
        assert_eq!(carry_out(&mut state, &early).expect_err("open"), why);
        let again = crate::removed::Removed::Prop { at: 1, prop: banner.clone() };
        assert_eq!(again.leaves_open(&state, &[], false).expect_err("a redo of its deletion"), why);
        assert!(again.leaves_open(&state, &[], true).is_ok());
        let now = Box::new(banner.slide.clone());
        let of = crate::removed::ObjectsOf::Prop { prop: banner.id, was: Box::new(was), now };
        let added = crate::removed::Removed::Objects { name: "Banner".to_owned(), of: Box::new(of) };
        assert!(added.leaves_open(&state, &[], true).is_err_and(|why| why.contains("is being edited")));
        assert_eq!(names(&state), ["Logo", "Banner", "Clock"]);
        for line in ["prop delete Clock", "prop delete Logo"] {
            let plan = planned(&state, line);
            carry_out(&mut state, &plan).unwrap_or_else(|refused| panic!("{line}: {refused}"));
        }
        let draft = state.editing.as_ref().expect("open");
        assert_eq!((draft.typing, draft.at.slide), (Some(typed.id), 0), "still typing");
    }
}
