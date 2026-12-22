//! `object …`: the objects of a song's slide, a prop, a theme's template or a stage layout,
//! opened, listed and read (`commands::objects` names them). A change is planned and carried out
//! by `commands::object_rows`: made on a draft the target's editor would make, by the editor's own
//! methods, and put back as the editor puts it, one step for Undo, and on the screens as the
//! editor's changes reach them (a song's slide on screen only with Live Edit on, a prop on screen
//! when it is next shown, a template's change from the next slide while one is on screen, a stage
//! layout's at once).

use std::sync::Arc;

use serde_json::json;
use sp_model::{Object, SlideRect, Theme, Uuid};

use crate::App;
use crate::commands::object_rows::Desk;
use crate::commands::objects::{self, TARGET_WORDS, Target};
use crate::control::Reply;
use crate::editor::EditDraft;

/// What a reply says when a change to a song's slide on screen is kept off the screens until the
/// slide is next shown, as the Edit view keeps one while Live Edit is off.
pub(crate) const HELD_OFF_SCREENS: &str =
    "It is on screen: the screens show the change when it is next shown (Live Edit is off).";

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
#[derive(Clone, Debug)]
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
pub(crate) fn steady_box_ids(template: &sp_model::ThemeTemplate, slide: &mut sp_model::Slide) {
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

/// The template of a theme that `theme` and `template` name (their places), and its objects as
/// its editor stacks them, the boxes for words among them.
fn template_draft(themes: &[Theme], theme: &str, template: &str) -> Result<(usize, usize, EditDraft), String> {
    let names: Vec<String> = themes.iter().map(|theme| theme.name.clone()).collect();
    let ids: Vec<Uuid> = themes.iter().map(|theme| theme.id).collect();
    let at = crate::commands::ids::find("theme", &names, &ids, theme)?;
    let index = crate::commands::themes::template_of(themes, at, template)?;
    let found = &themes[at].templates[index];
    let mut draft = EditDraft::of_template(found, index);
    steady_box_ids(found, &mut draft.slide);
    Ok((at, index, draft))
}

/// A target's objects, as a draft its editor would make, with things as `desk` has them: nothing
/// is changed, and no file is read. `song` is the song's place when it is found already (read
/// again from its file, it may have another title).
pub(crate) fn look_up(desk: &impl Desk, target: Target, song: Option<usize>) -> Result<Opened, String> {
    let ready = "The app isn't ready.";
    let (place, draft, theme, title) = match &target {
        Target::Slide { song: typed, slide } => {
            let at = song.map_or_else(|| desk.found(typed), Ok)?;
            let presentation = desk.show().presentations().get(at).ok_or("That song is gone.")?;
            let index = crate::slide_cli::slide_number(slide, presentation)?;
            let draft = EditDraft::of(desk.show(), sp_engine::SlideRef { presentation: at, slide: index })
                .ok_or("No such slide.")?;
            let title = format!("{}, slide {}", presentation.title, index + 1);
            (Place::Slide { song: at, slide: index }, draft, desk.theme_of_song(at), title)
        }
        Target::Prop { prop } => {
            let state = desk.state().ok_or(ready)?;
            let names: Vec<String> = state.props.iter().map(|prop| prop.name.clone()).collect();
            let ids: Vec<Uuid> = state.props.iter().map(|prop| prop.id).collect();
            let at = crate::commands::ids::find("prop", &names, &ids, prop)?;
            let draft = crate::studio::prop_draft(state, at).ok_or("That prop is gone.")?;
            (Place::Prop { at }, draft, desk.main_theme(), format!("the prop {}", names[at]))
        }
        Target::Template { theme, template } => {
            let (at, index, draft) = template_draft(desk.themes(), theme, template)?;
            let found = &desk.themes()[at];
            let title = format!("{}, {}", found.name, found.templates[index].name);
            (Place::Template { theme: at, template: index }, draft, desk.theme_drawn(at), title)
        }
        Target::StageLayout { layout } => {
            let state = desk.state().ok_or(ready)?;
            let at = crate::stage_editor::layout_named(state, layout)?;
            let draft = crate::stage_editor::draft(state, at).ok_or("That stage layout is gone.")?;
            let title = format!("the stage layout {}", state.stage_layouts[at].name);
            (Place::Stage { at }, draft, desk.main_theme(), title)
        }
    };
    Ok(Opened { target, place, draft, theme, title })
}

impl App {
    /// `object list|info|keys|builds …`, which only read, and `object add … media`. Every other
    /// change is carried out by plan and apply (`commands::object_rows`).
    pub(crate) fn ctl_object(&mut self, args: &[String]) -> Result<Reply, String> {
        let verb = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        if verb == "keys" && args.len() == 2 {
            return Ok(Reply::done(objects::SET_KEYS.trim_end()));
        }
        let words = args.get(2..).unwrap_or_default();
        let usage = match verb.as_str() {
            "list" => format!("object list {TARGET_WORDS}"),
            "info" => format!("object info {TARGET_WORDS} OBJECT"),
            "add" => return crate::commands::object_rows::add_media(self, words),
            "builds" => format!("object builds {TARGET_WORDS}"),
            _ => format!(
                "object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds {TARGET_WORDS} …, object keys"
            ),
        };
        let (target, rest) = Target::parse(words).ok_or_else(|| usage.clone())?;
        match (verb.as_str(), rest) {
            ("list", []) => self.objects_list(target),
            ("info", [object]) => self.object_info(target, object),
            ("builds", []) => self.object_builds(target),
            _ => Err(usage),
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
            if let Some(open) = running.home_state.editing.take_if(|open| open.at.presentation == at) {
                running.home_state.editing = EditDraft::of(&self.show, open.at).map(|draft| draft.going_on(&open));
            }
            running.home_window.request_redraw();
        }
        if changes.slides {
            self.refresh_output();
        }
        changes.slides
    }

    /// The template of a theme that `theme` and `template` name ([`template_draft`]).
    pub(crate) fn template_draft(&self, theme: &str, template: &str) -> Result<(usize, usize, EditDraft), String> {
        template_draft(&self.themes, theme, template)
    }

    /// A target's objects, as a draft its editor would make ([`look_up`]); a song is read again
    /// first if its file changed outside the app, as finding it by its name does.
    pub(crate) fn open_objects(&mut self, target: Target) -> Result<Opened, String> {
        let song = match &target {
            Target::Slide { song, .. } => Some(self.find_song(song)?),
            _ => None,
        };
        look_up(self, target, song)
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
