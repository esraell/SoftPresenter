use super::example::{pack, small, song};
use super::*;
use crate::sung_parts::seen;

fn part(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn read(pack: &[u8]) -> Result<Vec<Carried>, ZipRefusal> {
    let mut all = Vec::new();
    read_song_pack(pack, &part, &|| false, &mut |thing| all.push(thing)).map(|()| all)
}

fn one(xml: &[u8]) -> CarriedSong {
    match read(&pack(&[("Harbour.xml", xml)])).unwrap().remove(0) {
        Carried::Song(song) => *song,
        other => panic!("{other:?}"),
    }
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
fn sections_are_parts_with_their_slides_and_the_order_they_are_sung_in() {
    let sections = [
        ("Verse 1", "Лодки у причала\nСпят"),
        ("", "Вода тиха"),
        ("Chorus", "Hold us"),
        ("Verse 2", "Morning"),
        ("Over the bay //title", "Light"),
    ];
    let written = one(song("Harbour", "", &sections, "").as_bytes());
    assert_eq!(
        groups(&written),
        [
            named("verse 1", &["Лодки у причала|Спят", "Вода тиха"]),
            named("chorus", &["Hold us"]),
            named("verse 2", &["Morning"]),
            named("Over the bay", &["Light"]),
        ]
    );
    assert!(order(&written).is_empty());
    // In an order, a slide without a title has no place, and stays in the song.
    let sung = one(song("Harbour", "<sequence>V1 C V2 C B</sequence>", &sections, "").as_bytes());
    assert_eq!(order(&sung), ["verse 1", "chorus", "verse 2", "chorus"]);
    assert_eq!(groups(&sung)[1], named("", &["Вода тиха"]));
    assert_eq!(sung.wordless, ["B"]);
    // A part written again is sung again; other words under its name go on in it.
    let again = [("Chorus", "Hold us"), ("Chorus", "Still"), ("Verse 1", "Boats"), ("Verse 1", "Boats")];
    let again = one(song("Harbour", "", &again, "").as_bytes());
    assert_eq!(groups(&again), [named("chorus", &["Hold us", "Still"]), named("verse 1", &["Boats"])]);
    assert_eq!(order(&again), ["chorus", "verse 1", "verse 1"]);
}

#[test]
fn an_order_names_parts_by_the_first_letters_of_their_titles_as_the_program_does() {
    let sections = [
        ("Verse 1", "One"),
        ("Verse 2", "Two"),
        ("Verse 10", "Ten"),
        ("(Chorus)", "Hold us"),
        ("Over the bay //title", "Light"),
    ];
    let sung = |sequence: &str| {
        let details = format!("<sequence>{sequence}</sequence>");
        let song = one(song("Harbour", &details, &sections, "").as_bytes());
        (order(&song), song.wordless)
    };
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    assert_eq!(sung("V2 V1"), (names(&["verse 2", "verse 1", "verse 10"]), Vec::new()));
    // Letter for letter, with the signs in a title.
    assert_eq!(sung("V2 ( Otb/ V10 v1 C"), (names(&["verse 2", "chorus", "Over the bay"]), names(&["V10", "v1", "C"])));
}

#[test]
fn a_title_with_more_than_a_parts_name_keeps_its_place_and_is_no_words() {
    let sections = [("Verse 1 repeat twice", "Boats"), ("Chorus (softly)", "Hold us"), ("Bridge over water", "Light")];
    let named_parts = |song: &CarriedSong| groups(song).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    let sung = one(song("Harbour", "<sequence>V1rt C( Bow C(</sequence>", &sections, "").as_bytes());
    assert_eq!(sung.wordless, Vec::<String>::new());
    assert_eq!(named_parts(&sung), ["Verse 1 repeat twice", "Chorus softly", "Bridge over water"]);
    assert_eq!(order(&sung), ["Verse 1 repeat twice", "Chorus softly", "Bridge over water", "Chorus softly"]);
    assert_eq!(groups(&sung)[2], named("Bridge over water", &["Light"]));
    // Without an order, only what can't be words is a title.
    let unordered = one(song("Harbour", "", &sections[1..], "").as_bytes());
    assert_eq!(groups(&unordered), [named("Chorus softly", &["Hold us", "Bridge over water|Light"])]);
}

#[test]
fn elements_inside_each_other_and_a_long_name_are_kept_in_bounds() {
    let nested = |times: usize| {
        let (open, close) = ("<i>".repeat(times), "</i>".repeat(times));
        one(song("Harbour", "", &[("Verse 1", &format!("{open}Boats{close}"))], "").as_bytes())
    };
    // 32 elements deep is read, 33 isn't.
    assert_eq!(groups(&nested(28)), [named("verse 1", &["Boats"])]);
    assert_eq!(nested(29).song.unwrap_err(), NoWords::TooLong);
    let long = "V".repeat(1_000);
    let sung = one(song("Harbour", &format!("<sequence>{long}</sequence>"), &[("Verse 1", "Boats")], "").as_bytes());
    assert_eq!(sung.wordless, [short_name(&long)]);
}

#[test]
fn two_files_of_one_name_are_said() {
    let [boats, lamps] = ["Boats", "Lamps"].map(|title| song(title, "", &[("", title)], ""));
    let mut same = pack(&[("One.xml", boats.as_bytes()), ("Two.xml", lamps.as_bytes())]);
    for at in 0..same.len() {
        if same[at..].starts_with(b"Two.xml") {
            same[at..at + 3].copy_from_slice(b"One");
        }
    }
    let all = read(&same).unwrap();
    let [Carried::Song(song), Carried::Left(left)] = all.as_slice() else { panic!("{all:?}") };
    assert_eq!((song.title.as_str(), left.kind, left.count), ("Lamps", LeftKind::Cut, 1));
    // Two that begin alike for longer than a key is are two songs.
    let [one, two] = ["1", "2"].map(|end| format!("{}{end}.xml", "a".repeat(400)));
    let all = read(&pack(&[(one.as_str(), boats.as_bytes()), (two.as_str(), lamps.as_bytes())])).unwrap();
    let [Carried::Song(one), Carried::Song(two)] = all.as_slice() else { panic!("{all:?}") };
    assert_ne!(one.key, two.key);
}

#[test]
fn a_pack_past_a_limit_is_refused_or_what_does_not_come_is_said() {
    let songs = ["Boats", "Lamps", "Hills"].map(|title| song(title, "", &[("", title)], ""));
    let files = pack(&[("1.xml", songs[0].as_bytes()), ("2.xml", songs[1].as_bytes()), ("3.xml", songs[2].as_bytes())]);
    let length = songs[0].len() as u64;
    let within = |limits: ZipLimits| {
        let mut all = Vec::new();
        read_within(&files, &limits, &part, &|| false, &mut |thing| all.push(thing)).map(|()| all)
    };
    let why = |all: &[Carried]| -> Vec<Option<NoWords>> {
        let songs = all.iter().filter_map(|thing| match thing {
            Carried::Song(song) => Some(song.song.as_ref().err().copied()),
            _ => None,
        });
        songs.collect()
    };
    assert_eq!(why(&within(PACK).unwrap()), [None; 3]);
    let short = ZipLimits { file: files.len() as u64 - 1, ..PACK };
    assert_eq!(within(short).unwrap_err(), ZipRefusal::UnpacksTooMuch);
    assert_eq!(within(ZipLimits { entries: 2, ..PACK }).unwrap_err(), ZipRefusal::TooMany);
    // Longer than one song may be.
    assert_eq!(why(&within(ZipLimits { entry: length - 1, ..PACK }).unwrap()), [Some(NoWords::TooLong); 3]);
    // More than all of them may: one comes, one doesn't fit, and one isn't looked at.
    let all = within(ZipLimits { unpacked: length + 10, ..PACK }).unwrap();
    assert_eq!(why(&all), [None, Some(NoWords::TooLong)]);
    let Some(Carried::Left(left)) = all.last() else { panic!("{all:?}") };
    assert_eq!((left.kind, left.count), (LeftKind::Cut, 1));
}

#[test]
fn lines_are_words_chords_or_titles() {
    let words = "G   D/F#  (x2)\nBoats_ at rest\nA B C//lyrics\nslow now //chords\n&lt;&gt;\nMorning\n&lt;&gt;";
    // "Bridge over water" isn't a part's name, though the program takes it for one.
    let song = one(song("Harbour", "", &[("Bridge over water", words)], "").as_bytes());
    assert_eq!(groups(&song), [named("", &["Bridge over water|Boats at rest|A B C||Morning"])]);
    assert_eq!(left(&song, LeftKind::Chords).0, 2);
}

#[test]
fn every_detail_comes_or_is_counted() {
    let details = "<author>Ann Quay</author><ccli>123 4567</ccli><copyright>© 2019 Quay Press</copyright><year/>\
                   <publisher>Pier House</publisher><key>G</key><capo>2</capo><notes>Slowly</notes><mood>calm</mood><gone/>";
    let after = "<translation><name>Russian</name><tlyrics>Куплет 1\nЛодки\n\nСвет\n\nЕщё</tlyrics></translation>\
                 <translationoptions><lang>German</lang><lyrics>Boote</lyrics>\
                 <lang>Russian</lang><lyrics>Куплет 1\nЛодки\n\nСвет\n\nЕщё</lyrics></translationoptions>";
    let song = one(song("Harbour", details, &[("Verse 1", "Boats"), ("Chorus", "Light")], after).as_bytes());
    assert_eq!((song.key.as_str(), song.title.as_str()), ("Harbour.xml", "Harbour"));
    assert_eq!(groups(&song), [named("verse 1", &["Boats / Лодки"]), named("chorus", &["Light / Свет"])]);
    let copyright = &song.song.as_ref().unwrap().copyright;
    assert_eq!(
        [&copyright.author, &copyright.year, &copyright.publisher, &copyright.ccli_song],
        ["Ann Quay", "2019", "Pier House", "1234567"]
    );
    assert_eq!(left(&song, LeftKind::Chords).0, 2, "its key and capo");
    assert_eq!(left(&song, LeftKind::Notes).0, 2, "its remark, and the copyright line's owner");
    assert_eq!(left(&song, LeftKind::Languages), (1, vec!["German"]));
    assert_eq!(left(&song, LeftKind::Unknown), (1, vec!["mood"]));
    assert_eq!(left(&song, LeftKind::Cut).0, 1, "more of the translation than there are slides");
}

#[test]
fn a_pack_with_sections_in_its_versions_is_read_slide_by_slide() {
    let version = |lang: &str, sections: &[(&str, &str)]| {
        let sections = sections
            .iter()
            .map(|(title, words)| format!("<section title=\"{title}\"><lyrics>{words}\n</lyrics></section>"));
        let sections: String = sections.collect();
        format!("<translationoptions><lang>{lang}</lang><lyrics>{sections}</lyrics></translationoptions>")
    };
    let words = [("Verse 1", ".G  Am7\nBoats\n\nMorning"), ("Chorus 1", "Hold us")];
    let versions = [
        version("ru", &[("Verse 1", "Лодки\n\nУтро"), ("Chorus 1", "Держи нас")]),
        version("de", &[("Verse 1", "Boote")]),
    ];
    let song = one(song("Harbour", "", &words, &versions.concat()).as_bytes());
    assert_eq!(
        groups(&song),
        [named("verse 1", &["Boats / Лодки", "Morning / Утро"]), named("chorus 1", &["Hold us / Держи нас"])]
    );
    assert_eq!(left(&song, LeftKind::Chords).0, 1);
    assert_eq!(left(&song, LeftKind::Languages), (1, vec!["de"]));
}

#[test]
fn a_song_is_read_in_the_encoding_it_names_and_never_guessed() {
    let xml = |encoding: &str, words: &[u8]| {
        let head = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><song><title>Light over the bay</title>");
        [head.as_bytes(), b"<lyrics><section><lyrics>", words, b"</lyrics></section></lyrics></song>"].concat()
    };
    // "Свет" among far more plain letters.
    let old = [0xD1, 0xE2, 0xE5, 0xF2];
    assert_eq!(groups(&one(&xml("Windows-1251", &old))), [named("", &["Свет"])]);
    assert_eq!(groups(&one(&xml("windows-1252", b"Caf\xE9"))), [named("", &["Café"])]);
    assert_eq!(one(&xml("windows-1250", &old)).song.unwrap_err(), NoWords::Letters);
    assert_eq!(one(&xml("UTF-8", &old)).song.unwrap_err(), NoWords::Letters);
}

#[test]
fn a_song_that_cannot_come_says_why_and_the_others_come() {
    let good = song("Harbour", "", &[("", "Boats")], "");
    let empty = song("Empty", "", &[("Verse 1", "G D")], "");
    let sections = vec![("", "a"); MOST_SLIDES + 1];
    let long = song("Long", "", &sections, "");
    let untitled = song("", "", &[("", "Boats")], "");
    let zip = pack(&[
        ("Cut.xml", b"<song><title>Cut"),
        ("Empty.xml", empty.as_bytes()),
        ("Long.xml", long.as_bytes()),
        ("Entity.xml", b"<!DOCTYPE a [<!ENTITY b \"c\">]><song>&b;</song>"),
        ("Page.xml", b"<html/>"),
        ("notes.txt", b"Buy lamps"),
        ("../songs/Quay.XML", untitled.as_bytes()),
        ("Harbour.xml", good.as_bytes()),
    ]);
    let all = read(&zip).unwrap();
    let songs: Vec<_> = all
        .iter()
        .filter_map(|thing| match thing {
            Carried::Song(song) => Some((song.title.as_str(), song.song.as_ref().err().copied())),
            _ => None,
        })
        .collect();
    use NoWords::{Damaged, Empty, TooLong};
    assert_eq!(
        songs,
        [
            ("Cut", Some(Damaged)),
            ("Empty", Some(Empty)),
            ("Long", Some(TooLong)),
            ("Entity", Some(Damaged)),
            ("Page", Some(Damaged)),
            ("Quay", None),
            ("Harbour", None),
        ]
    );
    let Some(Carried::Left(left)) = all.last() else { panic!("{all:?}") };
    assert_eq!((left.kind, left.count, left.names.as_slice()), (LeftKind::Unknown, 1, &["notes.txt".to_owned()][..]));
}

#[test]
fn a_pack_cut_short_or_changed_is_an_error_or_a_damaged_song() {
    let pack = small();
    assert_eq!(read(&pack).unwrap().len(), 3);
    for end in 0..pack.len() {
        assert!(read(&pack[..end]).is_err(), "cut at {end}");
    }
    let mut damaged = false;
    for at in 0..pack.len() {
        let mut bytes = pack.clone();
        bytes[at] ^= 0x55;
        let all = read(&bytes).unwrap_or_default();
        damaged |= all.len() == 3
            && all.iter().any(|thing| matches!(thing, Carried::Song(song) if song.song == Err(NoWords::Damaged)));
    }
    assert!(damaged, "a damaged song is said, and the others come");
}

#[test]
fn a_stop_ends_it() {
    let given = std::cell::Cell::new(0);
    read_song_pack(&small(), &part, &|| given.get() == 2, &mut |_| given.set(given.get() + 1)).unwrap();
    assert_eq!(given.get(), 2);
}
