//! A service written for these tests, in the form the program saves.

use std::cell::Cell;
use std::io::Write;

use serde_json::json;

use super::*;
use crate::carried::LeftBehind;

fn names(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn read(bytes: &[u8]) -> Result<Vec<Carried>, Reason> {
    let mut all = Vec::new();
    read_json_project(bytes, "Sunday", &names, &|| false, &mut |thing| all.push(thing))?;
    Ok(all)
}

fn show(name: &str, words: &str) -> Value {
    let items = json!([{ "lines": [{ "text": [{ "value": words }] }] }]);
    json!({ "name": name, "slides": { "a": { "group": "Verse", "items": items } }, "layouts": {} })
}

const SERVICE: &str = r##"{
    "project": {
        "id": "p1", "name": "Утро", "created": 1700000000, "modified": 1760000000000, "parent": "/", "used": 5,
        "shows": [
            { "id": "one", "layout": "short" },
            { "id": "words", "type": "section", "name": "Words", "notes": "Stand", "color": "#ffffff" },
            { "id": "gone", "type": "show", "name": "Not Here" },
            { "id": "/Pictures/Sea.jpg", "type": "image", "name": "Sea" },
            { "id": "C:\\Videos\\Tide.mp4", "type": "video", "loop": true, "muted": true },
            { "id": "/Music/Bell.mp3", "type": "audio", "name": "Bell" },
            { "id": "logo", "type": "overlay", "name": "Logo" },
            { "id": "dial", "type": "dial", "name": "Dial", "spin": 2 },
            { "id": "two", "name": "Second", "layout": "gone" }
        ]
    },
    "parentFolder": "2026",
    "shows": {
        "one": {
            "name": "Harbour", "category": "c1", "settings": { "activeLayout": "full" },
            "slides": {
                "a": { "group": "Verse", "items": [{ "lines": [{ "text": [{ "value": "Boats at rest" }] }] }] },
                "b": { "group": "Chorus", "items": [{ "lines": [{ "text": [{ "value": "Hold us" }] }] }] }
            },
            "layouts": {
                "full": { "name": "Full", "slides": [{ "id": "a" }, { "id": "b" }] },
                "short": { "name": "Short", "slides": [{ "id": "b" }] }
            }
        },
        "two": { "name": "", "slides": { "a": { "items": [{ "lines": [{ "text": [{ "value": "Morning" }] }] }] } } },
        "empty": {}
    },
    "categories": { "c1": { "name": "Hymns" } },
    "overlays": { "logo": { "name": "Logo", "items": [] } },
    "files": ["/Pictures/Sea.jpg"],
    "extra": true
}"##;

fn zipped(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn left(kind: LeftKind, count: usize, names: &[&str]) -> Carried {
    Carried::Left(LeftBehind { kind, count, names: names.iter().map(|name| (*name).to_owned()).collect() })
}

#[test]
fn a_service_comes_with_its_songs_first_and_each_kind_of_item() {
    let all = read(SERVICE.as_bytes()).unwrap();
    let [Carried::Song(empty), Carried::Song(one), Carried::Song(two), Carried::Playlist(playlist), rest @ ..] =
        all.as_slice()
    else {
        panic!("{all:?}")
    };
    assert_eq!((one.key.as_str(), one.title.as_str(), one.library.as_deref()), ("one", "Harbour", Some("Hymns")));
    assert!(one.left.is_empty(), "{:?}", one.left);
    assert_eq!((two.key.as_str(), two.title.as_str()), ("two", "Second"), "its name in the list");
    assert_eq!(two.song.as_ref().unwrap().title, "Second");
    assert_eq!((empty.title.as_str(), &empty.song), ("empty", &Err(NoWords::Missing)));

    let song = |key: &str, title: &str, order: Option<&str>| CarriedItem::Song {
        key: key.to_owned(),
        title: title.to_owned(),
        arrangement: order.map(str::to_owned),
    };
    let media = |path: &str, name: &str, looping| {
        CarriedItem::Media(CarriedFile { path: path.into(), other: None, name: name.to_owned(), looping })
    };
    assert_eq!((playlist.name.as_str(), playlist.when), ("Утро", Some(1_760_000_000)));
    assert_eq!(playlist.folders, ["2026"]);
    assert_eq!(
        playlist.items,
        [
            song("one", "Harbour", Some("Short")),
            CarriedItem::Heading("Words".to_owned()),
            song("gone", "Not Here", None),
            media("/Pictures/Sea.jpg", "Sea", false),
            media("C:\\Videos\\Tide.mp4", "Tide.mp4", true),
            CarriedItem::Other("Bell".to_owned()),
            CarriedItem::Other("Logo".to_owned()),
            CarriedItem::Other("Dial".to_owned()),
            song("two", "Second", None),
        ]
    );
    assert!(one.song.as_ref().unwrap().arrangements.iter().any(|order| order.name == "Short"));
    assert_eq!(
        rest,
        [
            left(LeftKind::Sounds, 1, &["Bell"]),
            left(LeftKind::Playback, 1, &[]),
            left(LeftKind::Boxes, 2, &["Logo"]),
            left(LeftKind::Notes, 1, &[]),
            left(LeftKind::Looks, 1, &[]),
            left(LeftKind::Unknown, 4, &["spin", "Dial", "Second", "extra"]),
        ]
    );
}

#[test]
fn a_zipped_service_is_read_as_the_plain_one_and_its_files_are_counted() {
    let zip = zipped(&[("Sea.jpg", b"picture"), ("media/Pier.jpg", b"picture"), ("data.json", SERVICE.as_bytes())]);
    let all = read(&zip).unwrap();
    let playlist = |all: &[Carried]| {
        all.iter().find_map(|thing| if let Carried::Playlist(list) = thing { Some(list.clone()) } else { None })
    };
    assert_eq!(playlist(&all), playlist(&read(SERVICE.as_bytes()).unwrap()));
    assert!(all.contains(&left(LeftKind::Media, 2, &["Pier.jpg", "Sea.jpg"])), "{all:?}");
    assert_eq!(read(&zipped(&[("Sea.jpg", b"picture")])).unwrap_err(), Reason::DocumentDamaged);
    let too_much = vec![b' '; LARGEST as usize + 1];
    assert_eq!(read(&zipped(&[("data.json", &too_much)])).unwrap_err(), Reason::DocumentTooLarge);
}

#[test]
fn other_json_is_refused() {
    for other in [json!([1]), json!({ "shows": {} }), json!({ "project": "one" }), show("One", "One")] {
        assert_eq!(read(other.to_string().as_bytes()).unwrap_err(), Reason::DocumentDamaged, "{other}");
    }
    assert!(begins_as_json_project(SERVICE));
    assert!(!begins_as_json_project(&show("One", "One").to_string()));
}

#[test]
fn a_stop_ends_it_after_the_song_under_way() {
    let mut service = json!({ "project": { "shows": [] }, "shows": {} });
    for at in 0..10 {
        service["shows"][format!("{at}")] = show("More", "More");
    }
    let songs = Cell::new(0);
    let stop = || songs.get() == 3;
    read_json_project(service.to_string().as_bytes(), "", &names, &stop, &mut |thing| {
        assert!(matches!(thing, Carried::Song(_)));
        songs.set(songs.get() + 1);
    })
    .unwrap();
    assert_eq!(songs.get(), 3);
}

#[test]
fn small_shows_that_make_large_songs_run_out_of_room() {
    // A thousand parts that each go on with the same slide of 4,000 letters.
    let mut slides = serde_json::Map::new();
    slides
        .insert("child".to_owned(), json!({ "items": [{ "lines": [{ "text": [{ "value": "a".repeat(4_000) }] }] }] }));
    for at in 0..1_000 {
        slides.insert(format!("part {at}"), json!({ "children": ["child"] }));
    }
    let mut service = json!({ "project": { "shows": [] }, "shows": {} });
    for at in 0..30 {
        service["shows"][format!("{at}")] = json!({ "name": "Long", "slides": slides });
    }
    let all = read(service.to_string().as_bytes()).unwrap();
    let refused: Vec<&NoWords> = all
        .iter()
        .filter_map(|thing| if let Carried::Song(song) = thing { song.song.as_ref().err() } else { None })
        .collect();
    // 4,000,000 bytes each, of 64 MB.
    assert_eq!(refused, vec![&NoWords::TooLong; 30 - Room::default().text / 4_000_000]);
}

#[test]
fn boxes_have_their_room_over_all_songs_and_an_items_own_data_is_said() {
    // A hundred parts that each go on with the same slide of forty pictures and a word.
    let mut boxes = vec![json!({ "type": "media", "src": "a.jpg" }); 40];
    boxes.push(json!({ "lines": [{ "text": [{ "value": "One" }] }] }));
    let mut slides = serde_json::Map::new();
    slides.insert("child".to_owned(), json!({ "items": boxes }));
    for at in 0..100 {
        slides.insert(format!("part {at}"), json!({ "children": ["child"] }));
    }
    let item = json!({ "id": "none", "data": { "a": 1 }, "scheduleLength": 5 });
    let mut service = json!({ "project": { "id": "p1", "shows": [item] }, "shows": {} });
    for at in 0..60 {
        service["shows"][format!("{at}")] = json!({ "name": "Many", "slides": slides });
    }
    let all = read(service.to_string().as_bytes()).unwrap();
    let come = all.iter().filter(|thing| matches!(thing, Carried::Song(song) if song.song.is_ok())).count();
    assert_eq!(come, Room::default().boxes / 4_100);
    let [.., Carried::Playlist(playlist), playback, unknown] = all.as_slice() else { panic!() };
    assert_eq!(playlist.id, "p1");
    assert_eq!((playback, unknown), (&left(LeftKind::Playback, 1, &[]), &left(LeftKind::Unknown, 1, &["data"])));
}

#[test]
fn a_long_list_is_cut_and_counted() {
    let items: Vec<Value> = (0..MOST_CARRIED_ITEMS + 2).map(|_| json!({ "id": "one" })).collect();
    let all = read(json!({ "project": { "shows": items } }).to_string().as_bytes()).unwrap();
    let [Carried::Playlist(playlist), cut] = all.as_slice() else { panic!("{all:?}") };
    assert_eq!((playlist.name.as_str(), playlist.items.len()), ("Sunday", MOST_CARRIED_ITEMS));
    assert_eq!(cut, &left(LeftKind::Cut, 2, &[]));
}

#[test]
fn no_cut_and_no_changed_byte_makes_the_reader_panic() {
    for bytes in [SERVICE.as_bytes().to_vec(), zipped(&[("data.json", SERVICE.as_bytes())])] {
        for at in 0..bytes.len() {
            assert!(read(&bytes[..at]).is_err(), "cut at {at}");
            for other in [b'"', b'}', b',', 0, 0xff] {
                let mut changed = bytes.clone();
                changed[at] = other;
                let _ = read(&changed);
            }
        }
    }
}
