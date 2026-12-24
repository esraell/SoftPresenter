use super::example::{SONGS, library, lyrics, small, song, text};
use super::*;
use crate::sqlite_read::make::{Table, database};
use crate::sung_parts::seen;

fn part(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn read(file: &[u8]) -> Result<Vec<Carried>, Reason> {
    let mut all = Vec::new();
    read_verse_database(file, &part, &|| false, &mut |thing| all.push(thing)).map(|()| all)
}

fn songs(file: &[u8]) -> Vec<CarriedSong> {
    let songs = read(file).unwrap().into_iter().filter_map(|thing| match thing {
        Carried::Song(song) => Some(*song),
        _ => None,
    });
    songs.collect()
}

/// The one song of these verses, sung in this order.
fn one(verses: &[(&str, &str, &str, &str)], order: &str) -> CarriedSong {
    let row = song(1, &[("title", text("Harbour")), ("lyrics", lyrics(verses)), ("verse_order", text(order))]);
    songs(&library(vec![row], Vec::new())).remove(0)
}

fn groups(song: &CarriedSong) -> Vec<(String, Vec<String>)> {
    seen(song.song.as_ref().unwrap()).0
}

fn order(song: &CarriedSong) -> Vec<String> {
    seen(song.song.as_ref().unwrap()).1
}

fn named(name: &str, slides: &[&str]) -> (String, Vec<String>) {
    (name.to_owned(), slides.iter().map(|slide| (*slide).to_owned()).collect())
}

fn left(song: &CarriedSong, kind: LeftKind) -> (usize, Vec<&str>) {
    let left = song.left.iter().find(|left| left.kind == kind);
    left.map_or((0, Vec::new()), |left| (left.count, left.names.iter().map(String::as_str).collect()))
}

#[test]
fn verses_are_parts_with_their_slides_and_the_order_they_are_sung_in() {
    let verses = [
        ("v", "1", "", "Лодки у причала\nСпят\n[---]\nВода тиха"),
        ("c", "1", "", "Hold us\n[--}{--]\nHold us still"),
        ("v", "2", "", "Утро"),
        ("o", "1", "", "Words of another kind"),
    ];
    let song = one(&verses, "V1 c1 v2 c1 b1");
    assert_eq!(
        groups(&song),
        [
            named("verse 1", &["Лодки у причала|Спят", "Вода тиха"]),
            named("chorus 1", &["Hold us", "Hold us still"]),
            named("verse 2", &["Утро"]),
            named("", &["Words of another kind"]),
        ]
    );
    assert_eq!(order(&song), ["verse 1", "chorus 1", "verse 2", "chorus 1"]);
    assert_eq!(song.wordless, ["bridge 1"], "a part the order names and the song doesn't have");
    // Without an order the parts are sung as they are written; a part written again is sung again.
    assert!(order(&one(&verses, " ")).is_empty());
    let again = one(&[("c", "1", "", "Hold us"), ("v", "1", "", "Boats"), ("c", "1", "", "Hold us")], "");
    assert_eq!(groups(&again).len(), 2);
    assert_eq!(order(&again), ["chorus 1", "verse 1", "chorus 1"]);
}

#[test]
fn a_name_in_the_order_stands_for_every_verse_of_its_kind_and_number() {
    let verses = [("v", "1", "", "One"), ("c", "1", "", "Two"), ("v", "1", "", "Three"), ("v", "2", "", "Four")];
    assert_eq!(order(&one(&verses, "v1")), ["verse 1", "verse 1"]);
    assert_eq!(order(&one(&verses, "c v")), ["chorus 1", "verse 1", "verse 1", "verse 2"]);
    // Two verses of one mark side by side are one part.
    assert_eq!(groups(&one(&[verses[0], ("v", "1", "", "More")], "")), [named("verse 1", &["One", "More"])]);
}

#[test]
fn a_part_of_another_kind_that_is_not_there_is_named_as_the_order_has_it() {
    let song = one(&[("v", "1", "", "Boats"), ("o", "1", "", "Words of another kind")], "v1 O1 o3");
    assert_eq!(order(&song), Vec::<String>::new(), "as they are written");
    assert_eq!(song.wordless, ["o3"]);
    // However long it is.
    let long = "3".repeat(1_000);
    let song = one(&[("v", "1", "", "Boats")], &format!("v1 o{long}"));
    assert_eq!(song.wordless, [short_name(&format!("o{long}"))]);
}

#[test]
fn verses_inside_each_other_are_one_verse_and_too_many_are_too_long() {
    let read = |lyrics: &str| {
        let row = song(1, &[("title", text("Harbour")), ("lyrics", text(lyrics))]);
        songs(&library(vec![row], Vec::new())).remove(0)
    };
    let nested = |name: &str, times: usize| {
        let (open, close) = (format!("<{name}>").repeat(times), format!("</{name}>").repeat(times));
        read(&format!("<song><lyrics><verse type=\"v\" label=\"1\">Boats{open} at rest{close}</verse></lyrics></song>"))
    };
    let song = nested("verse", 3);
    assert_eq!(groups(&song), [named("verse 1", &["Boats at rest"])]);
    assert_eq!(left(&song, LeftKind::Unknown), (3, vec!["verse"]));
    // 32 elements deep is read, 33 isn't.
    assert_eq!(groups(&nested("i", 29)), [named("verse 1", &["Boats at rest"])]);
    assert_eq!(nested("i", 30).song.unwrap_err(), NoWords::TooLong);
}

#[test]
fn stop_is_asked_for_at_each_table_that_is_not_known() {
    let asked = |unknown: &[&'static str]| {
        let table = |name: &&'static str| Table { name: *name, sql: "CREATE TABLE a (b)", rows: Vec::new() };
        let row = song(1, &[("title", text("Harbour")), ("lyrics", lyrics(&[("v", "1", "", "Boats")]))]);
        let file = library(vec![row], unknown.iter().map(table).collect());
        let asked = std::cell::Cell::new(0);
        let until = || {
            asked.set(asked.get() + 1);
            false
        };
        read_verse_database(&file, &part, &until, &mut |_| {}).unwrap();
        asked.get()
    };
    assert_eq!(asked(&["one", "two", "three"]), asked(&[]) + 3);
}

#[test]
fn names_and_writers_past_the_most_are_said() {
    let table = |name, sql, rows| Table { name, sql, rows };
    let int = Value::Integer;
    let long = "a".repeat(LONGEST_NAME + 1);
    let verse = || lyrics(&[("v", "1", "", "Boats")]);
    let row = |id| song(id, &[("title", text("Harbour")), ("lyrics", verse())]);
    let writers = MOST_JOINED as i64 + 2;
    let names: Vec<(i64, Vec<Value>)> = (1..=writers)
        .map(|id| (id, vec![Value::Null, text(&if id == 1 { long.clone() } else { format!("Ann {id}") })]))
        .chain([(100, vec![Value::Null, text(&"b".repeat(LONGEST_BESIDE as usize + 1))])])
        .collect();
    let joined = (1..=writers).map(|id| (id, vec![int(id), int(1)])).collect();
    let file = library(
        vec![row(1), row(2)],
        vec![
            table("authors", "CREATE TABLE authors (id INTEGER PRIMARY KEY, display_name TEXT)", names),
            table("authors_songs", "CREATE TABLE authors_songs (author_id INTEGER, song_id INTEGER)", joined),
            table(
                "song_books",
                "CREATE TABLE song_books (id INTEGER PRIMARY KEY, name TEXT)",
                vec![(1, vec![Value::Null, text(&long)])],
            ),
            table(
                "songs_songbooks",
                "CREATE TABLE songs_songbooks (songbook_id INTEGER, song_id INTEGER, entry TEXT)",
                vec![(1, vec![int(1), int(1), text("")])],
            ),
        ],
    );
    let all = read(&file).unwrap();
    let [Carried::Song(first), Carried::Song(second), Carried::Left(rest)] = all.as_slice() else { panic!("{all:?}") };
    let authors = &first.song.as_ref().unwrap().copyright.author;
    assert_eq!(authors.split(", ").count(), MOST_JOINED);
    assert_eq!(first.library.as_ref().map(String::len), Some(LONGEST_NAME));
    // Two writers more, one name cut short, and the songbook's.
    assert_eq!(left(first, LeftKind::Cut).0, 4);
    assert_eq!(left(second, LeftKind::Cut).0, 0);
    assert_eq!((rest.kind, rest.count), (LeftKind::Cut, 1), "a name too long to be read at all");
}

#[test]
fn songs_past_the_most_are_counted_and_a_column_past_it_makes_its_song_too_long() {
    let mut all = Vec::new();
    read_at_most(&small(), &part, &|| false, &mut |thing| all.push(thing), 2).unwrap();
    let [Carried::Song(_), Carried::Song(_), Carried::Left(left)] = all.as_slice() else { panic!("{all:?}") };
    assert_eq!((left.kind, left.count), (LeftKind::Cut, 1));
    let long = "a".repeat(MOST_TEXT + 1);
    let verse = || lyrics(&[("v", "1", "", "Boats")]);
    let file = library(
        vec![
            song(1, &[("title", text("Words")), ("lyrics", text(&long))]),
            song(2, &[("title", text("Remark")), ("lyrics", verse()), ("comments", text(&long))]),
            song(3, &[("title", text("Harbour")), ("lyrics", verse())]),
        ],
        Vec::new(),
    );
    let why: Vec<_> = songs(&file).into_iter().map(|song| song.song.err()).collect();
    assert_eq!(why, [Some(NoWords::TooLong), Some(NoWords::TooLong), None]);
}

#[test]
fn a_table_that_cannot_be_read_is_said_and_the_songs_come() {
    let odd = "CREATE TABLE odd (a TEXT, b TEXT, PRIMARY KEY (a, b)) WITHOUT ROWID";
    let row = song(1, &[("title", text("Harbour")), ("lyrics", lyrics(&[("v", "1", "", "Boats")]))]);
    let all = read(&library(vec![row], vec![Table { name: "odd", sql: odd, rows: Vec::new() }])).unwrap();
    let [Carried::Song(song), Carried::Left(left)] = all.as_slice() else { panic!("{all:?}") };
    assert!(song.song.is_ok());
    assert_eq!((left.kind, left.names.as_slice()), (LeftKind::Unknown, &["odd".to_owned()][..]));
}

#[test]
fn a_verse_in_another_language_is_the_translation() {
    let song = one(
        &[
            ("v", "1", "en", "Boats\n[---]\nMorning"),
            ("v", "1", "ru", "Лодки\n[---]\nУтро\n[---]\nСвет"),
            ("v", "1", "de", "Boote"),
            ("c", "1", "en", "Hold us"),
            ("c", "1", "ru", "Держи нас"),
        ],
        "v1 c1",
    );
    assert_eq!(
        groups(&song),
        [named("verse 1", &["Boats / Лодки", "Morning / Утро", "Свет"]), named("chorus 1", &["Hold us / Держи нас"])]
    );
    assert_eq!(left(&song, LeftKind::Languages), (1, vec!["de"]));
}

#[test]
fn chords_and_looks_are_taken_out_and_counted_and_the_persons_own_brackets_stay() {
    let words =
        "[G]Boats {it}at{/it} [D/F#]rest[=A] [Sol]now{br}and [Hm]then [Fadd9]\nSing [2x] {softly} <all> [hum] {x";
    let song = one(&[("v", "1", "", words)], "");
    assert_eq!(groups(&song), [named("verse 1", &["Boats at rest now|and then|Sing [2x] {softly} <all> [hum] {x"])]);
    assert_eq!(left(&song, LeftKind::Chords).0, 6);
    assert_eq!(left(&song, LeftKind::Looks).0, 1);
}

#[test]
fn every_detail_comes_or_is_counted() {
    let table = |name, sql, rows: &[&[Value]]| Table {
        name,
        sql,
        rows: rows.iter().enumerate().map(|(at, row)| (at as i64 + 1, row.to_vec())).collect(),
    };
    let int = Value::Integer;
    let row = song(
        7,
        &[
            ("title", text("Harbour")),
            ("alternate_title", text("Boats at rest")),
            ("lyrics", lyrics(&[("v", "1", "", "Boats")])),
            ("copyright", text("© 2019 Quay Press")),
            ("comments", text("Slowly")),
            ("ccli_number", text("No. 1234567")),
            ("theme_name", text("Blue")),
            ("is_favourite", int(1)),
            ("mood", text("calm")),
        ],
    );
    let others = vec![
        table(
            "authors",
            "CREATE TABLE authors (id INTEGER NOT NULL, first_name VARCHAR(128), last_name VARCHAR(128), \
             display_name VARCHAR(255), PRIMARY KEY (id))",
            &[
                &[Value::Null, text("Ann"), text("Quay"), text("Ann Quay")],
                &[Value::Null, text("Bo"), text("Pier"), text("")],
            ],
        ),
        table(
            "authors_songs",
            "CREATE TABLE authors_songs (author_id INTEGER, song_id INTEGER, author_type VARCHAR(255))",
            &[&[int(1), int(7), text("words")], &[int(1), int(7), text("music")], &[int(2), int(7), text("")]],
        ),
        table(
            "song_books",
            "CREATE TABLE song_books (id INTEGER NOT NULL, name VARCHAR(128), publisher VARCHAR(128), PRIMARY KEY (id))",
            &[&[Value::Null, text("Blue Book"), text("")], &[Value::Null, text("Red Book"), text("")]],
        ),
        table(
            "songs_songbooks",
            "CREATE TABLE songs_songbooks (songbook_id INTEGER, song_id INTEGER, entry VARCHAR(255))",
            &[&[int(1), int(7), text("120")], &[int(2), int(7), text("")]],
        ),
        table("songs_topics", "CREATE TABLE songs_topics (song_id INTEGER, topic_id INTEGER)", &[&[int(7), int(1)]]),
        table(
            "media_files",
            "CREATE TABLE media_files (id INTEGER NOT NULL, song_id INTEGER, file_path TEXT, PRIMARY KEY (id))",
            &[
                &[Value::Null, int(7), text("{\"parts\": [\"songs\", \"audio\", \"7\", \"harbour.mp3\"]}")],
                &[Value::Null, int(99), text("/music/lost.mp3")],
            ],
        ),
        table("seats", "CREATE TABLE seats (row INTEGER)", &[&[int(1)]]),
        table("empty", "CREATE TABLE empty (row INTEGER)", &[]),
    ];
    let all = read(&library(vec![row], others)).unwrap();
    let Some(Carried::Song(song)) = all.first() else { panic!("{all:?}") };
    assert_eq!((song.key.as_str(), song.title.as_str(), song.library.as_deref()), ("7", "Harbour", Some("Blue Book")));
    let copyright = &song.song.as_ref().unwrap().copyright;
    assert_eq!(
        [&copyright.author, &copyright.year, &copyright.publisher, &copyright.ccli_song],
        ["Ann Quay, Bo Pier", "2019", "Quay Press", "1234567"]
    );
    // Its other title, its comment, that it is a favourite, a topic, its number, its second songbook,
    // and who wrote the words and who the music.
    assert_eq!(left(song, LeftKind::Notes).0, 7);
    assert_eq!(left(song, LeftKind::Looks).0, 1);
    assert_eq!(left(song, LeftKind::Sounds), (1, vec!["harbour.mp3"]));
    assert_eq!(left(song, LeftKind::Unknown), (1, vec!["mood"]));
    let of = |kind, name: &str| Carried::Left(LeftBehind { kind, count: 1, names: vec![name.to_owned()] });
    assert_eq!(all[1..], [of(LeftKind::Sounds, "lost.mp3"), of(LeftKind::Unknown, "seats")]);
}

#[test]
fn an_older_file_is_read_as_well() {
    let table = |name, sql, rows| Table { name, sql, rows };
    let file = database(&[
        table(
            "songs",
            "CREATE TABLE songs (id INTEGER NOT NULL, song_book_id INTEGER, title VARCHAR(255), lyrics TEXT, \
             song_number VARCHAR(64), PRIMARY KEY (id))",
            vec![(3, vec![Value::Null, Value::Integer(1), text("Harbour"), text("Boats\n\nMorning"), text("12")])],
        ),
        table("authors", "CREATE TABLE authors (id INTEGER)", Vec::new()),
        table("authors_songs", "CREATE TABLE authors_songs (author_id INTEGER, song_id INTEGER)", Vec::new()),
        table(
            "song_books",
            "CREATE TABLE song_books (id INTEGER PRIMARY KEY, name TEXT)",
            vec![(1, vec![Value::Null, text("Blue Book")])],
        ),
    ]);
    let song = songs(&file).remove(0);
    assert_eq!(groups(&song), [named("verse 1", &["Boats"]), named("verse 2", &["Morning"])]);
    assert_eq!((song.library.as_deref(), left(&song, LeftKind::Notes).0), (Some("Blue Book"), 1));
}

#[test]
fn a_song_that_cannot_come_says_why_and_the_others_come() {
    let row = |id, lyrics: Value| song(id, &[("title", text("T")), ("lyrics", lyrics)]);
    let verse = || lyrics(&[("v", "1", "", "Boats")]);
    let many: Vec<_> = (0..=MOST_SLIDES).map(|_| ("v", "1", "", "a")).collect();
    let mut hidden = row(4, verse());
    hidden.1[13] = Value::Integer(1);
    let file = library(
        vec![
            row(1, text("<song><lyrics><verse>Boats")),
            row(2, lyrics(&[("v", "1", "", " \n")])),
            row(3, lyrics(&[("v", "1", "", "Bo\u{fffd}ts")])),
            hidden,
            row(5, lyrics(&many)),
            row(6, text("<!DOCTYPE song [<!ENTITY a \"b\">]><song><lyrics><verse>&a;</verse></lyrics></song>")),
            row(7, verse()),
        ],
        Vec::new(),
    );
    let why: Vec<_> = songs(&file).into_iter().map(|song| song.song.err()).collect();
    use NoWords::{Damaged, Empty, Letters, TooLong, Unlisted};
    assert_eq!(why, [Some(Damaged), Some(Empty), Some(Letters), Some(Unlisted), Some(TooLong), Some(Damaged), None]);
}

#[test]
fn it_is_told_by_its_tables() {
    assert!(is_verse_database(Cursor::new(small())));
    let other = database(&[Table { name: "Songs", sql: SONGS, rows: Vec::new() }]);
    assert!(!is_verse_database(Cursor::new(other)) && !is_verse_database(Cursor::new(b"SQLite format 3\0")));
}

#[test]
fn a_file_cut_short_or_changed_is_an_error_or_fewer_songs() {
    let file = small();
    for end in (0..file.len()).step_by(7) {
        assert!(read(&file[..end]).is_err(), "cut at {end}");
    }
    for at in 0..file.len() {
        let mut bytes = file.clone();
        bytes[at] ^= 0x55;
        let _ = read(&bytes);
    }
    let xml = lyrics(&[("v", "1", "en", "Boats [G] {it}at{/it} [---] rest"), ("v", "1", "ru", "Лодки")]);
    let Value::Text(xml) = xml else { unreachable!() };
    for end in (0..xml.len()).filter(|end| xml.is_char_boundary(*end)) {
        let _ = verses_of(&xml[..end], &mut Tally::default());
    }
}

#[test]
fn a_stop_ends_it() {
    let given = std::cell::Cell::new(0);
    read_verse_database(&small(), &part, &|| given.get() == 2, &mut |_| given.set(given.get() + 1)).unwrap();
    assert_eq!(given.get(), 2);
}

#[test]
fn another_tables_rows_are_counted_by_name() {
    let of = |table| rows_left_behind(Cursor::new(small()), table, "title", LeftKind::Unknown);
    let names = ["Harbour", "Lantern", "Meadow"].map(str::to_owned).to_vec();
    assert_eq!(of("songs"), Ok(Some(LeftBehind { kind: LeftKind::Unknown, count: 3, names })));
    assert_eq!(rows_left_behind(Cursor::new(small()), "authors", "display_name", LeftKind::Unknown), Ok(None));
    assert_eq!(of("slides"), Err(Reason::NoTable("slides".to_owned())));
}
