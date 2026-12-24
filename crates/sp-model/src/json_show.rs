//! Songs kept one to a file as a JSON object: `slides` by their ids, each with its `items` (text
//! boxes of `lines` of pieces of `text`), and `layouts`, the orders the slides are shown in. A
//! slide with `children` and the slides they name are one part of the song, under the first one's
//! `group`. `meta` has the song's details, and `media` the pictures and videos behind its slides,
//! by their ids. The program saves a list of two, the song's id and that object; its published page
//! gives the object alone.
//!
//! The layout was learnt from that page and from the public source of the program, as facts
//! (docs/licences/song-documents.md says where); none of its code is used. Whatever a file has
//! that isn't known here is counted, by its name in the file.
//!
//! The file isn't trusted: how much JSON is made of it is held down before it is read, and the
//! slides and their text are added up before they are made, as one slide can be in many parts.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::carried::{CarriedFile, CarriedSong, LeftKind};
use crate::pro_file::frame_of;
use crate::reading::{
    MOST_IN_ORDER, MOST_SLIDES, MOST_TEXT, PartNames, Tally, base_name, detail, is_on_server, one_line, short_name,
};
use crate::{
    AS_SUNG, Arrangement, Group, NoWords, Object, ObjectKind, Presentation, Reason, Role, Slide, SlideRect, TextStyle,
    Uuid, group_color, parse_song_text, year_and_publisher,
};

/// The most values a file has, and the most of them that are objects: one with a single field takes
/// some 600 bytes in memory, however small it is in the file.
const MOST_VALUES: usize = 1_000_000;
const MOST_OBJECTS: usize = 500_000;
/// The most boxes all of a song's slides have.
const MOST_BOXES_IN_ALL: usize = 5_000;
/// The longest id a song is known by.
pub(crate) const LONGEST_ID: usize = 200;
/// The most orders a song has, and the most text boxes a slide.
const MOST_LAYOUTS: usize = 50;
const MOST_BOXES: usize = 100;
/// The longest path a picture has. Longer, it is the picture itself, written out as text.
const LONGEST_PATH: usize = 4_096;
/// The most showings of slides followed, over all of a song's layouts.
const MOST_USES: usize = 200_000;
/// The longest a slide waits before it goes on, in seconds: a day.
const LONGEST_WAIT: f64 = 86_400.0;

type Fields = Map<String, Value>;

/// Whether the first part of a file begins such a song: it names its layout and its times. `false`
/// when they come later than `head`.
pub fn begins_as_json_show(head: &str) -> bool {
    head.trim_start().starts_with(['{', '['])
        && ["\"activeLayout\"", "\"timestamps\""].iter().all(|name| head.contains(name))
}

/// Reads a song from its file's text. `key` names it in its library, unless the file has its id;
/// `file_title` is its title when the file gives none. An error is about the file: damaged, or not
/// such a song. Once `until` says to stop, what it gives is no song and isn't to be used.
pub fn read_json_show(
    text: &str,
    key: &str,
    file_title: &str,
    names: PartNames,
    until: &dyn Fn() -> bool,
) -> Result<CarriedSong, Reason> {
    let value = json_value(text)?;
    let (key, show) = match value.as_array().map(Vec::as_slice) {
        Some([Value::String(id), show]) if !id.trim().is_empty() && id.len() <= LONGEST_ID => (id.as_str(), show),
        _ => (key, &value),
    };
    let with = With { categories: None, names, until };
    song_in(show, key, file_title, &with, &mut Room::default()).ok_or(Reason::DocumentDamaged)
}

/// A file's JSON, held to [`MOST_VALUES`] and [`MOST_OBJECTS`].
pub(crate) fn json_value(text: &str) -> Result<Value, Reason> {
    let count = |signs: &[u8]| text.bytes().filter(|byte| signs.contains(byte)).count();
    if count(b",[{") > MOST_VALUES || count(b"{") > MOST_OBJECTS {
        return Err(Reason::DocumentTooLarge);
    }
    // (serde_json refuses values nested deeper than 128.)
    serde_json::from_str(text).map_err(|_| Reason::DocumentDamaged)
}

/// What a song is read with, besides itself.
pub(crate) struct With<'a> {
    /// The categories songs are in, by their ids, where the file has them: a song's library.
    pub categories: Option<&'a Value>,
    pub names: PartNames<'a>,
    /// Whether to stop.
    pub until: &'a dyn Fn() -> bool,
}

/// How many slides and boxes and how much text the songs of one file may still come to.
pub(crate) struct Room {
    pub slides: usize,
    pub boxes: usize,
    pub text: usize,
}

impl Default for Room {
    fn default() -> Room {
        Room { slides: 200_000, boxes: 200_000, text: 64 * 1024 * 1024 }
    }
}

/// The song a show is; `None` when it isn't an object with slides.
pub(crate) fn song_in(show: &Value, key: &str, file_title: &str, with: &With, room: &mut Room) -> Option<CarriedSong> {
    let show = show.as_object()?;
    show.get("slides")?.as_object()?;
    Some(read_show(show, key, file_title, with, room))
}

fn read_show(show: &Fields, key: &str, file_title: &str, with: &With, room: &mut Room) -> CarriedSong {
    let empty = Fields::new();
    let slides = show.get("slides").and_then(Value::as_object).unwrap_or(&empty);
    let mut tally = Tally::default();
    let category = show.get("category").map(said).unwrap_or_default();
    let library =
        with.categories.and_then(|all| all.get(category.as_str())?.get("name")).map(|name| short_name(&said(name)));
    let library = library.filter(|name| !name.is_empty());
    for (name, value) in show {
        match name.as_str() {
            // (When it was made, by what, and whether it was locked or hidden say nothing of the
            // song.)
            "name" | "slides" | "layouts" | "media" | "meta" | "timestamps" | "id" | "origin" | "private"
            | "locked" => {}
            "category" => tally.add(LeftKind::Notes, usize::from(library.is_none() && filled(value))),
            "quickAccess" | "metadata" => {
                tally.add(LeftKind::Notes, usize::from(value.get("tags").is_some_and(filled)));
            }
            "reference" => tally.add(LeftKind::Notes, usize::from(filled(value))),
            "midi" => tally.add(LeftKind::Shortcuts, how_many(value)),
            "settings" => {
                for (name, value) in fields(value) {
                    match name.as_str() {
                        "activeLayout" => {}
                        "template" | "customFonts" => tally.add(LeftKind::Looks, usize::from(filled(value))),
                        "customAction" => tally.add(LeftKind::Actions, usize::from(filled(value))),
                        _ => unknown(name, value, &mut tally),
                    }
                }
            }
            _ => unknown(name, value, &mut tally),
        }
    }
    let mut song = parse_song_text("", "");
    let mut title = detail_in(show, "name", &mut tally);
    details(show, &mut song, &mut title, &mut tally);
    if title.is_empty() {
        title = detail(file_title, &mut tally);
    }
    song.title.clone_from(&title);

    let mut making = Making {
        slides,
        children: slides.iter().map(|(id, slide)| (id.as_str(), children_of(slide))).collect(),
        drawn: HashMap::new(),
        until: with.until,
        tally,
        song,
        made: HashMap::new(),
        places: HashMap::new(),
        kinds: Vec::new(),
        boxes: Vec::new(),
        sounds: HashSet::new(),
        has_words: false,
        objects: 0,
        most: Room {
            slides: MOST_SLIDES.min(room.slides),
            boxes: MOST_BOXES_IN_ALL.min(room.boxes),
            text: MOST_TEXT.min(room.text),
        },
        count: 0,
        text: 0,
    };
    let made = making.make(show);
    let Making { mut tally, mut song, places, kinds, boxes, sounds, count, objects, text, .. } = making;
    room.slides = room.slides.saturating_sub(count);
    room.boxes = room.boxes.saturating_sub(objects);
    room.text = room.text.saturating_sub(text);
    let made = match made {
        Ok(_) if has_broken_letters(&song) => Err(NoWords::Letters),
        other => other,
    };
    let (song, behind, boxes) = match made {
        Err(why) => (Err(why), Vec::new(), Vec::new()),
        Ok(uses) => {
            let behind = follow_uses(show, &uses, &places, sounds, &mut song, &mut tally);
            name_groups(&mut song, &kinds, with.names);
            song.decode_lyric_references();
            (Ok(song), behind, boxes)
        }
    };
    CarriedSong { key: key.to_owned(), library, title, song, behind, boxes, wordless: Vec::new(), left: tally.done() }
}

/// The program's own kinds of part that have a name here too.
const PARTS: [(&str, &str); 7] = [
    ("verse", "verse"),
    ("chorus", "chorus"),
    ("pre_chorus", "prechorus"),
    ("bridge", "bridge"),
    ("tag", "tag"),
    ("intro", "intro"),
    ("outro", "outro"),
];

/// Names the parts the program names itself: "Verse", and with more than one "Verse 1", "Verse 2".
/// `kinds`: what each group is; none for one that has a name of the person's own.
fn name_groups(song: &mut Presentation, kinds: &[Option<&'static str>], names: PartNames) {
    for (_, kind) in PARTS {
        let several = kinds.iter().filter(|of| **of == Some(kind)).count() > 1;
        let these = song.groups.iter_mut().zip(kinds).filter(|(_, of)| **of == Some(kind));
        for (number, (group, _)) in (1..).zip(these) {
            group.name = names(kind, several.then_some(number));
            group.color = group_color(&group.name);
        }
    }
}

/// The song's details, from `meta`; its title too, when the show has no name.
fn details(show: &Fields, song: &mut Presentation, title: &mut String, tally: &mut Tally) {
    let empty = Fields::new();
    let meta = show.get("meta").and_then(Value::as_object).unwrap_or(&empty);
    let mut detail = |name: &str| detail_in(meta, name, tally);
    let (year, owner) = year_and_publisher(&detail("copyright"));
    let copyright = &mut song.copyright;
    copyright.artist = detail("artist");
    copyright.author = detail("author");
    copyright.publisher = detail("publisher");
    copyright.year = detail("year");
    copyright.ccli_song = detail("CCLI").chars().filter(char::is_ascii_digit).take(20).collect();
    let composer = detail("composer");
    // The composer is an author of the song, as in the other songs read.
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
                let other = detail_in(meta, name, tally);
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

/// A detail as a line of text; one that is neither text nor a number is counted.
fn detail_in(from: &Fields, name: &str, tally: &mut Tally) -> String {
    match from.get(name) {
        Some(Value::String(text)) => detail(text, tally),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) => {
            unknown(name, other, tally);
            String::new()
        }
        None => String::new(),
    }
}

/// One showing of a slide, in a layout.
struct Use<'a> {
    slide: &'a str,
    /// Which layout, the chosen one first.
    layout: usize,
    off: bool,
    /// It goes on by itself after so many seconds.
    seconds: Option<f64>,
    /// The picture or video behind it, by its id among the song's media.
    behind: Option<&'a str>,
}

/// Where a slide is in the song: its group, and its place in that. One can be in many groups.
type Places<'a> = HashMap<&'a str, Vec<(usize, usize)>>;

/// A slide as it was made for the first part it is in, to be copied for the others.
struct Drawn {
    slide: Slide,
    /// The file of each picture, by its place among the slide's boxes.
    files: Vec<(usize, CarriedFile)>,
    /// What it adds to what the song holds.
    text: usize,
}

/// A song being made of a show's slides.
struct Making<'a> {
    slides: &'a Fields,
    /// The slides that go on from each: listed once, as a list may be long and named often.
    children: HashMap<&'a str, Vec<&'a str>>,
    drawn: HashMap<&'a str, Drawn>,
    until: &'a dyn Fn() -> bool,
    tally: Tally,
    song: Presentation,
    /// The part each slide begins, by the slide's id.
    made: HashMap<&'a str, Uuid>,
    places: Places<'a>,
    /// What each group is, for one the program names itself.
    kinds: Vec<Option<&'static str>>,
    boxes: Vec<(Uuid, CarriedFile)>,
    /// The sounds slides play, by their ids among the song's media.
    sounds: HashSet<&'a str>,
    has_words: bool,
    /// The most slides and text it may come to.
    most: Room,
    count: usize,
    text: usize,
    objects: usize,
}

impl<'a> Making<'a> {
    /// Makes the song's groups and orders; gives each showing of a slide, by layout.
    fn make(&mut self, show: &'a Fields) -> Result<Vec<Use<'a>>, NoWords> {
        let chosen = show.get("settings").and_then(|settings| settings.get("activeLayout")).and_then(Value::as_str);
        let mut layouts: Vec<(&String, &Value)> =
            show.get("layouts").and_then(Value::as_object).into_iter().flatten().collect();
        layouts.sort_by_key(|(id, _)| Some(id.as_str()) != chosen);
        self.tally.add(LeftKind::Cut, layouts.len().saturating_sub(MOST_LAYOUTS));
        layouts.truncate(MOST_LAYOUTS);
        let mut uses = Vec::new();
        let mut orders: Vec<Arrangement> = Vec::new();
        for (at, (_, layout)) in layouts.into_iter().enumerate() {
            let (name, shown) = self.layout(layout, at, &mut uses);
            let mut order = Vec::new();
            for id in shown {
                match self.group(id)? {
                    Some(group) => order.push(group),
                    None => self.tally.named(LeftKind::Unknown, "slides"),
                }
            }
            if !order.is_empty() {
                let name = if name.is_empty() { AS_SUNG.to_owned() } else { name };
                orders.push(Arrangement { id: Uuid::new_v4(), name, groups: order, auto: false });
            }
        }
        // The parts no layout shows, after the others; then slides that are only each other's.
        let children: HashSet<&str> = self.children.values().flatten().copied().collect();
        let slides = self.slides;
        for only_first in [true, false] {
            for id in slides.keys() {
                if !self.places.contains_key(id.as_str()) && !(only_first && children.contains(id.as_str())) {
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
        Ok(uses)
    }

    /// A layout's name, and the ids of the slides it shows; each showing goes into `uses`.
    fn layout(&mut self, layout: &'a Value, at: usize, uses: &mut Vec<Use<'a>>) -> (String, Vec<&'a str>) {
        let mut name = String::new();
        let mut shown = Vec::new();
        for (field, value) in fields(layout) {
            match field.as_str() {
                "id" => {}
                "name" => name = short_name(value.as_str().unwrap_or_default()),
                "notes" => self.tally.add(LeftKind::Notes, usize::from(filled(value))),
                "timeline" => self.tally.add(LeftKind::Playback, usize::from(value.get("actions").is_some_and(filled))),
                "recording" => self.tally.add(LeftKind::Playback, usize::from(filled(value))),
                "slides" => {
                    let all = list(value);
                    self.tally.add(LeftKind::Cut, all.len().saturating_sub(MOST_IN_ORDER));
                    for slide in all.iter().take(MOST_IN_ORDER) {
                        if uses.len() >= MOST_USES {
                            self.tally.add(LeftKind::Cut, 1);
                            break;
                        }
                        let id = slide.get("id").and_then(Value::as_str).unwrap_or_default();
                        shown.push(id);
                        uses.push(self.showing(id, Some(slide), at));
                        // What the slides that go on from it have in this place, by their ids.
                        let others = slide.get("children");
                        for child in self.children.get(id).cloned().unwrap_or_default() {
                            if uses.len() >= MOST_USES {
                                self.tally.add(LeftKind::Cut, 1);
                                break;
                            }
                            uses.push(self.showing(child, others.and_then(|others| others.get(child)), at));
                        }
                    }
                }
                _ => unknown(field, value, &mut self.tally),
            }
        }
        (name, shown)
    }

    /// One showing of a slide, and what it `has` there.
    fn showing(&mut self, slide: &'a str, has: Option<&'a Value>, layout: usize) -> Use<'a> {
        let mut shown = Use { slide, layout, off: false, seconds: None, behind: None };
        for (field, value) in has.into_iter().flat_map(fields) {
            let one = usize::from(filled(value));
            match field.as_str() {
                // (The colour is for the program's own list.)
                "id" | "parent" | "children" | "color" => {}
                "disabled" => shown.off = value.as_bool() == Some(true),
                "nextTimer" => shown.seconds = value.as_f64().filter(|seconds| *seconds > 0.0),
                "background" => shown.behind = value.as_str().filter(|id| !id.is_empty()),
                "overlays" => self.tally.add(LeftKind::Boxes, how_many(value)),
                "audio" => {
                    self.tally.add(LeftKind::Sounds, how_many(value));
                    self.sounds.extend(list(value).iter().filter_map(Value::as_str));
                }
                "effects" | "transition" | "mediaTransition" => self.tally.add(LeftKind::Movement, one),
                "filter" => self.tally.add(LeftKind::Looks, one),
                "end" | "timer" | "bindings" | "breakDuration" => self.tally.add(LeftKind::Playback, one),
                "actions" => {
                    for (field, value) in fields(value) {
                        match field.as_str() {
                            "slideActions" => self.tally.add(LeftKind::Actions, how_many(value)),
                            "slide_shortcut" => self.tally.add(LeftKind::Shortcuts, usize::from(filled(value))),
                            _ => self.tally.add(LeftKind::Actions, usize::from(filled(value))),
                        }
                    }
                }
                _ => unknown(field, value, &mut self.tally),
            }
        }
        shown
    }

    /// The part that begins with a slide, made the first time; `None` when there is no such slide.
    fn group(&mut self, id: &'a str) -> Result<Option<Uuid>, NoWords> {
        if let Some(group) = self.made.get(id) {
            return Ok(Some(*group));
        }
        // (Nothing is done with what has been made once it is to stop.)
        if (self.until)() {
            return Err(NoWords::TooLong);
        }
        let Some(first) = self.slides.get(id) else { return Ok(None) };
        let at = self.song.groups.len();
        self.places.entry(id).or_default().push((at, 0));
        let mut slides = vec![self.slide(id, first, false)?];
        for child in self.children.get(id).cloned().unwrap_or_default() {
            let Some(slide) = self.slides.get(child) else {
                self.tally.named(LeftKind::Unknown, "children");
                continue;
            };
            self.places.entry(child).or_default().push((at, slides.len()));
            slides.push(self.slide(child, slide, true)?);
        }
        let field = |name: &str| short_name(first.get(name).and_then(Value::as_str).unwrap_or_default());
        let (written, global) = (field("group"), field("globalGroup"));
        // Its own name, unless that is only what the program calls such a part.
        let name = if written.is_empty() { global } else { written };
        let plain = name.to_lowercase().replace([' ', '-'], "_");
        self.kinds.push(PARTS.iter().find(|(part, _)| *part == plain).map(|(_, kind)| *kind));
        let group = Group { id: Uuid::new_v4(), color: group_color(&name), name, slides };
        let made = group.id;
        self.made.insert(id, made);
        self.song.groups.push(group);
        Ok(Some(made))
    }

    /// A slide for a part: made the first time, and copied for each part after that, so a slide many
    /// parts share is read and counted once.
    fn slide(&mut self, id: &'a str, slide: &'a Value, is_child: bool) -> Result<Slide, NoWords> {
        self.count += 1;
        if self.count > self.most.slides {
            return Err(NoWords::TooLong);
        }
        let Some(drawn) = self.drawn.get(id) else {
            let (text, boxes) = (self.text, self.boxes.len());
            let made = self.draw(slide, is_child)?;
            let place = |id: Uuid| made.objects.iter().position(|object| object.id == id);
            let files = self.boxes.get(boxes..).unwrap_or_default().iter();
            let files = files.filter_map(|(id, file)| Some((place(*id)?, file.clone()))).collect();
            self.drawn.insert(id, Drawn { slide: made.clone(), files, text: self.text - text });
            return Ok(made);
        };
        self.text += drawn.text;
        self.objects += drawn.slide.objects.len();
        if self.text > self.most.text || self.objects > self.most.boxes {
            return Err(NoWords::TooLong);
        }
        let mut again = Slide { id: Uuid::new_v4(), ..drawn.slide.clone() };
        again.objects.iter_mut().for_each(|object| object.id = Uuid::new_v4());
        for (at, file) in &drawn.files {
            if let Some(object) = again.objects.get(*at) {
                self.boxes.push((object.id, file.clone()));
            }
        }
        Ok(again)
    }

    fn draw(&mut self, slide: &'a Value, is_child: bool) -> Result<Slide, NoWords> {
        let mut made = Slide::new(Vec::new());
        let mut size = [f64::from(crate::SLIDE_WIDTH), f64::from(crate::SLIDE_HEIGHT)];
        for (field, value) in fields(slide) {
            match field.as_str() {
                // (Its colour is for the program's own list of slides, as a group's is here.)
                "items" | "color" | "id" | "locked" | "globalGroup" => {}
                // A child has no part and no children of its own.
                "group" | "children" if !is_child => {}
                "timeline" => self.tally.add(LeftKind::Playback, usize::from(value.get("actions").is_some_and(filled))),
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
                            // (`backgroundImage` is behind the slide: see `follow_uses`.)
                            "background" | "backgroundImage" => {}
                            "color" | "template" => self.tally.add(LeftKind::Looks, usize::from(filled(value))),
                            _ => unknown(field, value, &mut self.tally),
                        }
                    }
                }
                _ => unknown(field, value, &mut self.tally),
            }
        }
        let items = slide.get("items").map(list).unwrap_or_default();
        self.tally.add(LeftKind::Cut, items.len().saturating_sub(MOST_BOXES));
        let items = items.get(..MOST_BOXES).unwrap_or(items);
        let mut boxes = Vec::new();
        for item in items {
            boxes.push((self.words(item)?, item));
        }
        // The main words are the first box that isn't a translation; the first that is one goes
        // with them. Any other keeps its own place.
        let translated = |item: &Value| item.get("language").is_some_and(filled);
        let main = boxes.iter().position(|(words, item)| words.is_some() && !translated(item));
        let main = main.or_else(|| boxes.iter().position(|(words, _)| words.is_some()));
        let is_translation = |(at, (words, item)): (usize, &(Option<String>, &Value))| {
            Some(at) != main && words.is_some() && translated(item)
        };
        let translation = boxes.iter().enumerate().position(is_translation);
        self.has_words |= main.is_some();
        for (at, (words, item)) in boxes.into_iter().enumerate() {
            let object = match words {
                None => self.picture(item, size)?,
                Some(words) if Some(at) == main => Some(Object::text(Role::primary(), words)),
                Some(words) if Some(at) == translation => Some(Object::text(Role::translation(), words)),
                Some(words) => Some(words_in_place(words, item, size)),
            };
            made.objects.extend(object);
        }
        self.objects += made.objects.len();
        if self.objects > self.most.boxes {
            return Err(NoWords::TooLong);
        }
        Ok(made)
    }

    /// The words of a text box; `None` for one without any, and for an item of another kind.
    fn words(&mut self, item: &Value) -> Result<Option<String>, NoWords> {
        self.item_has(item);
        match item.get("type").and_then(Value::as_str).unwrap_or_default() {
            "" | "text" => return self.text_of(item),
            // (Its picture is shown: see `picture`.)
            "media" if path_of(item, "src").is_some() => {}
            "media" => self.tally.add(LeftKind::Media, 1),
            "camera" => self.tally.add(LeftKind::Cameras, 1),
            "timer" | "clock" => self.tally.add(LeftKind::Timers, 1),
            "web" => self.tally.add(LeftKind::WebPages, 1),
            other => self.tally.named(LeftKind::Boxes, other),
        }
        Ok(None)
    }

    fn text_of(&mut self, item: &Value) -> Result<Option<String>, NoWords> {
        let mut words = String::new();
        for line in item.get("lines").map(list).unwrap_or_default() {
            for (field, value) in fields(line) {
                match field.as_str() {
                    "align" | "text" => {}
                    "chords" => self.tally.add(LeftKind::Chords, usize::from(filled(value))),
                    _ => unknown(field, value, &mut self.tally),
                }
            }
            self.weigh("\n")?;
            for piece in line.get("text").map(list).unwrap_or_default() {
                for (field, value) in fields(piece) {
                    if !matches!(field.as_str(), "value" | "style" | "customType" | "sourceDynamicKey") {
                        unknown(field, value, &mut self.tally);
                    }
                }
                self.write(piece, "value", &mut words)?;
            }
            words.push('\n');
        }
        // A box can hold a list in place of lines; one beside them doesn't come.
        let points = item.get("list").and_then(|points| points.get("items")).map(list).unwrap_or_default();
        if !words.trim().is_empty() {
            self.tally.add(LeftKind::Boxes, usize::from(!points.is_empty()));
        } else {
            for point in points {
                self.weigh("\n")?;
                self.write(point, "text", &mut words)?;
                words.push('\n');
            }
        }
        let lines: Vec<String> = words.trim().lines().map(one_line).collect();
        Ok(Some(lines.join("\n")).filter(|words| !words.is_empty()))
    }

    /// Adds a piece of text to the words, as it is written; a number is written out.
    fn write(&mut self, piece: &Value, field: &str, words: &mut String) -> Result<(), NoWords> {
        match piece.get(field) {
            Some(Value::String(text)) => {
                self.weigh(text)?;
                words.push_str(text);
            }
            Some(Value::Number(number)) => {
                let text = number.to_string();
                self.weigh(&text)?;
                words.push_str(&text);
            }
            Some(other) => unknown(field, other, &mut self.tally),
            None => {}
        }
        Ok(())
    }

    /// Counts what a box has besides its words or its picture.
    fn item_has(&mut self, item: &Value) {
        for (field, value) in fields(item) {
            let kind = match field.as_str() {
                "actions" | "clickReveal" | "lineReveal" | "conditions" => LeftKind::Movement,
                "scrolling" if value.get("type").and_then(Value::as_str) != Some("none") => LeftKind::Movement,
                "button" => LeftKind::Actions,
                "bindings" | "muted" | "volume" | "speed" | "fromTime" | "toTime" => LeftKind::Playback,
                "cropping" | "filter" | "flipped" | "flippedY" | "blend" | "specialStyle" => LeftKind::Looks,
                // Its look and place, the size worked out for it, what a box of its kind is made
                // of (counted as that box), and how the program keeps track of it.
                "type" | "lines" | "list" | "style" | "align" | "language" | "id" | "linkId" | "textFit"
                | "autoFontSize" | "chords" | "scrolling" | "decoration" | "fromTemplate" | "src" | "mediaType"
                | "device" | "fit" | "loop" | "media" | "timer" | "timerId" | "clock" | "events" | "customSvg"
                | "variable" | "web" | "qr_code" | "tracker" | "weather" | "visualizer" | "captions" | "chart"
                | "table" => continue,
                _ => {
                    unknown(field, value, &mut self.tally);
                    continue;
                }
            };
            self.tally.add(kind, usize::from(filled(value)));
        }
    }

    /// A box with a picture or video: the box, with its file named beside the song.
    fn picture(&mut self, item: &Value, size: [f64; 2]) -> Result<Option<Object>, NoWords> {
        let path = path_of(item, "src").filter(|_| item.get("type").and_then(Value::as_str) == Some("media"));
        let Some(path) = path else { return Ok(None) };
        self.weigh(path)?;
        let name = short_name(base_name(path));
        let object = Object { frame: Some(place(item, size)), ..Object::image(String::new(), name.clone(), 16, 9) };
        let looping = item.get("loop").is_some_and(filled);
        self.boxes.push((object.id, CarriedFile { path: PathBuf::from(path), other: None, name, looping }));
        Ok(Some(object))
    }

    /// Adds text to what the song holds, its spaces and empty lines too: they take room as well.
    fn weigh(&mut self, text: &str) -> Result<(), NoWords> {
        self.text += text.len();
        if self.text > self.most.text { Err(NoWords::TooLong) } else { Ok(()) }
    }
}

/// Puts on each slide what the layouts say of it where they show it: whether it is off, and when it
/// goes on by itself, by the first layout that shows it; and gives the picture or video behind it,
/// by the first showing that has one. What another showing has otherwise is counted: a slide is the
/// same everywhere here.
fn follow_uses<'a>(
    show: &'a Fields,
    uses: &[Use<'a>],
    places: &Places<'a>,
    sounds: HashSet<&'a str>,
    song: &mut Presentation,
    tally: &mut Tally,
) -> Vec<(Uuid, CarriedFile)> {
    // Each slide's first layout, whether it is off in all its showings there, and its seconds.
    let mut first: HashMap<&str, (usize, bool, Option<f64>)> = HashMap::new();
    for shown in uses {
        let (layout, off, seconds) = first.entry(shown.slide).or_insert((shown.layout, true, shown.seconds));
        if *layout == shown.layout {
            *off &= shown.off;
            *seconds = seconds.or(shown.seconds);
        }
    }
    for shown in uses {
        if let Some((_, off, seconds)) = first.get(shown.slide) {
            if *off != shown.off {
                tally.named(LeftKind::Unknown, "disabled");
            }
            tally.add(LeftKind::Playback, usize::from(shown.seconds.is_some() && shown.seconds != *seconds));
        }
    }
    let media = show.get("media").and_then(Value::as_object);
    let mut taken: HashMap<&str, (&str, CarriedFile)> = HashMap::new();
    let mut used = sounds;
    for shown in uses {
        let Some(picture) = shown.behind else { continue };
        let is_new = used.insert(picture);
        if let Some((there, _)) = taken.get(shown.slide) {
            // Another picture, in another layout or further on: a slide has one.
            tally.add(LeftKind::Media, usize::from(*there != picture));
        } else if places.contains_key(shown.slide)
            && let Some(file) = file_of(media.and_then(|media| media.get(picture)), is_new, tally)
        {
            taken.insert(shown.slide, (picture, file));
        }
    }
    count_the_rest(media, &used, tally);

    // In the order of the slides; a slide no layout gives a picture may have one of its own.
    let mut behind = Vec::new();
    let mut in_order: Vec<_> = places.iter().collect();
    in_order.sort_by_key(|(_, at)| at.first().copied());
    for (id, at) in in_order {
        let mut own = || {
            let settings = show.get("slides")?.get(*id)?.get("settings")?;
            let Some(path) = path_of(settings, "backgroundImage") else {
                tally.add(LeftKind::Media, usize::from(settings.get("backgroundImage").is_some_and(filled)));
                return None;
            };
            Some(CarriedFile {
                path: PathBuf::from(path),
                other: None,
                name: short_name(base_name(path)),
                looping: false,
            })
        };
        let own = own();
        let file = match taken.remove(*id) {
            Some((_, file)) => {
                tally.add(LeftKind::Media, usize::from(own.is_some_and(|own| own.path != file.path)));
                Some(file)
            }
            None => own,
        };
        for (group, slide) in at {
            let group = song.groups.get_mut(*group);
            let Some(slide) = group.and_then(|group| group.slides.get_mut(*slide)) else { continue };
            if let Some((_, off, seconds)) = first.get(*id) {
                slide.enabled = !off;
                slide.advance = seconds.map(|seconds| seconds.min(LONGEST_WAIT) as f32);
            }
            if let Some(file) = &file {
                behind.push((slide.id, file.clone()));
            }
        }
    }
    behind
}

/// The file one of a song's media names. One that shows something else, or has its picture in the
/// song's own file, is counted once (`is_new`).
fn file_of(entry: Option<&Value>, is_new: bool, tally: &mut Tally) -> Option<CarriedFile> {
    let text = |field: &str| entry.and_then(|entry| entry.get(field)).and_then(Value::as_str).unwrap_or_default();
    let kind = match text("type") {
        "camera" | "screen" | "ndi" | "omt" | "blackmagic" | "vdo" => LeftKind::Cameras,
        "player" => LeftKind::WebPages,
        "effect" => LeftKind::Movement,
        _ => LeftKind::Media,
    };
    let path = entry.and_then(|entry| path_of(entry, "path").or_else(|| path_of(entry, "id")));
    let Some(path) = path.filter(|_| kind == LeftKind::Media) else {
        if is_new {
            tally.named(kind, text("name"));
        }
        return None;
    };
    let looping = entry.and_then(|entry| entry.get("loop")).is_some_and(filled);
    Some(CarriedFile { path: PathBuf::from(path), other: None, name: short_name(text("name")), looping })
}

/// Counts the media no slide shows, and what each has besides its file.
fn count_the_rest(media: Option<&Fields>, used: &HashSet<&str>, tally: &mut Tally) {
    for (id, entry) in media.into_iter().flatten() {
        if !used.contains(id.as_str()) {
            let is_sound = entry.get("type").and_then(Value::as_str) == Some("audio");
            let kind = if is_sound { LeftKind::Sounds } else { LeftKind::Media };
            tally.named(kind, entry.get("name").and_then(Value::as_str).unwrap_or_default());
        }
        for (field, value) in fields(entry) {
            match field.as_str() {
                "id" | "path" | "name" | "type" | "loop" | "base64" | "cloud" | "cameraGroup" => {}
                "muted" | "videoType" => tally.add(LeftKind::Playback, usize::from(filled(value))),
                "filters" => tally.add(LeftKind::Looks, usize::from(filled(value))),
                _ => unknown(field, value, tally),
            }
        }
    }
}

/// A path in a field; `None` for none, for a picture written there as text, and for one on another
/// computer.
pub(crate) fn path_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    let path = value.get(field)?.as_str()?.trim();
    let is_place = !path.starts_with("data:") && !is_on_server(path);
    (!path.is_empty() && path.len() <= LONGEST_PATH && is_place).then_some(path)
}

/// Where a box is on the slide, by its style; the whole slide for one that doesn't say.
fn place(item: &Value, size: [f64; 2]) -> SlideRect {
    let style = item.get("style").and_then(Value::as_str).unwrap_or_default();
    // (Without a left or a top it is at the edge.)
    let [x, y] = ["left", "top"].map(|name| pixels(style, name).unwrap_or(0.0));
    let bounds = match ["width", "height"].map(|name| pixels(style, name)) {
        [Some(w), Some(h)] => Some([x, y, w, h]),
        _ => None,
    };
    frame_of(bounds, size).unwrap_or(crate::WHOLE_SLIDE)
}

/// A text box besides a slide's words, at its own place and in its own size of type. It has no
/// role, so no theme moves it.
fn words_in_place(words: String, item: &Value, size: [f64; 2]) -> Object {
    let of_type = item.get("lines").map(list).unwrap_or_default().iter().find_map(|line| {
        list(line.get("text")?).iter().find_map(|piece| pixels(piece.get("style")?.as_str()?, "font-size"))
    });
    let scale = f64::from(crate::SLIDE_HEIGHT) / size[1];
    let own = of_type.map(|pixels| (pixels * scale).clamp(1.0, 1000.0) as f32);
    Object {
        name: "Text".to_owned(),
        role: None,
        frame: Some(place(item, size)),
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
    let of = &song.copyright;
    let in_slide = |slide: &Slide| {
        slide.notes.as_deref().is_some_and(broken)
            || slide.objects.iter().any(|object| matches!(&object.kind, ObjectKind::Text { text, .. } if broken(text)))
    };
    [&song.title, &of.artist, &of.author, &of.publisher].iter().any(|text| broken(text))
        || song.groups.iter().any(|group| broken(&group.name) || group.slides.iter().any(in_slide))
}

/// The ids of the slides that go on from this one, each once.
fn children_of(slide: &Value) -> Vec<&str> {
    let mut seen = HashSet::new();
    let ids = slide.get("children").map(list).unwrap_or_default().iter().filter_map(Value::as_str);
    ids.filter(|id| seen.insert(*id)).collect()
}

/// A detail as a line of text: one may be a number.
pub(crate) fn said(value: &Value) -> String {
    match value {
        Value::String(text) => one_line(text),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// Whether a value says anything.
pub(crate) fn filled(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Bool(true) => true,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(all) => !all.is_empty(),
        Value::Object(all) => !all.is_empty(),
    }
}

pub(crate) fn unknown(name: &str, value: &Value, tally: &mut Tally) {
    if filled(value) {
        tally.named(LeftKind::Unknown, name);
    }
}

/// How many things a list or an object has; any other value that says something is one.
pub(crate) fn how_many(value: &Value) -> usize {
    match value {
        Value::Array(all) => all.len(),
        Value::Object(all) => all.len(),
        other => usize::from(filled(other)),
    }
}

pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(crate) fn fields(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

#[cfg(test)]
mod tests;
