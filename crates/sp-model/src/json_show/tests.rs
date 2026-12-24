//! Songs written for these tests, in the form the format's page gives and in the one the program
//! saves.

use serde_json::json;

use super::*;
use crate::carried::LeftBehind;

fn names(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn try_read(text: &str) -> Result<CarriedSong, Reason> {
    read_json_show(text, "Harbour.show", "Harbour", &names, &|| false)
}

fn read(value: &Value) -> CarriedSong {
    try_read(&value.to_string()).unwrap()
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
    serde_json::from_str(EVERYTHING).unwrap()
}

const EVERYTHING: &str = r##"{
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
        "b": {
            "group": null, "color": null, "settings": {}, "notes": "",
            "items": [{ "lines": [{ "text": [{ "value": "Lamps along the pier" }] }] }]
        },
        "c": { "group": "Chorus", "items": [{ "lines": [{ "text": [{ "value": "Harbour, hold us" }] }] }] }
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
}"##;

#[test]
fn everything_in_a_song_comes_or_is_counted() {
    let song = read(&everything());
    assert_eq!((song.key.as_str(), song.title.as_str()), ("Harbour.show", "Тихая гавань"));
    assert_eq!(
        slides(&song),
        [
            ("verse", "Boats at rest\nbeside the wall", "Лодки спят"),
            ("verse", "Lamps along the pier", ""),
            ("chorus", "Harbour, hold us", ""),
        ]
    );
    assert_eq!(orders(&song), [("Default", vec!["verse", "chorus", "verse"]), ("Short", vec!["chorus"])]);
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

    let sea = CarriedFile { path: "/Pictures/Sea.jpg".into(), other: None, name: "Sea.jpg".to_owned(), looping: false };
    let two = CarriedFile { path: "Two.mp4".into(), other: None, name: "Two".to_owned(), looping: false };
    assert_eq!(song.behind, [(first.id, sea), (made.groups[1].slides[0].id, two)]);
    assert_eq!(
        song.left,
        [
            left(LeftKind::Sounds, 2, &[]),
            // The picture inside the file, and the one no slide has.
            left(LeftKind::Media, 2, &["Inside", "Spare"]),
            left(LeftKind::Boxes, 2, &["dial"]),
            left(LeftKind::Chords, 2, &[]),
            // The category, the other title, the number, the tune and the layout's notes.
            left(LeftKind::Notes, 5, &[]),
            left(LeftKind::Actions, 1, &[]),
            left(LeftKind::Looks, 2, &[]),
            left(LeftKind::Unknown, 4, &["sparkle", "children", "slides", "blur"]),
        ]
    );
}

#[test]
fn one_layout_in_the_written_order_is_no_order_of_its_own() {
    let parts = json!({ "a": slide("Verse", "One"), "b": slide("Chorus", "All") });
    assert!(orders(&read(&shown(parts.clone(), &["a", "b"]))).is_empty());
    assert_eq!(
        orders(&read(&shown(parts.clone(), &["b", "a", "b"]))),
        [("Default", vec!["chorus", "verse", "chorus"])]
    );
    // A part the layout doesn't show comes, and isn't sung.
    let brief = read(&shown(parts.clone(), &["b"]));
    assert_eq!(slides(&brief), [("chorus", "All", ""), ("verse", "One", "")]);
    assert_eq!(orders(&brief), [("Default", vec!["chorus"])]);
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
    assert_eq!(slides(&song), [("verse", "One", ""), ("verse", "Two", ""), ("verse", "One", "")]);
}

#[test]
fn a_song_without_words_or_with_broken_letters_says_why() {
    let pictures = json!({ "a": { "group": "Verse", "notes": "Only notes", "items": [{ "type": "dial" }] } });
    assert_eq!(read(&shown(pictures, &["a"])).song, Err(NoWords::Empty));
    let broken = json!({ "a": slide("Verse", "Bro\u{fffd}ken") });
    assert_eq!(read(&shown(broken, &["a"])).song, Err(NoWords::Letters));
}

/// A song as the program saves it: a list of its id and the show, with what the format's page
/// doesn't say.
fn saved() -> Value {
    serde_json::from_str(SAVED).unwrap()
}

const SAVED: &str = r#"["abc123", {
    "name": "Harbour", "private": false, "category": "hymns", "quickAccess": { "tags": ["sea"] },
    "settings": { "activeLayout": "main", "template": null, "customAction": "" },
    "timestamps": { "created": 1, "modified": null, "used": null },
    "meta": {},
    "slides": {
        "a": {
            "group": "verse", "globalGroup": "verse", "locked": true, "children": ["a2"],
            "settings": { "backgroundImage": "/Pictures/Pier.jpg" },
            "items": [{
                "type": "text", "textFit": "shrinkToFit", "autoFontSize": 80, "clickReveal": true,
                "scrolling": { "type": "none" },
                "lines": [{
                    "align": "", "text": [{ "value": "Boats at rest", "style": "" }],
                    "chords": [{ "id": "c", "pos": 0, "key": "G" }]
                }]
            }]
        },
        "a2": { "group": null, "items": [{ "list": { "items": [{ "text": "Lamps" }, { "text": "Ropes" }] } }] },
        "b": {
            "group": "", "globalGroup": "verse",
            "items": [{ "lines": [{ "align": "", "text": [{ "value": "Morning", "style": "" }], "chords": [] }] }]
        },
        "c": {
            "group": "Quiet part", "globalGroup": "chorus",
            "items": [
                { "lines": [{ "text": [{ "value": "Hold us" }] }] },
                {
                    "type": "media", "src": "/Pictures/Tide.mp4", "loop": true, "muted": true,
                    "style": "left:0;top:540px;width:960px;height:540px;"
                },
                { "type": "camera" }, { "type": "clock" }, { "type": "web" }
            ]
        }
    },
    "layouts": {
        "main": {
            "name": "Main",
            "slides": [
                { "id": "a", "nextTimer": 8, "children": { "a2": { "disabled": true } } },
                { "id": "c", "background": "sky", "transition": { "type": "fade" } },
                { "id": "b", "disabled": true },
                { "id": "c", "background": "live" }
            ]
        },
        "other": {
            "name": "Other",
            "slides": [{ "id": "b", "actions": { "slideActions": [{}, {}], "slide_shortcut": { "key": "x" } } }]
        }
    },
    "media": {
        "sky": { "path": "/Videos/Sky.mp4", "name": "Sky", "type": "video", "loop": true, "muted": true },
        "live": { "id": "cam", "name": "Camera 1", "type": "camera" },
        "bell": { "path": "/Music/Bell.mp3", "name": "Bell", "type": "audio" }
    }
}]"#;

#[test]
fn a_song_as_the_program_saves_it_comes_with_its_slides_switched_off_and_timed() {
    let song = read(&saved());
    assert_eq!((song.key.as_str(), song.title.as_str()), ("abc123", "Harbour"), "its own id");
    assert_eq!(
        slides(&song),
        [
            ("verse 1", "Boats at rest", ""),
            ("verse 1", "Lamps\nRopes", ""),
            ("Quiet part", "Hold us", ""),
            ("verse 2", "Morning", ""),
        ]
    );
    let made = song.song.as_ref().unwrap();
    let all: Vec<&Slide> = made.groups.iter().flat_map(|group| &group.slides).collect();
    assert_eq!(all.iter().map(|slide| slide.enabled).collect::<Vec<_>>(), [true, false, true, false]);
    assert_eq!(all.iter().map(|slide| slide.advance).collect::<Vec<_>>(), [Some(8.0), None, None, None]);
    let file = |path: &str, name: &str, looping| CarriedFile {
        path: path.into(),
        other: None,
        name: name.to_owned(),
        looping,
    };
    assert_eq!(
        song.behind,
        [(all[0].id, file("/Pictures/Pier.jpg", "Pier.jpg", false)), (all[2].id, file("/Videos/Sky.mp4", "Sky", true)),]
    );
    let shown = &all[2].objects[1];
    assert_eq!(shown.frame, Some(SlideRect { x: 0.0, y: 540.0, w: 960.0, h: 540.0 }));
    assert_eq!(song.boxes, [(shown.id, file("/Pictures/Tide.mp4", "Tide.mp4", true))]);
    assert_eq!(
        song.left,
        [
            left(LeftKind::Cameras, 1, &[]),
            left(LeftKind::Timers, 1, &[]),
            left(LeftKind::WebPages, 1, &[]),
            // A sound no slide plays.
            left(LeftKind::Sounds, 1, &["Bell"]),
            // The camera behind the chorus the second time, where it has a video.
            left(LeftKind::Media, 1, &[]),
            left(LeftKind::Playback, 2, &[]),
            left(LeftKind::Movement, 2, &[]),
            left(LeftKind::Chords, 1, &[]),
            left(LeftKind::Notes, 2, &[]),
            left(LeftKind::Shortcuts, 1, &[]),
            left(LeftKind::Actions, 2, &[]),
            // The second verse, switched off in the chosen layout and on in the other.
            left(LeftKind::Unknown, 1, &["disabled"]),
        ]
    );
}

#[test]
fn a_file_that_is_no_such_object_is_refused() {
    let song = shown(json!({ "a": slide("Verse", "One") }), &["a"]);
    for other in [json!([song]), json!({ "name": "No slides" }), json!({ "slides": [] }), json!("text"), json!([])] {
        assert_eq!(try_read(&other.to_string()).unwrap_err(), Reason::DocumentDamaged, "{other}");
    }
    assert_eq!(try_read("{ slides: {} }").unwrap_err(), Reason::DocumentDamaged);
    assert!(begins_as_json_show(&everything().to_string()));
    assert!(begins_as_json_show(&saved().to_string()));
    assert!(!begins_as_json_show("{ \"slides\": {} }"));
}

#[test]
fn a_field_that_holds_no_ccli_number_gives_none_and_is_said() {
    let read = |ccli: &str| {
        let mut show = shown(json!({ "a": slide("verse", "Boats") }), &["a"]);
        show["meta"] = json!({ "CCLI": ccli });
        let song = read(&show);
        (song.song.unwrap().copyright.ccli_song, song.left)
    };
    assert_eq!(read("CCLI 1234567"), ("1234567".to_owned(), Vec::new()));
    assert_eq!(read("Public domain 1772"), (String::new(), vec![left(LeftKind::Notes, 1, &[])]));
}

#[test]
fn files_made_to_hold_up_the_reader_are_refused() {
    let refused = |text: &str| try_read(text).unwrap_err();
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
    let objects = format!("[{}0]", "{\"a\":{}},".repeat(MOST_OBJECTS / 2 + 1));
    assert_eq!(refused(&objects), Reason::DocumentTooLarge);
}

/// A song of `parts` parts that each go on with this one slide.
fn shared(child: Value, parts: usize) -> Value {
    let mut slides = Fields::new();
    slides.insert("child".to_owned(), child);
    for at in 0..parts {
        slides.insert(format!("part {at}"), json!({ "children": ["child"] }));
    }
    json!({ "slides": slides })
}

#[test]
fn empty_lines_and_spaces_weigh_as_they_are_copied() {
    let lines = [json!([words("a")["lines"][0]]), json!(vec![0; 90_000]), json!([words("b")["lines"][0]])];
    let lines: Vec<Value> = lines.iter().flat_map(|some| some.as_array().unwrap().clone()).collect();
    let empty = json!({ "items": [{ "lines": lines }] });
    assert_eq!(read(&shared(empty.clone(), 100)).song, Err(NoWords::TooLong));
    assert!(read(&shared(empty, 10)).song.is_ok());
    let spaces = slide("", &format!("a{}b", " ".repeat(50_000)));
    assert_eq!(read(&shared(spaces, 100)).song, Err(NoWords::TooLong));
}

#[test]
fn numbers_weigh_as_the_text_they_become() {
    // Some five megabytes of text, on one slide that nothing copies.
    let numbers = vec![json!({ "value": 1e15 }); 300_000];
    let slides = json!({ "a": { "items": [{ "lines": [{ "text": numbers }] }] } });
    assert_eq!(read(&json!({ "slides": slides })).song, Err(NoWords::TooLong));
}

#[test]
fn a_path_on_another_computer_is_counted_and_not_handed_on() {
    let mut song = shown(json!({ "a": slide("Verse", "One") }), &["a"]);
    song["slides"]["a"]["settings"] = json!({ "backgroundImage": "\\\\server\\share\\Sea.jpg" });
    song["slides"]["a"]["items"] = json!([words("One"), { "type": "media", "src": "//server/share/Pier.jpg" }]);
    let song = read(&song);
    assert!(song.behind.is_empty() && song.boxes.is_empty());
    assert_eq!(song.left, [left(LeftKind::Media, 2, &[])]);
}

#[test]
fn a_year_that_isnt_the_copyright_lines_stands_and_the_other_is_counted() {
    let mut song = shown(json!({ "a": slide("Verse", "One") }), &["a"]);
    song["meta"] = json!({ "copyright": "© 1987 Harbour Press", "year": "1990" });
    let song = read(&song);
    let copyright = &song.song.as_ref().unwrap().copyright;
    assert_eq!((copyright.year.as_str(), copyright.publisher.as_str()), ("1990", "Harbour Press"));
    assert_eq!(song.left, [left(LeftKind::Notes, 1, &[])]);
}

#[test]
fn words_written_from_right_to_left_come_as_they_are() {
    let words = "אור הבוקר (2)\nسلام على البحر\n\u{200f}שלום, world";
    let lines: Vec<Value> = words.lines().map(|line| json!({ "text": [{ "value": line }] })).collect();
    let song = read(&shown(json!({ "a": { "group": "בית", "items": [{ "lines": lines }] } }), &["a"]));
    assert_eq!(slides(&song), [("בית", words, "")]);
    assert!(song.left.is_empty());
}

#[test]
fn a_song_has_so_many_boxes_and_their_paths_weigh() {
    let picture = |path: &str| json!({ "type": "media", "src": path });
    let mut boxes = vec![picture("/Sea.jpg"); MOST_BOXES - 1];
    boxes.push(words("One"));
    assert_eq!(read(&shared(json!({ "items": boxes }), 60)).song, Err(NoWords::TooLong));
    let long = picture(&"a".repeat(LONGEST_PATH));
    assert_eq!(read(&shared(json!({ "items": [words("One"), long, long] }), 600)).song, Err(NoWords::TooLong));
    let song = read(&shared(json!({ "items": [words("One"), long] }), 3));
    let made = song.song.unwrap();
    // Each copy has boxes of its own, each with its file.
    let mut ids: Vec<Uuid> = song.boxes.iter().map(|(id, _)| *id).collect();
    let on_slides = made.groups.iter().map(|group| group.slides[1].objects[1].id).collect::<Vec<_>>();
    assert_eq!(ids, on_slides);
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

#[test]
fn a_long_list_of_children_shown_over_and_over_is_followed_so_far() {
    let children: Vec<String> = (0..60_000).map(|at| format!("gone {at}")).collect();
    let slides = json!({ "a": { "group": "Verse", "children": children, "items": [words("One")] } });
    let mut song = shown(slides, &["a"; MOST_IN_ORDER]);
    for at in 0..MOST_LAYOUTS - 1 {
        song["layouts"][format!("more {at}")] = song["layouts"]["one"].clone();
    }
    let started = std::time::Instant::now();
    let song = read(&song);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    // One for each layout: its showings past the most followed.
    assert_eq!(song.left[0].kind, LeftKind::Cut);
    // A slide many parts share is read once, so what it has is counted once.
    let counted = shared(json!({ "items": [words("One"), { "type": "camera" }] }), 5);
    assert_eq!(read(&counted).left, [left(LeftKind::Cameras, 1, &[])]);
}

#[test]
fn a_stop_is_asked_for_at_each_part() {
    let asked = std::cell::Cell::new(0);
    let until = || {
        asked.set(asked.get() + 1);
        asked.get() > 3
    };
    let song = shared(slide("", "One"), 100).to_string();
    let song = read_json_show(&song, "", "", &names, &until).unwrap();
    assert!(song.song.is_err());
    assert_eq!(asked.get(), 4, "nothing more is made");
}

#[test]
fn broken_letters_anywhere_and_details_of_other_kinds_are_said() {
    let one = json!({ "a": slide("Verse", "One") });
    let mut author = shown(one.clone(), &["a"]);
    author["meta"] = json!({ "author": "Мир\u{fffd}" });
    assert_eq!(read(&author).song, Err(NoWords::Letters));
    let mut notes = shown(one.clone(), &["a"]);
    notes["slides"]["a"]["notes"] = json!("\u{fffd}");
    assert_eq!(read(&notes).song, Err(NoWords::Letters));
    let mut other = shown(one, &["a"]);
    other["meta"] = json!({ "author": ["One", "Two"], "artist": "a".repeat(5_000) });
    other["slides"]["a"]["items"] =
        json!([{ "lines": [{ "text": [{ "value": 7 }, { "value": [1] }] }], "list": { "items": [{ "text": "x" }] } }]);
    let song = read(&other);
    assert_eq!(slides(&song), [("verse", "7", "")]);
    assert_eq!(song.song.as_ref().unwrap().copyright.artist.len(), 1_000);
    let left = song.left.iter().map(|left| (left.kind, left.count)).collect::<Vec<_>>();
    assert_eq!(left, [(LeftKind::Boxes, 1), (LeftKind::Cut, 1), (LeftKind::Unknown, 2)]);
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
    for text in [everything().to_string(), saved().to_string()] {
        let bytes = text.as_bytes();
        for at in 0..bytes.len() {
            let cut = String::from_utf8_lossy(&bytes[..at]);
            assert_eq!(try_read(&cut).unwrap_err(), Reason::DocumentDamaged, "cut at {at}");
            for other in [b'"', b'{', b'}', b'[', b']', b',', b'0', b' ', 0xff] {
                let mut changed = bytes.to_vec();
                changed[at] = other;
                let _ = try_read(&String::from_utf8_lossy(&changed));
            }
        }
    }
}
