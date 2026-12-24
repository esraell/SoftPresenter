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
        ("[Chorus]", "Hold us"),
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
    let sung = one(song("Harbour", "<sequence>V1 C v2 C B</sequence>", &sections, "").as_bytes());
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
