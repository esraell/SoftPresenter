//! The two files, made here byte by byte with words written for these tests: what the reader
//! makes of them, of damaged ones, and of ones made to fill the computer.

use std::time::Instant;

use super::example::{Song, files, rich_text};
use super::*;
use crate::sqlite_read::make::{Table, database};

fn read(songs: &[Song]) -> Vec<CarriedSong> {
    let (songs, words) = files(songs);
    read_files(&songs, &words).unwrap()
}

fn read_files(songs: &[u8], words: &[u8]) -> Result<Vec<CarriedSong>, Reason> {
    let mut all = Vec::new();
    read_song_database(songs, words, &|| false, &mut |song| all.push(song))?;
    Ok(all)
}

fn one(words: impl Into<String>) -> Presentation {
    read(&[Song::new("A song", words.into())]).remove(0).song.unwrap()
}

/// Each slide as its group's name, its words and its translation.
fn slides(song: &Presentation) -> Vec<(&str, &str, &str)> {
    song.groups
        .iter()
        .flat_map(|group| {
            group.slides.iter().map(|slide| {
                (
                    group.name.as_str(),
                    slide.text_for(&Role::primary()).unwrap_or(""),
                    slide.text_for(&Role::translation()).unwrap_or(""),
                )
            })
        })
        .collect()
}

/// The names of the groups in the order they are sung.
fn sung(song: &Presentation) -> Vec<&str> {
    let arrangement = song.arrangements.iter().find(|a| Some(a.id) == song.arrangement).expect("an arrangement");
    assert_eq!(arrangement.name, crate::AS_SUNG);
    arrangement.groups.iter().map(|id| song.groups.iter().find(|g| g.id == *id).unwrap().name.as_str()).collect()
}

#[test]
fn a_song_comes_with_its_details_parts_slides_and_order() {
    let words = rich_text(&[
        ("Verse 1", &["Morning on the water", "Lights along the shore"]),
        ("", &["Gulls above the harbour"]),
        ("CHORUS:", &["Sing {again} \\ for morning"]),
        ("Vamp", &["Again"]),
        ("CHORUS:", &["Sing {again} \\ for morning"]),
        ("Chorus (2x)", &["One more time"]),
    ]);
    let song = Song {
        author: "A. Writer",
        copyright: "© 1987 Harbour Music",
        number: "1234567",
        ..Song::new("Harbour  Song\n", words)
    };
    let song = read(&[song]).remove(0).song.unwrap();
    assert_eq!(song.title, "Harbour Song");
    assert_eq!(song.copyright.author, "A. Writer");
    assert_eq!((song.copyright.year.as_str(), song.copyright.publisher.as_str()), ("1987", "Harbour Music"));
    assert_eq!(song.copyright.ccli_song, "1234567");
    assert_eq!(
        slides(&song),
        [
            ("Verse 1", "Morning on the water\nLights along the shore", ""),
            ("Verse 1", "Gulls above the harbour", ""),
            ("Chorus", "Sing {again} \\ for morning", ""),
            // A name the person made up stays as they wrote it.
            ("Vamp", "Again", ""),
            ("Chorus (2x)", "One more time", ""),
        ]
    );
    assert_eq!(sung(&song), ["Verse 1", "Chorus", "Vamp", "Chorus", "Chorus (2x)"]);
    // Nothing sung again: no arrangement of ours.
    assert!(one(rich_text(&[("Verse 1", &["A"]), ("Chorus", &["B"]), ("Verse 2", &["C"])])).arrangements.is_empty());
}

#[test]
fn a_library_sqlite_made_comes_whole() {
    // Made by `tests/song-library/make.py`.
    let songs = include_bytes!("../../tests/song-library/Songs.db");
    let words = include_bytes!("../../tests/song-library/SongWords.db");
    let all = read_files(songs, words).unwrap();
    let titles: Vec<&str> = all.iter().map(|song| song.title.as_str()).collect();
    assert_eq!(titles, ["Harbour Song", "Тихий свет", "Long Road", "Older Song", "Without Words"]);
    let song = |at: usize| all[at].song.as_ref().unwrap();
    assert_eq!(sung(song(0)), ["Verse 1", "Chorus", "Verse 2", "Chorus"]);
    assert_eq!(slides(song(0))[0], ("Verse 1", "Morning on the water\nLights along the shore", ""));
    assert_eq!(song(0).copyright.author, "A. Writer");
    assert_eq!(song(0).copyright.year, "1998");
    assert_eq!(song(0).copyright.ccli_song, "1234567");
    assert_eq!(slides(song(1))[0], ("Куплет 1", "Тихо светит ранний свет\nи поёт ручей", ""));
    assert_eq!(song(2).slide_count(), 40);
    assert_eq!(slides(song(2))[39], ("Verse 40", "Step 40 along the long road home", ""));
    assert_eq!(slides(song(3)), [("Verse 1", "First line\nSecond line", ""), ("Chorus", "Sing", "")]);
    assert_eq!(all[4].song, Err(NoWords::Missing));
}

#[test]
fn letters_of_every_kind_and_names_in_other_languages() {
    let words = rich_text(&[
        ("Куплет 1", &["Тихо светит ранний свет", "и поёт ручей"]),
        ("приспів", &["Їде ґанок, є надія"]),
        ("Strophe 2", &["Über den Bächen"]),
        ("Estribillo", &["Mañana será 😀"]),
    ]);
    assert_eq!(
        slides(&one(words)),
        [
            ("Куплет 1", "Тихо светит ранний свет\nи поёт ручей", ""),
            ("Приспів", "Їде ґанок, є надія", ""),
            ("Strophe 2", "Über den Bächen", ""),
            ("Estribillo", "Mañana será 😀", ""),
        ]
    );
    // Letters written plainly, which are the database's UTF-8, beside ones in a code page.
    let plain = r"{\rtf1\ansi\ansicpg1251{\pard Ранний свет\par}{\pard \'d1\'e2\'e5\'f2\par}}";
    assert_eq!(slides(&one(plain)), [("", "Ранний свет\nСвет", "")]);
}

#[test]
fn two_languages_on_a_slide_go_to_their_boxes() {
    let words = rich_text(&[
        ("Verse 1", &["Morning light", "Утренний свет", "On the river", "Над рекой"]),
        ("Verse 2", &["Evening light", "Вечерний свет"]),
        // Each language on a slide of its own.
        ("Verse 3", &["Quiet night"]),
        ("", &["Тихая ночь"]),
    ]);
    assert_eq!(
        slides(&one(words)),
        [
            ("Verse 1", "Morning light\nOn the river", "Утренний свет\nНад рекой"),
            ("Verse 2", "Evening light", "Вечерний свет"),
            ("Verse 3", "Quiet night", "Тихая ночь"),
        ]
    );
}

#[test]
fn words_of_older_versions_part_at_empty_lines_and_names_on_a_line() {
    let words =
        "{\\rtf1\\ansi Verse 1\\par First line\\par Second line\\par\\par Third line\\par\\par Chorus\\par Sing\\par}";
    let expected = [("Verse 1", "First line\nSecond line", ""), ("Verse 1", "Third line", ""), ("Chorus", "Sing", "")];
    assert_eq!(slides(&one(words)), expected);
    // The same without any formatting.
    assert_eq!(slides(&one("Verse 1\nFirst line\nSecond line\n\nThird line\n\nChorus\nSing")), expected);
    // A first line before a named part is words, not a title to take away.
    assert_eq!(slides(&one("Hello morning\n\nChorus\nSing"))[0], ("", "Hello morning", ""));
    // With slides marked, an empty line is a gap on the slide.
    let gap = r"{\rtf1{\pard One\par}{\pard\par}{\pard Two\par}{\pard\sdslidemarker\par}{\pard Three\par}}";
    assert_eq!(slides(&one(gap)), [("", "One\nTwo", ""), ("", "Three", "")]);
}

/// The form most songs of a real library had, brought along from the version of 2009: tables of
/// lists before the words, an empty line first, names on lines of their own, some with a remark,
/// and soft hyphens out of a web page.
#[test]
fn words_brought_along_from_2009_come_whole() {
    let words = concat!(
        r"{\rtf1\ansi\deff0\deftab254{\fonttbl{\f0\fnil\fcharset1 Arial;}{\f1\fnil\fcharset204 Verdana;}}",
        r"{\colortbl\red0\green0\blue0;\red255\green0\blue0;}\paperw12240\margl1880",
        r"{\*\pnseclvl1\pnucrm\pnstart1{\pntxta .}}{\*\pnseclvl2\pnlcltr\pnhang{\pntxtb (}{\pntxta )}}",
        "\r\n",
        r"\pard\li0\fi0\plain\f0\fntnamaut\par Verse 1 :\par",
        "\r\n",
        r"Morn\u173?ing on the wa\'adter\par   Lights \u8217?long the shore\par\par ",
        r"Chorus (pre)\par Sing\par      \par [BRIDGE]\par\plain\f1 \'d2\'e8\'f5\'ee\par\plain\f0\par ",
        r"Chorus (when we all sing it)\par Hey\par}"
    );
    assert_eq!(
        slides(&one(words)),
        [
            ("Verse 1", "Morning on the water\nLights ’long the shore", ""),
            ("Chorus (pre)", "Sing", ""),
            ("Bridge", "Тихо", ""),
            // Too long a remark for a name: words, and none of them lost.
            ("Bridge", "Chorus (when we all sing it)\nHey", ""),
        ]
    );
    let marked = r"{\rtf1{\pard\sdparawysiwghidden Chorus (2x)\par}{\pard Sing\par}{\pard\sdslidemarker\par}{\pard Chorus (2x)\par}}";
    assert_eq!(slides(&one(marked)), [("Chorus (2x)", "Sing", ""), ("Chorus (2x)", "Chorus (2x)", "")]);
}

#[test]
fn a_part_named_on_every_slide_is_one_part_and_a_long_hidden_line_is_words() {
    let song = one(rich_text(&[("Verse 1", &["A"]), ("Verse 1", &["B"]), ("Chorus", &["C"]), ("Chorus", &["C"])]));
    assert_eq!(slides(&song), [("Verse 1", "A", ""), ("Verse 1", "B", ""), ("Chorus", "C", "")]);
    assert_eq!(sung(&song), ["Verse 1", "Chorus", "Chorus"]);
    let long = "a hidden line that is far too long to be the name of any part of a song at all";
    assert_eq!(slides(&one(rich_text(&[(long, &["A"])]))), [("", &*format!("{long}\nA"), "")]);
}

#[test]
fn a_name_with_no_words_is_that_part_sung_again_or_is_said() {
    let all = read(&[Song::new(
        "Harbour Song",
        rich_text(&[
            ("Intro", &[]),
            ("Verse 1", &["Morning on the water"]),
            ("Chorus", &["Sing for morning"]),
            ("Verse 2", &["Evening on the water"]),
            ("CHORUS:", &[]),
            ("Instrumental", &["  "]),
            ("Verse 1", &[]),
            ("Instrumental", &[]),
        ]),
    )]);
    let song = all[0].song.as_ref().unwrap();
    assert_eq!(sung(song), ["Verse 1", "Chorus", "Verse 2", "Chorus", "Verse 1"]);
    assert_eq!(all[0].wordless, ["Intro", "Instrumental"]);
    assert_eq!(song.slide_count(), 3);
    // An empty slide at the end of its own part is nothing to say or to sing.
    let all = read(&[Song::new("One", rich_text(&[("Verse 1", &["Water"]), ("Verse 1", &[])]))]);
    assert!(all[0].wordless.is_empty() && all[0].song.as_ref().unwrap().arrangements.is_empty());
}

#[test]
fn a_song_with_letters_that_cant_be_made_out_is_left_out_and_named() {
    // The words' text holds a byte of a code page as it is: no text in the database's UTF-8.
    let (songs, mut words) = files(&[Song::new("One", "Morning XX light".to_owned())]);
    let at = words.windows(2).position(|pair| pair == b"XX").unwrap();
    assert!(read_files(&songs, &words).unwrap()[0].song.is_ok());
    words[at] = 0xd1;
    assert_eq!(
        read_files(&songs, &words).unwrap(),
        [carried("11".to_owned(), "One".to_owned(), Err(NoWords::Letters))]
    );
    // A sign its code page has no letter for, and a title that isn't text.
    let all = read(&[Song::new("Two", r"{\rtf1\ansi\ansicpg1252{\pard Light \'81\par}}".to_owned())]);
    assert_eq!(all[0].song, Err(NoWords::Letters));
    let (mut songs, words) = files(&[Song::new("Title XX", rich_text(&[("", &["Words"])]))]);
    let at = songs.windows(2).position(|pair| pair == b"XX").unwrap();
    songs[at] = 0xd1;
    assert_eq!(read_files(&songs, &words).unwrap()[0].song, Err(NoWords::Letters));
}

#[test]
fn every_song_left_out_is_named_with_why() {
    let foreign = r"{\rtf1\ansi\ansicpg932 \'82\'a0\par}".to_owned();
    let all = read(&[
        Song::new("Kept", rich_text(&[("", &["Words"])])),
        Song::new("Empty", rich_text(&[("Verse 1", &[]), ("", &["  "])])),
        Song::new("None", None),
        Song::new("Foreign", foreign),
        Song::new("Huge", "x".repeat(LONGEST_WORDS as usize + 1)),
        Song::new("Endless", "a\n\n".repeat(SONG_SLIDES + 1)),
        Song::new("", rich_text(&[("", &["First words", "more"])])),
    ]);
    let said: Vec<(&str, Option<NoWords>)> =
        all.iter().map(|song| (song.title.as_str(), song.song.as_ref().err().copied())).collect();
    assert_eq!(
        said,
        [
            ("Kept", None),
            ("Empty", Some(NoWords::Empty)),
            ("Foreign", Some(NoWords::Letters)),
            ("Huge", Some(NoWords::TooLong)),
            ("Endless", Some(NoWords::TooLong)),
            ("", None),
            ("None", Some(NoWords::Missing)),
        ]
    );
    // A song with no title goes by its first line.
    assert_eq!(all[5].song.as_ref().unwrap().title, "First words");
}

#[test]
fn words_of_no_song_listed_are_said_and_a_column_not_there_is_empty() {
    let songs = Table {
        name: "Song",
        sql: "CREATE TABLE Song (title TEXT)",
        rows: vec![(5, vec![Value::Text("Five".to_owned())])],
    };
    let text = |text: &str| Value::Text(text.to_owned());
    let words = Table {
        name: "word",
        sql: "CREATE TABLE word (words BLOB, song_id INTEGER)",
        rows: vec![
            (5, vec![text("of a song deleted"), Value::Integer(9)]),
            (6, vec![Value::Blob("Слова".as_bytes().to_vec()), Value::Integer(5)]),
            (7, vec![text("a second time"), Value::Integer(5)]),
        ],
    };
    let all = read_files(&database(&[songs]), &database(&[words])).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0], carried("words 5".to_owned(), String::new(), Err(NoWords::Unlisted)));
    assert_eq!(slides(all[1].song.as_ref().unwrap()), [("", "Слова", "")]);
    assert!(all[1].song.as_ref().unwrap().copyright.is_empty());
    assert_eq!(all[2].song, Err(NoWords::Unlisted));
    assert_eq!(all.iter().map(|song| song.key.as_str()).collect::<Vec<_>>(), ["words 5", "5", "words 7"]);
}

#[test]
fn only_a_number_that_looks_like_one_is_the_songs_number() {
    for (reference, vendor, number) in [
        ("22025", "0", "22025"),
        ("", "7065049", "7065049"),
        (" 22025 ", "22025", "22025"),
        ("", "1", ""),
        ("#B164", "0", ""),
        ("164", "", ""),
        ("22025", "33333", ""),
        ("00012345", "", ""),
        ("123456789", "-1", ""),
        ("٢٢٠٢٥", "", ""),
        // From the CCLI's own service, as the program says by the 2: short ones are numbers too.
        ("1234", "2", "1234"),
        ("7065049", "2", "7065049"),
        ("", "2", ""),
        ("123", "2", ""),
        ("1234", "1", ""),
    ] {
        assert_eq!(song_number(reference, vendor), number, "{reference} {vendor}");
    }
}

#[test]
fn other_databases_and_damaged_ones_are_refused_or_read_and_never_crash() {
    let (songs, words) = files(&[
        Song::new("One", rich_text(&[("Verse 1", &["Water"])])),
        Song::new("Two", rich_text(&[("Verse 1", &["long line "; 100])])),
    ]);
    assert_eq!(read_files(&words, &songs), Err(Reason::NoTable("song".to_owned())));
    assert_eq!(read_files(b"", &words), Err(Reason::NotDatabase));
    assert_eq!(read_files(&songs, b"not a database"), Err(Reason::NotDatabase));
    // Cut short anywhere, or any byte of it another.
    for end in (0..words.len()).step_by(97) {
        let _ = read_files(&songs, &words[..end]);
    }
    for file in [&songs, &words] {
        for at in (0..file.len()).step_by(5) {
            let mut damaged = file.clone();
            damaged[at] ^= 0x55;
            let _ =
                if std::ptr::eq(file, &songs) { read_files(&damaged, &words) } else { read_files(&songs, &damaged) };
        }
    }
    // Words whose second page is gone: nothing is handed on, not even the song before.
    let mut damaged = words.clone();
    damaged.truncate(words.len() - 4096);
    let mut given = 0;
    assert!(read_song_database(&songs, &damaged, &|| false, &mut |_| given += 1).is_err());
    assert_eq!(given, 0);
}

#[test]
fn reading_stops_when_it_is_told_to() {
    let many: Vec<Song> = (0..50).map(|_| Song::new("Again", rich_text(&[("", &["Words"])]))).collect();
    let (songs, words) = files(&many);
    let given = std::cell::Cell::new(0);
    read_song_database(&songs, &words, &|| given.get() >= 3, &mut |_| given.set(given.get() + 1)).unwrap();
    assert_eq!(given.get(), 3);
    // While the list of songs is read, too: nothing after it is looked at.
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        true
    };
    read_song_database(&songs, b"never opened", &stop, &mut |_| panic!("a song after Stop")).unwrap();
    assert_eq!(asked.get(), 2);
}

#[test]
fn five_thousand_songs_are_read_and_the_time_is_said() {
    let words = rich_text(&[
        ("Verse 1", &["Morning on the water, slow", "Lights along the shore", "Boats are coming home again", "home"]),
        ("Chorus", &["Тихо светит ранний свет", "и поёт ручей"]),
        ("Verse 2", &["Evening on the water, slow", "Lamps along the shore"]),
        ("Chorus", &["Тихо светит ранний свет", "и поёт ручей"]),
    ]);
    let titles: Vec<String> = (0..5000).map(|n| format!("Song {n}")).collect();
    let all: Vec<Song> = titles.iter().map(|title| Song::new(title, words.clone())).collect();
    let (songs, words) = files(&all);
    let began = Instant::now();
    let mut given = 0;
    read_song_database(&songs, &words, &|| false, &mut |song| given += usize::from(song.song.is_ok())).unwrap();
    println!("5,000 songs, {} KB: {} ms", (songs.len() + words.len()) / 1024, began.elapsed().as_millis());
    assert_eq!(given, 5000);
}
