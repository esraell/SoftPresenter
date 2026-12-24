//! Songs written for these tests, in the form the reader's notes describe.

use super::*;
use crate::carried::LeftBehind;

fn names(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn read(text: &str) -> Result<CarriedSong, Reason> {
    read_marked_song(text, "Harbour", "Harbour", &names)
}

/// A song of these lyrics and nothing else.
fn sung(lyrics: &str) -> CarriedSong {
    read(&format!("<song><title>Harbour</title><lyrics>{lyrics}</lyrics></song>")).unwrap()
}

/// Each slide as its group's name, its words and its translation.
fn slides(song: &CarriedSong) -> Vec<(&str, &str, &str)> {
    let groups = &song.song.as_ref().unwrap().groups;
    let slides = groups.iter().flat_map(|group| group.slides.iter().map(move |slide| (group.name.as_str(), slide)));
    slides
        .map(|(name, slide)| {
            let words = |role: Role| slide.text_for(&role).unwrap_or_default();
            (name, words(Role::primary()), words(Role::translation()))
        })
        .collect()
}

/// The names of the groups in the order they are sung, and that order's own name.
fn order(song: &CarriedSong) -> (Vec<&str>, &str) {
    let song = song.song.as_ref().unwrap();
    let order = song.active_arrangement().expect("an order is chosen");
    let name = |id| song.groups.iter().find(|group| group.id == id).unwrap().name.as_str();
    (order.groups.iter().map(|id| name(*id)).collect(), &order.name)
}

fn left(kind: LeftKind, count: usize, names: &[&str]) -> LeftBehind {
    LeftBehind { kind, count, names: names.iter().map(|name| (*name).to_owned()).collect() }
}

/// A song with one of everything the format has, and things it doesn't.
const EVERYTHING: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<song>
  <title>Гавань тиха</title>
  <author>A. Writer, B. Composer</author>
  <copyright>1987 Harbour Press</copyright>
  <presentation>V1 C V2 C B</presentation>
  <hymn_number>412</hymn_number>
  <capo print="false">2</capo>
  <tempo>Slow</tempo>
  <timesig>3/4</timesig>
  <ccli>1234567</ccli>
  <theme>Sea</theme>
  <alttheme></alttheme>
  <user1>page 9</user1>
  <user2></user2>
  <key>G</key>
  <aka>Quiet Harbour</aka>
  <key_line></key_line>
  <lyrics>;Softly
[V1]
.G        D
 Boats at   rest beside the wall
.C
 Лодки спят &amp; ветер стих||
 Lamps along the pier|Lamps upon the sea
[C]
 Harbour, hold us
[V2]
 Morning finds the tide
</lyrics>
  <style index="default_style"/>
  <backgrounds resize="screen" link="false"/>
  <linked_songs/>
  <sticky>Ring twice</sticky>
  <nothing/>
</song>
"#;

#[test]
fn everything_in_a_song_comes_or_is_counted() {
    let song = read(EVERYTHING).unwrap();
    assert_eq!((song.key.as_str(), song.title.as_str()), ("Harbour", "Гавань тиха"));
    assert_eq!(
        slides(&song),
        [
            ("verse 1", "Boats at rest beside the wall\nЛодки спят & ветер стих", ""),
            ("verse 1", "Lamps along the pier\nLamps upon the sea", ""),
            ("chorus", "Harbour, hold us", ""),
            ("verse 2", "Morning finds the tide", ""),
        ]
    );
    assert_eq!(order(&song), (vec!["verse 1", "chorus", "verse 2", "chorus"], AS_SUNG));
    let copyright = &song.song.as_ref().unwrap().copyright;
    assert_eq!(copyright.author, "A. Writer, B. Composer");
    assert_eq!((copyright.year.as_str(), copyright.publisher.as_str()), ("1987", "Harbour Press"));
    assert_eq!(copyright.ccli_song, "1234567");
    assert_eq!(song.wordless, ["bridge"], "sung, and without words");
    assert_eq!(
        song.left,
        [
            // Two lines, the capo and the key.
            left(LeftKind::Chords, 4, &[]),
            // The remark, and six details.
            left(LeftKind::Notes, 7, &[]),
            left(LeftKind::Unknown, 1, &["sticky"]),
        ]
    );
}

#[test]
fn a_field_that_holds_no_ccli_number_gives_none_and_is_said() {
    let read = |ccli: &str| {
        let song = read(&format!("<song><title>T</title><ccli>{ccli}</ccli><lyrics>\n Boats</lyrics></song>")).unwrap();
        (song.song.unwrap().copyright.ccli_song, song.left)
    };
    assert_eq!(read("CCLI 1234567"), ("1234567".to_owned(), Vec::new()));
    assert_eq!(read("Public domain 1772"), (String::new(), vec![left(LeftKind::Notes, 1, &[])]));
}

#[test]
fn a_style_that_holds_something_and_a_detail_twice_are_said() {
    let song = read(
        "<song>loose<title>One</title><title>Two</title><lyrics>[1]\n Words</lyrics>\
         <style index=\"own\"><title font=\"Any\"/></style></song>",
    )
    .unwrap();
    assert_eq!(song.title, "One");
    assert_eq!(slides(&song), [("verse 1", "Words", "")]);
    assert_eq!(song.left, [left(LeftKind::Unknown, 3, &["title", "style"])]);
}

#[test]
fn a_part_marked_for_two_languages_has_every_second_line_as_the_translation() {
    let song = sung("[V1L]\n Morning light\n Утренний свет\n Evening||Night\n Вечер||Ночь\n[CL]\n Alone\n");
    assert_eq!(
        slides(&song),
        [
            ("verse 1", "Morning light\nEvening", "Утренний свет\nВечер"),
            ("verse 1", "Night", "Ночь"),
            ("chorus", "Alone", ""),
        ]
    );
}

#[test]
fn marks_of_every_kind_name_their_parts() {
    let song = sung(" Before\n[v1]\n A\n[2]\n B\n[P]\n C\n[T]\n D\n[Intro]\n E\n[Quiet part]\n F\n[Call]\n G\n");
    let named: Vec<&str> = slides(&song).iter().map(|(name, ..)| *name).collect();
    assert_eq!(named, ["", "verse 1", "verse 2", "prechorus", "tag", "Intro", "Quiet part", "Call"]);
}

#[test]
fn a_line_of_no_known_kind_is_kept_as_words() {
    let song = sung("[V1]\nNo space before\n1Numbered\n10,000 lamps\n [bracketed] words\n\tA tab\n");
    let words = "No space before\n1Numbered\n10,000 lamps\n[bracketed] words\nA tab";
    assert_eq!(slides(&song), [("verse 1", words, "")]);
    assert!(song.left.is_empty());
}

#[test]
fn a_part_written_again_or_only_named_again_is_sung_again() {
    let song = sung("[V1]\n One\n[C]\n All\n[V2]\n Two\n[C]\n All\n[V3]\n Three\n[C]\n[C2]\n");
    assert_eq!(slides(&song).len(), 4);
    assert_eq!(order(&song), (vec!["verse 1", "chorus", "verse 2", "chorus", "verse 3", "chorus"], AS_SUNG));
    assert_eq!(song.wordless, ["chorus 2"]);
    // Other words under the same mark are a part of their own.
    let other = sung("[C]\n All\n[C]\n All again\n");
    assert_eq!(slides(&other), [("chorus", "All", ""), ("chorus", "All again", "")]);
    assert!(other.left.is_empty());
    // An order has the first of them, and the other is said.
    let text = "<song><presentation>V1 C</presentation>\
                <lyrics>[V1]\n One\n[C]\n All\n[C]\n All again\n[C]\n All\n</lyrics></song>";
    assert_eq!(read(text).unwrap().left, [left(LeftKind::Unknown, 1, &["chorus"])]);
}

#[test]
fn verses_written_together_line_by_line_are_verses_of_their_own() {
    let text = "<song><presentation>C1 V2 V1 C2</presentation>\
                <lyrics>[V]\n.G  D\n1 Boats at rest\n2 Lamps on the pier\n\n1 By the wall||Asleep\n2Alight\n\
                [C]\n1Hold us\n2Keep us\n</lyrics></song>";
    let song = read(text).unwrap();
    assert_eq!(
        slides(&song),
        [
            ("verse 1", "Boats at rest\nBy the wall", ""),
            ("verse 1", "Asleep", ""),
            ("verse 2", "Lamps on the pier\nAlight", ""),
            ("chorus 1", "Hold us", ""),
            ("chorus 2", "Keep us", ""),
        ]
    );
    assert_eq!(order(&song).0, ["chorus 1", "verse 2", "verse 1", "chorus 2"]);
    assert!(song.wordless.is_empty());
    // Only when every line there has its number, and a year or a sum is none.
    let words = "1 One\nTwo";
    assert_eq!(slides(&sung(&format!("[V]\n{words}\n"))), [("verse", words, "")]);
    assert_eq!(slides(&sung("[V]\n10,000 lamps\n")), [("verse", "10,000 lamps", "")]);
}

#[test]
fn a_column_break_is_counted_and_a_song_of_megabytes_is_no_song() {
    let song = sung("[V1]\n One\n!--\n Two\n");
    assert_eq!(slides(&song), [("verse 1", "One\nTwo", "")]);
    assert_eq!(song.left, [left(LeftKind::Looks, 1, &[])]);
    assert_eq!(sung(&format!(" {}", "a ".repeat(MOST_TEXT))).song, Err(NoWords::TooLong));
    let song = read(&format!("<song><title>{}</title><lyrics> One</lyrics></song>", "a".repeat(5_000))).unwrap();
    assert_eq!((song.title.len(), song.left), (1_000, vec![left(LeftKind::Cut, 1, &[])]));
}

#[test]
fn words_written_from_right_to_left_come_as_they_are() {
    let song = sung("[V1]\n אור הבוקר (2)||سلام على البحر\n[בית]\n \u{200f}שלום, world\n");
    assert_eq!(
        slides(&song),
        [("verse 1", "אור הבוקר (2)", ""), ("verse 1", "سلام على البحر", ""), ("בית", "\u{200f}שלום, world", "")]
    );
}

#[test]
fn an_order_finds_a_part_with_and_without_its_first_number() {
    let text = "<song><presentation>c1, v c</presentation><lyrics>[C]\n All\n[V1]\n One\n</lyrics></song>";
    let song = read(text).unwrap();
    assert_eq!(song.title, "Harbour", "its file's");
    assert_eq!(order(&song).0, ["chorus", "verse 1", "chorus"]);
    assert!(song.wordless.is_empty());
}

#[test]
fn without_an_order_the_chorus_is_sung_after_each_verse() {
    let song = sung("[V1]\n One\n[C]\n All\n[V2]\n Two\n");
    assert_eq!(order(&song), (vec!["verse 1", "chorus", "verse 2", "chorus"], CHORUS_AFTER_EACH_VERSE));
}

#[test]
fn a_song_without_words_or_with_broken_letters_says_why() {
    assert_eq!(sung("[V1]\n.G D\n ||\n").song, Err(NoWords::Empty));
    assert_eq!(sung(" Bro\u{fffd}ken").song, Err(NoWords::Letters));
}

#[test]
fn a_song_past_the_limits_is_refused_and_a_long_order_is_cut() {
    assert_eq!(sung(&format!(" {}", "a||".repeat(MOST_SLIDES + 1))).song, Err(NoWords::TooLong));
    assert_eq!(sung(&"[V1]\n".repeat(MOST_SLIDES + 1)).song, Err(NoWords::TooLong));
    assert_eq!(sung(&"[V1]\n a||b\n".repeat(MOST_SLIDES - 1)).song, Err(NoWords::TooLong));
    let order = "V1 ".repeat(MOST_IN_ORDER + 3);
    let song = read(&format!("<song><presentation>{order}</presentation><lyrics> One</lyrics></song>")).unwrap();
    assert_eq!(song.wordless, ["verse 1"], "said once");
    assert_eq!(song.left, [left(LeftKind::Cut, 3, &[])]);
}

#[test]
fn other_xml_is_not_such_a_song() {
    for text in [
        "",
        "<lyrics> One</lyrics>",
        "<song><title>One</title></song>",
        "<song xmlns=\"http://openlyrics.info/namespace/2009/song\"><lyrics> One</lyrics></song>",
        "<song><lyrics><part>One</part></lyrics></song>",
        "<song><lyrics> One</song>",
        "<!DOCTYPE song><song><lyrics> One</lyrics></song>",
    ] {
        assert_eq!(read(text).unwrap_err(), Reason::DocumentDamaged, "{text}");
        assert!(!begins_as_marked_song(text) || text.contains("One</song>"), "{text}");
    }
    assert!(begins_as_marked_song(EVERYTHING));
    assert!(begins_as_marked_song("<?xml version='1.0'?>\n<!-- a remark -->\n<song version='1'>\n<lyrics></lyrics>"));
    assert!(begins_as_marked_song("<song><lyrics><![CDATA[ One"));
    assert!(!begins_as_marked_song("<songs><lyrics> One"));
    assert!(!begins_as_marked_song("<song><title>Far down"));
}

#[test]
fn no_cut_and_no_changed_byte_makes_the_reader_panic() {
    let bytes = EVERYTHING.trim_end().as_bytes();
    for at in 0..bytes.len() {
        let cut = String::from_utf8_lossy(&bytes[..at]);
        assert!(read(&cut).is_err(), "cut at {at}");
        begins_as_marked_song(&cut);
        for other in [b'<', b'>', b'[', b']', b'|', b' ', b'&', 0, 0xff] {
            let mut changed = bytes.to_vec();
            changed[at] = other;
            let changed = String::from_utf8_lossy(&changed);
            let _ = (read(&changed), begins_as_marked_song(&changed));
        }
    }
}
