//! Every song and service here is made up for these tests, in the shapes of TimelyChurch's
//! OpenAPI file for its Worship API; none of the words are a real song's.

use std::collections::HashMap;

use sp_model::{Presentation, Role};

use super::plan::{Planned, linked_setlist};
use super::song::{MadeSong, translation_for};
use super::wire::{self, PairReply, Refusal, ServicesReply, Song, SongUse, Translation};
use super::*;
use crate::catalog::{self, Verdict};
use crate::service::Item as PlaylistItem;

/// A church's part of the keys, as TimelyChurch's church 7 has it.
const CHURCH: &str = "church-7";

fn song(value: serde_json::Value) -> Song {
    serde_json::from_value(value).expect("a song reads")
}

/// A two-language song: four sections sent once each, the chorus sung three times, and a
/// Spanish translation with one line nobody translated.
fn two_languages() -> Song {
    song(serde_json::json!({
        "id": 101,
        "title": "Morning Test Song",
        "authors": ["A. Writer", "B. Writer"],
        "ccli_number": "CCLI 0001234",
        "copyright_info": "© 2001 Test Music",
        "key": "G",
        "arrangement": {"id": 1011, "name": "Default", "key": "G", "is_default": true},
        "sections": [
            {"name": "Verse 1", "lines": ["[G]First line of the [D]verse", "Second line of the verse", "",
                                          "Third line after a break", "Fourth line after a break"]},
            {"name": "Chorus", "lines": ["Sing the test chorus", "Sing it once again"]},
            {"name": "Verse 2", "lines": ["Another verse begins", "And it ends here"]},
            {"name": "Bridge", "lines": ["A bridge line"]}
        ],
        "sequence": ["Verse 1", "Chorus", "Verse 2", "Chorus", "Bridge", "Chorus"],
        "translations": [{
            "language": "ES",
            "title": "Canción de prueba",
            "status": "published",
            "sections": [
                {"name": "Verse 1", "lines": ["Primera línea", "Segunda línea", null, "Tercera línea", null]},
                {"name": "Chorus", "lines": ["Canta el coro", "Cántalo otra vez"]},
                {"name": "Verse 2", "lines": [null, null]},
                {"name": "Bridge", "lines": ["Un puente"]}
            ]
        }],
        "updated_at": "2026-11-20T10:00:00Z"
    }))
}

/// The groups' names, and each group's slides as their main words.
fn shape(song: &Presentation) -> Vec<(String, Vec<String>)> {
    song.groups
        .iter()
        .map(|group| {
            let slides =
                group.slides.iter().map(|slide| slide.text_for(&Role::primary()).unwrap_or("").to_owned()).collect();
            (group.name.clone(), slides)
        })
        .collect()
}

/// The groups' names in the order sung.
fn sung(song: &Presentation) -> Vec<String> {
    let name =
        |id: &sp_model::Uuid| song.groups.iter().find(|g| g.id == *id).map(|g| g.name.clone()).unwrap_or_default();
    match song.active_arrangement() {
        Some(arrangement) => arrangement.groups.iter().map(name).collect(),
        None => song.groups.iter().map(|g| g.name.clone()).collect(),
    }
}

fn translations(song: &Presentation) -> Vec<Option<String>> {
    song.groups
        .iter()
        .flat_map(|g| g.slides.iter().map(|s| s.text_for(&Role::translation()).map(str::to_owned)))
        .collect()
}

fn make(song: &Song) -> MadeSong {
    make_song(CHURCH, song, sp_model::MOST_LINES, 0)
}

#[test]
fn sections_become_groups_and_the_order_sung_becomes_the_arrangement() {
    let made = make(&two_languages()).song;
    assert_eq!(
        shape(&made),
        [
            (
                "Verse 1".to_owned(),
                vec![
                    "First line of the verse\nSecond line of the verse".to_owned(),
                    "Third line after a break\nFourth line after a break".to_owned()
                ]
            ),
            ("Chorus".to_owned(), vec!["Sing the test chorus\nSing it once again".to_owned()]),
            ("Verse 2".to_owned(), vec!["Another verse begins\nAnd it ends here".to_owned()]),
            ("Bridge".to_owned(), vec!["A bridge line".to_owned()]),
        ],
        "each section once; chords out; a blank line starts a slide"
    );
    assert_eq!(
        sung(&made),
        ["Verse 1", "Chorus", "Verse 2", "Chorus", "Bridge", "Chorus"],
        "a repeat is the same group again"
    );
    let arrangement = made.active_arrangement().expect("an arrangement, chosen to play");
    assert_eq!(arrangement.name, "TimelyChurch", "TimelyChurch's \"Default\" names no arrangement in particular");
    assert_eq!(arrangement.groups[1], arrangement.groups[3]);
}

#[test]
fn an_aligned_translation_goes_under_the_words_line_for_line() {
    let made = make(&two_languages());
    assert_eq!(
        translations(&made.song),
        [
            Some("Primera línea\nSegunda línea".to_owned()),
            Some("Tercera línea".to_owned()),
            Some("Canta el coro\nCántalo otra vez".to_owned()),
            None,
            Some("Un puente".to_owned()),
        ],
        "each slide's own lines in order; an untranslated line is left out; a slide with none has no box"
    );
    assert_eq!(made.second.as_deref(), Some("es"));
    assert_eq!(made.untranslated, 3, "the fourth line of verse 1 and both lines of verse 2");
    assert_eq!(made.song.catalog.as_ref().and_then(|m| m.second.clone()).as_deref(), Some("es"));
}

#[test]
fn a_translation_lines_up_by_place_and_by_name_whatever_its_length() {
    let mut song = two_languages();
    // Sections sent in another order than the song's, one short of lines, one too long.
    song.translations[0].sections = serde_json::from_value(serde_json::json!([
        {"name": "Chorus", "lines": ["Canta el coro"]},
        {"name": "Verse 1", "lines": ["Uno", "Dos", null, "Tres", "Cuatro", "sobra"]},
        {"name": null, "lines": ["Otra estrofa"]}
    ]))
    .expect("reads");
    let made = make(&song);
    assert_eq!(
        translations(&made.song),
        [
            Some("Uno\nDos".to_owned()),
            Some("Tres\nCuatro".to_owned()),
            Some("Canta el coro".to_owned()),
            Some("Otra estrofa".to_owned()),
            None,
        ],
        "a section named elsewhere is found by its name; one with no name by its place"
    );
}

#[test]
fn a_translation_with_nothing_translated_puts_nothing_under_the_words() {
    let mut song = two_languages();
    song.translations = serde_json::from_value(serde_json::json!([
        {"language": "ru", "sections": [{"name": "Verse 1", "lines": [null, "  ", null]}]}
    ]))
    .expect("reads");
    let made = make(&song);
    assert!(translations(&made.song).iter().all(Option::is_none));
    assert_eq!((made.second, made.untranslated), (None, 0));
}

#[test]
fn the_first_translation_with_words_is_the_one_under_the_words() {
    let mut song = two_languages();
    let spanish = song.translations[0].clone();
    let empty: Translation =
        serde_json::from_value(serde_json::json!({"language": "uk", "sections": []})).expect("reads");
    let russian = Translation { language: "ru".to_owned(), ..spanish.clone() };
    song.translations = vec![empty, russian, spanish];
    assert_eq!(translation_for(&song).map(|t| t.language.as_str()), Some("ru"));
    assert_eq!(make(&song).second.as_deref(), Some("ru"));
}

#[test]
fn an_order_naming_nothing_is_listed_and_one_as_written_is_no_arrangement() {
    let mut song = two_languages();
    song.sequence = ["Intro", "Verse 1", "chorus", "Verse 2", "Instrumental", "CHORUS"].map(str::to_owned).to_vec();
    let made = make(&song);
    assert_eq!(sung(&made.song), ["Verse 1", "Chorus", "Verse 2", "Chorus"]);
    assert_eq!(made.unmatched, ["Intro", "Instrumental"], "parts with no words are no group");
    song.sequence = ["Verse 1", "Chorus", "Verse 2", "Bridge"].map(str::to_owned).to_vec();
    let as_written = make(&song).song;
    assert!(as_written.arrangements.is_empty() && as_written.arrangement.is_none());
    song.sequence.clear();
    assert!(make(&song).song.arrangements.is_empty(), "no order: as written");
}

#[test]
fn two_sections_with_one_name_are_sung_in_turn() {
    let made = make(&song(serde_json::json!({
        "id": 5, "title": "T",
        "sections": [
            {"name": "Chorus", "lines": ["The chorus line"]},
            {"name": "Verse", "lines": ["A verse line"]},
            {"name": "Chorus", "lines": ["The chorus line", "With a last line added"]}
        ],
        "sequence": ["Chorus", "Verse", "Chorus", "Chorus"]
    })))
    .song;
    let ids: Vec<sp_model::Uuid> = made.active_arrangement().map(|a| a.groups.clone()).unwrap_or_default();
    assert_eq!(ids, [made.groups[0].id, made.groups[1].id, made.groups[2].id, made.groups[0].id]);
}

#[test]
fn long_stretches_are_shared_out() {
    let lines: Vec<String> = (1..=8).map(|n| format!("Line number {n}")).collect();
    let long = song(serde_json::json!({"id": 7, "title": "T", "sections": [{"name": "Verse 1", "lines": lines}]}));
    let sizes = |most: usize| {
        let made = make_song(CHURCH, &long, most, 0).song;
        made.groups[0]
            .slides
            .iter()
            .map(|s| s.text_for(&Role::primary()).unwrap_or("").lines().count())
            .collect::<Vec<_>>()
    };
    assert_eq!(sizes(sp_model::MOST_LINES), [4, 4]);
    assert_eq!(sizes(3), [3, 3, 2]);
}

#[test]
fn the_songs_details_title_and_mark() {
    let made = make_song(CHURCH, &two_languages(), 4, 86_400 * 365).song;
    assert_eq!(made.title, "Morning Test Song");
    assert_eq!(made.copyright.author, "A. Writer, B. Writer");
    assert_eq!((made.copyright.year.as_str(), made.copyright.publisher.as_str()), ("2001", "Test Music"));
    assert_eq!(made.copyright.ccli_song, "0001234");
    let mark = made.catalog.as_ref().expect("marked");
    assert_eq!(mark.source, "timelychurch");
    assert_eq!(mark.key, "church-7/song/101/arrangement/1011");
    assert_eq!(parse_song_key(&mark.key), Some(("church-7".to_owned(), Id::new("101"), Some(Id::new("1011")))));
    assert_eq!(mark.added, "1971-01-01");
    assert_eq!(mark.made_hash, catalog::fingerprint(&made));
    assert_eq!(mark.text_hash, mark.made_hash);
    // An arrangement that isn't the song's default is a song of its own, named for it.
    let mut youth = two_languages();
    youth.arrangement =
        serde_json::from_value(serde_json::json!({"id": 7, "name": "Youth", "is_default": false})).expect("reads");
    let made = make(&youth).song;
    assert_eq!(made.title, "Morning Test Song (Youth)");
    assert_eq!(made.active_arrangement().map(|a| a.name.as_str()), Some("Youth"));
    assert!(made.catalog.as_ref().is_some_and(|m| m.key.ends_with("/song/101/arrangement/7")));
    // No arrangement named at all: the song's own key.
    let mut plain_song = two_languages();
    plain_song.arrangement = None;
    assert_eq!(make(&plain_song).song.catalog.map(|m| m.key).as_deref(), Some("church-7/song/101"));
}

#[test]
fn an_untouched_song_is_brought_up_to_date_and_a_changed_one_is_only_offered() {
    let words = |line: &str| {
        song(serde_json::json!({"id": 10, "title": "T", "sections": [{"name": "Verse 1", "lines": [line]}]}))
    };
    let old = make(&words("The words as they were")).song;
    // Made again from the same data: the same fingerprint, whatever the new ids.
    assert_eq!(catalog::judge(&old, &fresh_source(&make(&words("The words as they were")))), Verdict::Current);
    // TimelyChurch changed a line: a song nobody touched takes it, keeping its id.
    let newer = make(&words("The words as they are now"));
    assert_eq!(catalog::judge(&old, &fresh_source(&newer)), Verdict::Update);
    let updated = catalog::refreshed_song(&old, newer.song.clone());
    assert_eq!(updated.id, old.id);
    assert_eq!(shape(&updated)[0].1, ["The words as they are now"]);
    assert_eq!(catalog::judge(&updated, &fresh_source(&newer)), Verdict::Current);
    // The church changed the song in SoftPresenter: the newer version is only offered.
    let edited = old.with_slide_text(0, "The church's own words", "").expect("edits");
    let offered = catalog::judge(&edited, &fresh_source(&newer));
    assert!(matches!(offered, Verdict::Offer(_)), "{offered:?}");
}

#[test]
fn a_song_saved_and_opened_again_is_still_untouched() {
    let made = make(&two_languages()).song;
    assert!(made.active_arrangement().is_some() && translations(&made).iter().any(Option::is_some));
    let opened = sp_model::from_json(&sp_model::to_json(&made)).expect("opens");
    let mark = opened.catalog.as_ref().expect("still marked");
    assert_eq!(catalog::fingerprint(&opened), mark.made_hash, "a song nobody touched must still look untouched");
    assert_eq!(catalog::judge(&opened, &fresh_source(&make_song(CHURCH, &two_languages(), 4, 9))), Verdict::Current);
}

/// The services of a list's reply, or of a list of services put in one.
fn services(value: serde_json::Value) -> Vec<Service> {
    let value = if value.is_array() { serde_json::json!({"services": value, "next_cursor": null}) } else { value };
    ServicesReply::read(&value.to_string()).expect("a list reads").services
}

fn song_item(order: u32, song: u64, title: &str, spot: Option<&str>) -> serde_json::Value {
    serde_json::json!({"order": order, "type": "song", "title": title, "song_id": song,
        "arrangement_id": null, "arrangement": null, "key": "G", "capo": null, "notes": null, "worship_spot": spot,
        "reference": null, "song_updated_at": null})
}

fn item(order: u32, kind: &str, title: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut item = serde_json::json!({"order": order, "type": kind, "title": title});
    if let (Some(item), Some(extra)) = (item.as_object_mut(), extra.as_object()) {
        item.extend(extra.clone());
    }
    item
}

fn sunday_setlist() -> serde_json::Value {
    serde_json::json!({
        "id": "setlist-501", "type": "setlist", "name": "Test Sunday &amp; Communion", "date": "2026-12-06",
        "event_id": 77, "updated_at": "2026-11-20T10:00:00Z",
        "items": [
            song_item(3, 103, "Third Test Song", Some("Communion")),
            song_item(1, 101, "First Test Song", Some("Opening")),
            song_item(2, 102, "Second Test Song", Some("Opening")),
            song_item(4, 101, "First Test Song", Some("Communion"))
        ]
    })
}

/// The library: songs 101 and 103 are in it, 102 isn't yet.
fn library(song: &Id, arrangement: Option<&Id>) -> Option<String> {
    assert_eq!(arrangement, None);
    HashMap::from([("101", "id-101"), ("103", "id-103")]).get(song.as_str()).map(|key| (*key).to_owned())
}

#[test]
fn a_setlist_becomes_a_playlist_in_its_order() {
    let list = services(
        serde_json::json!({"from": "2026-12-01", "to": "2026-12-28", "services": [sunday_setlist()], "next_cursor": null}),
    );
    let follow = to_follow(&list);
    assert_eq!(follow.len(), 1);
    let planned = from_service(follow[0].0, follow[0].1);
    assert_eq!(planned.name, "Test Sunday & Communion");
    assert_eq!(planned.date.as_deref(), Some("2026-12-06"));
    let songs = planned.items.iter().filter(|item| matches!(item, Planned::Song { .. })).count();
    assert_eq!(songs, 4, "as the setlist sings them");
    let service = to_service(&planned, library);
    assert_eq!(
        service.items,
        [
            PlaylistItem::Header { name: "Opening".to_owned() },
            PlaylistItem::song("id-101", "First Test Song"),
            PlaylistItem::Placeholder { name: "Second Test Song".to_owned() },
            PlaylistItem::Header { name: "Communion".to_owned() },
            PlaylistItem::song("id-103", "Third Test Song"),
            PlaylistItem::song("id-101", "First Test Song"),
        ],
        "in order; a song not in the library yet keeps its place; a song sung again is there again"
    );
}

fn plan(items: serde_json::Value, event: Option<u64>) -> serde_json::Value {
    serde_json::json!({"id": "plan-900", "type": "plan", "name": "Test Service", "date": "2026-12-06", "time": "10:00",
        "event_id": event, "updated_at": "2026-11-21T09:00:00Z", "items": items})
}

#[test]
fn a_plan_takes_its_setlists_songs_into_its_places_for_worship() {
    let plan = plan(
        serde_json::json!([
            item(1, "section", "Welcome", serde_json::json!({})),
            item(2, "worship", "OPENING", serde_json::json!({"worship_spot": "Opening"})),
            item(3, "scripture", "Reading", serde_json::json!({"reference": "Psalm 100"})),
            item(4, "sermon", "Message", serde_json::json!({})),
            item(5, "worship", "Communion", serde_json::json!({"worship_spot": "communion"})),
            item(6, "prayer", "", serde_json::json!({}))
        ]),
        Some(77),
    );
    let other_day = serde_json::json!({"id": "setlist-1", "type": "setlist", "name": "Other day", "event_id": 76});
    let list = services(serde_json::json!([other_day, sunday_setlist(), plan]));
    let follow = to_follow(&list);
    let names: Vec<&str> = follow.iter().map(|(s, _)| s.name.as_str()).collect();
    assert_eq!(names, ["Other day", "Test Service"], "the setlist joined to the plan is no playlist of its own");
    let (plan, linked) = follow[1];
    assert_eq!(linked.map(|s| s.id.as_str()), Some("setlist-501"), "the setlist for the same event");
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let service = to_service(&from_service(plan, linked), library);
        assert_eq!(
            service.items,
            [
                PlaylistItem::Header { name: "Welcome".to_owned() },
                PlaylistItem::Header { name: "Opening".to_owned() },
                PlaylistItem::song("id-101", "First Test Song"),
                PlaylistItem::Placeholder { name: "Second Test Song".to_owned() },
                PlaylistItem::Placeholder { name: "Reading: Psalm 100".to_owned() },
                PlaylistItem::Placeholder { name: "Message".to_owned() },
                PlaylistItem::Header { name: "communion".to_owned() },
                PlaylistItem::song("id-103", "Third Test Song"),
                PlaylistItem::song("id-101", "First Test Song"),
                PlaylistItem::Placeholder { name: "Prayer".to_owned() },
            ],
            "the first song sung again at communion is there again"
        );
    });
}

#[test]
fn without_a_place_for_worship_the_songs_fill_the_plans_song_places_and_the_rest_follow() {
    let plan = plan(
        serde_json::json!([
            item(1, "song", "Song", serde_json::json!({})),
            item(2, "announcement", "Announcements", serde_json::json!({})),
            item(3, "song", "Song", serde_json::json!({})),
            item(4, "sermon", "Message", serde_json::json!({}))
        ]),
        Some(77),
    );
    let unlabelled = serde_json::json!({"id": "setlist-2", "type": "setlist", "name": "Plain", "event_id": 77, "items": [
        song_item(1, 101, "First Test Song", None),
        song_item(2, 103, "Third Test Song", None),
        song_item(3, 104, "Fourth Test Song", None)
    ]});
    let list = services(serde_json::json!([plan, unlabelled]));
    let planned = from_service(&list[0], linked_setlist(&list[0], &list));
    let titles: Vec<String> = planned
        .items
        .iter()
        .map(|item| match item {
            Planned::Song { title, .. } => format!("song {title}"),
            Planned::Placeholder { name } => format!("place {name}"),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        titles,
        [
            "song First Test Song",
            "place Announcements",
            "song Third Test Song",
            "song Fourth Test Song",
            "place Message"
        ]
    );
    // Without its setlist, the plan's song places are kept for songs to come.
    let alone = to_service(&from_service(&list[0], None), library);
    assert_eq!(alone.items[0], PlaylistItem::Placeholder { name: "Song".to_owned() });
}

#[test]
fn a_setlist_and_a_plan_without_a_shared_event_are_not_joined() {
    let list = services(serde_json::json!([plan(serde_json::json!([]), Some(78)), sunday_setlist()]));
    assert!(linked_setlist(&list[0], &list).is_none());
    assert_eq!(to_follow(&list).len(), 2);
    let no_event = services(serde_json::json!([plan(serde_json::json!([]), None), sunday_setlist()]));
    assert!(linked_setlist(&no_event[0], &no_event).is_none());
}

#[test]
fn services_with_the_same_name_are_told_apart_by_their_dates() {
    let service = |name: &str, date: &str| PlannedService {
        name: name.to_owned(),
        date: Some(date.to_owned()),
        items: Vec::new(),
    };
    let mut services = [
        service("Sunday Service", "2026-12-06"),
        service("sunday service", "2026-12-13"),
        service("Concert", "2026-12-05"),
    ];
    distinct_names(&mut services);
    let names: Vec<&str> = services.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Sunday Service (2026-12-06)", "sunday service (2026-12-13)", "Concert"]);
}

#[test]
fn keys_name_the_church_by_timelychurchs_id_and_titles_lose_their_escapes() {
    // Every church's computers ask at one address: the church's id tells them apart.
    let seven = Id::new("7");
    assert_eq!(church_part(BUILT_IN, Some(&seven)), "church-7");
    assert_ne!(church_part(BUILT_IN, Some(&Id::new("8"))), church_part(BUILT_IN, Some(&seven)), "two churches");
    // Asked somewhere else (the testing aid), its host comes first: a stand-in's church 7 isn't
    // TimelyChurch's.
    let stand_in = "http://127.0.0.1:4320/api/v1/worship";
    assert_eq!(church_part(stand_in, Some(&seven)), "127.0.0.1:4320/church-7");
    assert_eq!(church_part("https://Staging.Example.org/api/v1/worship", Some(&seven)), "staging.example.org/church-7");
    // No id fit for a key: no church part at all.
    assert_eq!(church_part(BUILT_IN, None), "");
    assert_eq!(church_part(BUILT_IN, Some(&Id::new("../8"))), "");
    assert_eq!(service_key(CHURCH, &Made::Setlist(Id::new("setlist-5"))), "church-7/setlist/setlist-5");
    assert_eq!(
        service_key("127.0.0.1:4320/church-7", &Made::Plan(Id::new("plan-6"))),
        "127.0.0.1:4320/church-7/plan/plan-6"
    );
    assert_eq!(
        parse_song_key("127.0.0.1:4320/church-7/song/5/arrangement/21"),
        Some(("127.0.0.1:4320/church-7".to_owned(), Id::new("5"), Some(Id::new("21"))))
    );
    assert_eq!(parse_song_key("x/song/1/arrangement/two words"), None);
    assert_eq!(parse_song_key("x/song/1"), Some(("x".to_owned(), Id::new("1"), None)));
    assert_eq!(plain(" Faith &amp; Hope &#39;test&#x27; &lt;b&gt; "), "Faith & Hope 'test' <b>");
    assert_eq!(plain("Fish & Chips &unknown; &"), "Fish & Chips &unknown; &");
    // Nothing a name holds can steer a terminal or the log: an escape, sent as it is or as
    // `&#27;`, is a space; the characters that turn text around are taken out; one line.
    assert_eq!(plain("Evil&#27;[2J\u{1b}[31mTitle\u{202e}\nNext&#x2066;"), "Evil [2J [31mTitle Next");
    assert_eq!(plain(&"x".repeat(1000)).chars().count(), 300, "and short");
    // A song only of this church: never matched to another's with the same id.
    assert_eq!(song_of("church-7/song/5", "church-7"), Some((Id::new("5"), None)));
    assert_eq!(song_of("church-7/song/5", "church-8"), None);
    assert_eq!(song_of("church-7/song/5", ""), None);
}

#[test]
fn null_fields_read_and_what_doesnt_read_is_left_out() {
    let song: Song = serde_json::from_value(serde_json::json!({
        "id": 13, "title": null, "authors": "One Writer; Two Writer", "ccli_number": null, "copyright_info": null,
        "arrangement": null, "sections": null, "sequence": [{"name": "Chorus"}, null, "Verse"], "translations": null,
        "updated_at": "2026-11-01T00:00:00Z"
    }))
    .expect("a song with nulls reads");
    assert_eq!(song.id, Id::new("13"));
    assert_eq!((song.title.as_str(), song.sections.len(), song.ccli().as_str()), ("", 0, ""));
    assert_eq!(song.authors, ["One Writer", "Two Writer"]);
    assert_eq!(song.sequence, ["Chorus", "Verse"]);
    assert_eq!(song.updated_at.as_deref(), Some("2026-11-01T00:00:00Z"));
    let list = services(serde_json::json!({"services": [
        {"id": "setlist-14", "type": "setlist", "name": null, "date": "2026-12-06", "time": null, "event_id": null,
         "items": [{"order": null, "type": null, "song_id": 15, "title": null}]},
        "not a service"
    ], "next_cursor": null}));
    assert_eq!(list.len(), 1, "what doesn't read is left out, not the whole list");
    let read = ServicesReply::read(r#"{"services": [{"id": "plan-1"}, 7, "x"]}"#).expect("a list");
    assert_eq!((read.services.len(), read.dropped), (1, 2), "and counted, so nothing is taken for removed");
    assert!(!read.whole());
    assert_eq!(from_service(&list[0], None).name, "2026-12-06", "a service with no name is named by its date");
    let planned = from_service(&list[0], None);
    assert!(matches!(&planned.items[0], Planned::Song { song, .. } if song.as_str() == "15"));
    assert!(ServicesReply::read("not json").is_none());
    assert!(ServicesReply::read(r#"[{"id": "plan-1"}]"#).is_none(), "a list on its own isn't the reply");
    let pair: PairReply =
        serde_json::from_value(serde_json::json!({"token": "t", "church": {"id": 7, "name": "Grace &amp; Peace"}}))
            .expect("reads");
    assert_eq!((pair.token.as_str(), pair.church_name().as_str()), ("t", "Grace & Peace"));
    assert_eq!(pair.scopes, None, "no scopes said");
    assert!(!format!("{pair:?}").contains("\"t\""), "the token never shows");
    // A church's name is shown as plain text on one line, escapes decoded first, and short.
    let named = |name: String| {
        serde_json::from_value::<PairReply>(serde_json::json!({"token": "t", "church": {"name": name}}))
            .expect("reads")
            .church_name()
    };
    assert_eq!(named("Grace\u{202e} Church\n&#x202E;Hall\u{200b}".to_owned()), "Grace Church Hall");
    let long = named("Church ".repeat(40));
    assert_eq!(long.chars().count(), 100, "{long}");
    assert!(long.ends_with('\u{2026}'));
    assert_eq!(
        Refusal::read(r#"{"error": {"code": "x", "message": "Turned off"}}"#).message().as_deref(),
        Some("Turned off")
    );
}

/// Replies in the shapes of the examples in TimelyChurch's OpenAPI file (its fields and kinds of
/// value; the words are made up).
#[test]
fn replies_in_the_shapes_of_timelychurchs_file_read() {
    let pair: PairReply = serde_json::from_value(serde_json::json!({
        "token": format!("tcw_{}", "a".repeat(40)), "token_type": "Bearer",
        "device": {"id": 12, "label": "Test Laptop"}, "church": {"id": 7, "name": "Test Fellowship"},
        "scopes": ["worship:read", "song-use:write"], "expires_after_idle_days": 90
    }))
    .expect("a pairing reply reads");
    assert_eq!(pair.token.len(), 44);
    assert_eq!((pair.church.id.clone(), pair.church_name()), (Some(Id::new("7")), "Test Fellowship".to_owned()));
    assert!(pair.scopes.as_ref().is_some_and(|scopes| scopes.iter().any(|s| s == wire::SONG_USE_SCOPE)));
    let none = |kind: &str, order: u32, title: &str| {
        serde_json::json!({"order": order, "type": kind, "title": title, "song_id": null, "arrangement_id": null,
            "arrangement": null, "key": null, "capo": null, "notes": null, "worship_spot": null, "reference": null,
            "song_updated_at": null})
    };
    let mut reading = none("scripture", 4, "Reading");
    reading["reference"] = serde_json::json!("Test 1:1");
    let mut song = none("song", 3, "Test Hymn");
    song["song_id"] = serde_json::json!(5);
    song["key"] = serde_json::json!("B");
    song["worship_spot"] = serde_json::json!("Worship");
    song["song_updated_at"] = serde_json::json!("2026-11-20T09:00:00Z");
    let reply = serde_json::json!({"from": "2026-12-06", "to": "2026-12-20", "services": [
        {"id": "plan-41", "type": "plan", "name": "Sunday 10am", "date": "2026-12-06", "time": "10:00",
         "event_id": 310, "updated_at": "2026-12-03T18:22:10Z",
         "items": [none("section", 1, "Welcome block"), none("worship", 2, "Worship"), song, reading,
                   none("prayer", 5, "Prayer"), none("sermon", 6, "Sermon"), none("announcement", 7, "Notices"),
                   none("offering", 8, "Offering")]},
        {"id": "setlist-18", "type": "setlist", "name": "Sunday Worship", "date": "2026-12-06", "time": null,
         "event_id": 310, "updated_at": "2026-12-04T14:05:41Z", "items": []}
    ], "next_cursor": null});
    let read = ServicesReply::read(&reply.to_string()).expect("the list reads");
    assert!(read.whole());
    let [plan, setlist] = &read.services[..] else { panic!("two services: {:?}", read.services) };
    assert!(!plan.is_setlist() && setlist.is_setlist());
    assert_eq!((plan.id.as_str(), setlist.id.as_str()), ("plan-41", "setlist-18"));
    assert_eq!(linked_setlist(plan, &read.services).map(|s| s.id.as_str()), Some("setlist-18"), "the same event");
    assert_eq!(plan.items[2].song_id, Some(Id::new("5")));
    assert_eq!(plan.items[2].position, 3);
    assert_eq!(plan.items[2].song_updated_at.as_deref(), Some("2026-11-20T09:00:00Z"));
    let planned = from_service(plan, None);
    assert!(matches!(&planned.items[0], Planned::Header { name } if name == "Welcome block"), "a section heads");
    assert!(
        planned
            .items
            .iter()
            .any(|item| matches!(item, Planned::Scripture { reference: Some(r), .. } if r == "Test 1:1")),
        "{planned:?}"
    );
    let song: Song = serde_json::from_value(serde_json::json!({
        "id": 5, "title": "Test Hymn", "artist": "A. Writer", "composer": "Traditional",
        "authors": ["A. Writer", "Traditional"], "ccli_number": "22025", "copyright_info": "Public domain",
        "default_key": "G", "key": "G", "bpm": 72,
        "arrangement": {"id": 21, "name": "Default", "key": "G", "is_default": true},
        "arrangements": [{"id": 21, "name": "Default", "key": "G", "is_default": true},
                         {"id": 22, "name": "Short", "key": "D", "is_default": false}],
        "sections": [{"name": "Verse 1", "lines": ["A first test line", "A second test line"]},
                     {"name": "Verse 2", "lines": ["A third test line", "A fourth test line"]}],
        "sequence": ["Verse 1", "Verse 2", "Verse 1"],
        "translations": [{"language": "es", "title": "Himno de prueba", "status": "published", "sections": [
            {"name": "Verse 1", "lines": ["Una línea", null]},
            {"name": "Verse 2", "lines": ["Otra línea", "Y otra más"]}]}],
        "updated_at": "2026-11-20T09:00:00Z"
    }))
    .expect("a song reads");
    let made = make(&song).song;
    assert_eq!(made.copyright.publisher, "Public domain");
    assert_eq!(made.copyright.ccli_song, "22025");
    assert_eq!(sung(&made), ["Verse 1", "Verse 2", "Verse 1"], "the sequence is the order sung");
    assert_eq!(translations(&made), [Some("Una línea".to_owned()), Some("Otra línea\nY otra más".to_owned())]);
    // Their song use: ids as whole numbers, the service as `plan-41`.
    let used = SongUse {
        song_id: Id::new("5"),
        arrangement_id: Some(Id::new("21")),
        used_at: "2026-12-06T10:14:00-06:00".to_owned(),
        service_id: Some(Id::new("plan-41")),
        service_type: Some("plan".to_owned()),
        key: Some("B".to_owned()),
    };
    assert_eq!(
        serde_json::to_value(&used).expect("writes"),
        serde_json::json!({"song_id": 5, "arrangement_id": 21, "used_at": "2026-12-06T10:14:00-06:00",
            "service_id": "plan-41", "service_type": "plan", "key": "B"})
    );
}

#[test]
fn a_list_that_goes_on_on_another_page_is_not_whole() {
    assert!(wire::services_path("2026-12-01", "2026-12-29").ends_with("per_page=200"), "one page asked for");
    let read = |cursor: serde_json::Value| {
        let reply = serde_json::json!({"services": [{"id": "setlist-1", "type": "setlist"}], "next_cursor": cursor});
        ServicesReply::read(&reply.to_string()).expect("reads")
    };
    assert!(read(serde_json::Value::Null).whole());
    assert!(!read(serde_json::json!("abc")).whole(), "nothing missing from it is taken for removed");
    assert!(read(serde_json::json!("")).whole());
}

#[test]
fn a_refusal_gives_its_code_and_its_words() {
    let read = |body: &str| {
        let refusal = Refusal::read(body);
        (refusal.code(), refusal.message())
    };
    assert_eq!(
        read(r#"{"error": "subscription_inactive", "message": "Renew it under Billing."}"#),
        (Some("subscription_inactive".to_owned()), Some("Renew it under Billing.".to_owned()))
    );
    assert_eq!(
        read(r#"{"error": {"code": "plan_feature_missing", "message": "Not in your plan."}}"#),
        (Some("plan_feature_missing".to_owned()), Some("Not in your plan.".to_owned()))
    );
    assert_eq!(read(r#"{"code": "Device_Revoked", "message": null}"#), (Some("device_revoked".to_owned()), None));
    assert_eq!(
        read(r#"{"error": "Something went wrong here", "code": "x.1"}"#),
        (Some("x.1".to_owned()), None),
        "a sentence in \"error\" is no code, and isn't taken for a message"
    );
    let long = "a".repeat(65);
    assert_eq!(read(&serde_json::json!({ "error": long }).to_string()), (None, None), "too long for a code");
    assert_eq!(read(r#"{"error": "../../x"}"#), (None, None));
    assert_eq!(read(r#"{"message": 7, "error": ["x"]}"#), (None, None), "only strings are words");
    assert_eq!(read("<html>Forbidden</html>"), (None, None), "not JSON: nothing");
    let blank = serde_json::json!({"message": " \u{200b}\u{202e}\n\t "}).to_string();
    assert_eq!(read(&blank), (None, None), "nothing left to show");
    // A revoked device, wherever the code says so, whatever else the refusal says.
    let revoked = |body: &str| Refusal::read(body).revoked();
    assert!(revoked(r#"{"error": "forbidden", "code": "device_revoked"}"#), "the second place too");
    assert!(revoked(r#"{"error": {"code": "DEVICE_REVOKED", "message": "Gone."}}"#));
    assert!(revoked(r#"{"error": "device_revoked", "code": "subscription_inactive"}"#));
    assert!(!revoked(r#"{"error": "subscription_inactive", "message": "device_revoked"}"#), "words are no code");
    assert!(!revoked(r#"{"error": "forbidden", "code": "device_revoked_not"}"#));
    assert_eq!(
        Refusal::read(r#"{"error": "forbidden", "code": "device_revoked"}"#).code().as_deref(),
        Some("forbidden")
    );
}

#[test]
fn a_servers_words_are_shown_as_plain_text_on_one_line_and_short() {
    // Control letters, a terminal's colour code, right-to-left overrides and isolates, zero-width
    // and tag letters, a line separator: all gone, the words around them kept apart.
    let hostile = "Plan\u{0}\u{7} ended.\nRenew\r\tit\u{1b}[31m now \u{202e}exe.gnp\u{202c} \u{2066}x\u{2069} \
                   zero\u{200b}width\u{feff} hid\u{e0041}\u{e0042}den\u{2028}line \u{85}next";
    let shown = wire::shown(hostile).expect("words left");
    assert_eq!(shown, "Plan ended. Renew it [31m now exe.gnp x zerowidth hidden line next");
    assert!(!shown.chars().any(|c| c.is_control()), "{shown:?}");
    // A 10 KB answer: 200 letters at most, cut with "…".
    let huge = format!("\u{202e}{}", "Long words ".repeat(1000));
    assert!(huge.len() > 10_000);
    let cut = wire::shown(&huge).expect("words left");
    assert_eq!(cut.chars().count(), 200, "{cut}");
    assert!(cut.ends_with('\u{2026}') && cut.starts_with("Long words"), "{cut}");
    // Nothing but what isn't shown: none.
    assert_eq!(wire::shown(&"\u{202e}\u{200b}\u{7}".repeat(5000)), None);
    assert_eq!(wire::shown("   "), None);
    // The other refusals' words are cleaned the same way.
    let bad = serde_json::json!({"message": "Bad\u{202e}\nthing"}).to_string();
    assert_eq!(Refusal::read(&bad).message().as_deref(), Some("Bad thing"));
}

#[test]
fn a_song_use_sends_whole_number_ids_as_numbers() {
    let sent = |song: &str, arrangement: Option<&str>| {
        let used = SongUse {
            song_id: Id::new(song),
            arrangement_id: arrangement.map(Id::new),
            service_id: Some(Id::new("setlist-501")),
            ..SongUse::default()
        };
        let json = serde_json::to_value(&used).expect("writes");
        let back: SongUse = serde_json::from_value(json.clone()).expect("reads back");
        assert_eq!(back, used, "kept on disk and read back as it was");
        (json["song_id"].clone(), json["arrangement_id"].clone(), json["service_id"].clone())
    };
    use serde_json::json;
    assert_eq!(
        sent("101", Some("1011")),
        (json!(101), json!(1011), json!("setlist-501")),
        "service_id stays as it was"
    );
    assert_eq!(sent("0", None), (json!(0), serde_json::Value::Null, json!("setlist-501")));
    assert_eq!(
        sent("9007199254740991", None).0,
        json!(9_007_199_254_740_991_i64),
        "the largest a JavaScript reader keeps exactly: 2^53 - 1"
    );
    for string in [
        "9007199254740992",
        "9223372036854775807",
        "9223372036854775808",
        "99999999999999999999",
        "007",
        "-5",
        "+5",
        "1.5",
        "1e3",
        "abc-13",
        "",
    ] {
        assert_eq!(sent(string, Some(string)).0, json!(string), "{string}");
        assert_eq!(sent(string, Some(string)).1, json!(string), "{string}");
    }
}

#[test]
fn only_plain_ids_go_into_an_address() {
    // As TimelyChurch's file gives them: songs, arrangements and churches as integers, services
    // as setlist-N or plan-N. Nothing else goes into an address, a key or a file name.
    assert!(Id::new("1201").is_number() && Id::new("setlist-18").is_service() && Id::new("plan-41").is_service());
    for bad in ["", "..", ".", "../x", "a/b", "a?b=c", "a b", "é", "a-b_c.9", "-1", "1.5", "1234567890123456789"] {
        assert!(!Id::new(bad).is_number() && !Id::new(bad).is_service(), "{bad}");
    }
    for bad in ["setlist-", "plan-x", "setlist-1/..", "Setlist-1", "service-1", "plan-..", "1"] {
        assert!(!Id::new(bad).is_service(), "{bad}");
    }
    // A service whose id isn't of the file's shape is left out, and counted (the list isn't
    // whole); so are the services past the most, and those with too many items.
    let read = ServicesReply::read(r#"{"services": [{"id": "plan-1"}, {"id": "../x"}, {"id": 5}]}"#).expect("a list");
    assert_eq!((read.services.len(), read.dropped), (1, 2));
    let many: Vec<serde_json::Value> =
        (0..250).map(|n| serde_json::json!({"id": format!("plan-{n}"), "type": "plan"})).collect();
    let read = ServicesReply::read(&serde_json::json!({"services": many}).to_string()).expect("a list");
    assert_eq!((read.services.len(), read.whole()), (wire::MOST_SERVICES, false));
    let items: Vec<serde_json::Value> = (0..=wire::MOST_ITEMS).map(|n| serde_json::json!({"order": n})).collect();
    let crowded = serde_json::json!({"services": [{"id": "plan-1", "items": items}, {"id": "plan-2", "items": []}]});
    let read = ServicesReply::read(&crowded.to_string()).expect("a list");
    assert_eq!(read.services.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["plan-2"]);
    let full: Vec<serde_json::Value> = (0..30)
        .map(|n| {
            let items: Vec<serde_json::Value> =
                (0..wire::MOST_ITEMS).map(|m| serde_json::json!({"order": m})).collect();
            serde_json::json!({"id": format!("plan-{n}"), "items": items})
        })
        .collect();
    let read = ServicesReply::read(&serde_json::json!({"services": full}).to_string()).expect("a list");
    let held: usize = read.services.iter().map(|s| s.items.len()).sum();
    assert!(held <= wire::MOST_ITEMS_IN_ALL && !read.whole(), "{held}");
    let list =
        services(serde_json::json!([{"id": "setlist-1", "type": "setlist", "items": [song_item(1, 0, "x", None)]}]));
    let mut evil = list[0].clone();
    evil.items[0].song_id = Some(Id::new("../../admin"));
    assert!(
        matches!(&from_service(&evil, None).items[0], Planned::Placeholder { .. }),
        "a song whose id can't go into an address is only a placeholder"
    );
}

#[test]
fn a_pairing_code_is_sent_as_timelychurch_writes_it_however_it_was_typed() {
    // Eight letters and figures, with or without the dash, with spaces, in small letters.
    let ways =
        ["7lq3-kfn4", "7LQ3KFN4", " 7LQ3 KFN4 ", "7LQ3-KFN4", "7lq3 - kfn4\n", "7LQ3\u{2013}KFN4", "7 L Q 3 K F N 4"];
    for typed in ways {
        assert_eq!(code_to_send(typed).as_deref(), Some("7LQ3-KFN4"), "{typed:?}");
    }
    assert_eq!(code_to_send("DEMO-2026").as_deref(), Some("DEMO-2026"), "as it is");
    assert_eq!(code_to_send(mock::CODE).as_deref(), Some(mock::CODE));
    assert_eq!(code_to_send("K7QM-2WXD").as_deref(), Some("K7QM-2WXD"), "the example of TimelyChurch's file");
    // Too few letters and figures are a slip, whatever is between them: never sent.
    for short in ["", "  ", "-", "7LQ3KFN", "7LQ3-KFN", "7LQ3 -- KFN", "WRONG", "A1"] {
        assert_eq!(code_to_send(short), None, "{short:?}");
    }
    // Longer ones, up to the 12 characters TimelyChurch's file allows, go as they are (less
    // the spaces round them); 13 and more don't.
    assert_eq!(code_to_send("ABCDE1234").as_deref(), Some("ABCDE1234"));
    assert_eq!(code_to_send(" abcde12345 ").as_deref(), Some("abcde12345"), "not put in capitals");
    assert_eq!(code_to_send("ABCD-EFGH-12").as_deref(), Some("ABCD-EFGH-12"));
    assert_eq!(code_to_send("ABCDEF123456").as_deref(), Some("ABCDEF123456"));
    for long in ["ABCDEF1234567", "K7QM-2WXD-9ABC", "ABCD EFGH 1234 5"] {
        assert_eq!(code_to_send(long), None, "{long:?}");
    }
    // Other marks: as it is while it is 8 to 12 characters, and never with a control mark.
    assert_eq!(code_to_send("7LQ3_KFN4").as_deref(), Some("7LQ3_KFN4"));
    assert_eq!(code_to_send("7LQ3_KF"), None);
    assert_eq!(code_to_send("K7QM\u{0}2WXD"), None);
}

#[test]
fn the_pairing_codes_cells_take_letters_and_figures_only() {
    // What the cells hold for what the field holds: `None` is the plain field.
    assert_eq!(code_cells("").as_deref(), Some(""));
    assert_eq!(code_cells("demo-20").as_deref(), Some("DEMO20"));
    assert_eq!(code_cells(" 7LQ3 KFN4 ").as_deref(), Some("7LQ3KFN4"));
    assert_eq!(code_cells("ABCDE1234"), None, "nine don't fit");
    assert_eq!(code_cells("7LQ3_KFN4"), None, "nor does another mark");
    // Typing: only letters and figures, in capitals, eight at most.
    assert_eq!(code_typed("7lq3-k!"), "7LQ3K");
    assert_eq!(code_typed("7LQ3KFN49"), "7LQ3KFN4");
    assert_eq!(code_typed("\u{416}a\u{e9}1"), "A1", "letters of other alphabets aren't a code's");
    // Pasting: the cells' letters, or what was pasted for the plain field.
    for pasted in ["7lq3-kfn4", "7LQ3KFN4", " 7LQ3 KFN4 "] {
        assert_eq!(code_pasted(pasted), "7LQ3KFN4", "{pasted:?}");
    }
    assert_eq!(code_pasted("7lq3"), "7LQ3", "part of one fills the first cells");
    assert_eq!(code_pasted(" abcde12345 "), "abcde12345");
    assert_eq!(code_pasted("Code: 7LQ3-KFN4"), "Code: 7LQ3-KFN4");
    // Whatever fills the cells is a code to send.
    assert_eq!(code_to_send(&code_pasted("7lq3-kfn4")).as_deref(), Some("7LQ3-KFN4"));
}

/// The client, the checks and the song uses, against the demo church (`mock`).
mod with_the_demo_church {
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    use super::super::client::{self, Problem, Sent, Services};
    use super::super::mock::{CODE, MockChurch};
    use super::super::store::{Files, ServiceSeen, Settings, SongSeen, UseBook, idempotency_key};
    use super::super::sync::{Connection, Said, Status, songs_to_fetch};
    use super::super::wire::{Id, PairRequest, SongUse};
    use super::*;

    /// A song shown, as a song use says it.
    fn shown(song: &str) -> SongUse {
        SongUse { song_id: Id::new(song), used_at: "2026-12-06T10:15:00+00:00".to_owned(), ..SongUse::default() }
    }

    fn pairing(code: &str) -> PairRequest {
        PairRequest {
            pairing_code: code.to_owned(),
            device_name: "Test Mac".to_owned(),
            app_name: "SoftPresenter".to_owned(),
            app_version: "0.0.0".to_owned(),
        }
    }

    /// The dates a check asks for, from today.
    fn dates() -> (String, String) {
        let today = crate::when::now().date();
        (today.strftime("%Y-%m-%d").to_string(), crate::when::days_after(today, 28).strftime("%Y-%m-%d").to_string())
    }

    /// A folder of this test's own, empty.
    fn folder(name: &str) -> std::path::PathBuf {
        let folder =
            crate::test_folder::folder().join(format!("softpresenter-test-timelychurch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Ticks the connection until `done` says so, for at most ten seconds.
    fn until(connection: &mut Connection, done: impl Fn(&Connection) -> bool) {
        let started = Instant::now();
        while !done(connection) {
            assert!(started.elapsed() < Duration::from_secs(10), "waited too long: {:?}", connection.status);
            connection.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn timelychurchs_own_address_is_built_in_and_used_without_the_testing_aid() {
        assert_eq!(base_from(None), BUILT_IN);
        assert_eq!(base_from(Some("  ")), BUILT_IN, "an empty testing aid is none");
        assert_eq!(client::base(BUILT_IN).as_deref(), Ok(BUILT_IN));
        // The addresses the client builds from it (nothing is asked here).
        let base = base_from(None);
        assert_eq!(client::url(&base, &wire::pair_path()), "https://app.timelychurch.com/api/v1/worship/devices/pair");
        assert_eq!(
            client::url(&base, &wire::services_path("2026-12-06", "2027-01-03")),
            "https://app.timelychurch.com/api/v1/worship/services?from=2026-12-06&to=2027-01-03&per_page=200"
        );
        assert_eq!(
            client::url(&base, &wire::song_path(&Id::new("5"), Some(&Id::new("21")))),
            "https://app.timelychurch.com/api/v1/worship/songs/5?arrangement=21"
        );
        assert_eq!(
            client::url(&base, &wire::song_uses_path()),
            "https://app.timelychurch.com/api/v1/worship/song-uses"
        );
        // A connection made with it says no testing address, and asks nothing until a church pairs.
        let connection = Connection::new(base, None);
        assert_eq!(connection.testing_address(), None);
        assert_eq!(connection.status, Status::NotConnected);
        assert_eq!(connection.church(), "");
    }

    #[test]
    fn a_testing_address_is_https_unless_it_is_this_computer() {
        assert_eq!(base_from(Some(" http://127.0.0.1:4320/api/v1/worship/ ")), "http://127.0.0.1:4320/api/v1/worship");
        assert_eq!(
            client::base("Staging.Example.org/api/v1/worship/").as_deref(),
            Ok("https://staging.example.org/api/v1/worship")
        );
        assert_eq!(client::base("http://127.0.0.1:4320").as_deref(), Ok("http://127.0.0.1:4320"));
        assert_eq!(
            client::base("http://localhost:8080/api/v1/worship").as_deref(),
            Ok("http://localhost:8080/api/v1/worship")
        );
        for refused in [
            "http://grace.example.org/api/v1/worship",
            "ftp://grace.example.org",
            "",
            "grace",
            "user@grace.example.org",
            "https://user:secret@grace.example.org/api",
            "https://grace example.org",
            "https://grace.example.org/api?token=x",
            "https://grace.example.org/api#x",
            "https://grace.example.org/api/../admin",
            "https://grace.example.org//api",
            "https://grace.example.org:/api",
        ] {
            let said = crate::i18n::with_language(crate::i18n::Language::English, || client::base(refused));
            assert!(
                said.as_deref().is_err_and(|why| why.contains("SOFTPRESENTER_TIMELYCHURCH_URL")),
                "{refused}: {said:?}"
            );
        }
        // A connection told to ask at an address that can't be used refuses to pair, asking nothing.
        let mut connection = Connection::new("http://grace.example.org/api/v1/worship".to_owned(), None);
        assert!(connection.pair(CODE).is_err());
        assert_eq!(connection.status, Status::NotConnected);
        assert_eq!(connection.testing_address(), Some("http://grace.example.org/api/v1/worship"));
    }

    #[test]
    fn pairing_takes_only_the_right_code_and_the_token_goes_only_in_its_header() {
        let church = MockChurch::start();
        let wrong = crate::i18n::with_language(crate::i18n::Language::English, || {
            client::pair(&church.base, &pairing("WRONG")).expect_err("refused")
        });
        assert!(matches!(&wrong, Problem::Other(why) if why.contains("pairing code")), "{wrong:?}");
        let paired = client::pair(&church.base, &pairing(CODE)).expect("paired");
        assert_eq!(paired.church, "Demo Church");
        assert_eq!(paired.church_id, Id::new("7"));
        assert!(!format!("{paired:?}").contains(&paired.token), "the token never shows");
        let (from, to) = dates();
        client::services(&church.base, &paired.token, &from, &to, None).expect("listed");
        let asked = format!("GET /api/v1/worship/services?from={from}&to={to}");
        church.with(|demo| {
            assert!(demo.requests.iter().all(|line| !line.contains(&paired.token)), "{:?}", demo.requests);
            assert!(demo.requests.iter().any(|line| line.starts_with(&asked)), "{:?}", demo.requests);
        });
    }

    #[test]
    fn the_services_list_answers_nothing_new_to_its_etag() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        let first = client::services(&church.base, &token, &from, &to, None).expect("listed");
        let Services::Fresh { list, etag, max_age, .. } = first else { panic!("a list") };
        assert_eq!(list.services.len(), 2);
        assert_eq!(etag.as_deref(), Some("\"demo-v0\""));
        assert_eq!(max_age, Some(Duration::from_secs(30)), "a service today: fresh for 30 s");
        let again = client::services(&church.base, &token, &from, &to, etag.as_deref()).expect("asked");
        assert_eq!(again, Services::Unchanged { max_age: Some(Duration::from_secs(30)) }, "a 304 says it too");
        church.with(|demo| demo.version += 1);
        let changed = client::services(&church.base, &token, &from, &to, etag.as_deref()).expect("asked");
        assert!(matches!(changed, Services::Fresh { etag: Some(ref e), .. } if e == "\"demo-v1\""), "{changed:?}");
    }

    #[test]
    fn a_song_reads_with_its_translation_and_a_deleted_one_is_none() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (song, body) = client::song(&church.base, &token, &Id::new("101"), None).expect("asked").expect("a song");
        assert!(body.contains("Morning light"));
        let made = make_song(CHURCH, &song, sp_model::MOST_LINES, 0);
        assert_eq!(made.second.as_deref(), Some("es"));
        assert_eq!(made.song.active_arrangement().map(|a| a.groups.len()), Some(6), "the chorus three times");
        assert_eq!(client::song(&church.base, &token, &Id::new("103"), None), Ok(None), "deleted: 404");
        assert_eq!(client::song(&church.base, &token, &Id::new("../x"), None), Ok(None), "never asked for");
    }

    #[test]
    fn a_refused_token_a_wait_and_no_network_are_told_apart() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        church.with(|demo| demo.wait_next = 1);
        let waited = client::services(&church.base, &token, &from, &to, None);
        assert_eq!(waited, Err(Problem::Wait(Duration::from_secs(1))));
        // A token it doesn't know (401 unauthenticated): refused for now, the token kept.
        church.with(|demo| demo.tokens.clear());
        let unknown = client::services(&church.base, &token, &from, &to, None);
        assert!(
            matches!(&unknown, Err(Problem::Refused { code: Some(code), .. }) if code == "unauthenticated"),
            "{unknown:?}"
        );
        // Only device_revoked disconnects.
        church.with(|demo| demo.revoked.push(token.clone()));
        assert_eq!(client::services(&church.base, &token, &from, &to, None), Err(Problem::Disconnected));
        assert_eq!(client::song(&church.base, &token, &Id::new("101"), None), Err(Problem::Disconnected));
        // Nothing listening there: the network is down, as far as the app can tell.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = format!("http://{}", closed.local_addr().expect("address"));
        drop(closed);
        assert!(matches!(client::services(&address, &token, &from, &to, None), Err(Problem::Unreachable(_))));
    }

    #[test]
    fn a_403_is_refused_for_now_in_timelychurchs_words_and_only_a_401_disconnects() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        let refused_with = |body: serde_json::Value| {
            church.with(|demo| demo.refuse = Some(body.to_string()));
            crate::i18n::with_language(crate::i18n::Language::English, || {
                client::services(&church.base, &token, &from, &to, None)
            })
        };
        let words = |code: Option<&str>, words: &str| {
            Err(Problem::Refused {
                code: code.map(str::to_owned),
                words: words.to_owned(),
                retry_after: None,
                max_age: None,
            })
        };
        assert_eq!(
            refused_with(serde_json::json!({"error": "subscription_inactive", "message": "Your subscription ended."})),
            words(Some("subscription_inactive"), "TimelyChurch says: Your subscription ended.")
        );
        assert_eq!(
            refused_with(serde_json::json!({"error": {"code": "plan_feature_missing", "message": ""}})),
            words(
                Some("plan_feature_missing"),
                "Your church's TimelyChurch plan doesn't include connecting SoftPresenter."
            ),
            "no words of its own: ours for the code"
        );
        assert_eq!(
            refused_with(serde_json::json!({"error": "subscription_inactive"})),
            words(
                Some("subscription_inactive"),
                "Your church's TimelyChurch subscription isn't active, so its services can't come in for now."
            )
        );
        let other = "TimelyChurch turned this computer's requests down for now.";
        assert_eq!(refused_with(serde_json::json!({"error": "something_new"})), words(Some("something_new"), other));
        church.with(|demo| demo.refuse = Some("<html>Forbidden</html>".to_owned()));
        let not_json = crate::i18n::with_language(crate::i18n::Language::English, || {
            client::services(&church.base, &token, &from, &to, None)
        });
        assert_eq!(not_json, words(None, other), "any other 403 is the same");
        // Refused for now, every request says so: a song, a song use (kept, not let go), and
        // pairing (its words, not "that pairing code").
        assert!(matches!(
            refused_with(serde_json::json!({"error": "subscription_inactive", "message": "Ended."})),
            Err(Problem::Refused { .. })
        ));
        assert!(matches!(client::song(&church.base, &token, &Id::new("101"), None), Err(Problem::Refused { .. })));
        let used = shown("101");
        let sent = client::song_use(&church.base, &token, &used, &idempotency_key("x"));
        assert!(matches!(sent, Err(Problem::Refused { .. })), "{sent:?}");
        let paired =
            crate::i18n::with_language(crate::i18n::Language::English, || client::pair(&church.base, &pairing(CODE)));
        assert!(
            matches!(&paired, Err(Problem::Refused { words, .. }) if words == "TimelyChurch says: Ended."),
            "{paired:?}"
        );
        // A 403 that says the device was revoked, and any 401: disconnected.
        assert_eq!(refused_with(serde_json::json!({"error": "device_revoked"})), Err(Problem::Disconnected));
        assert_eq!(
            refused_with(serde_json::json!({"error": "forbidden", "code": "device_revoked"})),
            Err(Problem::Disconnected),
            "device_revoked in any place a code may be"
        );
        assert_eq!(
            refused_with(serde_json::json!({"error": {"code": "device_revoked", "message": "Gone."}})),
            Err(Problem::Disconnected)
        );
        church.with(|demo| {
            demo.refuse = None;
            demo.revoked.push(token.clone());
        });
        assert_eq!(client::services(&church.base, &token, &from, &to, None), Err(Problem::Disconnected));
    }

    #[test]
    fn a_hostile_403_is_shown_cleaned_and_short() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        let message = format!(
            "\u{202e}Renew\u{0}\u{1b}[2J now\r\nat https://example.org/pay\u{2066}{}\u{200b}",
            "x".repeat(10 * 1024)
        );
        let body = serde_json::json!({"error": "subscription_inactive\n\u{202e}", "message": message}).to_string();
        assert!(body.len() > 10_000);
        church.with(|demo| demo.refuse = Some(body));
        let refused = crate::i18n::with_language(crate::i18n::Language::English, || {
            client::services(&church.base, &token, &from, &to, None)
        });
        let Err(Problem::Refused { code, words, .. }) = refused else { panic!("refused for now: {refused:?}") };
        assert_eq!(code, None, "a code with a line break and an override in it is no code");
        let said = words.strip_prefix("TimelyChurch says: ").expect("said as TimelyChurch's");
        assert!(said.starts_with("Renew [2J now at https://example.org/payxxx"), "{said}");
        assert!(said.chars().count() <= 200 && said.ends_with('\u{2026}'), "{}", said.chars().count());
        assert!(!words.chars().any(|c| c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')));
    }

    #[test]
    fn a_song_use_counts_once_however_often_it_is_sent() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let used = SongUse {
            song_id: Id::new("101"),
            arrangement_id: Some(Id::new("1011")),
            used_at: "2026-12-06T10:15:00+00:00".to_owned(),
            service_id: Some(Id::new("setlist-501")),
            service_type: Some("setlist".to_owned()),
            key: Some("G".to_owned()),
        };
        let key = idempotency_key("church/setlist/setlist-501|church/song/101/arrangement/1011");
        assert_eq!(client::song_use(&church.base, &token, &used, &key), Ok(Sent::Recorded));
        assert_eq!(client::song_use(&church.base, &token, &used, &key), Ok(Sent::Recorded), "a retry");
        church.with(|demo| {
            assert_eq!((demo.uses.len(), demo.use_posts), (1, 2), "sent twice, counted once");
            assert_eq!(demo.uses[0].1["song_id"], serde_json::json!(101), "a whole number goes as a number");
            assert_eq!(demo.uses[0].1["arrangement_id"], serde_json::json!(1011));
            assert_eq!(demo.uses[0].1["service_id"], serde_json::json!("setlist-501"));
        });
    }

    #[test]
    fn pairing_gives_the_church_and_its_scopes_and_only_a_422_is_the_code() {
        let church = MockChurch::start();
        let paired = client::pair(&church.base, &pairing(CODE)).expect("paired");
        assert_eq!(paired.token.len(), 44);
        assert_eq!(paired.church_id, Id::new("7"));
        assert_eq!(paired.scopes, Some(vec!["worship:read".to_owned(), "song-use:write".to_owned()]));
        // A 404 (no Worship API there) is said as TimelyChurch's answer, not as the code.
        church.with(|demo| demo.off = true);
        let lost = crate::i18n::with_language(crate::i18n::Language::English, || {
            client::pair(&church.base, &pairing(CODE)).expect_err("not paired")
        });
        assert!(
            matches!(&lost, Problem::Other(why) if why.contains("404") && !why.contains("pairing code")),
            "{lost:?}"
        );
    }

    #[test]
    fn a_song_use_with_a_key_longer_than_timelychurch_takes_goes_without_it() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let long = SongUse { key: Some("Ebm/Bb, then C".to_owned()), ..shown("101") };
        assert_eq!(client::song_use(&church.base, &token, &long, &idempotency_key("long key")), Ok(Sent::Recorded));
        let fits = SongUse { key: Some("C#m".to_owned()), ..shown("102") };
        assert_eq!(client::song_use(&church.base, &token, &fits, &idempotency_key("short key")), Ok(Sent::Recorded));
        church.with(|demo| {
            assert_eq!(demo.uses.len(), 2, "both taken");
            assert_eq!(demo.uses[0].1["key"], serde_json::Value::Null, "the key left out, not the use");
            assert_eq!(demo.uses[1].1["key"], serde_json::json!("C#m"));
        });
    }

    #[test]
    fn the_same_key_again_with_another_body_is_taken_as_told() {
        // TimelyChurch answers 409: a use's key is made from its service and its song, so it has
        // that song in that service already.
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let key = idempotency_key("svc|101");
        assert_eq!(client::song_use(&church.base, &token, &shown("101"), &key), Ok(Sent::Recorded));
        let later = SongUse { used_at: "2026-12-06T11:00:00+00:00".to_owned(), ..shown("101") };
        assert_eq!(client::song_use(&church.base, &token, &later, &key), Ok(Sent::Recorded));
        church.with(|demo| assert_eq!((demo.uses.len(), demo.use_posts), (1, 2), "counted once"));
    }

    #[test]
    fn a_device_without_the_song_use_scope_counts_nothing_and_isnt_paused() {
        let church = MockChurch::start();
        church.with(|demo| demo.scopes = vec!["worship:read"]);
        let (mut connection, files, root) = paired(&church, "no-song-use-scope");
        assert_eq!(connection.settings.scopes, Some(vec!["worship:read".to_owned()]));
        assert!(!connection.may_tell_uses());
        assert!(!connection.count_use("s|101", shown("101")), "nothing counted");
        assert!(files.uses().queued.is_empty());
        // One queued anyway (before the device lost the scope, say): TimelyChurch's 403
        // insufficient_scope lets it go, and pauses nothing.
        assert!(connection.uses.count("s|102", shown("102")));
        until(&mut connection, |c| c.uses.queued.is_empty());
        assert_eq!(church.with(|demo| (demo.use_posts, demo.uses.len())), (1, 0));
        assert_eq!(connection.status, Status::Connected);
        check_once(&mut connection);
        assert_eq!(connection.status, Status::Connected, "the services still come");
        assert!(connection.waiting.is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_use_book_counts_a_song_once_per_service_with_a_lasting_key() {
        let mut book = UseBook::default();
        assert!(book.count("svc/1|song/9", SongUse::default()));
        assert!(!book.count("svc/1|song/9", SongUse::default()), "once per service");
        assert!(book.count("svc/2|song/9", SongUse::default()), "another service counts again");
        assert_eq!(book.queued.len(), 2);
        let key = book.queued[0].key.clone();
        assert_eq!(key, idempotency_key("svc/1|song/9"), "the same use always has the same key");
        assert_eq!(key.len(), 36);
        let kept: UseBook = serde_json::from_str(&serde_json::to_string(&book).expect("writes")).expect("reads");
        assert_eq!(kept, book, "kept on disk as it is");
        book.sent(&[key]);
        assert_eq!(book.queued.len(), 1);
        assert!(!book.count("svc/1|song/9", SongUse::default()), "sent, and still counted");
    }

    #[test]
    fn only_songs_that_may_have_changed_are_fetched() {
        let reply = serde_json::json!({"services": [super::sunday_setlist()], "next_cursor": null});
        let list = ServicesReply::read(&reply.to_string()).expect("reads");
        let base = "https://test.example.org/api/v1/worship";
        let church = church_part(base, Some(&Id::new("7")));
        let settings = |seen: Vec<SongSeen>, updated: Option<&str>| Settings {
            address: base.to_owned(),
            church_id: Some(Id::new("7")),
            songs: seen,
            services: vec![ServiceSeen {
                key: format!("{church}/setlist/setlist-501"),
                updated_at: updated.map(str::to_owned),
                date: None,
            }],
            ..Settings::default()
        };
        let seen = |song: &str, fetched_at: i64, gone: bool| SongSeen {
            song: Id::new(song),
            arrangement: None,
            key: format!("{church}/song/{song}"),
            updated_at: None,
            fetched_at,
            gone,
        };
        let now = 100_000;
        let ids = |wanted: Vec<(Id, Option<Id>)>| wanted.into_iter().map(|(song, _)| song.0).collect::<Vec<_>>();
        let library: HashSet<String> = ["101", "102", "103"].iter().map(|s| format!("{church}/song/{s}")).collect();
        // Never fetched: each, once, in the setlist's order.
        assert_eq!(ids(songs_to_fetch(&list, &settings(Vec::new(), None), &library, now)), ["101", "102", "103"]);
        // Fetched an hour ago, in the library, the setlist as it was: none.
        let fresh = vec![seen("101", now - 3600, false), seen("102", now - 3600, false), seen("103", now - 3600, true)];
        let unchanged = settings(fresh.clone(), Some("2026-11-20T10:00:00Z"));
        assert!(songs_to_fetch(&list, &unchanged, &library, now).is_empty());
        // The setlist changed: its songs again (not the one TimelyChurch deleted).
        let changed = settings(fresh, Some("2026-11-01T00:00:00Z"));
        assert_eq!(ids(songs_to_fetch(&list, &changed, &library, now)), ["101", "102"]);
        // A day later: every one again, the deleted one too (it may be back).
        assert_eq!(ids(songs_to_fetch(&list, &unchanged, &library, now + 86_400)), ["101", "102", "103"]);
        // A song gone from the library is fetched again.
        let without: HashSet<String> = library.iter().filter(|key| !key.ends_with("/102")).cloned().collect();
        assert_eq!(ids(songs_to_fetch(&list, &unchanged, &without, now)), ["102"]);
        // The list says when a song last changed.
        let mut told = list.clone();
        told.services[0].items[1].song_updated_at = Some("2026-11-23T00:00:00Z".to_owned());
        assert_eq!(ids(songs_to_fetch(&told, &unchanged, &library, now)), ["101"]);
        // Every item says (TimelyChurch, December 2026): a song is fetched again only when what
        // the list says moves from what it said at the last fetch.
        let mut stamped = list.clone();
        for item in &mut stamped.services[0].items {
            item.song_updated_at = Some("2026-11-23T00:00:00Z".to_owned());
        }
        let stamp = |song: &str| super::super::sync::listed_stamp(&stamped, &Id::new(song), None);
        assert_eq!(stamp("101").as_deref(), Some("2026-11-23T00:00:00Z"));
        assert_eq!(stamp("999"), None);
        let seen_as_listed =
            |song: &str, gone: bool| SongSeen { updated_at: stamp(song), ..seen(song, now - 3600, gone) };
        let as_listed = vec![seen_as_listed("101", false), seen_as_listed("102", false), seen_as_listed("103", true)];
        let as_listed_then = |updated: Option<&str>| settings(as_listed.clone(), updated);
        assert!(songs_to_fetch(&stamped, &as_listed_then(Some("2026-11-20T10:00:00Z")), &library, now).is_empty());
        assert!(
            songs_to_fetch(&stamped, &as_listed_then(Some("2026-11-01T00:00:00Z")), &library, now).is_empty(),
            "the setlist changed, its songs didn't: none"
        );
        assert!(
            songs_to_fetch(&stamped, &as_listed_then(Some("2026-11-20T10:00:00Z")), &library, now + 86_400).is_empty(),
            "a day later: none"
        );
        let mut moved = stamped.clone();
        moved.services[0].items[2].song_updated_at = Some("2026-12-01T09:00:00Z".to_owned());
        assert_eq!(ids(songs_to_fetch(&moved, &as_listed_then(Some("2026-11-20T10:00:00Z")), &library, now)), ["102"]);
        moved.services[0].items[0].song_updated_at = Some("2026-12-01T09:00:00Z".to_owned());
        assert_eq!(
            ids(songs_to_fetch(&moved, &as_listed_then(Some("2026-11-20T10:00:00Z")), &library, now)),
            ["102", "103"],
            "the deleted one too, once its time moves"
        );
        assert_eq!(
            ids(songs_to_fetch(&stamped, &as_listed_then(Some("2026-11-20T10:00:00Z")), &without, now)),
            ["102"],
            "gone from the library: fetched again"
        );
    }

    #[test]
    fn the_next_check_follows_max_age_with_up_to_a_tenth_more() {
        use super::super::sync::check_interval;
        let secs = Duration::from_secs;
        assert_eq!(check_interval(Some(secs(30)), 0), secs(30), "never sooner than it is fresh");
        assert_eq!(check_interval(Some(secs(30)), 100), secs(33));
        assert_eq!(check_interval(Some(secs(300)), 50), secs(315));
        for roll in [0, 1, 7, 99, 100, 101, 12_345, u64::MAX] {
            let next = check_interval(Some(secs(30)), roll);
            assert!(next >= secs(30) && next <= secs(33), "{roll}: {next:?}");
        }
        assert_eq!(check_interval(None, 0), secs(300), "no max-age: five minutes");
        assert_eq!(check_interval(Some(secs(0)), 0), secs(30), "never more often than every 30 s");
        assert_eq!(check_interval(Some(secs(86_400)), 0), secs(3600), "never less often than hourly");
        assert_eq!(client::max_age("private, max-age=30, must-revalidate"), Some(secs(30)));
        assert_eq!(client::max_age("Max-Age=300"), Some(secs(300)));
        assert_eq!(client::max_age("no-store"), None);
        assert_eq!(client::max_age("max-age=soon"), None);
    }

    #[test]
    fn failures_back_off_from_30_seconds_to_10_minutes() {
        use super::super::sync::backoff;
        let waits: Vec<u64> = (1..=8).map(|failures| backoff(failures).as_secs()).collect();
        assert_eq!(waits, [30, 60, 120, 240, 480, 600, 600, 600]);
        assert_eq!(backoff(u32::MAX).as_secs(), 600);
        // On the connection: checks that fail in a row wait longer each time, back to 30 s once
        // TimelyChurch answers (no token and no files: nothing here asks the network).
        let mut connection = Connection::new("http://127.0.0.1:9".to_owned(), None);
        connection.status = Status::Connected;
        let next = |connection: &mut Connection| {
            connection.tick().expect("due").saturating_duration_since(Instant::now()).as_secs_f64()
        };
        for expected in [30.0, 60.0, 120.0] {
            connection.trouble_with(Problem::Server("TimelyChurch answered with a problem (503).".to_owned()), true);
            let due = next(&mut connection);
            assert!(due > expected - 5.0 && due <= expected, "{expected}: {due}");
        }
        // A send that fails counts on the same clock: the next check that fails waits 480 s.
        connection.trouble_with(Problem::Unreachable("timeout".to_owned()), false);
        connection.trouble_with(Problem::Unreachable("timeout".to_owned()), true);
        let due = next(&mut connection);
        assert!(due > 475.0 && due <= 480.0, "checks and sends share the clock: {due}");
    }

    #[test]
    fn no_more_than_so_many_requests_begin_in_a_minute() {
        use super::super::client::wait_for_room;
        let start = Instant::now();
        let minute = Duration::from_secs(60);
        let at = |secs: u64| start + Duration::from_secs(secs);
        let begun: std::collections::VecDeque<Instant> = (0..3).map(at).collect();
        assert_eq!(wait_for_room(&begun, at(10), 4, minute), None, "room for a fourth");
        assert_eq!(
            wait_for_room(&begun, at(10), 3, minute),
            Some(Duration::from_secs(50)),
            "until the first is a minute old"
        );
        assert_eq!(wait_for_room(&begun, at(60), 3, minute), None, "the first is a minute old");
        assert_eq!(wait_for_room(&begun, at(61), 2, minute), None);
        assert_eq!(wait_for_room(&begun, at(30), 2, minute), Some(Duration::from_secs(31)));
        const { assert!(client::MOST_A_MINUTE < 60, "room under TimelyChurch's 60 a minute") };
    }

    #[test]
    fn a_connection_pairs_checks_and_sends_song_uses() {
        let church = MockChurch::start();
        let root = folder("connection");
        let files = Files::at(root.clone());
        let mut connection = Connection::new(church.base.clone(), Some(files.clone()));
        assert_eq!(connection.status, Status::NotConnected);
        assert!(connection.pair("  ").is_err(), "no code");
        // TimelyChurch's codes are 8 to 12 characters: any other is refused here and never sent,
        // as each wrong code sent counts against the computer's 5 an hour.
        for wrong_length in ["WRONG", "K7QM-2WXD-9ABC", "K7QM\u{0}2WX"] {
            assert!(connection.pair(wrong_length).is_err(), "{wrong_length:?}");
            assert_eq!(connection.status, Status::NotConnected);
        }
        assert!(church.with(|demo| demo.requests.is_empty()), "nothing sent for them");
        // A wrong code of the right length: TimelyChurch's 422, said in a sentence.
        connection.pair(" WRNG-0000 ").expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::NotConnected);
        assert!(connection.trouble.is_some(), "why, in a sentence (in the language set)");
        church.with(|demo| {
            assert_eq!(demo.requests.len(), 1, "{:?}", demo.requests);
            assert!(demo.requests[0].starts_with("POST /api/v1/worship/devices/pair"), "{:?}", demo.requests);
        });
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        assert_eq!(connection.settings.church, "Demo Church");
        assert_eq!(connection.settings.church_id, Some(Id::new("7")));
        let first_church = connection.church();
        assert!(first_church.ends_with("/church-7"), "{first_church}");
        assert!(connection.said.contains(&Said::Connected("Demo Church".to_owned())));
        assert_eq!(files.settings().church, "Demo Church");
        let kept = std::fs::read_to_string(root.join("settings.json")).unwrap_or_default();
        assert!(kept.contains("Demo Church") && !kept.contains("tcw_"), "the token is never in a file");
        let today = crate::when::now().date();
        // A check: the list and every song in it, the deleted one noted.
        connection.check_now().expect("asked");
        assert!(connection.check_due());
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| c.waiting.is_some());
        let fetched = connection.waiting.clone().expect("found");
        assert!(fetched.fresh);
        let songs: Vec<&str> = fetched.songs.iter().map(|((song, _), _)| song.as_str()).collect();
        assert_eq!(songs, ["101", "102"]);
        assert_eq!(fetched.gone, [(Id::new("103"), None)]);
        assert!(files.song(&connection.church(), &Id::new("101"), None).is_some(), "each song kept as sent");
        assert!(files.song("church-8", &Id::new("101"), None).is_none(), "for this church only");
        assert!(!connection.check_due(), "the next check comes when the answer is stale");
        connection.applied(&fetched);
        assert_eq!(files.cached().and_then(|c| c.etag).as_deref(), Some("\"demo-v0\""), "kept once applied");
        // The next check: nothing changed, a short answer, and the list kept stands for it:
        // nothing to apply, and the next is due once the answer is stale (30 s with a service
        // today), up to a tenth later.
        let in_library = seen_as_applied(&mut connection, &fetched);
        let settings_before = std::fs::read_to_string(root.join("settings.json")).unwrap_or_default();
        connection.check_now().expect("asked");
        connection.start_check(in_library, today, crate::when::unix_now());
        until(&mut connection, |c| !c.checking());
        assert!(connection.waiting.is_none(), "nothing new: nothing waits to be applied");
        assert_eq!(connection.trouble, None);
        church.with(|demo| assert!(demo.requests.iter().any(|line| line.contains("if-none-match: \"demo-v0\""))));
        let due = connection.tick().expect("the next check is due later").saturating_duration_since(Instant::now());
        assert!(due > Duration::from_secs(25) && due <= Duration::from_secs(33), "{due:?}");
        assert_eq!(
            std::fs::read_to_string(root.join("settings.json")).unwrap_or_default(),
            settings_before,
            "nothing written for a check that found nothing new"
        );
        // A song shown: counted once, sent once.
        let used = shown("101");
        assert!(connection.count_use("s|101", used.clone()));
        assert!(!connection.count_use("s|101", used));
        until(&mut connection, |c| c.uses.queued.is_empty());
        church.with(|demo| assert_eq!((demo.uses.len(), demo.use_posts), (1, 1)));
        assert!(files.uses().queued.is_empty() && files.uses().counted == ["s|101"]);
        // Disconnected in TimelyChurch: said, and nothing more is asked.
        church.with(|demo| {
            let given = std::mem::take(&mut demo.tokens);
            demo.revoked.extend(given);
        });
        connection.waiting = None;
        connection.check_now().expect("asked");
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| c.status != Status::Connected);
        assert_eq!(connection.status, Status::Disconnected);
        assert!(connection.said.contains(&Said::Disconnected));
        assert!(connection.trouble.is_some());
        assert!(!files.settings().connected && files.settings().disconnected_there);
        assert!(files.cached().is_none(), "the list's ETag goes with the connection");
        assert!(connection.check_now().is_err());
        // Another church, at the same address (every church's computers ask at one): told apart by
        // its id, and the last one's songs shown are never told to it.
        church.with(|demo| demo.church = serde_json::json!({"id": 8, "name": "Second Church"}));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        assert_eq!(connection.settings.church, "Second Church");
        assert!(connection.church().ends_with("/church-8") && connection.church() != first_church);
        assert!(connection.uses.counted.is_empty() && files.uses().counted.is_empty());
        assert!(connection.settings.songs.is_empty(), "nothing seen of the last church counts");
        let _ = std::fs::remove_dir_all(root);
    }

    /// Records what the app's applying records of a check (the songs fetched or gone, as the
    /// list said them, and the services as seen), and saves it: the library keys of the songs.
    fn seen_as_applied(connection: &mut Connection, fetched: &super::super::sync::Fetched) -> HashSet<String> {
        let church = connection.church();
        let now = crate::when::unix_now();
        let listed = |song: &Id, arrangement: Option<&Id>| fetched.stamp(song, arrangement);
        let mut keys = HashSet::new();
        for ((song, arrangement), _) in &fetched.songs {
            let key = crate::timelychurch::song_key(&church, song, arrangement.as_ref());
            keys.insert(key.clone());
            let updated_at = listed(song, arrangement.as_ref());
            let seen = SongSeen {
                song: song.clone(),
                arrangement: arrangement.clone(),
                key,
                updated_at,
                fetched_at: now,
                gone: false,
            };
            connection.settings.saw_song(seen);
        }
        for (song, arrangement) in &fetched.gone {
            let key = crate::timelychurch::song_key(&church, song, arrangement.as_ref());
            let updated_at = listed(song, arrangement.as_ref());
            let seen = SongSeen {
                song: song.clone(),
                arrangement: arrangement.clone(),
                key,
                updated_at,
                fetched_at: now,
                gone: true,
            };
            connection.settings.saw_song(seen);
        }
        connection.settings.services = crate::timelychurch::to_follow(&fetched.list.services)
            .iter()
            .map(|(service, _)| ServiceSeen {
                key: crate::timelychurch::service_key(&church, &crate::timelychurch::Made::of(service)),
                updated_at: service.updated_at.clone(),
                date: service.date.clone(),
            })
            .collect();
        connection.save_settings();
        keys
    }

    /// Pairs a new connection with the demo church, with files of its own.
    fn paired(church: &MockChurch, name: &str) -> (Connection, Files, std::path::PathBuf) {
        let root = folder(name);
        let files = Files::at(root.clone());
        let mut connection = Connection::new(church.base.clone(), Some(files.clone()));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        (connection, files, root)
    }

    /// Runs one check now and takes in its answer.
    fn check_once(connection: &mut Connection) {
        connection.check_now().expect("asked");
        assert!(connection.check_due());
        let today = crate::when::now().date();
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(connection, |c| !c.checking());
    }

    /// What can't be saved is said once, however many tries fail, and is there once a try works.
    #[test]
    fn what_cant_be_saved_is_said_once_and_tried_again() {
        let church = MockChurch::start();
        let (mut connection, files, root) = paired(&church, "not-saved");
        connection.said.clear();
        // Folders stand where the two files are written.
        let parts = ["settings.json.part", "song-uses.json.part"].map(|name| root.join(name));
        for part in &parts {
            std::fs::create_dir_all(part).expect("a folder in the way");
        }
        connection.settings.let_go.push("s".to_owned());
        connection.save_settings();
        assert!(connection.count_use("s|101", shown("101")));
        connection.save_again();
        let said = |connection: &Connection| {
            connection.said.iter().filter(|said| matches!(said, crate::timelychurch::sync::Said::NotSaved(_))).count()
        };
        assert_eq!(said(&connection), 1, "{:?}", connection.said);
        assert!(files.settings().let_go.is_empty() && files.uses().counted.is_empty(), "not written yet");
        for part in &parts {
            std::fs::remove_dir(part).expect("out of the way");
        }
        until(&mut connection, |_| !files.settings().let_go.is_empty() && !files.uses().counted.is_empty());
        assert_eq!(said(&connection), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A service whose new playlist isn't in the playlists' file yet isn't saved as followed,
    /// whoever saves the settings, until it is.
    #[test]
    fn a_service_is_saved_as_followed_once_its_playlist_is_written() {
        let church = MockChurch::start();
        let (mut connection, files, root) = paired(&church, "held-back");
        let seen = |key: &str| ServiceSeen { key: key.to_owned(), ..ServiceSeen::default() };
        connection.settings.services = vec![seen("old"), seen("new")];
        connection.hold_new_services(["new".to_owned()]);
        connection.save_settings();
        connection.save_settings();
        assert_eq!(files.settings().services, [seen("old")]);
        assert_eq!(connection.settings.services.len(), 2, "known meanwhile");
        connection.playlists_written();
        assert_eq!(files.settings().services, [seen("old"), seen("new")]);
        let _ = std::fs::remove_dir_all(root);
    }

    /// A song changed by TimelyChurch whose file isn't written yet is saved as never fetched,
    /// whoever saves the settings, until it is: a start meanwhile fetches it again.
    #[test]
    fn a_song_is_saved_as_fetched_once_its_file_is_written() {
        let church = MockChurch::start();
        let (mut connection, files, root) = paired(&church, "held-song");
        let seen = |song: &str, updated_at: Option<&str>, fetched_at: i64| SongSeen {
            song: Id::new(song),
            key: format!("s{song}"),
            updated_at: updated_at.map(str::to_owned),
            fetched_at,
            ..SongSeen::default()
        };
        let both = vec![seen("101", Some("2026-11-24"), 1000), seen("102", Some("2026-11-24"), 1000)];
        connection.settings.songs.clone_from(&both);
        connection.hold_song("s101".to_owned());
        connection.save_settings();
        connection.save_settings();
        assert_eq!(files.settings().songs, [seen("101", None, 0), both[1].clone()]);
        assert_eq!(connection.settings.songs, both, "known meanwhile");
        connection.songs_written(["s102".to_owned()]);
        assert_eq!(files.settings().songs[0], seen("101", None, 0), "another song's file");
        connection.songs_written(["s101".to_owned()]);
        assert_eq!(files.settings().songs, both);
        assert!(!connection.holds_songs());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_switched_off_api_is_a_404_and_song_uses_wait_for_it() {
        let church = MockChurch::start();
        let (mut connection, files, root) = paired(&church, "switched-off");
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("found");
        connection.applied(&fetched);
        // Switched off: the list is a 404, said in the card, and asked again later.
        church.with(|demo| demo.off = true);
        let token = super::super::token::load(&church.base).expect("read").expect("kept");
        let (from, to) = dates();
        assert!(matches!(client::services(&church.base, &token, &from, &to, None), Err(Problem::NotFound(_))));
        let used = shown("101");
        let sent = client::song_use(&church.base, &token, &used, &idempotency_key("direct"));
        assert!(matches!(sent, Ok(Sent::NotFound(_))), "{sent:?}");
        // A song shown meanwhile: its use answered 404 is kept, not let go, and a check asked for.
        assert!(connection.count_use("s|101", used));
        until(&mut connection, |c| c.uses.queued.first().is_some_and(|q| q.not_found));
        assert!(connection.check_due(), "a check, to see whether the API is on");
        check_once(&mut connection);
        assert_eq!(connection.status, Status::Connected, "the connection stays");
        assert!(connection.trouble.as_deref().is_some_and(|t| t.contains("404")), "{:?}", connection.trouble);
        let posts = church.with(|demo| demo.use_posts);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(200) {
            connection.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(church.with(|demo| demo.use_posts), posts, "nothing sent while the API is off");
        assert_eq!(files.uses().queued.len(), 1, "kept on disk");
        // Switched on: the next list is answered, and the use goes.
        church.with(|demo| demo.off = false);
        check_once(&mut connection);
        assert_eq!(connection.trouble, None);
        until(&mut connection, |c| c.uses.queued.is_empty());
        church.with(|demo| assert_eq!(demo.uses.iter().filter(|(_, u)| u["song_id"] == 101).count(), 1));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_song_use_timelychurch_doesnt_know_goes_after_a_second_404_with_the_api_on() {
        let church = MockChurch::start();
        let (mut connection, files, root) = paired(&church, "unknown-song");
        // 103 is a song the demo church deleted.
        assert!(connection.count_use("s|103", shown("103")));
        until(&mut connection, |c| c.uses.queued.first().is_some_and(|q| q.not_found));
        assert_eq!(church.with(|demo| demo.use_posts), 1);
        // The list is answered (the API is on): the second 404 lets it go.
        check_once(&mut connection);
        until(&mut connection, |c| c.uses.queued.is_empty());
        assert_eq!(church.with(|demo| (demo.use_posts, demo.uses.len())), (2, 0));
        assert!(files.uses().queued.is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn one_request_at_a_time_for_a_check_and_song_uses_together() {
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "one-at-a-time");
        church.with(|demo| demo.slow_ms = 15);
        for song in ["101", "102", "101"] {
            let service = format!("svc{}|{song}", connection.uses.queued.len());
            assert!(connection.count_use(&service, shown(song)));
        }
        // The song uses start sending at the next tick, and a check starts with them.
        connection.tick();
        check_once(&mut connection);
        until(&mut connection, |c| c.uses.queued.is_empty() && !c.checking());
        church.with(|demo| assert_eq!(demo.uses.len(), 3));
        assert_eq!(church.most_at_once(), 1, "never two requests at once");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_wait_met_while_fetching_songs_keeps_what_was_fetched() {
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "wait-part-way");
        church.with(|demo| demo.wait_song = Some("102".to_owned()));
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("what was fetched is kept");
        let songs: Vec<&str> = fetched.songs.iter().map(|((song, _), _)| song.as_str()).collect();
        assert_eq!(songs, ["101"]);
        let failed: Vec<&str> = fetched.failed.iter().map(|(song, _)| song.as_str()).collect();
        assert_eq!(failed, ["102", "103"], "the rest are asked for at the next check");
        assert_eq!(fetched.wait, Some(Duration::from_secs(1)));
        church.with(|demo| {
            assert!(
                !demo.requests.iter().any(|line| line.starts_with("GET /api/v1/worship/songs/103")),
                "not asked after the wait"
            );
        });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_song_that_fails_on_timelychurchs_side_stops_the_check_and_the_next_backs_off() {
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "song-503");
        // Fresh for five minutes, so a next check 30 s on can only be the backoff.
        church.with(|demo| {
            demo.max_age = Some(300);
            demo.fail_song = Some("102".to_owned());
        });
        let due_in = |connection: &mut Connection| {
            connection.tick().expect("due").saturating_duration_since(Instant::now()).as_secs_f64()
        };
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("what was fetched is kept");
        assert!(fetched.backed_off);
        let songs: Vec<&str> = fetched.songs.iter().map(|((song, _), _)| song.as_str()).collect();
        assert_eq!(songs, ["101"]);
        let failed: Vec<&str> = fetched.failed.iter().map(|(song, _)| song.as_str()).collect();
        assert_eq!(failed, ["102", "103"], "stopped at the failing song");
        church
            .with(|demo| assert!(!demo.requests.iter().any(|line| line.starts_with("GET /api/v1/worship/songs/103"))));
        let due = due_in(&mut connection);
        assert!(due > 25.0 && due <= 30.0, "the backoff, not the list's five minutes: {due}");
        // Failing again: longer.
        check_once(&mut connection);
        let due = due_in(&mut connection);
        assert!(due > 55.0 && due <= 60.0, "{due}");
        // Mended: the list's max-age again.
        church.with(|demo| demo.fail_song = None);
        check_once(&mut connection);
        assert!(!connection.waiting.as_ref().is_some_and(|f| f.backed_off));
        let due = due_in(&mut connection);
        assert!(due > 295.0 && due <= 330.0, "{due}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_pause_resumes_by_itself_once_timelychurch_answers() {
        use super::super::sync::paused_interval;
        let secs = Duration::from_secs;
        assert_eq!(paused_interval(None, None, 0), secs(15 * 60), "nothing said: 15 minutes");
        assert_eq!(paused_interval(None, None, 100), secs(990), "up to a tenth more");
        assert_eq!(paused_interval(Some(secs(2)), Some(secs(600)), 0), secs(2), "Retry-After first");
        assert_eq!(paused_interval(None, Some(secs(600)), 0), secs(600), "then max-age");
        assert_eq!(paused_interval(None, Some(secs(0)), 0), secs(30), "max-age=0 isn't a loop");
        assert_eq!(paused_interval(Some(secs(3 * 86_400)), None, 0), secs(86_400), "a day at most");
        // Paused with "ask again in 2 s"; the church renews at once. With no Check Now, as the app
        // runs: nothing is asked for 2 s, then one check, which ends the pause.
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "pause-resumes");
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("found");
        connection.applied(&fetched);
        connection.said.clear();
        church.with(|demo| {
            demo.refuse = Some(r#"{"error": "subscription_inactive"}"#.to_owned());
            demo.refuse_retry_after = Some(2);
        });
        // Taken before the refusal comes, so the clock it sets starts after this.
        let refused_at = Instant::now();
        check_once(&mut connection);
        assert_eq!(connection.status, Status::Refused);
        let asked = church.with(|demo| {
            demo.refuse = None;
            demo.requests.len()
        });
        let today = crate::when::now().date();
        let mut timed = None;
        while connection.status == Status::Refused || connection.checking() {
            assert!(refused_at.elapsed() < Duration::from_secs(10), "it never asked again");
            connection.tick();
            if connection.check_due() {
                assert!(timed.is_none(), "one timed check");
                assert_eq!(church.with(|demo| demo.requests.len()), asked, "nothing asked before the clock");
                timed = Some(refused_at.elapsed());
                connection.start_check(HashSet::new(), today, crate::when::unix_now());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let timed = timed.expect("a timed check");
        assert!(timed >= Duration::from_secs(2), "no sooner than Retry-After: {timed:?}");
        assert_eq!(connection.status, Status::Connected, "the pause ended by itself");
        assert_eq!(connection.trouble, None, "Paused is gone from the card");
        assert_eq!(connection.said.len(), 1, "the pause said once: {:?}", connection.said);
        assert!(matches!(connection.said[0], Said::Refused(_)));
        church.with(|demo| {
            assert!(demo.requests[asked].starts_with("GET /api/v1/worship/services"), "{:?}", demo.requests)
        });
        let _ = std::fs::remove_dir_all(root);
    }

    /// The token kept for the church at this address, once the threads that forget it are done.
    fn token_after_a_moment(address: &str) -> Option<String> {
        let started = Instant::now();
        loop {
            let token = super::super::token::load(address).ok().flatten();
            if token.is_none() || started.elapsed() > Duration::from_millis(500) {
                return token;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_refusal_keeps_the_token_says_so_once_and_asks_again_only_on_a_slow_clock() {
        let church = MockChurch::start();
        let root = folder("refused");
        let files = Files::at(root.clone());
        let mut connection = Connection::new(church.base.clone(), Some(files.clone()));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        let today = crate::when::now().date();
        connection.check_now().expect("asked");
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| c.waiting.is_some());
        let fetched = connection.waiting.clone().expect("found");
        connection.applied(&fetched);
        connection.said.clear();
        // The church's subscription ends: refused for now, in its words.
        church.with(|demo| {
            demo.refuse = Some(
                serde_json::json!({"error": "subscription_inactive", "message": "Subscription inactive\u{202e} since Monday."})
                    .to_string(),
            )
        });
        connection.check_now().expect("asked");
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| c.status != Status::Connected);
        assert_eq!(connection.status, Status::Refused);
        let trouble = connection.trouble.clone().expect("said in the card");
        assert!(trouble.contains("Subscription inactive since Monday."), "{trouble}");
        assert_eq!(connection.said, [super::super::sync::Said::Refused(trouble.clone())], "once, for the notices");
        // The token, the connection and the list kept all stay.
        assert!(token_after_a_moment(&church.base).is_some(), "the token is kept");
        let kept = files.settings();
        assert!(kept.connected && !kept.disconnected_there, "{kept:?}");
        assert!(files.cached().is_some(), "the list kept stays");
        // Paused: the next check is 15 minutes on (up to a tenth more: the 403 said nothing of
        // when), nothing is asked before it, whatever is counted meanwhile, and the song shown
        // waits on disk.
        let due_in = |connection: &mut Connection| {
            connection.tick().expect("a check is due later").saturating_duration_since(Instant::now()).as_secs_f64()
        };
        let paused_clock = |due: f64| due > 14.0 * 60.0 && due <= 16.5 * 60.0;
        let asked = church.with(|demo| demo.requests.len());
        assert!(connection.count_use("s|101", shown("101")));
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(300) {
            let due = due_in(&mut connection);
            assert!(paused_clock(due), "the paused clock, and nothing sooner: {due}");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!connection.check_due());
        assert_eq!(church.with(|demo| demo.requests.len()), asked, "{:?}", church.with(|demo| demo.requests.clone()));
        assert_eq!(files.uses().queued.len(), 1);
        // Try Again, still refused: asked once, and nothing new said.
        connection.check_now().expect("Try Again is taken");
        assert!(connection.check_due());
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| !c.checking());
        assert_eq!(connection.status, Status::Refused);
        assert_eq!(church.with(|demo| demo.requests.len()), asked + 1, "the services, once");
        assert_eq!(connection.said.len(), 1, "{:?}", connection.said);
        let due = due_in(&mut connection);
        assert!(paused_clock(due), "{due}");
        // A paused check that can't reach it stays paused, in its words, on the paused clock; one
        // asked to wait waits as asked (up to a tenth more).
        connection.trouble_with(Problem::Unreachable("TimelyChurch couldn't be reached (timeout).".to_owned()), true);
        assert_eq!(connection.status, Status::Refused);
        assert_eq!(connection.trouble.as_deref(), Some(trouble.as_str()), "the pause's words stay");
        let due = due_in(&mut connection);
        assert!(paused_clock(due), "{due}");
        connection.trouble_with(Problem::Wait(Duration::from_secs(2)), true);
        assert_eq!(connection.status, Status::Refused);
        assert!(!connection.check_due());
        let due = due_in(&mut connection);
        assert!(due <= 2.3, "the wait asked for, up to a tenth more: {due}");
        // Renewed: Try Again brings it back, and the song shown is sent.
        church.with(|demo| demo.refuse = None);
        connection.check_now().expect("asked");
        connection.start_check(HashSet::new(), today, crate::when::unix_now());
        until(&mut connection, |c| c.status == Status::Connected && c.uses.queued.is_empty());
        assert_eq!(connection.trouble, None);
        church.with(|demo| assert_eq!(demo.uses.len(), 1));
        // A refusal met while sending is the same: kept, said once more (a new refusal).
        church.with(|demo| demo.refuse = Some(r#"{"error": "plan_feature_missing"}"#.to_owned()));
        connection.said.clear();
        assert!(connection.count_use("s|102", shown("102")));
        until(&mut connection, |c| c.status == Status::Refused);
        assert_eq!(connection.said.len(), 1);
        assert_eq!(connection.uses.queued.len(), 1, "kept to send later, not let go");
        assert!(token_after_a_moment(&church.base).is_some());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_revoked_device_forgets_the_token() {
        let church = MockChurch::start();
        let root = folder("revoked");
        let files = Files::at(root.clone());
        let mut connection = Connection::new(church.base.clone(), Some(files.clone()));
        let today = crate::when::now().date();
        for revoke in [
            "revoked",
            r#"{"error": "device_revoked", "message": "Disconnected by an administrator."}"#,
            r#"{"error": "forbidden", "code": "device_revoked"}"#,
        ] {
            connection.pair(CODE).expect("started");
            until(&mut connection, |c| c.status != Status::Pairing);
            assert_eq!(connection.status, Status::Connected);
            assert!(token_after_a_moment(&church.base).is_some());
            connection.said.clear();
            church.with(|demo| match revoke {
                // 401 device_revoked: disconnected in TimelyChurch.
                "revoked" => {
                    let given = std::mem::take(&mut demo.tokens);
                    demo.revoked.extend(given);
                }
                // A 403 that says device_revoked.
                body => demo.refuse = Some(body.to_owned()),
            });
            connection.check_now().expect("asked");
            connection.start_check(HashSet::new(), today, crate::when::unix_now());
            until(&mut connection, |c| c.status != Status::Connected);
            assert_eq!(connection.status, Status::Disconnected, "{revoke:?}");
            assert_eq!(connection.trouble, Some(super::super::sync::disconnected_words()));
            assert_eq!(connection.said, [Said::Disconnected], "said once in the notices: {revoke:?}");
            assert!(files.settings().disconnected_there && !files.settings().connected);
            assert_eq!(token_after_a_moment(&church.base), None, "the token is forgotten: {revoke:?}");
            church.with(|demo| demo.refuse = None);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_computer_disconnected_in_timelychurch_still_says_so_after_a_restart() {
        let root = folder("restart");
        let files = Files::at(root.clone());
        let left = Settings {
            address: "https://x.example.org/api/v1/worship".to_owned(),
            church_id: Some(Id::new("7")),
            disconnected_there: true,
            ..Settings::default()
        };
        files.save_settings(&left).expect("saved");
        let mut connection = Connection::new("https://x.example.org/api/v1/worship".to_owned(), Some(files));
        assert_eq!(connection.status, Status::Disconnected);
        assert!(connection.check_now().is_err(), "nothing is asked until it is connected again");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_connection_is_taken_up_again_at_the_same_address_after_a_restart() {
        let church = MockChurch::start();
        let root = folder("restart-connected");
        let files = Files::at(root.clone());
        // The testing aid as someone might type it: taken as pairing keeps it.
        let given = church.base.replacen("http://", "HTTP://", 1);
        let mut connection = Connection::new(given.clone(), Some(files.clone()));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        assert_eq!(files.settings().address, church.base);
        let church_part = connection.church();
        drop(connection);
        let mut again = Connection::new(given, Some(files.clone()));
        assert_eq!(again.status, Status::Reading, "its token is read, on a thread of its own");
        until(&mut again, |c| c.status != Status::Reading);
        assert_eq!(again.status, Status::Connected);
        assert_eq!(again.church(), church_part);
        assert_eq!(again.trouble, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nothing_is_asked_of_the_network_or_the_secure_store_until_a_church_pairs() {
        // With no testing switch and nothing paired: TimelyChurch's own address, and no thread
        // reading a token (the status would be Reading), no check, no send.
        let mut connection = Connection::new(base_from(None), None);
        assert_eq!(connection.status, Status::NotConnected);
        assert!(connection.check_now().is_err());
        assert!(!connection.check_due());
        assert_eq!(connection.tick(), None, "nothing to do, ever");
        assert!(!connection.count_use("s|1", SongUse::default()), "nothing counted before a church pairs");
        // The same against the stand-in, with a data folder: not one request.
        let church = MockChurch::start();
        let root = folder("never-paired");
        let mut connection = Connection::new(church.base.clone(), Some(Files::at(root.clone())));
        assert_eq!(connection.status, Status::NotConnected);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(200) {
            connection.tick();
            assert!(!connection.check_due());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(church.with(|demo| demo.requests.is_empty()), "{:?}", church.with(|demo| demo.requests.clone()));
        assert!(!root.join("settings.json").exists(), "nothing written either");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_test_copy_paired_before_the_address_was_built_in_is_asked_to_pair_again() {
        let church = MockChurch::start();
        for (name, kept) in [
            // Paired with the stand-in at its own address, before the API's path was part of it.
            (
                "old-address",
                Settings { address: church.address.clone(), church_id: Some(Id::new("7")), ..Settings::default() },
            ),
            // Paired at this address, but before the church's id was kept.
            ("no-church-id", Settings { address: church.base.clone(), church_id: None, ..Settings::default() }),
        ] {
            let root = folder(name);
            let files = Files::at(root.clone());
            let old_address = kept.address.clone();
            if name == "old-address" {
                super::super::token::save(&old_address, "tcw_kept_at_the_old_address").expect("kept");
            }
            files
                .save_settings(&Settings { church: "Demo Church".to_owned(), connected: true, ..kept })
                .expect("saved");
            let mut connection = crate::i18n::with_language(crate::i18n::Language::English, || {
                Connection::new(church.base.clone(), Some(files.clone()))
            });
            // Not Reading: its token is never looked for, nor sent anywhere, and at another
            // address it is forgotten.
            assert_eq!(connection.status, Status::NotConnected, "{name}");
            if name == "old-address" {
                assert_eq!(token_after_a_moment(&old_address), None, "the old token is forgotten");
            }
            let said = connection.trouble.clone().unwrap_or_default();
            assert!(said.contains("Connect again with a new pairing code"), "{name}: {said}");
            assert_eq!(files.settings(), Settings::default(), "{name}: let go, as another church's");
            assert!(connection.check_now().is_err());
            for _ in 0..5 {
                connection.tick();
            }
            assert!(church.with(|demo| demo.requests.is_empty()), "{name}");
            // A new code connects as ever.
            connection.pair(CODE).expect("started");
            until(&mut connection, |c| c.status != Status::Pairing);
            assert_eq!(connection.status, Status::Connected, "{name}");
            assert_eq!(connection.trouble, None);
            church.with(|demo| demo.requests.clear());
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn pairing_whose_answer_names_no_church_doesnt_connect() {
        let church = MockChurch::start();
        church.with(|demo| demo.church = serde_json::json!({"name": "No Id Church"}));
        let refused = crate::i18n::with_language(crate::i18n::Language::English, || {
            client::pair(&church.base, &pairing(CODE)).expect_err("no church id")
        });
        assert_eq!(refused, Problem::Other("TimelyChurch's answer didn't say which church this is.".to_owned()));
        let root = folder("no-church");
        let mut connection = Connection::new(church.base.clone(), Some(Files::at(root.clone())));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::NotConnected);
        assert!(connection.trouble.is_some());
        assert_eq!(super::super::token::load(&church.base), Ok(None), "no token kept");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_check_that_cant_reach_timelychurch_is_said_plainly_and_once_an_outage() {
        // Connected, with no token and no files: nothing here asks the network or the system's
        // store for secrets.
        let mut connection = Connection::new("http://127.0.0.1:9".to_owned(), None);
        connection.status = Status::Connected;
        let mut notices = crate::notices::Notices::default();
        let texts = |notices: &crate::notices::Notices| -> Vec<String> {
            notices.to_vec().into_iter().map(|notice| notice.text).collect()
        };
        let out_of_reach = |reason: &str| Problem::Unreachable(format!("TimelyChurch couldn't be reached ({reason})."));
        connection.trouble_with(out_of_reach("io: No route to host (os error 65)"), true);
        let card = connection.trouble.clone().expect("the card says so at once");
        assert!(!card.contains("io:") && !card.contains("os error") && !card.contains('('), "plain words: {card}");
        assert!(connection.said.is_empty(), "nothing said for the notices as it comes: {:?}", connection.said);
        connection.tell_outage(&mut notices);
        assert!(texts(&notices).is_empty(), "one check that failed says nothing: {:?}", texts(&notices));
        // The next check, five minutes and a timeout on, can't reach it either: said once, in
        // the card's words (checks five minutes apart are no sleep).
        connection.trouble_with(out_of_reach("timeout: global"), true);
        connection.failed_at = connection.failed_at.map(|at| at + Duration::from_secs(320));
        assert!(connection.tell_outage(&mut notices));
        assert!(!connection.tell_outage(&mut notices));
        assert_eq!(texts(&notices), std::slice::from_ref(&card));
        // A pairing code given meanwhile: the same outage, the entry stays.
        connection.status = Status::Pairing;
        assert!(!connection.tell_outage(&mut notices));
        assert_eq!(texts(&notices), [card]);
        // Connected again, and a check that reaches it (it clears the trouble): the entry goes.
        connection.status = Status::Connected;
        connection.trouble = None;
        assert!(connection.tell_outage(&mut notices));
        assert!(texts(&notices).is_empty());
    }

    #[test]
    fn a_disconnect_while_timelychurch_is_out_of_reach_ends_the_outage() {
        // Connected, with no token and no files: nothing here asks the network or the system's
        // store for secrets.
        let mut connection = Connection::new("http://127.0.0.1:9".to_owned(), None);
        connection.status = Status::Connected;
        let mut notices = crate::notices::Notices::default();
        let out_of_reach = || Problem::Unreachable("TimelyChurch couldn't be reached (timeout: global).".to_owned());
        // Two checks five minutes apart that can't reach it: told.
        let fail_twice = |connection: &mut Connection, notices: &mut crate::notices::Notices| {
            connection.trouble_with(out_of_reach(), true);
            assert!(!connection.tell_outage(notices));
            connection.trouble_with(out_of_reach(), true);
            connection.failed_at = connection.failed_at.map(|at| at + Duration::from_secs(320));
            connection.tell_outage(notices);
        };
        fail_twice(&mut connection, &mut notices);
        assert_eq!(notices.to_vec().len(), 1);
        // Disconnected here: nothing is asked any more, so the entry goes and the button is quiet.
        connection.disconnect();
        assert!(connection.tell_outage(&mut notices));
        assert!(notices.to_vec().is_empty(), "{:?}", notices.to_vec());
        assert_eq!(notices.look(), crate::notices::Look::Quiet);
        // Connected again into a new outage: told again, at its own second failed check.
        connection.status = Status::Connected;
        fail_twice(&mut connection, &mut notices);
        assert_eq!(notices.to_vec().len(), 1, "the new outage is told: {:?}", notices.to_vec());
    }

    #[test]
    fn connecting_when_timelychurch_cant_be_reached_says_so_plainly() {
        let words = super::super::sync::problem_words(&Problem::Unreachable(
            "TimelyChurch couldn't be reached (io: failed to lookup address information: nodename nor servname provided, or not known).".to_owned(),
        ));
        assert!(words.starts_with("TimelyChurch"), "{words}");
        assert!(!words.contains("io:") && !words.contains("lookup") && !words.contains('('), "{words}");
    }

    #[test]
    fn a_services_items_come_in_their_order() {
        let church = MockChurch::start();
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        let Services::Fresh { list, .. } = client::services(&church.base, &token, &from, &to, None).expect("listed")
        else {
            panic!("a list")
        };
        let plan = list.services.iter().find(|service| service.id.as_str() == "plan-601").expect("the plan");
        let sent: Vec<(u32, &str, &str)> =
            plan.items.iter().map(|item| (item.position, item.kind.as_str(), item.title.as_str())).collect();
        assert_eq!(
            sent,
            [
                (1, "section", "Welcome"),
                (2, "song", "Quiet Evening"),
                (3, "scripture", "Reading"),
                (4, "sermon", "Message"),
                (5, "song", "Morning Light")
            ]
        );
        assert_eq!(plan.items[1].song_id, Some(Id::new("102")));
        assert_eq!(plan.items[2].reference.as_deref(), Some("Psalm 23"));
        // The playlist made from it, in the same order; sent in another order, the items still
        // take their places by `order`.
        let found = |song: &Id, _: Option<&Id>| Some(format!("key-{song}"));
        let expected = [
            PlaylistItem::Header { name: "Welcome".to_owned() },
            PlaylistItem::song("key-102", "Quiet Evening"),
            PlaylistItem::Placeholder { name: "Reading: Psalm 23".to_owned() },
            PlaylistItem::Placeholder { name: "Message".to_owned() },
            PlaylistItem::song("key-101", "Morning Light"),
        ];
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(to_service(&from_service(plan, None), found).items, expected);
            let mut shuffled = plan.clone();
            shuffled.items.reverse();
            assert_eq!(to_service(&from_service(&shuffled, None), found).items, expected);
        });
    }

    #[test]
    fn a_song_changed_in_timelychurch_is_fetched_again_and_an_unchanged_one_isnt() {
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "song-changed");
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("found");
        connection.applied(&fetched);
        let in_library = seen_as_applied(&mut connection, &fetched);
        // TimelyChurch's next version: song 102's words changed, so its `song_updated_at` in the
        // list moves; 101's stays; 103 is still deleted. The setlist itself changed too.
        church.with(|demo| {
            demo.version = 1;
            demo.requests.clear();
        });
        connection.check_now().expect("asked");
        assert!(connection.check_due());
        connection.start_check(in_library, crate::when::now().date(), crate::when::unix_now());
        until(&mut connection, |c| !c.checking());
        let fetched = connection.waiting.clone().expect("a changed song");
        let songs: Vec<&str> = fetched.songs.iter().map(|((song, _), _)| song.as_str()).collect();
        assert_eq!(songs, ["102"], "only the song whose time moved");
        assert!(fetched.failed.is_empty() && fetched.gone.is_empty(), "{fetched:?}");
        church.with(|demo| {
            let asked: Vec<&String> = demo.requests.iter().filter(|line| line.contains("/songs/")).collect();
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert!(asked[0].starts_with("GET /api/v1/worship/songs/102 "), "{asked:?}");
        });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_429_is_waited_out_by_checks_song_uses_and_check_now_alike() {
        let church = MockChurch::start();
        // How long to wait is in the header, or, without it, in the body's `retry_after`.
        let token = client::pair(&church.base, &pairing(CODE)).expect("paired").token;
        let (from, to) = dates();
        church.with(|demo| {
            demo.wait_next = 1;
            demo.wait_secs = 7;
        });
        assert_eq!(
            client::services(&church.base, &token, &from, &to, None),
            Err(Problem::Wait(Duration::from_secs(7)))
        );
        church.with(|demo| {
            demo.wait_next = 1;
            demo.wait_in_body_only = true;
        });
        assert_eq!(
            client::services(&church.base, &token, &from, &to, None),
            Err(Problem::Wait(Duration::from_secs(7)))
        );
        church.with(|demo| {
            demo.wait_in_body_only = false;
            demo.wait_secs = 2;
        });
        // A connection told to wait 2 s by the services list.
        let (mut connection, _files, root) = paired(&church, "wait-429");
        check_once(&mut connection);
        let fetched = connection.waiting.clone().expect("found");
        connection.applied(&fetched);
        church.with(|demo| demo.wait_next = 1);
        let told_at = Instant::now();
        check_once(&mut connection);
        assert_eq!(connection.status, Status::Connected, "a wait is no problem");
        assert_eq!(connection.trouble, None);
        let asked = church.with(|demo| demo.requests.len());
        // Meanwhile a song is shown and Check Now is pressed: neither asks before the wait is
        // over, and nothing is due before it.
        assert!(connection.count_use("s|101", shown("101")));
        connection.check_now().expect("taken");
        let due = connection.tick().expect("something is due");
        assert!(due >= told_at + Duration::from_secs(2), "nothing due before the wait is over");
        let today = crate::when::now().date();
        let next_asked = loop {
            assert!(told_at.elapsed() < Duration::from_secs(10), "it never asked again");
            connection.tick();
            if connection.check_due() {
                connection.start_check(HashSet::new(), today, crate::when::unix_now());
            }
            if church.with(|demo| demo.requests.len()) > asked {
                break told_at.elapsed();
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(next_asked >= Duration::from_secs(2), "no sooner than Retry-After: {next_asked:?}");
        // Then both go on.
        until(&mut connection, |c| c.uses.queued.is_empty() && !c.checking());
        assert_eq!(connection.status, Status::Connected);
        church.with(|demo| assert_eq!(demo.uses.len(), 1));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn each_gate_pauses_with_timelychurchs_own_words_and_keeps_the_token() {
        // The 403s TimelyChurch's file gives (`GateRefusal`), with its own example words. None
        // disconnects: the same token works once the church, its subscription or its plan is back.
        for (code, message) in [
            ("plan_feature_missing", "Your church's plan doesn't include the Worship API."),
            (
                "subscription_inactive",
                "Your subscription is not active. The Worship API is paused until it is restored.",
            ),
            ("church_inactive", "This church account is not active. The Worship API is paused until it is restored."),
        ] {
            let church = MockChurch::start();
            let (mut connection, files, root) = paired(&church, code);
            check_once(&mut connection);
            let fetched = connection.waiting.clone().expect("found");
            connection.applied(&fetched);
            connection.said.clear();
            church.with(|demo| demo.refuse = Some(serde_json::json!({"error": code, "message": message}).to_string()));
            check_once(&mut connection);
            assert_eq!(connection.status, Status::Refused, "{code}: paused");
            let trouble = connection.trouble.clone().expect("said in the card");
            assert!(trouble.contains(message), "{code}: {trouble}");
            assert_eq!(connection.said, [Said::Refused(trouble)], "{code}: said once in the notices");
            assert!(token_after_a_moment(&church.base).is_some(), "{code}: the token is kept");
            let kept = files.settings();
            assert!(kept.connected && !kept.disconnected_there, "{code}: {kept:?}");
            // Back: the first answer ends the pause, with the same token.
            church.with(|demo| demo.refuse = None);
            check_once(&mut connection);
            assert_eq!(connection.status, Status::Connected, "{code}");
            assert_eq!(connection.trouble, None, "{code}");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn a_connection_kept_for_an_address_that_cant_be_used_is_never_taken_up() {
        // Settings naming a testing address the app refuses (plain http to another computer):
        // its token is never read, nor sent, and a new code is asked for.
        let root = folder("unusable-address");
        let files = Files::at(root.clone());
        let address = "http://grace.example.org/api/v1/worship";
        let kept = Settings {
            address: address.to_owned(),
            church: "Grace".to_owned(),
            church_id: Some(Id::new("7")),
            connected: true,
            ..Settings::default()
        };
        files.save_settings(&kept).expect("saved");
        let mut connection = Connection::new(address.to_owned(), Some(files.clone()));
        assert_eq!(connection.status, Status::NotConnected, "not Reading: no token is looked for");
        assert!(connection.trouble.is_some(), "a new code is asked for");
        assert_eq!(files.settings(), Settings::default());
        assert!(connection.check_now().is_err());
        assert_eq!(connection.tick(), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_401_that_isnt_device_revoked_pauses_and_keeps_the_token() {
        // TimelyChurch's file: only device_revoked means pair again. A 401 unauthenticated, or one
        // with no body (a passing fault, a proxy), keeps the token, says so once and is asked
        // again slowly; the first answer ends it.
        for case in ["unauthenticated", "no body"] {
            let church = MockChurch::start();
            let (mut connection, files, root) = paired(&church, &format!("401-{case}"));
            check_once(&mut connection);
            let fetched = connection.waiting.clone().expect("found");
            connection.applied(&fetched);
            connection.said.clear();
            let given = church.with(|demo| demo.tokens.clone());
            church.with(|demo| match case {
                "unauthenticated" => demo.tokens.clear(),
                _ => demo.answer_401 = Some(String::new()),
            });
            check_once(&mut connection);
            assert_eq!(connection.status, Status::Refused, "{case}: paused, not disconnected");
            let trouble = connection.trouble.clone().expect("said in the card");
            assert_eq!(connection.said, [Said::Refused(trouble.clone())], "{case}: said once in the notices");
            if case == "unauthenticated" {
                assert!(trouble.contains("Pair it again"), "TimelyChurch's own words: {trouble}");
            }
            assert!(token_after_a_moment(&church.base).is_some(), "{case}: the token is kept");
            let kept = files.settings();
            assert!(kept.connected && !kept.disconnected_there, "{case}: {kept:?}");
            assert!(files.cached().is_some(), "{case}: the list kept stays");
            // Asked again slowly, by itself: nothing sooner than the paused clock.
            let due = connection.tick().expect("asked again later").saturating_duration_since(Instant::now());
            assert!(due > Duration::from_secs(14 * 60), "{case}: {due:?}");
            // TimelyChurch knows it again: the first answer ends the pause, with the same token.
            church.with(|demo| {
                demo.tokens = given;
                demo.answer_401 = None;
            });
            check_once(&mut connection);
            assert_eq!(connection.status, Status::Connected, "{case}");
            assert_eq!(connection.trouble, None, "{case}");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn a_store_that_cant_be_read_keeps_the_connection_and_reads_it_again() {
        let church = MockChurch::start();
        let (connection, files, root) = paired(&church, "store-locked");
        let church_part = connection.church();
        drop(connection);
        // The keyring is locked (or the Keychain's question was answered Deny) at the next start.
        super::super::token::store::answers(&church.base, super::super::token::store::Answers::Locked);
        church.with(|demo| demo.requests.clear());
        let mut again = Connection::new(church.base.clone(), Some(files.clone()));
        assert_eq!(again.status, Status::Reading);
        until(&mut again, |c| c.trouble.is_some());
        assert_eq!(again.status, Status::Reading, "not taken for no token");
        assert!(files.settings().connected, "the connection is kept, on disk too");
        assert_eq!(again.said.len(), 1, "said once in the notices: {:?}", again.said);
        assert!(matches!(&again.said[0], Said::NotRead(words) if words.contains("locked")), "{:?}", again.said);
        // The card is told why, and that it is read again by itself.
        let unread = again.unread.clone().expect("the card is told");
        assert!(unread.why.contains("locked") && unread.by_itself && !unread.denied, "{unread:?}");
        let due = again.tick().expect("read again later").saturating_duration_since(Instant::now());
        assert!(due > Duration::from_secs(20), "on the backoff, not at once: {due:?}");
        assert!(church.with(|demo| demo.requests.is_empty()), "nothing asked without the token");
        // Unlocked: Check Now reads it again at once, and it connects as before.
        super::super::token::store::answers(&church.base, super::super::token::store::Answers::Works);
        again.check_now().expect("taken");
        until(&mut again, |c| c.status != Status::Reading);
        assert_eq!(again.status, Status::Connected);
        assert_eq!(again.trouble, None);
        assert_eq!(again.unread, None);
        assert_eq!(again.church(), church_part);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pairing_sends_no_code_when_the_token_couldnt_be_kept() {
        // A code works once: it isn't spent on a token the store for secrets can't keep.
        let church = MockChurch::start();
        super::super::token::store::answers(&church.base, super::super::token::store::Answers::Locked);
        let root = folder("store-cant-keep");
        let mut connection = Connection::new(church.base.clone(), Some(Files::at(root.clone())));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::NotConnected);
        let said = connection.trouble.clone().unwrap_or_default();
        assert!(said.contains("locked"), "why, in a sentence: {said}");
        assert!(church.with(|demo| demo.requests.is_empty()), "the code was never sent");
        // The store works again: the same code connects.
        super::super::token::store::answers(&church.base, super::super::token::store::Answers::Works);
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::Connected);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn pairing_asked_to_wait_says_until_when_and_sends_no_code_meanwhile() {
        let church = MockChurch::start();
        church.with(|demo| {
            demo.wait_next = 1;
            demo.wait_secs = 600;
        });
        let root = folder("pair-429");
        let mut connection = Connection::new(church.base.clone(), Some(Files::at(root.clone())));
        connection.pair(CODE).expect("started");
        until(&mut connection, |c| c.status != Status::Pairing);
        assert_eq!(connection.status, Status::NotConnected);
        let said = connection.trouble.clone().unwrap_or_default();
        assert!(said.contains("Try again after"), "until when: {said}");
        // Another code meanwhile is refused here, saying the same; nothing is sent.
        let again = connection.pair("K7QM-2WXD").expect_err("held");
        assert!(again.contains("Try again after"), "{again}");
        assert_eq!(church.with(|demo| demo.requests.len()), 1, "only the first code was sent");
        // The card is told the same while the wait lasts (it greys Connect), and is drawn again
        // when it ends.
        assert_eq!(connection.pair_wait(), Some(said));
        let due = connection.tick().expect("woken when the wait ends").saturating_duration_since(Instant::now());
        assert!(due > Duration::from_secs(500) && due <= Duration::from_secs(600), "{due:?}");
        connection.pair_wait_until = Some(Instant::now());
        assert_eq!(connection.pair_wait(), None, "over");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_disconnect_while_pairing_keeps_no_token() {
        let church = MockChurch::start();
        church.with(|demo| demo.slow_ms = 300);
        let root = folder("disconnect-while-pairing");
        let mut connection = Connection::new(church.base.clone(), Some(Files::at(root.clone())));
        connection.pair(CODE).expect("started");
        connection.disconnect();
        // The pairing ends on TimelyChurch's side after the disconnection: its token is kept
        // nowhere here, and its answer is let go.
        let started = Instant::now();
        while church.with(|demo| demo.tokens.is_empty()) {
            assert!(started.elapsed() < Duration::from_secs(10), "the pairing never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        for _ in 0..30 {
            connection.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(connection.status, Status::NotConnected);
        assert_eq!(super::super::token::load(&church.base), Ok(None), "no token kept");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn checks_go_on_while_what_was_found_waits_and_the_newest_is_kept() {
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "checks-go-on");
        check_once(&mut connection);
        // What it found waits (a playlist held by its song on screen): not applied.
        assert!(connection.waiting.is_some());
        // TimelyChurch changes meanwhile: one song's words, and a new setlist.
        church.with(|demo| {
            demo.version = 1;
            demo.requests.clear();
        });
        connection.check_now().expect("asked");
        assert!(connection.check_due(), "a check goes on while what was found waits");
        connection.start_check(HashSet::new(), crate::when::now().date(), crate::when::unix_now());
        until(&mut connection, |c| !c.checking());
        let waiting = connection.waiting.clone().expect("still waiting, with the newest");
        assert!(waiting.list.services.iter().any(|s| s.id.as_str() == "setlist-502"), "the newest list");
        let mut songs: Vec<&str> = waiting.songs.iter().map(|((song, _), _)| song.as_str()).collect();
        songs.sort_unstable();
        assert_eq!(songs, ["101", "102"], "what waited, with what this check fetched");
        assert_eq!(waiting.gone, [(Id::new("103"), None)]);
        let quiet = waiting.songs.iter().find(|((song, _), _)| song.as_str() == "102").map(|(_, song)| song);
        let first_line = quiet.and_then(|song| song.sections.first()).and_then(|s| s.lines.first().cloned().flatten());
        assert_eq!(first_line.as_deref(), Some("Quiet evening, gentle light"), "the newest words");
        // Only the song that changed since was asked for again.
        church.with(|demo| {
            let asked: Vec<&String> = demo.requests.iter().filter(|line| line.contains("/songs/")).collect();
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert!(asked[0].starts_with("GET /api/v1/worship/songs/102 "), "{asked:?}");
        });
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_store_whose_question_was_turned_down_isnt_asked_again_by_itself() {
        use super::super::token::store::{self, Answers};
        let church = MockChurch::start();
        let (connection, files, root) = paired(&church, "store-denied");
        drop(connection);
        store::answers(&church.base, Answers::Denied);
        let reads = store::reads(&church.base);
        let mut again = Connection::new(church.base.clone(), Some(files.clone()));
        until(&mut again, |c| c.trouble.is_some());
        assert_eq!(store::reads(&church.base), reads + 1);
        assert_eq!(again.status, Status::Reading, "the connection is kept");
        assert!(matches!(&again.said[..], [Said::NotRead(_)]), "said once: {:?}", again.said);
        // Said plainly, never in the system's words for a question turned down, and the card is
        // told that only the person can have it asked again.
        let unread = again.unread.clone().expect("the card is told");
        assert!(unread.denied && !unread.by_itself, "{unread:?}");
        assert!(again.keychain.denied);
        assert!(unread.why.starts_with("macOS asked whether SoftPresenter may use"), "{unread:?}");
        let said = again.trouble.clone().unwrap_or_default();
        assert!(said.starts_with(&unread.why) && said.ends_with("Check Now, or at the next start."), "{said}");
        // Never asked again by itself: nothing is due for it, however long.
        assert_eq!(again.tick(), None);
        for _ in 0..20 {
            again.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(store::reads(&church.base), reads + 1, "no question raised again by itself");
        // Check Now asks again.
        store::answers(&church.base, Answers::Works);
        again.check_now().expect("taken");
        until(&mut again, |c| c.status != Status::Reading);
        assert_eq!(again.status, Status::Connected);
        assert_eq!(store::reads(&church.base), reads + 2);
        assert!(!again.keychain.denied);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_locked_store_is_read_again_only_while_nothing_is_on_screen() {
        use super::super::token::store::{self, Answers};
        let church = MockChurch::start();
        let (connection, files, root) = paired(&church, "store-on-screen");
        drop(connection);
        store::answers(&church.base, Answers::Locked);
        let reads = store::reads(&church.base);
        let mut again = Connection::new(church.base.clone(), Some(files.clone()));
        until(&mut again, |c| c.trouble.is_some());
        assert_eq!(store::reads(&church.base), reads + 1);
        // Its time to read again has come, but something is on screen: the system's question
        // would come up over the operator's window, so it waits.
        again.on_screen = true;
        again.read_again = Some(Instant::now());
        for _ in 0..20 {
            again.tick();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(store::reads(&church.base), reads + 1, "not read while something is on screen");
        let due = again.tick().expect("looked at again later").saturating_duration_since(Instant::now());
        assert!(due > Duration::from_secs(3), "{due:?}");
        // Off screen, and unlocked: read again by itself.
        store::answers(&church.base, Answers::Works);
        again.on_screen = false;
        until(&mut again, |c| c.status != Status::Reading);
        assert_eq!(again.status, Status::Connected);
        assert_eq!(store::reads(&church.base), reads + 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_token_is_kept_or_forgotten_only_while_still_wanted() {
        use super::super::token;
        let address = "https://keep-if.example.org/api/v1/worship";
        assert_eq!(token::keep_if(address, "tcw_one", || false), Ok(false), "a pairing let go keeps nothing");
        assert_eq!(token::load(address), Ok(None));
        assert_eq!(token::keep_if(address, "tcw_one", || true), Ok(true));
        token::forget_if(address, || false);
        assert_eq!(token::load(address), Ok(Some("tcw_one".to_owned())), "a newer pairing's token stays");
        token::forget_if(address, || true);
        assert_eq!(token::load(address), Ok(None));
    }

    #[test]
    fn a_song_a_later_check_couldnt_fetch_again_keeps_the_stamp_it_was_fetched_with() {
        use super::super::sync::listed_stamp;
        let quiet = Id::new("102");
        let first_line = |fetched: &super::super::sync::Fetched| {
            let song = fetched.songs.iter().find(|((song, _), _)| *song == quiet).map(|(_, song)| song.clone());
            song.and_then(|song| song.sections.first().and_then(|s| s.lines.first().cloned().flatten()))
        };
        let church = MockChurch::start();
        let (mut connection, _files, root) = paired(&church, "stale-merge");
        // Check 1, with something on screen: song 102 fetched as the list says (S1); it waits.
        check_once(&mut connection);
        let first = connection.waiting.clone().expect("found");
        let s1 = first.stamp(&quiet, None);
        assert!(s1.is_some());
        // The church changes its words (the list now says S2); check 2 wants it again, but is
        // asked to wait before it gets it.
        church.with(|demo| {
            demo.version = 1;
            demo.wait_song = Some("102".to_owned());
        });
        check_once(&mut connection);
        let merged = connection.waiting.clone().expect("still waiting");
        let s2 = listed_stamp(&merged.list, &quiet, None);
        assert!(s2.is_some() && s2 != s1, "{s1:?} {s2:?}");
        assert!(merged.failed.contains(&(quiet.clone(), None)), "check 2 couldn't fetch it");
        // Its old words are kept, with the stamp they were fetched with, not the newest list's.
        assert_eq!(first_line(&merged).as_deref(), Some("Quiet evening, gentle rest"));
        assert_eq!(merged.stamp(&quiet, None), s1);
        // Applied once the screen is clear: recorded with that stamp, so the next check fetches
        // it again, and gets the new words.
        let in_library = seen_as_applied(&mut connection, &merged);
        connection.applied(&merged);
        assert_eq!(connection.settings.seen_song(&quiet, None).and_then(|seen| seen.updated_at.clone()), s1);
        church.with(|demo| demo.requests.clear());
        connection.start_check(in_library, crate::when::now().date(), crate::when::unix_now());
        until(&mut connection, |c| !c.checking());
        church.with(|demo| {
            let asked: Vec<&String> = demo.requests.iter().filter(|line| line.contains("/songs/")).collect();
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert!(asked[0].starts_with("GET /api/v1/worship/songs/102 "), "{asked:?}");
        });
        let third = connection.waiting.clone().expect("the newer song");
        assert_eq!(first_line(&third).as_deref(), Some("Quiet evening, gentle light"));
        assert_eq!(third.stamp(&quiet, None), s2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_store_whose_question_cant_be_told_apart_is_read_again_by_itself_once() {
        use super::super::sync::reads_again_by_itself;
        // Where a turned-down question is told apart (a Mac), never again by itself after it;
        // a store that is only locked, on the backoff.
        assert!(!reads_again_by_itself(true, 1, false));
        assert!(reads_again_by_itself(false, 1, false) && reads_again_by_itself(false, 6, false));
        // Where it isn't (Linux: the keyring's prompt dismissed reads as any failure), once
        // after the first failure, then only on Check Now or at the next start.
        assert!(reads_again_by_itself(false, 1, true));
        assert!(!reads_again_by_itself(false, 2, true));
        assert!(!reads_again_by_itself(true, 1, true));
    }
}

/// A pairing request's Debug never shows the one-time pairing code.
#[test]
fn a_pair_request_debug_hides_the_pairing_code() {
    let request = wire::PairRequest {
        pairing_code: "SECRETCODE12".to_owned(),
        device_name: "Booth".to_owned(),
        app_name: "SoftPresenter".to_owned(),
        app_version: "1".to_owned(),
    };
    let shown = format!("{request:?} {request:#?}");
    assert!(!shown.contains("SECRETCODE12") && shown.contains("Booth"), "{shown}");
}
