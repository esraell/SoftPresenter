//! Songs kept in one SQLite file whose table `songs` has a row for each, its `lyrics` a small XML
//! of `verse` elements with the kind of part (`type`, a letter), its number (`label`) and perhaps
//! a language (`lang`). Writers, songbooks, topics and sound files are in tables of their own,
//! joined by the numbers of their rows.
//!
//! In a verse, `[--}{--]` begins another slide, and `[---]` marks where it may be parted if it
//! doesn't fit; both part it here, so what was one full slide there can be two. `{it}…{/it}` is how
//! words look and `[G]` a chord. `verse_order` names the parts sung ("v1 c1 v2 c1"): a name
//! stands for every verse of that kind and number, a letter alone for every one of its kind.
//!
//! The layout is from the program's public source (docs/licences/song-documents.md); none of its
//! code is here. The file isn't trusted: it is read by [`crate::sqlite_read`] within limits, and so
//! are its lyrics.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek};

use crate::carried::{Carried, CarriedSong, LeftBehind, LeftKind, MOST_CARRIED_SONGS};
use crate::import::is_chord;
use crate::reading::{
    MOST_SLIDES, MOST_TEXT, PartNames, Tally, base_name, ccli_number, detail, one_line, short_name, song_xml, text_in,
};
use crate::reason::Reason;
use crate::sqlite_read::{Database, Limits, Row, Value};
use crate::sung_parts::{Lines, SungPart, once_each, order_of, song_of_parts};
use crate::{Copyright, NoWords, section_name, year_and_publisher};

const SONGS: Limits = Limits { rows: 200_000, ..Limits::NORMAL };
/// What the tables beside the songs come to: they are kept in memory while the songs are read.
const BESIDE: Limits = Limits { rows: 400_000, bytes: 32 * 1024 * 1024, ..Limits::NORMAL };
/// The longest name of a writer or a songbook, and the most of a kind one song is joined to.
const LONGEST_NAME: usize = 200;
const MOST_JOINED: usize = 50;
/// The longest text read of a table beside the songs.
const LONGEST_BESIDE: u64 = 64 * 1024;

/// The columns of a song that are read or counted, in the order they are asked for.
const COLUMNS: [&str; 14] = [
    "id",
    "title",
    "lyrics",
    "verse_order",
    "copyright",
    "ccli_number",
    "temporary",
    "alternate_title",
    "comments",
    "is_favourite",
    "theme_name",
    "song_book_id",
    "book_id",
    "song_number",
];
/// Those that say nothing more: the words again, for searching, and when the song was changed.
const NOT_SAID: [&str; 4] = ["search_title", "search_lyrics", "create_date", "last_modified"];
const TABLES: [&str; 10] = [
    "songs",
    "authors",
    "authors_songs",
    "song_books",
    "songs_songbooks",
    "topics",
    "songs_topics",
    "media_files",
    "media_files_songs",
    "metadata",
];

/// Whether an SQLite file is such a library: it has the tables of songs, of writers, and of who
/// wrote which. Only the file's list of tables is read.
pub fn is_verse_database<R: Read + Seek>(source: R) -> bool {
    Database::open(source, BESIDE)
        .is_ok_and(|db| ["songs", "authors", "authors_songs"].iter().all(|table| db.has_table(table)))
}

/// Reads every song of the file (its bytes, whole), handing each to `each`, then what stays behind,
/// until `until` says to stop. An error is about the whole file; a damaged one is found out before
/// any song is handed on.
pub fn read_verse_database(
    file: &[u8],
    names: PartNames,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
) -> Result<(), Reason> {
    read_at_most(file, names, until, each, MOST_CARRIED_SONGS)
}

/// [`read_verse_database`], with at most `most` songs handed on; the others are counted.
fn read_at_most(
    file: &[u8],
    names: PartNames,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
    most: usize,
) -> Result<(), Reason> {
    let mut db = Database::open(Cursor::new(file), BESIDE)?;
    let mut left = Tally::default();
    let mut beside = Beside::read(&mut db, until)?;
    left.add(LeftKind::Cut, beside.cut);
    for table in db.table_names().into_iter().map(str::to_owned).collect::<Vec<_>>() {
        if until() {
            return Ok(());
        }
        if !TABLES.contains(&table.as_str()) && !table.starts_with("sqlite_") && holds_rows(&mut db, &table) {
            left.named(LeftKind::Unknown, &table);
        }
    }

    let mut db = Database::open(Cursor::new(file), SONGS)?;
    let have = db.column_names("songs")?;
    for needed in ["title", "lyrics"] {
        if !have.iter().any(|name| name.eq_ignore_ascii_case(needed)) {
            return Err(Reason::NoColumn { table: "songs".to_owned(), column: needed.to_owned() });
        }
    }
    let known = |name: &&String| {
        COLUMNS.iter().any(|column| name.eq_ignore_ascii_case(column))
            || NOT_SAID.iter().any(|column| name.eq_ignore_ascii_case(column))
    };
    let mut columns: Vec<&str> =
        COLUMNS.into_iter().filter(|column| have.iter().any(|name| name.eq_ignore_ascii_case(column))).collect();
    let unknown_from = columns.len();
    columns.extend(have.iter().filter(|name| !known(name)).map(String::as_str));
    // Once through without keeping anything, so that a damaged file gives no songs at all.
    let longest = MOST_TEXT as u64;
    db.rows_each("songs", &columns, longest, &mut |_, _| !until())?;

    let mut songs = 0;
    db.rows_each("songs", &columns, longest, &mut |row, cut| {
        if until() {
            return false;
        }
        songs += 1;
        if songs > most {
            left.add(LeftKind::Cut, 1);
            return true;
        }
        let row = SongRow { row, columns: &columns, unknown_from };
        let song = row.song(cut, &mut beside, names, until);
        // (Stopped part way through it, it is no song.)
        let go_on = !until();
        if go_on {
            each(Carried::Song(Box::new(song)));
        }
        go_on
    })?;
    if until() {
        return Ok(());
    }
    // Sounds of songs that aren't there.
    for name in beside.sounds.into_values().flatten() {
        left.named(LeftKind::Sounds, &name);
    }
    left.done().into_iter().for_each(|kind| each(Carried::Left(kind)));
    Ok(())
}

/// What a table of another of the program's files holds, to say that it stays behind: how many
/// rows, with the first few names in a column; nothing for no rows.
pub fn rows_left_behind<R: Read + Seek>(
    source: R,
    table: &str,
    column: &str,
    kind: LeftKind,
) -> Result<Option<LeftBehind>, Reason> {
    let mut db = Database::open(source, BESIDE)?;
    let mut tally = Tally::default();
    db.rows_each(table, &[column], LONGEST_NAME as u64 * 4, &mut |row, _| {
        let name = text(row.values.first());
        tally.named(kind, if kind == LeftKind::Media { base_name(&name) } else { &name });
        true
    })?;
    Ok(tally.done().pop())
}

fn holds_rows<R: Read + Seek>(db: &mut Database<R>, table: &str) -> bool {
    let first = db.column_names(table).ok().and_then(|columns| columns.into_iter().next());
    let mut found = false;
    let read = first.map(|column| {
        db.rows_each(table, &[&column], 0, &mut |_, _| {
            found = true;
            false
        })
    });
    // One that can't be read isn't passed over either.
    found || !matches!(read, Some(Ok(())))
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Text(text)) => text.clone(),
        Some(Value::Blob(bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        Some(Value::Integer(number)) => number.to_string(),
        Some(Value::Real(number)) => number.to_string(),
        Some(Value::Null) | None => String::new(),
    }
}

fn number(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Integer(number)) => Some(*number),
        Some(Value::Text(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A name of a writer or a songbook, and whether it was cut to the longest there is.
type Named = (String, bool);

fn name_in(value: Option<&Value>) -> Named {
    let name = one_line(&text(value));
    match name.char_indices().nth(LONGEST_NAME) {
        Some((end, _)) => (name[..end].to_owned(), true),
        None => (name, false),
    }
}

/// What the other tables join to each song, by the song's number.
#[derive(Default)]
struct Beside {
    authors: HashMap<i64, Named>,
    written_by: HashMap<i64, Vec<i64>>,
    /// How many writers a song has past the most it is joined to.
    more_writers: HashMap<i64, usize>,
    /// The songs that say what a writer wrote: the words, the music or the translation.
    said_what: HashSet<i64>,
    books: HashMap<i64, Named>,
    /// The songbooks a song is in, and whether it has a number there.
    in_books: HashMap<i64, Vec<(i64, bool)>>,
    topics: HashMap<i64, usize>,
    sounds: HashMap<i64, Vec<String>>,
    /// Rows with a text longer than any there is, which was left out of them.
    cut: usize,
}

impl Beside {
    fn read(db: &mut Database<Cursor<&[u8]>>, until: &dyn Fn() -> bool) -> Result<Beside, Reason> {
        let mut beside = Beside::default();
        let mut cut = 0;
        let authors = ["id", "display_name", "first_name", "last_name"];
        cut += rows(db, "authors", &authors, until, &mut |row| {
            let mut name = name_in(row.get(1));
            if name.0.is_empty() {
                let [(first, cut), (last, also_cut)] = [name_in(row.get(2)), name_in(row.get(3))];
                name = (one_line(&format!("{first} {last}")), cut || also_cut);
            }
            if let Some(id) = number(row.first()) {
                beside.authors.insert(id, name);
            }
        })?;
        cut += rows(db, "authors_songs", &["song_id", "author_id", "author_type"], until, &mut |row| {
            if let (Some(song), Some(author)) = (number(row.first()), number(row.get(1))) {
                let authors = beside.written_by.entry(song).or_default();
                // (One who wrote the words and the music is there twice.)
                let is_new = !authors.contains(&author);
                if !text(row.get(2)).trim().is_empty() {
                    beside.said_what.insert(song);
                }
                if is_new && authors.len() < MOST_JOINED {
                    authors.push(author);
                } else if is_new {
                    *beside.more_writers.entry(song).or_default() += 1;
                }
            }
        })?;
        cut += rows(db, "song_books", &["id", "name"], until, &mut |row| {
            if let Some(id) = number(row.first()) {
                beside.books.insert(id, name_in(row.get(1)));
            }
        })?;
        cut += rows(db, "songs_songbooks", &["song_id", "songbook_id", "entry"], until, &mut |row| {
            if let (Some(song), Some(book)) = (number(row.first()), number(row.get(1))) {
                let numbered = !text(row.get(2)).trim().is_empty();
                beside.in_books.entry(song).or_default().push((book, numbered));
            }
        })?;
        cut += rows(db, "songs_topics", &["song_id"], until, &mut |row| {
            if let Some(song) = number(row.first()) {
                *beside.topics.entry(song).or_default() += 1;
            }
        })?;
        // A sound names its song, or, in older files, a table of its own joins them.
        let mut files: HashMap<i64, String> = HashMap::new();
        cut += rows(db, "media_files", &["id", "song_id", "file_path", "file_name"], until, &mut |row| {
            let path = row.get(2).filter(|path| **path != Value::Null).or(row.get(3));
            let name = file_in(&text(path));
            match (number(row.get(1)), number(row.first())) {
                (Some(song), _) => beside.sounds.entry(song).or_default().push(name),
                (None, Some(id)) => _ = files.insert(id, name),
                (None, None) => {}
            }
        })?;
        cut += rows(db, "media_files_songs", &["song_id", "media_file_id"], until, &mut |row| {
            let file = number(row.get(1)).and_then(|file| files.remove(&file));
            if let (Some(song), Some(file)) = (number(row.first()), file) {
                beside.sounds.entry(song).or_default().push(file);
            }
        })?;
        beside.cut = cut;
        // No song has the number of its row below nothing: what is left belongs to none.
        beside.sounds.entry(i64::MIN).or_default().extend(files.into_values());
        Ok(beside)
    }
}

/// The rows of a table the file may not have, with nothing for a column it doesn't have. Gives how
/// many had a text too long to read, for which they have nothing.
fn rows(
    db: &mut Database<Cursor<&[u8]>>,
    table: &str,
    columns: &[&str],
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(&[Value]),
) -> Result<usize, Reason> {
    let mut cut = 0;
    if !db.has_table(table) {
        return Ok(cut);
    }
    let have = db.column_names(table)?;
    let there = |column: &str| have.iter().any(|name| name.eq_ignore_ascii_case(column));
    let asked: Vec<&str> = columns.iter().copied().filter(|column| there(column)).collect();
    db.rows_each(table, &asked, LONGEST_BESIDE, &mut |row, is_cut| {
        cut += usize::from(is_cut);
        let mut values = row.values.into_iter();
        let all: Vec<Value> = columns
            .iter()
            .map(|column| if there(column) { values.next().unwrap_or(Value::Null) } else { Value::Null })
            .collect();
        each(&all);
        !until()
    })?;
    Ok(cut)
}

/// The name of the file a sound's path ends in: a path, or JSON with a list of a path's parts.
fn file_in(path: &str) -> String {
    let json: Option<serde_json::Value> = serde_json::from_str(path).ok();
    let parts = json
        .as_ref()
        .and_then(|json| json.get("parts").or(json.get("__Path__")))
        .and_then(|parts| parts.as_array()?.last()?.as_str());
    short_name(base_name(parts.unwrap_or(path)))
}

/// One row of the songs.
struct SongRow<'a> {
    row: Row,
    columns: &'a [&'a str],
    /// Where the columns no song is known to have begin.
    unknown_from: usize,
}

impl SongRow<'_> {
    fn value(&self, column: &str) -> Option<&Value> {
        self.row.values.get(self.columns.iter().position(|name| *name == column)?)
    }

    fn text(&self, column: &str) -> String {
        text(self.value(column))
    }

    fn song(&self, cut: bool, beside: &mut Beside, names: PartNames, until: &dyn Fn() -> bool) -> CarriedSong {
        let mut tally = Tally::default();
        let id = number(self.value("id")).unwrap_or(self.row.rowid);
        let title = detail(&self.text("title"), &mut tally);
        for more in ["alternate_title", "comments"] {
            tally.add(LeftKind::Notes, usize::from(!self.text(more).trim().is_empty()));
        }
        tally.add(LeftKind::Notes, usize::from(number(self.value("is_favourite")) == Some(1)));
        tally.add(LeftKind::Looks, usize::from(!self.text("theme_name").trim().is_empty()));
        for (name, value) in self.columns.iter().zip(&self.row.values).skip(self.unknown_from) {
            if !matches!(value, Value::Null | Value::Integer(0)) && !text(Some(value)).trim().is_empty() {
                tally.named(LeftKind::Unknown, name);
            }
        }
        tally.add(LeftKind::Notes, beside.topics.remove(&id).unwrap_or(0));
        for name in beside.sounds.remove(&id).unwrap_or_default() {
            tally.named(LeftKind::Sounds, &name);
        }
        let mut in_books = beside.in_books.remove(&id).unwrap_or_default();
        // An older file has the one songbook in the song's own row.
        if let Some(book) = number(self.value("song_book_id").or(self.value("book_id"))).filter(|book| *book != 0) {
            in_books.push((book, !self.text("song_number").trim().is_empty()));
        }
        // It comes in under its first songbook; its numbers, and any further songbook, stay behind.
        tally.add(LeftKind::Notes, in_books.iter().filter(|(_, numbered)| *numbered).count());
        tally.add(LeftKind::Notes, in_books.len().saturating_sub(1));
        let library = in_books.first().and_then(|(book, _)| beside.books.get(book));
        let library = library.filter(|(name, _)| !name.is_empty());
        tally.add(LeftKind::Cut, usize::from(library.is_some_and(|(_, cut)| *cut)));
        let library = library.map(|(name, _)| name.clone());

        tally.add(LeftKind::Notes, usize::from(beside.said_what.remove(&id)));
        let authors = beside.written_by.remove(&id).unwrap_or_default();
        let authors: Vec<&Named> = authors.iter().filter_map(|author| beside.authors.get(author)).collect();
        tally.add(LeftKind::Cut, authors.iter().filter(|(_, cut)| *cut).count());
        tally.add(LeftKind::Cut, beside.more_writers.remove(&id).unwrap_or(0));
        let authors = authors.into_iter().map(|(name, _)| name.clone()).collect();
        let (year, publisher) = year_and_publisher(&detail(&self.text("copyright"), &mut tally));
        let copyright = Copyright {
            artist: String::new(),
            author: once_each(authors).join(", "),
            publisher,
            year,
            ccli_song: ccli_number(&self.text("ccli_number"), &mut tally),
        };
        let made = if number(self.value("temporary")) == Some(1) {
            // Kept only for a service it was opened with: the program lists it nowhere.
            Err(NoWords::Unlisted)
        } else if cut {
            Err(NoWords::TooLong)
        } else {
            verses_of(&self.text("lyrics"), &mut tally).and_then(|verses| {
                let (parts, marks) = parts_of(&verses, names, &mut tally);
                let written = self.text("verse_order").to_lowercase();
                let (order, missing) = order_of(&written, parts.len(), |name, part| marks[part].is(name), &mut tally);
                // (A part of a kind the app has no name for is named as the order has it.)
                let named = |name: &&str| {
                    let known = Mark::of_name(name).name(names);
                    if known.is_empty() { short_name(name) } else { known }
                };
                let missing: Vec<String> = missing.iter().map(named).collect();
                let (song, wordless) = song_of_parts(&title, copyright, &parts, &order, until)?;
                Ok((song, once_each([wordless, missing].concat())))
            })
        };
        let (song, wordless) = match made {
            Ok((song, wordless)) => (Ok(song), wordless),
            Err(why) => (Err(why), Vec::new()),
        };
        CarriedSong {
            key: id.to_string(),
            library,
            title,
            song,
            behind: Vec::new(),
            boxes: Vec::new(),
            wordless,
            left: tally.done(),
        }
    }
}

/// Which part of a song a verse is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Mark {
    /// The kind as it is written, in small letters: `v`, or a whole word in old files.
    kind: String,
    label: String,
}

impl Mark {
    fn new(kind: &str, label: &str) -> Mark {
        let label = short_name(label).to_lowercase();
        Mark { kind: short_name(kind).to_lowercase(), label: if label.is_empty() { "1".to_owned() } else { label } }
    }

    /// The part a name in an order stands for.
    fn of_name(name: &str) -> Mark {
        let kind = name.chars().next().map_or(0, char::len_utf8);
        Mark::new(&name[..kind], &name[kind..])
    }

    /// Whether a name in an order, in small letters, stands for this part: by the kind's first
    /// letter, and the number if it has one.
    fn is(&self, name: &str) -> bool {
        let mut letters = name.chars();
        letters.next() == self.kind.chars().next() && (letters.as_str().is_empty() || letters.as_str() == self.label)
    }

    fn name(&self, names: PartNames) -> String {
        let kind = match self.kind.as_str() {
            "v" | "verse" => "verse",
            "c" | "chorus" => "chorus",
            "b" | "bridge" => "bridge",
            "p" | "pre-chorus" => "prechorus",
            "i" | "intro" => "intro",
            "e" | "ending" => "ending",
            // Any other part: the app has no name for it.
            kind if kind.chars().count() < 2 || kind == "other" => return String::new(),
            // A word of the program's own language.
            kind => {
                let written = format!("{kind} {}", self.label);
                return section_name(&written).unwrap_or(written);
            }
        };
        match self.label.parse() {
            Ok(number) => names(kind, Some(number)),
            Err(_) => format!("{} {}", names(kind, None), self.label),
        }
    }
}

struct Verse {
    mark: Mark,
    language: String,
    slides: Vec<Vec<String>>,
}

fn verses_of(lyrics: &str, tally: &mut Tally) -> Result<Vec<Verse>, NoWords> {
    let lyrics = lyrics.trim_start_matches('\u{feff}').trim();
    let mut verses = Vec::new();
    if !lyrics.starts_with('<') {
        // As the first versions kept them: verses with an empty line between them.
        for (at, verse) in
            lyrics.replace("\r\n", "\n").split("\n\n").filter(|verse| !verse.trim().is_empty()).enumerate()
        {
            if at >= MOST_SLIDES {
                return Err(NoWords::TooLong);
            }
            let mark = Mark::new("v", &(at + 1).to_string());
            verses.push(Verse { mark, language: String::new(), slides: slides_of(verse, tally) });
        }
        return Ok(verses);
    }
    let document = song_xml(lyrics).map_err(|why| match why {
        Reason::DocumentTooLarge => NoWords::TooLong,
        _ => NoWords::Damaged,
    })?;
    let is_in =
        |node: &roxmltree::Node, name: &str| node.parent_element().is_some_and(|above| above.tag_name().name() == name);
    for node in document.root().descendants().filter(roxmltree::Node::is_element) {
        match node.tag_name().name() {
            "song" if node.parent_element().is_none() => continue,
            "lyrics" if node.parent_element().is_none() || is_in(&node, "song") => continue,
            // (One inside another is counted: its words are among that one's.)
            "verse" if is_in(&node, "lyrics") => {}
            name => {
                tally.named(LeftKind::Unknown, name);
                continue;
            }
        }
        if verses.len() >= MOST_SLIDES {
            return Err(NoWords::TooLong);
        }
        for attribute in node.attributes() {
            if !matches!(attribute.name(), "type" | "label" | "lang") && !attribute.value().is_empty() {
                tally.named(LeftKind::Unknown, attribute.name());
            }
        }
        let said = |name: &str| node.attribute(name).unwrap_or_default();
        verses.push(Verse {
            mark: Mark::new(said("type"), said("label")),
            language: short_name(said("lang")).to_lowercase(),
            slides: slides_of(&text_in(node), tally),
        });
    }
    Ok(verses)
}

/// The parts, each with its mark: a verse in another language than the song's first is the
/// translation of the last part of its mark, slide by slide.
fn parts_of(verses: &[Verse], names: PartNames, tally: &mut Tally) -> (Vec<SungPart>, Vec<Mark>) {
    let main = verses.first().map(|verse| verse.language.as_str()).unwrap_or_default();
    let second = verses.iter().map(|verse| verse.language.as_str()).find(|language| *language != main);
    let mut parts: Vec<SungPart> = Vec::new();
    let mut marks: Vec<Mark> = Vec::new();
    // The last part of each mark, and whether it has its translation.
    let mut last: HashMap<&Mark, (usize, bool)> = HashMap::new();
    let mut third: HashSet<&str> = HashSet::new();
    for verse in verses {
        let lines = |slides: &[Vec<String>]| -> Vec<Lines> {
            slides.iter().map(|main| Lines { main: main.clone(), other: Vec::new() }).collect()
        };
        if verse.language != main
            && let Some((part, translated)) = last.get_mut(&verse.mark)
        {
            if Some(verse.language.as_str()) != second {
                if third.insert(&verse.language) {
                    tally.named(LeftKind::Languages, &verse.language);
                }
                continue;
            }
            if !*translated {
                *translated = true;
                let slides = &mut parts[*part].slides;
                slides.resize(slides.len().max(verse.slides.len()), Lines::default());
                for (slide, other) in slides.iter_mut().zip(&verse.slides) {
                    slide.other.clone_from(other);
                }
                continue;
            }
        }
        // More of the part before it.
        if marks.last() == Some(&verse.mark)
            && last.get(&verse.mark).is_some_and(|(_, translated)| !translated)
            && let Some(part) = parts.last_mut()
        {
            part.slides.extend(lines(&verse.slides));
            continue;
        }
        last.insert(&verse.mark, (parts.len(), false));
        parts.push(SungPart { name: verse.mark.name(names), slides: lines(&verse.slides) });
        marks.push(verse.mark.clone());
    }
    (parts, marks)
}

/// A verse's slides, each its lines of words.
fn slides_of(verse: &str, tally: &mut Tally) -> Vec<Vec<String>> {
    // The names of the marks for looks that are closed somewhere in the verse: any other word in
    // such brackets is the person's own.
    let closed: HashSet<&str> = verse
        .split("{/")
        .skip(1)
        .filter_map(|rest| Some(rest.split_once('}')?.0))
        .filter(|name| is_word(name))
        .collect();
    verse
        .split("[--}{--]")
        .flat_map(|slide| slide.split("[---]"))
        .map(|slide| {
            let words = without_marks(slide, &closed, tally);
            words.lines().map(one_line).filter(|line| !line.is_empty()).collect()
        })
        .filter(|slide: &Vec<String>| !slide.is_empty())
        .collect()
}

fn is_word(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// Words without the chords and the marks for looks in them, which are counted.
fn without_marks(words: &str, closed: &HashSet<&str>, tally: &mut Tally) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(at) = rest.find(['{', '[', '<']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let close = match rest.as_bytes()[0] {
            b'{' => '}',
            b'[' => ']',
            _ => '>',
        };
        // (A mark is short: the end of one is looked for no further than that.)
        let end = rest.char_indices().take(40).find(|(_, c)| *c == close).map(|(end, _)| end);
        let Some(end) = end else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
            continue;
        };
        let inside = &rest[1..end];
        let ends = inside.strip_prefix('/');
        let is_break = inside.trim_end_matches(['/', ' ']).eq_ignore_ascii_case("br");
        let is_mark = match close {
            '}' => closed.contains(ends.unwrap_or(inside)),
            ']' => is_chord_mark(inside),
            _ => matches!(ends.unwrap_or(inside), "sup" | "em"),
        };
        if is_break && close != ']' {
            out.push('\n');
        } else if is_mark {
            let kind = if close == ']' { LeftKind::Chords } else { LeftKind::Looks };
            tally.add(kind, usize::from(ends.is_none()));
        } else {
            out.push_str(&rest[..1]);
            rest = &rest[1..];
            continue;
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Whether what stands in square brackets is a chord, with the notes named as in English, in German
/// (H) or as Do, Re, Mi; a sign before it, as `=` for the song's key, belongs to it.
fn is_chord_mark(inside: &str) -> bool {
    const NOTES: [(&str, &str); 8] =
        [("Do", "C"), ("Re", "D"), ("Mi", "E"), ("Fa", "F"), ("Sol", "G"), ("La", "A"), ("Si", "B"), ("H", "B")];
    let chord = inside.trim().trim_start_matches(['=', '(', '|']).trim_end_matches(')');
    let in_letters = |note: &str| {
        let known = NOTES.iter().find_map(|(name, letter)| Some(format!("{letter}{}", note.strip_prefix(name)?)));
        known.unwrap_or_else(|| note.to_owned())
    };
    chord.is_empty()
        || chord == "N.C."
        || is_chord(chord)
        || is_chord(&chord.split('/').map(in_letters).collect::<Vec<_>>().join("/"))
}

#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example;
#[cfg(test)]
mod tests;
