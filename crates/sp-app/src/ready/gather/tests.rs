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

fn with<T>(others: &[Arc<Theme>], work: impl FnOnce(Themes) -> T) -> T {
    static MAIN: std::sync::LazyLock<Arc<Theme>> = std::sync::LazyLock::new(|| Arc::new(Theme::builtin()));
    work(Themes { main: &MAIN, bible: &MAIN, others })
}

/// What one part of the gathering gives.
fn part(show: &Show, state: &HomeState, gather: impl FnOnce(&mut Gather)) -> Facts {
    with(&[], |themes| {
        let mut all = Gather::new(show, state, themes);
        gather(&mut all);
        all.facts
    })
}

/// What a playlist's items give.
fn of_items(show: &Show, state: &HomeState, items: &[Item]) -> Facts {
    part(show, state, |gather| {
        gather.items(items);
        gather.sound();
    })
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
        let place = if code == "playlist_empty" { Goto::Playlist } else { Goto::Item(0, None) };
        assert_eq!(goto, place, "{code}");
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
        assert_eq!(facts.report.findings[0].goto, Goto::Item(0, Some(0)));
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
    let screen = Screen::new("Main".to_owned(), Output::Ndi("Main".to_owned()));
    let health = |state, reason| vec![(screen.id, Health { state, reason })];
    let show = Show::new(Vec::new());
    let state = HomeState { screens: vec![screen.clone()], ..HomeState::default() };
    let nothing = crate::on_screen::OnScreen::NOTHING;
    let said = |state: &HomeState, health: &[(Uuid, Health)], up| {
        let facts = part(&show, state, |gather| gather.screens(health, up));
        (codes(&facts), unchecked(&facts))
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
    let facts = part(&show, &state, |gather| gather.screens(&off, nothing));
    assert_eq!(facts.report.findings[0].goto, Goto::Window(crate::ready::Control::Audience), "the Audience key");
    let good = health(HealthState::Good, None);
    let up = nothing.with(crate::on_screen::Up::Song);
    assert_eq!(said(&state, &good, up), (vec!["still_on_screen"], vec![]));
    let named = HomeState { screens: vec![screen.clone()], identify: true, ..HomeState::default() };
    assert_eq!(said(&named, &good, nothing), (vec!["identify"], vec![]));
    let none = HomeState { screens: Vec::new(), ..HomeState::default() };
    assert_eq!(said(&none, &[], nothing), (vec!["no_screens"], vec![]));

    // Switched off with its display unplugged: both are said.
    let far = Screen::new("Hall".to_owned(), Output::Display("Projector".to_owned()));
    let off = [(far.id, Health { state: HealthState::Off, reason: Some("kind_off") })];
    let state = HomeState { screens: vec![far], ..HomeState::default() };
    assert_eq!(said(&state, &off, nothing), (vec!["screen", "audience_off"], vec![]));
}

/// The test pattern's words say where it is turned off, and Go to It goes there: at the right of
/// the window, or in Settings while a video or Identify has that line.
#[test]
fn the_test_pattern_is_said_to_be_turned_off_where_it_can_be() {
    let show = Show::new(Vec::new());
    let found = |state: &HomeState| {
        let facts = part(&show, state, |gather| gather.screens(&[], crate::on_screen::OnScreen::NOTHING));
        let finding = facts.report.findings.iter().find(|finding| finding.fault.code() == "test_pattern").unwrap();
        (finding.fault.text(), finding.goto)
    };
    let mut state = HomeState { test_pattern: Some(crate::props::TestPattern::ColorBars), ..HomeState::default() };
    let (words, goto) = found(&state);
    assert!(words.contains("at the right of the window") && !words.contains("Settings"), "{words}");
    assert_eq!(goto, Goto::Window(crate::ready::Control::Playing));

    let in_settings = |state: &HomeState| {
        let (words, goto) = found(state);
        assert!(words.contains("Settings › Screens") && !words.contains("at the right"), "{words}");
        assert_eq!(goto, Goto::Settings(crate::home::Pane::Screens));
    };
    state.identify = true;
    in_settings(&state);
    state.identify = false;
    state.video_live = Some(crate::home::VideoLive {
        name: "Walk-in".to_owned(),
        position: 1.0,
        duration: Some(10.0),
        playing: true,
        looping: false,
        muted: false,
        end_action: sp_model::VideoEnd::Stop,
        in_playlist: false,
        settings: sp_model::VideoSettings::default(),
    });
    in_settings(&state);
}

#[test]
fn gear_that_is_set_up_and_not_connected_is_found_and_gear_nobody_has_is_not_named() {
    let (show, state) = (Show::new(Vec::new()), HomeState::default());
    let said = |desk: serde_json::Value, switcher: serde_json::Value| {
        codes(&part(&show, &state, |gather| gather.gear(&desk, &switcher)))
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
    let said = |state: &HomeState, unsaved| codes(&part(&show, state, |gather| gather.notices(unsaved)));
    assert_eq!(said(&state, false), [""; 0]);
    assert_eq!(said(&state, true), ["not_saved"]);
    state.notices.trouble("Something went wrong.");
    assert_eq!(said(&state, false), ["notices"]);
}

/// Everything that is only the app's own state, with nothing wrong: what is left out of "All
/// good" is what the thread does.
fn never_good(facts: &Facts, area: Area, what: &str) {
    assert_ne!(facts.report.verdict(area), super::super::Verdict::Good, "{what}");
    assert!(!facts.report.all_good(), "{what}");
}

fn good(screen: &Screen) -> (Uuid, Health) {
    (screen.id, Health::GOOD)
}

/// The projector unplugged: an Automatic screen falls back to a window beside the operator's own,
/// which counts as good everywhere else. And a screen set to a window, alone.
#[test]
fn slides_that_show_only_in_a_window_are_found() {
    let show = Show::new(Vec::new());
    let nothing = crate::on_screen::OnScreen::NOTHING;
    let said = |screens: &[&Screen]| {
        let state = HomeState { screens: screens.iter().map(|one| (*one).clone()).collect(), ..HomeState::default() };
        let health: Vec<_> = screens.iter().map(|one| good(one)).collect();
        part(&show, &state, |gather| gather.screens(&health, nothing))
    };
    let automatic = Screen::new("Screen 1".to_owned(), Output::Automatic);
    let facts = said(&[&automatic]);
    assert_eq!(facts.report.findings[0].fault, Fault::OnlyInWindow { name: "Screen 1".to_owned(), automatic: true });
    assert_eq!(codes(&facts).len(), 1);
    never_good(&facts, Area::Screens, "an unplugged projector");

    let window = Screen::new("Window".to_owned(), Output::Window);
    let facts = said(&[&window]);
    assert_eq!(codes(&facts), ["only_in_window"]);
    never_good(&facts, Area::Screens, "a window alone");
    // Beside a screen the congregation sees, a window is as somebody set it.
    let stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    let facts = said(&[&window, &stream]);
    assert_eq!(codes(&facts), [""; 0]);
    assert_eq!(facts.report.verdict(Area::Screens), super::super::Verdict::Good);
}

#[test]
fn a_stage_screen_alone_is_not_enough() {
    let show = Show::new(Vec::new());
    let mut stage = Screen::new("Stage".to_owned(), Output::Display("LG".to_owned()));
    stage.kind = Kind::Stage;
    let off = Screen::new("Main".to_owned(), Output::Off);
    for screens in [vec![stage.clone()], vec![stage.clone(), off.clone()]] {
        let health: Vec<_> = screens
            .iter()
            .map(|one| if one.id == off.id { (one.id, Health::off("no_output")) } else { good(one) })
            .collect();
        let state = HomeState { screens, ..HomeState::default() };
        let facts = part(&show, &state, |gather| gather.screens(&health, crate::on_screen::OnScreen::NOTHING));
        assert!(codes(&facts).contains(&"no_audience_screen"), "{:?}", codes(&facts));
        never_good(&facts, Area::Screens, "no audience screen");
    }
}

/// A source that is listed isn't one that gives a picture; and a camera is remembered, wherever
/// the playlist shows it, for the question of the permission.
#[test]
fn an_input_that_is_there_is_not_said_to_give_a_picture() {
    let ndi = "PC (Camera)".to_owned();
    let (show, mut state, items) = with_song(|slide| slide.objects.push(sp_model::Object::ndi(ndi.clone())));
    state.ndi.looked = true;
    state.ndi.sources = vec![ndi.clone()];
    let facts = of_items(&show, &state, &items);
    assert_eq!(unchecked(&facts), ["input_picture"]);
    assert_eq!(facts.camera, None);
    never_good(&facts, Area::Files, "an NDI source that is only listed");
    state.ndi.sources.clear();
    assert_eq!(codes(&of_items(&show, &state, &items)), ["input_gone"]);

    let camera = sp_model::capture_source("builtin", "FaceTime HD Camera", "0x1");
    let (show, mut state, items) = with_song(|slide| slide.objects.push(sp_model::Object::ndi(camera.clone())));
    state.ndi.devices_looked = true;
    state.ndi.devices = vec![camera.clone()];
    let facts = of_items(&show, &state, &items);
    assert_eq!(facts.camera.as_ref().map(|(_, goto)| *goto), Some(Goto::Item(0, Some(0))), "in a slide's box");
    never_good(&facts, Area::Files, "a camera that is only listed");
}

#[test]
fn a_deleted_theme_is_found_for_a_song_and_for_a_screen() {
    let mut song = a_song(|_| {});
    song.theme = Some(Uuid::new_v4());
    let show = Show::new(vec![Arc::new(song)]);
    let mut state = HomeState { song_keys: vec!["hymn.json".to_owned()], ..HomeState::default() };
    let facts = of_items(&show, &state, &[Item::song("hymn.json", "Hymn")]);
    assert_eq!(codes(&facts), ["theme_gone"]);
    never_good(&facts, Area::Playlist, "a deleted theme");

    let mut screen = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    screen.theme = Some(Uuid::new_v4());
    let health = [good(&screen)];
    state.screens = vec![screen];
    let facts = part(&show, &state, |gather| gather.screens(&health, crate::on_screen::OnScreen::NOTHING));
    assert_eq!(codes(&facts), ["screen_theme_gone"]);
    never_good(&facts, Area::Screens, "a screen's deleted theme");
}

/// Each audience screen's own theme, and each stage layout, has the words measured in it.
#[test]
fn the_words_are_measured_in_each_screens_own_look() {
    let (show, mut state, items) = with_song(|_| {});
    let own = Arc::new(Theme { id: Uuid::new_v4(), ..Theme::builtin() });
    let mut stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    stream.theme = Some(own.id);
    let mut stage = Screen::new("Stage".to_owned(), Output::Ndi("Stage".to_owned()));
    stage.kind = Kind::Stage;
    let health = [good(&stream), good(&stage)];
    state.screens = vec![stream, stage];
    state.stage_on = true;
    let facts = with(std::slice::from_ref(&own), |themes| {
        let mut gather = Gather::new(&show, &state, themes);
        gather.screens(&health, crate::on_screen::OnScreen::NOTHING);
        gather.items(&items);
        gather.facts
    });
    let decks: Vec<_> = facts.decks.iter().map(|deck| (deck.screen.as_deref(), deck.theme.id == own.id)).collect();
    assert_eq!(decks, [(Some("Stream"), true), (None, false)]);
    let stages: Vec<&str> = facts.stages.iter().map(|(screen, _)| screen.as_str()).collect();
    assert_eq!(stages, ["Stage"]);
}

#[test]
fn a_box_in_another_room_is_never_taken_for_good() {
    let (show, state) = (Show::new(Vec::new()), HomeState::default());
    let said = |status: LinkStatus| {
        let facts = part(&show, &state, |gather| gather.rooms([("Overflow", status)].into_iter()));
        never_good(&facts, Area::Screens, "a room");
        (codes(&facts), unchecked(&facts))
    };
    let connected = || LinkStatus { connected: true, ..LinkStatus::default() };
    assert_eq!(said(LinkStatus::default()), (vec!["room_not_connected"], vec![]));
    assert_eq!(said(connected()), (vec![], vec!["room_display"]));
    let lacks = LinkStatus { missing: vec!["a1".to_owned()], ..connected() };
    assert_eq!(said(lacks), (vec!["room_lacks_files"], vec!["room_display"]));
    assert_eq!(said(LinkStatus { let_go: true, ..connected() }), (vec![], vec!["room_let_go"]));
}

/// What a slide starts is looked at as the slide is: a prop's picture and words, a message's
/// words, and an announced song's own slides, once, also when it starts itself.
#[test]
fn what_a_slide_starts_is_looked_at_too() {
    let mut prop = crate::props::Prop::new("Logo".to_owned());
    prop.slide.objects.push(sp_model::Object::web("https://example.com".to_owned()));
    let message = crate::messages::Message::new("Parking".to_owned());
    let (prop_id, message_id) = (prop.id, message.id);
    let first = a_song(|slide| {
        slide.actions.push(ShowAction::Prop { id: prop_id, show: true });
        slide.actions.push(ShowAction::Message { id: message_id, show: true });
        slide.actions.push(ShowAction::Announce { what: Announced::Song { key: "other.json".to_owned() } });
    });
    let mut other = a_song(|slide| {
        slide.actions.push(ShowAction::Song { key: "other.json".to_owned() });
        slide.actions.push(ShowAction::Timer { id: Uuid::new_v4(), act: sp_model::TimerDo::Start });
    });
    other.title = "Other".to_owned();
    let show = Show::new(vec![Arc::new(first), Arc::new(other)]);
    let state = HomeState {
        song_keys: vec!["hymn.json".to_owned(), "other.json".to_owned()],
        props: vec![prop],
        messages: vec![message],
        ..HomeState::default()
    };
    let facts = of_items(&show, &state, &[Item::song("hymn.json", "Hymn")]);
    let names: Vec<&str> = facts.decks.iter().map(|deck| deck.name.as_str()).collect();
    assert_eq!(names, ["Logo", "Parking", "Other", "Hymn"]);
    assert_eq!(unchecked(&facts), ["web_pages"], "the prop's");
    assert_eq!(codes(&facts), ["action_gone"], "the announced song's");
    assert_eq!(facts.report.findings[0].goto, Goto::Item(0, Some(0)), "at the slide that starts it");
}

/// Only the audio playlist shown is looked at: it is named, and the others are said not to be.
#[test]
fn other_audio_playlists_are_said_not_to_be_looked_at() {
    let (show, mut state, items) = with_song(|_| {});
    let list = |name: &str| crate::audio::Playlist {
        tracks: vec![crate::audio::Track::of("/nowhere/a.mp3".into())],
        ..crate::audio::Playlist::new(name.to_owned())
    };
    state.audio.playlists = vec![list("Before")];
    state.audio.current = 0;
    let facts = of_items(&show, &state, &items);
    assert_eq!(unchecked(&facts), [""; 0]);
    assert!(facts.report.checked.iter().any(|(_, words)| words.contains("Before")));
    state.audio.playlists.push(list("After"));
    let facts = of_items(&show, &state, &items);
    assert_eq!(unchecked(&facts), ["other_audio_playlists"]);
    never_good(&facts, Area::Sound, "another audio playlist");
}

/// A video is good only once it was looked at and nothing was wrong.
#[test]
fn a_video_is_what_the_look_at_it_found() {
    let path = PathBuf::from("/nowhere/b.mp4");
    let mut files = FileFacts::default();
    assert_eq!(plays(&files, &path, "b"), Plays::Unknown);
    let marks = |cant, slow| crate::media_check::Marks { cant, slow, ..Default::default() };
    files.checked(&path, marks(None, false));
    assert_eq!(plays(&files, &path, "b"), Plays::Yes);
    files.checked(&path, marks(None, true));
    assert!(matches!(plays(&files, &path, "b"), Plays::Poorly(_)));
    files.checked(&path, marks(Some(crate::media_check::Cant::Unreadable), false));
    assert!(matches!(plays(&files, &path, "b"), Plays::No(_)));
    files.check_gave_up(&path);
    assert_eq!(plays(&files, &path, "b"), Plays::Unknown, "a look that couldn't tell is no good one");
    files.checked(&path, marks(None, false));
    files.play_failed(&path, "b.mp4: it failed.".to_owned());
    assert_eq!(plays(&files, &path, "b"), Plays::No("b.mp4: it failed.".to_owned()), "it failed on the screens");
}

/// A video whose still couldn't be read is still being looked at until its check answers: not said
/// to be broken, nor good. A picture that couldn't be read is said to be.
#[test]
fn a_video_still_being_checked_is_neither_broken_nor_good() {
    let (video, picture) = (PathBuf::from("/nowhere/b.mp4"), PathBuf::from("/nowhere/a.png"));
    let mut state = HomeState::default();
    let known = |state: &HomeState, path: &Path| {
        let show = Show::new(Vec::new());
        let facts = part(&show, state, |gather| gather.file(path.to_owned(), "b".to_owned(), Goto::Item(0, None)));
        facts.files[0].known.clone()
    };
    state.files.no_picture(&video, Unavailable::Unreadable);
    // (Without FFmpeg this computer can't play it, whatever its check would say.)
    if !media::needs_missing_ffmpeg(&video) {
        assert_eq!(known(&state, &video), Known::Video(Plays::Unknown));
        state.files.check_gave_up(&video);
        assert_eq!(known(&state, &video), Known::Unreadable);
    }
    state.files.no_picture(&picture, Unavailable::Unreadable);
    assert_eq!(known(&state, &picture), Known::Unreadable);
}

/// What the report stands on, compared once a second while it is on the window: the same for as
/// long as nothing changes, another once a cable is pulled or a song changed, and quick.
#[test]
fn a_change_of_the_screens_or_a_song_is_seen_and_the_look_is_quick() {
    let songs: Vec<_> = (0..200).map(|_| Arc::new(a_song(|_| {}))).collect();
    let keys: Vec<String> = (0..200).map(|at| format!("{at}.json")).collect();
    let items: Vec<Item> = keys.iter().map(|key| Item::song(key.clone(), "Hymn")).collect();
    let screen = Screen::new("Main".to_owned(), Output::Ndi("Main".to_owned()));
    let state = HomeState { song_keys: keys, screens: vec![screen.clone()], ..HomeState::default() };
    let look = |show: &Show, health: Health| {
        let facts = part(show, &state, |gather| {
            gather.screens(&[(screen.id, health)], crate::on_screen::OnScreen::NOTHING);
            gather.items(&items);
        });
        facts.basis()
    };
    let show = Show::new(songs.clone());
    let began = std::time::Instant::now();
    let first = look(&show, Health::GOOD);
    let again = look(&show, Health::GOOD);
    eprintln!("a look at 200 songs' state: {:?}", began.elapsed() / 2);
    assert!(first == again);
    assert!(first != look(&show, Health::trouble("ndi_failed")));
    let mut changed = songs;
    changed[150] = Arc::new(a_song(|slide| slide.enabled = false));
    assert!(first != look(&Show::new(changed), Health::GOOD));
}
