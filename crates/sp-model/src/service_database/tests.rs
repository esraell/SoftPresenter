use std::cell::Cell;
use std::io::Cursor;

use super::example::{BIBLE, SCHEDULE, SONG, listed, service, song, table, text};
use super::*;
use crate::carried::LeftBehind;
use crate::sqlite_read::make::{Table, database};

fn try_read(bytes: &[u8]) -> Result<Vec<Carried>, Reason> {
    let mut all = Vec::new();
    read_service_database(Cursor::new(bytes), "Sunday", &|| false, &mut |thing| all.push(thing))?;
    Ok(all)
}

/// The songs, the items and what stays behind.
fn read(tables: &[Table]) -> (Vec<CarriedSong>, Vec<CarriedItem>, Vec<LeftBehind>) {
    sorted(try_read(&database(tables)).unwrap())
}

fn sorted(all: Vec<Carried>) -> (Vec<CarriedSong>, Vec<CarriedItem>, Vec<LeftBehind>) {
    let (mut songs, mut items, mut left) = (Vec::new(), Vec::new(), Vec::new());
    for thing in all {
        match thing {
            Carried::Song(song) => songs.push(*song),
            Carried::Playlist(playlist) => {
                assert_eq!(playlist.name, "Sunday");
                items = playlist.items;
            }
            Carried::Left(kind) => left.push(kind),
            other => panic!("{other:?}"),
        }
    }
    (songs, items, left)
}

fn left(kind: LeftKind, count: usize, names: &[&str]) -> LeftBehind {
    LeftBehind { kind, count, names: names.iter().map(|name| (*name).to_owned()).collect() }
}

fn song_item(key: &str, title: &str) -> CarriedItem {
    CarriedItem::Song { key: key.to_owned(), title: title.to_owned(), arrangement: None }
}

fn file_item(name: &str, path: &str) -> CarriedItem {
    CarriedItem::Media(CarriedFile { path: PathBuf::from(path), other: None, name: name.to_owned(), looping: false })
}

#[test]
fn a_service_comes_in_its_order_with_each_song_once() {
    let (songs, items, behind) = sorted(try_read(&service()).unwrap());
    let named: Vec<(&str, &str, Option<&str>)> =
        songs.iter().map(|song| (song.key.as_str(), song.title.as_str(), song.library.as_deref())).collect();
    assert_eq!(named, [("1", "12. Harbour", Some("Hymns")), ("2", "Tide", Some("Hymns"))]);
    let harbour = songs[0].song.as_ref().unwrap();
    let parts: Vec<&str> = harbour.groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(parts, ["Verse 1", "Chorus", "Verse 2"]);
    assert_eq!(harbour.groups[2].slides[0].text_for(&crate::Role::primary()), Some("Лодки спят"));
    assert_eq!(harbour.copyright.author, "A. Writer");
    assert_eq!(harbour.active_arrangement().unwrap().groups.len(), 4, "the chorus after each verse");
    assert!(songs[0].left.is_empty());
    assert_eq!(
        songs[1].left,
        [left(LeftKind::Media, 1, &[]), left(LeftKind::Notes, 1, &[]), left(LeftKind::Looks, 1, &[])]
    );
    assert_eq!(
        items,
        [
            song_item("1", "12. Harbour"),
            CarriedItem::Passage("John 3:16-18".to_owned()),
            song_item("2", "Tide"),
            CarriedItem::Heading("Pictures".to_owned()),
            file_item("Sea", "C:/Pictures/Sea.jpg"),
            CarriedItem::Other("Pier".to_owned()),
            file_item("Sea.mp4", "/Videos/The Sea.mp4"),
            CarriedItem::Other("Welcome".to_owned()),
            song_item("1", "12. Harbour"),
        ]
    );
    assert_eq!(
        behind,
        [
            left(LeftKind::Media, 1, &["Pier"]),
            left(LeftKind::Playback, 1, &[]),
            left(LeftKind::Notes, 1, &[]),
            left(LeftKind::Unknown, 1, &["Welcome"])
        ]
    );
}

#[test]
fn an_item_that_lost_its_place_comes_after_the_one_before_it() {
    let int = Value::Integer;
    let (songs, items, behind) = read(&[
        table("schedule", SCHEDULE, vec![listed("song", "Tide", 1), listed("dial", "Dial", 2)]),
        table("bible", BIBLE, vec![vec![int(1), text(""), text(""), text("1 John 3:16-18, For words 4:5")]]),
        table(
            "song",
            SONG,
            vec![
                song(0, 0, "Lamps' Song", "Lamps"),
                song(1, 0, "Tide", "Tide"),
                song(1, 0, "Harbour's Rest", "Rest"),
                song(9, 0, "Taken out", "Gone"),
            ],
        ),
        table("other", "CREATE TABLE other (a INTEGER)", Vec::new()),
    ]);
    assert_eq!(songs.len(), 3);
    assert_eq!(
        items,
        [
            song_item("1", "Lamps' Song"),
            song_item("2", "Tide"),
            CarriedItem::Passage("1 John 3:16-18".to_owned()),
            song_item("3", "Harbour's Rest"),
            CarriedItem::Other("Dial".to_owned()),
        ]
    );
    assert_eq!(behind, [left(LeftKind::Unknown, 3, &["other", "Dial"])]);
}

#[test]
fn a_file_of_another_version_and_a_copys_own_notes_are_said() {
    let int = Value::Integer;
    let plain = song(1, 0, "Tide", "Tide");
    let mut noted = song(2, 0, "Tide", "Tide");
    noted[11] = text("Softly");
    let items = vec![listed("song", "Tide", 1), listed("song", "Tide", 2), listed("bible", "Ju\u{fffd}n 3:16", 3)];
    let (songs, items, behind) = read(&[
        table("schedule", SCHEDULE, items),
        table("song", SONG, vec![plain, noted]),
        table("bible", "CREATE TABLE 'bible' ('scid' INTEGER, 'caption' TEXT)", vec![vec![int(3), text("")]]),
        table("media", "CREATE TABLE 'media' ('scid' INTEGER, 'path' TEXT, 'mood' TEXT)", Vec::new()),
    ]);
    assert_eq!((songs.len(), songs[0].left.len()), (1, 0));
    let passage = CarriedItem::Passage("Ju\u{fffd}n 3:16".to_owned());
    assert_eq!(items, [song_item("1", "Tide"), song_item("1", "Tide"), passage]);
    assert_eq!(behind, [left(LeftKind::Notes, 1, &[]), left(LeftKind::Unknown, 2, &["mood", "Ju\u{fffd}n 3:16"])]);
    let wordless = table("song", "CREATE TABLE 'song' ('scid' INTEGER)", Vec::new());
    let refused = try_read(&database(&[table("schedule", SCHEDULE, Vec::new()), wordless])).unwrap_err();
    assert!(matches!(refused, Reason::NoColumn { .. }), "{refused:?}");
}

#[test]
fn a_song_that_cant_come_says_why() {
    let long = "a".repeat(MOST_TEXT + 1);
    let parts = "Verse 1\na\n".repeat(MOST_SLIDES + 1);
    let words = ["", "Бро\u{fffd}", &long, &parts];
    let songs = words.iter().enumerate().map(|(at, words)| song(at as i64 + 1, 0, &format!("Song {at}"), words));
    let items = (1..=4).map(|place| listed("song", "Song", place)).collect();
    let (songs, items, _) = read(&[table("schedule", SCHEDULE, items), table("song", SONG, songs.collect())]);
    let why: Vec<Option<NoWords>> = songs.iter().map(|song| song.song.as_ref().err().copied()).collect();
    assert_eq!(why, [NoWords::Empty, NoWords::Letters, NoWords::TooLong, NoWords::TooLong].map(Some));
    assert_eq!(items.len(), 4);
}

#[test]
fn a_long_service_is_cut_and_a_stop_ends_it() {
    let many = || {
        let count = MOST_CARRIED_ITEMS as i64 + 2;
        let items = (1..=count).map(|place| listed("song", "Song", place)).collect();
        let songs = (1..=count).map(|at| song(at, at, "Song", "One")).collect();
        database(&[table("schedule", SCHEDULE, items), table("song", SONG, songs)])
    };
    let (songs, items, behind) = sorted(try_read(&many()).unwrap());
    assert_eq!((songs.len(), items.len()), (MOST_CARRIED_ITEMS, MOST_CARRIED_ITEMS));
    assert_eq!(behind, [left(LeftKind::Cut, 2, &[])]);
    let given = Cell::new(0);
    let each = &mut |_| given.set(given.get() + 1);
    read_service_database(Cursor::new(many()), "Sunday", &|| given.get() == 3, each).unwrap();
    assert_eq!(given.get(), 3);
}

#[test]
fn a_path_can_be_an_address() {
    let path = |written: &str| file_path(written).unwrap_or_default();
    assert_eq!(path("file:///C:/My%20Videos/a.mp4"), "C:/My Videos/a.mp4");
    assert_eq!(path("FILE:///Видео/%D0%B0.mp4"), "/Видео/а.mp4");
    assert_eq!(path(" /Videos/100%.mp4 "), "/Videos/100%.mp4");
    assert_eq!(path("file:///a%2"), "/a%2");
    let servers = ["file://server/a.mp4", "file:////server/a.mp4", "//server/a.mp4", "\\\\server\\a.mp4"];
    for none in servers {
        assert_eq!(file_path(none), None, "{none}");
    }
    for none in ["", "https://example.com/a.mp4", "file:///%ff", &"a".repeat(LONGEST_PATH + 1)] {
        assert_eq!(file_path(none), None);
    }
}

#[test]
fn a_file_of_another_kind_is_refused_and_no_damage_makes_the_reader_panic() {
    assert_eq!(try_read(b"PK").unwrap_err(), Reason::NotDatabase);
    let other = database(&[table("song", SONG, Vec::new())]);
    assert_eq!(try_read(&other).unwrap_err(), Reason::NoTable("schedule".to_owned()));
    let bytes = service();
    for at in 0..bytes.len() {
        if at % 7 == 0 {
            let _ = try_read(&bytes[..at]);
        }
        if bytes[at] != 0 {
            let mut changed = bytes.clone();
            changed[at] ^= 0x55;
            let _ = try_read(&changed);
        }
    }
}
