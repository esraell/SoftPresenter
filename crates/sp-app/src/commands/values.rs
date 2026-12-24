//! The live value rows on plan and apply (`commands::perform`): the values themselves (`value
//! add|edit|set|set-many|clear|next|prev|current|remove`), the sources that set them (`source
//! add|edit|remove|pause|resume`), the outputs that send what is on screen (`output add|set|
//! remove|pause|resume`), and what the values change on an object of a prop or a theme's template
//! (`prop link`, `theme link`; `slide link` is a slide row: `commands::slides`).
//!
//! `value set|next|prev` are sent many times a second by a key or a program, so their plans take
//! no more than the change itself: the value they name is looked up and worked out once
//! (`LiveValues::work_out`), and carrying the plan out puts just that in place. What a value holds
//! changes by itself, as a source sends the next total or a list moves on by its timer, and that
//! refuses nothing: a plan keeps what was asked, and carrying it out works it out again from what
//! the values hold then ([`Setting::put`]). Only a value given other settings, renamed or removed
//! meanwhile refuses a plan to change its settings or remove it.
//!
//! A source or an output is planned from its words and what is kept, and touches nothing
//! outside: no address is asked, no host looked up, no file or folder looked at, no secret made.
//! Nothing a plan says holds where one reads from or sends to, or a header: those can hold a
//! key, and whoever plans it may be a page or an assistant. Who asks is told as the real call
//! tells it ([`asked`]), so each is refused what it would be refused.

use serde_json::{Value, json};
use sp_model::values::LiveValue;
use sp_model::{Object, Slide, Theme, Uuid};

use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use crate::control::Reply;
use crate::control::revs::{Kind, Reader, entry, rev_of};
use crate::i18n::{tf, tn};
use crate::live_values::{self, Entry, LiveValues, WorkedOut};
use crate::outputs::Asked;
use crate::remote::policy::{AtComputer, Via};
use crate::removed::Removed;
use crate::slide_cli::{LINK_WORDS, Link, follows, link_words, object_name};

/// The rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a row changes, all of it found.
#[derive(Clone)]
pub enum Planned {
    Value(ValuePlan),
    Source(crate::sources::Planned),
    Output(crate::outputs::Planned),
    Prop(Box<PropLink>),
    Theme(Box<ThemeLink>),
}

impl std::fmt::Debug for Planned {
    /// Its words alone: what a value would hold, or where a source reads, is for no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Planned({})", self.words())
    }
}

/// A `value` command's change.
#[derive(Clone)]
pub struct ValuePlan {
    /// The value it names, or the part of one, as typed (a new name for `value edit … name=`).
    name: String,
    change: ValueChange,
}

#[derive(Clone)]
enum ValueChange {
    Add(Box<Entry>),
    /// The settings typed, put on the value as it is then; its definition as found, and as it
    /// would be.
    Edit {
        was: Box<LiveValue>,
        now: Box<LiveValue>,
        settings: Vec<String>,
    },
    Remove {
        was: Box<LiveValue>,
    },
    Set(Setting),
    SetMany(Setting),
    Clear(Setting),
    /// `next` and `prev` (`by`): the item then current (from 1), of how many, as planned.
    Step {
        by: isize,
        item: usize,
        count: usize,
    },
    /// `current`: set as a part of the value is; the item and how many, as planned.
    Current {
        set: Setting,
        item: usize,
        count: usize,
    },
}

/// What values are asked to hold, and what that comes to for what they hold now.
#[derive(Clone)]
struct Setting {
    asked: Vec<(String, Value)>,
    out: WorkedOut,
    /// Which change the values were at when it was worked out (`LiveValues::at_change`).
    against: u64,
}

/// What a [`Setting`] came to: the paths that changed, and for a list the item now current (from
/// 1) and how many there are.
type Done = (Vec<String>, Option<(usize, usize)>);

impl Setting {
    fn of(store: &LiveValues, asked: Vec<(String, Value)>) -> Result<Setting, String> {
        Ok(Setting { out: store.work_out(&asked)?, asked, against: store.at_change() })
    }

    /// Sets what was asked: as worked out, or, when a value changed since (a source sent another
    /// total), worked out again from what they hold now. What came of it, or why it can't be set.
    fn put(self, store: &mut LiveValues, now: u64) -> Result<Done, String> {
        let out = if store.at_change() == self.against { self.out } else { store.work_out(&self.asked)? };
        let position = out.position();
        Ok((store.put(out, now), position))
    }
}

/// `prop link`: a prop's slide as it was found, and as it would be.
#[derive(Clone)]
pub struct PropLink {
    at: usize,
    id: Uuid,
    name: String,
    was: Slide,
    now: Slide,
    object: String,
    links: Vec<String>,
}

/// `theme link`: a template's own object as it was found, and as it would be.
#[derive(Clone)]
pub struct ThemeLink {
    /// The theme, its template and the template's object, each by its place, and the first two by
    /// their ids and names.
    at: (usize, usize, usize),
    ids: (Uuid, Uuid),
    names: (String, String),
    was: Object,
    now: Object,
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        match self {
            Planned::Value(planned) => planned.words(),
            Planned::Source(planned) => planned.words(),
            Planned::Output(planned) => planned.words(),
            Planned::Prop(link) => {
                let named = [("prop", link.name.as_str()), ("object", link.object.as_str())];
                if link.links.is_empty() {
                    return tf(
                        "control.plan.link.prop_none",
                        "{object} on the prop {prop} follows no live values.",
                        &named,
                    );
                }
                let links = link.links.join(", ");
                tf(
                    "control.plan.link.prop",
                    "{object} on the prop {prop} follows {links}.",
                    &[named[0], named[1], ("links", &links)],
                )
            }
            Planned::Theme(link) => {
                let (object, links) = (object_name(&link.now), link_words(&link.now));
                let named = [
                    ("theme", link.names.0.as_str()),
                    ("template", link.names.1.as_str()),
                    ("object", object.as_str()),
                ];
                if links.is_empty() {
                    return tf(
                        "control.plan.link.theme_none",
                        "{object} on the template {template} of {theme} follows no live values.",
                        &named,
                    );
                }
                let links = links.join(", ");
                tf(
                    "control.plan.link.theme",
                    "{object} on the template {template} of {theme} follows {links}.",
                    &[named[0], named[1], named[2], ("links", &links)],
                )
            }
        }
    }

    /// The same for a program: what it acts on, by name, and details of the change.
    pub fn data(&self) -> Value {
        match self {
            Planned::Value(planned) => planned.data(),
            Planned::Source(planned) => planned.data(),
            Planned::Output(planned) => planned.data(),
            Planned::Prop(link) => {
                json!({"prop": link.name, "object": link.object, "links": link.links})
            }
            Planned::Theme(link) => json!({
                "theme": link.names.0, "template": link.names.1,
                "object": object_name(&link.now), "links": link_words(&link.now),
            }),
        }
    }

    /// What the real call's reply names in `data.changed`: for `theme link`, the theme, with the
    /// revision it would have; for `value set-many`, the paths that would change (`[]` when none,
    /// as there); for the rest, nothing.
    pub(crate) fn changed(&self, app: &crate::App) -> Vec<Value> {
        match self {
            Planned::Value(ValuePlan { change: ValueChange::SetMany(set), .. }) => {
                set.out.changed.iter().map(|path| json!(path)).collect()
            }
            Planned::Theme(link) if link.now != link.was => {
                let (at, template, own) = link.at;
                let Some(mut after) = app.themes.get(at).cloned() else { return Vec::new() };
                let kept = after.templates.get_mut(template).and_then(|template| template.objects.get_mut(own));
                let Some(object) = kept else { return Vec::new() };
                *object = link.now.clone();
                vec![entry(Kind::Theme, &after.id.to_string(), &after.name, Some(rev_of(&after)))]
            }
            _ => Vec::new(),
        }
    }
}

impl ValuePlan {
    fn words(&self) -> String {
        let name: &[(&str, &str)] = &[("name", &self.name)];
        let item = |item: usize, count: usize| {
            tf(
                "control.plan.value.item",
                "Show item {item} of {count} of {name}.",
                &[("item", &item.to_string()), ("count", &count.to_string()), ("name", &self.name)],
            )
        };
        match &self.change {
            ValueChange::Add(_) => tf("control.plan.value.add", "Add the live value {name}.", name),
            ValueChange::Edit { .. } => {
                tf("control.plan.value.edit", "Change the settings of the live value {name}.", name)
            }
            ValueChange::Remove { .. } => tf("control.plan.value.remove", "Remove the live value {name}.", name),
            ValueChange::Set(_) => tf("control.plan.value.set", "Set {name}.", name),
            ValueChange::SetMany(set) => tn(
                "control.plan.value.set_many",
                set.out.changed.len() as u64,
                "Set live values: {n} changes.",
                "Set live values: {n} change.",
                &[],
            ),
            ValueChange::Clear(_) => tf("control.plan.value.clear", "Empty {name}.", name),
            ValueChange::Step { item: at, count, .. } | ValueChange::Current { item: at, count, .. } => {
                item(*at, *count)
            }
        }
    }

    fn data(&self) -> Value {
        match &self.change {
            ValueChange::Add(entry) => json!({"value": self.name, "kind": entry.definition.kind}),
            ValueChange::Edit { now, .. } => json!({"value": self.name, "kind": now.kind}),
            ValueChange::SetMany(_) => json!({}),
            ValueChange::Step { item, count, .. } | ValueChange::Current { item, count, .. } => {
                json!({"value": self.name, "current": item, "count": count})
            }
            ValueChange::Set(_) | ValueChange::Clear(_) | ValueChange::Remove { .. } => json!({"value": self.name}),
        }
    }
}

/// Refused, and nothing done, because `name` isn't as it was found when this was planned:
/// `changed`, saying of what kind (`part`) it is in `data.moved`.
pub(crate) fn moved(name: &str, part: &str) -> Reply {
    Refusal::moved(part, name).0
}

/// Who a plan is made for: whoever a dry run is for, else who the command being carried out came
/// from (`App::asked_by`).
pub(crate) fn asked(app: &crate::App, parsed: &Parsed) -> Asked {
    parsed.dry_for.map_or_else(|| app.asked_by(), asked_by)
}

fn asked_by(reader: Reader) -> Asked {
    match reader {
        Reader::Computer => Asked::Computer,
        // As `App::remote_from` says: the password's page is the admin's, any other a device.
        Reader::Page { via: Via::Password, .. } => Asked::Page,
        Reader::Page { .. } => Asked::Device,
        Reader::Assistant { .. } => Asked::Assistant,
    }
}

const NOT_READY: &str = "The app isn't ready.";

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    let command = parsed.spec.words.first().copied().unwrap_or("value");
    let refused = |text: String| Refusal::of(text, command);
    // The words after the command's first.
    let words = parsed.words.get(1..).unwrap_or_default();
    let after = words.get(1..).unwrap_or_default();
    let step = match command {
        "source" => {
            crate::remote::at_the_computer(asked(app, parsed), AtComputer::Sources).map_err(refused)?;
            let feed = app.live_feed.as_ref().ok_or_else(|| refused(NOT_READY.to_owned()))?;
            Planned::Source(crate::sources::plan(&feed.sources, words).map_err(Refusal)?)
        }
        "output" => {
            let outputs = app.outputs.as_ref().ok_or_else(|| refused(NOT_READY.to_owned()))?;
            Planned::Output(outputs.plan(words, asked(app, parsed)).map_err(Refusal)?)
        }
        "prop" => Planned::Prop(Box::new(prop_link(app, after).map_err(refused)?)),
        "theme" => Planned::Theme(Box::new(theme_link(app, after).map_err(refused)?)),
        _ => {
            // The words are read before the values are looked for, as ever.
            let [_, _, ..] = words else { return Err(refused(live_values::usage())) };
            let running = app.running.as_ref().ok_or_else(|| refused(NOT_READY.to_owned()))?;
            Planned::Value(value(&running.home_state.live_values, words).map_err(refused)?)
        }
    };
    Ok(Plan { id: parsed.spec.id, step: Step::Values(step) })
}

/// `value VERB NAME …` (`words`: from the verb): its change, or its refusal in the order its
/// handler gave them.
fn value(store: &LiveValues, words: &[String]) -> Result<ValuePlan, String> {
    let [verb, name, settings @ ..] = words else { return Err(live_values::usage()) };
    let verb = verb.to_ascii_lowercase();
    let already_named =
        |name: &str| tf("live_values.exists", "A live value already has the name {name}.", &[("name", name)]);
    let mut named = name.clone();
    let change = match verb.as_str() {
        // What a value holds: from the computer, a page, a button or the assistant.
        "set" if !settings.is_empty() => {
            ValueChange::Set(Setting::of(store, store.words_batch(name, &settings.join(" "))?)?)
        }
        "set-many" => ValueChange::SetMany(Setting::of(store, LiveValues::document_batch(&words[1..].join(" "))?)?),
        "clear" if settings.is_empty() => ValueChange::Clear(Setting::of(store, vec![(name.clone(), Value::Null)])?),
        "next" | "prev" if settings.is_empty() => {
            let by = if verb == "next" { 1 } else { -1 };
            let (_, item, count) = store.step_out(name, by)?;
            ValueChange::Step { by, item, count }
        }
        "current" if settings.len() == 1 => {
            let set = Setting::of(store, vec![(format!("{name}.current"), Value::String(settings[0].clone()))])?;
            let (item, count) = set.out.position().unwrap_or_default();
            ValueChange::Current { set, item, count }
        }
        "add" => {
            let mut entry = Entry::new(name.clone());
            live_values::options(&mut entry, settings, false)?;
            if store.find(name).is_some() {
                return Err(already_named(name));
            }
            ValueChange::Add(Box::new(entry))
        }
        _ => {
            let at = store.find(name).ok_or_else(|| live_values::missing(name))?;
            match verb.as_str() {
                "edit" if !settings.is_empty() => {
                    let mut entry = store.entries[at].clone();
                    live_values::options(&mut entry, settings, true)?;
                    named = entry.definition.name.clone();
                    if store.find(&named).is_some_and(|other| at != other) {
                        return Err(already_named(&named));
                    }
                    ValueChange::Edit {
                        was: Box::new(store.entries[at].definition.clone()),
                        now: Box::new(entry.definition),
                        settings: settings.to_vec(),
                    }
                }
                "remove" if settings.is_empty() => {
                    ValueChange::Remove { was: Box::new(store.entries[at].definition.clone()) }
                }
                _ => return Err(live_values::usage()),
            }
        }
    };
    Ok(ValuePlan { name: named, change })
}

/// `prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off
/// [WHAT]` (the words after `link`): what live values change on one of a prop's objects, in the
/// words and the one way `slide link` has (`slide_cli::Link`). PROP and OBJECT are each one word,
/// or quoted; the object is named as `object … prop PROP` names it (`commands::objects::find`: its
/// number, name, role or `#ID`).
fn prop_link(app: &crate::App, words: &[String]) -> Result<PropLink, String> {
    let usage = format!("prop link PROP OBJECT {LINK_WORDS}");
    let [prop, object, what, rest @ ..] = words else { return Err(usage) };
    let link = Link::parse(what, rest, &usage)?;
    let at = app.prop_named(prop)?;
    let found = &app.running.as_ref().ok_or(NOT_READY)?.home_state.props[at];
    let mut now = found.slide.clone();
    let which = super::objects::find(&now.objects, object, "This prop")?;
    let target = &mut now.objects[which];
    link.put_on(target)?;
    let (object, links) = (object_name(target), link_words(target));
    Ok(PropLink { at, id: found.id, name: found.name.clone(), was: found.slide.clone(), now, object, links })
}

/// `theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH |
/// off [WHAT]` (the words after `link`): what live values change on one of a template's layout
/// objects (the shapes, pictures and text the layout puts behind or in front of a slide's words,
/// not the boxes for those words), in the words and the one way `slide link` has
/// (`slide_cli::Link`). Theme, template and object are each one word, or quoted; the object is
/// named as `object … template THEME TEMPLATE` names it (`commands::objects::find`: its number
/// among the boxes for words too, as the editor stacks them, its name, role or `#ID`).
fn theme_link(app: &crate::App, words: &[String]) -> Result<ThemeLink, String> {
    let usage = format!("theme link THEME TEMPLATE OBJECT {LINK_WORDS}");
    let [theme, template, object, what, rest @ ..] = words else { return Err(usage) };
    let link = Link::parse(what, rest, &usage)?;
    let (at, index, draft) = app.template_draft(theme, template)?;
    let (theme, template) = (&app.themes[at], &app.themes[at].templates[index]);
    let (theme_name, template_name) = (&theme.name, &template.name);
    let kept = &template.objects;
    if kept.is_empty() {
        return Err(format!(
            "{theme_name}, {template_name}, has no objects of its own to link (its boxes for words take their words from each slide)."
        ));
    }
    let named = &draft.slide.objects[super::objects::find(&draft.slide.objects, object, "This template")?];
    let Some(own) = kept.iter().position(|kept| kept.id == named.id) else {
        return Err(format!(
            "{theme_name}, {template_name}: {} is a box for a slide's words, which takes its words from each slide; theme link changes the template's own objects (its shapes, pictures and text).",
            object_name(named)
        ));
    };
    let mut now = kept[own].clone();
    link.put_on(&mut now)?;
    Ok(ThemeLink {
        at: (at, index, own),
        ids: (theme.id, template.id),
        names: (theme_name.clone(), template_name.clone()),
        was: kept[own].clone(),
        now,
    })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Values(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't one of the live value rows.", plan.id))));
    };
    let not_ready = || Refusal(Reply::failed(NOT_READY));
    let reply = match planned {
        Planned::Value(planned) => {
            // A source's values that named a value not made yet are set once it is.
            let named = matches!(planned.change, ValueChange::Add(_) | ValueChange::Edit { .. });
            let state = &mut app.running.as_mut().ok_or_else(not_ready)?.home_state;
            let (reply, removed) = set_value(&mut state.live_values, planned, live_values::now_ms());
            if let Some(removed) = removed {
                state.removed.push(removed);
            }
            if named && reply.ok {
                app.take_live_data();
            }
            reply
        }
        Planned::Source(planned) => {
            let sources = &app.live_feed.as_ref().ok_or_else(not_ready)?.sources;
            let reply = crate::sources::carry_out(sources, planned);
            if reply.ok {
                app.saves_due.push(sources.saving());
            }
            reply
        }
        Planned::Output(planned) => {
            let outputs = app.outputs.as_mut().ok_or_else(not_ready)?;
            let reply = outputs.carry_out(planned);
            if reply.ok {
                app.saves_due.push(outputs.saving());
            }
            // An output started or stopped: fed from now, or no longer.
            app.sync_outputs_feed();
            reply
        }
        Planned::Prop(link) => {
            let state = &mut app.running.as_mut().ok_or_else(not_ready)?.home_state;
            link_prop(state, *link)
        }
        Planned::Theme(link) => {
            let at = link.at.0;
            let reply = link_theme(&mut app.themes, *link);
            // Every slide drawn with the template shows it, and it is saved as `theme box`'s
            // changes are.
            if reply.ok {
                app.theme_saved_and_shown(at);
            }
            reply
        }
    };
    if reply.ok { Ok(reply) } else { Err(Refusal(reply)) }
}

/// Makes a `value` command's change, and what it took out, for undo to put back. A value whose
/// settings changed since its own were to be, or that is gone, refuses it (`changed`); what a
/// value holds is read as it is now, so another total sent meanwhile refuses nothing.
fn set_value(store: &mut LiveValues, planned: ValuePlan, now: u64) -> (Reply, Option<Removed>) {
    match value_set(store, planned, now) {
        Ok(done) => done,
        Err(text) => (crate::control::refusal_of(text, "value"), None),
    }
}

fn value_set(store: &mut LiveValues, planned: ValuePlan, now: u64) -> Result<(Reply, Option<Removed>), String> {
    let ValuePlan { name, change } = planned;
    let named: &[(&str, &str)] = &[("name", &name)];
    let path: &[(&str, &str)] = &[("path", &name)];
    let at_item = |at: usize, count: usize| {
        let said = tf(
            "live_values.moved",
            "Showing item {at} of {count}.",
            &[("at", &at.to_string()), ("count", &count.to_string())],
        );
        Reply::with(said, json!({ "current": at, "count": count }))
    };
    // The value with these settings still, by its place now.
    let found = |store: &LiveValues, was: &LiveValue| store.entries.iter().position(|entry| entry.definition == *was);
    let reply = match change {
        ValueChange::Set(set) => {
            set.put(store, now)?;
            Reply::done(tf("live_values.set", "Set {path}.", path))
        }
        ValueChange::SetMany(set) => {
            let (changed, _) = set.put(store, now)?;
            let count = changed.len().to_string();
            let said = tf("live_values.set_many", "Set live values: {count} changed.", &[("count", &count)]);
            Reply::with(said, json!({ "changed": changed }))
        }
        ValueChange::Clear(set) => {
            set.put(store, now)?;
            Reply::done(tf("live_values.cleared", "Cleared {path}.", path))
        }
        ValueChange::Step { by, .. } => {
            let (at, item, count) = store.step_out(&name, by)?;
            store.move_to(at, item, now);
            at_item(item, count)
        }
        ValueChange::Current { set, .. } => {
            let (_, position) = set.put(store, now)?;
            let (item, count) = position.unwrap_or_default();
            at_item(item, count)
        }
        ValueChange::Add(entry) => {
            if store.find(&name).is_some() {
                return Ok((moved(&name, "value"), None));
            }
            store.entries.push(*entry);
            store.changed();
            Reply::done(tf("live_values.added", "Added the live value {name}.", named))
        }
        ValueChange::Edit { was, settings, .. } => {
            let Some(at) = found(store, &was) else { return Ok((moved(&was.name, "value"), None)) };
            if store.find(&name).is_some_and(|other| other != at) {
                return Ok((moved(&name, "value"), None));
            }
            let mut entry = store.entries[at].clone();
            live_values::options(&mut entry, &settings, true)?;
            if store.entries[at] != entry {
                store.entries[at] = entry;
                store.changed();
            }
            Reply::done(tf("live_values.edited", "Updated the live value {name}.", named))
        }
        ValueChange::Remove { was } => {
            let Some(at) = found(store, &was) else { return Ok((moved(&was.name, "value"), None)) };
            let entry = store.entries.remove(at);
            store.changed();
            let said = tf("live_values.removed", "Removed the live value {name}.", named);
            return Ok((Reply::done(said), Some(Removed::LiveValue { at, entry })));
        }
    };
    Ok((reply, None))
}

/// Whether a thing is still as a plan found it, one with a number that isn't one (NaN) too
/// (`props::as_found`).
fn same<T: PartialEq + std::fmt::Debug>(now: &T, found: &T) -> bool {
    super::props::as_found(std::slice::from_ref(now), std::slice::from_ref(found))
}

/// Puts a prop's slide as planned: saved, and can be undone; a prop on screen shows it at once.
fn link_prop(state: &mut crate::home::HomeState, link: PropLink) -> Reply {
    let PropLink { at, id, name, was, now, object, links } = link;
    if !state.props.get(at).is_some_and(|prop| prop.id == id && prop.name == name && same(&prop.slide, &was)) {
        return moved(&name, "prop");
    }
    if now != was {
        let (was, after) = (Box::new(was), Box::new(now.clone()));
        state.removed.push(Removed::PropLinks { prop: id, name: name.clone(), was, now: after });
        state.redesign_prop(at, now, true);
    }
    Reply::done(format!("{name}: {}", follows(&object, &links)))
}

/// Puts a template's object as planned.
fn link_theme(themes: &mut [Theme], link: ThemeLink) -> Reply {
    let (at, index, own) = link.at;
    let found = themes.get_mut(at).filter(|theme| theme.id == link.ids.0);
    let template = found.and_then(|theme| theme.templates.get_mut(index)).filter(|found| found.id == link.ids.1);
    let object =
        template.and_then(|template| template.objects.get_mut(own)).filter(|object| same(&**object, &link.was));
    let Some(object) = object else { return moved(&link.names.0, "theme") };
    let said = follows(&object_name(&link.now), &link_words(&link.now));
    *object = link.now;
    Reply::done(format!("{}, {}: {said}", link.names.0, link.names.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::HomeState;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// The change of `value …` with these words after `value`.
    fn planned(store: &LiveValues, line: &str) -> ValuePlan {
        value(store, &words(line)).unwrap_or_else(|text| panic!("{line}: {text}"))
    }

    /// A list, a record and a text, each with what it holds.
    fn a_store() -> LiveValues {
        let mut store = LiveValues::default();
        for line in [
            "add needs kind=list",
            "add fund kind=record",
            "add speaker",
            r#"set needs [{"text":"One"},{"text":"Two"},{"text":"Three"}]"#,
            r#"set fund {"raised":10}"#,
            "set speaker Ann",
        ] {
            let plan = planned(&store, line);
            assert!(set_value(&mut store, plan, 1).0.ok, "{line}");
        }
        store
    }

    /// Everything kept of the values, and which change they are at.
    fn kept(store: &LiveValues) -> (Vec<Entry>, u64) {
        (store.entries.clone(), store.at_change())
    }

    /// Each `value` command that changes something.
    const EACH: &[&str] = &[
        "add timed kind=number",
        "edit speaker name=preacher",
        "remove fund",
        "set speaker Bo Lee",
        "set-many {\"speaker\":\"Cy\",\"fund.raised\":10}",
        "clear needs",
        "next needs",
        "prev needs",
        "current needs 3",
    ];

    #[test]
    fn a_values_plan_changes_nothing_and_carried_out_changes_what_it_said() {
        for line in EACH {
            let mut store = a_store();
            let before = kept(&store);
            let plan = planned(&store, line);
            assert!(!plan.words().is_empty() && plan.data().is_object());
            assert_eq!(kept(&store), before, "{line}: planning it changed the values");
            let (reply, _) = set_value(&mut store, plan, 2);
            assert!(reply.ok, "{line}: {}", reply.text);
            assert_ne!(kept(&store), before, "{line}: nothing done");
        }
        // What the plan names is what the reply does.
        let mut store = a_store();
        let plan = planned(&store, EACH[4]);
        let ValueChange::SetMany(set) = &plan.change else { panic!("set-many") };
        assert_eq!(set.out.changed, ["speaker"], "fund.raised holds 10 already");
        assert_eq!(set_value(&mut store, plan, 2).0.data["changed"], json!(["speaker"]));
        // One removed can be put back.
        let plan = planned(&store, "remove fund");
        let (_, removed) = set_value(&mut store, plan, 3);
        assert!(matches!(removed, Some(Removed::LiveValue { at: 1, entry }) if entry.definition.name == "fund"));
    }

    /// A source sends the next total, and a list, between a plan and its being carried out: no
    /// change is refused for it, and each is made to what the values hold by then.
    #[test]
    fn a_source_changing_a_value_between_refuses_nothing() {
        let sent = |store: &mut LiveValues| {
            let batch = [
                ("needs".to_owned(), json!([{"text": "One"}, {"text": "Two"}, {"text": "Three"}, {"text": "Four"}])),
                ("needs.current".to_owned(), json!(3)),
                ("fund.raised".to_owned(), json!(20)),
                ("speaker".to_owned(), json!("Dee")),
            ];
            assert_eq!(store.set_many(&batch, 2).map(|changed| changed.is_empty()), Ok(false));
        };
        for line in EACH {
            let mut store = a_store();
            let plan = planned(&store, line);
            sent(&mut store);
            let mut straight = a_store();
            sent(&mut straight);
            let (reply, _) = set_value(&mut store, plan, 3);
            assert!(reply.ok, "{line}: {}", reply.text);
            // As the command sent only now: nothing of what was found before is put back.
            let plan = planned(&straight, line);
            let (now, _) = set_value(&mut straight, plan, 3);
            assert_eq!((reply.text, reply.data), (now.text, now.data), "{line}");
            // Each made on its own, so all but their ids.
            let held = |store: &LiveValues| {
                let named =
                    |entry: &Entry| (entry.definition.name.clone(), entry.definition.kind, entry.reading.clone());
                store.entries.iter().map(named).collect::<Vec<_>>()
            };
            assert_eq!(held(&store), held(&straight), "{line}");
        }
        // Next goes on from the item the source left it at.
        let mut store = a_store();
        let plan = planned(&store, "next needs");
        sent(&mut store);
        assert_eq!(set_value(&mut store, plan, 3).0.data, json!({"current": 4, "count": 4}));
        // The list emptied: refused as `value next` is.
        let mut store = a_store();
        let plan = planned(&store, "next needs");
        assert!(store.set_many(&[("needs".to_owned(), json!([]))], 2).is_ok());
        assert_eq!(set_value(&mut store, plan, 3).0.text, value(&store, &words("next needs")).err().expect("empty"));
    }

    /// A value given other settings, renamed or removed since is another thing: its settings
    /// aren't changed over those, nor the value removed.
    #[test]
    fn a_plan_for_a_values_settings_is_refused_once_they_have_changed() {
        for (line, between) in [
            ("add timed kind=number", "add timed"),
            ("edit speaker prefix=x", "edit speaker suffix=y"),
            ("edit speaker name=preacher", "add preacher"),
            ("edit fund prefix=x", "remove fund"),
            ("remove fund", "edit fund name=total"),
        ] {
            let mut store = a_store();
            let stale = planned(&store, line);
            let plan = planned(&store, between);
            assert!(set_value(&mut store, plan, 2).0.ok, "{between}");
            let before = kept(&store);
            let (reply, removed) = set_value(&mut store, stale, 3);
            assert_eq!((reply.ok, reply.code.as_deref()), (false, Some("changed")), "{line}: {}", reply.text);
            assert_eq!(reply.data["moved"], json!(["value"]));
            assert!(removed.is_none() && kept(&store) == before, "{line}: nothing done");
        }
    }

    /// The words of a plan name the value, and never what it would hold: a plan may be read by
    /// more people than the value is.
    #[test]
    fn a_values_plan_says_nothing_of_what_it_holds() {
        let store = a_store();
        for line in ["set speaker hidden-1234", "set-many {\"speaker\":\"hidden-1234\"}"] {
            let plan = Planned::Value(planned(&store, line));
            let said = format!("{} {} {plan:?}", plan.words(), plan.data());
            assert!(!said.contains("hidden"), "{said}");
        }
    }

    fn a_shape() -> Object {
        let mut slide = crate::props::Prop::new("Ticker".to_owned()).slide;
        slide.objects.remove(0)
    }

    #[test]
    fn a_props_link_is_put_as_planned_and_refused_once_the_prop_has_changed() {
        let props = vec![crate::props::Prop::new("Ticker".to_owned())];
        let mut state = HomeState { props, ..HomeState::default() };
        let found = state.props[0].clone();
        let mut now = found.slide.clone();
        let link = Link::parse("fields", &[], "usage").expect("fields");
        link.put_on(&mut now.objects[0]).expect("linked");
        let plan = PropLink {
            at: 0,
            id: found.id,
            name: found.name.clone(),
            was: found.slide.clone(),
            links: link_words(&now.objects[0]),
            object: object_name(&now.objects[0]),
            now: now.clone(),
        };
        let said = Planned::Prop(Box::new(plan.clone()));
        assert!(said.words().contains("Ticker") && said.data()["prop"] == "Ticker");
        let reply = link_prop(&mut state, plan.clone());
        assert!(reply.ok && state.props[0].slide == now, "{}", reply.text);
        assert_eq!(state.removed.len(), 1, "one step to undo");
        // The same plan again: the prop isn't as it was found.
        let again = link_prop(&mut state, plan);
        assert_eq!((again.code.as_deref(), &again.data["moved"]), (Some("changed"), &json!(["prop"])));
        assert!(state.props[0].slide == now && state.removed.len() == 1, "nothing done");
    }

    #[test]
    fn a_themes_link_is_put_as_planned_and_refused_once_the_template_has_changed() {
        let mut theme = Theme::builtin();
        theme.templates[0].objects = vec![a_shape()];
        let mut now = theme.templates[0].objects[0].clone();
        Link::parse("fields", &[], "usage").expect("fields").put_on(&mut now).expect("linked");
        let plan = ThemeLink {
            at: (0, 0, 0),
            ids: (theme.id, theme.templates[0].id),
            names: (theme.name.clone(), theme.templates[0].name.clone()),
            was: theme.templates[0].objects[0].clone(),
            now: now.clone(),
        };
        let mut themes = vec![theme];
        let reply = link_theme(&mut themes, plan.clone());
        assert!(reply.ok && themes[0].templates[0].objects[0] == now, "{}", reply.text);
        let kept = themes.clone();
        let again = link_theme(&mut themes, plan.clone());
        assert_eq!((again.code.as_deref(), &again.data["moved"]), (Some("changed"), &json!(["theme"])));
        assert_eq!(themes, kept, "nothing done");
        // Another theme in its place.
        themes[0].id = Uuid::new_v4();
        themes[0].templates[0].objects[0] = plan.was.clone();
        assert_eq!(link_theme(&mut themes, plan).code.as_deref(), Some("changed"));
    }

    /// A dry run is refused as its caller would be: the one place that says who a caller is to
    /// the sources and the outputs, against who the real call takes it for (`App::asked_by`: the
    /// password's page is the admin's; a paired program or a button's device is not).
    #[test]
    fn a_dry_runs_caller_is_who_the_real_calls_is() {
        use crate::remote::policy::Role;
        let page = |via| asked_by(Reader::Page { role: Role::Control, via });
        assert_eq!(asked_by(Reader::Computer), Asked::Computer);
        assert_eq!(page(Via::Password), Asked::Page);
        assert_eq!(page(Via::Paired), Asked::Device);
        assert_eq!(page(Via::Deck), Asked::Device);
        let assistant = Reader::Assistant { switches: crate::mcp::Switches::default(), full: true };
        assert_eq!(asked_by(assistant), Asked::Assistant);
    }
}
