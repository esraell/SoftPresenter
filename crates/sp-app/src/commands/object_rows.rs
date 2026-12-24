//! The object rows on plan and apply (`commands::perform`): the objects of a song's slide, a
//! prop, a theme's template or a stage layout changed from the command line, `object add|set|
//! build|delete|duplicate|order|rename|hide|lock …` (`commands::objects` names the targets, the
//! objects and their settings).
//!
//! Each plan reads its words as their handler always did, opens the target as its editor would,
//! on a draft of its own, and makes the change there by the editor's own methods, with the same
//! refusals in the same order. It changes nothing: a song is found as the app has it, never read
//! again from its file. Carrying it out checks first that the target (the song, the prop, the
//! theme or the stage layout), the theme it is drawn with and the timers it may show are as they
//! were found, and refuses it (`changed`) if not. Then, as finding a song by its name always did,
//! a song whose file changed outside the app is read again, and the change is worked out once
//! more from what was read; otherwise the plan's own is put back, as its editor puts it: one step
//! for Undo, and on the screens as the editor's changes reach them.
//!
//! `object add … media` isn't on plan: whether the picture can be read, how big it is and the
//! name of the app's copy of it are known only once it is read and copied. It is made by
//! [`add_media`], through the same steps.

use std::sync::Arc;

use serde_json::{Value, json};
use sp_engine::Show;
use sp_model::{MediaItem, Presentation, Slide, Theme, ThemeTemplate, Uuid};

use super::objects::{self, TARGET_WORDS, Target};
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::props::as_found;
use super::resolve::Parsed;
use crate::control::revs::{layouts_changed, rev_of, themes_changed};
use crate::control::{Reply, find, find_media};
use crate::home::HomeState;
use crate::i18n::{t, tf};
use crate::images::Imported;
use crate::object_cli::{HELD_OFF_SCREENS, Opened, Place, look_up, steady_box_ids};
use crate::props::Prop;
use crate::put_song::{Change as SongChange, Kind, SlideId, Who};
use crate::removed::{ObjectsOf, Removed};
use crate::slide_cli::object_name;

/// The object rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// The kinds `object add` makes, as the editors' Add menu has them.
const ADD_WORDS: &str = "text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT";

/// What a change to a target's objects reads and changes, the app or a test's bench (no test can
/// start the app's windows).
pub(crate) trait Desk {
    /// The props, stage layouts, timers and what the window keeps beside them; none before the
    /// app is ready.
    fn state(&self) -> Option<&HomeState>;
    fn show(&self) -> &Show;
    /// A song by its name, number or id, as the app has it (`App::find_song_as_is`).
    fn found(&self, typed: &str) -> Result<usize, String>;
    fn themes(&self) -> &[Theme];
    /// The main theme, which places what a prop or a stage layout leaves to a theme.
    fn main_theme(&self) -> Arc<Theme>;
    /// The theme the song at `at` is drawn with (`App::theme_of`).
    fn theme_of_song(&self, at: usize) -> Arc<Theme>;
    /// The theme at `at` as slides are drawn with it.
    fn theme_drawn(&self, at: usize) -> Arc<Theme>;
    /// Reads a song's file again when it changed outside the app, as finding it by its name does
    /// (`App::find_song`): whether it was read again.
    fn read_again(&mut self, at: usize) -> bool;
    /// The changed objects put back where they are kept, as their editor puts them, with one
    /// step for Undo; what the reply says of the screens. Refused when that would take away what is
    /// being edited at the computer.
    fn put(&mut self, place: Place, after: After) -> Result<Option<&'static str>, String>;
}

impl Desk for crate::App {
    fn state(&self) -> Option<&HomeState> {
        self.running.as_ref().map(|running| &running.home_state)
    }

    fn show(&self) -> &Show {
        &self.show
    }

    fn found(&self, typed: &str) -> Result<usize, String> {
        self.find_song_as_is(typed)
    }

    fn themes(&self) -> &[Theme] {
        &self.themes
    }

    fn main_theme(&self) -> Arc<Theme> {
        self.theme.clone()
    }

    fn theme_of_song(&self, at: usize) -> Arc<Theme> {
        self.theme_of(at).clone()
    }

    fn theme_drawn(&self, at: usize) -> Arc<Theme> {
        self.theme_arcs.get(at).cloned().unwrap_or_else(|| Arc::new(self.themes[at].clone()))
    }

    fn read_again(&mut self, at: usize) -> bool {
        self.freshen(at, false)
    }

    fn put(&mut self, place: Place, after: After) -> Result<Option<&'static str>, String> {
        match (place, after) {
            (Place::Slide { song, slide }, After::Song(changed)) => {
                let live = self.show.live() == Some(sp_engine::SlideRef { presentation: song, slide });
                let shown = self.put_song(&SongChange::new(song, changed, Kind::Objects), Who::Command)?;
                Ok((live && !shown).then_some(HELD_OFF_SCREENS))
            }
            (place, after) => Ok(self.put_beside_songs(place, after)),
        }
    }
}

impl crate::App {
    /// The changed objects of a prop, a template or a stage layout put back ([`Desk::put`]).
    fn put_beside_songs(&mut self, place: Place, after: After) -> Option<&'static str> {
        match (place, after) {
            (Place::Prop { at }, After::Prop(now)) => {
                let running = self.running.as_mut()?;
                let live = put_prop(&mut running.home_state, at, *now)?;
                running.home_window.request_redraw();
                live.then_some(PROP_ON_SCREEN)
            }
            (Place::Template { theme, template }, After::Template(now)) => {
                let theme_id = self.themes.get(theme)?.id;
                let was = std::mem::replace(self.themes[theme].templates.get_mut(template)?, (*now).clone());
                self.with_state(|state| state.removed.push(template_step(theme_id, None, was, *now)));
                let live = self.show.live().is_some();
                // As the Theme Editor's changes: kept off a slide on screen until the next.
                self.versions_saved(&[theme], None);
                live.then_some(TEMPLATE_ON_SCREEN)
            }
            (Place::Stage { at }, After::Stage(now)) => {
                self.with_state(|state| put_stage(state, at, *now));
                None
            }
            _ => None,
        }
    }
}

/// What a reply says when a prop on screen is changed.
const PROP_ON_SCREEN: &str = "It is on screen: it shows the change when it is next shown.";
/// What a reply says when a template is changed while a slide is on screen.
const TEMPLATE_ON_SCREEN: &str = "A slide is on screen: the screens show the change from the next slide shown.";

/// A prop's objects as changed, put in its place; an editor open on it shows them. Whether it is
/// on screen, or `None` when it is gone.
pub(crate) fn put_prop(state: &mut HomeState, at: usize, now: Slide) -> Option<bool> {
    let was = state.redesign_prop(at, now.clone(), false)?;
    let (id, name) = (state.props[at].id, state.props[at].name.clone());
    let of = Box::new(ObjectsOf::Prop { prop: id, was: Box::new(was), now: Box::new(now) });
    state.removed.push(Removed::Objects { name, of });
    Some(state.props_live.iter().any(|(shown, _)| shown.id == id))
}

/// A stage layout's objects as changed, put in its place (`stage_editor::put`).
pub(crate) fn put_stage(state: &mut HomeState, at: usize, now: ThemeTemplate) {
    let Some(was) = state.stage_layouts.get(at).cloned() else { return };
    let name = was.name.clone();
    let of = ObjectsOf::StageLayout { layout: was.id, was: Box::new(was), now: Box::new(now.clone()) };
    state.removed.push(Removed::Objects { name, of: Box::new(of) });
    crate::stage_editor::put(state, at, now);
}

/// The step Undo takes back a template's change by.
pub(crate) fn template_step(theme: Uuid, set: Option<Uuid>, was: ThemeTemplate, now: ThemeTemplate) -> Removed {
    let name = now.name.clone();
    let of = ObjectsOf::Template { theme, set, was: Box::new(was), now: Box::new(now) };
    Removed::Objects { name, of: Box::new(of) }
}

/// Where a target's objects are kept, as it would be with them changed.
#[derive(Clone, Debug)]
pub(crate) enum After {
    Song(Arc<Presentation>),
    Prop(Box<Slide>),
    Template(Box<ThemeTemplate>),
    Stage(Box<ThemeTemplate>),
}

/// What is asked for, as typed, so it can be worked out again from a song as read again.
#[derive(Clone, Debug)]
struct Asked {
    target: Target,
    /// The object named, as typed; none for one added.
    object: Option<String>,
    ask: Ask,
}

#[derive(Clone, Debug)]
enum Ask {
    /// The words after the target: `KIND [WHAT] [key=value…]`.
    Add(Vec<String>),
    /// What a text box shows (its Shows row and the link's rows), then the rest.
    Set {
        links: Vec<String>,
        rest: Vec<String>,
    },
    /// The Animation tab's two rows, as the settings they are.
    Build(Vec<String>),
    Delete,
    Duplicate,
    /// Where to, as typed, in lower case.
    Order(String),
    Rename(String),
    Hide(bool),
    Lock(bool),
}

impl Ask {
    /// Whether it makes an object, whose id only the real call knows.
    fn makes(&self) -> bool {
        matches!(self, Ask::Add(_) | Ask::Duplicate)
    }

    /// Whether it may link a box to a timer, found by its name.
    fn reads_timers(&self) -> bool {
        match self {
            Ask::Add(words) => words.first().is_some_and(|kind| kind.eq_ignore_ascii_case("linked")),
            Ask::Set { links, .. } => !links.is_empty(),
            _ => false,
        }
    }

    fn word(&self) -> &'static str {
        match self {
            Ask::Add(_) => "add",
            Ask::Set { .. } => "set",
            Ask::Build(_) => "build",
            Ask::Delete => "delete",
            Ask::Duplicate => "duplicate",
            Ask::Order(_) => "order",
            Ask::Rename(_) => "rename",
            Ask::Hide(_) => "hide",
            Ask::Lock(_) => "lock",
        }
    }
}

/// An object row's plan: what is asked, the change worked out, and what it was found against.
#[derive(Clone, Debug)]
pub struct Planned {
    asked: Asked,
    built: Box<Built>,
    against: Against,
    screens: Option<Screens>,
}

/// What a plan was found against: where the objects are kept, the theme that places those that
/// follow one, and the timers a box may show by name (their names and ids) when it reads them.
#[derive(Clone, Debug)]
struct Against {
    place: Place,
    kept: Kept,
    drawn: Arc<Theme>,
    timers: Option<Vec<(Uuid, String)>>,
}

#[derive(Clone, Debug)]
enum Kept {
    Song(Arc<Presentation>),
    Prop(Box<Prop>),
    Theme(Box<Theme>),
    Layout(Box<ThemeTemplate>),
}

/// A change worked out on a target as it is.
#[derive(Clone, Debug)]
struct Built {
    /// The target opened, its draft with the change made.
    opened: Opened,
    /// Where its objects are kept, as it would be; `None` when it is so already.
    after: Option<After>,
    /// What the object acted on is called: before the change, but for one just made.
    object: String,
    /// What was done, in the reply's words.
    said: String,
    text: String,
    data: Value,
    /// The object, as the reply names it in `data.changed`.
    thing: Option<Value>,
}

/// What the screens do once a change is put, while what it changes is on them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Screens {
    /// They show it at once.
    Now,
    /// They show it when the slide is next shown (Live Edit is off).
    SlideWhenShown,
    /// They show it when the prop is next shown.
    PropWhenShown,
    /// They show it from the next slide shown.
    NextSlide,
    /// These stage screens show it at once.
    Stage(Vec<String>),
}

impl Screens {
    fn word(&self) -> &'static str {
        match self {
            Screens::Now | Screens::Stage(_) => "now",
            Screens::SlideWhenShown | Screens::PropWhenShown | Screens::NextSlide => "when_shown",
        }
    }

    fn said(&self) -> String {
        match self {
            Screens::Now => {
                t("control.plan.slide.screens_now", "It is on the screens, which show the change at once.").to_owned()
            }
            Screens::SlideWhenShown => t(
                "control.plan.slide.screens_when_shown",
                "It is on the screens, which show the change when the slide is next shown (Live Edit is off).",
            )
            .to_owned(),
            Screens::PropWhenShown => t(
                "control.plan.prop.when_shown",
                "It is on the screens now, which show the change when it is next shown.",
            )
            .to_owned(),
            Screens::NextSlide => t(
                "control.plan.object.next_slide",
                "A slide is on the screens: they show the change from the next slide shown.",
            )
            .to_owned(),
            Screens::Stage(names) => tf(
                "control.plan.stage.shown_on",
                "The stage screens that show it: {screens}.",
                &[("screens", &names.join(", "))],
            ),
        }
    }
}

impl Planned {
    /// What it would do, for a person: where, then what.
    pub fn words(&self) -> String {
        let Built { object, said, after, .. } = &*self.built;
        let object = ("object", object.as_str());
        let what = if after.is_none() {
            tf("control.plan.object.already", "{object} is already so: nothing changes.", &[object])
        } else {
            match &self.asked.ask {
                // `added (shape), fill #c00000`, the reply's words, here without the first.
                Ask::Add(_) => tf(
                    "control.plan.object.add",
                    "add {object} {settings}.",
                    &[object, ("settings", said.trim_start_matches("added "))],
                ),
                Ask::Set { .. } | Ask::Build(_) => {
                    tf("control.plan.object.set", "change {object}: {settings}.", &[object, ("settings", said)])
                }
                Ask::Delete => tf("control.plan.object.delete", "delete {object}.", &[object]),
                Ask::Duplicate => tf("control.plan.object.duplicate", "make a copy of {object}.", &[object]),
                Ask::Order(_) => {
                    let objects = &self.built.opened.draft.slide.objects;
                    tf(
                        "control.plan.object.order",
                        "move {object} to number {number} of {count} from the bottom.",
                        &[
                            object,
                            ("number", &self.number().map_or(0, |at| at + 1).to_string()),
                            ("count", &objects.len().to_string()),
                        ],
                    )
                }
                Ask::Rename(name) => {
                    tf("control.plan.object.rename", "rename {object} to {name}.", &[object, ("name", name)])
                }
                Ask::Hide(true) => tf("control.plan.object.hide", "hide {object}.", &[object]),
                Ask::Hide(false) => tf("control.plan.object.unhide", "show {object} again.", &[object]),
                Ask::Lock(true) => tf("control.plan.object.lock", "lock {object}.", &[object]),
                Ask::Lock(false) => tf("control.plan.object.unlock", "unlock {object}.", &[object]),
            }
        };
        let mut words = format!("{}: {what}", self.whose());
        if let Some(screens) = &self.screens {
            words.push(' ');
            words.push_str(&screens.said());
        }
        words
    }

    /// Whose objects they are, in the window's language.
    fn whose(&self) -> String {
        match (&self.against.kept, self.against.place) {
            (Kept::Song(song), Place::Slide { slide, .. }) => tf(
                "control.plan.object.of_slide",
                "{song}, slide {slide}",
                &[("song", &song.title), ("slide", &(slide + 1).to_string())],
            ),
            (Kept::Prop(prop), _) => tf("control.plan.object.of_prop", "Prop {prop}", &[("prop", &prop.name)]),
            (Kept::Theme(theme), Place::Template { template, .. }) => tf(
                "control.plan.object.of_template",
                "Theme {theme}, template {template}",
                &[
                    ("theme", &theme.name),
                    ("template", theme.templates.get(template).map_or("", |template| template.name.as_str())),
                ],
            ),
            (Kept::Layout(layout), _) => {
                tf("control.plan.object.of_stage", "Stage layout {layout}", &[("layout", &layout.name)])
            }
            _ => self.built.opened.title.clone(),
        }
    }

    /// The place among the target's objects, from the bottom, of the one the change leaves picked.
    fn number(&self) -> Option<usize> {
        let draft = &self.built.opened.draft;
        draft.slide.objects.iter().position(|object| Some(object.id) == draft.selected)
    }

    /// The same for a program: whose objects (`of`, as the reply says it) and the thing they are
    /// kept in, with its revision as found (`song`, `theme` or `layout`; a prop has none); what is
    /// done (`does`) to which object (`object`, as it would be, or as it was when it goes; one
    /// made has no id yet), and what the screens do (`on_screen`: `now`, `when_shown` or null).
    pub fn data(&self) -> Value {
        let mut data = self.built.data.clone();
        data["does"] = json!(self.asked.ask.word());
        if self.asked.ask.makes()
            && self.built.after.is_some()
            && let Some(object) = data["object"].as_object_mut()
        {
            object.remove("id");
        }
        match &self.against.kept {
            Kept::Song(song) => {
                data["song"] =
                    json!({"id": song.id.to_string(), "title": song.title, "rev": crate::control::song_rev(song)});
            }
            Kept::Prop(_) => {}
            Kept::Theme(theme) => {
                data["theme"] = json!({"id": theme.id.to_string(), "name": theme.name, "rev": rev_of(&**theme)});
            }
            Kept::Layout(layout) => {
                data["layout"] = json!({"id": layout.id.to_string(), "name": layout.name, "rev": rev_of(&**layout)});
            }
        }
        data["on_screen"] = json!(self.screens.as_ref().map(Screens::word));
        data
    }

    /// What it would make, change or remove, as the real call's reply names it in
    /// `data.changed`: the object, then the song, theme or stage layout it is in, with the
    /// revision it would have (a prop has none, and is never named). An object made gets its id
    /// only as it is made, so it is named without it, and what it is in without its revision. A
    /// change that is so already names nothing.
    pub(crate) fn changed(&self) -> Vec<Value> {
        let Built { after: Some(after), thing, .. } = &*self.built else { return Vec::new() };
        let makes = self.asked.ask.makes();
        let mut changed: Vec<Value> = thing.iter().cloned().collect();
        let mut kept = match (&self.against.kept, after) {
            (Kept::Song(_), After::Song(song)) => vec![json!({
                "kind": "song", "id": song.id.to_string(), "title": song.title,
                "rev": crate::control::song_rev(song),
            })],
            (Kept::Theme(was), After::Template(now)) => {
                let Place::Template { template, .. } = self.against.place else { return changed };
                let mut theme = (**was).clone();
                if let Some(place) = theme.templates.get_mut(template) {
                    *place = (**now).clone();
                }
                themes_changed(std::slice::from_ref(&**was), &[theme])
            }
            (Kept::Layout(was), After::Stage(now)) => {
                layouts_changed(std::slice::from_ref(&**was), std::slice::from_ref(&**now))
            }
            _ => Vec::new(),
        };
        if makes {
            let without = |thing: &mut Value, key: &str| {
                if let Some(fields) = thing.as_object_mut() {
                    fields.remove(key);
                }
            };
            changed.iter_mut().for_each(|thing| without(thing, "id"));
            kept.iter_mut().for_each(|thing| without(thing, "rev"));
        }
        changed.extend(kept);
        changed
    }
}

/// How each command is used.
fn usage_of(verb: &str) -> String {
    match verb {
        "add" => format!("object add {TARGET_WORDS} {ADD_WORDS} [key=value…]"),
        "set" => format!("object set {TARGET_WORDS} OBJECT key=value…   (sp object keys lists them)"),
        "order" => format!("object order {TARGET_WORDS} OBJECT front|forward|backward|bottom|N"),
        "rename" => format!("object rename {TARGET_WORDS} OBJECT NAME"),
        "hide" | "lock" => format!("object {verb} {TARGET_WORDS} OBJECT [on|off]"),
        "build" => format!("object build {TARGET_WORDS} OBJECT {}", objects::BUILD_WORDS),
        _ => format!("object {verb} {TARGET_WORDS} OBJECT"),
    }
}

/// An object row's words (after its own) read as its handler read them.
fn asked_of(verb: &str, words: &[String]) -> Result<Asked, String> {
    let usage = || usage_of(verb);
    let (target, rest) = Target::parse(words).ok_or_else(usage)?;
    let (object, ask) = match (verb, rest) {
        ("add", [_, ..]) => {
            objects::builds_allowed(&target, rest)?;
            return Ok(Asked { target, object: None, ask: Ask::Add(rest.to_vec()) });
        }
        ("set", [object, settings @ ..]) if !settings.is_empty() => {
            objects::builds_allowed(&target, settings)?;
            let (links, rest) = settings.iter().cloned().partition(|word| objects::is_link_setting(word));
            (object, Ask::Set { links, rest })
        }
        ("build", [object, build @ ..]) if !build.is_empty() => {
            let settings = objects::build_settings(build).map_err(|_| usage())?;
            objects::builds_allowed(&target, &settings)?;
            (object, Ask::Build(settings))
        }
        ("delete", [object]) => (object, Ask::Delete),
        ("duplicate", [object]) => (object, Ask::Duplicate),
        ("order", [object, to]) => (object, Ask::Order(to.to_lowercase())),
        ("rename", [object, name]) if !name.trim().is_empty() => (object, Ask::Rename(name.trim().to_owned())),
        ("hide" | "lock", [object, on @ ..]) if on.len() <= 1 => {
            let on = match on.first().map(|word| word.to_lowercase()).as_deref() {
                None | Some("on") => true,
                Some("off") => false,
                _ => return Err(usage()),
            };
            (object, if verb == "hide" { Ask::Hide(on) } else { Ask::Lock(on) })
        }
        _ => return Err(usage()),
    };
    Ok(Asked { target, object: Some(object.clone()), ask })
}

/// The object picked in a draft: the one named, or the one just added.
fn selected(opened: &Opened) -> Result<usize, String> {
    let id = opened.draft.selected.ok_or("No object is picked.")?;
    opened.draft.slide.objects.iter().position(|object| object.id == id).ok_or_else(|| "The object is gone.".to_owned())
}

/// `object order … front|forward|backward|bottom|N`: the editor's Bring to Front, Bring
/// Forward, Send Backward and Send to Back, or a place in its Objects list (N from 1, the
/// bottom one, as objects are numbered).
fn order(opened: &mut Opened, to: &str) -> Result<String, String> {
    let at = selected(opened)?;
    let id = opened.draft.slide.objects[at].id;
    let count = opened.draft.slide.objects.len();
    let draft = &mut opened.draft;
    match to {
        "front" => draft.move_to_end_of_stack(true),
        // Send to Back.
        "bottom" | "back" => draft.move_to_end_of_stack(false),
        "forward" => draft.restack(true),
        "backward" => draft.restack(false),
        number => {
            let to = number
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=count).contains(n))
                .ok_or_else(|| format!("object order … front|forward|backward|bottom|N (1 to {count})"))?;
            draft.move_in_stack(id, objects::slot_for(count, at, to))
        }
    };
    let now = opened.draft.slide.objects.iter().position(|object| object.id == id).unwrap_or(at);
    Ok(format!("is number {} of {count} from the bottom", now + 1))
}

/// The timers' ids and names, as linked text names them.
fn timers_of(state: &HomeState) -> Vec<(Uuid, String)> {
    state.timers.iter().map(|timer| (timer.id, timer.name.clone())).collect()
}

/// Makes the change on the draft; what was done, in the reply's words.
fn change(
    desk: &impl Desk,
    opened: &mut Opened,
    ask: &Ask,
    picture: impl FnOnce(&MediaItem) -> Result<Imported, String>,
) -> Result<String, String> {
    match ask {
        Ask::Add(words) => add(desk, opened, words, picture),
        Ask::Set { links, rest } => {
            let at = selected(opened)?;
            let place = opened.place_of(&opened.draft.slide.objects[at]);
            let object = &mut opened.draft.slide.objects[at];
            let mut said = Vec::new();
            if !links.is_empty() {
                let timers = timers_of(desk.state().ok_or("The app isn't ready.")?);
                let choices = crate::inspector::link_choices(&timers);
                let link_place = match opened.place {
                    Place::Template { .. } => objects::LinkPlace::Template,
                    Place::Stage { .. } => {
                        crate::stage::item_of(object).map_or(objects::LinkPlace::Box, objects::LinkPlace::StageItem)
                    }
                    Place::Slide { .. } | Place::Prop { .. } => objects::LinkPlace::Box,
                };
                said.extend(objects::set_link(object, links, &choices, link_place)?);
            }
            if !rest.is_empty() {
                said.extend(objects::set(object, place, rest)?);
            }
            Ok(said.join(", "))
        }
        Ask::Build(settings) => {
            let at = selected(opened)?;
            let place = opened.place_of(&opened.draft.slide.objects[at]);
            let said = objects::set(&mut opened.draft.slide.objects[at], place, settings)?;
            Ok(said.join(", "))
        }
        Ask::Delete => {
            opened.draft.delete_selected();
            Ok("deleted".to_owned())
        }
        Ask::Duplicate => {
            let copies = opened.draft.copied(&opened.theme);
            opened.draft.paste(&copies);
            Ok("duplicated".to_owned())
        }
        Ask::Order(to) => order(opened, to),
        Ask::Rename(name) => {
            let at = selected(opened)?;
            let object = &mut opened.draft.slide.objects[at];
            object.name = crate::editor::typed_object_name(object, name);
            Ok(format!("renamed {name}"))
        }
        Ask::Hide(on) => {
            let at = selected(opened)?;
            opened.draft.slide.objects[at].hidden = *on;
            Ok((if *on { "hidden" } else { "shown" }).to_owned())
        }
        Ask::Lock(on) => {
            // Locking is the editor's Lock (it picks nothing after); unlocking one object is its
            // Objects list's lock, not Unlock All.
            let at = selected(opened)?;
            if *on {
                opened.draft.lock(true);
            } else {
                opened.draft.slide.objects[at].locked = false;
            }
            Ok((if *on { "locked" } else { "unlocked" }).to_owned())
        }
    }
}

/// `object add TARGET KIND [WHAT] [key=value…]`: an object of a kind the editor's Add menu has,
/// made as it makes one, then given the settings. `picture` brings a media bin item into the
/// app's pictures.
fn add(
    desk: &impl Desk,
    opened: &mut Opened,
    rest: &[String],
    picture: impl FnOnce(&MediaItem) -> Result<Imported, String>,
) -> Result<String, String> {
    let usage = usage_of("add");
    let [kind, more @ ..] = rest else { return Err(usage) };
    let (settings, words): (Vec<String>, Vec<String>) = more.iter().cloned().partition(|w| objects::is_setting(w));
    let what = words.join(" ");
    let editor = match opened.place {
        Place::Slide { .. } | Place::Prop { .. } => crate::add_bar::Editor::Slide,
        Place::Template { .. } => crate::add_bar::Editor::Template,
        Place::Stage { .. } => crate::add_bar::Editor::Stage,
    };
    let mut set_first = Vec::new();
    let kind = kind.to_lowercase();
    match kind.as_str() {
        "text" => {
            opened.draft.add_text();
            if !what.is_empty() {
                set_first.push(format!("text={what}"));
            }
        }
        "shape" => {
            let shape = match what.as_str() {
                "" => sp_model::Shape::Rectangle,
                named => objects::shape_named(named).ok_or_else(|| format!("No shape is called {named}."))?,
            };
            opened.draft.add_shape(shape);
        }
        "media" if !what.is_empty() => {
            let bin = desk.show().media();
            let at = find_media(bin, &what)?;
            opened.draft.add_image(&picture(&bin[at])?);
        }
        "web" if !what.is_empty() => {
            // Checked before it is added, so a refused address adds nothing.
            let address = crate::service_cli::slide_web_address(&what);
            if let Some(refused) = crate::service_cli::slide_web_refused(&address) {
                return Err(refused);
            }
            opened.draft.add_web();
            set_first.push(format!("url={address}"));
        }
        "ndi" => {
            opened.draft.add_ndi();
            if !what.is_empty() {
                set_first.push(format!("source={what}"));
            }
        }
        "airplay" => opened.draft.add_mirror(),
        "linked" if !what.is_empty() => {
            let timers = timers_of(desk.state().ok_or("The app isn't ready.")?);
            let choices = crate::add_bar::linked_choices(editor, &timers);
            let names: Vec<String> = choices.iter().map(|(_, words)| words.clone()).collect();
            let at = find("linked text", &names, &what)
                .map_err(|problem| format!("{problem} Linked text shows: {}.", names.join(", ")))?;
            let (choice, words) = choices[at].clone();
            crate::add_bar::add_chosen(&mut opened.draft, editor, choice, words);
        }
        _ => return Err(usage),
    }
    let at = selected(opened)?;
    set_first.extend(settings);
    let mut said = vec![format!("added ({kind})")];
    if !set_first.is_empty() {
        let place = opened.place_of(&opened.draft.slide.objects[at]);
        said.extend(objects::set(&mut opened.draft.slide.objects[at], place, &set_first)?);
    }
    Ok(said.join(", "))
}

/// The change worked out on a target opened: the object named picked (one added is picked as it
/// is made), the change made on the draft, and where the objects are kept as its editor would
/// have it after; with the reply once it is put. Its refusals are the command's.
fn build(
    desk: &impl Desk,
    mut opened: Opened,
    asked: &Asked,
    picture: impl FnOnce(&MediaItem) -> Result<Imported, String>,
) -> Result<Built, String> {
    let named = match &asked.object {
        Some(typed) => {
            let at = opened.find(typed)?;
            Some((at, opened.draft.slide.objects[at].clone()))
        }
        None => None,
    };
    opened.draft.select_only(named.as_ref().map(|(_, object)| object.id));
    let before = opened.draft.slide.clone();
    let said = change(desk, &mut opened, &asked.ask, picture)?;
    let about = opened.about();
    let was_called = named.as_ref().map(|(_, object)| object_name(object));
    if opened.draft.slide == before {
        let what = was_called.as_ref().map_or_else(String::new, |name| format!(" {name}"));
        let mut data = json!({"of": about});
        if let Some((at, object)) = &named {
            data["object"] = objects::facts(object, *at, opened.place_of(object));
        }
        let text = format!("{}:{what} is already so; nothing changed.", opened.title);
        let object = was_called.unwrap_or_default();
        return Ok(Built { opened, after: None, object, said, text, data, thing: None });
    }
    // The object the change leaves picked (one added or made), else the one named.
    opened.draft.selected = opened.draft.selected.or(named.as_ref().map(|(_, object)| object.id));
    let after = after_of(desk, &mut opened, &before)?;
    let picked = opened.draft.selected;
    let there = opened.draft.slide.objects.iter().position(|object| Some(object.id) == picked);
    let (called, text, data, thing) = match there {
        Some(at) => {
            let object = &opened.draft.slide.objects[at];
            let called = object_name(object);
            let facts = objects::facts(object, at, opened.place_of(object));
            let made = named.as_ref().is_none_or(|(_, was)| was.id != object.id);
            let thing = json!({"kind": "object", "id": object.id.to_string(), "name": called, "made": made});
            let text = format!("{}: {called} {said}.", opened.title);
            (called, text, json!({"of": about, "object": facts}), thing)
        }
        // Gone: deleted.
        None => {
            let (at, was) = named.as_ref().ok_or("The object is gone.")?;
            let called = object_name(was);
            let facts = objects::facts(was, *at, opened.place_of(was));
            let thing = json!({"kind": "object", "id": was.id.to_string(), "name": called, "deleted": true});
            let text = format!("{}: {called} {said}.", opened.title);
            (called, text, json!({"of": about, "object": facts}), thing)
        }
    };
    let object = was_called.unwrap_or(called);
    Ok(Built { opened, after: Some(after), object, said, text, data, thing: Some(thing) })
}

/// Where a target's objects are kept, with the draft's in it, as its editor puts them there; the
/// draft's own objects settled as they then are.
fn after_of(desk: &impl Desk, opened: &mut Opened, before: &Slide) -> Result<After, String> {
    let ready = "The app isn't ready.";
    Ok(match opened.place {
        Place::Slide { song, slide } => {
            // As the editor: a slide that starts a timer one of its boxes showed follows it.
            opened.draft.slide.follow_timer_boxes(before);
            let presentation = desk.show().presentations().get(song).ok_or("That song is gone.")?;
            let changed = presentation.with_slide(slide, opened.draft.slide.clone()).ok_or("No such slide.")?;
            After::Song(Arc::new(changed))
        }
        Place::Prop { .. } => After::Prop(Box::new(opened.draft.slide.clone())),
        Place::Template { theme, template } => {
            let found = desk.themes().get(theme).and_then(|theme| theme.templates.get(template));
            let found = found.ok_or("That template is gone.")?;
            let now = crate::editor::template_from_draft(found, before, &mut opened.draft);
            // A box for words added has the id it will have from now on.
            let draft = &mut opened.draft;
            let picked = draft.selected.and_then(|id| draft.slide.objects.iter().position(|o| o.id == id));
            steady_box_ids(&now, &mut draft.slide);
            if let Some(at) = picked {
                draft.selected = Some(draft.slide.objects[at].id);
            }
            After::Template(Box::new(now))
        }
        Place::Stage { at } => {
            let was = desk.state().ok_or(ready)?.stage_layouts.get(at).ok_or("That stage layout is gone.")?;
            After::Stage(Box::new(crate::stage::with_slide(was, &opened.draft.slide)))
        }
    })
}

/// What a target's objects are kept in, as it is now.
fn kept(desk: &impl Desk, place: Place) -> Option<Kept> {
    Some(match place {
        Place::Slide { song, .. } => Kept::Song(desk.show().presentations().get(song)?.clone()),
        Place::Prop { at } => Kept::Prop(Box::new(desk.state()?.props.get(at)?.clone())),
        Place::Template { theme, .. } => Kept::Theme(Box::new(desk.themes().get(theme)?.clone())),
        Place::Stage { at } => Kept::Layout(Box::new(desk.state()?.stage_layouts.get(at)?.clone())),
    })
}

/// The theme that places the objects at `place` that follow one.
fn drawn_with(desk: &impl Desk, place: Place) -> Arc<Theme> {
    match place {
        Place::Slide { song, .. } => desk.theme_of_song(song),
        Place::Template { theme, .. } => desk.theme_drawn(theme),
        Place::Prop { .. } | Place::Stage { .. } => desk.main_theme(),
    }
}

/// What the screens do once the change at `place` is put.
fn screens(desk: &impl Desk, place: Place) -> Option<Screens> {
    let state = desk.state();
    match place {
        Place::Slide { song, slide } => {
            let live = desk.show().live() == Some(sp_engine::SlideRef { presentation: song, slide });
            let live_edit = state.is_some_and(|state| state.live_edit);
            live.then_some(if live_edit { Screens::Now } else { Screens::SlideWhenShown })
        }
        Place::Prop { at } => {
            let state = state?;
            let id = state.props.get(at)?.id;
            state.props_live.iter().any(|(shown, _)| shown.id == id).then_some(Screens::PropWhenShown)
        }
        Place::Template { .. } => desk.show().live().is_some().then_some(Screens::NextSlide),
        Place::Stage { at } => {
            let state = state?;
            let id = state.stage_layouts.get(at)?.id;
            let names: Vec<String> = state
                .screens
                .iter()
                .filter(|screen| screen.kind == crate::screens::Kind::Stage && !screen.is_off())
                .filter(|screen| crate::stage::layout_for(&state.stage_layouts, screen.stage_layout).id == id)
                .map(|screen| screen.name.clone())
                .collect();
            (!names.is_empty()).then_some(Screens::Stage(names))
        }
    }
}

/// Whether the editor at the computer has what is at `place` open.
fn open_in_editor(state: &HomeState, place: Place) -> bool {
    let Some(at) = state.editing.as_ref().map(|draft| draft.at) else { return false };
    if let Some(edit) = &state.theme_edit {
        // The usual templates, which are the ones these commands change.
        return matches!(place, Place::Template { theme, template }
            if edit.index == theme && edit.version.is_none() && edit.template == template);
    }
    match place {
        Place::Slide { song, slide } => at == sp_engine::SlideRef { presentation: song, slide },
        Place::Prop { at: prop } => at.presentation == crate::props::PROP_SLOT && at.slide == prop,
        Place::Stage { at: layout } => at.presentation == crate::stage::STAGE_SLOT && at.slide == layout,
        Place::Template { .. } => false,
    }
}

/// Refuses a change that would take away the box the operator is typing in, or an object picked
/// there, in the editor open on what it changes (`HomeState::keeps_open_box`).
fn keeps_open_box(desk: &impl Desk, built: &Built) -> Result<(), String> {
    match desk.state() {
        Some(state) if built.after.is_some() && open_in_editor(state, built.opened.place) => {
            state.keeps_open_box(&built.opened.draft.slide, &built.opened.title)
        }
        _ => Ok(()),
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    plan_on(app, parsed)
        .map(|planned| Plan { id: parsed.spec.id, step: Step::Object(planned) })
        .map_err(|text| Refusal::of(text, "object"))
}

/// The plan of an object row's words, with things as `desk` has them.
pub(crate) fn plan_on(desk: &impl Desk, parsed: &Parsed) -> Result<Planned, String> {
    let verb = parsed.spec.words.get(1).copied().unwrap_or_default();
    let asked = asked_of(verb, parsed.rest())?;
    let opened = look_up(desk, asked.target.clone(), None)?;
    let place = opened.place;
    // Only `object add … media … url=…` has a picture here: refused for the address, which no
    // picture has, once its item is found, and nothing is copied for it.
    let mut a_picture = false;
    let built = build(desk, opened, &asked, |item| {
        a_picture = true;
        Ok(Imported { file: String::new(), name: item.name.clone(), file_name: None, width: 1, height: 1 })
    })?;
    if a_picture {
        return Err(usage_of(verb));
    }
    keeps_open_box(desk, &built)?;
    let kept = kept(desk, place).ok_or("The app isn't ready.")?;
    let timers = asked.ask.reads_timers().then(|| desk.state().map(timers_of).unwrap_or_default());
    let against = Against { place, kept, drawn: drawn_with(desk, place), timers };
    let screens = built.after.is_some().then(|| screens(desk, place)).flatten();
    Ok(Planned { asked, built: Box::new(built), against, screens })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Object(planned) = plan.step else {
        return Err(Refusal::of(format!("{} isn't an object plan.", plan.id), "object"));
    };
    apply_on(app, planned)
}

/// A plan carried out with things as `desk` has them now: refused, with nothing changed, when
/// what it was found against has changed since; else put. A song is read again first if its file
/// changed outside the app, as finding it by its name always did, and the change is worked out
/// again from what was read.
pub(crate) fn apply_on(desk: &mut impl Desk, planned: Planned) -> Outcome {
    let refused = |text: String| Refusal::of(text, "object");
    if let Some(moved) = moved(desk, &planned) {
        return Err(moved);
    }
    let Planned { asked, built, against, .. } = planned;
    let mut built = *built;
    if let (Place::Slide { song, .. }, Kept::Song(found)) = (against.place, &against.kept) {
        desk.read_again(song);
        let now = desk.show().presentations().get(song).ok_or_else(|| refused("That song is gone.".to_owned()))?;
        if !Arc::ptr_eq(now, found) && **now != **found {
            let opened = look_up(desk, asked.target.clone(), Some(song)).map_err(refused)?;
            built = build(desk, opened, &asked, no_picture).map_err(refused)?;
        }
    }
    // It may have been picked there since the plan was made.
    keeps_open_box(desk, &built).map_err(refused)?;
    put(desk, built).map_err(refused)
}

/// No plan brings in a picture (see [`plan_on`]).
fn no_picture(_: &MediaItem) -> Result<Imported, String> {
    Err(usage_of("add"))
}

/// A change worked out, put in place, and its reply.
fn put(desk: &mut impl Desk, built: Built) -> Result<Reply, String> {
    let mut reply = Reply::with(built.text, built.data);
    if let Some(thing) = built.thing {
        reply.changed(thing);
    }
    if let Some(after) = built.after
        && let Some(screens) = desk.put(built.opened.place, after)?
    {
        reply.text.push(' ');
        reply.text.push_str(screens);
    }
    Ok(reply)
}

/// Whether a thing is as it was found.
fn still<T: PartialEq + std::fmt::Debug>(now: &T, was: &T) -> bool {
    as_found(std::slice::from_ref(now), std::slice::from_ref(was))
}

/// The refusal (`changed`) of a plan whose target isn't as it was found, or the theme that places
/// its objects, or a timer it may show; `None` while they are.
fn moved(desk: &impl Desk, planned: &Planned) -> Option<Refusal> {
    let against = &planned.against;
    let now = kept(desk, against.place);
    let (part, name, same) = match (&against.kept, &now) {
        (Kept::Song(was), Some(Kept::Song(now))) => {
            let Place::Slide { song, .. } = against.place else { return None };
            let removed = desk.state().is_some_and(|state| state.removed_songs.contains(&song));
            ("song", &was.title, (Arc::ptr_eq(was, now) || **was == **now) && !removed)
        }
        (Kept::Prop(was), Some(Kept::Prop(now))) => ("prop", &was.name, still(&**now, &**was)),
        (Kept::Theme(was), Some(Kept::Theme(now))) => ("theme", &was.name, still(&**now, &**was)),
        (Kept::Layout(was), Some(Kept::Layout(now))) => ("layout", &was.name, still(&**now, &**was)),
        (Kept::Song(was), _) => ("song", &was.title, false),
        (Kept::Prop(was), _) => ("prop", &was.name, false),
        (Kept::Theme(was), _) => ("theme", &was.name, false),
        (Kept::Layout(was), _) => ("layout", &was.name, false),
    };
    if !same {
        return Some(Refusal::moved(part, name));
    }
    let drawn = drawn_with(desk, against.place);
    if !Arc::ptr_eq(&drawn, &against.drawn) && !still(&*drawn, &*against.drawn) {
        return Some(Refusal::moved("theme", &against.drawn.name));
    }
    if let Some(timers) = &against.timers
        && desk.state().map(timers_of).as_ref() != Some(timers)
    {
        return Some(Refusal::moved("timer", &planned.built.opened.title));
    }
    None
}

/// `object add TARGET media ITEM [key=value…]`, which isn't on plan: the target opened (its song
/// read again first if its file changed outside the app), and the object put once its picture is in
/// the app's pictures ([`crate::bringing`]): the reply waits for that. A mistake is told at once.
pub(crate) fn add_media(app: &mut crate::App, words: &[String]) -> Result<Reply, String> {
    let mut asked = asked_of("add", words)?;
    let opened = app.open_objects(asked.target.clone())?;
    let (place, of) = (opened.place, opened.title.clone());
    // Worked out with a stand-in first, which says what is wrong with the words and which item it is.
    let mut item = None;
    build(app, opened, &asked, |found| {
        item = Some(found.clone());
        let name = found.name.clone();
        Ok(Imported { file: String::new(), name: name.clone(), file_name: Some(name), width: 16, height: 9 })
    })?;
    let item = item.ok_or_else(|| usage_of("add"))?;
    // A video stays where it is: with its shape known, it goes in now.
    if crate::media::is_video(&item.path)
        && let Some(video) = app.video_as_linked(&item, false)
    {
        let opened = app.open_objects(asked.target.clone())?;
        let built = build(app, opened, &asked, |_| Ok(video))?;
        return put(app, built);
    }
    // It goes where it was asked for by the ids of that, whatever they are called or numbered then.
    let slide = pin(app, &mut asked.target, place)?;
    let by = app.history.by.clone();
    let video = crate::media::is_video(&item.path).then(|| item.clone());
    let job = app.bringing.start(
        vec![item.name.clone()],
        move || crate::images::bring(&item.path, Some(&item.name)),
        move |app, job, brought| {
            // A video may play though no still of it could be read.
            let brought = brought.or_else(|why| {
                let linked = video.and_then(|video| app.video_as_linked(&video, true));
                linked.map(crate::images::Brought::from).ok_or(why)
            });
            let made = brought.and_then(|brought| {
                app.take_pending_edit();
                app.take_theme_edit();
                app.changed_by(by, |app| {
                    let gone = || format!("{of} is gone, so nothing was added.");
                    let song = match (&mut asked.target, slide) {
                        (Target::Slide { slide: number, .. }, Some(id)) => {
                            let state = app.running.as_ref().map(|running| &running.home_state);
                            let at = id.place(&app.show, state).ok_or_else(gone)?;
                            *number = (at.slide + 1).to_string();
                            Some(at.presentation)
                        }
                        _ => None,
                    };
                    let opened = look_up(app, asked.target.clone(), song).map_err(|_| gone())?;
                    let built = build(app, opened, &asked, |_| Ok(brought.picture().clone()))?;
                    // Its change comes after the command that asked for it, so it is named here.
                    let before = app.revs_before();
                    let mut reply = put(app, built)?;
                    app.name_changes(before, &mut reply);
                    brought.keep();
                    Ok(reply)
                })
            });
            if let Some(running) = app.running.as_ref() {
                running.home_window.request_redraw();
            }
            app.answer_brought(job, made);
        },
    );
    app.bringing.reply_due = Some(crate::bringing::Due::copy(job));
    Ok(crate::bringing::being_copied())
}

/// Names a target by the ids of what is at `place`; for a slide, which has no id to be typed, gives
/// it.
fn pin(desk: &impl Desk, target: &mut Target, place: Place) -> Result<Option<SlideId>, String> {
    let ready = "The app isn't ready.";
    match (target, place) {
        (Target::Slide { .. }, Place::Slide { song, slide }) => {
            let song = desk.show().presentations().get(song).ok_or("That song is gone.")?;
            let (_, slide) = song.slide(slide).ok_or("No such slide.")?;
            return Ok(Some(SlideId { song: song.id, slide: slide.id }));
        }
        (Target::Prop { prop }, Place::Prop { at }) => {
            *prop = desk.state().ok_or(ready)?.props.get(at).ok_or("That prop is gone.")?.id.to_string();
        }
        (Target::Template { theme, template }, Place::Template { theme: at, template: index }) => {
            let found = desk.themes().get(at).ok_or("That theme is gone.")?;
            *theme = found.id.to_string();
            *template = found.templates.get(index).ok_or("That template is gone.")?.id.to_string();
        }
        (Target::StageLayout { layout }, Place::Stage { at }) => {
            let layouts = &desk.state().ok_or(ready)?.stage_layouts;
            *layout = layouts.get(at).ok_or("That stage layout is gone.")?.id.to_string();
        }
        _ => {}
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use sp_engine::{Command, SlideRef};
    use sp_model::Object;

    use super::*;
    use crate::commands::perform::tests_of::{area_on_plan, resolved};
    use crate::editor::EditDraft;

    /// The app's songs, themes, props, stage layouts and timers, without its windows. `outside`:
    /// what River's file says once it changed outside the app, read when it is read again.
    struct Bench {
        show: Show,
        state: HomeState,
        themes: Vec<Theme>,
        outside: Option<Presentation>,
    }

    impl Desk for Bench {
        fn state(&self) -> Option<&HomeState> {
            Some(&self.state)
        }

        fn show(&self) -> &Show {
            &self.show
        }

        fn found(&self, typed: &str) -> Result<usize, String> {
            let titles: Vec<String> = self.show.presentations().iter().map(|song| song.title.clone()).collect();
            find("song", &titles, typed)
        }

        fn themes(&self) -> &[Theme] {
            &self.themes
        }

        fn main_theme(&self) -> Arc<Theme> {
            Arc::new(self.themes[0].clone())
        }

        fn theme_of_song(&self, _: usize) -> Arc<Theme> {
            self.main_theme()
        }

        fn theme_drawn(&self, at: usize) -> Arc<Theme> {
            Arc::new(self.themes[at].clone())
        }

        fn read_again(&mut self, at: usize) -> bool {
            let Some(read) = self.outside.take() else { return false };
            self.show.replace_presentation(at, Arc::new(read));
            true
        }

        fn put(&mut self, place: Place, after: After) -> Result<Option<&'static str>, String> {
            match (place, after) {
                (Place::Slide { song, slide }, After::Song(changed)) => {
                    let live = self.show.live() == Some(SlideRef { presentation: song, slide });
                    let change = SongChange::new(song, changed, Kind::Objects);
                    let shown = crate::put_song::put_by_a_command(&mut self.show, &mut self.state, &change)?;
                    Ok((live && !shown).then_some(HELD_OFF_SCREENS))
                }
                (Place::Prop { at }, After::Prop(now)) => {
                    Ok(put_prop(&mut self.state, at, *now).expect("the prop").then_some(PROP_ON_SCREEN))
                }
                (Place::Template { theme, template }, After::Template(now)) => {
                    let was = std::mem::replace(&mut self.themes[theme].templates[template], (*now).clone());
                    self.state.removed.push(template_step(self.themes[theme].id, None, was, *now));
                    Ok(self.show.live().is_some().then_some(TEMPLATE_ON_SCREEN))
                }
                (Place::Stage { at }, After::Stage(now)) => {
                    put_stage(&mut self.state, at, *now);
                    Ok(None)
                }
                other => panic!("{other:?}"),
            }
        }
    }

    const RIVER: usize = 0;

    /// River (two slides, a bar on the first), the theme Evening beside the main one, the prop
    /// Welcome and the stage layout Band, each with a bar on it, and the timer Countdown. Nothing
    /// on screen.
    fn a_bench() -> Bench {
        let bar = || Object { name: "Bar".to_owned(), ..Object::shape(sp_model::Shape::Rectangle) };
        let mut river = sp_model::parse_song_text("River", "[Verse 1]\nOne\n\n[Verse 2]\nTwo");
        river.groups[0].slides[0].objects.push(bar());
        let mut show = Show::new(Vec::new());
        show.add_presentation(Arc::new(river));
        let mut evening = Theme { name: "Evening".to_owned(), id: Uuid::from_u128(7), ..Theme::builtin() };
        evening.templates[0].name = "Lyrics".to_owned();
        // The first template is a blank one: something for its bar to be ordered among.
        evening.templates[0].objects = vec![Object { name: "Line".to_owned(), ..bar() }, bar()];
        let mut state = HomeState::default();
        let mut welcome = Prop::new("Welcome".to_owned());
        welcome.slide.objects.push(bar());
        state.props = vec![welcome];
        let mut band = crate::stage::new_layout("Band".to_owned());
        band.objects.push(bar());
        state.stage_layouts.push(band);
        state.timers = vec![crate::timers::Timer::new("Countdown".to_owned())];
        state.live_edit = false;
        Bench { show, state, themes: vec![Theme::builtin(), evening], outside: None }
    }

    /// Each target, as typed.
    const TARGETS: [&[&str]; 4] =
        [&["slide", "River", "1"], &["prop", "Welcome"], &["template", "Evening", "Lyrics"], &["stage", "Band"]];

    /// Everything an object row could touch.
    fn seen(bench: &Bench) -> String {
        let state = &bench.state;
        format!(
            "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
            bench.show.presentations(),
            bench.show.live(),
            state.props,
            state.stage_layouts,
            bench.themes,
            state.removed,
            (state.props_changed, state.stage_layouts_changed),
        )
    }

    /// `object VERB TARGET rest…`.
    fn typed<'a>(verb: &'a str, target: &[&'a str], rest: &[&'a str]) -> Vec<&'a str> {
        ["object", verb].iter().chain(target).chain(rest).copied().collect()
    }

    fn planned(bench: &Bench, words: &[&str]) -> Planned {
        plan_on(bench, &resolved(words)).unwrap_or_else(|why| panic!("{words:?}: {why}"))
    }

    /// Each object row, on each of the four targets: its plan changes nothing, and carrying it
    /// out does what it said, names what the plan named (but the id of what it made, and the
    /// revision of what that is in), and is one step for Undo.
    #[test]
    fn an_object_plan_changes_nothing_and_carrying_it_out_does_what_it_said() {
        let rows: &[(&str, &[&str])] = &[
            ("add", &["text", "Hello", "size=80"]),
            ("add", &["shape", "star", "fill=#c00000", "x=100", "y=100"]),
            ("add", &["ndi", "STREAM-PC (Camera 1)"]),
            ("add", &["airplay"]),
            ("add", &["linked", "Clock"]),
            ("add", &["linked", "Timer: Countdown"]),
            ("add", &["web", "example.org"]),
            ("set", &["Bar", "fill=#00ff00", "x=5"]),
            ("set", &["Bar", "name=Rule", "hidden=on"]),
            ("delete", &["Bar"]),
            ("duplicate", &["Bar"]),
            ("order", &["Bar", "bottom"]),
            ("rename", &["Bar", "Rule"]),
            ("hide", &["Bar"]),
            ("lock", &["Bar"]),
        ];
        let mut tried = std::collections::BTreeSet::new();
        for target in TARGETS {
            for (verb, rest) in rows {
                let words = typed(verb, target, rest);
                tried.insert(resolved(&words).spec.id);
                let mut bench = a_bench();
                let before = seen(&bench);
                let (songs, layouts, themes) =
                    (bench.show.presentations().to_vec(), bench.state.stage_layouts.clone(), bench.themes.clone());
                let plan = planned(&bench, &words);
                assert_eq!(seen(&bench), before, "{words:?}: a plan changes nothing");
                let (predicted, data, said) = (plan.changed(), plan.data(), plan.words());
                assert!(said.contains(": ") && !said.contains('{'), "{words:?}: {said}");
                assert_eq!(data["does"], *verb, "{words:?}");
                let reply = apply_on(&mut bench, plan).unwrap_or_else(|why| panic!("{words:?}: {why:?}"));
                assert_ne!(seen(&bench), before, "{words:?}: carried out");
                assert_eq!(bench.state.removed.len(), usize::from(target[0] != "slide"), "{words:?}: one step");
                // What `control()` then names: the reply's own, then what else changed.
                let mut real = reply.data["changed"].as_array().cloned().unwrap_or_default();
                real.extend(crate::control::revs::songs_compared(
                    &songs,
                    &[],
                    bench.show.presentations(),
                    &[],
                    |_| true,
                    |song| crate::control::song_rev(song),
                ));
                real.extend(layouts_changed(&layouts, &bench.state.stage_layouts));
                real.extend(themes_changed(&themes, &bench.themes));
                let makes = ["add", "duplicate"].contains(verb);
                for (k, thing) in real.iter_mut().enumerate().filter(|_| makes) {
                    thing.as_object_mut().expect("a thing").remove(if k == 0 { "id" } else { "rev" });
                }
                assert_eq!(predicted, real, "{words:?}");
                assert_eq!(data["object"]["name"], reply.data["object"]["name"], "{words:?}");
                assert_eq!(data["object"].get("id").is_none(), makes, "{words:?}");
            }
        }
        // A web page box's address, once there is one; and builds, on slides and props only.
        for target in &TARGETS[..2] {
            let mut bench = a_bench();
            let web = typed("add", target, &["web", "example.org"]);
            let plan = planned(&bench, &web);
            apply_on(&mut bench, plan).expect("a web page box");
            for (verb, rest) in
                [("set", &["Web page", "url=example.com"][..]), ("build", &["Bar", "in", "fly", "side=left"])]
            {
                let words = typed(verb, target, rest);
                tried.insert(resolved(&words).spec.id);
                let plan = planned(&bench, &words);
                let predicted = plan.changed();
                let reply = apply_on(&mut bench, plan).expect("carried out");
                assert_eq!(predicted[0], reply.data["changed"][0], "{words:?}");
            }
        }
        assert_eq!(area_on_plan("object."), tried, "each row on plan is tried here");
    }

    /// A change that is so already does nothing, names nothing, and is no step for Undo.
    #[test]
    fn a_change_that_is_so_already_names_nothing() {
        for target in TARGETS {
            for (verb, rest) in [("lock", ["Bar", "off"]), ("hide", ["Bar", "off"]), ("rename", ["Bar", "Bar"])] {
                let words = typed(verb, target, &rest);
                let mut bench = a_bench();
                let before = seen(&bench);
                let plan = planned(&bench, &words);
                assert_eq!((plan.changed(), &plan.data()["on_screen"]), (Vec::new(), &Value::Null), "{words:?}");
                assert!(plan.words().ends_with("nothing changes."), "{}", plan.words());
                let reply = apply_on(&mut bench, plan).expect("said");
                assert!(reply.text.ends_with("Bar is already so; nothing changed."), "{}", reply.text);
                assert_eq!(seen(&bench), before, "{words:?}");
            }
        }
    }

    /// A plan whose target, theme or timers changed since is refused, and changes nothing.
    #[test]
    fn an_object_plan_whose_things_moved_is_refused() {
        let slide: &[&str] = &["object", "hide", "slide", "River", "1", "Bar"];
        let prop: &[&str] = &["object", "hide", "prop", "Welcome", "Bar"];
        let template: &[&str] = &["object", "hide", "template", "Evening", "Lyrics", "Bar"];
        let stage: &[&str] = &["object", "hide", "stage", "Band", "Bar"];
        let linked: &[&str] = &["object", "add", "prop", "Welcome", "linked", "Timer: Countdown"];
        #[allow(clippy::type_complexity)]
        let cases: &[(&[&str], fn(&mut Bench), &str)] = &[
            (
                slide,
                |bench| {
                    bench.show.replace_presentation(RIVER, Arc::new(sp_model::parse_song_text("River", "x")));
                },
                "song",
            ),
            (slide, |bench| bench.state.removed_songs.push(RIVER), "song"),
            (slide, |bench| bench.themes[0].name.push('!'), "theme"),
            (prop, |bench| bench.state.props[0].slide.objects.clear(), "prop"),
            (prop, |bench| bench.state.props.clear(), "prop"),
            (template, |bench| bench.themes[1].templates[0].objects.clear(), "theme"),
            // Another layout at its place.
            (stage, |bench| bench.state.stage_layouts.rotate_left(1), "layout"),
            (linked, |bench| bench.state.timers.clear(), "timer"),
        ];
        for (words, change, part) in cases {
            let mut bench = a_bench();
            let plan = planned(&bench, words);
            change(&mut bench);
            let before = seen(&bench);
            let Refusal(reply) = apply_on(&mut bench, plan).expect_err("moved");
            assert_eq!(reply.data["moved"], json!([part]), "{words:?}: {}", reply.text);
            assert_eq!(seen(&bench), before, "{words:?}: nothing done");
        }
    }

    /// A song whose file changed outside the app is read again before the change is made, and the
    /// change is made to what was read, as finding it by its name always did.
    #[test]
    fn a_song_read_again_is_changed_as_it_now_is() {
        let mut bench = a_bench();
        let mut newer = (*bench.show.presentations()[RIVER]).clone();
        newer.title = "River Song".to_owned();
        newer.groups[0].slides[0].objects.insert(0, Object::shape(sp_model::Shape::Ellipse));
        bench.outside = Some(newer.clone());
        let plan = planned(&bench, &["object", "set", "slide", "River", "1", "Bar", "x=5"]);
        let reply = apply_on(&mut bench, plan).expect("carried out");
        assert!(reply.text.starts_with("River Song, slide 1: Bar "), "{}", reply.text);
        let now = &bench.show.presentations()[RIVER];
        let slide = &now.groups[0].slides[0];
        assert_eq!((now.title.as_str(), slide.objects.len()), ("River Song", newer.groups[0].slides[0].objects.len()));
        assert_eq!(slide.objects.last().and_then(|bar| bar.frame).map(|frame| frame.x), Some(5.0));
        // What it names is no longer there: refused, as it always was, once the song is read again.
        bench.outside = Some(sp_model::parse_song_text("River", "[Verse 1]\nOne"));
        let plan = planned(&bench, &["object", "delete", "slide", "River Song", "1", "Bar"]);
        let Refusal(reply) = apply_on(&mut bench, plan).expect_err("no Bar now");
        assert!(reply.text.contains("has no object called Bar"), "{}", reply.text);
    }

    /// What the screens do with a change to what is on them.
    #[test]
    fn an_object_plan_says_what_the_screens_do() {
        let mut bench = a_bench();
        bench.show.apply(Command::GoTo(SlideRef { presentation: RIVER, slide: 0 }));
        let shown = bench.state.props[0].clone();
        bench.state.props_live.push((shown, std::time::Instant::now()));
        let on_screen = |bench: &Bench, target: &[&str]| {
            planned(bench, &typed("add", target, &["text"])).data()["on_screen"].clone()
        };
        for target in &TARGETS[..3] {
            assert_eq!(on_screen(&bench, target), "when_shown", "{target:?}");
        }
        bench.state.live_edit = true;
        assert_eq!(on_screen(&bench, TARGETS[0]), "now");
        assert!(on_screen(&bench, &["slide", "River", "2"]).is_null());
        // Of the stage screens set to the layout, only those that are on show it.
        let layout = bench.state.stage_layouts.last().map(|layout| layout.id);
        let output = crate::screens::Output::Ndi("A stage".to_owned());
        bench.state.screens = ["Platform", "Foyer"]
            .map(|name| crate::screens::Screen {
                kind: crate::screens::Kind::Stage,
                stage_layout: layout,
                ..crate::screens::Screen::new(name.to_owned(), output.clone())
            })
            .into();
        bench.state.screens[1].on = false;
        let plan = planned(&bench, &typed("add", TARGETS[3], &["text"]));
        assert_eq!(plan.data()["on_screen"], "now");
        assert!(plan.words().ends_with("The stage screens that show it: Platform."), "{}", plan.words());
        bench.state.screens[0].on = false;
        let plan = planned(&bench, &typed("add", TARGETS[3], &["text"]));
        assert!(plan.data()["on_screen"].is_null() && !plan.words().contains("stage screens"), "{}", plan.words());
    }

    /// Numbers no object takes are refused by the plan, with nothing changed: not a number,
    /// endless, or so large that a slide could never be drawn with it.
    #[test]
    fn numbers_no_object_takes_are_refused() {
        let bench = a_bench();
        let before = seen(&bench);
        for target in TARGETS {
            for key in ["x", "y", "w", "h", "rotation", "opacity", "stroke", "corners", "box_shadow_blur"] {
                for value in ["nan", "NaN", "inf", "-inf", "1e39", "1e300", "-1e39", "100001"] {
                    let setting = format!("{key}={value}");
                    for (verb, rest) in [("set", ["Bar", &setting]), ("add", ["shape", &setting])] {
                        let words = typed(verb, target, &rest);
                        assert!(plan_on(&bench, &resolved(&words)).is_err(), "{words:?}: no such number");
                    }
                }
            }
            let words = typed("order", target, &["Bar", "18446744073709551616"]);
            assert!(plan_on(&bench, &resolved(&words)).is_err());
        }
        assert_eq!(seen(&bench), before);
    }

    /// An address on a picture is refused as it always was, and no picture is read for it.
    #[test]
    fn a_picture_has_no_address() {
        let mut bench = a_bench();
        bench.show.add_media(MediaItem::new("Sunrise.png".to_owned(), "/nowhere/Sunrise.png".into()));
        let words = ["object", "add", "prop", "Welcome", "media", "Sunrise.png", "url=example.org"];
        let refused = plan_on(&bench, &resolved(&words)).expect_err("no address");
        assert_eq!(refused, "url isn't a setting of a media object. See: sp object keys");
        assert!(resolved(&words[..6]).spec.run.is_none(), "a picture itself isn't on plan");
    }

    /// The box being typed in, or only picked, in the editor open on a slide, a prop, a template
    /// or a stage layout is not deleted by a command: refused before anything is changed, in the
    /// plan, and when typing began after the plan was made. Another object there goes.
    #[test]
    fn a_box_being_edited_at_the_computer_is_not_deleted_by_a_command() {
        let last = |bench: &Bench| bench.state.stage_layouts.len() - 1;
        for target in TARGETS {
            let mut bench = a_bench();
            let note = Object {
                name: "Note".to_owned(),
                role: None,
                ..Object::text(sp_model::Role::primary(), "Words being typed")
            };
            let (stage, theme) = (last(&bench), bench.themes[1].clone());
            let draft = match target[0] {
                "slide" => {
                    let mut river = (*bench.show.presentations()[RIVER]).clone();
                    river.groups[0].slides[0].objects.push(note.clone());
                    bench.show.replace_presentation(RIVER, Arc::new(river));
                    EditDraft::of(&bench.show, SlideRef { presentation: RIVER, slide: 0 })
                }
                "prop" => {
                    bench.state.props[0].slide.objects.push(note.clone());
                    crate::studio::prop_draft(&bench.state, 0)
                }
                "template" => {
                    bench.themes[1].templates[0].objects.push(note.clone());
                    let theme = Theme { templates: bench.themes[1].templates.clone(), ..theme };
                    let draft = EditDraft::of_template(&theme.templates[0], 0);
                    bench.state.theme_edit = Some(crate::home::ThemeEdit::of(1, theme));
                    Some(draft)
                }
                _ => {
                    bench.state.stage_layouts[stage].objects.push(note.clone());
                    crate::stage_editor::draft(&bench.state, stage)
                }
            };
            let mut draft = draft.expect("open");
            assert!(draft.slide.objects.iter().any(|object| object.id == note.id), "{target:?}");
            let words = typed("delete", target, &["Note"]);
            let early = planned(&bench, &words);
            draft.selected = Some(note.id);
            draft.typing = Some(note.id);
            bench.state.editing = Some(draft);
            let before = seen(&bench);
            let refusal = |refused: &str| {
                refused.ends_with(
                    "Note is being edited at the computer, so nothing was changed. Close it there, then try again.",
                )
            };
            let why = plan_on(&bench, &resolved(&words)).expect_err("being typed in");
            assert!(refusal(&why), "{target:?}: {why}");
            let Refusal(refused) = apply_on(&mut bench, early).expect_err("being typed in");
            assert!(refusal(&refused.text), "{target:?}: {}", refused.text);
            assert_eq!(refused.code.as_deref(), Some("editing_at_computer"), "{target:?}");
            assert_eq!(seen(&bench), before, "{target:?}: nothing changed");
            let open = bench.state.editing.as_mut().expect("still open");
            assert_eq!(open.typing.take(), Some(note.id), "{target:?}: still typing");
            // Only picked now: refused too. The bar beside it isn't, and goes.
            assert!(plan_on(&bench, &resolved(&words)).is_err_and(|why| refusal(&why)), "{target:?}: picked");
            let bar = planned(&bench, &typed("delete", target, &["Bar"]));
            assert!(apply_on(&mut bench, bar).is_ok(), "{target:?}");
        }
    }

    /// A command that changes the prop or stage layout open in the editor leaves the operator
    /// typing there, with the selection where it was.
    #[test]
    fn an_editor_open_on_the_target_goes_on_typing() {
        for target in [TARGETS[1], TARGETS[3]] {
            let mut bench = a_bench();
            let last = bench.state.stage_layouts.len() - 1;
            let words = Object::text(sp_model::Role::primary(), "Words being typed");
            let mut draft = if target[0] == "prop" {
                bench.state.props[0].slide.objects.push(words.clone());
                crate::studio::prop_draft(&bench.state, 0)
            } else {
                bench.state.stage_layouts[last].objects.push(words.clone());
                crate::stage_editor::draft(&bench.state, last)
            }
            .expect("open");
            assert!(draft.slide.objects.iter().any(|object| object.id == words.id));
            draft.typing = Some(words.id);
            draft.typing_range = Some((2, 5));
            bench.state.editing = Some(draft);
            let plan = planned(&bench, &typed("hide", target, &["Bar"]));
            apply_on(&mut bench, plan).expect("carried out");
            let now = bench.state.editing.as_ref().expect("still open");
            assert_eq!((now.typing, now.typing_range), (Some(words.id), Some((2, 5))), "{target:?}");
            assert!(now.slide.objects.iter().any(|object| object.name == "Bar" && object.hidden), "{target:?}");
        }
    }
}
