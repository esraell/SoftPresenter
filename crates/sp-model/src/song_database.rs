//! Songs EasyWorship (6 and later) keeps in two SQLite files side by side: `Songs.db`, whose table `song`
//! has a row for each song (its title, its writers, its copyright line), and `SongWords.db`,
//! whose table `word` has each song's words as rich text, by the number of the song's row.
//!
//! In the words, a paragraph marked as hidden from the slide names the slide's part ("Verse 1",
//! or whatever the person typed), and a marked empty paragraph starts the next slide. Words
//! without either mark, as songs brought along from older versions have, part their slides with an
//! empty line and may name a part on a line of its own. No order of singing is kept, and no second
//! language: a part sung again is written out again, and two languages are lines of one slide.
//!
//! Both files are only read, by [`crate::sqlite_read`], and neither is trusted: a song's words,
//! its slides and the file's songs are bounded. Every song listed is handed on, with its words or
//! with why it has none; nothing is left out unsaid.
//!
//! Learnt from public descriptions of the files and from other programs that read them, with none
//! of their code.

pub mod older;

use std::collections::HashMap;
use std::io::Cursor;

use crate::carried::CarriedSong;
use crate::import::{section_name, translated_lines, year_and_publisher};
use crate::reason::Reason;
use crate::rtf::{Paragraph, Paragraphs, rtf_paragraphs};
use crate::sqlite_read::{Database, Limits, Value};
use crate::{Arrangement, Copyright, Group, Object, Presentation, Role, Slide, Uuid, group_color, parse_song_text};

/// The most songs, and the most bytes of titles and writers, one database gives.
const SONGS: Limits = Limits { rows: 200_000, bytes: 64 * 1024 * 1024, ..Limits::NORMAL };
/// The most rows of words, and bytes of them.
const WORDS: Limits = Limits { rows: 400_000, ..Limits::NORMAL };
/// The longest title or copyright line read, and the most bytes of one song's words with their
/// formatting (a long song's come to some 40 KB).
const LONGEST_LINE: u64 = 64 * 1024;
const LONGEST_WORDS: u64 = 2 * 1024 * 1024;
/// The most slides of one song, and of all of them.
const SONG_SLIDES: usize = 2_000;
const ALL_SLIDES: usize = 500_000;
/// The longest hidden line taken for a part's name; a longer one is words, and is kept as words.
const LONGEST_NAME: usize = 60;

/// Why a song listed has no words to bring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoWords {
    /// The other file has none for it.
    Missing,
    /// They are there, with nothing in them.
    Empty,
    /// More than any song has.
    TooLong,
    /// Some letters can't be made out (a code page not read here, or bytes that are no text), and
    /// the song would come out wrong.
    Letters,
    /// Words of a song that isn't in the list of songs.
    Unlisted,
    /// They are damaged in the file, and the song would come out wrong or short.
    Damaged,
    /// Its file is only in the cloud, not on this computer: reading it would fetch it.
    InCloud,
}

/// A song as it is handed on: named by `key`, with what became of its words. (Its own title, empty
/// when it has none, is said even when the words can't come.)
fn carried(key: String, title: String, made: Result<(Presentation, Vec<String>), NoWords>) -> CarriedSong {
    let (song, wordless) = match made {
        Ok((song, wordless)) => (Ok(song), wordless),
        Err(why) => (Err(why), Vec::new()),
    };
    CarriedSong { key, library: None, title, song, behind: Vec::new(), boxes: Vec::new(), wordless, left: Vec::new() }
}

/// What `Songs.db` says of a song.
struct Details {
    title: String,
    copyright: Copyright,
}

/// Reads every song of the two files (their bytes, whole), handing each to `each` until `until`
/// says to stop, named by its row's number. An error is about a whole file: damaged, not of this kind, or holding more than
/// any church's songs. A damaged one is found out before any song is handed on.
pub fn read_song_database(
    songs: &[u8],
    words: &[u8],
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(CarriedSong),
) -> Result<(), Reason> {
    let mut listed = songs_listed(songs, until)?;
    if until() {
        return Ok(());
    }
    let mut db = Database::open(Cursor::new(words), WORDS)?;
    const COLUMNS: [&str; 2] = ["song_id", "words"];
    // Once through without keeping anything, so a damaged file is refused before any of its
    // songs has been handed on.
    db.rows_each("word", &COLUMNS, LONGEST_WORDS, &mut |_, _| !until())?;
    let mut slides = 0;
    let mut too_many = false;
    db.rows_each("word", &COLUMNS, LONGEST_WORDS, &mut |row, cut| {
        if until() {
            return false;
        }
        let mut values = row.values.into_iter();
        let id = match values.next() {
            Some(Value::Integer(id)) => Some(id),
            Some(Value::Text(id)) => id.trim().parse().ok(),
            _ => None,
        };
        let Some((id, details)) = id.and_then(|id| listed.remove_entry(&id)) else {
            // Words left by a song taken off the list (or a song's second words): said, not lost.
            each(carried(format!("words {}", row.rowid), String::new(), Err(NoWords::Unlisted)));
            return true;
        };
        let title = details.title.clone();
        let song = match values.next() {
            _ if cut => Err(NoWords::TooLong),
            Some(Value::Text(words)) => song_of(details, &rtf_paragraphs(words.as_bytes())),
            Some(Value::Blob(words)) => song_of(details, &rtf_paragraphs(&words)),
            _ => Err(NoWords::Empty),
        };
        let stored = carried(id.to_string(), title, song);
        slides += stored.song.as_ref().map_or(0, Presentation::slide_count);
        too_many = slides > ALL_SLIDES;
        each(stored);
        !too_many
    })?;
    if too_many {
        return Err(Reason::TextTooLarge);
    }
    // The songs the words' file has nothing for, in the list's order.
    let mut without: Vec<(i64, Details)> = listed.into_iter().collect();
    without.sort_by_key(|(id, _)| *id);
    for (id, details) in without {
        if until() {
            break;
        }
        each(carried(id.to_string(), details.title, Err(NoWords::Missing)));
    }
    Ok(())
}

/// The songs `Songs.db` lists, by their rows' numbers. A column a version of it doesn't have is
/// taken as empty; only the titles have to be there. Some of them only, once `until` says to stop.
fn songs_listed(songs: &[u8], until: &dyn Fn() -> bool) -> Result<HashMap<i64, Details>, Reason> {
    let mut db = Database::open(Cursor::new(songs), SONGS)?;
    let have = db.column_names("song")?;
    let mut columns = vec!["title"];
    for optional in ["author", "copyright", "administrator", "reference_number", "vendor_id"] {
        if have.iter().any(|name| name.eq_ignore_ascii_case(optional)) {
            columns.push(optional);
        }
    }
    let mut listed = HashMap::new();
    db.rows_each("song", &columns, LONGEST_LINE, &mut |row, _| {
        let said = |name: &str| -> String {
            let at = columns.iter().position(|column| *column == name);
            match at.and_then(|at| row.values.get(at)) {
                Some(Value::Text(text)) => one_line(text),
                Some(Value::Integer(number)) => number.to_string(),
                _ => String::new(),
            }
        };
        let (year, mut publisher) = year_and_publisher(&said("copyright"));
        if publisher.is_empty() {
            publisher = said("administrator");
        }
        let copyright = Copyright {
            artist: String::new(),
            author: said("author"),
            publisher,
            year,
            ccli_song: song_number(&said("reference_number"), &said("vendor_id")),
        };
        listed.insert(row.rowid, Details { title: said("title"), copyright });
        !until()
    })?;
    Ok(listed)
}

/// The song's number in the CCLI catalogue. `vendor_id` says where the song came from: with 2 (the
/// CCLI's own service) `reference_number` is its number there, from four digits up. Where it says
/// something else, either of the two may hold anything (a hymn's number in a book, 0 or 1), so
/// only a number that looks like one is taken: 5 to 8 digits, and none when the two disagree.
fn song_number(reference: &str, vendor: &str) -> String {
    let one = |said: &str, shortest: usize| {
        let said = said.trim();
        let number = (shortest..=8).contains(&said.len()) && said.bytes().all(|b| b.is_ascii_digit());
        (number && !said.starts_with('0')).then(|| said.to_owned())
    };
    let shortest = if vendor.trim() == "2" { 4 } else { 5 };
    match (one(reference, shortest), one(vendor, 5)) {
        (Some(a), Some(b)) if a != b => String::new(),
        (a, b) => a.or(b).unwrap_or_default(),
    }
}

/// Text as one tidy line: breaks and other signs that aren't letters as spaces, one at a time, and
/// no soft hyphens (unseen marks of where a word may be broken, which words copied from a web page
/// bring along: with them, the word isn't found).
fn one_line(text: &str) -> String {
    let seen = text.chars().filter(|c| *c != '\u{ad}');
    let spaced: String = seen.map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A part of a song: its name, if it has one, and its slides' lines.
struct Part {
    name: Option<String>,
    slides: Vec<Vec<String>>,
}

/// One song, from what is said of it and its words as they were read, with the names of its parts
/// that have no words (see [`CarriedSong::wordless`]).
fn song_of(details: Details, read: &Paragraphs) -> Result<(Presentation, Vec<String>), NoWords> {
    // Bytes that are no letter (in the words' code page, or the database's own encoding) come as
    // the replacement character.
    let broken = |text: &str| text.contains(char::REPLACEMENT_CHARACTER);
    if read.unknown_letters || broken(&details.title) || read.list.iter().any(|paragraph| broken(&paragraph.words)) {
        return Err(NoWords::Letters);
    }
    let parts = parts_of(&read.list);
    let slides: usize = parts.iter().map(|part| part.slides.len()).sum();
    if slides == 0 {
        return Err(NoWords::Empty);
    }
    if slides > SONG_SLIDES {
        return Err(NoWords::TooLong);
    }
    let Details { mut title, copyright } = details;
    if title.is_empty() {
        title = parts.iter().flat_map(|part| part.slides.iter().flatten()).next().cloned().unwrap_or_default();
    }
    let mut song = parse_song_text(&title, "");
    song.copyright = copyright;
    // Two languages by the rule words pasted in follow, over the whole song.
    let lines: Vec<Vec<&str>> =
        parts.iter().map(|part| part.slides.iter().flatten().map(String::as_str).collect()).collect();
    let translated = translated_lines(&lines);
    // A part sung again word for word is one group, sung twice.
    let mut order: Vec<usize> = Vec::new();
    let mut seen: HashMap<(&str, &[Vec<String>]), usize> = HashMap::new();
    let mut last_named: HashMap<&str, usize> = HashMap::new();
    let mut wordless: Vec<String> = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        if part.slides.is_empty() {
            // Only a name: the part of that name sung again, or one there are no words for.
            if let Some(name) = part.name.as_deref() {
                match last_named.get(name) {
                    Some(before) => order.push(*before),
                    None if wordless.iter().any(|said| said == name) => {}
                    None => wordless.push(name.to_owned()),
                }
            }
            continue;
        }
        if let Some(name) = part.name.as_deref() {
            if let Some(before) = seen.get(&(name, part.slides.as_slice())) {
                order.push(*before);
                last_named.insert(name, *before);
                continue;
            }
            seen.insert((name, part.slides.as_slice()), song.groups.len());
            last_named.insert(name, song.groups.len());
        }
        let name = part.name.clone().unwrap_or_default();
        let translated = translated.as_ref().and_then(|parts| parts.get(at)).map_or(&[][..], Vec::as_slice);
        order.push(song.groups.len());
        song.groups.push(Group {
            id: Uuid::new_v4(),
            color: group_color(&name),
            name,
            slides: slides_of(&part.slides, translated),
        });
    }
    if order.len() > song.groups.len() {
        let id = Uuid::new_v4();
        let groups = order.into_iter().filter_map(|at| song.groups.get(at)).map(|group| group.id).collect();
        song.arrangements.push(Arrangement { id, name: crate::AS_SUNG.to_owned(), groups, auto: false });
        song.arrangement = Some(id);
    }
    song.decode_lyric_references();
    Ok((song, wordless))
}

/// A part's slides: each one's lines, those of the other language (`translated`, a mark for each
/// line of the part, or none) in the translation's box. A slide of one language and the next of
/// the other are one slide, as when words in two languages are pasted in.
fn slides_of(slides: &[Vec<String>], translated: &[bool]) -> Vec<Slide> {
    let mut marks = translated.iter().copied();
    let mut paired: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
    for lines in slides {
        let (mut main, mut other) = (Vec::new(), Vec::new());
        for line in lines {
            if marks.next().unwrap_or(false) { other.push(line.as_str()) } else { main.push(line.as_str()) }
        }
        match paired.last_mut() {
            Some((before, translation)) if main.is_empty() && !before.is_empty() && translation.is_empty() => {
                *translation = other;
            }
            _ => paired.push((main, other)),
        }
    }
    paired
        .into_iter()
        .map(|(main, other)| {
            let mut boxes = Vec::new();
            if !main.is_empty() {
                boxes.push(Object::text(Role::primary(), main.join("\n")));
            }
            if !other.is_empty() {
                boxes.push(Object::text(Role::translation(), other.join("\n")));
            }
            Slide::new(boxes)
        })
        .collect()
}

/// The parts of a song's words, in the order they are written.
fn parts_of(paragraphs: &[Paragraph]) -> Vec<Part> {
    // Where the words mark their slides, an empty line is only a gap on one.
    let marked = paragraphs.iter().any(|paragraph| paragraph.slide);
    let named = paragraphs.iter().any(|paragraph| paragraph.label);
    let mut parts: Vec<Part> = Vec::new();
    let mut new_slide = true;
    for paragraph in paragraphs {
        new_slide |= paragraph.slide;
        if paragraph.label {
            let name = one_line(&paragraph.words);
            if name.chars().count() <= LONGEST_NAME {
                new_slide = true;
                // A slide with an empty name goes on in the part before.
                if !name.is_empty() {
                    start_part(&mut parts, part_name(&name).unwrap_or(name));
                }
                continue;
            }
        }
        let mut any = false;
        for line in paragraph.words.lines().map(one_line) {
            any = true;
            if line.is_empty() {
                new_slide |= !marked;
                continue;
            }
            if !marked
                && !named
                && let Some(name) = part_line(&line)
            {
                start_part(&mut parts, name);
                new_slide = true;
                continue;
            }
            if parts.is_empty() {
                parts.push(Part { name: None, slides: Vec::new() });
            }
            if let Some(part) = parts.last_mut() {
                match part.slides.last_mut() {
                    Some(slide) if !new_slide => slide.push(line),
                    _ => part.slides.push(vec![line]),
                }
                new_slide = false;
            }
        }
        if !any {
            new_slide |= !marked;
        }
    }
    // Slides that each name the same part are one part, unless it is the same words again. A name
    // with nothing under it, right after its part, is that part's empty slide.
    let mut together: Vec<Part> = Vec::new();
    for part in parts {
        match together.last_mut() {
            Some(before) if before.name.is_some() && before.name == part.name && before.slides != part.slides => {
                before.slides.extend(part.slides);
            }
            _ => together.push(part),
        }
    }
    together
}

fn start_part(parts: &mut Vec<Part>, name: String) {
    parts.push(Part { name: Some(name), slides: Vec::new() });
}

/// A part's name as SoftPresenter writes it ("VERSE 1:" and "[Verse 1]" are "Verse 1"), when it is
/// one it knows in a language it knows; any other name stays as the person wrote it.
fn part_name(name: &str) -> Option<String> {
    let inside = name.trim().strip_prefix(['[', '(']).and_then(|name| name.strip_suffix([']', ')'])).unwrap_or(name);
    section_name(inside)
}

/// The name of the part a line of words without marks names: one alone on its line, or one with a
/// short remark after it ("Chorus (pre)", "Chorus (2x)"), kept as the person wrote it.
fn part_line(line: &str) -> Option<String> {
    part_name(line).or_else(|| {
        let (name, remark) = line.strip_suffix(')')?.split_once('(')?;
        let name = section_name(name)?;
        (remark.chars().count() <= 12).then(|| format!("{name} ({remark})"))
    })
}

/// The two files made for tests, for other crates' tests too.
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example {
    use crate::sqlite_read::Value;
    use crate::sqlite_read::make::{Table, database};

    /// A song to put in the files: its title, and its words as they are kept (`None`: no words
    /// kept for it).
    pub struct Song<'a> {
        pub title: &'a str,
        pub author: &'a str,
        pub copyright: &'a str,
        pub number: &'a str,
        pub words: Option<String>,
    }

    impl<'a> Song<'a> {
        pub fn new(title: &'a str, words: impl Into<Option<String>>) -> Song<'a> {
            Song { title, author: "", copyright: "", number: "", words: words.into() }
        }
    }

    fn text(words: &str) -> Value {
        Value::Text(words.to_owned())
    }

    /// Words as the program writes them: each slide's part (empty for none) and its lines.
    pub fn rich_text(slides: &[(&str, &[&str])]) -> String {
        let letters = |line: &str| -> String {
            let mut out = String::new();
            for c in line.chars() {
                match c {
                    '\\' | '{' | '}' => out.extend(['\\', c]),
                    c if c.is_ascii() => out.push(c),
                    c => {
                        for unit in c.encode_utf16(&mut [0; 2]) {
                            out.push_str(&format!("\\u{}?", *unit as i16));
                        }
                    }
                }
            }
            out
        };
        let mut out = String::from("{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Tahoma;}}{\\colortbl ;}\n");
        for (at, (name, lines)) in slides.iter().enumerate() {
            if at > 0 {
                out.push_str("{\\pard\\sdslidemarker\\qc\\plain\\f0\\par}\n");
            }
            out.push_str(&format!("{{\\pard\\sdparawysiwghidden\\qc\\plain\\f0 {}\\par}}\n", letters(name)));
            for line in *lines {
                out.push_str(&format!("{{\\pard\\qc\\plain\\f0{{\\*\\sdfsreal 24}} {}\\par}}\n", letters(line)));
            }
        }
        out.push('}');
        out
    }

    /// `Songs.db` and `SongWords.db` of these songs, the numbers of the two files' rows apart.
    pub fn files(songs: &[Song]) -> (Vec<u8>, Vec<u8>) {
        let listed = songs.iter().zip(11..).map(|(song, id)| {
            let values = [song.title, song.author, song.copyright, "", song.number].map(text);
            (id, std::iter::once(Value::Null).chain(values).chain([Value::Integer(0)]).collect())
        });
        let words = songs.iter().zip(11..).filter_map(|(song, id)| Some((id, song.words.as_deref()?)));
        let words = words.enumerate().map(|(at, (id, words))| {
            (at as i64 + 1, vec![Value::Null, Value::Integer(id), text(words), Value::Blob(vec![1; 16])])
        });
        let songs = Table {
            name: "song",
            sql: "CREATE TABLE song (rowid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, title TEXT NOT NULL COLLATE UTF8_U_CI, author TEXT COLLATE UTF8_U_CI, copyright TEXT COLLATE UTF8_U_CI, administrator TEXT COLLATE UTF8_U_CI, reference_number TEXT, vendor_id INT64A)",
            rows: listed.collect(),
        };
        let words = Table {
            name: "word",
            sql: "CREATE TABLE word (rowid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, song_id INTEGER UNIQUE, words RTF, slide_uids BLOB)",
            rows: words.collect(),
        };
        (database(&[songs]), database(&[words]))
    }
}

#[cfg(test)]
mod tests;
