//! The two files of the older kind, made here byte by byte with words written for these tests:
//! what the reader makes of them, of damaged ones, and of ones made to keep it busy.

use super::example::{BLOCK, HEADER, IN_BLOCK, ROW, Song, WORDS, WORDS_AT, files};
use super::*;
use crate::Role;

/// The songs, and what is said of the library: how many were guessed at, and a line of one.
type Read = Result<(Vec<CarriedSong>, Option<(usize, String)>), Reason>;

fn read(songs: &[u8], memos: &[u8]) -> Read {
    let mut all = Vec::new();
    let sample = read_older_song_database(songs, memos, &|| false, &mut |song| all.push(song))?;
    let unsure = |said| match said {
        Said::UnsureLetters { songs, example } => (songs, example),
        other => panic!("{other:?}"),
    };
    Ok((all, sample.map(unsure)))
}

fn made(songs: &[Song]) -> (Vec<CarriedSong>, Option<(usize, String)>) {
    let (songs, memos) = files(songs);
    read(&songs, &memos).unwrap()
}

/// Words as such a library has them: lines, the letters outside English by their numbers.
fn rich(lines: &str) -> Vec<u8> {
    let mut out = String::from(r"{\rtf1\ansi\deff0{\fonttbl{\f0\fnil\fcharset1 Arial;}}\pard\plain\f0 ");
    for c in lines.chars() {
        match c {
            '\n' => out.push_str("\\par\r\n"),
            c if c.is_ascii() => out.push(c),
            c => out.push_str(&format!("\\u{}?", c as u32)),
        }
    }
    out.push('}');
    out.into_bytes()
}

/// Text in a code page of the reader's own.
fn in_page(page: i64, text: &str) -> Vec<u8> {
    let page = Page::of(page);
    let letter =
        |c: char| (0..=255_u8).find(|byte| page.read(&[*byte]) == c.to_string()).expect("a letter of the page");
    text.chars().map(letter).collect()
}

fn song(title: &str, words: &str) -> Song {
    Song { title: title.as_bytes().to_vec(), words: rich(words), ..Song::default() }
}

fn slides(stored: &CarriedSong) -> Vec<(&str, &str)> {
    let groups = &stored.song.as_ref().unwrap().groups;
    let words = |slide: &'_ crate::Slide| slide.text_for(&Role::primary()).map(str::len).is_some();
    groups
        .iter()
        .flat_map(|group| group.slides.iter().filter(|slide| words(slide)).map(|slide| (group.name.as_str(), slide)))
        .map(|(name, slide)| (name, slide.text_for(&Role::primary()).unwrap()))
        .collect()
}

#[test]
fn songs_come_whole_from_every_place_their_words_are_kept() {
    let long: String = (1..60).map(|n| format!("Step {n} along the long road home\n\n")).collect();
    let mut songs = vec![
        Song {
            author: b"A. Writer".to_vec(),
            copyright: b"\xa9 1998 Harbour Music".to_vec(),
            number: b"1234".to_vec(),
            vendor: 2,
            record: 731,
            ..song("Harbour Song", "Verse 1\nMorning on the water\nLights along the shore\n\nChorus\nSing")
        },
        // In the row itself, in a block with others, and in blocks of its own.
        Song { title: b"Short".to_vec(), words: b"Only a line".to_vec(), ..Song::default() },
        Song { vendor: 1, ..song("Long", &long) },
        Song { title: b"Nothing".to_vec(), ..Song::default() },
    ];
    songs.extend((5..12).map(|n| song(&format!("Song {n}"), &format!("Words of number {n}"))));
    let (all, sample) = made(&songs);
    assert_eq!((all.len(), sample), (11, None));
    assert_eq!(slides(&all[0]), [("Verse 1", "Morning on the water\nLights along the shore"), ("Chorus", "Sing")]);
    let details = &all[0].song.as_ref().unwrap().copyright;
    assert_eq!((details.author.as_str(), details.publisher.as_str()), ("A. Writer", "Harbour Music"));
    assert_eq!((details.year.as_str(), details.ccli_song.as_str()), ("1998", "1234"));
    assert_eq!(slides(&all[1]), [("", "Only a line")]);
    assert_eq!(slides(&all[2]).len(), 59);
    assert_eq!(slides(&all[2])[58], ("", "Step 59 along the long road home"));
    assert_eq!(all[0].key, "731");
    assert_eq!(all[3], carried("row 3".to_owned(), "Nothing".to_owned(), Err(NoWords::Empty)));
    assert_eq!((all[10].title.as_str(), slides(&all[10])), ("Song 11", vec![("", "Words of number 11")]));
    assert_eq!(made(&[]), (Vec::new(), None));
    // Two records with one number, which no whole library has, are still two songs.
    let twin = |title: &str| Song { record: 9, ..song(title, "Light") };
    let keys = made(&[twin("One"), twin("Two")]).0.into_iter().map(|song| song.key);
    assert_eq!(keys.collect::<Vec<_>>(), ["9", "row 1"]);
}

#[test]
fn the_songs_words_tell_the_titles_alphabet() {
    let lines = [
        (1251, "Тихо светит ранний свет", "Тихо светит ранний свет\nи поёт ручей"),
        (1251, "Їде ґанок, є надія", "Їде ґанок\nє надія в гаю"),
        (866, "Тихо светит ранний свет", "Тихо светит ранний свет"),
        (1252, "Über den Bächen, mañana", "Über den Bächen\nserá mañana"),
        (1250, "Pěkný žlutý květ", "Pěkný žlutý květ\nu řeky"),
        (1250, "Żółta łódź", "Żółta łódź płynie"),
        (1253, "Φως της αυγής", "Φως της αυγής"),
        (1254, "Işık geliyor, çiçeğim", "Işık geliyor çiçeğim"),
        (1257, "Šviesi žvaigždė", "Šviesi žvaigždė"),
        (437, "Früh über den Bächen", "Früh über den Bächen"),
    ];
    for (page, title, words) in lines {
        // The other titles say nothing: one in English, and one whose words are other words.
        let songs = [
            song("Morning", "Morning on the water"),
            Song { title: in_page(page, title), words: rich("Lights along the shore"), ..Song::default() },
            Song { title: in_page(page, title), author: in_page(page, title), words: rich(words), ..Song::default() },
        ];
        let (all, sample) = made(&songs);
        assert_eq!((all[1].title.as_str(), all[2].title.as_str()), (title, title), "{page}");
        assert_eq!(sample, Some((2, title.to_owned())), "the file doesn't say it, so it is a guess");
        assert_eq!(all[2].song.as_ref().unwrap().copyright.author, title);
    }
}

#[test]
fn titles_no_words_vouch_for_are_the_likeliest_and_one_is_given_to_show() {
    for (page, title) in
        [(1251, "Тихая ночь"), (866, "Тихая ночь"), (1252, "Über den Bächen"), (437, "Früh über Bäche")]
    {
        let of = |words: &str| Song { title: in_page(page, title), words: rich(words), ..Song::default() };
        let (all, sample) = made(&[song("Morning", "Morning light"), of("Lights along the shore")]);
        assert_eq!((all[1].title.as_str(), sample), (title, Some((1, title.to_owned()))), "{page}");
    }
    // Only a writer has such letters: that line is the one to show.
    let writer = Song { author: in_page(1251, "Й. Дім"), ..song("Morning", "Light") };
    assert_eq!(made(&[writer]).1, Some((1, "Й. Дім".to_owned())));
}

/// The same words with each letter outside English as a byte of a code page the words don't name, as
/// the files seen have them.
fn unsaid(page: i64, lines: &str) -> Vec<u8> {
    let mut out = br"{\rtf1\ansi\deff0{\fonttbl{\f0\fnil\fcharset1 Arial;}}\pard\plain\f0 ".to_vec();
    for byte in in_page(page, lines) {
        match byte {
            b'\n' => out.extend(b"\\par\r\n"),
            0x80.. => out.extend(format!("\\'{byte:02x}").bytes()),
            _ => out.push(byte),
        }
    }
    out.push(b'}');
    out
}

#[test]
fn a_curly_apostrophe_or_a_dash_is_no_letter() {
    let of =
        |title: &str, words: &str| Song { title: in_page(1252, title), words: unsaid(1252, words), ..Song::default() };
    let songs = [of("Morning’s Light", "Morning’s light"), of("Shore – Evening", "Lights along the shore")];
    let (all, sample) = made(&songs);
    assert_eq!((all[0].title.as_str(), all[1].title.as_str(), sample), ("Morning’s Light", "Shore – Evening", None));
    assert_eq!(slides(&all[0]), [("", "Morning’s light")]);
    // A letter nothing vouches for makes the titles no DOS ones.
    let (all, sample) = made(&[of("Morning’s Light", "Morning"), of("Café", "Lights along the shore")]);
    assert_eq!((all[0].title.as_str(), all[1].title.as_str()), ("Morning’s Light", "Café"));
    assert_eq!(sample, Some((1, "Café".to_owned())));
}

#[test]
fn letters_of_dos_that_are_signs_in_windows_are_said() {
    for title in ["Café", "Hören", "Bäche"] {
        let named = Song { title: in_page(437, title), words: rich("Lights along the shore"), ..Song::default() };
        assert_eq!(made(&[named]).1.map(|said| said.0), Some(1), "{title}");
    }
    // The signs where they stand in Windows's page are no letters.
    for title in ["Morning’s Light", "Shore–Evening", "“Morning” – Light…", "Light™", "• Light"] {
        assert_eq!(made(&[Song { title: in_page(1252, title), ..song("", "Light") }]).1, None, "{title}");
    }
}

#[test]
fn songs_of_several_languages_are_each_read_by_their_own_words_and_always_said() {
    let named = |page: i64, title: &str, words: &str| Song {
        title: in_page(page, title),
        words: rich(words),
        ..Song::default()
    };
    let unnamed = |page: i64, title: &str, words: &str| Song { words: unsaid(page, words), ..named(page, title, "") };
    let titles = |all: &[CarriedSong]| all.iter().map(|song| song.title.clone()).collect::<Vec<_>>();
    // A Western song that names its letters makes no other one certain: the Czech one may be wrong,
    // and is said.
    let (all, sample) = made(&[
        named(1252, "Früh über den Bächen", "Früh über den Bächen"),
        unnamed(1250, "Pěkný žlutý květ", "Pěkný žlutý květ"),
    ]);
    assert_eq!((titles(&all)[0].as_str(), sample.map(|said| said.0)), ("Früh über den Bächen", Some(2)));
    // A title in no word of its song, in a library of another alphabet.
    let russian = named(1251, "Тихо светит", "Тихо светит ранний свет");
    let (all, sample) = made(&[russian.clone(), russian.clone(), named(1252, "Café", "Lights along the shore")]);
    assert_eq!((titles(&all)[2].as_str(), sample.map(|said| said.0)), ("Café", Some(3)));
    let (all, sample) = made(&[named(1252, "Früh", "Früh am Bach"), named(1250, "Můj květ", "Lights")]);
    assert_eq!((titles(&all)[0].as_str(), sample.map(|said| said.0)), ("Früh", Some(2)));
    // Titles in plain letters, and words of a page nothing names.
    let (_, sample) = made(&[song("Morning", "Light"), unnamed(1250, "Evening", "Light\nPěkný žlutý květ")]);
    assert_eq!(sample.map(|said| said.0), Some(1));
    let (all, _) = made(&[named(1250, "Pěkný květ", "Pěkný květ"), unnamed(1250, "Evening", "u řeky")]);
    assert_eq!(slides(&all[1]), [("", "u řeky")], "in the page another song shows the library to be in");
    // Greek words that name no page look as Cyrillic ones do, but the library is Greek.
    let (all, sample) = made(&[
        named(1253, "Φως της αυγής", "Φως της αυγής"),
        unnamed(1253, "Το ποτάμι", "Το ποτάμι\nκυλάει ήσυχα"),
        unnamed(1252, "Mañana", "Mañana será"),
    ]);
    assert_eq!(titles(&all)[1..], ["Το ποτάμι", "Mañana"]);
    assert_eq!((slides(&all[1]), slides(&all[2])), (vec![("", "Το ποτάμι\nκυλάει ήσυχα")], vec![("", "Mañana será")]));
    assert_eq!(sample, Some((3, "Φως της αυγής".to_owned())));
}

#[test]
fn words_that_dont_name_their_page_are_told_by_their_look_and_said() {
    let lines = [
        (1251, "Тихо светит", "Тихо светит ранний свет\nи поёт ручей"),
        (1251, "Їде ґанок", "Їде ґанок\nє надія"),
        (1252, "Früh über den Bächen", "Früh über den Bächen\nmañana"),
        (1252, "À côté", "À côté du port\nl’été là"),
        (1252, "L’été", "L'été là"),
        (1251, "Он", "Он светит"),
    ];
    let songs: Vec<Song> = lines
        .into_iter()
        .map(|(page, title, words)| Song { title: in_page(page, title), words: unsaid(page, words), ..Song::default() })
        .collect();
    // Each alone, and all in one library.
    for (song, (_, title, words)) in songs.iter().zip(lines) {
        let (all, sample) = made(std::slice::from_ref(song));
        assert_eq!((all[0].title.as_str(), slides(&all[0])), (title, vec![("", words)]));
        assert_eq!(sample, Some((1, title.to_owned())));
    }
    let (all, sample) = made(&songs);
    for (stored, (_, title, words)) in all.iter().zip(lines) {
        assert_eq!((stored.title.as_str(), slides(stored)), (title, vec![("", words)]));
    }
    assert_eq!(sample, Some((6, "Тихо светит".to_owned())));
    // Under a title in plain letters, a line of the words is shown.
    let quiet = Song { title: b"Morning".to_vec(), ..songs[0].clone() };
    assert_eq!(made(&[quiet]).1, Some((1, "Тихо светит ранний свет".to_owned())));
}

#[test]
fn a_writer_with_a_letter_the_page_doesnt_have_is_said() {
    let writer = Song { author: b"A. Wr\x81ter".to_vec(), ..song("Morning", "Light") };
    assert_eq!(made(&[writer]).1, Some((1, "A. Wr\u{fffd}ter".to_owned())));
}

fn change(bytes: &[u8], at: usize, to: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[at..at + to.len()].copy_from_slice(to);
    bytes
}

/// Seven songs, so three blocks; the words of each are in a shared block but the last's, and no two
/// are of one length.
fn seven() -> (Vec<u8>, Vec<u8>) {
    let words = |n: usize| format!("Words of number {n}{}", " and on".repeat(n));
    let mut songs: Vec<Song> = (0..6).map(|n| song(&format!("Song {n}"), &words(n))).collect();
    songs.push(song("Long", &"Along the long road home\n".repeat(40)));
    files(&songs)
}

#[test]
fn a_table_that_breaks_its_own_word_is_refused_before_any_song() {
    let (songs, memos) = seven();
    assert_eq!(read(&songs, &memos).unwrap().0.len(), 7);
    let block = |number: usize| HEADER + (number - 1) * BLOCK;
    let refused = |bytes: &[u8]| {
        read_older_song_database(bytes, &memos, &|| false, &mut |_| panic!("a song of a refused file")).unwrap_err()
    };
    for (what, at, to, why) in [
        ("another kind of file", 4, &[1_u8][..], Reason::NotOlderLibrary),
        ("a version from before these", 0x39, &[3], Reason::NotOlderLibrary),
        ("a password", 0x25, &[1, 2, 3, 4], Reason::Password),
        ("a password, in later versions' place", 0x5c, &[9], Reason::Password),
        ("no size for a block", 5, &[0], Reason::OlderDamaged),
        ("rows of another length", 0, &[1, 0], Reason::OlderDamaged),
        ("rows of no length", 0, &[0, 0], Reason::OlderDamaged),
        ("a header past the end", 2, &[0xff, 0xff], Reason::OlderDamaged),
        ("no fields", 0x21, &[0, 0], Reason::OlderDamaged),
        ("more fields than names", 0x21, &[0xff, 0], Reason::OlderDamaged),
        ("more songs than there are", 6, &[8], Reason::OlderDamaged),
        ("fewer songs than there are", 6, &[6], Reason::OlderDamaged),
        ("more songs than any library", 6, &[0xff; 4], Reason::TooManyRows),
        ("a first block past the last", 0x0e, &[4, 0], Reason::OlderDamaged),
        ("a chain that turns back", block(2), &[1, 0], Reason::OlderDamaged),
        ("a block that is its own next", block(2), &[2, 0], Reason::OlderDamaged),
        ("a chain cut short", block(1), &[0, 0], Reason::OlderDamaged),
        ("a block after another one", block(2) + 2, &[3, 0], Reason::OlderDamaged),
        ("rows past their block", block(1) + 4, &[0xff, 0x7f], Reason::OlderDamaged),
        ("half a row", block(1) + 4, &[1, 0], Reason::OlderDamaged),
    ] {
        assert_eq!(refused(&change(&songs, at, to)), why, "{what}");
    }
    let title = songs.windows(6).position(|name| name == b"Title\0").unwrap();
    let no_column = |column: &str| Reason::NoColumn { table: "Songs".to_owned(), column: column.to_owned() };
    assert_eq!(refused(&change(&songs, title, b"Xitle")), no_column("Title"));
    // A field of words that isn't one (a number).
    assert_eq!(refused(&change(&songs, 0x78 + 8, &[4])), no_column("Words"));
    for other in [&b""[..], b"SQLite format 3\0", &[0xff; 4096], &memos] {
        assert!(matches!(refused(other), Reason::NotOlderLibrary | Reason::Password | Reason::OlderDamaged));
    }
}

#[test]
fn a_song_whose_words_arent_where_it_says_is_left_out_and_the_others_come() {
    let (songs, memos) = seven();
    let row = |number: usize| HEADER + number / IN_BLOCK * BLOCK + 6 + number % IN_BLOCK * ROW;
    let pointer = |number: usize| row(number) + WORDS_AT + WORDS - 10;
    let place = |number: usize| long(&songs, pointer(number)).unwrap();
    let entry = (place(2) & !0xff) + 12 + 5 * (place(2) & 0xff);
    let own = place(6) & !0xff;
    let out_of = |songs: &[u8], memos: &[u8]| -> Vec<String> {
        let all = read(songs, memos).unwrap().0;
        assert_eq!(all.len(), 7);
        let out = all.into_iter().filter(|stored| stored.song.is_err());
        out.map(|stored| format!("{}: {:?}", stored.title, stored.song.unwrap_err())).collect()
    };
    for (what, number, at, to) in [
        ("a place past the end", 1, pointer(1), &[0, 0, 0, 0x7f][..]),
        ("another song's place", 1, pointer(1), &(place(2) as u32).to_le_bytes()),
        ("another length", 1, pointer(1) + 4, &[60, 0]),
        ("a length past any file", 1, pointer(1) + 4, &[0xff; 4]),
        ("another change of it", 1, pointer(1) + 8, &[9, 9]),
        ("an entry past the list", 1, pointer(1), &[200]),
        ("another beginning", 1, row(1) + WORDS_AT, b"other"),
        ("a text of its own said to be shared", 6, pointer(6), &[3]),
    ] {
        let name = if number == 6 { "Long: Damaged".to_owned() } else { format!("Song {number}: Damaged") };
        assert_eq!(out_of(&change(&songs, at, to), &memos), [name], "{what}");
    }
    for (what, number, at, to) in [
        ("words that begin in the list", 2, entry, &[1_u8][..]),
        ("words past the shared block", 2, entry, &[0xff]),
        ("no steps", 2, entry + 1, &[0]),
        ("another length", 6, own + 3, &[1, 0, 0, 0]),
        ("another kind of block", 6, own, &[4]),
    ] {
        let name = if number == 6 { "Long: Damaged".to_owned() } else { format!("Song {number}: Damaged") };
        assert_eq!(out_of(&songs, &change(&memos, at, to)), [name], "{what}");
    }
    // The other file cut short, or not there at all.
    assert_eq!(out_of(&songs, &memos[..own]), ["Long: Damaged"]);
    assert_eq!(out_of(&songs, b"").len(), 7);
}

#[test]
fn many_songs_of_one_long_text_are_refused_not_read_for_hours() {
    let songs: Vec<Song> = (0..3000).map(|n| Song { title: n.to_string().into_bytes(), ..Song::default() }).collect();
    let (mut table, _) = files(&songs);
    let (one, memos) = files(&[song("Long", &"Along the long road home\n".repeat(20_000))]);
    let field = one[HEADER + 6 + WORDS_AT..][..WORDS].to_vec();
    for number in 0..3000 {
        let at = HEADER + number / IN_BLOCK * BLOCK + 6 + number % IN_BLOCK * ROW + WORDS_AT;
        table[at..at + WORDS].copy_from_slice(&field);
    }
    assert_eq!(read(&table, &memos), Err(Reason::OlderDamaged));
    assert_eq!(slides(&read(&one, &memos).unwrap().0[0]).len(), 1);
}

#[test]
fn damaged_files_never_crash() {
    let (songs, memos) = seven();
    for end in (0..songs.len()).step_by(211) {
        let _ = read(&songs[..end], &memos);
    }
    for end in (0..memos.len()).step_by(211) {
        let _ = read(&songs, &memos[..end]);
    }
    // Every byte of the header, of the blocks' own headers and of the rows' pointers, another.
    let blocks = (0..3).flat_map(|block| HEADER + block * BLOCK..HEADER + block * BLOCK + 6 + 2 * ROW);
    for at in (0..0x180).chain(blocks) {
        for to in [0, 1, 0x7f, 0x80, 0xff] {
            let _ = read(&change(&songs, at, &[to]), &memos);
        }
    }
    for at in (0..memos.len()).filter(|at| at % BLOCK < 400) {
        for to in [0, 2, 3, 0xff] {
            let _ = read(&songs, &change(&memos, at, &[to]));
        }
    }
}

#[test]
fn reading_stops_when_it_is_told_to() {
    let (songs, memos) = seven();
    let came = std::cell::Cell::new(0);
    let read = read_older_song_database(&songs, &memos, &|| came.get() == 2, &mut |_| came.set(came.get() + 1));
    assert_eq!((read, came.get()), (Ok(None), 2));
    read_older_song_database(&songs, &memos, &|| true, &mut |_| panic!("a song after Stop")).unwrap();
}
