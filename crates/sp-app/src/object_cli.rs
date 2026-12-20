//! `object …`: the objects of a song's slide, a prop, a theme's template or a stage layout,
//! listed and read (`commands::objects` names them).

use std::sync::Arc;

use serde_json::json;
use sp_model::{Object, SlideRect, Theme, Uuid};

use crate::App;
use crate::commands::objects::{self, TARGET_WORDS, Target};
use crate::control::{Reply, find};
use crate::editor::EditDraft;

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
    /// `object list|info …`.
    pub(crate) fn ctl_object(&mut self, args: &[String]) -> Result<Reply, String> {
        let verb = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        let usage = match verb.as_str() {
            "list" => format!("object list {TARGET_WORDS}"),
            "info" => format!("object info {TARGET_WORDS} OBJECT"),
            _ => format!("object list|info {TARGET_WORDS} …"),
        };
        let (target, rest) = Target::parse(args.get(2..).unwrap_or_default()).ok_or_else(|| usage.clone())?;
        match (verb.as_str(), rest) {
            ("list", []) => self.objects_list(target),
            ("info", [object]) => self.object_info(target, object),
            _ => Err(usage),
        }
    }

    /// A target's objects, as a draft its editor would make.
    pub(crate) fn open_objects(&mut self, target: Target) -> Result<Opened, String> {
        let (place, draft, theme, title) = match &target {
            Target::Slide { song, slide } => {
                let at = self.find_song(song)?;
                let presentation = self.show.presentations().get(at).cloned().ok_or("That song is gone.")?;
                let index = crate::slide_cli::slide_number(slide, presentation.slide_count())?;
                let draft = EditDraft::of(&self.show, sp_engine::SlideRef { presentation: at, slide: index })
                    .ok_or("No such slide.")?;
                let title = format!("{}, slide {}", presentation.title, index + 1);
                (Place::Slide { song: at, slide: index }, draft, self.theme_of(at).clone(), title)
            }
            Target::Prop { prop } => {
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let names: Vec<String> = state.props.iter().map(|prop| prop.name.clone()).collect();
                let at = find("prop", &names, prop)?;
                let draft = crate::studio::prop_draft(state, at).ok_or("That prop is gone.")?;
                (Place::Prop { at }, draft, self.theme.clone(), format!("the prop {}", names[at]))
            }
            Target::Template { theme, template } => {
                let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
                let at = find("theme", &names, theme)?;
                let index = self.template_of(at, template)?;
                let found = &self.themes[at].templates[index];
                let mut draft = EditDraft::of_template(found, index);
                steady_box_ids(found, &mut draft.slide);
                let title = format!("{}, {}", names[at], found.name);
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
