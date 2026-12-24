//! The stage rows on plan and apply (`commands::perform`): the stage screens' message, `stage
//! message WORDS|clear`; the layout a stage screen shows, `stage layout SCREEN LAYOUT`; the
//! Stage editor's list of layouts, `stage layout new|duplicate|delete|rename|move …`; and what is
//! on a layout, `stage picture|frame …`. (`stage on|off` is one of the show's switches:
//! `commands::show`.)
//!
//! Each plan reads its words as their handler always did, with the same refusals in the same
//! order, and changes nothing. The message is a live move: its plan looks at nothing but the
//! words. A layout chosen for a screen is found by its id again as it is carried out. A change to
//! the layouts keeps them as they were found, and is refused (`changed`) once any of them has
//! changed; it is made through the Stage editor's own steps (`stage_editor::change_list`,
//! `take_out`, `put`), with the reply the command always gave.

use serde_json::{Value, json};
use sp_model::{ObjectKind, SlideRect, ThemeTemplate, Uuid};

use super::ids::find;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::props::{as_found, gone_stale};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::control::revs::{layouts_changed, rev_of, screens_changed};
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::screens::{Kind, Screen};
use crate::show_cli::same_name;
use crate::stage_editor::{self, ListRequest, change_list, layout_named};

/// The stage rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// A stage row's plan: what it does, and what it was found against.
#[derive(Clone, Debug)]
pub struct Planned {
    change: Change,
    against: Against,
}

/// What a stage row does, all of it found. Places are from 0.
#[derive(Clone, Debug)]
enum Change {
    Message(String),
    MessageOff {
        /// Whether a message is on the stage screens as the plan is made.
        shown: bool,
    },
    /// A screen set to a layout: the screen as it was, and the layout's id and name.
    Show {
        screen: Box<Screen>,
        layout: Uuid,
        name: String,
    },
    /// A layout made, laid out like the first built-in one, called `name`.
    New {
        name: String,
    },
    /// A copy of the layout `at`, after it, called `name`.
    Duplicate {
        at: usize,
        name: String,
    },
    Delete {
        at: usize,
    },
    Rename {
        at: usize,
        name: String,
    },
    Move {
        at: usize,
        to: usize,
    },
    /// The layout `at` as it would be, with a picture of a screen put on it, changed or taken
    /// off, or one of its objects moved.
    Put {
        at: usize,
        after: Box<ThemeTemplate>,
        /// Whether `after` has an object made for it, with an id only the real call knows.
        makes: bool,
        what: Put,
        /// The reply once it is put.
        said: String,
    },
}

/// What is put on a layout.
#[derive(Clone, Debug)]
enum Put {
    /// Its screen pictures taken off: how many.
    PicturesOff(usize),
    /// Its picture shows this audience screen (`None`: the main one).
    Picture { screen: Option<String>, frame: SlideRect },
    /// An object, by its name, moved here.
    Frame { object: String, frame: SlideRect },
}

/// What a plan was found against.
#[derive(Clone, Debug)]
enum Against {
    /// The words alone, or a screen and a layout found again by their ids.
    Nothing,
    /// The layouts, and the screens whose names and kinds the change reads.
    Layouts { layouts: Vec<ThemeTemplate>, screens: Vec<Screen> },
}

impl Planned {
    fn layouts(&self) -> &[ThemeTemplate] {
        match &self.against {
            Against::Nothing => &[],
            Against::Layouts { layouts, .. } => layouts,
        }
    }

    /// The layout changed, as it was found.
    fn layout(&self) -> Option<(usize, &ThemeTemplate)> {
        let at = match &self.change {
            Change::Duplicate { at, .. }
            | Change::Delete { at }
            | Change::Rename { at, .. }
            | Change::Move { at, .. }
            | Change::Put { at, .. } => *at,
            _ => return None,
        };
        self.layouts().get(at).map(|layout| (at, layout))
    }

    /// The stage screens the layout changed is shown on, by name: those set to it, and with the
    /// first, those set to none or to one that is gone. One switched off shows nothing, so it is
    /// named only when the layout is deleted, which gives it another.
    fn shown_on(&self) -> Vec<&str> {
        let (Some((_, layout)), Against::Layouts { layouts, screens }) = (self.layout(), &self.against) else {
            return Vec::new();
        };
        screens
            .iter()
            .filter(|screen| screen.kind == Kind::Stage)
            .filter(|screen| !screen.is_off() || matches!(self.change, Change::Delete { .. }))
            .filter(|screen| crate::stage::layout_for(layouts, screen.stage_layout).id == layout.id)
            .map(|screen| screen.name.as_str())
            .collect()
    }

    /// The layout first in the list once the one at `at` is taken out, which the stage screens
    /// that showed it then show.
    fn first_after(&self, at: usize) -> &str {
        self.layouts().iter().enumerate().find(|(have, _)| *have != at).map_or("", |(_, layout)| &layout.name)
    }

    /// What it would do, for a person.
    pub fn words(&self) -> String {
        let layout = self.layout().map(|(_, layout)| layout.name.as_str()).unwrap_or_default();
        let layout = ("layout", layout);
        let shown_on = self.shown_on().join(", ");
        let shows_it = (!shown_on.is_empty()).then(|| {
            tf("control.plan.stage.shown_on", "The stage screens that show it: {screens}.", &[("screens", &shown_on)])
        });
        let (said, more) = match &self.change {
            Change::Message(text) => (
                tf(
                    "control.plan.stage.message",
                    "Show these words on the stage screens: \u{201c}{words}\u{201d}.",
                    &[("words", &text.trim().replace('\n', " / "))],
                ),
                None,
            ),
            Change::MessageOff { shown: true } => {
                (t("control.plan.stage.message_off", "Take the message off the stage screens.").to_owned(), None)
            }
            Change::MessageOff { shown: false } => (
                t("control.plan.stage.message_none", "No message is on the stage screens: nothing changes there.")
                    .to_owned(),
                None,
            ),
            Change::Show { screen, layout, name } if screen.stage_layout == Some(*layout) => (
                tf(
                    "control.plan.stage.shows_already",
                    "{screen} is set to the stage layout {layout} already: nothing changes.",
                    &[("screen", &screen.name), ("layout", name)],
                ),
                None,
            ),
            Change::Show { screen, name, .. } => (
                tf(
                    "control.plan.stage.shows",
                    "Set {screen} to the stage layout {layout}, at once.",
                    &[("screen", &screen.name), ("layout", name)],
                ),
                None,
            ),
            Change::New { name } => {
                (tf("control.plan.stage.new", "Make the stage layout {layout}.", &[("layout", name)]), None)
            }
            Change::Duplicate { name, .. } => (
                tf(
                    "control.plan.stage.duplicate",
                    "Make a copy of the stage layout {layout}, called {name}.",
                    &[layout, ("name", name)],
                ),
                None,
            ),
            Change::Delete { at } => (
                tf("control.plan.stage.delete", "Delete the stage layout {layout}.", &[layout]),
                (!shown_on.is_empty()).then(|| {
                    tf(
                        "control.plan.stage.then_shows",
                        "The stage screens that show it then show {layout}: {screens}.",
                        &[("layout", self.first_after(*at)), ("screens", &shown_on)],
                    )
                }),
            ),
            Change::Rename { name, .. } if name == layout.1 => (
                tf(
                    "control.plan.stage.named_already",
                    "The stage layout is called {layout} already: nothing changes.",
                    &[layout],
                ),
                None,
            ),
            Change::Rename { name, .. } => (
                tf(
                    "control.plan.stage.rename",
                    "Rename the stage layout {layout} to {name}.",
                    &[layout, ("name", name)],
                ),
                None,
            ),
            Change::Move { at, to } if at == to => (
                tf(
                    "control.plan.stage.there_already",
                    "The stage layout {layout} is number {number} already: nothing changes.",
                    &[layout, ("number", &(at + 1).to_string())],
                ),
                None,
            ),
            Change::Move { at, to } => (
                tf(
                    "control.plan.stage.move",
                    "Move the stage layout {layout} from number {from} to number {to} in the list.",
                    &[layout, ("from", &(at + 1).to_string()), ("to", &(to + 1).to_string())],
                ),
                None,
            ),
            Change::Put { what: Put::PicturesOff(0), .. } => (
                tf(
                    "control.plan.stage.no_picture",
                    "The stage layout {layout} has no screen picture: nothing changes.",
                    &[layout],
                ),
                None,
            ),
            Change::Put { what: Put::PicturesOff(_), .. } => (
                tf(
                    "control.plan.stage.picture_off",
                    "Take the screen picture off the stage layout {layout}.",
                    &[layout],
                ),
                shows_it,
            ),
            Change::Put { what: Put::Picture { screen, .. }, .. } => (
                match screen {
                    Some(screen) => tf(
                        "control.plan.stage.picture",
                        "Show what {screen} shows on the stage layout {layout}, live.",
                        &[layout, ("screen", screen)],
                    ),
                    None => tf(
                        "control.plan.stage.picture_main",
                        "Show what the main audience screen shows on the stage layout {layout}, live.",
                        &[layout],
                    ),
                },
                shows_it,
            ),
            Change::Put { what: Put::Frame { object, frame }, .. } => (
                tf(
                    "control.plan.stage.frame",
                    "Put {object} on the stage layout {layout} at {frame}.",
                    &[layout, ("object", object), ("frame", &placed(*frame))],
                ),
                shows_it,
            ),
        };
        match more {
            Some(more) => format!("{said} {more}"),
            None => said,
        }
    }

    /// The same for a program: what it does (`does`), the layout it acts on (its id, name, number
    /// from 1 and revision as found) or makes (its name and number), with where to or what it
    /// sets, and `screens`, the names of the stage screens that show the layout.
    pub fn data(&self) -> Value {
        let mut data = json!({});
        if let Some((at, layout)) = self.layout() {
            data["layout"] =
                json!({"id": layout.id.to_string(), "name": layout.name, "number": at + 1, "rev": rev_of(layout)});
            data["screens"] = json!(self.shown_on());
        }
        data["does"] = json!(match &self.change {
            Change::Message(text) => {
                data["text"] = json!(text);
                "message"
            }
            Change::MessageOff { shown } => {
                data["shown"] = json!(shown);
                "message_off"
            }
            Change::Show { screen, layout, name } => {
                data["screen"] = json!({"id": screen.id.to_string(), "name": screen.name});
                data["layout"] = json!({"id": layout.to_string(), "name": name});
                "show"
            }
            Change::New { name } => {
                data["name"] = json!(name);
                data["to"] = json!(self.layouts().len() + 1);
                "new"
            }
            Change::Duplicate { at, name } => {
                data["name"] = json!(name);
                data["to"] = json!(at + 2);
                "duplicate"
            }
            Change::Delete { at } => {
                data["then"] = json!(self.first_after(*at));
                "delete"
            }
            Change::Rename { name, .. } => {
                data["name"] = json!(name);
                "rename"
            }
            Change::Move { to, .. } => {
                data["to"] = json!(to + 1);
                "move"
            }
            Change::Put { what: Put::PicturesOff(gone), .. } => {
                data["pictures"] = json!(gone);
                "picture_off"
            }
            Change::Put { what: Put::Picture { screen, frame }, .. } => {
                data["shows"] = json!(screen.as_deref().unwrap_or("main"));
                data["frame"] = framed(*frame);
                "picture"
            }
            Change::Put { what: Put::Frame { object, frame }, .. } => {
                data["object"] = json!(object);
                data["frame"] = framed(*frame);
                "frame"
            }
        });
        data
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`: the screen set to a layout, or the layout, with the revision it would
    /// have. A layout made gets its id only as it is made, and one given a new object the
    /// object's, so the first is named without its id and both without the revision, which only
    /// the real call knows. A layout moved in the list is the same layout: nothing is named.
    pub(crate) fn changed(&self) -> Vec<Value> {
        let made = |name: &str| vec![json!({"kind": "layout", "name": name})];
        match &self.change {
            Change::Message(_) | Change::MessageOff { .. } | Change::Move { .. } => Vec::new(),
            Change::Show { screen, layout, .. } => {
                let after = Screen { stage_layout: Some(*layout), ..(**screen).clone() };
                screens_changed(std::slice::from_ref(screen), &[after])
            }
            Change::New { name } | Change::Duplicate { name, .. } => made(name),
            Change::Delete { .. } => {
                self.layout().map(|(_, was)| layouts_changed(std::slice::from_ref(was), &[])).unwrap_or_default()
            }
            Change::Rename { name, .. } => {
                let Some((_, was)) = self.layout() else { return Vec::new() };
                layouts_changed(std::slice::from_ref(was), &[ThemeTemplate { name: name.clone(), ..was.clone() }])
            }
            Change::Put { after, makes, .. } => {
                let Some((_, was)) = self.layout() else { return Vec::new() };
                let mut changed = layouts_changed(std::slice::from_ref(was), std::slice::from_ref(after));
                if *makes {
                    changed.iter_mut().filter_map(Value::as_object_mut).for_each(|layout| {
                        layout.remove("rev");
                    });
                }
                changed
            }
        }
    }
}

fn framed(frame: SlideRect) -> Value {
    json!({"x": frame.x, "y": frame.y, "w": frame.w, "h": frame.h})
}

/// Where something sits, as the command's words and replies say it.
fn placed(frame: SlideRect) -> String {
    format!("x={:.0} y={:.0} w={:.0} h={:.0}", frame.x, frame.y, frame.w, frame.h)
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    plan_on(app.running.as_ref().map(|running| &running.home_state), &parsed.words)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Stage(planned) })
        .map_err(|text| Refusal::of(text, "stage"))
}

/// The plan of a stage row's words (`stage VERB …`), with the screens and layouts as `state` has
/// them (`None` before the app is ready). Each refusal is the handler's, in its order.
pub(crate) fn plan_on(state: Option<&HomeState>, words: &[String]) -> Result<Planned, String> {
    let rest = words.get(2..).unwrap_or_default();
    let planned = |change: Change| {
        let against = state.map_or(Against::Nothing, |state| Against::Layouts {
            layouts: state.stage_layouts.clone(),
            screens: state.screens.clone(),
        });
        Planned { change, against }
    };
    let live = |change: Change| Planned { change, against: Against::Nothing };
    Ok(match words.get(1).map(|word| word.to_lowercase()).as_deref() {
        // Words that only start with clear are a message; clear alone takes it off.
        Some("message") => {
            let text = rest.join(" ");
            if text.trim().is_empty() {
                return Err("stage message TEXT | stage message clear".to_owned());
            }
            live(if text.trim().eq_ignore_ascii_case("clear") {
                Change::MessageOff { shown: state.is_some_and(|state| state.stage_message_live) }
            } else {
                Change::Message(text.replace("\\n", "\n"))
            })
        }
        Some("layout") => match stage_editor::layout_verb(words) {
            Some(verb) => planned(list_change(state, verb, rest.get(1..).unwrap_or_default())?),
            None => live(shows(state, rest)?),
        },
        Some("picture") => planned(picture(state, rest)?),
        Some("frame") => planned(frame(state, rest)?),
        _ => return Err("Say on or off.".to_owned()),
    })
}

/// `stage layout SCREEN LAYOUT`.
fn shows(state: Option<&HomeState>, words: &[String]) -> Result<Change, String> {
    let usage = "stage layout SCREEN LAYOUT   (screens and stage layouts by name or number)";
    let [screen, layout @ ..] = words else { return Err(usage.to_owned()) };
    if layout.is_empty() {
        return Err(usage.to_owned());
    }
    let state = state.ok_or("The app isn't ready.")?;
    let screens: Vec<String> = state.screens.iter().map(|screen| screen.name.clone()).collect();
    let ids: Vec<Uuid> = state.screens.iter().map(|screen| screen.id).collect();
    let at = find("screen", &screens, &ids, screen)?;
    let layout = &state.stage_layouts[layout_named(state, &layout.join(" "))?];
    Ok(Change::Show { screen: Box::new(state.screens[at].clone()), layout: layout.id, name: layout.name.clone() })
}

/// `stage layout new [NAME] | duplicate LAYOUT [as NAME] | delete LAYOUT | rename LAYOUT to NAME
/// | move LAYOUT up|down|N`: the Stage editor's keys over its list of layouts.
fn list_change(state: Option<&HomeState>, verb: &str, words: &[String]) -> Result<Change, String> {
    let usage = match verb {
        "new" => "stage layout new [NAME]",
        "duplicate" => "stage layout duplicate LAYOUT [as NAME]",
        "delete" => "stage layout delete LAYOUT",
        "rename" => "stage layout rename LAYOUT to NAME",
        _ => "stage layout move LAYOUT up|down|N",
    };
    // The editor asks nothing before any of these: a `--yes` is let by.
    let words: Vec<String> = words.iter().filter(|word| *word != "--yes").cloned().collect();
    let name_after = |key: &str| -> Result<Option<String>, String> {
        match words.get(1..).unwrap_or_default() {
            [] => Ok(None),
            [said, name @ ..] if said.eq_ignore_ascii_case(key) && !name.join(" ").trim().is_empty() => {
                Ok(Some(name.join(" ").trim().to_owned()))
            }
            _ => Err(usage.to_owned()),
        }
    };
    let ready = || state.ok_or("The app isn't ready.");
    if verb == "new" {
        let layouts = &ready()?.stage_layouts;
        let typed = words.join(" ").trim().to_owned();
        let name = if typed.is_empty() { stage_editor::new_name(layouts) } else { typed };
        return Ok(Change::New { name });
    }
    let typed = words.first().ok_or(usage)?;
    let state = ready()?;
    let at = layout_named(state, typed)?;
    let layouts = &state.stage_layouts;
    match verb {
        "duplicate" => {
            let name = name_after("as")?.unwrap_or_else(|| stage_editor::copy_name(&layouts[at]));
            Ok(Change::Duplicate { at, name })
        }
        "rename" => Ok(Change::Rename { at, name: name_after("to")?.ok_or(usage)? }),
        "move" => {
            let [place] = &words[1..] else { return Err(usage.to_owned()) };
            let to = match place.to_lowercase().as_str() {
                "up" => at.saturating_sub(1),
                "down" => (at + 1).min(layouts.len() - 1),
                number => match number.parse::<usize>() {
                    Ok(n) if (1..=layouts.len()).contains(&n) => n - 1,
                    _ => return Err(usage.to_owned()),
                },
            };
            Ok(Change::Move { at, to })
        }
        _ if words.len() != 1 => Err(usage.to_owned()),
        _ if layouts.len() <= 1 => {
            Err(format!("{} is the only stage layout, which stays: the stage screens need one.", layouts[at].name))
        }
        _ => {
            state.leaves_open_item(layouts[at].id, &layouts[at].name)?;
            Ok(Change::Delete { at })
        }
    }
}

/// `stage picture LAYOUT main|SCREEN|off`: the layout's screen picture shows that audience screen
/// (one is added, at the top right, if it has none); `off` takes its screen pictures away.
fn picture(state: Option<&HomeState>, words: &[String]) -> Result<Change, String> {
    let usage = "stage picture LAYOUT main|SCREEN|off   (a picture of what an audience screen shows, live)";
    let [layout, source @ ..] = words else { return Err(usage.to_owned()) };
    if source.is_empty() {
        return Err(usage.to_owned());
    }
    let state = state.ok_or("The app isn't ready.")?;
    let at = layout_named(state, layout)?;
    let source = source.join(" ");
    let mut after = Box::new(crate::stage::normalized(&state.stage_layouts[at]));
    let name = after.name.clone();
    let is_picture = |object: &sp_model::Object| matches!(object.kind, ObjectKind::Screen { .. });
    if source.eq_ignore_ascii_case("off") {
        let before = after.objects.len();
        after.objects.retain(|object| !is_picture(object));
        let gone = before - after.objects.len();
        let said = match gone {
            0 => format!("{name} has no screen picture."),
            1 => format!("Took the screen picture off {name}."),
            n => format!("Took {n} screen pictures off {name}."),
        };
        state.keeps_box_of_item(after.id, &name, &crate::stage::as_slide(&after))?;
        return Ok(Change::Put { at, after, makes: false, what: Put::PicturesOff(gone), said });
    }
    let audience: Vec<&Screen> = state.screens.iter().filter(|screen| screen.kind == Kind::Audience).collect();
    let wanted = if source.eq_ignore_ascii_case("main") {
        None
    } else {
        let names: Vec<String> = audience.iter().map(|screen| screen.name.clone()).collect();
        let ids: Vec<Uuid> = audience.iter().map(|screen| screen.id).collect();
        if let Some(stage) =
            state.screens.iter().find(|screen| screen.kind == Kind::Stage && same_name(&screen.name, &source))
        {
            return Err(format!(
                "{} is a stage screen; a screen picture shows an audience screen: main, {}.",
                stage.name,
                names.join(", ")
            ));
        }
        let found = find("audience screen", &names, &ids, &source)
            .map_err(|problem| format!("{problem} The audience screens: main, {}.", names.join(", ")))?;
        Some(audience[found].id)
    };
    let listed: Vec<(Uuid, String)> = audience.iter().map(|screen| (screen.id, screen.name.clone())).collect();
    let shown_name = stage_editor::screen_object_name(wanted, &listed);
    let (place, makes) = match after.objects.iter_mut().find(|object| is_picture(object)) {
        Some(object) => {
            if let ObjectKind::Screen { screen, .. } = &mut object.kind {
                *screen = wanted;
            }
            object.name = shown_name;
            (object.frame, false)
        }
        None => {
            let mut object = sp_model::Object::screen(wanted);
            object.name = shown_name;
            let place = object.frame;
            after.objects.push(object);
            (place, true)
        }
    };
    let screen = wanted.and_then(|id| listed.iter().find(|(have, _)| *have == id)).map(|(_, name)| name.clone());
    let shows = screen.clone().unwrap_or_else(|| {
        let main = listed.first().map_or("there is none", |(_, name)| name.as_str());
        format!("the main audience screen ({main})")
    });
    let frame = place.unwrap_or(WHOLE);
    let said = format!("{name} shows what {shows} shows, at {}.", placed(frame));
    Ok(Change::Put { at, after, makes, what: Put::Picture { screen, frame }, said })
}

/// The whole of a stage screen, where an object with no frame of its own sits.
const WHOLE: SlideRect = SlideRect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };

/// `stage frame LAYOUT OBJECT x=… y=… w=… h=…`: where one of a stage layout's objects sits, in the
/// stage's pixels (1920 × 1080). OBJECT is its number in `stage objects`, or its name.
fn frame(state: Option<&HomeState>, words: &[String]) -> Result<Change, String> {
    let usage = "stage frame LAYOUT OBJECT x=… y=… w=… h=…";
    let [layout, object, settings @ ..] = words else { return Err(usage.to_owned()) };
    if settings.is_empty() {
        return Err(usage.to_owned());
    }
    let state = state.ok_or("The app isn't ready.")?;
    let at = layout_named(state, layout)?;
    let current = &state.stage_layouts[at];
    let objects = crate::stage::objects(current);
    let names: Vec<String> = objects.iter().map(|object| object.name.clone()).collect();
    let ids: Vec<Uuid> = objects.iter().map(|object| object.id).collect();
    let index = find("object", &names, &ids, object)
        .map_err(|problem| format!("{problem} {}'s objects: {}.", current.name, names.join(", ")))?;
    let frame = crate::slide_cli::set_frame(objects[index].frame.unwrap_or(WHOLE), settings)?;
    let said = format!("{}: {} at {}.", current.name, names[index], placed(frame));
    let after = Box::new(crate::stage::with_frame(current, index, frame));
    Ok(Change::Put { at, after, makes: false, what: Put::Frame { object: names[index].clone(), frame }, said })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Stage(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't a stage plan.", plan.id), "stage"));
    };
    match &planned.change {
        Change::Message(text) => {
            app.with_state(|state| {
                crate::showstate::stage_message(Some(text));
                state.stage_message.clone_from(text);
                state.stage_message_live = true;
            });
            app.sync_overlay();
            Ok(Reply::done(format!("On the stage screens: \u{201c}{}\u{201d}", text.trim())))
        }
        Change::MessageOff { .. } => {
            app.with_state(|state| {
                if std::mem::take(&mut state.stage_message_live) {
                    crate::showstate::stage_message(None);
                }
            });
            app.sync_overlay();
            Ok(Reply::done("The stage message is off."))
        }
        _ => match app.running.as_mut() {
            Some(running) => carry_out(&mut running.home_state, &planned),
            None => Err(Refusal::of("The app isn't ready.".to_owned(), "stage")),
        },
    }
}

/// Words of a stage command that fit no row on plan and apply, whose handler refuses them: the
/// same plan's refusal, or the change made if they name one after all.
pub(crate) fn without_a_row(app: &mut crate::App, words: &[String]) -> Result<Reply, String> {
    let step = Step::Stage(plan_on(app.running.as_ref().map(|running| &running.home_state), words)?);
    let by = app.history.by.clone();
    Ok(apply(app, Plan { id: "stage", step }, &by).unwrap_or_else(|Refusal(reply)| reply))
}

/// A screen set to a layout, or a change to the layouts, made; refused (`changed`), with nothing
/// changed, when what it was found against has changed since.
fn carry_out(state: &mut HomeState, planned: &Planned) -> Outcome {
    if let Change::Show { screen, layout, name } = &planned.change {
        let found = state.screens.iter().position(|have| have.id == screen.id && have.name == screen.name);
        let Some(at) = found else { return Err(gone_stale(&screen.name, "screen")) };
        if !state.stage_layouts.iter().any(|have| have.id == *layout && have.name == *name) {
            return Err(gone_stale(name, "layout"));
        }
        state.screens[at].stage_layout = Some(*layout);
        state.screens_changed = true;
        return Ok(Reply::done(format!("{} shows the stage layout {name}.", screen.name)));
    }
    let Against::Layouts { layouts, screens } = &planned.against else {
        return Err(Refusal::of("That stage change has nothing to act on.".to_owned(), "stage"));
    };
    let what = || match (&planned.change, planned.layout()) {
        (Change::New { name }, _) => name.clone(),
        (_, layout) => layout.map(|(_, layout)| layout.name.clone()).unwrap_or_default(),
    };
    if !as_found(&state.stage_layouts, layouts) {
        return Err(gone_stale(&what(), "layout"));
    }
    // Only a screen's picture reads the screens: their names, kinds and order.
    if matches!(planned.change, Change::Put { what: Put::Picture { .. }, .. }) && !as_found(&state.screens, screens) {
        return Err(gone_stale(&what(), "screen"));
    }
    let gone = || Refusal::of("That stage layout is gone.".to_owned(), "stage");
    let count = state.stage_layouts.len();
    let was = what();
    // A layout open in the editor stays open, wherever it went; one made isn't opened.
    let (said, changed) = match &planned.change {
        Change::Message(_) | Change::MessageOff { .. } | Change::Show { .. } => return Err(gone()),
        Change::New { name } => {
            let made = change_list(state, ListRequest::New).ok_or_else(gone)?;
            state.stage_layouts[made].name.clone_from(name);
            (format!("Made the stage layout {name}, number {}.", made + 1), Some(made))
        }
        Change::Duplicate { at, name } => {
            let made = change_list(state, ListRequest::Duplicate(*at)).ok_or_else(gone)?;
            state.stage_layouts[made].name.clone_from(name);
            (format!("Made a copy, the stage layout {name}, number {}.", made + 1), Some(made))
        }
        // At once, as the editor's, one step for undo.
        Change::Delete { at } => {
            if let Some(layout) = state.stage_layouts.get(*at) {
                state.leaves_open_item(layout.id, &layout.name).map_err(|text| Refusal::of(text, "stage"))?;
            }
            let layout = stage_editor::take_out(state, *at).ok_or_else(gone)?;
            state.removed.push(crate::removed::Removed::StageLayout { at: *at, layout });
            let first = planned.first_after(*at);
            (
                format!(
                    "Deleted the stage layout {was}. Undo puts it back. Stage screens that showed it show {first}."
                ),
                None,
            )
        }
        Change::Rename { name, .. } if *name == was => {
            return Ok(Reply::done(format!("The stage layout is called {name} already.")));
        }
        Change::Rename { at, name } => {
            state.stage_layouts[*at].name.clone_from(name);
            state.stage_layouts_changed = true;
            let id = state.stage_layouts[*at].id;
            state.stage_rename.take_if(|(of, _)| *of == id);
            (format!("Renamed the stage layout {was} to {name}."), Some(*at))
        }
        Change::Move { at, to } if at == to => {
            return Ok(Reply::done(format!("{was} is number {} of {count} already.", at + 1)));
        }
        Change::Move { at, to } => {
            change_list(state, ListRequest::MoveTo(*at, *to));
            (format!("{was} is number {} of {count} now.", to + 1), Some(*to))
        }
        Change::Put { at, after, said, .. } => {
            let as_slide = crate::stage::as_slide(after);
            state.keeps_box_of_item(after.id, &after.name, &as_slide).map_err(|text| Refusal::of(text, "stage"))?;
            stage_editor::put(state, *at, (**after).clone());
            return Ok(Reply::done(said.clone()));
        }
    };
    let layouts: Vec<String> = state.stage_layouts.iter().map(|layout| layout.name.clone()).collect();
    let layout = changed.and_then(|place| {
        let found = state.stage_layouts.get(place)?;
        Some(json!({"name": found.name, "number": place + 1, "id": found.id.to_string()}))
    });
    Ok(Reply::with(said, json!({"layout": layout, "layouts": layouts})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::Output;

    /// The layouts Lyrics, Band and Clock; the audience screens Main and Stream, and the stage
    /// screens Foyer (set to none, so it shows the first) and Platform (set to Band).
    fn a_bench() -> HomeState {
        let mut state = HomeState {
            stage_layouts: ["Lyrics", "Band", "Clock"]
                .into_iter()
                .map(|name| crate::stage::new_layout(name.to_owned()))
                .collect(),
            screens: ["Main", "Stream", "Foyer", "Platform"]
                .into_iter()
                .map(|name| Screen::new(name.to_owned(), Output::Window))
                .collect(),
            ..HomeState::default()
        };
        state.screens[2].kind = Kind::Stage;
        state.screens[3].kind = Kind::Stage;
        state.screens[3].stage_layout = Some(state.stage_layouts[1].id);
        state
    }

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(|word| word.replace('_', " ")).collect()
    }

    fn planned(state: &HomeState, line: &str) -> Planned {
        plan_on(Some(state), &words(line)).unwrap_or_else(|refused| panic!("{line}: {refused}"))
    }

    fn names(state: &HomeState) -> Vec<&str> {
        state.stage_layouts.iter().map(|layout| layout.name.as_str()).collect()
    }

    /// A stage screen switched off shows no layout, so a change to one doesn't name it; deleting
    /// the layout does, as that gives the screen another.
    #[test]
    fn a_stage_plan_names_only_the_screens_that_are_on() {
        let mut state = a_bench();
        let picture = "stage picture Band main";
        assert_eq!(planned(&state, picture).data()["screens"], json!(["Platform"]));
        state.screens[3].on = false;
        let plan = planned(&state, picture);
        assert_eq!(plan.data()["screens"], json!([]));
        assert!(!plan.words().contains("Platform"), "{}", plan.words());
        let plan = planned(&state, "stage layout delete Band");
        assert_eq!(plan.data()["screens"], json!(["Platform"]));
        assert!(plan.words().ends_with("then show Lyrics: Platform."), "{}", plan.words());
    }

    /// Each stage row but the message: its plan changes nothing and says what it would do, and
    /// carrying it out does that, in the words the command always answered with. What the plan
    /// says would change is what `control()` then names, but for what only the real call knows.
    #[test]
    fn a_stage_plan_changes_nothing_and_carrying_it_out_does_what_it_said() {
        let all = &["Lyrics", "Band", "Clock"][..];
        #[allow(clippy::type_complexity)]
        let rows: &[(&str, &str, &str, &[&str], usize)] = &[
            (
                "stage layout Foyer Clock",
                "Set Foyer to the stage layout Clock, at once.",
                "Foyer shows the stage layout Clock.",
                all,
                1,
            ),
            (
                "stage layout Platform Band",
                "Platform is set to the stage layout Band already: nothing changes.",
                "Platform shows the stage layout Band.",
                all,
                0,
            ),
            (
                "stage layout new",
                "Make the stage layout Layout 1.",
                "Made the stage layout Layout 1, number 4.",
                &["Lyrics", "Band", "Clock", "Layout 1"],
                1,
            ),
            (
                "stage layout new Prayer Night --yes",
                "Make the stage layout Prayer Night.",
                "Made the stage layout Prayer Night, number 4.",
                &["Lyrics", "Band", "Clock", "Prayer Night"],
                1,
            ),
            (
                "stage layout duplicate Lyrics",
                "Make a copy of the stage layout Lyrics, called Lyrics copy.",
                "Made a copy, the stage layout Lyrics copy, number 2.",
                &["Lyrics", "Lyrics copy", "Band", "Clock"],
                1,
            ),
            (
                "stage layout duplicate Lyrics as Words",
                "Make a copy of the stage layout Lyrics, called Words.",
                "Made a copy, the stage layout Words, number 2.",
                &["Lyrics", "Words", "Band", "Clock"],
                1,
            ),
            (
                "stage layout delete Lyrics",
                "Delete the stage layout Lyrics. The stage screens that show it then show Band: Foyer.",
                "Deleted the stage layout Lyrics. Undo puts it back. Stage screens that showed it show Band.",
                &["Band", "Clock"],
                1,
            ),
            (
                "stage layout delete Clock",
                "Delete the stage layout Clock.",
                "Deleted the stage layout Clock. Undo puts it back. Stage screens that showed it show Lyrics.",
                &["Lyrics", "Band"],
                1,
            ),
            (
                "stage layout rename Band to Players",
                "Rename the stage layout Band to Players.",
                "Renamed the stage layout Band to Players.",
                &["Lyrics", "Players", "Clock"],
                1,
            ),
            (
                "stage layout rename Band to Band",
                "The stage layout is called Band already: nothing changes.",
                "The stage layout is called Band already.",
                all,
                0,
            ),
            (
                "stage layout move Clock 1",
                "Move the stage layout Clock from number 3 to number 1 in the list.",
                "Clock is number 1 of 3 now.",
                &["Clock", "Lyrics", "Band"],
                0,
            ),
            (
                "stage layout move Lyrics up",
                "The stage layout Lyrics is number 1 already: nothing changes.",
                "Lyrics is number 1 of 3 already.",
                all,
                0,
            ),
            (
                "stage picture Band main",
                "Show what the main audience screen shows on the stage layout Band, live. The stage screens that show \
                 it: Platform.",
                "Band shows what the main audience screen (Main) shows, at ",
                all,
                1,
            ),
            (
                "stage picture Clock Stream",
                "Show what Stream shows on the stage layout Clock, live.",
                "Clock shows what Stream shows, at ",
                all,
                1,
            ),
            (
                "stage picture Clock off",
                "The stage layout Clock has no screen picture: nothing changes.",
                "Clock has no screen picture.",
                all,
                0,
            ),
            (
                "stage frame Lyrics 1 x=0 y=0 w=960 h=540",
                "Put The words now on the stage layout Lyrics at x=0 y=0 w=960 h=540. The stage screens that show it: \
                 Foyer.",
                "Lyrics: The words now at x=0 y=0 w=960 h=540.",
                all,
                1,
            ),
        ];
        for (line, plan_words, reply, after, named) in rows {
            let mut state = a_bench();
            let (layouts, screens) = (state.stage_layouts.clone(), state.screens.clone());
            let plan = planned(&state, line);
            assert!(state.stage_layouts == layouts && state.screens == screens, "{line}: the plan changed nothing");
            assert!(!state.stage_layouts_changed && !state.screens_changed, "{line}");
            // The object's name is the app's own.
            let object = crate::stage::objects(&layouts[0])[0].name.clone();
            let say = |text: &str| text.replace("The words now", &object);
            assert_eq!(plan.words(), say(plan_words), "{line}");
            let changed = plan.changed();
            assert_eq!(changed.len(), *named, "{line}: {changed:?}");
            let done = carry_out(&mut state, &plan).unwrap_or_else(|Refusal(refused)| panic!("{line}: {refused:?}"));
            assert!(done.ok && done.text.starts_with(&say(reply)), "{line}: {}", done.text);
            assert_eq!(names(&state), *after, "{line}");
            let mut real = screens_changed(&screens, &state.screens);
            real.extend(layouts_changed(&layouts, &state.stage_layouts));
            assert_eq!(real.len(), changed.len(), "{line}: {changed:?} / {real:?}");
            for (plan, real) in changed.iter().zip(&real) {
                let (Some(plan), Some(real)) = (plan.as_object(), real.as_object()) else { panic!("{line}") };
                let made = line.contains(" new") || line.contains(" duplicate");
                for (key, value) in real {
                    match plan.get(key) {
                        Some(said) => assert_eq!(said, value, "{line}: {key}"),
                        None => assert!(
                            (made && key == "id") || (key == "rev" && (made || line.contains(" picture"))),
                            "{line}: the plan leaves out {key}"
                        ),
                    }
                }
            }
        }
    }

    /// The message's plan reads its words as the command does, looks at no layout or screen, and
    /// names nothing changed.
    #[test]
    fn a_stage_message_is_planned_from_its_words_alone() {
        let mut state = a_bench();
        let say = |state: &HomeState, line: &str| {
            let plan = planned(state, line);
            assert!(matches!(plan.against, Against::Nothing) && plan.changed().is_empty(), "{line}");
            plan.words()
        };
        let none = "No message is on the stage screens: nothing changes there.";
        assert_eq!(say(&state, "stage message clear"), none);
        state.stage_message_live = true;
        for line in ["stage message clear", "stage message CLEAR", "stage message _Clear_"] {
            assert_eq!(say(&state, line), "Take the message off the stage screens.", "{line}");
        }
        for (line, words) in [
            ("stage message Two minutes", "Two minutes"),
            ("stage message clear the stage", "clear the stage"),
            ("stage message Two\\nminutes", "Two / minutes"),
        ] {
            let said = format!("Show these words on the stage screens: \u{201c}{words}\u{201d}.");
            assert_eq!(say(&state, line), said, "{line}");
        }
        assert!(plan_on(None, &words("stage message Two minutes")).is_ok(), "before the app is ready too, as ever");
    }

    /// A plan carried out after what it was found against changed is refused, and does nothing.
    #[test]
    fn a_stage_plan_carried_out_after_the_layouts_changed_is_refused() {
        type Changes = fn(&mut HomeState);
        let renamed: Changes = |state| state.stage_layouts[1].name = "Players".to_owned();
        let screen: Changes = |state| state.screens[1].name = "Lobby".to_owned();
        for (line, change, what, moved) in [
            ("stage layout delete Clock", renamed, "Clock", "layout"),
            ("stage layout new Prayer", renamed, "Prayer", "layout"),
            ("stage frame Lyrics 1 x=0", renamed, "Lyrics", "layout"),
            ("stage picture Clock Stream", screen, "Clock", "screen"),
            ("stage layout Stream Clock", screen, "Stream", "screen"),
            ("stage layout Platform Band", renamed, "Band", "layout"),
        ] {
            let mut state = a_bench();
            let plan = planned(&state, line);
            change(&mut state);
            let (layouts, screens) = (state.stage_layouts.clone(), state.screens.clone());
            let Err(Refusal(refused)) = carry_out(&mut state, &plan) else { panic!("{line}: not refused") };
            assert_eq!((refused.code.as_deref(), &refused.data["moved"]), (Some("changed"), &json!([moved])), "{line}");
            assert!(refused.text.starts_with(&format!("{what} changed since")), "{line}: {}", refused.text);
            assert!(state.stage_layouts == layouts && state.screens == screens, "{line}: nothing done");
        }
        // Another layout changed leaves a screen's choice as it was found.
        let mut state = a_bench();
        let plan = planned(&state, "stage layout Foyer Clock");
        renamed(&mut state);
        assert!(carry_out(&mut state, &plan).is_ok());
    }

    /// An object with a place that isn't a number, got in some other way, holds up no change to
    /// the layouts, and the frame that repairs it goes through; one given in words is refused.
    #[test]
    fn a_place_that_is_no_number_does_not_hold_up_the_stage_layouts() {
        let mut state = a_bench();
        let refused = plan_on(Some(&state), &words("stage frame Lyrics 1 x=nan")).unwrap_err();
        assert_eq!(refused, "x is a number, not nan.");
        state.stage_layouts[0].objects[0].frame = Some(SlideRect { x: f32::NAN, ..WHOLE });
        for line in ["stage layout rename Clock to Time", "stage frame Lyrics 1 x=0"] {
            let plan = planned(&state, line);
            assert!(carry_out(&mut state, &plan).is_ok(), "{line}");
        }
        assert_eq!(state.stage_layouts[0].objects[0].frame.map(|frame| frame.x), Some(0.0));
    }

    /// The refusals, each as the command always gave it.
    #[test]
    fn a_stage_command_is_refused_as_it_always_was() {
        let mut state = a_bench();
        for (line, refusal) in [
            ("stage message", "stage message TEXT | stage message clear"),
            ("stage message _", "stage message TEXT | stage message clear"),
            ("stage layout Foyer", "stage layout SCREEN LAYOUT"),
            ("stage layout Nowhere Band", "No screen called \u{201c}Nowhere\u{201d}."),
            (
                "stage layout Foyer Nowhere",
                "No stage layout called \u{201c}Nowhere\u{201d}. The stage layouts: Lyrics,",
            ),
            ("stage layout duplicate Band as", "stage layout duplicate LAYOUT [as NAME]"),
            ("stage layout rename Band", "stage layout rename LAYOUT to NAME"),
            ("stage layout move Band 4", "stage layout move LAYOUT up|down|N"),
            ("stage layout delete Band Clock", "stage layout delete LAYOUT"),
            ("stage picture Band", "stage picture LAYOUT main|SCREEN|off"),
            ("stage picture Band Foyer", "Foyer is a stage screen; a screen picture shows an audience screen: main,"),
            ("stage frame Band 1", "stage frame LAYOUT OBJECT"),
            ("stage frame Band 99 x=0", "No object"),
        ] {
            let refused = plan_on(Some(&state), &words(line)).expect_err(line);
            assert!(refused.starts_with(refusal), "{line}: {refused}");
        }
        state.stage_layouts.truncate(1);
        assert_eq!(
            plan_on(Some(&state), &words("stage layout delete Lyrics")).expect_err("the only one"),
            "Lyrics is the only stage layout, which stays: the stage screens need one."
        );
    }

    /// Layouts beside the one open in the editor are deleted, and the operator types on in his.
    #[test]
    fn a_stage_layout_goes_on_being_typed_in_while_others_are_deleted() {
        let mut state = a_bench();
        let typed = sp_model::Object::text(sp_model::Role::primary(), "Words being typed");
        state.stage_layouts[1].objects.push(typed.clone());
        let mut draft = stage_editor::draft(&state, 1).expect("open");
        assert!(draft.slide.objects.iter().any(|object| object.id == typed.id));
        (draft.selected, draft.typing) = (Some(typed.id), Some(typed.id));
        (state.editing, state.stage_edit) = (Some(draft), (1, None));
        for (line, now) in [("stage layout delete Clock", 1), ("stage layout delete Lyrics", 0)] {
            let plan = planned(&state, line);
            assert!(carry_out(&mut state, &plan).is_ok(), "{line}");
            let draft = state.editing.as_ref().expect("open");
            assert_eq!((draft.typing, draft.at.slide), (Some(typed.id), now), "{line}: still typing");
            assert_eq!(state.stage_edit.0, now, "{line}");
        }
    }

    /// The layout open in the editor isn't deleted by a command, nor by a redo of its deletion.
    #[test]
    fn the_stage_layout_open_in_the_editor_is_not_deleted_by_a_command() {
        let mut state = a_bench();
        let typed = sp_model::Object::text(sp_model::Role::primary(), "Words being typed");
        state.stage_layouts[1].objects.push(typed.clone());
        let early = planned(&state, "stage layout delete Band");
        let mut draft = stage_editor::draft(&state, 1).expect("open");
        assert!(draft.slide.objects.iter().any(|object| object.id == typed.id));
        (draft.selected, draft.typing) = (Some(typed.id), Some(typed.id));
        (state.editing, state.stage_edit) = (Some(draft), (1, None));
        let why = "Band is open in the editor at the computer, so nothing was changed. Close it there, then try again.";
        assert_eq!(plan_on(Some(&state), &words("stage layout delete Band")).expect_err("open"), why);
        let Refusal(refused) = carry_out(&mut state, &early).expect_err("open");
        assert_eq!((refused.text.as_str(), refused.code.as_deref()), (why, Some("editing_at_computer")));
        let again = crate::removed::Removed::StageLayout { at: 1, layout: state.stage_layouts[1].clone() };
        assert_eq!(again.leaves_open(&state, &[], false).expect_err("a redo of its deletion"), why);
        assert_eq!(names(&state), ["Lyrics", "Band", "Clock"]);
        assert_eq!(state.editing.as_ref().and_then(|draft| draft.typing), Some(typed.id), "still typing");
    }
}
