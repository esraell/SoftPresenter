//! `object …`: the objects of a song's slide, a prop, a theme's template or a stage layout,
//! listed, read and changed (`commands::objects` names them). A change is made on a draft its
//! editor would make, by the editor's own methods, and put back as the editor puts it: one step
//! for Undo, and on the screens as the editor's changes reach them (a song's slide on screen
//! only with Live Edit on, a prop on screen when it is next shown, a template's change from the
//! next slide while one is on screen, a stage layout's at once).

use std::sync::Arc;

use serde_json::json;
use sp_model::{Object, SlideRect, Theme, Uuid};

use crate::App;
use crate::commands::objects::{self, TARGET_WORDS, Target};
use crate::control::{Reply, find};
use crate::editor::EditDraft;
use crate::removed::{ObjectsOf, Removed};

/// What a reply says when a change to a song's slide on screen is kept off the screens until the
/// slide is next shown, as the Edit view keeps one while Live Edit is off.
pub(crate) const HELD_OFF_SCREENS: &str =
    "It is on screen: the screens show the change when it is next shown (Live Edit is off).";

/// The kinds `object add` makes, as the editors' Add menu has them.
const ADD_WORDS: &str = "text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT";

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

/// Where a target's objects are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// A song's slide: the song's place in the show, and the slide's in the song.
    Slide {
        song: usize,
        slide: usize,
    },
    Prop {
        at: usize,
    },
    Template {
        theme: usize,
        template: usize,
    },
    Stage {
        at: usize,
    },
}

/// A target's objects, as a draft made the way its editor makes one (so the editor's own
/// methods work on it), with what replies call it.
pub(crate) struct Opened {
    pub target: Target,
    pub place: Place,
    pub draft: EditDraft,
    /// The theme the objects that follow one are placed by.
    pub theme: Arc<Theme>,
    /// What replies call it: `Amazing Grace, slide 2`, `the prop Welcome`.
    pub title: String,
}

impl Opened {
    /// Where an object sits: its own box, or the one its theme gives it.
    pub fn place_of(&self, object: &Object) -> SlideRect {
        sp_render::object_frame(&self.draft.slide, object, &self.theme)
    }

    /// The object the words name (`commands::objects::find`).
    pub fn find(&self, typed: &str) -> Result<usize, String> {
        objects::find(&self.draft.slide.objects, typed, self.target.noun())
    }

    /// What the reply's data says it is: its kind, what replies call it, and the number of each
    /// of its places (from 1, as the lists number them).
    pub fn about(&self) -> serde_json::Value {
        let mut about = json!({"kind": self.target.kind(), "name": self.title});
        let numbers = match self.place {
            Place::Slide { song, slide } => json!({"song": song + 1, "slide": slide + 1}),
            Place::Prop { at } => json!({"prop": at + 1}),
            Place::Template { theme, template } => json!({"theme": theme + 1, "template": template + 1}),
            Place::Stage { at } => json!({"layout": at + 1}),
        };
        about["at"] = numbers;
        about
    }
}

/// The ids of a template's boxes for words: they are made afresh each time the template is
/// opened (`ThemeTemplate::as_slide`), so each is given one from the template's id and its role,
/// the same from one command to the next, for `#ID` to name it.
fn steady_box_ids(template: &sp_model::ThemeTemplate, slide: &mut sp_model::Slide) {
    for object in &mut slide.objects {
        let a_box = crate::editor::is_words_box(object) && !template.objects.iter().any(|kept| kept.id == object.id);
        if let (true, Some(role)) = (a_box, object.role.as_ref()) {
            object.id = box_id(template.id, &role.0);
        }
    }
}

/// The id of a template's box for words with this role (see [`steady_box_ids`]).
fn box_id(template: Uuid, role: &str) -> Uuid {
    let mut hash: u128 = 0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c834;
    for byte in role.bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    Uuid::from_u128(template.as_u128() ^ hash)
}

impl App {
    /// `object list|info|keys|add|set|delete|duplicate|order|rename|hide|lock|build|builds …`.
    pub(crate) fn ctl_object(&mut self, args: &[String]) -> Result<Reply, String> {
        let verb = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        if verb == "keys" && args.len() == 2 {
            return Ok(Reply::done(objects::SET_KEYS.trim_end()));
        }
        let usage = match verb.as_str() {
            "list" => format!("object list {TARGET_WORDS}"),
            "info" => format!("object info {TARGET_WORDS} OBJECT"),
            "add" => format!("object add {TARGET_WORDS} {ADD_WORDS} [key=value…]"),
            "set" => format!("object set {TARGET_WORDS} OBJECT key=value…   (sp object keys lists them)"),
            "delete" | "duplicate" => format!("object {verb} {TARGET_WORDS} OBJECT"),
            "order" => format!("object order {TARGET_WORDS} OBJECT front|forward|backward|bottom|N"),
            "rename" => format!("object rename {TARGET_WORDS} OBJECT NAME"),
            "hide" | "lock" => format!("object {verb} {TARGET_WORDS} OBJECT [on|off]"),
            "builds" => format!("object builds {TARGET_WORDS}"),
            "build" => format!("object build {TARGET_WORDS} OBJECT {}", objects::BUILD_WORDS),
            _ => format!(
                "object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds {TARGET_WORDS} …, object keys"
            ),
        };
        let (target, rest) = Target::parse(args.get(2..).unwrap_or_default()).ok_or_else(|| usage.clone())?;
        match (verb.as_str(), rest) {
            ("list", []) => self.objects_list(target),
            ("info", [object]) => self.object_info(target, object),
            ("add", [_, ..]) => {
                objects::builds_allowed(&target, rest)?;
                self.change_objects(target, None, |app, opened| app.add_object(opened, rest))
            }
            ("set", [object, settings @ ..]) if !settings.is_empty() => {
                objects::builds_allowed(&target, settings)?;
                // What a text box shows (its Shows row and the link's rows), then the rest.
                let (links, rest): (Vec<String>, Vec<String>) =
                    settings.iter().cloned().partition(|word| objects::is_link_setting(word));
                self.change_objects(target, Some(object), move |app, opened| {
                    let at = selected(opened)?;
                    let place = opened.place_of(&opened.draft.slide.objects[at]);
                    let object = &mut opened.draft.slide.objects[at];
                    let mut said = Vec::new();
                    if !links.is_empty() {
                        let state = &app.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                        let timers: Vec<(Uuid, String)> = state.timers.iter().map(|t| (t.id, t.name.clone())).collect();
                        let choices = crate::inspector::link_choices(&timers);
                        let link_place = match opened.place {
                            Place::Template { .. } => objects::LinkPlace::Template,
                            Place::Stage { .. } => crate::stage::item_of(object)
                                .map_or(objects::LinkPlace::Box, objects::LinkPlace::StageItem),
                            Place::Slide { .. } | Place::Prop { .. } => objects::LinkPlace::Box,
                        };
                        said.extend(objects::set_link(object, &links, &choices, link_place)?);
                    }
                    if !rest.is_empty() {
                        said.extend(objects::set(object, place, &rest)?);
                    }
                    Ok(said.join(", "))
                })
            }
            ("builds", []) => self.object_builds(target),
            // The Animation tab's two rows: how the object comes on, and how it goes off.
            ("build", [object, build @ ..]) if !build.is_empty() => {
                let settings = objects::build_settings(build).map_err(|_| usage.clone())?;
                objects::builds_allowed(&target, &settings)?;
                self.change_objects(target, Some(object), move |_, opened| {
                    let at = selected(opened)?;
                    let place = opened.place_of(&opened.draft.slide.objects[at]);
                    let said = objects::set(&mut opened.draft.slide.objects[at], place, &settings)?;
                    Ok(said.join(", "))
                })
            }
            ("delete", [object]) => self.change_objects(target, Some(object), |_, opened| {
                opened.draft.delete_selected();
                Ok("deleted".to_owned())
            }),
            ("duplicate", [object]) => self.change_objects(target, Some(object), |_, opened| {
                let copies = opened.draft.copied(&opened.theme);
                opened.draft.paste(&copies);
                Ok("duplicated".to_owned())
            }),
            ("order", [object, to]) => {
                let to = to.to_lowercase();
                self.change_objects(target, Some(object), move |_, opened| order(opened, &to))
            }
            ("rename", [object, name]) if !name.trim().is_empty() => {
                self.change_objects(target, Some(object), |_, opened| {
                    let at = selected(opened)?;
                    let object = &mut opened.draft.slide.objects[at];
                    object.name = crate::editor::typed_object_name(object, name.trim());
                    Ok(format!("renamed {}", name.trim()))
                })
            }
            ("hide" | "lock", [object, on @ ..]) if on.len() <= 1 => {
                let on = match on.first().map(|w| w.to_lowercase()).as_deref() {
                    None | Some("on") => true,
                    Some("off") => false,
                    _ => return Err(usage),
                };
                let hide = verb == "hide";
                self.change_objects(target, Some(object), move |_, opened| {
                    let at = selected(opened)?;
                    if hide {
                        opened.draft.slide.objects[at].hidden = on;
                        Ok((if on { "hidden" } else { "shown" }).to_owned())
                    } else {
                        // Locking is the editor's Lock (it picks nothing after); unlocking one
                        // object is its Objects list's lock, not Unlock All.
                        if on {
                            opened.draft.lock(true);
                        } else {
                            opened.draft.slide.objects[at].locked = false;
                        }
                        Ok((if on { "locked" } else { "unlocked" }).to_owned())
                    }
                })
            }
            _ => Err(usage),
        }
    }

    /// Makes a change to a target's objects (to the one `object` names, picked first, when one
    /// is named) on a draft its editor would make, and puts it back as the editor does.
    fn change_objects(
        &mut self,
        target: Target,
        object: Option<&String>,
        change: impl FnOnce(&mut App, &mut Opened) -> Result<String, String>,
    ) -> Result<Reply, String> {
        let mut opened = self.open_objects(target)?;
        let named = match object {
            Some(typed) => {
                let at = opened.find(typed)?;
                Some((at, opened.draft.slide.objects[at].clone()))
            }
            None => None,
        };
        opened.draft.select_only(named.as_ref().map(|(_, object)| object.id));
        let before = opened.draft.slide.clone();
        let said = change(self, &mut opened)?;
        let about = opened.about();
        if opened.draft.slide == before {
            let what =
                named.as_ref().map_or_else(String::new, |(_, o)| format!(" {}", crate::slide_cli::object_name(o)));
            let mut data = json!({"of": about});
            if let Some((at, object)) = &named {
                data["object"] = objects::facts(object, *at, opened.place_of(object));
            }
            return Ok(Reply::with(format!("{}:{what} is already so; nothing changed.", opened.title), data));
        }
        // The object the change leaves picked (one added or made), else the one named.
        let picked = opened.draft.selected.or(named.as_ref().map(|(_, object)| object.id));
        let screens = self.put_objects(&mut opened, &before);
        let mut reply = match picked.and_then(|id| opened.draft.slide.objects.iter().position(|o| o.id == id)) {
            Some(at) => {
                let object = &opened.draft.slide.objects[at];
                let facts = objects::facts(object, at, opened.place_of(object));
                let text = format!("{}: {} {said}.", opened.title, crate::slide_cli::object_name(object));
                let mut reply = Reply::with(text, json!({"of": about, "object": facts}));
                let made = named.as_ref().is_none_or(|(_, was)| was.id != object.id);
                reply.changed(json!({"kind": "object", "id": object.id.to_string(), "name": crate::slide_cli::object_name(object), "made": made}));
                reply
            }
            // Gone: deleted.
            None => {
                let (at, was) = named.ok_or("The object is gone.")?;
                let text = format!("{}: {} {said}.", opened.title, crate::slide_cli::object_name(&was));
                let mut reply =
                    Reply::with(text, json!({"of": about, "object": objects::facts(&was, at, opened.place_of(&was))}));
                reply.changed(json!({"kind": "object", "id": was.id.to_string(), "name": crate::slide_cli::object_name(&was), "deleted": true}));
                reply
            }
        };
        if let Some(screens) = screens {
            reply.text.push(' ');
            reply.text.push_str(screens);
        }
        Ok(reply)
    }

    /// `object add TARGET KIND [WHAT] [key=value…]`: an object of a kind the editor's Add menu
    /// has, made as it makes one, then given the settings.
    fn add_object(&mut self, opened: &mut Opened, rest: &[String]) -> Result<String, String> {
        let usage = format!("object add {TARGET_WORDS} {ADD_WORDS} [key=value…]");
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
                let at = crate::control::find_media(self.show.media(), &what)?;
                let picture = crate::images::import_from_bin(&self.show.media()[at])?;
                opened.draft.add_image(&picture);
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
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let timers: Vec<(Uuid, String)> = state.timers.iter().map(|t| (t.id, t.name.clone())).collect();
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

    /// Puts a changed draft back where its objects are kept, as its editor puts it, with one
    /// step for Undo; and says, when it is on screen, when the screens show the change.
    fn put_objects(&mut self, opened: &mut Opened, before: &sp_model::Slide) -> Option<&'static str> {
        match opened.place {
            Place::Slide { song, slide } => {
                // As the editor: a slide that starts a timer one of its boxes showed follows it.
                opened.draft.slide.follow_timer_boxes(before);
                let presentation = self.show.presentations().get(song).cloned()?;
                let changed = presentation.with_slide(slide, opened.draft.slide.clone())?;
                let live = self.show.live() == Some(sp_engine::SlideRef { presentation: song, slide });
                let shown = self.put_song_as_edited(song, changed);
                (live && !shown).then_some(HELD_OFF_SCREENS)
            }
            Place::Prop { at } => {
                let now = opened.draft.slide.clone();
                let running = self.running.as_mut()?;
                let state = &mut running.home_state;
                let prop = state.props.get_mut(at)?;
                let (id, name, was) = (prop.id, prop.name.clone(), std::mem::replace(&mut prop.slide, now.clone()));
                state.props_changed = true;
                let open_there = state
                    .editing
                    .as_ref()
                    .is_some_and(|draft| draft.at.presentation == crate::props::PROP_SLOT && draft.at.slide == at);
                if open_there {
                    state.editing = crate::studio::prop_draft(state, at);
                }
                let of = Box::new(ObjectsOf::Prop { prop: id, was: Box::new(was), now: Box::new(now) });
                state.removed.push(Removed::Objects { name, of });
                running.home_window.request_redraw();
                let live = state.props_live.iter().any(|(shown, _)| shown.id == id);
                live.then_some("It is on screen: it shows the change when it is next shown.")
            }
            Place::Template { theme, template } => {
                let found = self.themes.get(theme)?.templates.get(template)?;
                let was = found.clone();
                let now = crate::editor::template_from_draft(found, before, &mut opened.draft);
                // A box for words added has the id it will have from now on.
                let picked =
                    opened.draft.selected.and_then(|id| opened.draft.slide.objects.iter().position(|o| o.id == id));
                steady_box_ids(&now, &mut opened.draft.slide);
                opened.draft.selected = picked.map(|at| opened.draft.slide.objects[at].id);
                let (theme_id, name) = (self.themes[theme].id, now.name.clone());
                self.themes[theme].templates[template] = now.clone();
                let of = Box::new(ObjectsOf::Template {
                    theme: theme_id,
                    set: None,
                    was: Box::new(was),
                    now: Box::new(now),
                });
                self.with_state(|state| state.removed.push(Removed::Objects { name, of }));
                let live = self.show.live().is_some();
                // As the Theme Editor's changes: kept off a slide on screen until the next.
                self.versions_saved(&[theme], None);
                live.then_some("A slide is on screen: the screens show the change from the next slide shown.")
            }
            Place::Stage { at } => {
                let state = &self.running.as_ref()?.home_state;
                let was = state.stage_layouts.get(at)?.clone();
                let now = crate::stage::with_slide(&was, &opened.draft.slide);
                let of = Box::new(ObjectsOf::StageLayout {
                    layout: was.id,
                    was: Box::new(was.clone()),
                    now: Box::new(now.clone()),
                });
                self.with_state(|state| state.removed.push(Removed::Objects { name: was.name.clone(), of }));
                self.put_stage_layout(at, now);
                None
            }
        }
    }

    /// Puts a song changed by `object …` in its place as the Edit view puts its changes: it can
    /// be undone, it is saved, its pictures are drawn again, an editor open on it shows it, and
    /// a slide of it on screen changes there only with Live Edit on. True when the screens show
    /// the change now.
    pub(crate) fn put_song_as_edited(&mut self, at: usize, song: sp_model::Presentation) -> bool {
        let ids: Vec<Uuid> = song.slides().map(|(_, slide)| slide.id).collect();
        self.remember_for_undo(at);
        self.note_song_step();
        let live_edit = self.running.as_ref().is_some_and(|running| running.home_state.live_edit);
        let changes = self.show.edit_presentation(at, Arc::new(song), live_edit);
        if !self.unsaved.contains(&at) {
            self.unsaved.push(at);
        }
        self.save_unsaved();
        if let Some(running) = self.running.as_mut() {
            for id in ids {
                running.thumbs.forget(id, &mut running.egui_renderer);
            }
            let open = running.home_state.editing.as_ref().map(|draft| draft.at).filter(|open| open.presentation == at);
            if let Some(open) = open {
                running.home_state.editing = EditDraft::of(&self.show, open);
            }
            running.home_window.request_redraw();
        }
        if changes.slides {
            self.refresh_output();
        }
        changes.slides
    }

    /// The template of a theme that `theme` and `template` name (their places), and its objects as
    /// its editor stacks them, the boxes for words among them.
    pub(crate) fn template_draft(&self, theme: &str, template: &str) -> Result<(usize, usize, EditDraft), String> {
        let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
        let ids: Vec<Uuid> = self.themes.iter().map(|theme| theme.id).collect();
        let at = crate::commands::ids::find("theme", &names, &ids, theme)?;
        let index = self.template_of(at, template)?;
        let found = &self.themes[at].templates[index];
        let mut draft = EditDraft::of_template(found, index);
        steady_box_ids(found, &mut draft.slide);
        Ok((at, index, draft))
    }

    /// A target's objects, as a draft its editor would make.
    pub(crate) fn open_objects(&mut self, target: Target) -> Result<Opened, String> {
        let (place, draft, theme, title) = match &target {
            Target::Slide { song, slide } => {
                let at = self.find_song(song)?;
                let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
                let index = crate::slide_cli::slide_number(slide, &presentation)?;
                let draft = EditDraft::of(&self.show, sp_engine::SlideRef { presentation: at, slide: index })
                    .ok_or("No such slide.")?;
                let title = format!("{}, slide {}", presentation.title, index + 1);
                (Place::Slide { song: at, slide: index }, draft, self.theme_of(at).clone(), title)
            }
            Target::Prop { prop } => {
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let names: Vec<String> = state.props.iter().map(|prop| prop.name.clone()).collect();
                let ids: Vec<Uuid> = state.props.iter().map(|prop| prop.id).collect();
                let at = crate::commands::ids::find("prop", &names, &ids, prop)?;
                let draft = crate::studio::prop_draft(state, at).ok_or("That prop is gone.")?;
                (Place::Prop { at }, draft, self.theme.clone(), format!("the prop {}", names[at]))
            }
            Target::Template { theme, template } => {
                let (at, index, draft) = self.template_draft(theme, template)?;
                let (theme_name, found) = (&self.themes[at].name, &self.themes[at].templates[index]);
                let title = format!("{theme_name}, {}", found.name);
                let theme = self.theme_arcs.get(at).cloned().unwrap_or_else(|| Arc::new(self.themes[at].clone()));
                (Place::Template { theme: at, template: index }, draft, theme, title)
            }
            Target::StageLayout { layout } => {
                let at = self.stage_layout_at(layout)?;
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let draft = crate::stage_editor::draft(state, at).ok_or("That stage layout is gone.")?;
                let title = format!("the stage layout {}", state.stage_layouts[at].name);
                (Place::Stage { at }, draft, self.theme.clone(), title)
            }
        };
        Ok(Opened { target, place, draft, theme, title })
    }

    /// `object list TARGET`: its objects, from the bottom up, each with its number, id, name,
    /// kind and box.
    fn objects_list(&mut self, target: Target) -> Result<Reply, String> {
        let opened = self.open_objects(target)?;
        let objects = &opened.draft.slide.objects;
        let mut lines = Vec::new();
        let mut data = Vec::new();
        for (number, object) in objects.iter().enumerate() {
            let place = opened.place_of(object);
            lines.push(objects::line(object, number, place));
            data.push(objects::facts(object, number, place));
        }
        let text = if objects.is_empty() {
            format!("{} has no objects.", opened.title)
        } else {
            format!("{}, from the bottom up:\n{}", opened.title, lines.join("\n"))
        };
        Ok(Reply::with(text, json!({"of": opened.about(), "objects": data})))
    }

    /// `object builds TARGET`: how each of a slide's or a prop's objects with a build comes on and
    /// goes off, and the order clicks of Next set them going, as the Animation tab shows them.
    fn object_builds(&mut self, target: Target) -> Result<Reply, String> {
        if !objects::has_builds(&target) {
            return Err(objects::no_builds(&target));
        }
        let opened = self.open_objects(target)?;
        let slide = &opened.draft.slide;
        let mut lines = Vec::new();
        let mut data = Vec::new();
        for (number, object) in slide.objects.iter().enumerate() {
            if object.build_in.is_none() && object.build_out.is_none() {
                continue;
            }
            lines.push(format!(
                "{:>2}. {}: comes on: {}; goes off: {}.",
                number + 1,
                crate::slide_cli::object_name(object),
                objects::build_said(object.build_in, true),
                objects::build_said(object.build_out, false)
            ));
            let mut facts = objects::facts(object, number, opened.place_of(object));
            facts["build_in"] = objects::build_data(object.build_in, true);
            facts["build_out"] = objects::build_data(object.build_out, false);
            data.push(facts);
        }
        let (order, steps) = objects::click_order(slide);
        let mut text = if lines.is_empty() {
            format!("{}: no object has a build.", opened.title)
        } else {
            format!("{}, the objects with builds:\n{}", opened.title, lines.join("\n"))
        };
        if order.is_empty() {
            text.push_str("\nNo builds wait for a click. Next goes straight to the next slide.");
        } else {
            text.push_str(&format!("\nClick order:\n{}", order.join("\n")));
        }
        Ok(Reply::with(text, json!({"of": opened.about(), "objects": data, "clicks": steps})))
    }

    /// `object info TARGET OBJECT`: one object, with all it keeps.
    fn object_info(&mut self, target: Target, typed: &str) -> Result<Reply, String> {
        let opened = self.open_objects(target)?;
        let at = opened.find(typed)?;
        let object = &opened.draft.slide.objects[at];
        let place = opened.place_of(object);
        let mut facts = objects::facts(object, at, place);
        facts["of"] = opened.about();
        facts["settings"] = objects::settings(object);
        let text = format!("{}:\n{}\n    {}", opened.title, objects::line(object, at, place), objects::summary(object));
        Ok(Reply::with(text, facts))
    }
}
