//! The database the songs of [`crate::section_song`] are kept in, read as the text it is: a
//! `.script` with every statement that makes the tables and their rows, a line each, and a `.log`
//! with what was changed since, in the same words. The program seldom closes its database, so the
//! log nearly always has changes, and the two are read together.
//!
//! It is read strictly: only what a session kept (`COMMIT`) counts, and a statement that changes
//! the songs in a way not followed here is an error about the whole library, as what is read then
//! might not be what the program shows. How the files are laid out is from their engine's published
//! guide and the program's public source (docs/licences/song-documents.md); no code of either is
//! here. The files aren't trusted: what they hold is bounded, and nothing in them is run.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use crate::NoWords;
use crate::carried::{Carried, CarriedSong, LeftKind, MOST_CARRIED_SONGS};
use crate::reading::{MOST_TEXT, PartNames, Tally, one_line};
use crate::reason::Reason;
use crate::section_song::{Kept, sections_of, song_kept};

/// The table of songs, and the schema it is in.
const SONGS: &str = "SONGS";
const SCHEMA: &str = "PUBLIC";
/// The most songs kept while the files are read, and the most of them changed and not yet kept.
const MOST_ROWS: usize = 200_000;
const MOST_COLUMNS: usize = 200;
const MOST_SESSIONS: usize = 100_000;

/// Columns that are read or counted by name; any other that is filled is counted as unknown.
const KNOWN: [&str; 15] = [
    "ID",
    "TITLE",
    "AUTHOR",
    "LYRICS",
    "CCLI",
    "COPYRIGHT",
    "YEAR",
    "PUBLISHER",
    "SONGSEQUENCE",
    "KEY",
    "CAPO",
    "INFO",
    "THEME_ID",
    "BACKGROUND",
    "TRANSLATIONS",
];

/// Whether text begins as such a database: a statement in it makes a table of songs with lyrics.
/// `head`: as much of the file as is looked at; its last line may be cut.
pub fn begins_as_section_script(head: &[u8]) -> bool {
    let mut library = Library::default();
    for line in head.split_inclusive(|byte| *byte == b'\n').filter(|line| line.ends_with(b"\n")) {
        if library.follow(line, false).is_err() {
            return false;
        }
        if library.columns.is_some() {
            return library.place("LYRICS").is_some() && library.place("TITLE").is_some();
        }
    }
    false
}

/// Reads every song of the database, handing each to `each`, then what stays behind, until `until`
/// says to stop. `log`: empty for none. `translated`: how many songs have words in other languages,
/// from the file beside with what is too large for a row ([`count_translated`]); `None` without
/// it. An error is about the whole library, and comes before any song.
pub fn read_section_script(
    script: &[u8],
    log: &[u8],
    translated: Option<usize>,
    names: PartNames,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
) -> Result<(), Reason> {
    let mut library = Library::default();
    let mut left = Tally::default();
    for (file, is_log) in [(script, false), (log, true)] {
        for line in file.split_inclusive(|byte| *byte == b'\n') {
            if until() {
                return Ok(());
            }
            if !line.ends_with(b"\n") {
                // A file cut short. The last line of a log is, when the computer stopped.
                if !is_log {
                    return Err(Reason::OlderDamaged);
                }
                left.add(LeftKind::Cut, 1);
                continue;
            }
            library.follow(line, is_log)?;
        }
    }
    // Changes that were never kept.
    left.add(LeftKind::Cut, library.sessions.values().map(|session| session.changes.len()).sum());
    if library.columns.is_none() {
        return Err(Reason::NoTable(SONGS.to_owned()));
    }
    for needed in ["TITLE", "LYRICS"] {
        if library.place(needed).is_none() {
            return Err(Reason::NoColumn { table: SONGS.to_owned(), column: needed.to_owned() });
        }
    }

    let mut with_languages = 0;
    for (at, (id, row)) in library.rows.iter().enumerate() {
        if until() {
            return Ok(());
        }
        if at >= MOST_CARRIED_SONGS {
            left.add(LeftKind::Cut, 1);
            continue;
        }
        let values = values_of(row).ok_or(Reason::OlderDamaged)?;
        with_languages += usize::from(match library.value(&values, "TRANSLATIONS") {
            Some(Value::Bytes(map)) => count_translated(map.as_slice(), until).is_ok_and(|filled| filled > 0),
            Some(Value::Null) | None => false,
            Some(_) => true,
        });
        let song = library.song(*id, &values, names, until);
        if until() {
            return Ok(());
        }
        each(Carried::Song(Box::new(song)));
    }
    if until() {
        return Ok(());
    }
    // Which words are which song's isn't said anywhere that can be read: they are counted.
    left.add(LeftKind::Languages, translated.map_or(with_languages, |translated| translated.min(with_languages)));
    left.done().into_iter().for_each(|kind| each(Carried::Left(kind)));
    Ok(())
}

/// How many filled lists of words in other languages a file holds. Each is a map as Java writes an
/// object out (its published serialization format), so its beginning, and how many it has, are at
/// fixed places.
pub fn count_translated(source: impl Read, until: &dyn Fn() -> bool) -> std::io::Result<usize> {
    const BEGINS: &[u8] = b"\xAC\xED\x00\x05sr\x00\x11java.util.HashMap";
    /// After that: what the class is (36 bytes), the end of it, its two fields (8 bytes), and a
    /// block of 8 bytes with how many it has room for and how many there are.
    const BLOCK: usize = 25 + 36 + 2 + 8;
    const LENGTH: usize = BLOCK + 2 + 8;
    const PIECE: u64 = 1024 * 1024;
    /// More than any such file has.
    const MOST: u64 = 16 * 1024 * 1024 * 1024;
    let mut source = source.take(MOST);
    let mut held: Vec<u8> = Vec::new();
    let mut count = 0;
    while !until() && source.by_ref().take(PIECE).read_to_end(&mut held)? > 0 {
        count += held
            .windows(LENGTH)
            .filter(|map| map[0] == BEGINS[0] && map.starts_with(BEGINS))
            .filter(|map| map[BLOCK..BLOCK + 2] == [0x77, 8] && map[BLOCK + 6..].iter().any(|byte| *byte != 0))
            .count();
        held.drain(..held.len().saturating_sub(LENGTH - 1));
    }
    Ok(count)
}

/// A value of a row.
#[derive(Debug, PartialEq)]
enum Value {
    Null,
    Text(String),
    Number(String),
    Bytes(Vec<u8>),
    Other,
}

/// What one session does before it keeps it.
#[derive(Default)]
struct Session<'a> {
    schema: Option<String>,
    changes: Vec<Change<'a>>,
}

enum Change<'a> {
    Insert(i64, &'a [u8]),
    Delete(i64),
}

/// The songs as the statements so far leave them.
#[derive(Default)]
struct Library<'a> {
    /// The columns of the table of songs, once it is made.
    columns: Option<Vec<String>>,
    /// Each song by its number: what stands after `VALUES`.
    rows: BTreeMap<i64, &'a [u8]>,
    sessions: HashMap<&'a [u8], Session<'a>>,
    /// The session whose statements these are.
    session: &'a [u8],
    waiting: usize,
}

impl<'a> Library<'a> {
    fn place(&self, column: &str) -> Option<usize> {
        self.columns.as_ref()?.iter().position(|name| name == column)
    }

    fn value<'v>(&self, values: &'v [Value], column: &str) -> Option<&'v Value> {
        values.get(self.place(column)?)
    }

    /// Takes in one statement. In a script each counts at once, and in a log when it is kept.
    fn follow(&mut self, line: &'a [u8], is_log: bool) -> Result<(), Reason> {
        let mut line = line.trim_ascii();
        // `/*C3*/`: the statements from here on are session 3's.
        if is_log && let Some(rest) = line.strip_prefix(b"/*C") {
            let end = rest.windows(2).position(|pair| pair == b"*/").ok_or(Reason::OlderDamaged)?;
            self.session = &rest[..end];
            line = &rest[end + 2..];
        }
        let session = self.session;
        if !self.sessions.contains_key(session) {
            if self.sessions.len() >= MOST_SESSIONS {
                return Err(Reason::TooMuch);
            }
            self.sessions.insert(session, Session::default());
        }
        let mut words = Words(line);
        let Some(first) = words.word() else { return Ok(()) };
        match first.as_str() {
            "COMMIT" => {
                let kept = self.sessions.get_mut(session).map(|session| std::mem::take(&mut session.changes));
                kept.into_iter().flatten().try_for_each(|change| {
                    self.waiting -= 1;
                    self.keep(change)
                })?;
            }
            "ROLLBACK" | "DISCONNECT" => {
                if let Some(session) = self.sessions.get_mut(session) {
                    if words.word().is_some_and(|to| to == "TO") && !session.changes.is_empty() {
                        // Back to a place in the middle.
                        return Err(Reason::UnclearTable);
                    }
                    self.waiting -= session.changes.len();
                    session.changes.clear();
                }
            }
            "SET" => {
                if words.word().is_some_and(|what| what == "SCHEMA")
                    && let Some(schema) = words.word()
                    && let Some(session) = self.sessions.get_mut(session)
                {
                    session.schema = Some(schema);
                }
            }
            "CREATE" => {
                // The kind of table, if it says one, comes before the word.
                let kinds: Vec<String> =
                    std::iter::from_fn(|| words.word()).take(4).take_while(|word| word != "TABLE").collect();
                if kinds.len() < 4 && self.is_songs(&mut words) {
                    if self.columns.is_some() || kinds.iter().any(|kind| kind == "CACHED" || kind == "TEXT") {
                        // (The rows of such a table are in a file of their own.)
                        return Err(Reason::UnclearTable);
                    }
                    self.columns = Some(columns_of(words.0).ok_or(Reason::UnclearTable)?);
                }
            }
            "ALTER" => {
                if words.word().is_some_and(|what| what == "TABLE") && self.is_songs(&mut words) {
                    self.alter(&mut words)?;
                }
            }
            "INSERT" => {
                if words.word().is_some_and(|word| word == "INTO") && self.is_songs(&mut words) {
                    if words.word().is_none_or(|word| word != "VALUES") {
                        return Err(Reason::UnclearTable);
                    }
                    let row = words.0;
                    let values = values_of(row).ok_or(Reason::OlderDamaged)?;
                    let id = self.place("ID").ok_or(Reason::UnclearTable)?;
                    let id = match values.get(id) {
                        Some(Value::Number(id)) => id.parse().map_err(|_| Reason::UnclearTable)?,
                        _ => return Err(Reason::UnclearTable),
                    };
                    if self.columns.as_ref().is_none_or(|columns| columns.len() != values.len()) {
                        return Err(Reason::UnclearTable);
                    }
                    self.change(Change::Insert(id, row), is_log)?;
                }
            }
            "DELETE" => {
                if words.word().is_some_and(|word| word == "FROM") && self.is_songs(&mut words) {
                    let id = deleted(&mut words).ok_or(Reason::UnclearTable)?;
                    self.change(Change::Delete(id), is_log)?;
                }
            }
            // None of these is followed when it is about the songs.
            "UPDATE" if self.is_songs(&mut words) => return Err(Reason::UnclearTable),
            "MERGE" | "TRUNCATE" | "DROP" => match words.word().as_deref() {
                Some("TABLE" | "INTO") if self.is_songs(&mut words) => return Err(Reason::UnclearTable),
                Some("SCHEMA") => return Err(Reason::UnclearTable),
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    /// Whether the table named next is the songs', in the schema named with it or the session's.
    fn is_songs(&self, words: &mut Words) -> bool {
        let Some(mut table) = words.word() else { return false };
        let set = self.sessions.get(self.session).and_then(|session| session.schema.as_deref());
        let mut schema = set.unwrap_or(SCHEMA).to_owned();
        if words.sign(b'.') {
            let Some(inside) = words.word() else { return false };
            schema = std::mem::replace(&mut table, inside);
        }
        table == SONGS && schema == SCHEMA
    }

    fn alter(&mut self, words: &mut Words) -> Result<(), Reason> {
        let does = (words.word(), words.word());
        match (does.0.as_deref(), does.1.as_deref()) {
            // What must hold for the rows, and where the next number starts.
            (Some("ADD"), Some("CONSTRAINT" | "UNIQUE" | "PRIMARY" | "FOREIGN" | "CHECK")) => {}
            (Some("DROP"), Some("CONSTRAINT")) => {}
            (Some("ADD"), Some(column)) => {
                let column = if column == "COLUMN" { words.word() } else { Some(column.to_owned()) };
                // (`IF NOT EXISTS`, before the name.)
                let maybe = column.as_deref() == Some("IF");
                let column = if maybe { words.word().and(words.word()).and(words.word()) } else { column };
                let column = column.ok_or(Reason::UnclearTable)?;
                if maybe && self.place(&column).is_some() {
                    return Ok(());
                }
                // One put between others would move them.
                while let Some(word) = words.any() {
                    if word == "BEFORE" {
                        return Err(Reason::UnclearTable);
                    }
                }
                let columns = self.columns.as_mut().ok_or(Reason::UnclearTable)?;
                if columns.len() >= MOST_COLUMNS {
                    return Err(Reason::TooManyColumns);
                }
                columns.push(column);
            }
            (Some("ALTER"), Some(_)) => {
                while let Some(word) = words.any() {
                    if word == "RENAME" {
                        return Err(Reason::UnclearTable);
                    }
                }
            }
            _ => return Err(Reason::UnclearTable),
        }
        Ok(())
    }

    fn change(&mut self, change: Change<'a>, is_log: bool) -> Result<(), Reason> {
        if !is_log {
            return self.keep(change);
        }
        self.waiting += 1;
        if self.waiting > MOST_ROWS {
            return Err(Reason::TooManyRows);
        }
        if let Some(session) = self.sessions.get_mut(self.session) {
            session.changes.push(change);
        }
        Ok(())
    }

    fn keep(&mut self, change: Change<'a>) -> Result<(), Reason> {
        match change {
            Change::Insert(id, row) => _ = self.rows.insert(id, row),
            Change::Delete(id) => _ = self.rows.remove(&id),
        }
        if self.rows.len() > MOST_ROWS { Err(Reason::TooManyRows) } else { Ok(()) }
    }

    fn song(&self, id: i64, values: &[Value], names: PartNames, until: &dyn Fn() -> bool) -> CarriedSong {
        let said = |column: &str| match self.value(values, column) {
            Some(Value::Text(text) | Value::Number(text)) => text.as_str(),
            _ => "",
        };
        let filled = |column: &str| usize::from(!said(column).trim().is_empty());
        let mut tally = Tally::default();
        tally.add(LeftKind::Chords, filled("KEY") + usize::from(!matches!(said("CAPO").trim(), "" | "0")));
        tally.add(LeftKind::Notes, filled("INFO"));
        tally.add(LeftKind::Looks, filled("THEME_ID").max(filled("BACKGROUND")));
        for (column, value) in self.columns.iter().flatten().zip(values) {
            let empty = match value {
                Value::Null => true,
                Value::Text(text) => text.trim().is_empty(),
                _ => false,
            };
            if !empty && !KNOWN.contains(&column.as_str()) {
                tally.named(LeftKind::Unknown, column);
            }
        }
        let words = match self.value(values, "LYRICS") {
            Some(Value::Text(words)) if words.len() > MOST_TEXT => Err(NoWords::TooLong),
            Some(Value::Text(words)) => Ok(words),
            Some(Value::Null) | None => Err(NoWords::Empty),
            // Kept somewhere else.
            Some(_) => Err(NoWords::Missing),
        };
        let words = match words {
            Ok(words) => words,
            Err(why) => {
                return CarriedSong {
                    key: id.to_string(),
                    library: None,
                    title: one_line(said("TITLE")),
                    song: Err(why),
                    behind: Vec::new(),
                    boxes: Vec::new(),
                    wordless: Vec::new(),
                    left: tally.done(),
                };
            }
        };
        let kept = Kept {
            title: said("TITLE").to_owned(),
            author: said("AUTHOR").to_owned(),
            ccli: said("CCLI").to_owned(),
            copyright: said("COPYRIGHT").to_owned(),
            year: said("YEAR").to_owned(),
            publisher: said("PUBLISHER").to_owned(),
            sequence: said("SONGSEQUENCE").to_owned(),
            sections: sections_of(words),
            translations: Vec::new(),
        };
        song_kept(kept, id.to_string(), names, tally, until)
    }
}

/// The names of the columns in a table's brackets.
fn columns_of(statement: &[u8]) -> Option<Vec<String>> {
    let mut words = Words(statement);
    if !words.sign(b'(') {
        return None;
    }
    let mut columns = Vec::new();
    loop {
        let column = words.word()?;
        if !matches!(column.as_str(), "CONSTRAINT" | "PRIMARY" | "UNIQUE" | "FOREIGN" | "CHECK") {
            columns.push(column);
        }
        if columns.len() > MOST_COLUMNS {
            return None;
        }
        // Its type and the rest, to the comma that isn't inside brackets.
        let mut depth = 0_usize;
        loop {
            if words.sign(b'(') {
                depth += 1;
            } else if words.sign(b')') {
                if depth == 0 {
                    return Some(columns);
                }
                depth -= 1;
            } else if words.sign(b',') {
                if depth == 0 {
                    break;
                }
            } else {
                words.any()?;
            }
        }
    }
}

/// The number in `WHERE ID=5`, and nothing for any other way to say which.
fn deleted(words: &mut Words) -> Option<i64> {
    let is_id = words.word()? == "WHERE" && words.word()? == "ID" && words.sign(b'=');
    let id = is_id.then(|| words.word())??.parse().ok()?;
    words.0.trim_ascii().is_empty().then_some(id)
}

/// The values in a row's brackets; `None` when it isn't one whole row.
fn values_of(row: &[u8]) -> Option<Vec<Value>> {
    let mut words = Words(row);
    if !words.sign(b'(') {
        return None;
    }
    let mut values = Vec::new();
    loop {
        let value = if let Some(text) = words.text() {
            Value::Text(unescaped(text?))
        } else {
            let negative = words.sign(b'-');
            let word = words.word()?;
            if let Some(text) = words.text() {
                // `X'0aff'`, and moments of time.
                let text = text?;
                if word == "X" { Value::Bytes(bytes_of(text)?) } else { Value::Other }
            } else if word == "NULL" {
                Value::Null
            } else if words.sign(b'.') {
                words.word()?;
                Value::Other
            } else if word.starts_with(|c: char| c.is_ascii_digit()) {
                Value::Number(if negative { format!("-{word}") } else { word })
            } else {
                Value::Other
            }
        };
        values.push(value);
        if words.sign(b')') {
            return words.0.trim_ascii().is_empty().then_some(values);
        }
        if values.len() > MOST_COLUMNS || !words.sign(b',') {
            return None;
        }
    }
}

fn bytes_of(hex: &[u8]) -> Option<Vec<u8>> {
    let (pairs, rest) = hex.as_chunks::<2>();
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let bytes = pairs.iter().map(|[high, low]| u8::try_from(digit(*high)? * 16 + digit(*low)?).ok());
    if rest.is_empty() { bytes.collect() } else { None }
}

/// The words between two quotes: a quote in them is written twice, and a letter that isn't plain as
/// `\u` and its number in UTF-16. Any other byte past the plain ones isn't written there, and
/// is marked as broken.
fn unescaped(text: &[u8]) -> String {
    let mut units: Vec<u16> = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(byte) = text.get(at) {
        let unit = text.get(at + 1..at + 6).filter(|_| *byte == b'\\').and_then(|rest| {
            let digits = rest.strip_prefix(b"u").filter(|digits| digits.iter().all(u8::is_ascii_hexdigit))?;
            u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
        });
        at += match unit {
            Some(_) => 6,
            None if text[at..].starts_with(b"''") => 2,
            None => 1,
        };
        units.push(unit.unwrap_or(if byte.is_ascii() { u16::from(*byte) } else { 0xFFFD }));
    }
    String::from_utf16_lossy(&units)
}

/// What is left to read of a statement.
struct Words<'a>(&'a [u8]);

impl<'a> Words<'a> {
    /// The next word, in capitals, or a number; or a name in quotes, as it is.
    fn word(&mut self) -> Option<String> {
        let rest = self.0.trim_ascii_start();
        if let Some(quoted) = rest.strip_prefix(b"\"") {
            let end = quoted.iter().position(|byte| *byte == b'"')?;
            self.0 = &quoted[end + 1..];
            return Some(String::from_utf8_lossy(&quoted[..end]).into_owned());
        }
        let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$');
        let end = rest.iter().position(|byte| !is_word(byte)).unwrap_or(rest.len());
        let (word, rest) = rest.split_at(end);
        if word.is_empty() || word.len() > 200 {
            return None;
        }
        self.0 = rest;
        Some(String::from_utf8_lossy(word).to_ascii_uppercase())
    }

    /// Passes over a sign, if it is next.
    fn sign(&mut self, sign: u8) -> bool {
        let rest = self.0.trim_ascii_start().strip_prefix(&[sign]);
        if let Some(rest) = rest {
            self.0 = rest;
        }
        rest.is_some()
    }

    /// What is between the quotes that come next, if they do; inside, nothing when they don't end.
    fn text(&mut self) -> Option<Option<&'a [u8]>> {
        let rest = self.0.trim_ascii_start().strip_prefix(b"'")?;
        let mut at = 0;
        while let Some(quote) = rest.get(at..).and_then(|rest| rest.iter().position(|byte| *byte == b'\'')) {
            at += quote;
            if rest.get(at + 1) != Some(&b'\'') {
                self.0 = &rest[at + 1..];
                return Some(Some(&rest[..at]));
            }
            at += 2;
        }
        Some(None)
    }

    /// Whatever comes next: a word as [`Self::word`] has it, and an empty one for the rest.
    fn any(&mut self) -> Option<String> {
        if let Some(text) = self.text() {
            return text.map(|_| String::new());
        }
        self.word().or_else(|| {
            let (_, rest) = self.0.trim_ascii_start().split_first()?;
            self.0 = rest;
            Some(String::new())
        })
    }
}

#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example;
#[cfg(test)]
mod tests;
