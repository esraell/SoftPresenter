//! The two files of the older kind, made here byte by byte with words written for these tests:
//! what the reader makes of them, of damaged ones, and of ones made to keep it busy.

use super::example::{BLOCK, HEADER, IN_BLOCK, ROW, Song, WORDS, WORDS_AT, files};
use super::*;
use crate::Role;

type Read = Result<(Vec<CarriedSong>, Option<String>), Reason>;

fn read(songs: &[u8], memos: &[u8]) -> Read {
    let mut all = Vec::new();
    let sample = read_older_song_database(songs, memos, &|| false, &mut |song| all.push(song))?;
    Ok((all, sample))
}

fn made(songs: &[Song]) -> (Vec<CarriedSong>, Option<String>) {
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
fn in_page(page: Page, text: &str) -> Vec<u8> {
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
}

#[test]
fn the_songs_words_tell_the_titles_alphabet() {
    let lines = [
        (Page::Windows1251, "Тихо светит ранний свет", "Тихо светит ранний свет\nи поёт ручей"),
        (Page::Windows1251, "Їде ґанок, є надія", "Їде ґанок\nє надія в гаю"),
        (Page::Dos866, "Тихо светит ранний свет", "Тихо светит ранний свет"),
        (Page::Windows1252, "Über den Bächen, mañana", "Über den Bächen\nserá mañana"),
        (Page::Dos437, "Früh über den Bächen", "Früh über den Bächen"),
    ];
    for (page, title, words) in lines {
        // The other titles say nothing: one in English, and one whose words are other words.
        let songs = [
            song("Morning", "Morning on the water"),
            Song { title: in_page(page, title), words: rich("Lights along the shore"), ..Song::default() },
            Song { title: in_page(page, title), author: in_page(page, title), words: rich(words), ..Song::default() },
        ];
        let (all, sample) = made(&songs);
        assert_eq!((all[1].title.as_str(), all[2].title.as_str(), sample), (title, title, None), "{page:?}");
        assert_eq!(all[2].song.as_ref().unwrap().copyright.author, title);
    }
}

#[test]
fn titles_no_words_vouch_for_are_the_likeliest_and_one_is_given_to_show() {
    for (page, title) in [
        (Page::Windows1251, "Тихая ночь"),
        (Page::Dos866, "Тихая ночь"),
        (Page::Windows1252, "Über den Bächen"),
        (Page::Dos437, "Über den Bächen"),
    ] {
        let of = |words: &str| Song { title: in_page(page, title), words: rich(words), ..Song::default() };
        let (all, sample) = made(&[song("Morning", "Morning light"), of("Lights along the shore")]);
        assert_eq!((all[1].title.as_str(), sample.as_deref()), (title, Some(title)), "{page:?}");
    }
    // Only a writer has such letters: that line is the one to show.
    let writer = Song { author: in_page(Page::Windows1251, "Й. Дім"), ..song("Morning", "Light") };
    assert_eq!(made(&[writer]).1.as_deref(), Some("Й. Дім"));
}

fn change(bytes: &[u8], at: usize, to: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[at..at + to.len()].copy_from_slice(to);
    bytes
}

/// Seven songs, so three blocks; the words of each are in a shared block but the last's.
fn seven() -> (Vec<u8>, Vec<u8>) {
    let mut songs: Vec<Song> = (0..6).map(|n| song(&format!("Song {n}"), &format!("Words of number {n}"))).collect();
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
    assert_eq!(read(&songs, b""), Err(Reason::OlderDamaged));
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
