use sp_engine::Show;
use sp_model::Presentation;

use super::*;
use crate::screens::Screen;

fn codes(facts: &Facts) -> Vec<&'static str> {
    facts.report.findings.iter().map(|finding| finding.fault.code()).collect()
}

fn unchecked(facts: &Facts) -> Vec<&'static str> {
    facts.report.unchecked.iter().map(Unchecked::code).collect()
}

/// What a playlist's items give.
fn of_items(show: &Show, state: &HomeState, items: &[Item]) -> Facts {
    let theme = Arc::new(Theme::builtin());
    let mut gather = Gather::new(show, state);
    gather.items(items, &Themes { main: &theme, bible: &theme, others: &[] });
    gather.sound();
    gather.facts
}

fn a_song(change: impl FnOnce(&mut Slide)) -> Presentation {
    let mut song = sp_model::parse_song_text("Hymn", "Verse 1\nAmazing grace");
    change(&mut song.groups[0].slides[0]);
    song
}

/// A show with one song, and the item that plays it.
fn with_song(change: impl FnOnce(&mut Slide)) -> (Show, HomeState, Vec<Item>) {
    let song = a_song(change);
    let key = "hymn.json".to_owned();
    let state = HomeState { song_keys: vec![key.clone()], ..HomeState::default() };
    (Show::new(vec![Arc::new(song)]), state, vec![Item::song(key, "Hymn")])
}

#[test]
fn a_playlist_with_nothing_wrong_gives_no_finding() {
    let (show, state, items) = with_song(|_| {});
    let facts = of_items(&show, &state, &items);
    assert_eq!(codes(&facts), [""; 0]);
    assert_eq!(unchecked(&facts), [""; 0]);
    assert_eq!(facts.decks.len(), 1);
}

#[test]
fn an_empty_playlist_and_items_that_were_deleted_are_found() {
    let (show, state) = (Show::new(Vec::new()), HomeState::default());
    let id = Uuid::new_v4;
    let name = || "Sermon".to_owned();
    for (items, code) in [
        (vec![], "playlist_empty"),
        (vec![Item::Header { name: name() }], "playlist_empty"),
        (vec![Item::Placeholder { name: name() }], "placeholder_empty"),
        (vec![Item::song("gone.json", "Sermon")], "song_gone"),
        (vec![Item::Media { id: id(), name: name() }], "media_gone"),
        (vec![Item::MediaPlaylist { id: id(), name: name() }], "media_playlist_gone"),
    ] {
        let facts = of_items(&show, &state, &items);
        assert_eq!(codes(&facts), [code]);
        let goto = facts.report.findings[0].goto;
        assert_eq!(goto, (code != "playlist_empty").then_some(Goto::Item(0, None)), "{code}");
    }
}

#[test]
fn a_slide_that_starts_something_deleted_is_found_with_its_slide() {
    let gone = Uuid::new_v4();
    let starts: [fn(&mut Slide, Uuid); 3] = [
        |slide, id| slide.actions.push(ShowAction::Media { id }),
        |slide, _| slide.actions.push(ShowAction::Song { key: "gone.json".to_owned() }),
        |slide, id| slide.macros.push(id),
    ];
    for start in starts {
        let (show, state, items) = with_song(|slide| start(slide, gone));
        let facts = of_items(&show, &state, &items);
        assert_eq!(codes(&facts), ["action_gone"]);
        assert_eq!(facts.report.findings[0].goto, Some(Goto::Item(0, Some(0))));
    }
    let (show, state, items) = with_song(|slide| slide.actions.push(ShowAction::Song { key: "hymn.json".to_owned() }));
    assert_eq!(codes(&of_items(&show, &state, &items)), [""; 0]);
}

#[test]
fn a_song_with_no_slide_on_is_found() {
    let (show, state, items) = with_song(|slide| slide.enabled = false);
    assert_eq!(codes(&of_items(&show, &state, &items)), ["nothing_to_show"]);
}

/// The media bin's pictures and videos an item, a slide or a media playlist shows are looked at,
/// a video as "not known to play" until something has looked at it.
#[test]
fn every_file_the_playlist_shows_is_looked_at() {
    let picture = MediaItem::new("a".to_owned(), "/nowhere/a.png".into());
    let video = MediaItem::new("b".to_owned(), "/nowhere/b.mp4".into());
    let (picture_id, video_id) = (picture.id, video.id);
    let (mut show, mut state, mut items) = with_song(|slide| slide.actions.push(ShowAction::Media { id: picture_id }));
    show.add_media(picture);
    show.add_media(video);
    items.push(Item::Media { id: video_id, name: "b".to_owned() });
    let facts = of_items(&show, &state, &items);
    let kinds: Vec<FileKind> = facts.files.iter().map(|file| file.kind).collect();
    assert_eq!(kinds, [FileKind::Picture, FileKind::Video]);
    assert!(!matches!(facts.files[1].known, Known::Video(Plays::Yes) | Known::Nothing), "never taken for good");
    // Its sound at 0 in Settings is said; with no video in the playlist it isn't.
    state.video_level = 0;
    assert_eq!(codes(&of_items(&show, &state, &items)), ["video_sound_off"]);
    assert_eq!(codes(&of_items(&show, &state, &items[..1])), [""; 0]);
}

#[test]
fn each_way_a_screen_cannot_show_is_found_and_a_good_one_is_not() {
    let screen = Screen::new("Main".to_owned(), Output::Window);
    let health = |state, reason| vec![(screen.id, Health { state, reason })];
    let show = Show::new(Vec::new());
    let state = HomeState { screens: vec![screen.clone()], ..HomeState::default() };
    let nothing = crate::on_screen::OnScreen::NOTHING;
    let said = |state: &HomeState, health: &[(Uuid, Health)], up| {
        let mut gather = Gather::new(&show, state);
        gather.screens(health, up);
        (codes(&gather.facts), unchecked(&gather.facts))
    };
    assert_eq!(said(&state, &health(HealthState::Good, None), nothing), (vec![], vec![]));
    assert_eq!(said(&state, &health(HealthState::Starting, None), nothing), (vec![], vec!["screen_starting"]));
    assert_eq!(said(&state, &[], nothing), (vec![], vec!["screen_starting"]), "nothing known of it yet");
    for reason in ["display_disconnected", "display_in_use", "ndi_failed", "ndi_name_taken", "decklink_waiting"] {
        let health = health(HealthState::Trouble, Some(reason));
        assert_eq!(said(&state, &health, nothing), (vec!["screen"], vec![]), "{reason}");
    }
    let off = health(HealthState::Off, Some("kind_off"));
    assert_eq!(said(&state, &off, nothing), (vec!["audience_off"], vec![]));
    let good = health(HealthState::Good, None);
    let up = nothing.with(crate::on_screen::Up::Song);
    assert_eq!(said(&state, &good, up), (vec!["still_on_screen"], vec![]));
    let named = HomeState { screens: vec![screen.clone()], identify: true, ..HomeState::default() };
    assert_eq!(said(&named, &good, nothing), (vec!["identify"], vec![]));
    assert_eq!(said(&HomeState::default(), &[], nothing), (vec!["no_screens"], vec![]));

    // Switched off with its display unplugged: both are said.
    let far = Screen::new("Hall".to_owned(), Output::Display("Projector".to_owned()));
    let off = [(far.id, Health { state: HealthState::Off, reason: Some("kind_off") })];
    let state = HomeState { screens: vec![far], ..HomeState::default() };
    assert_eq!(said(&state, &off, nothing), (vec!["screen", "audience_off"], vec![]));
}

#[test]
fn gear_that_is_set_up_and_not_connected_is_found_and_gear_nobody_has_is_not_named() {
    let (show, state) = (Show::new(Vec::new()), HomeState::default());
    let said = |desk: serde_json::Value, switcher: serde_json::Value| {
        let mut gather = Gather::new(&show, &state);
        gather.gear(&desk, &switcher);
        codes(&gather.facts)
    };
    let none = || serde_json::json!({"status": "off", "connected": false});
    let on = || serde_json::json!({"status": "connected", "connected": true});
    let trying = || serde_json::json!({"status": "connecting", "connected": false});
    assert_eq!(said(none(), none()), [""; 0]);
    assert_eq!(said(on(), on()), [""; 0]);
    assert_eq!(said(trying(), none()), ["sound_desk_off"]);
    assert_eq!(said(none(), trying()), ["switcher_off"]);
}

#[test]
fn a_notice_nobody_read_and_an_unsaved_change_are_found() {
    let show = Show::new(Vec::new());
    let mut state = HomeState::default();
    let said = |state: &HomeState, unsaved| {
        let mut gather = Gather::new(&show, state);
        gather.notices(unsaved);
        codes(&gather.facts)
    };
    assert_eq!(said(&state, false), [""; 0]);
    assert_eq!(said(&state, true), ["not_saved"]);
    state.notices.trouble("Something went wrong.");
    assert_eq!(said(&state, false), ["notices"]);
}
