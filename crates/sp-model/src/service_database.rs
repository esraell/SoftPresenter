//! SoftProjector's schedules (`.spsc`), each a service in an SQLite file. The table `schedule` has a
//! row for each item: its kind, its name and its place. What the item holds is in the table of its
//! kind (`bible`, `song`, `slideshow` with `slides`, `media`, `announce`), by the item's number, and
//! a song is there with all its words, so a schedule can be read without the songbooks.
//!
//! SoftProjector writes no row in `schedule` for an item whose name has an apostrophe, and puts what
//! it holds under the number of the item before it (0 before the first). So of the rows under one
//! number the first of the item's own kind is its own, and any other is an item that lost its place:
//! it is put right after. SoftProjector itself doesn't show those once the file is opened again.
//!
//! The file is only read, by [`crate::sqlite_read`], and isn't trusted: its rows, its songs and
//! their slides are bounded. The layout was learnt from SoftProjector's public source, with none of
//! its code (docs/licences/song-documents.md).

use std::collections::HashMap;
use std::io::{Read, Seek};
use std::path::PathBuf;

use crate::carried::{Carried, CarriedFile, CarriedItem, CarriedPlaylist, CarriedSong, LeftKind, MOST_CARRIED_ITEMS};
use crate::reading::{MOST_SLIDES, MOST_TEXT, Tally, base_name, detail, is_on_server, short_name};
use crate::softprojector::{from_softprojector, parts_in};
use crate::sqlite_read::{Database, Limits, Value};
use crate::{NoWords, Reason};

/// The most rows of one table, and the most bytes read of them.
const LIMITS: Limits = Limits { rows: 100_000, bytes: 64 * 1024 * 1024, ..Limits::NORMAL };
/// The most slides all of a schedule's songs have.
const ALL_SLIDES: usize = 200_000;
/// The longest path of a picture or video.
const LONGEST_PATH: usize = 4_096;
/// The tables a schedule has. (The last is SQLite's own.)
const TABLES: [&str; 8] = ["schedule", "bible", "song", "slideshow", "slides", "media", "announce", "sqlite_sequence"];
/// The columns of each: those read, and those another says for them (a song's own fonts and colours
/// are used only when `usePrivate` says so, and a picture's bytes come with its name).
const COLUMNS: [(&str, &[&str]); 7] = [
    ("schedule", &["id", "stype", "name", "sorder"]),
    ("bible", &["scid", "verseIds", "caption", "captionLong"]),
    (
        "song",
        &[
            "scid",
            "songid",
            "sbid",
            "sbName",
            "number",
            "title",
            "category",
            "tune",
            "wordsBy",
            "musicBy",
            "songText",
            "notes",
            "usePrivate",
            "alignV",
            "alignH",
            "color",
            "font",
            "infoColor",
            "infoFont",
            "endingColor",
            "endingFont",
            "useBack",
            "backImage",
            "backName",
        ],
    ),
    ("slideshow", &["scid", "ssid", "name", "info"]),
    ("slides", &["scid", "sid", "name", "path", "porder", "image", "imageSmall", "imagePreview"]),
    ("media", &["scid", "name", "path", "aRatio"]),
    // (All of an announcement but its title stays behind, and is counted as one.)
    (
        "announce",
        &[
            "scid",
            "aId",
            "title",
            "aText",
            "usePrivate",
            "useAuto",
            "loop",
            "slideTimer",
            "font",
            "color",
            "useBack",
            "backImage",
            "backPath",
            "alignV",
            "alignH",
        ],
    ),
];

/// What an item holds, from the table of its kind.
enum Holds {
    Passage(String),
    Song(Box<SongRow>),
    Slides(String),
    Media { name: String, path: String },
    Announcement(String),
}

impl Holds {
    /// The kind the table `schedule` calls it by.
    fn kind(&self) -> &'static str {
        match self {
            Holds::Passage(_) => "bible",
            Holds::Song(_) => "song",
            Holds::Slides(_) => "slideshow",
            Holds::Media { .. } => "media",
            Holds::Announcement(_) => "announce",
        }
    }
}

/// A song as its row has it.
struct SongRow {
    id: i64,
    /// A text of it is longer than any song's, and wasn't read.
    too_long: bool,
    says: SongSays,
    /// What it has that doesn't come.
    tally: Tally,
}

/// What makes a song the same one when a service has it twice.
#[derive(Clone, PartialEq, Eq, Hash)]
struct SongSays {
    book: String,
    number: i64,
    title: String,
    words_by: String,
    music_by: String,
    text: String,
}

/// Reads a schedule: each of its songs is handed to `each` once, then the service as a playlist
/// named `file_title`, then what stays behind, until `until` says to stop. An error is about the
/// whole file, and comes before anything is handed on.
pub fn read_service_database<R: Read + Seek>(
    source: R,
    file_title: &str,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
) -> Result<(), Reason> {
    let mut db = Database::open(source, LIMITS)?;
    let mut tally = Tally::default();
    for table in db.table_names() {
        if !TABLES.iter().any(|known| known.eq_ignore_ascii_case(table)) {
            tally.named(LeftKind::Unknown, table);
        }
    }
    for (table, known) in COLUMNS.iter().filter(|(table, _)| db.has_table(table)) {
        for column in db.column_names(table)? {
            if !known.iter().any(|known| known.eq_ignore_ascii_case(&column)) {
                tally.named(LeftKind::Unknown, &column);
            }
        }
    }
    let mut listed: Vec<(i64, i64, String, String)> = Vec::new();
    rows(&mut db, "schedule", &["id", "stype", "name", "sorder"], 2, until, &mut |_, values, _| {
        let [id, kind, name, place] = values;
        listed.push((number(&place), number(&id), text(kind), text(name)));
    })?;
    listed.sort_by_key(|(place, id, ..)| (*place, *id));
    let mut held = held_in(&mut db, until, &mut tally)?;
    let mut slides = slides_in(&mut db, until)?;
    if until() {
        return Ok(());
    }

    let mut making = Making { each, until, songs: HashMap::new(), parts: 0, items: Vec::new(), tally };
    for lost in held.remove(&0).unwrap_or_default() {
        making.item(lost, None, &mut slides, 0);
    }
    for (_, id, kind, name) in listed {
        if until() {
            return Ok(());
        }
        let mut under = held.remove(&id).unwrap_or_default();
        match under.iter().position(|holds| holds.kind() == kind) {
            Some(own) => {
                let own = under.remove(own);
                making.item(own, Some(name), &mut slides, id);
            }
            None => making.other(&name),
        }
        for lost in under {
            making.item(lost, None, &mut slides, id);
        }
    }
    // Rows under a number no item has: left from one taken out of the service.
    let unlisted: usize = held.values().map(Vec::len).sum();
    let Making { items, mut tally, each, .. } = making;
    tally.add(LeftKind::Unknown, unlisted);
    tally.add(LeftKind::Media, slides.values().map(Vec::len).sum());
    // (A song with broken letters says so itself, and any other item is counted already.)
    for item in &items {
        if let CarriedItem::Passage(name) | CarriedItem::Heading(name) | CarriedItem::Media(CarriedFile { name, .. }) =
            item
            && name.contains(char::REPLACEMENT_CHARACTER)
        {
            tally.named(LeftKind::Unknown, name);
        }
    }
    if until() {
        return Ok(());
    }
    each(Carried::Playlist(CarriedPlaylist { name: short_name(file_title), items, ..CarriedPlaylist::default() }));
    tally.done().into_iter().for_each(|left| each(Carried::Left(left)));
    Ok(())
}

/// The service being made of its items.
struct Making<'a> {
    each: &'a mut dyn FnMut(Carried),
    until: &'a dyn Fn() -> bool,
    /// The songs handed on, by what they say: each one's key and title.
    songs: HashMap<SongSays, (String, String)>,
    /// The slides of all of them.
    parts: usize,
    items: Vec<CarriedItem>,
    tally: Tally,
}

impl Making<'_> {
    fn has_room(&mut self) -> bool {
        let room = self.items.len() < MOST_CARRIED_ITEMS;
        self.tally.add(LeftKind::Cut, usize::from(!room));
        room
    }

    /// An item with nothing under it, or of a kind not known here.
    fn other(&mut self, name: &str) {
        if self.has_room() {
            self.tally.named(LeftKind::Unknown, name);
            self.items.push(CarriedItem::Other(short_name(name)));
        }
    }

    /// An item, by its `name` in the schedule, when it has one there. `id`: the number it is under.
    fn item(&mut self, holds: Holds, name: Option<String>, slides: &mut Slides, id: i64) {
        if (self.until)() || !self.has_room() {
            return;
        }
        let named = |own: &str| {
            let name = name.as_deref().map(short_name).filter(|name| !name.is_empty());
            name.unwrap_or_else(|| short_name(own))
        };
        match holds {
            Holds::Passage(caption) => self.items.push(CarriedItem::Passage(named(place_in(&caption)))),
            Holds::Song(row) => {
                let (key, title) = self.song(*row);
                self.items.push(CarriedItem::Song { key, title, arrangement: None });
            }
            Holds::Media { name: own, path } => {
                let name = named(&own);
                self.file(name, &path);
            }
            Holds::Announcement(title) => {
                // Its words don't come: it isn't a song.
                let name = named(&title);
                self.other(&name);
            }
            Holds::Slides(own) => {
                self.items.push(CarriedItem::Heading(named(&own)));
                for (name, path) in slides.remove(&id).unwrap_or_default() {
                    if self.has_room() {
                        self.file(short_name(&name), &path);
                    }
                }
            }
        }
    }

    /// A picture or video. One without a path here has only its picture in the file: it is counted.
    fn file(&mut self, name: String, path: &str) {
        let Some(path) = file_path(path) else {
            self.tally.named(LeftKind::Media, &name);
            self.items.push(CarriedItem::Other(name));
            return;
        };
        let name = if name.is_empty() { short_name(base_name(&path)) } else { name };
        self.items.push(CarriedItem::Media(CarriedFile {
            path: PathBuf::from(path),
            other: None,
            name,
            looping: false,
        }));
    }

    /// The key and title of a song, handed on the first time the service has it.
    fn song(&mut self, row: SongRow) -> (String, String) {
        if let Some(known) = self.songs.get(&row.says).cloned() {
            // This copy may have notes and a look of its own.
            row.tally.done().into_iter().for_each(|left| self.tally.add(left.kind, left.count));
            return known;
        }
        let SongRow { id, too_long, says, mut tally } = row;
        let mut title = detail(&says.title, &mut tally);
        let parts = parts_in(&says.text);
        let texts = [&says.title, &says.words_by, &says.music_by, &says.text];
        let song = if too_long || parts > MOST_SLIDES || self.parts + parts > ALL_SLIDES {
            Err(NoWords::TooLong)
        } else if texts.iter().any(|text| text.contains(char::REPLACEMENT_CHARACTER)) {
            Err(NoWords::Letters)
        } else {
            let (words, music) = (detail(&says.words_by, &mut tally), detail(&says.music_by, &mut tally));
            let song = from_softprojector(Some(says.number), &title, &words, &music, &says.text);
            title.clone_from(&song.title);
            if song.groups.is_empty() { Err(NoWords::Empty) } else { Ok(song) }
        };
        if song.is_ok() {
            self.parts += parts;
        }
        let known = (id.to_string(), title.clone());
        (self.each)(Carried::Song(Box::new(CarriedSong {
            key: known.0.clone(),
            library: Some(short_name(&says.book)).filter(|book| !book.is_empty()),
            title,
            song,
            behind: Vec::new(),
            boxes: Vec::new(),
            wordless: Vec::new(),
            left: tally.done(),
        })));
        // (Two whose texts weren't read aren't known to be one.)
        if !too_long {
            self.songs.insert(says, known.clone());
        }
        known
    }
}

/// What the items hold, by the number each is under, in the order it was written. What a slide show
/// or a video has besides is counted in `beside`.
fn held_in<R: Read + Seek>(
    db: &mut Database<R>,
    until: &dyn Fn() -> bool,
    beside: &mut Tally,
) -> Result<HashMap<i64, Vec<Holds>>, Reason> {
    let mut held: HashMap<i64, Vec<Holds>> = HashMap::new();
    let mut hold = |id: &Value, holds: Holds| held.entry(number(id)).or_default().push(holds);
    rows(db, "bible", &["scid", "caption", "captionLong"], 1, until, &mut |_, [id, caption, long], _| {
        let caption = Some(text(caption)).filter(|caption| !caption.trim().is_empty());
        hold(&id, Holds::Passage(caption.unwrap_or_else(|| text(long))));
    })?;
    const SONG: [&str; 12] = [
        "scid",
        "songText",
        "sbName",
        "number",
        "title",
        "category",
        "tune",
        "wordsBy",
        "musicBy",
        "notes",
        "usePrivate",
        "useBack",
    ];
    rows(db, "song", &SONG, 2, until, &mut |row, values, too_long| {
        let [id, words, book, song_number, title, category, tune, words_by, music_by, notes, own_look, picture] =
            values;
        let mut tally = Tally::default();
        let filled = |value: Value| usize::from(!text(value).trim().is_empty());
        tally.add(LeftKind::Notes, filled(tune) + filled(notes) + usize::from(number(&category) != 0));
        tally.add(LeftKind::Looks, usize::from(number(&own_look) != 0));
        tally.add(LeftKind::Media, usize::from(number(&picture) != 0));
        let says = SongSays {
            book: text(book),
            number: number(&song_number),
            title: text(title),
            words_by: text(words_by),
            music_by: text(music_by),
            text: text(words),
        };
        hold(&id, Holds::Song(Box::new(SongRow { id: row, too_long, says, tally })));
    })?;
    rows(db, "slideshow", &["scid", "name", "info"], 1, until, &mut |_, [id, name, info], _| {
        beside.add(LeftKind::Notes, usize::from(!text(info).trim().is_empty()));
        hold(&id, Holds::Slides(text(name)));
    })?;
    rows(db, "media", &["scid", "name", "path", "aRatio"], 1, until, &mut |_, [id, name, path, shape], _| {
        beside.add(LeftKind::Playback, usize::from(number(&shape) != 0));
        hold(&id, Holds::Media { name: text(name), path: text(path) });
    })?;
    rows(db, "announce", &["scid", "title"], 1, until, &mut |_, [id, title], _| {
        hold(&id, Holds::Announcement(text(title)));
    })?;
    Ok(held)
}

/// The slides of the slide shows, by the number each show is under: their names and paths, in the
/// order of their rows. (SoftProjector writes them in the show's order and shows them in that of the
/// rows; it never sorts by the place `porder` gives each.)
type Slides = HashMap<i64, Vec<(String, String)>>;

fn slides_in<R: Read + Seek>(db: &mut Database<R>, until: &dyn Fn() -> bool) -> Result<Slides, Reason> {
    let mut slides = Slides::new();
    rows(db, "slides", &["scid", "name", "path"], 1, until, &mut |_, [id, name, path], _| {
        slides.entry(number(&id)).or_default().push((text(name), text(path)));
    })?;
    Ok(slides)
}

/// Each row of a table: its number, the values of the columns named, and whether one was too long
/// to be read. A file without one of the first `needs` columns is refused; any other that isn't
/// there, as in a file of another version, has nothing in it. No rows for a table the file doesn't
/// have, but for `schedule`.
fn rows<R: Read + Seek, const N: usize>(
    db: &mut Database<R>,
    table: &str,
    columns: &[&str; N],
    needs: usize,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(i64, [Value; N], bool),
) -> Result<(), Reason> {
    if table != "schedule" && !db.has_table(table) {
        return Ok(());
    }
    let there = db.column_names(table)?;
    let asked: [bool; N] = std::array::from_fn(|at| {
        at < needs || columns.get(at).is_some_and(|column| there.iter().any(|name| name.eq_ignore_ascii_case(column)))
    });
    let named: Vec<&str> = columns.iter().zip(asked).filter(|(_, asked)| *asked).map(|(column, _)| *column).collect();
    db.rows_each(table, &named, MOST_TEXT as u64, &mut |row, too_long| {
        let mut values = row.values.into_iter();
        let values = asked.map(|asked| if asked { values.next().unwrap_or(Value::Null) } else { Value::Null });
        each(row.rowid, values, too_long);
        !until()
    })
}

fn text(value: Value) -> String {
    match value {
        Value::Text(text) => text,
        Value::Integer(number) => number.to_string(),
        _ => String::new(),
    }
}

/// A whole number, which a text can hold too; 0 for anything else.
fn number(value: &Value) -> i64 {
    match value {
        Value::Integer(number) => *number,
        Value::Text(text) => text.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// The place in the Bible a passage's text begins with ("John 3:16-18" of "John 3:16-18 For…"); all
/// of it when it has no chapter and verse.
fn place_in(caption: &str) -> &str {
    let is_digit = |at: usize| caption.as_bytes().get(at).is_some_and(u8::is_ascii_digit);
    let verse = caption.match_indices(':').map(|(at, _)| at).find(|at| *at > 0 && is_digit(at - 1) && is_digit(at + 1));
    let Some(verse) = verse else { return caption };
    let rest = &caption[verse + 1..];
    let end = rest.find(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '–' | ',' | ':')).unwrap_or(rest.len());
    caption[..verse + 1 + end].trim_end_matches(['-', '–', ',', ':'])
}

/// The path of a file, which may be written as an address (`file:///…`); `None` for none, for one
/// longer than any, for an address of another kind, and for one on another computer.
fn file_path(written: &str) -> Option<String> {
    let written = written.trim();
    if written.is_empty() || written.len() > LONGEST_PATH {
        return None;
    }
    let path = match written.split_once("://") {
        None => written.to_owned(),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => {
            let path = without_percents(rest);
            // "/C:/…" is "C:/…". (With a computer's name before the path it is that computer's.)
            let drive = path.strip_prefix('/').filter(|path| path.as_bytes().get(1) == Some(&b':'));
            match drive {
                Some(path) => path.to_owned(),
                None if path.starts_with('/') => path,
                None => return None,
            }
        }
        Some(_) => return None,
    };
    (!path.contains(char::REPLACEMENT_CHARACTER) && !is_on_server(&path)).then_some(path)
}

/// Text with each `%` and two digits as the byte they stand for.
fn without_percents(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let digit = |at: usize| after.get(at).and_then(|digit| char::from(*digit).to_digit(16));
        if let (b'%', Some(high), Some(low)) = (*first, digit(0), digit(1)) {
            bytes.push((high * 16 + low) as u8);
            rest = &after[2..];
        } else {
            bytes.push(*first);
            rest = after;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example;
#[cfg(test)]
mod tests;
