//! Small libraries put together for tests, with words written for them.

use crate::sqlite_read::Value;
use crate::sqlite_read::make::{Table, database};

pub const SONGS: &str = "CREATE TABLE songs (id INTEGER NOT NULL, title VARCHAR(255) NOT NULL, \
    alternate_title VARCHAR(255), lyrics TEXT NOT NULL, verse_order VARCHAR(128), copyright VARCHAR(255), \
    comments TEXT, ccli_number VARCHAR(64), theme_name VARCHAR(128), search_title VARCHAR(255) NOT NULL, \
    search_lyrics TEXT NOT NULL, create_date DATETIME, last_modified DATETIME, temporary BOOLEAN, \
    is_favourite BOOLEAN, mood VARCHAR(20), PRIMARY KEY (id))";

pub fn text(words: &str) -> Value {
    Value::Text(words.to_owned())
}

/// One song's row, by the columns filled; the others hold nothing.
pub fn song(id: i64, filled: &[(&str, Value)]) -> (i64, Vec<Value>) {
    const COLUMNS: [&str; 16] = [
        "id",
        "title",
        "alternate_title",
        "lyrics",
        "verse_order",
        "copyright",
        "comments",
        "ccli_number",
        "theme_name",
        "search_title",
        "search_lyrics",
        "create_date",
        "last_modified",
        "temporary",
        "is_favourite",
        "mood",
    ];
    let value = |column: &&str| {
        let given = filled.iter().find(|(name, _)| name == column).map(|(_, value)| value.clone());
        given.unwrap_or(if column.starts_with("search") { text("words to search by") } else { Value::Null })
    };
    (id, COLUMNS.iter().map(value).collect())
}

/// The lyrics of verses: each one's type, label, language and words.
pub fn lyrics(verses: &[(&str, &str, &str, &str)]) -> Value {
    let verses = verses.iter().map(|(kind, label, language, words)| {
        let language = if language.is_empty() { String::new() } else { format!(" lang=\"{language}\"") };
        format!("<verse type=\"{kind}\" label=\"{label}\"{language}><![CDATA[{words}]]></verse>")
    });
    let verses: String = verses.collect();
    text(&format!("<?xml version='1.0' encoding='UTF-8'?>\n<song version=\"1.0\"><lyrics>{verses}</lyrics></song>"))
}

/// A library of these songs, with whatever other tables are given.
pub fn library(songs: Vec<(i64, Vec<Value>)>, others: Vec<Table<'static>>) -> Vec<u8> {
    let mut tables = vec![Table { name: "songs", sql: SONGS, rows: songs }];
    tables.extend(others);
    for (name, sql) in [
        ("authors", "CREATE TABLE authors (id INTEGER NOT NULL, display_name VARCHAR(255), PRIMARY KEY (id))"),
        ("authors_songs", "CREATE TABLE authors_songs (author_id INTEGER, song_id INTEGER, author_type VARCHAR(255))"),
    ] {
        if !tables.iter().any(|table| table.name == name) {
            tables.push(Table { name, sql, rows: Vec::new() });
        }
    }
    database(&tables)
}

/// Three songs of a verse each.
pub fn small() -> Vec<u8> {
    let song = |id: i64, title: &str| {
        song(id, &[("title", text(title)), ("lyrics", lyrics(&[("v", "1", "", &format!("Words of {title}"))]))])
    };
    library(vec![song(1, "Harbour"), song(2, "Lantern"), song(5, "Meadow")], Vec::new())
}
