//! Songs kept one to a file as a JSON object: `slides` by their ids, each with its `items` (text
//! boxes of `lines` of pieces of `text`), and `layouts`, the orders the slides are shown in. A
//! slide with `children` and the slides they name are one part of the song, under the first one's
//! `group`. `meta` has the song's details, and `media` the pictures and videos behind its slides,
//! by their ids.
//!
//! From the format's published page, written for people who make such files, and from nothing
//! else. What that page doesn't name is counted here as unknown, by its name in the file; a file
//! that isn't one object with slides is refused as a form not known.
//!
//! The file isn't trusted: how much JSON is made of it is held down before it is read, and the
//! slides and their text are added up before they are made, as one slide can be in many parts.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::carried::{CarriedFile, CarriedSong, LeftKind};
use crate::pro_file::frame_of;
use crate::reading::{MOST_IN_ORDER, MOST_SLIDES, MOST_TEXT, Tally, one_line, short_name};
use crate::{
    AS_SUNG, Arrangement, Group, NoWords, Object, ObjectKind, Presentation, Reason, Role, Slide, TextStyle, Uuid,
    group_color, parse_song_text, year_and_publisher,
};

/// The most values a file has: with each a few dozen bytes in memory, however small in the file.
const MOST_VALUES: usize = 1_000_000;
/// The most orders a song has, and the most text boxes a slide.
const MOST_LAYOUTS: usize = 50;
const MOST_BOXES: usize = 100;
/// The longest path a picture has. Longer, it is the picture itself, written out as text.
const LONGEST_PATH: usize = 4_096;

type Fields = Map<String, Value>;

/// Whether the first part of a file begins such a song: an object that names its layout and its
/// times. `false` when they come later than `head`.
pub fn begins_as_json_show(head: &str) -> bool {
    head.trim_start().starts_with('{') && ["\"activeLayout\"", "\"timestamps\""].iter().all(|name| head.contains(name))
}

/// Reads a song from its file's text. `key` names it in its library, `file_title` is its title
/// when the file gives none. An error is about the file: damaged, or not such a song.
pub fn read_json_show(text: &str, key: &str, file_title: &str) -> Result<CarriedSong, Reason> {
    if text.bytes().filter(|byte| matches!(byte, b',' | b'[' | b'{')).count() > MOST_VALUES {
        return Err(Reason::DocumentTooLarge);
    }
    // (serde_json refuses values nested deeper than 128.)
    let value: Value = serde_json::from_str(text).map_err(|_| Reason::DocumentDamaged)?;
    let show = value.as_object().ok_or(Reason::UnknownForm)?;
    let slides = show.get("slides").and_then(Value::as_object).ok_or(Reason::UnknownForm)?;
    Ok(read_show(show, slides, key, file_title))
}

fn read_show(show: &Fields, slides: &Fields, key: &str, file_title: &str) -> CarriedSong {
    let mut tally = Tally::default();
    for (name, value) in show {
        match name.as_str() {
            // (When it was made and used says nothing of the song.)
            "name" | "slides" | "layouts" | "media" | "meta" | "timestamps" => {}
            "category" => tally.add(LeftKind::Notes, usize::from(filled(value))),
            "settings" => {
                for (name, value) in fields(value) {
                    match name.as_str() {
                        "activeLayout" => {}
                        "template" => tally.add(LeftKind::Looks, usize::from(filled(value))),
                        _ => unknown(name, value, &mut tally),
                    }
                }
            }
            _ => unknown(name, value, &mut tally),
        }
    }
    let mut song = parse_song_text("", "");
    let mut title = show.get("name").map(said).unwrap_or_default();
    details(show, &mut song, &mut title, &mut tally);
    if title.is_empty() {
        title = one_line(file_title);
    }
    song.title.clone_from(&title);

    let mut making =
        Making { slides, tally, song, made: HashMap::new(), used: HashSet::new(), has_words: false, count: 0, text: 0 };
    let made = making.make(show);
    let Making { mut tally, mut song, made: groups, .. } = making;
    let song_or_why = match made {
        Err(why) => Err(why),
        Ok(_) if has_broken_letters(&song) => Err(NoWords::Letters),
        Ok(layouts) => {
            let behind = pictures(show, &layouts, &groups, &song, &mut tally);
            song.decode_lyric_references();
            Ok((song, behind))
        }
    };
    let (song, behind) = match song_or_why {
        Ok((song, behind)) => (Ok(song), behind),
        Err(why) => (Err(why), Vec::new()),
    };
    CarriedSong {
        key: key.to_owned(),
        library: None,
        title,
        song,
        behind,
        boxes: Vec::new(),
        wordless: Vec::new(),
        left: tally.done(),
    }
}

/// The song's details, from `meta`; its title too, when the show has no name.
fn details(show: &Fields, song: &mut Presentation, title: &mut String, tally: &mut Tally) {
    let empty = Fields::new();
    let meta = show.get("meta").and_then(Value::as_object).unwrap_or(&empty);
    let detail = |name: &str| meta.get(name).map(said).unwrap_or_default();
    let (year, owner) = year_and_publisher(&detail("copyright"));
    let copyright = &mut song.copyright;
    copyright.artist = detail("artist");
    copyright.author = detail("author");
    copyright.publisher = detail("publisher");
    copyright.year = detail("year");
    copyright.ccli_song = detail("CCLI").chars().filter(char::is_ascii_digit).take(20).collect();
    // The composer is an author of the song, as in the other songs read.
    let composer = detail("composer");
    if copyright.author.is_empty() {
        copyright.author = composer;
    } else if !composer.is_empty() && composer != copyright.author {
        copyright.author = format!("{}, {composer}", copyright.author);
    }
    // The copyright line has a year and an owner of its own: they stand where the song has none.
    for (from_line, into) in [(year, &mut copyright.year), (owner, &mut copyright.publisher)] {
        if into.is_empty() {
            *into = from_line;
        } else if !from_line.is_empty() && from_line != *into {
            tally.add(LeftKind::Notes, 1);
        }
    }
    for (name, value) in meta {
        match name.as_str() {
            "artist" | "author" | "composer" | "publisher" | "copyright" | "year" | "CCLI" => {}
            "title" => {
                let other = said(value);
                if title.is_empty() {
                    *title = other;
                } else if !other.is_empty() && other != *title {
                    tally.add(LeftKind::Notes, 1);
                }
            }
            "key" => tally.add(LeftKind::Chords, usize::from(filled(value))),
            // The song's number, and details of the person's own.
            _ => tally.add(LeftKind::Notes, usize::from(filled(value))),
        }
    }
}

/// A layout's slides, as the ids it names and the picture behind each.
type Shown<'a> = Vec<(&'a str, Option<&'a str>)>;

/// A song being made of a show's slides.
struct Making<'a> {
    slides: &'a Fields,
    tally: Tally,
    song: Presentation,
    /// The part each slide begins, by the slide's id.
    made: HashMap<&'a str, Uuid>,
    /// The slides that are in a part.
    used: HashSet<&'a str>,
    has_words: bool,
    count: usize,
    text: usize,
}

impl<'a> Making<'a> {
    /// Makes the song's groups and orders; gives what each layout shows, the chosen one first.
    fn make(&mut self, show: &'a Fields) -> Result<Vec<Shown<'a>>, NoWords> {
        let chosen = show.get("settings").and_then(|settings| settings.get("activeLayout")).and_then(Value::as_str);
        let mut layouts: Vec<(&String, &Value)> =
            show.get("layouts").and_then(Value::as_object).into_iter().flatten().collect();
        layouts.sort_by_key(|(id, _)| Some(id.as_str()) != chosen);
        self.tally.add(LeftKind::Cut, layouts.len().saturating_sub(MOST_LAYOUTS));
        layouts.truncate(MOST_LAYOUTS);
        let mut shown = Vec::new();
        let mut orders: Vec<Arrangement> = Vec::new();
        for (_, layout) in layouts {
            let (name, slides) = self.layout(layout);
            let mut order = Vec::new();
            for &(id, _) in &slides {
                match self.group(id)? {
                    Some(group) => order.push(group),
                    None => self.tally.named(LeftKind::Unknown, "slides"),
                }
            }
            shown.push(slides);
            if !order.is_empty() {
                let name = if name.is_empty() { AS_SUNG.to_owned() } else { name };
                orders.push(Arrangement { id: Uuid::new_v4(), name, groups: order, auto: false });
            }
        }
        // The parts no layout shows, after the others; then slides that are only each other's.
        let children: HashSet<&str> = self.slides.values().flat_map(children_of).collect();
        let slides = self.slides;
        for only_first in [true, false] {
            for id in slides.keys() {
                if !self.used.contains(id.as_str()) && !(only_first && children.contains(id.as_str())) {
                    self.group(id)?;
                }
            }
        }
        if !self.has_words {
            return Err(NoWords::Empty);
        }
        // One layout that shows the parts as they are written is no order of its own.
        let written = |order: &Arrangement| order.groups.iter().eq(self.song.groups.iter().map(|group| &group.id));
        if orders.len() > 1 || !orders.iter().all(written) {
            self.song.arrangement = orders.first().map(|order| order.id);
            self.song.arrangements = orders;
        }
        Ok(shown)
    }

    /// A layout's name, and what it shows.
    fn layout(&mut self, layout: &'a Value) -> (String, Shown<'a>) {
        let mut name = String::new();
        let mut shown = Vec::new();
        for (field, value) in fields(layout) {
            match field.as_str() {
                "name" => name = short_name(value.as_str().unwrap_or_default()),
                "notes" => self.tally.add(LeftKind::Notes, usize::from(filled(value))),
                "slides" => {
                    let all = list(value);
                    self.tally.add(LeftKind::Cut, all.len().saturating_sub(MOST_IN_ORDER));
                    shown = all.iter().take(MOST_IN_ORDER).map(|slide| self.cue(slide)).collect();
                }
                _ => unknown(field, value, &mut self.tally),
            }
        }
        (name, shown)
    }

    /// One slide of a layout: its id, and the picture behind it.
    fn cue(&mut self, cue: &'a Value) -> (&'a str, Option<&'a str>) {
        let mut background = None;
        for (field, value) in fields(cue) {
            match field.as_str() {
                "id" => {}
                "background" => background = value.as_str().filter(|id| !id.is_empty()),
                "overlays" => self.tally.add(LeftKind::Boxes, how_many(value)),
                "audio" => self.tally.add(LeftKind::Sounds, how_many(value)),
                "actions" => self.tally.add(LeftKind::Actions, how_many(value)),
                _ => unknown(field, value, &mut self.tally),
            }
        }
        (cue.get("id").and_then(Value::as_str).unwrap_or_default(), background)
    }

    /// The part that begins with a slide, made the first time; `None` when there is no such slide.
    fn group(&mut self, id: &'a str) -> Result<Option<Uuid>, NoWords> {
        if let Some(group) = self.made.get(id) {
            return Ok(Some(*group));
        }
        let Some(first) = self.slides.get(id) else { return Ok(None) };
        self.used.insert(id);
        let mut slides = vec![self.slide(first, false)?];
        for child in children_of(first) {
            let Some(slide) = self.slides.get(child) else {
                self.tally.named(LeftKind::Unknown, "children");
                continue;
            };
            self.used.insert(child);
            slides.push(self.slide(slide, true)?);
        }
        let name = short_name(first.get("group").and_then(Value::as_str).unwrap_or_default());
        let group = Group { id: Uuid::new_v4(), color: group_color(&name), name, slides };
        self.made.insert(id, group.id);
        let id = group.id;
        self.song.groups.push(group);
        Ok(Some(id))
    }

    fn slide(&mut self, slide: &'a Value, is_child: bool) -> Result<Slide, NoWords> {
        self.count += 1;
        if self.count > MOST_SLIDES {
            return Err(NoWords::TooLong);
        }
        let mut made = Slide::new(Vec::new());
        let mut size = [f64::from(crate::SLIDE_WIDTH), f64::from(crate::SLIDE_HEIGHT)];
        for (field, value) in fields(slide) {
            match field.as_str() {
                // (Its colour is for the program's own list of slides, as a group's is here.)
                "items" | "color" => {}
                // A child has no part and no children of its own.
                "group" | "children" if !is_child => {}
                "notes" => {
                    if let Some(notes) = value.as_str().filter(|notes| !notes.trim().is_empty()) {
                        self.weigh(notes)?;
                        made.notes = Some(notes.trim().to_owned());
                    }
                }
                "settings" => {
                    for (field, value) in fields(value) {
                        match field.as_str() {
                            "resolution" => size = resolution(value).unwrap_or(size),
                            "color" => self.tally.add(LeftKind::Looks, usize::from(filled(value))),
                            _ => unknown(field, value, &mut self.tally),
                        }
                    }
                }
                _ => unknown(field, value, &mut self.tally),
            }
        }
        let items = slide.get("items").map(list).unwrap_or_default();
        self.tally.add(LeftKind::Cut, items.len().saturating_sub(MOST_BOXES));
        let mut boxes = Vec::new();
        for item in items.iter().take(MOST_BOXES) {
            if let Some(words) = self.words(item)? {
                self.has_words = true;
                boxes.push((words, item));
            }
        }
        // The main words are the first box that isn't a translation; the first that is one goes
        // with them. Any other keeps its own place.
        let translated = |item: &Value| item.get("language").is_some_and(filled);
        let main = boxes.iter().position(|(_, item)| !translated(item)).or((!boxes.is_empty()).then_some(0));
        let translation = boxes.iter().enumerate().position(|(at, (_, item))| Some(at) != main && translated(item));
        for (at, (words, item)) in boxes.into_iter().enumerate() {
            made.objects.push(if Some(at) == main {
                Object::text(Role::primary(), words)
            } else if Some(at) == translation {
                Object::text(Role::translation(), words)
            } else {
                words_in_place(words, item, size)
            });
        }
        Ok(made)
    }

    /// The words of a text box; `None` for one without any, and for an item of another kind.
    fn words(&mut self, item: &Value) -> Result<Option<String>, NoWords> {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
        if !matches!(kind, "" | "text") {
            self.tally.named(LeftKind::Boxes, kind);
            return Ok(None);
        }
        for (field, value) in fields(item) {
            if !matches!(field.as_str(), "type" | "lines" | "style" | "align" | "language") {
                unknown(field, value, &mut self.tally);
            }
        }
        let mut words = String::new();
        for line in item.get("lines").map(list).unwrap_or_default() {
            for (field, value) in fields(line) {
                if !matches!(field.as_str(), "align" | "text") {
                    unknown(field, value, &mut self.tally);
                }
            }
            for piece in line.get("text").map(list).unwrap_or_default() {
                for (field, value) in fields(piece) {
                    if !matches!(field.as_str(), "value" | "style") {
                        unknown(field, value, &mut self.tally);
                    }
                }
                let value = piece.get("value").and_then(Value::as_str).unwrap_or_default();
                self.weigh(value)?;
                words.push_str(value);
            }
            words.push('\n');
        }
        let lines: Vec<String> = words.trim().lines().map(one_line).collect();
        Ok(Some(lines.join("\n")).filter(|words| !words.is_empty()))
    }

    /// Adds text to what the song holds.
    fn weigh(&mut self, text: &str) -> Result<(), NoWords> {
        self.text += text.trim().len();
        if self.text > MOST_TEXT { Err(NoWords::TooLong) } else { Ok(()) }
    }
}

/// The picture or video behind each slide, by the first layout that has one there.
fn pictures(
    show: &Fields,
    layouts: &[Shown],
    groups: &HashMap<&str, Uuid>,
    song: &Presentation,
    tally: &mut Tally,
) -> Vec<(Uuid, CarriedFile)> {
    let empty = Fields::new();
    let media = show.get("media").and_then(Value::as_object).unwrap_or(&empty);
    let first_slides: HashMap<Uuid, Uuid> =
        song.groups.iter().filter_map(|group| Some((group.id, group.slides.first()?.id))).collect();
    let mut behind: Vec<(Uuid, CarriedFile)> = Vec::new();
    let mut taken: HashMap<Uuid, &str> = HashMap::new();
    let mut used: HashSet<&str> = HashSet::new();
    for (slide, picture) in layouts.iter().flatten() {
        let Some(picture) = picture else { continue };
        let slide = groups.get(slide).and_then(|group| first_slides.get(group));
        let (Some(slide), Some(entry)) = (slide, media.get(*picture)) else {
            tally.add(LeftKind::Media, 1);
            continue;
        };
        let is_new = used.insert(picture);
        let name = short_name(entry.get("name").and_then(Value::as_str).unwrap_or_default());
        let path = entry.get("path").and_then(Value::as_str).unwrap_or_default().trim();
        if path.is_empty() || path.len() > LONGEST_PATH || path.starts_with("data:") {
            if is_new {
                tally.named(LeftKind::Media, &name);
            }
            continue;
        }
        if let Some(there) = taken.get(slide) {
            // Another picture, in another layout or further on: a slide has one.
            tally.add(LeftKind::Media, usize::from(there != picture));
            continue;
        }
        taken.insert(*slide, picture);
        behind.push((*slide, CarriedFile { path: PathBuf::from(path), name, looping: false }));
    }
    for (id, entry) in media {
        if !used.contains(id.as_str()) {
            tally.named(LeftKind::Media, entry.get("name").and_then(Value::as_str).unwrap_or_default());
        }
        for (field, value) in fields(entry) {
            if !matches!(field.as_str(), "path" | "name") {
                unknown(field, value, tally);
            }
        }
    }
    behind
}

/// A text box besides a slide's words, at its own place and in its own size of type. It has no
/// role, so no theme moves it.
fn words_in_place(words: String, item: &Value, size: [f64; 2]) -> Object {
    let style = item.get("style").and_then(Value::as_str).unwrap_or_default();
    let mut at = ["left", "top", "width", "height"].map(|name| pixels(style, name));
    // (Without a left or a top it is at the edge.)
    at[0] = at[0].or(Some(0.0));
    at[1] = at[1].or(Some(0.0));
    let bounds = match at {
        [Some(x), Some(y), Some(w), Some(h)] => Some([x, y, w, h]),
        _ => None,
    };
    let of_type = item.get("lines").map(list).unwrap_or_default().iter().find_map(|line| {
        list(line.get("text")?).iter().find_map(|piece| pixels(piece.get("style")?.as_str()?, "font-size"))
    });
    let scale = f64::from(crate::SLIDE_HEIGHT) / size[1];
    let own = of_type.map(|pixels| (pixels * scale).clamp(1.0, 1000.0) as f32);
    Object {
        name: "Text".to_owned(),
        role: None,
        frame: frame_of(bounds, size).or(Some(crate::WHOLE_SLIDE)),
        kind: ObjectKind::Text {
            text: words,
            style: TextStyle { size: own, ..TextStyle::default() },
            spans: Vec::new(),
        },
        ..Object::text(Role::primary(), "")
    }
}

/// A length in pixels out of a style ("top:120px;left:50px;").
fn pixels(style: &str, name: &str) -> Option<f64> {
    let value = style.split(';').find_map(|part| {
        let (key, value) = part.split_once(':')?;
        (key.trim() == name).then_some(value.trim())
    })?;
    value.strip_suffix("px")?.trim().parse().ok().filter(|pixels: &f64| pixels.is_finite())
}

fn resolution(value: &Value) -> Option<[f64; 2]> {
    let side = |name: &str| value.get(name)?.as_f64().filter(|side| (1.0..=100_000.0).contains(side));
    Some([side("width")?, side("height")?])
}

fn has_broken_letters(song: &Presentation) -> bool {
    let broken = |text: &str| text.contains(char::REPLACEMENT_CHARACTER);
    let mut objects = song.groups.iter().flat_map(|group| &group.slides).flat_map(|slide| &slide.objects);
    broken(&song.title) || objects.any(|object| matches!(&object.kind, ObjectKind::Text { text, .. } if broken(text)))
}

/// The ids of the slides that go on from this one, each once.
fn children_of(slide: &Value) -> Vec<&str> {
    let mut seen = HashSet::new();
    let ids = slide.get("children").map(list).unwrap_or_default().iter().filter_map(Value::as_str);
    ids.filter(|id| seen.insert(*id)).collect()
}

/// A detail as a line of text: one may be a number.
fn said(value: &Value) -> String {
    match value {
        Value::String(text) => one_line(text),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// Whether a value says anything.
fn filled(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => true,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
    }
}

fn unknown(name: &str, value: &Value, tally: &mut Tally) {
    if filled(value) {
        tally.named(LeftKind::Unknown, name);
    }
}

/// How many things a list or an object has; any other value that says something is one.
fn how_many(value: &Value) -> usize {
    match value {
        Value::Array(all) => all.len(),
        Value::Object(all) => all.len(),
        other => usize::from(filled(other)),
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn fields(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

#[cfg(test)]
mod tests;
