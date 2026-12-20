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
    // An address is a setting whose key `set` reads as `url`, read here exactly as `set` reads
    // it (` URL =x` too).
    let gives_an_address =
        || args.iter().skip(2 + target).any(|w| w.split_once('=').is_some_and(|(key, _)| plain(key) == "url"));
    match word(1).as_str() {
        "add" => word(2 + target) == "web" || gives_an_address(),
        "set" => gives_an_address(),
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

/// The keys `object set` takes beyond `slide style`'s (which a text box takes too), as the
/// inspector's tabs have them: the box's, then each kind's, then its builds.
pub const SET_KEYS: &str = "\
Settings for object set and object add (key=value):
  box       x= y= w= h=   rotation=-360-360   opacity=0-100   flip_h=on|off   flip_v=on|off
            behind=#RRGGBB[AA]|none (a shape's fill= too)   gradient=none|linear|radial
            gradient_to=#RRGGBB   gradient_angle=0-360   stroke=0-100|off   stroke_color=#RRGGBB
            box_shadow=on|off   box_shadow_color=   box_shadow_opacity=0-100
            box_shadow_angle=0-360   box_shadow_offset=0-200   box_shadow_blur=0-200
            name=NAME   hidden=on|off   locked=on|off
  text      text=WORDS (\\n starts a new line), and every slide style key (sp slide style keys)
  shape     shape=rectangle|rounded_rect|ellipse|triangle|right_triangle|rhombus|polygon|star|
            double_arrow|arrow   corners=0-100 (a rectangle's)
  media     fit=fit|fill|stretch
  web       url=ADDRESS (at the computer only)
  ndi       source=NAME   scaling=fit|fill|stretch   quality=full|light   sound=on|off
  airplay   scaling=fit|fill|stretch
  builds    (on slides and props only; sp object build sets them too)
            build_in=none|dissolve|fly|zoom   build_in_side=left|right|top|bottom
            build_in_seconds=0-10   build_in_delay=0-30   build_in_start=slide|click
            build_in_paragraphs=on|off   build_out=none|dissolve|fly|zoom   build_out_side=…
            build_out_seconds=0-10   build_out_delay=0-30
";

/// The width a box's outline starts at, switched on with no width given (the inspector's).
const BOX_OUTLINE: f32 = 4.0;

/// The shadow a box starts with, switched on (the inspector's): 75 % black, down and right.
const BOX_SHADOW: sp_model::Shadow =
    sp_model::Shadow { color: sp_model::Rgba::BLACK, opacity: 0.75, angle: 315.0, offset: 5.0, blur: 5.0 };

/// Whether a word is a setting (`key=value`, the key a plain word), not words to show.
pub fn is_setting(word: &str) -> bool {
    word.split_once('=').is_some_and(|(key, _)| {
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

fn number(key: &str, value: &str, low: f32, high: f32) -> Result<f32, String> {
    match value.trim().parse::<f32>() {
        Ok(n) if n.is_finite() && (low..=high).contains(&n) => Ok(n),
        _ => Err(format!("{key} goes from {low} to {high}, not {value}.")),
    }
}

fn on_off(key: &str, value: &str) -> Result<bool, String> {
    match value.trim().to_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err(format!("{key} is on or off, not {value}.")),
    }
}

fn colour(key: &str, value: &str) -> Result<sp_model::Rgba, String> {
    crate::slide_cli::parse_color(value).ok_or_else(|| format!("{key} is a colour written #RRGGBB, not {value}."))
}

fn colour_or_none(key: &str, value: &str) -> Result<Option<sp_model::Rgba>, String> {
    if matches!(value.trim().to_lowercase().as_str(), "none" | "off" | "reset") {
        return Ok(None);
    }
    colour(key, value).map(Some)
}

fn plain(word: &str) -> String {
    word.trim().to_lowercase().replace(['-', ' '], "_")
}

/// A shape by its name (`right_triangle`, `Right Triangle`).
pub fn shape_named(typed: &str) -> Option<sp_model::Shape> {
    sp_model::Shape::ALL.into_iter().find(|shape| plain(shape.name()) == plain(typed))
}

fn fit_named(key: &str, value: &str) -> Result<sp_model::ImageFit, String> {
    sp_model::ImageFit::ALL
        .into_iter()
        .find(|fit| plain(fit.name()) == plain(value))
        .ok_or_else(|| format!("{key} is fit, fill or stretch, not {value}."))
}

fn effect_named(key: &str, value: &str) -> Result<Option<sp_model::BuildEffect>, String> {
    match plain(value).as_str() {
        "none" | "off" => Ok(None),
        "dissolve" => Ok(Some(sp_model::BuildEffect::Dissolve)),
        "fly" => Ok(Some(sp_model::BuildEffect::Fly)),
        "zoom" => Ok(Some(sp_model::BuildEffect::Zoom)),
        _ => Err(format!("{key} is none, dissolve, fly or zoom, not {value}.")),
    }
}

fn side_named(key: &str, value: &str) -> Result<sp_model::Direction, String> {
    use sp_model::Direction;
    match plain(value).trim_start_matches("from_") {
        "left" => Ok(Direction::FromLeft),
        "right" => Ok(Direction::FromRight),
        "top" => Ok(Direction::FromTop),
        "bottom" => Ok(Direction::FromBottom),
        _ => Err(format!("{key} is left, right, top or bottom, not {value}.")),
    }
}

/// A build key (`build_in…`, `build_out…`), as the inspector's Build tab sets it: an effect
/// chosen starts with the usual settings, or keeps the ones there; a build out always waits for
/// a click. `None` for a key that is no build's.
fn set_build(object: &mut Object, key: &str, value: &str) -> Option<Result<String, String>> {
    let (coming_in, rest) = match (key.strip_prefix("build_in"), key.strip_prefix("build_out")) {
        (Some(rest), _) => (true, rest),
        (_, Some(rest)) => (false, rest),
        _ => return None,
    };
    let is_text = matches!(object.kind, ObjectKind::Text { .. });
    let slot = if coming_in { &mut object.build_in } else { &mut object.build_out };
    let which = if coming_in { "build in" } else { "build out" };
    if rest.is_empty() {
        return Some(effect_named(key, value).map(|effect| {
            *slot = effect.map(|effect| {
                let was = slot.unwrap_or(sp_model::Build::of(effect));
                sp_model::Build { effect, on_click: !coming_in || (slot.is_some() && was.on_click), ..was }
            });
            match effect {
                Some(effect) => format!("{which} {}", effect.name(coming_in)),
                None => format!("no {which}"),
            }
        }));
    }
    let Some(build) = slot.as_mut() else {
        return Some(Err(format!("{key}: choose its effect first (build_{}=dissolve|fly|zoom).", &which[6..])));
    };
    Some((|| {
        Ok(match rest {
            "_side" => {
                build.direction = side_named(key, value)?;
                format!("{which} {}", build.direction.name())
            }
            "_seconds" => {
                build.seconds = number(key, value, 0.0, 10.0)?;
                format!("{which} {} s", build.seconds)
            }
            "_delay" => {
                build.delay = number(key, value, 0.0, 30.0)?;
                format!("{which} after {} s", build.delay)
            }
            "_start" if coming_in => {
                build.on_click = match plain(value).as_str() {
                    "click" | "on_click" => true,
                    "slide" | "with_slide" => false,
                    _ => return Err(format!("{key} is slide or click, not {value}.")),
                };
                format!("{which} {}", if build.on_click { "on a click" } else { "with the slide" })
            }
            "_paragraphs" if coming_in && is_text => {
                build.by_paragraph = on_off(key, value)?;
                format!("{which} by paragraph {}", if build.by_paragraph { "on" } else { "off" })
            }
            _ => return Err(format!("{key} isn't a setting of a build. See: sp object keys")),
        })
    })())
}

/// Whether a target's objects come on and go off by builds, as the inspector's Animation tab is
/// shown for them: a slide's and a prop's, not a template's or a stage layout's.
pub fn has_builds(target: &Target) -> bool {
    matches!(target, Target::Slide { .. } | Target::Prop { .. })
}

/// The refusal of builds where a target's objects have none.
pub fn no_builds(target: &Target) -> String {
    format!("{} has no builds: objects come on and go off by builds on slides and props only.", target.noun())
}

/// Refuses build settings (`build_in…`, `build_out…`) for a target whose objects have no builds
/// (see [`has_builds`]).
pub fn builds_allowed(target: &Target, settings: &[String]) -> Result<(), String> {
    let asks = settings.iter().any(|setting| {
        setting.split_once('=').is_some_and(|(key, _)| {
            let key = plain(key);
            key.starts_with("build_in") || key.starts_with("build_out")
        })
    });
    if asks && !has_builds(target) { Err(no_builds(target)) } else { Ok(()) }
}

/// How `object build` is typed after its object.
pub const BUILD_WORDS: &str = "in|out [none|dissolve|fly|zoom] [side=left|right|top|bottom] [seconds=0-10] \
                               [delay=0-30] [start=slide|click] [paragraphs=on|off]";

/// `object build`'s words, `in|out [EFFECT] [key=value…]`, as the settings [`set`] takes: each key
/// the build's own (`side=left` coming in is `build_in_side=left`). With no effect, the build there
/// keeps its own and takes the settings.
pub fn build_settings(words: &[String]) -> Result<Vec<String>, String> {
    let [which, rest @ ..] = words else { return Err(BUILD_WORDS.to_owned()) };
    let which = match plain(which).as_str() {
        "in" => "build_in",
        "out" => "build_out",
        _ => return Err(BUILD_WORDS.to_owned()),
    };
    let mut settings = Vec::new();
    let mut rest = rest;
    if let [effect, more @ ..] = rest
        && !is_setting(effect)
    {
        settings.push(format!("{which}={effect}"));
        rest = more;
    }
    for setting in rest {
        let (key, value) = setting.split_once('=').ok_or_else(|| BUILD_WORDS.to_owned())?;
        settings.push(format!("{which}_{}={value}", plain(key)));
    }
    if settings.is_empty() {
        return Err(BUILD_WORDS.to_owned());
    }
    Ok(settings)
}

fn side_word(side: sp_model::Direction) -> &'static str {
    match side {
        sp_model::Direction::FromLeft => "left",
        sp_model::Direction::FromRight => "right",
        sp_model::Direction::FromTop => "top",
        sp_model::Direction::FromBottom => "bottom",
    }
}

fn effect_word(effect: sp_model::BuildEffect) -> &'static str {
    match effect {
        sp_model::BuildEffect::Dissolve => "dissolve",
        sp_model::BuildEffect::Fly => "fly",
        sp_model::BuildEffect::Zoom => "zoom",
    }
}

/// A build as data, in the words `object build` takes; `null` for none.
pub fn build_data(build: Option<sp_model::Build>, coming_in: bool) -> Value {
    let Some(build) = build else { return Value::Null };
    let mut data = json!({
        "effect": effect_word(build.effect),
        "seconds": build.seconds,
        "delay": build.delay,
        // A build out always waits for a click.
        "start": if build.on_click || !coming_in { "click" } else { "slide" },
    });
    if build.effect == sp_model::BuildEffect::Fly {
        data["side"] = json!(side_word(build.direction));
    }
    if coming_in {
        data["paragraphs"] = json!(build.by_paragraph);
    }
    data
}

/// What a build does, as the Animation tab says it under its row: `Dissolve, on a click of Next,
/// over 0.6 s.`, or what happens with none.
pub fn build_said(build: Option<sp_model::Build>, coming_in: bool) -> String {
    let Some(build) = build else {
        return (if coming_in { "shows with the slide, at once" } else { "stays until the slide changes" }).to_owned();
    };
    let mut parts = vec![build.effect.name(coming_in).to_owned()];
    if build.effect == sp_model::BuildEffect::Fly {
        let side = side_word(build.direction);
        parts[0] = format!("{} {} {side}", parts[0], if coming_in { "from" } else { "to" });
    }
    parts.push(
        match (coming_in, build.on_click) {
            (true, true) => "on a click of Next",
            (true, false) => "with the slide",
            (false, _) => "when Next is clicked",
        }
        .to_owned(),
    );
    if coming_in && build.by_paragraph {
        parts.push("a paragraph at a time".to_owned());
    }
    parts.push(format!("over {} s", build.seconds));
    if build.delay > 0.0 {
        parts.push(format!("after {} s", build.delay));
    }
    parts.join(", ")
}

/// The order clicks of Next set a slide's builds going in, as the Animation tab's Click order
/// lists it: each object's build in that waits for a click (one for each paragraph of one that
/// comes a paragraph at a time), in the objects' order from the bottom, then each build out. Each
/// step in words, and as data.
pub fn click_order(slide: &sp_model::Slide) -> (Vec<String>, Vec<Value>) {
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for (step, (at, coming_in)) in slide.click_steps().into_iter().enumerate() {
        let Some(object) = slide.objects.get(at) else { continue };
        let Some(build) = (if coming_in { object.build_in } else { object.build_out }) else { continue };
        let name = crate::slide_cli::object_name(object);
        let which = if coming_in { "in" } else { "out" };
        lines.push(format!("{:>2}. {name}: {} ({which})", step + 1, build.effect.name(coming_in)));
        data.push(json!({
            "step": step + 1,
            "number": at + 1,
            "id": object.id.to_string(),
            "name": name,
            "build": which,
            "effect": effect_word(build.effect),
        }));
    }
    (lines, data)
}

/// Changes an object's settings as the inspector's tabs change them (see [`SET_KEYS`]), and says
/// each change. `place` is where it sits now, for a box that follows its theme's place.
pub fn set(object: &mut Object, place: SlideRect, settings: &[String]) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    let mut frame = Vec::new();
    let mut style = Vec::new();
    let is_text = matches!(object.kind, ObjectKind::Text { .. });
    for setting in settings {
        let Some((key, value)) = setting.split_once('=') else {
            // `reset` alone: the words' look goes back to the theme's.
            if is_text {
                style.push(setting.clone());
                continue;
            }
            return Err(format!("{setting}: write each setting as key=value. See: sp object keys"));
        };
        let key = plain(key);
        if let Some(done) = set_build(object, &key, value) {
            said.push(done?);
            continue;
        }
        let kind = kind_word(object);
        match (key.as_str(), &mut object.kind) {
            ("x" | "y" | "w" | "h" | "width" | "height", _) => frame.push(setting.clone()),
            ("name", _) => {
                let name = value.trim();
                if name.is_empty() {
                    return Err("An object's name can't be empty.".to_owned());
                }
                object.name = crate::editor::typed_object_name(object, name);
                said.push(format!("named {name}"));
            }
            ("rotation", _) => {
                object.rotation = number(&key, value, -360.0, 360.0)?;
                said.push(format!("turned {}°", object.rotation));
            }
            ("opacity", _) => {
                object.opacity = number(&key, value, 0.0, 100.0)? / 100.0;
                said.push(format!("opacity {:.0}%", object.opacity * 100.0));
            }
            ("behind", _) | ("fill", ObjectKind::Shape { .. }) => {
                object.fill = colour_or_none(&key, value)?;
                said.push(format!("{key} {}", if object.fill.is_some() { value.trim() } else { "none" }));
            }
            ("gradient", _) => {
                let kind = match plain(value).as_str() {
                    "none" | "off" => sp_model::GradientKind::None,
                    "linear" => sp_model::GradientKind::Linear,
                    "radial" => sp_model::GradientKind::Radial,
                    _ => return Err(format!("gradient is none, linear or radial, not {value}.")),
                };
                object.gradient = (kind != sp_model::GradientKind::None)
                    .then(|| sp_model::Gradient { kind, ..object.gradient.unwrap_or_default() });
                said.push(format!("gradient {}", plain(value)));
            }
            ("gradient_to" | "gradient_angle", _) => {
                let mut gradient = object.gradient.unwrap_or(sp_model::Gradient {
                    kind: sp_model::GradientKind::Linear,
                    ..sp_model::Gradient::default()
                });
                if key == "gradient_to" {
                    gradient.to = colour(&key, value)?;
                } else {
                    gradient.angle = number(&key, value, 0.0, 360.0)?;
                }
                object.gradient = Some(gradient);
                said.push(format!("{key} {}", value.trim()));
            }
            ("stroke", _) => {
                let width = if matches!(plain(value).as_str(), "off" | "none") {
                    0.0
                } else {
                    number(&key, value, 0.0, 100.0)?
                };
                let color = object.stroke.map_or(sp_model::Rgba::WHITE, |stroke| stroke.color);
                object.stroke = (width > 0.0).then_some(sp_model::StrokeLook { width, color });
                said.push(if width > 0.0 { format!("stroke {width}") } else { "no stroke".to_owned() });
            }
            ("stroke_color" | "stroke_colour", _) => {
                let width = object.stroke.map_or(BOX_OUTLINE, |stroke| stroke.width);
                object.stroke = Some(sp_model::StrokeLook { width, color: colour(&key, value)? });
                said.push(format!("stroke colour {}", value.trim()));
            }
            ("box_shadow", _) => {
                object.shadow = on_off(&key, value)?.then(|| object.shadow.unwrap_or(BOX_SHADOW));
                said.push(format!("box shadow {}", if object.shadow.is_some() { "on" } else { "off" }));
            }
            (
                "box_shadow_color" | "box_shadow_colour" | "box_shadow_opacity" | "box_shadow_angle"
                | "box_shadow_offset" | "box_shadow_blur",
                _,
            ) => {
                let mut shadow = object.shadow.unwrap_or(BOX_SHADOW);
                match key.as_str() {
                    "box_shadow_opacity" => shadow.opacity = number(&key, value, 0.0, 100.0)? / 100.0,
                    "box_shadow_angle" => shadow.angle = number(&key, value, 0.0, 360.0)?,
                    "box_shadow_offset" => shadow.offset = number(&key, value, 0.0, 200.0)?,
                    "box_shadow_blur" => shadow.blur = number(&key, value, 0.0, 200.0)?,
                    _ => shadow.color = colour(&key, value)?,
                }
                object.shadow = Some(shadow);
                said.push(format!("{} {}", key.replace('_', " "), value.trim()));
            }
            ("flip_h", _) => {
                object.flip_h = on_off(&key, value)?;
                said.push(format!("flipped across {}", if object.flip_h { "on" } else { "off" }));
            }
            ("flip_v", _) => {
                object.flip_v = on_off(&key, value)?;
                said.push(format!("flipped down {}", if object.flip_v { "on" } else { "off" }));
            }
            ("hidden", _) => {
                object.hidden = on_off(&key, value)?;
                said.push((if object.hidden { "hidden" } else { "shown" }).to_owned());
            }
            ("locked", _) => {
                object.locked = on_off(&key, value)?;
                said.push((if object.locked { "locked" } else { "unlocked" }).to_owned());
            }
            ("text" | "words", ObjectKind::Text { text, spans, .. }) if object.link.is_none() => {
                let words = value.replace("\\n", "\n");
                sp_model::edit_text(text, spans, 0, usize::MAX, &words);
                said.push(format!("says \"{}\"", words.replace('\n', " / ")));
            }
            ("shape", ObjectKind::Shape { shape, .. }) => {
                let was = *shape;
                let to = shape_named(value).ok_or_else(|| {
                    let names: Vec<String> = sp_model::Shape::ALL.iter().map(|shape| plain(shape.name())).collect();
                    format!("shape is one of {}, not {value}.", names.join(", "))
                })?;
                object.kind.set_shape(to);
                crate::inspector::follow_shape_name(object, was);
                said.push(format!("shape {}", to.name()));
            }
            ("corners", ObjectKind::Shape { shape, .. }) => {
                if !shape.is_rectangle() {
                    return Err("Only a rectangle has corners to round.".to_owned());
                }
                let share = number(&key, value, 0.0, 100.0)? / 100.0;
                object.kind.set_corner(share * sp_model::Shape::CORNER_MOST);
                said.push(format!("corners {}%", value.trim()));
            }
            ("fit", ObjectKind::Image { fit, .. }) => {
                *fit = fit_named(&key, value)?;
                said.push(format!("fits {}", fit.name()));
            }
            ("url", ObjectKind::Web { url }) => {
                let address = crate::service_cli::slide_web_address(value);
                if let Some(refused) = crate::service_cli::slide_web_refused(&address) {
                    return Err(refused);
                }
                said.push(match crate::slide_cli::costly_web_label(&address) {
                    Some(label) => format!("shows {label}"),
                    None => format!("shows the web page {address}"),
                });
                *url = address;
            }
            ("source", ObjectKind::Ndi { source, .. }) => {
                *source = value.trim().to_owned();
                said.push(format!("source {}", value.trim()));
            }
            ("scaling", ObjectKind::Ndi { scaling, .. } | ObjectKind::Mirror { scaling }) => {
                *scaling = fit_named(&key, value)?;
                said.push(format!("fits {}", scaling.name()));
            }
            ("quality", ObjectKind::Ndi { quality, .. }) => {
                *quality = match plain(value).as_str() {
                    "full" => sp_model::NdiQuality::Full,
                    "light" => sp_model::NdiQuality::Light,
                    _ => return Err(format!("quality is full or light, not {value}.")),
                };
                said.push(format!("{} quality", quality.name()));
            }
            ("sound", ObjectKind::Ndi { sound, .. }) => {
                *sound = on_off(&key, value)?;
                said.push(format!("sound {}", if *sound { "on" } else { "off" }));
            }
            (_, ObjectKind::Text { .. }) => style.push(setting.clone()),
            _ => return Err(format!("{key} isn't a setting of a {kind} object. See: sp object keys")),
        }
    }
    if !frame.is_empty() {
        let at = crate::slide_cli::set_frame(object.frame.unwrap_or(place), &frame)?;
        object.frame = Some(at);
        said.push(format!("at x={:.0} y={:.0} w={:.0} h={:.0}", at.x, at.y, at.w, at.h));
    }
    if !style.is_empty() {
        if object.link.is_some() && style.iter().any(|setting| plain(setting).starts_with("text=")) {
            return Err("A linked box shows what it is linked to: it has no words of its own to set.".to_owned());
        }
        let ObjectKind::Text { style: look, .. } = &mut object.kind else { unreachable!("only text objects") };
        said.extend(crate::slide_cli::apply_settings(look, &style)?);
    }
    Ok(said)
}

/// The place in the editors' Objects list (front first: how many rows are above it, before it
/// moves) that takes an object to number `to` (from 1, the bottom one), from where it is.
pub fn slot_for(count: usize, from: usize, to: usize) -> usize {
    let row_from = count - 1 - from;
    let row_to = count - to.clamp(1, count);
    if row_to > row_from { row_to + 1 } else { row_to }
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
        // Every way of writing the key that `set` takes as `url` is asked for here too.
        for typed in ["url=example.org", "URL=example.org", " url=example.org", "url =example.org", "Url\t=example.org"]
        {
            assert!(asks(&["object", "set", "prop", "Welcome", "Page", typed]), "{typed:?}");
            assert!(asks(&["object", "add", "prop", "Welcome", "ndi", typed]), "{typed:?}");
            let mut page = Object::shape(sp_model::Shape::Rectangle);
            page.kind = ObjectKind::Web { url: String::new() };
            let place = SlideRect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
            assert!(set(&mut page, place, &words(&[typed])).is_ok(), "{typed:?}");
            assert_eq!(page.kind, ObjectKind::Web { url: "https://example.org".to_owned() }, "{typed:?}");
        }
        // And what `set` takes as another key isn't.
        for typed in ["urls=example.org", "x=10", "text=url=example.org", "my_url=example.org"] {
            assert!(!asks(&["object", "set", "prop", "Welcome", "Page", typed]), "{typed:?}");
        }
    }

    /// `object set` changes what the inspector's tabs change, each by its key, and says each.
    #[test]
    fn settings_change_an_object_as_the_inspector_does() {
        let place = SlideRect { x: 100.0, y: 100.0, w: 400.0, h: 300.0 };
        let mut bar = Object::shape(Shape::Rectangle);
        let own = bar.frame.expect("a shape has its own box");
        let said = set(
            &mut bar,
            place,
            &words(&[
                "fill=#c00000",
                "corners=50",
                "x=10",
                "w=800",
                "rotation=15",
                "opacity=80",
                "box_shadow=on",
                "stroke_color=#ffffff",
                "build_in=dissolve",
                "build_in_seconds=2",
            ]),
        )
        .expect("each is a setting of a shape");
        assert_eq!(bar.fill, crate::slide_cli::parse_color("#c00000"));
        assert_eq!(bar.frame, Some(SlideRect { x: 10.0, w: 800.0, ..own }), "the rest of its box kept");
        // A box that follows its theme's place takes it as its own, then the change.
        let mut follows = Object::text(Role::primary(), "Hello");
        set(&mut follows, place, &words(&["y=40"])).expect("a place");
        assert_eq!(follows.frame, Some(SlideRect { y: 40.0, ..place }));
        assert_eq!(bar.rotation, 15.0);
        assert!((bar.opacity - 0.8).abs() < 1e-6);
        assert_eq!(bar.shadow, Some(BOX_SHADOW), "a shadow switched on starts as the inspector's does");
        assert_eq!(bar.stroke.map(|stroke| stroke.width), Some(BOX_OUTLINE));
        let build = bar.build_in.expect("a build in");
        assert_eq!((build.effect, build.seconds, build.on_click), (sp_model::BuildEffect::Dissolve, 2.0, false));
        assert!(said.iter().any(|line| line == "corners 50%"), "{said:?}");
        // A star has no corners, and a shape no address (`object set` then keeps nothing: the
        // draft it changed is thrown away).
        assert!(set(&mut bar.clone(), place, &words(&["shape=star", "corners=10"])).is_err());
        let mut star = Object::shape(Shape::Star);
        assert!(set(&mut star, place, &words(&["corners=10"])).unwrap_err().contains("Only a rectangle"));
        assert!(
            set(&mut star, place, &words(&["url=example.org"])).unwrap_err().contains("isn't a setting of a shape")
        );
        assert!(
            set(&mut star, place, &words(&["build_out_seconds=2"])).unwrap_err().contains("choose its effect first")
        );
        assert_eq!(set(&mut bar.clone(), place, &words(&["shape=ellipse"])).map(|said| said.len()), Ok(1));
        // A text box: its words, and every slide style key.
        let mut title = Object::text(Role::primary(), "Hello");
        set(&mut title, place, &words(&["text=Good\\nmorning", "size=90", "align=left"]))
            .expect("a text box's settings");
        let ObjectKind::Text { text, style, .. } = &title.kind else { unreachable!() };
        assert_eq!(text, "Good\nmorning");
        assert_eq!(style.size, Some(90.0));
        assert!(set(&mut title, place, &words(&["size=nine"])).is_err());
    }

    /// `object build`'s words are the Animation tab's settings, as `set` takes them; and builds are
    /// refused where the tab isn't shown (a template's and a stage layout's objects).
    #[test]
    fn a_build_is_set_as_the_animation_tab_sets_it_on_slides_and_props_only() {
        let settings = build_settings(&words(&["in", "fly", "side=left", "Seconds=1", "start=click"])).expect("words");
        assert_eq!(
            settings,
            words(&["build_in=fly", "build_in_side=left", "build_in_seconds=1", "build_in_start=click"])
        );
        assert_eq!(build_settings(&words(&["OUT", "delay=2"])), Ok(words(&["build_out_delay=2"])));
        assert!(build_settings(&words(&["in"])).is_err());
        assert!(build_settings(&words(&["sideways", "fly"])).is_err());
        let place = SlideRect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let mut sun = Object::shape(Shape::Star);
        set(&mut sun, place, &settings).expect("a build in");
        let build = sun.build_in.expect("a build in");
        assert_eq!(
            (build.effect, build.direction, build.seconds, build.on_click),
            (sp_model::BuildEffect::Fly, sp_model::Direction::FromLeft, 1.0, true)
        );
        assert_eq!(build_said(sun.build_in, true), "Fly In from left, on a click of Next, over 1 s");
        assert_eq!(build_said(None, false), "stays until the slide changes");
        assert_eq!(build_data(sun.build_in, true)["side"], "left");
        assert_eq!(build_data(sun.build_in, true)["start"], "click");
        // A build out waits for a click, always; a build out has no start of its own.
        set(&mut sun, place, &build_settings(&words(&["out", "dissolve"])).expect("words")).expect("a build out");
        assert_eq!(build_data(sun.build_out, false)["start"], "click");
        assert!(set(&mut sun, place, &words(&["build_out_start=slide"])).is_err());
        // The order clicks set them going: the build in on a click, then the build out.
        let mut title = Object::text(Role::primary(), "Hello");
        title.build_in = Some(sp_model::Build::of(sp_model::BuildEffect::Dissolve));
        let slide = sp_model::Slide::new(vec![title, sun]);
        let (order, steps) = click_order(&slide);
        assert_eq!(order.len(), 2, "{order:?}");
        assert_eq!(steps[0]["number"], 2);
        assert_eq!(steps[0]["build"], "in");
        assert_eq!(steps[1]["build"], "out");
        // Builds only where the tab is.
        let prop = Target::Prop { prop: "Welcome".into() };
        let stage = Target::StageLayout { layout: "Band".into() };
        assert_eq!(builds_allowed(&prop, &words(&["build_in=fly"])), Ok(()));
        assert!(builds_allowed(&stage, &words(&["build_in=fly"])).unwrap_err().contains("has no builds"));
        assert!(builds_allowed(&stage, &words(&["Build_Out_Seconds=2"])).is_err());
        assert_eq!(builds_allowed(&stage, &words(&["opacity=50", "text=build_in=x"])), Ok(()));
    }

    /// A place in the editors' Objects list (front first, counted before the move) that takes an
    /// object to each number from the bottom, from each place, as `move_in_stack` moves it.
    #[test]
    fn an_object_goes_to_the_number_asked_for() {
        let count = 5;
        for from in 0..count {
            for to in 1..=count {
                let slot = slot_for(count, from, to);
                // `move_in_stack`'s own steps, on the list front first.
                let mut list: Vec<usize> = (0..count).rev().collect();
                let row = list.iter().position(|&at| at == from).expect("there");
                let moved_to = if slot > row { slot - 1 } else { slot }.min(count - 1);
                let object = list.remove(row);
                list.insert(moved_to, object);
                list.reverse();
                assert_eq!(list.iter().position(|&at| at == from), Some(to - 1), "from {from} to number {to}");
            }
        }
    }
}
