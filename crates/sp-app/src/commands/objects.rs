//! One way to reach the objects of everything the editors edit: a song's slide, a prop, a
//! theme's template and a stage layout. Each is a slide of objects, drawn from the bottom up. A
//! command names one object by its id (`#ID`, its first characters or the whole id), by its
//! number (from 1, the bottom one, as `slide SONG N` numbers them), by its name, or by its role
//! (`main` is the main words). A name that fits several is refused as `ambiguous`, with each
//! that fits in its data, so a program can choose one by its id.

use serde_json::{Value, json};
use sp_model::{Object, ObjectKind, SlideRect};

use crate::commands::codes::Code;

/// What a command reaches the objects of, by the words that name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A song's slide: the song, and the slide's number (from 1).
    Slide {
        song: String,
        slide: String,
    },
    Prop {
        prop: String,
    },
    /// One of a theme's usual templates.
    Template {
        theme: String,
        template: String,
    },
    StageLayout {
        layout: String,
    },
}

/// How a command names its target.
pub const TARGET_WORDS: &str = "slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT";

impl Target {
    /// The target named at the start of `words`, and the words after it. Each name is one word:
    /// quoted when it has spaces.
    pub fn parse(words: &[String]) -> Option<(Target, &[String])> {
        let count = Target::words_in(words)?;
        let word = |at: usize| words[at].clone();
        let target = match words[0].to_lowercase().as_str() {
            "slide" => Target::Slide { song: word(1), slide: word(2) },
            "prop" => Target::Prop { prop: word(1) },
            "template" => Target::Template { theme: word(1), template: word(2) },
            _ => Target::StageLayout { layout: word(1) },
        };
        Some((target, &words[count..]))
    }

    /// How many of `words` name a target (its kind's word with its names), when they start
    /// with one and have them all.
    pub fn words_in(words: &[String]) -> Option<usize> {
        let count = match words.first()?.to_lowercase().as_str() {
            "slide" | "template" => 3,
            "prop" | "stage" => 2,
            _ => return None,
        };
        (words.len() >= count).then_some(count)
    }

    /// What kind of thing it is, as replies and the undo history name it.
    pub fn kind(&self) -> &'static str {
        match self {
            Target::Slide { .. } => "slide",
            Target::Prop { .. } => "prop",
            Target::Template { .. } => "template",
            Target::StageLayout { .. } => "stage layout",
        }
    }

    /// How a refusal names it, starting a sentence: `This slide has no object called …`.
    pub fn noun(&self) -> &'static str {
        match self {
            Target::Slide { .. } => "This slide",
            Target::Prop { .. } => "This prop",
            Target::Template { .. } => "This template",
            Target::StageLayout { .. } => "This stage layout",
        }
    }
}

/// Whether `object add … web …` or `object set … url=…` is asked: a web page runs its own
/// scripts on the screens, so it is put up at the computer only (as `slide web` is). `args`
/// are the whole command's words.
pub fn asks_for_a_web_page(args: &[String]) -> bool {
    let word = |at: usize| args.get(at).map(|w| w.to_lowercase()).unwrap_or_default();
    if word(0) != "object" {
        return false;
    }
    let Some(target) = args.get(2..).and_then(Target::words_in) else { return false };
    match word(1).as_str() {
        "add" => word(2 + target) == "web",
        "set" => args.iter().skip(2 + target).any(|w| w.to_lowercase().replace('-', "_").starts_with("url=")),
        _ => false,
    }
}

/// What a resolution found.
#[derive(Debug, PartialEq)]
enum Found {
    One(usize),
    Several(Vec<usize>),
    Nothing,
    /// A number past the last object.
    OutOfRange,
}

fn one_or_several(found: Vec<usize>) -> Found {
    match found.as_slice() {
        [] => Found::Nothing,
        [one] => Found::One(*one),
        _ => Found::Several(found),
    }
}

/// The shortest start of an id that a command takes for it.
const ID_START: usize = 4;

fn look(objects: &[Object], typed: &str) -> Found {
    let typed = typed.trim();
    // An id: `#` and the id or its start, or the whole id alone.
    if let Some(start) = typed.strip_prefix('#') {
        let start = start.trim().to_lowercase();
        if start.len() >= ID_START {
            return one_or_several(
                (0..objects.len()).filter(|at| objects[*at].id.to_string().starts_with(&start)).collect(),
            );
        }
        return Found::Nothing;
    }
    if let Ok(id) = sp_model::Uuid::parse_str(typed) {
        return objects.iter().position(|object| object.id == id).map_or(Found::Nothing, Found::One);
    }
    if let Ok(number) = typed.parse::<usize>() {
        return if (1..=objects.len()).contains(&number) { Found::One(number - 1) } else { Found::OutOfRange };
    }
    let wanted = typed.to_lowercase();
    let named: Vec<usize> = (0..objects.len()).filter(|at| objects[*at].name.trim().to_lowercase() == wanted).collect();
    if !named.is_empty() {
        return one_or_several(named);
    }
    let main = matches!(wanted.as_str(), "main" | "primary");
    one_or_several(
        (0..objects.len())
            .filter(|at| {
                objects[*at].role.as_ref().is_some_and(|role| {
                    role.0.to_lowercase() == wanted
                        || role.label().to_lowercase() == wanted
                        || (main && *role == sp_model::Role::primary())
                })
            })
            .collect(),
    )
}

/// Which of `objects` the words name (see the module's words). `noun` starts a refusal's
/// sentence: `This slide`.
pub fn find(objects: &[Object], typed: &str, noun: &str) -> Result<usize, String> {
    match look(objects, typed) {
        Found::One(at) => Ok(at),
        Found::Several(many) => Err(several(objects, &many, typed, noun)),
        Found::Nothing => Err(missing(objects, typed, noun)),
        Found::OutOfRange => {
            let text = format!("Object numbers on {} go from 1 to {}.", noun.to_lowercase(), objects.len());
            crate::control::note_refusal(&text, Code::NotFound, json!({"param": "object"}));
            Err(text)
        }
    }
}

/// The same, but `None` when no object is called that (or the number is past the last), for a
/// change made to every slide that has the object: one without it is passed over. A name that
/// fits several is refused all the same.
pub fn find_if_there(objects: &[Object], typed: &str, noun: &str) -> Result<Option<usize>, String> {
    match look(objects, typed) {
        Found::One(at) => Ok(Some(at)),
        Found::Several(many) => Err(several(objects, &many, typed, noun)),
        Found::Nothing | Found::OutOfRange => Ok(None),
    }
}

fn short_id(object: &Object) -> String {
    object.id.to_string().chars().take(8).collect()
}

fn several(objects: &[Object], many: &[usize], typed: &str, noun: &str) -> String {
    let listed: Vec<String> = many
        .iter()
        .map(|at| format!("{} {} (#{})", at + 1, crate::slide_cli::object_name(&objects[*at]), short_id(&objects[*at])))
        .collect();
    let text = format!(
        "{noun} has {} objects called {}: {}. Name one by its number or its #ID.",
        many.len(),
        typed.trim(),
        listed.join(", ")
    );
    let candidates: Vec<Value> = many
        .iter()
        .map(|at| {
            let object = &objects[*at];
            json!({
                "id": object.id.to_string(),
                "name": crate::slide_cli::object_name(object),
                "kind": kind_word(object),
                "number": at + 1,
            })
        })
        .collect();
    crate::control::note_refusal(&text, Code::Ambiguous, json!({"param": "object", "candidates": candidates}));
    text
}

fn missing(objects: &[Object], typed: &str, noun: &str) -> String {
    let text = if objects.is_empty() {
        format!("{noun} has no objects.")
    } else {
        let names: Vec<String> = objects
            .iter()
            .enumerate()
            .map(|(n, object)| format!("{} {}", n + 1, crate::slide_cli::object_name(object)))
            .collect();
        format!("{noun} has no object called {}. It has: {}.", typed.trim(), names.join(", "))
    };
    crate::control::note_refusal(&text, Code::NotFound, json!({"param": "object"}));
    text
}

/// An object's kind in one word, as replies give it and `object add` takes it.
pub fn kind_word(object: &Object) -> &'static str {
    match &object.kind {
        ObjectKind::Text { .. } if object.link.is_some() => "linked",
        ObjectKind::Text { .. } => "text",
        ObjectKind::Shape { .. } => "shape",
        ObjectKind::Image { .. } => "media",
        ObjectKind::Web { .. } => "web",
        ObjectKind::Ndi { .. } => "ndi",
        ObjectKind::Mirror { .. } => "airplay",
        ObjectKind::Screen { .. } => "screen",
    }
}

/// One object as every reply gives it: its number (from 1, the bottom one), its id, name, kind
/// and role, its box (`place`, where it follows its theme's: `own` says which), and whether it
/// is hidden or locked.
pub fn facts(object: &Object, number: usize, place: SlideRect) -> Value {
    json!({
        "number": number + 1,
        "id": object.id.to_string(),
        "name": crate::slide_cli::object_name(object),
        "kind": kind_word(object),
        "role": object.role.as_ref().map(|role| role.0.clone()),
        "box": {"x": place.x, "y": place.y, "w": place.w, "h": place.h, "own": object.frame.is_some()},
        "hidden": object.hidden,
        "locked": object.locked,
    })
}

/// One object in a line of words: its number, name and kind, its box, and its marks.
pub fn line(object: &Object, number: usize, place: SlideRect) -> String {
    let marks = match (object.hidden, object.locked) {
        (true, true) => ", hidden, locked",
        (true, false) => ", hidden",
        (false, true) => ", locked",
        (false, false) => "",
    };
    format!(
        "{:>2}. {} ({}) at x={:.0} y={:.0} w={:.0} h={:.0}{marks}  #{}",
        number + 1,
        crate::slide_cli::object_name(object),
        kind_word(object),
        place.x,
        place.y,
        place.w,
        place.h,
        short_id(object),
    )
}

/// An object's settings in a line of words, for `object info`: what it shows, then each box
/// setting that isn't the usual.
pub fn summary(object: &Object) -> String {
    let colour = |c: sp_model::Rgba| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b);
    let mut said = vec![match &object.kind {
        ObjectKind::Text { text, .. } if object.link.is_some() => {
            format!("linked text: \"{}\"", text.replace('\n', " / "))
        }
        ObjectKind::Text { text, .. } => format!("words: \"{}\"", text.replace('\n', " / ")),
        ObjectKind::Shape { shape, .. } => format!("shape {}", shape.name()),
        ObjectKind::Image { file_name, file, fit, .. } => {
            format!("media {}, fits {}", file_name.as_deref().unwrap_or(file), fit.name())
        }
        ObjectKind::Web { url } => {
            format!("web page {}", crate::slide_cli::costly_web_label(url).unwrap_or_else(|| url.clone()))
        }
        ObjectKind::Ndi { source, quality, sound, .. } => format!(
            "NDI {}, {} quality, sound {}",
            if source.is_empty() { "(no source chosen)" } else { source },
            quality.name(),
            if *sound { "on" } else { "off" }
        ),
        ObjectKind::Mirror { scaling } => format!("AirPlay, fits {}", scaling.name()),
        ObjectKind::Screen { .. } => "screen picture".to_owned(),
    }];
    if let Some(corner) = object.kind.corner().filter(|corner| *corner > 0.0) {
        said.push(format!("corners {:.0}%", corner / sp_model::Shape::CORNER_MOST * 100.0));
    }
    if object.rotation != 0.0 {
        said.push(format!("rotation {:.0}", object.rotation));
    }
    if object.opacity < 1.0 {
        said.push(format!("opacity {:.0}%", object.opacity * 100.0));
    }
    if let Some(fill) = object.fill {
        said.push(format!("fill {}", colour(fill)));
    }
    if let Some(stroke) = object.stroke {
        said.push(format!("stroke {:.1} {}", stroke.width, colour(stroke.color)));
    }
    if object.shadow.is_some() {
        said.push("box shadow".to_owned());
    }
    if object.flip_h {
        said.push("flipped across".to_owned());
    }
    if object.flip_v {
        said.push("flipped down".to_owned());
    }
    for (coming_in, build) in [(true, object.build_in), (false, object.build_out)] {
        if let Some(build) = build {
            said.push(format!(
                "build {}: {} {:.2} s",
                if coming_in { "in" } else { "out" },
                build.effect.name(coming_in),
                build.seconds
            ));
        }
    }
    said.join(", ")
}

/// An object's settings as data, for `object info`: all it keeps, a VoxLive display's address
/// left out (it can start paid captions).
pub fn settings(object: &Object) -> Value {
    let mut kept = object.clone();
    if let ObjectKind::Web { url } = &mut kept.kind
        && let Some(label) = crate::slide_cli::costly_web_label(url)
    {
        *url = label;
    }
    serde_json::to_value(kept).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::{Role, Shape};

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| (*w).to_owned()).collect()
    }

    fn objects() -> Vec<Object> {
        let mut main = Object::text(Role::primary(), "Hello");
        main.id = sp_model::Uuid::from_u128(0x1111_2222_0000_0000_0000_0000_0000_0001);
        let mut russian = Object::text(Role("translation".to_owned()), "Привет");
        russian.name = "Russian".to_owned();
        russian.id = sp_model::Uuid::from_u128(0x3333_4444_0000_0000_0000_0000_0000_0002);
        let mut bar = Object::shape(Shape::Rectangle);
        bar.name = "Bar".to_owned();
        bar.id = sp_model::Uuid::from_u128(0x5555_6666_0000_0000_0000_0000_0000_0003);
        let mut copy = bar.clone();
        copy.id = sp_model::Uuid::from_u128(0x5555_7777_0000_0000_0000_0000_0000_0004);
        vec![main, russian, bar, copy]
    }

    #[test]
    fn a_target_is_named_by_its_kind_and_its_names_each_one_word() {
        let all = words(&["slide", "Amazing Grace", "2", "Main", "size=90"]);
        let (target, rest) = Target::parse(&all).expect("a slide");
        assert_eq!(target, Target::Slide { song: "Amazing Grace".to_owned(), slide: "2".to_owned() });
        assert_eq!(rest, &all[3..]);
        let all = words(&["prop", "Welcome"]);
        assert_eq!(Target::parse(&all).map(|(t, r)| (t, r.len())), Some((Target::Prop { prop: "Welcome".into() }, 0)));
        let all = words(&["template", "Evening", "Lyrics", "1"]);
        let (target, rest) = Target::parse(&all).expect("a template");
        assert_eq!(target, Target::Template { theme: "Evening".into(), template: "Lyrics".into() });
        assert_eq!(rest, &all[3..]);
        let all = words(&["STAGE", "Band"]);
        assert_eq!(Target::parse(&all).map(|(t, _)| t), Some(Target::StageLayout { layout: "Band".into() }));
        // Too few names, or no target at all.
        assert_eq!(Target::parse(&words(&["slide", "Amazing Grace"])), None);
        assert_eq!(Target::parse(&words(&["song", "Amazing Grace"])), None);
        assert_eq!(Target::parse(&[]), None);
        assert_eq!(Target::Template { theme: String::new(), template: String::new() }.noun(), "This template");
    }

    #[test]
    fn an_object_is_found_by_id_number_name_or_role() {
        let objects = objects();
        let find = |typed: &str| find(&objects, typed, "This slide");
        assert_eq!(find("#11112222"), Ok(0));
        assert_eq!(find("#3333"), Ok(1));
        assert_eq!(find(&objects[2].id.to_string()), Ok(2));
        assert_eq!(find(&format!("#{}", objects[3].id)), Ok(3));
        assert_eq!(find("2"), Ok(1));
        assert_eq!(find("russian"), Ok(1));
        assert_eq!(find("Translation"), Ok(1));
        assert_eq!(find("main"), Ok(0));
        assert_eq!(find("Primary"), Ok(0));
        // Too short a start of an id is no id.
        assert!(find("#111").is_err());
        let past = find("9").unwrap_err();
        assert_eq!(past, "Object numbers on this slide go from 1 to 4.");
        let missing = find("logo").unwrap_err();
        assert!(
            missing.starts_with("This slide has no object called logo. It has: 1 Main, 2 Russian, 3 Bar"),
            "{missing}"
        );
        let refused = crate::control::refusal_of(missing, "object");
        assert_eq!(refused.code(), Some(Code::NotFound));
    }

    #[test]
    fn a_name_that_fits_several_is_ambiguous_with_each_by_its_id() {
        let objects = objects();
        let text = find(&objects, "bar", "This prop").unwrap_err();
        assert!(
            text.starts_with("This prop has 2 objects called bar: 3 Bar (#55556666), 4 Bar (#55557777)."),
            "{text}"
        );
        let reply = crate::control::refusal_of(text, "object");
        assert_eq!(reply.code(), Some(Code::Ambiguous));
        let candidates = reply.data["candidates"].as_array().expect("candidates");
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0]["id"], objects[2].id.to_string());
        assert_eq!(candidates[1]["number"], 4);
        assert_eq!(candidates[1]["kind"], "shape");
        // A start of the ids they share is as ambiguous; their own starts are not.
        assert!(find(&objects, "#5555", "This prop").is_err());
        assert_eq!(find(&objects, "#55557", "This prop"), Ok(3));
        // Passed over where it is missing, never where it is ambiguous.
        assert_eq!(find_if_there(&objects, "logo", "This slide"), Ok(None));
        assert_eq!(find_if_there(&objects, "7", "This slide"), Ok(None));
        assert!(find_if_there(&objects, "Bar", "This slide").is_err());
    }

    #[test]
    fn every_object_in_a_reply_has_its_id_name_kind_and_box() {
        let objects = objects();
        let place = SlideRect { x: 10.0, y: 20.0, w: 300.0, h: 40.0 };
        let facts = facts(&objects[0], 0, place);
        assert_eq!(facts["number"], 1);
        assert_eq!(facts["id"], objects[0].id.to_string());
        assert_eq!(facts["name"], "Main");
        assert_eq!(facts["kind"], "text");
        assert_eq!(facts["role"], "primary");
        assert_eq!(facts["box"], json!({"x": 10.0, "y": 20.0, "w": 300.0, "h": 40.0, "own": false}));
        assert_eq!(super::facts(&objects[2], 2, place)["box"]["own"], true);
        let line = line(&objects[2], 2, place);
        assert_eq!(line, " 3. Bar (shape) at x=10 y=20 w=300 h=40  #55556666");
        let mut web = Object::web("https://example.org".to_owned());
        assert_eq!(kind_word(&web), "web");
        web.kind = ObjectKind::Ndi {
            source: String::new(),
            scaling: sp_model::ImageFit::Fit,
            quality: sp_model::NdiQuality::Full,
            sound: false,
        };
        assert_eq!(kind_word(&web), "ndi");
        let mut linked = Object::text(Role::primary(), "");
        linked.link = Some(sp_model::TextLink::CLOCK);
        assert_eq!(kind_word(&linked), "linked");
    }

    #[test]
    fn a_web_page_is_asked_for_only_by_its_kind_or_its_address() {
        let asks = |all: &[&str]| asks_for_a_web_page(&words(all));
        assert!(asks(&["object", "add", "slide", "Welcome", "1", "web", "example.org"]));
        assert!(asks(&["object", "add", "prop", "Welcome", "WEB", "example.org"]));
        assert!(asks(&["object", "set", "stage", "Band", "Page", "url=example.org"]));
        assert!(!asks(&["object", "add", "template", "Evening", "Lyrics", "text", "web"]));
        assert!(!asks(&["object", "set", "prop", "Welcome", "Title", "text=url=web"]));
        assert!(!asks(&["object", "add", "slide", "Welcome"]));
        assert!(!asks(&["slide", "web", "Welcome", "1", "example.org"]));
    }
}
