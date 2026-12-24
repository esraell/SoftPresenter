//! A small schedule made for tests, its songs written for them.

use crate::sqlite_read::Value;
use crate::sqlite_read::make::{Table, database};

pub const SCHEDULE: &str = "CREATE TABLE 'schedule' ('id' INTEGER PRIMARY KEY  AUTOINCREMENT  NOT NULL, 'stype' TEXT, 'name' TEXT, 'sorder' INTEGER )";
pub const BIBLE: &str = "CREATE TABLE 'bible' ('scid' INTEGER, 'verseIds' TEXT, 'caption' TEXT, 'captionLong' TEXT)";
pub const SONG: &str = "CREATE TABLE 'song' ('scid' INTEGER, 'songid' INTEGER, 'sbid' INTEGER, 'sbName' TEXT, 'number' INTEGER, 'title' TEXT, 'category' INTEGER, 'tune' TEXT, 'wordsBy' TEXT, 'musicBy' TEXT, 'songText' TEXT, 'notes' TEXT, 'usePrivate' BOOL, 'useBack' BOOL, 'backImage' BLOB, 'backName' TEXT)";
pub const SLIDESHOW: &str = "CREATE TABLE 'slideshow' ('scid' INTEGER, 'ssid' INTEGER, 'name' TEXT, 'info' TEXT)";
pub const SLIDES: &str =
    "CREATE TABLE 'slides' ('scid' INTEGER, 'sid' INTEGER, 'name' TEXT, 'path' TEXT, 'porder' INTEGER, 'image' BLOB)";
pub const MEDIA: &str = "CREATE TABLE 'media' ('scid' INTEGER, 'name' TEXT, 'path' TEXT, 'aRatio' INTEGER)";
pub const ANNOUNCE: &str = "CREATE TABLE 'announce' ('scid' INTEGER, 'aId' INTEGER, 'title' TEXT, 'aText' TEXT)";

pub fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

/// A table whose rows are numbered from 1.
pub fn table<'a>(name: &'a str, sql: &'a str, rows: Vec<Vec<Value>>) -> Table<'a> {
    Table { name, sql, rows: (1..).zip(rows).collect() }
}

/// An item's row in `schedule`, whose own number is the row's.
pub fn listed(kind: &str, name: &str, place: i64) -> Vec<Value> {
    vec![Value::Null, text(kind), text(name), Value::Integer(place)]
}

/// A song's row, with nothing but its words.
pub fn song(under: i64, number: i64, title: &str, words: &str) -> Vec<Value> {
    let int = Value::Integer;
    let (none, no) = (text(""), int(0));
    vec![
        int(under),
        int(7),
        int(1),
        text("Hymns"),
        int(number),
        text(title),
        no.clone(),
        none.clone(),
        text("A. Writer"),
        none.clone(),
        text(words),
        none.clone(),
        no.clone(),
        no,
        Value::Null,
        none,
    ]
}

/// A service with an item of each kind, and one song twice.
pub fn service() -> Vec<u8> {
    let int = Value::Integer;
    const HARBOUR: &str = "Verse 1\nBoats at rest\n\nChorus\nHarbour, hold us\n\nVerse 2\nЛодки спят";
    let mut noted = song(3, 0, "Tide", "Verse 1\nMorning finds the tide");
    noted[7] = text("Slow");
    noted[12] = int(1);
    noted[13] = int(1);
    database(&[
        table(
            "schedule",
            SCHEDULE,
            vec![
                listed("bible", "John 3:16-18", 2),
                listed("song", "12 Harbour", 1),
                listed("song", "Tide", 3),
                listed("slideshow", "Pictures", 4),
                listed("media", "Sea.mp4", 5),
                listed("announce", "Welcome", 6),
                listed("song", "12 Harbour", 7),
            ],
        ),
        table("bible", BIBLE, vec![vec![int(1), text("1"), text("John 3:16-18"), text("John 3:16-18 words")]]),
        table("song", SONG, vec![song(2, 12, "Harbour", HARBOUR), noted, song(7, 12, "Harbour", HARBOUR)]),
        table("slideshow", SLIDESHOW, vec![vec![int(4), int(1), text("Pictures"), text("From June")]]),
        table(
            "slides",
            SLIDES,
            vec![
                vec![int(4), int(1), text("Sea"), text("C:/Pictures/Sea.jpg"), int(1), Value::Blob(vec![7; 5_000])],
                vec![int(4), int(2), text("Pier"), text(""), int(2), Value::Null],
            ],
        ),
        table("media", MEDIA, vec![vec![int(5), text("Sea.mp4"), text("file:///Videos/The%20Sea.mp4"), int(1)]]),
        table("announce", ANNOUNCE, vec![vec![int(6), int(1), text("Welcome"), text("Good morning")]]),
    ])
}
