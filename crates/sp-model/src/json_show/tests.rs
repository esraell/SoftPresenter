//! Songs written for these tests, in the form the format's page gives.

use serde_json::json;

use super::*;
use crate::carried::LeftBehind;

fn read(value: &Value) -> CarriedSong {
    read_json_show(&value.to_string(), "Harbour.show", "Harbour").unwrap()
}

fn words(text: &str) -> Value {
    json!({ "type": "text", "lines": [{ "text": [{ "value": text, "style": "font-size:100px;" }] }] })
}

/// A slide that begins a part, with one box of words.
fn slide(group: &str, text: &str) -> Value {
    json!({ "group": group, "items": [words(text)] })
}

/// A song of these slides, shown in this order.
fn shown(slides: Value, order: &[&str]) -> Value {
    let order: Vec<Value> = order.iter().map(|id| json!({ "id": id })).collect();
    json!({
        "name": "Harbour",
        "settings": { "activeLayout": "one" },
        "slides": slides,
        "layouts": { "one": { "name": "Default", "slides": order } }
    })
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

/// Each order's name and the names of the groups it has; the chosen one is checked to be first.
fn orders(song: &CarriedSong) -> Vec<(&str, Vec<&str>)> {
    let song = song.song.as_ref().unwrap();
    assert_eq!(song.arrangement, song.arrangements.first().map(|order| order.id));
    let name = |id| song.groups.iter().find(|group| group.id == id).unwrap().name.as_str();
    let named = |order: &Arrangement| order.groups.iter().map(|id| name(*id)).collect();
    song.arrangements.iter().map(|order| (order.name.as_str(), named(order))).collect()
}

fn left(kind: LeftKind, count: usize, names: &[&str]) -> LeftBehind {
    LeftBehind { kind, count, names: names.iter().map(|name| (*name).to_owned()).collect() }
}

/// A song with everything the format's page names, and something it doesn't.
fn everything() -> Value {
    json!({
        "name": "Тихая гавань",
        "category": "hymns",
        "settings": { "activeLayout": "full", "template": "big" },
        "timestamps": { "created": 1, "modified": 2, "used": null },
        "meta": {
            "number": "412", "title": "Quiet Harbour", "artist": "The Harbour Choir", "author": "A. Writer",
            "composer": "B. Composer", "publisher": "", "copyright": "© 1987 Harbour Press", "CCLI": 1234567,
            "year": "", "key": "G", "tune": "Pier"
        },
        "slides": {
            "a": {
                "group": "Verse", "color": "#5825f5",
                "settings": { "color": "#101010", "resolution": { "width": 960, "height": 540 } },
                "children": ["b", "gone"],
                "notes": " Softly ",
                "items": [
                    {
                        "type": "text", "align": "", "style": "top:10px;",
                        "lines": [
                            { "align": "", "text": [{ "value": "Boats at ", "style": "" }, { "value": "rest" }] },
                            { "text": [{ "value": "beside  the wall" }], "chords": [{ "key": "G" }] }
                        ]
                    },
                    { "type": "text", "language": "ru", "lines": [{ "text": [{ "value": "Лодки спят" }] }] },
                    {
                        "type": "text", "style": "top:270px;left:0px;height:270px;width:480px;",
                        "lines": [{ "text": [{ "value": "Page 9", "style": "color:red;font-size:20px;" }] }]
                    },
                    { "type": "dial" }
                ]
            },
            "b": { "group": null, "color": null, "settings": {}, "notes": "", "items": [words("Lamps along the pier")] },
            "c": slide("Chorus", "Harbour, hold us")
        },
        "layouts": {
            "brief": { "name": "Short", "notes": "", "slides": [{ "id": "c", "background": "two" }] },
            "full": {
                "name": "Default", "notes": "Stand",
                "slides": [
                    { "id": "a", "background": "sea", "overlays": ["logo"], "sparkle": true },
                    { "id": "c", "background": "inside", "audio": ["bell", "rain"], "actions": { "x": 1 } },
                    { "id": "a", "background": "sea" },
                    { "id": "nowhere" }
                ]
            }
        },
        "media": {
            "sea": { "path": "/Pictures/Sea.jpg", "name": "Sea.jpg", "blur": 3 },
            "two": { "path": "Two.mp4", "name": "Two" },
            "inside": { "path": "data:image/png;base64,AAAA", "name": "Inside" },
            "spare": { "path": "Spare.jpg", "name": "Spare" }
        }
    })
}

#[test]
fn everything_in_a_song_comes_or_is_counted() {
    let song = read(&everything());
    assert_eq!((song.key.as_str(), song.title.as_str()), ("Harbour.show", "Тихая гавань"));
    assert_eq!(
        slides(&song),
        [
            ("Verse", "Boats at rest\nbeside the wall", "Лодки спят"),
            ("Verse", "Lamps along the pier", ""),
            ("Chorus", "Harbour, hold us", ""),
        ]
    );
    assert_eq!(orders(&song), [("Default", vec!["Verse", "Chorus", "Verse"]), ("Short", vec!["Chorus"])]);
    let made = song.song.as_ref().unwrap();
    let copyright = &made.copyright;
    assert_eq!((copyright.artist.as_str(), copyright.author.as_str()), ("The Harbour Choir", "A. Writer, B. Composer"));
    assert_eq!((copyright.year.as_str(), copyright.publisher.as_str()), ("1987", "Harbour Press"));
    assert_eq!(copyright.ccli_song, "1234567");

    let first = &made.groups[0].slides[0];
    assert_eq!(first.notes.as_deref(), Some("Softly"));
    // The third box keeps its place and its size of type, on a slide twice as large.
    let other = &first.objects[2];
    assert_eq!((&other.role, other.frame), (&None, Some(crate::SlideRect { x: 0.0, y: 540.0, w: 960.0, h: 540.0 })));
    let ObjectKind::Text { text, style, .. } = &other.kind else { panic!("{other:?}") };
    assert_eq!((text.as_str(), style.size), ("Page 9", Some(40.0)));

    let sea = CarriedFile { path: "/Pictures/Sea.jpg".into(), name: "Sea.jpg".to_owned(), looping: false };
    let two = CarriedFile { path: "Two.mp4".into(), name: "Two".to_owned(), looping: false };
    assert_eq!(song.behind, [(first.id, sea), (made.groups[1].slides[0].id, two)]);
    assert_eq!(
        song.left,
        [
            left(LeftKind::Sounds, 2, &[]),
            // The picture inside the file, and the one no slide has.
            left(LeftKind::Media, 2, &["Inside", "Spare"]),
            left(LeftKind::Boxes, 2, &["dial"]),
            left(LeftKind::Chords, 1, &[]),
            // The category, the other title, the number, the tune and the layout's notes.
            left(LeftKind::Notes, 5, &[]),
            left(LeftKind::Actions, 1, &[]),
            left(LeftKind::Looks, 2, &[]),
            left(LeftKind::Unknown, 5, &["sparkle", "chords", "children", "slides", "blur"]),
        ]
    );
}

#[test]
fn one_layout_in_the_written_order_is_no_order_of_its_own() {
    let parts = json!({ "a": slide("Verse", "One"), "b": slide("Chorus", "All") });
    assert!(orders(&read(&shown(parts.clone(), &["a", "b"]))).is_empty());
    assert_eq!(
        orders(&read(&shown(parts.clone(), &["b", "a", "b"]))),
        [("Default", vec!["Chorus", "Verse", "Chorus"])]
    );
    // A part the layout doesn't show comes, and isn't sung.
    let brief = read(&shown(parts.clone(), &["b"]));
    assert_eq!(slides(&brief), [("Chorus", "All", ""), ("Verse", "One", "")]);
    assert_eq!(orders(&brief), [("Default", vec!["Chorus"])]);
    // No layout at all: the slides as they are.
    assert_eq!(slides(&read(&json!({ "slides": parts }))).len(), 2);
}

#[test]
fn slides_that_name_each_other_come_once_each() {
    let circle = json!({
        "a": { "group": "Verse", "children": ["b", "b", "a"], "items": [words("One")] },
        "b": { "children": ["a"], "items": [words("Two")] }
    });
    let song = read(&json!({ "slides": circle }));
    assert_eq!(slides(&song), [("Verse", "One", ""), ("Verse", "Two", ""), ("Verse", "One", "")]);
}

#[test]
fn a_song_without_words_or_with_broken_letters_says_why() {
    let pictures = json!({ "a": { "group": "Verse", "notes": "Only notes", "items": [{ "type": "dial" }] } });
    assert_eq!(read(&shown(pictures, &["a"])).song, Err(NoWords::Empty));
    let broken = json!({ "a": slide("Verse", "Bro\u{fffd}ken") });
    assert_eq!(read(&shown(broken, &["a"])).song, Err(NoWords::Letters));
}

#[test]
fn a_file_that_is_no_such_object_is_a_form_not_known() {
    let song = shown(json!({ "a": slide("Verse", "One") }), &["a"]);
    for other in [json!(["id", song]), json!({ "name": "No slides" }), json!({ "slides": [] }), json!("text")] {
        assert_eq!(read_json_show(&other.to_string(), "", "").unwrap_err(), Reason::UnknownForm, "{other}");
    }
    assert_eq!(read_json_show("{ slides: {} }", "", "").unwrap_err(), Reason::DocumentDamaged);
    assert!(begins_as_json_show(&everything().to_string()));
    assert!(!begins_as_json_show(&json!(["id", everything()]).to_string()));
    assert!(!begins_as_json_show("{ \"slides\": {} }"));
}

#[test]
fn files_made_to_hold_up_the_reader_are_refused() {
    let refused = |text: &str| read_json_show(text, "", "").unwrap_err();
    assert_eq!(refused(&format!("[{}0]", "0,".repeat(MOST_VALUES))), Reason::DocumentTooLarge);
    assert_eq!(refused(&"[".repeat(100_000)), Reason::DocumentDamaged);
    // A thousand parts that each go on with the same few slides.
    let mut many = Fields::new();
    let children: Vec<String> = (0..10).map(|at| format!("child {at}")).collect();
    for child in &children {
        many.insert(child.clone(), slide("", "Again"));
    }
    for at in 0..1_000 {
        many.insert(format!("part {at}"), json!({ "children": children, "items": [words("One")] }));
    }
    assert_eq!(read(&json!({ "slides": many })).song, Err(NoWords::TooLong));
    let mut long = Fields::new();
    long.insert("child".to_owned(), slide("", &"a".repeat(MOST_TEXT / 3)));
    for at in 0..4 {
        long.insert(format!("part {at}"), json!({ "children": ["child"], "items": [words("One")] }));
    }
    assert_eq!(read(&json!({ "slides": long })).song, Err(NoWords::TooLong));
}

#[test]
fn what_is_past_the_limits_is_cut_and_counted() {
    let boxes: Vec<Value> = (0..MOST_BOXES + 2).map(|_| words("One")).collect();
    let mut song = shown(json!({ "a": { "group": "Verse", "items": boxes } }), &["a"; MOST_IN_ORDER + 3]);
    for at in 0..MOST_LAYOUTS {
        song["layouts"][format!("more {at}")] = json!({ "slides": [{ "id": "a" }] });
    }
    let song = read(&song);
    assert_eq!(song.left, [left(LeftKind::Cut, 2 + 3 + 1, &[])]);
    let made = song.song.unwrap();
    assert_eq!(made.arrangements.len(), MOST_LAYOUTS);
    assert_eq!((made.arrangements[0].name.as_str(), made.arrangements[0].groups.len()), ("Default", MOST_IN_ORDER));
    assert_eq!(made.arrangements[1].name, AS_SUNG);
}

#[test]
fn no_cut_and_no_changed_byte_makes_the_reader_panic() {
    let text = everything().to_string();
    let bytes = text.as_bytes();
    for at in 0..bytes.len() {
        let cut = String::from_utf8_lossy(&bytes[..at]);
        assert_eq!(read_json_show(&cut, "", "").unwrap_err(), Reason::DocumentDamaged, "cut at {at}");
        for other in [b'"', b'{', b'}', b'[', b']', b',', b'0', b' ', 0xff] {
            let mut changed = bytes.to_vec();
            changed[at] = other;
            let _ = read_json_show(&String::from_utf8_lossy(&changed), "", "");
        }
    }
}
