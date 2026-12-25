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
        // Somebody receives every screen, unless the test says otherwise.
        all.receivers = state.screens.iter().map(|screen| (screen.id, Receivers::Some)).collect();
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
        sound: true,
        muted: false,
        end_action: sp_model::VideoEnd::Stop,
        in_playlist: false,
        settings: sp_model::VideoSettings::default(),
        start_past: None,
    });
    in_settings(&state);
}

/// Screens drawn in software are one thing to look at, however many screens there are, and never
/// "All good"; where a graphics card or chip draws, nothing is said.
#[test]
fn screens_drawn_in_software_are_found_once() {
    use crate::no_graphics::{System, software_drawing};
    let show = Show::new(Vec::new());
    let screens = ["Main", "Side"].map(|name| Screen::new(name.to_owned(), Output::Display(name.to_owned())));
    let health: Vec<_> = screens.iter().map(good).collect();
    let mut state = HomeState { screens: screens.to_vec(), ..HomeState::default() };
    let said =
        |state: &HomeState| part(&show, state, |gather| gather.screens(&health, crate::on_screen::OnScreen::NOTHING));
    assert_eq!(codes(&said(&state)), [""; 0]);
    for (system, driver) in [(System::Windows, "from the computer's maker"), (System::Linux, "Mesa")] {
        state.drawn_in_software = Some(system);
        let facts = said(&state);
        assert_eq!(codes(&facts), ["drawn_in_software"], "{system:?}");
        let finding = &facts.report.findings[0];
        assert_eq!(finding.goto, Goto::Settings(crate::home::Pane::Screens));
        assert_eq!(finding.fault.level(), crate::ready::Level::Look);
        assert!(finding.fault.text().contains(driver), "{}", finding.fault.text());
        never_good(&facts, Area::Screens, "screens drawn in software");
    }
    assert_eq!(software_drawing(false), None);
    let here = if cfg!(windows) { Some(System::Windows) } else { Some(System::Linux) };
    assert_eq!(software_drawing(true), here.filter(|_| !cfg!(target_os = "macos")));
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
    state.notices.slow_screens();
    assert_eq!(said(&state, false), [""; 0], "a line of its own says it");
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

/// An NDI screen is good only while somebody receives it: with nobody, or where NDI can't count,
/// that is said. How many they are is nothing to the answer.
#[test]
fn an_ndi_screen_is_good_only_when_somebody_receives_it() {
    let show = Show::new(Vec::new());
    let stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    let state = HomeState { screens: vec![stream.clone()], ..HomeState::default() };
    let said = |receivers: Option<Receivers>| {
        part(&show, &state, |gather| {
            gather.receivers = receivers.map(|some| (stream.id, some)).into_iter().collect();
            gather.screens(&[good(&stream)], crate::on_screen::OnScreen::NOTHING);
        })
    };
    let facts = said(Some(Receivers::Some));
    assert_eq!((codes(&facts), unchecked(&facts)), (vec![], vec![]));
    assert_eq!(facts.report.verdict(Area::Screens), super::super::Verdict::Good);
    let facts = said(Some(Receivers::None));
    assert_eq!((codes(&facts), unchecked(&facts)), (vec!["ndi_nobody_receives"], vec![]));
    never_good(&facts, Area::Screens, "an NDI screen nobody receives");
    for unknown in [Some(Receivers::Unknown), None] {
        let facts = said(unknown);
        assert_eq!((codes(&facts), unchecked(&facts)), (vec![], vec!["ndi_receivers"]));
        never_good(&facts, Area::Screens, "an NDI screen whose receivers aren't known");
    }
}

/// What is said of these screens, each on or switched off: of an NDI one that is on, somebody receives it.
fn said_of(screens: &[(&Screen, bool)]) -> Facts {
    let show = Show::new(Vec::new());
    let all = screens.iter().map(|(screen, on)| Screen { on: *on, ..(*screen).clone() }).collect();
    let state = HomeState { screens: all, ..HomeState::default() };
    let health: Vec<_> = (state.screens.iter())
        .map(|one| match (one.on, one.sends_while_off()) {
            (true, _) => good(one),
            (false, true) => (one.id, Health::off("sending_black")),
            (false, false) => (one.id, Health::off("switched_off")),
        })
        .collect();
    part(&show, &state, |gather| {
        gather.receivers = state.screens.iter().map(|one| (one.id, Receivers::Some)).collect();
        gather.screens(&health, crate::on_screen::OnScreen::NOTHING);
    })
}

fn display(name: &str) -> Screen {
    Screen::new(name.to_owned(), Output::Display(name.to_owned()))
}

/// A screen left off on purpose is no fault while the room's own shows, or another in the room beside it.
#[test]
fn a_screen_switched_off_beside_one_that_shows_is_no_fault() {
    let (main, lobby) = (display("Main"), display("Lobby"));
    let stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    let mut stage = display("Stage");
    stage.kind = Kind::Stage;
    for (screens, off) in [
        (vec![(&main, true), (&lobby, false)], "Lobby"),
        (vec![(&main, true), (&lobby, false), (&stream, true)], "Lobby"),
        (vec![(&main, true), (&stream, false)], "Stream"),
        (vec![(&main, true), (&stage, false)], "Stage"),
        (vec![(&stage, false), (&main, true)], "Stage"),
    ] {
        let facts = said_of(&screens);
        assert_eq!(codes(&facts), [""; 0], "{off}");
        let words = format!("“{off}” is switched off");
        assert!(facts.report.checked.iter().any(|(_, seen)| *seen == words), "{off}");
        assert_eq!(facts.report.verdict(Area::Screens), super::super::Verdict::Good, "{off}");
    }
    let show = Show::new(Vec::new());
    let state = HomeState { screens: vec![main.clone(), lobby.clone()], ..HomeState::default() };
    let far = (main.id, Health { state: HealthState::Trouble, reason: Some("display_disconnected") });
    let health = [far, (lobby.id, Health::off("switched_off"))];
    let facts = part(&show, &state, |gather| gather.screens(&health, crate::on_screen::OnScreen::NOTHING));
    assert_eq!(codes(&facts), ["screen", "screen"], "with nothing going out it is said");
}

/// The projector switched off last week and forgotten is always said, whatever else goes out: who receives
/// a stream may be anywhere, and a screen in the lobby isn't before the congregation.
#[test]
fn the_rooms_own_screen_switched_off_is_never_good() {
    let (main, side) = (display("Main"), display("Side"));
    let stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    let second = Screen::new("Second".to_owned(), Output::Ndi("Second".to_owned()));
    for screens in [
        vec![(&main, false), (&stream, true)],
        vec![(&main, false), (&side, true)],
        vec![(&stream, false), (&second, true)],
        // Not the first, and yet a display with only a stream beside it.
        vec![(&stream, true), (&main, false)],
    ] {
        let facts = said_of(&screens);
        let off = screens.iter().find(|(_, on)| !on).map(|(screen, _)| screen.name.as_str()).unwrap();
        assert_eq!(codes(&facts), ["screen"], "{off}");
        never_good(&facts, Area::Screens, off);
        let ticked = facts.report.checked.iter().any(|(_, words)| words.contains("switched off"));
        assert!(!ticked, "{off} is never ticked");
    }
    // Two streams, the first of them going out: no display is dark.
    assert_eq!(codes(&said_of(&[(&stream, true), (&second, false)])), [""; 0]);
    // A key is the other half of its fill, wherever it is in the list: never the room's own screen.
    let mut key = display("Key");
    key.look.key_of = Some(main.id);
    assert_eq!(codes(&said_of(&[(&key, false), (&main, true)])), [""; 0]);
    assert_eq!(codes(&said_of(&[(&key, true), (&main, false)])), ["screen"]);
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
    state.ndi.not_installed = true;
    assert_eq!(codes(&of_items(&show, &state, &items)), ["ndi_missing"], "nothing to do with its cable");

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

fn picture_object(file: &str) -> sp_model::Object {
    let kind = ObjectKind::image(file.to_owned(), None, sp_model::ImageFit::default());
    sp_model::Object { kind, ..sp_model::Object::web(String::new()) }
}

/// The pictures of a screen's own theme are looked at like those of the songs' theme, and each is
/// put right in the theme that shows it.
#[test]
fn the_pictures_of_a_screens_own_theme_are_looked_at() {
    let (show, mut state, items) = with_song(|_| {});
    let mut own = Theme { id: Uuid::new_v4(), name: "Lower third".to_owned(), ..Theme::builtin() };
    own.background_picture = Some("/nowhere/back.png".to_owned());
    let used = own.template_for(&a_song(|_| {}).groups[0].slides[0]).expect("a layout").id;
    for template in &mut own.templates {
        template.objects.push(picture_object(if template.id == used {
            "/nowhere/logo.png"
        } else {
            "/nowhere/no.png"
        }));
    }
    assert!(own.templates.len() > 1, "one that no slide uses");
    let own = Arc::new(own);
    let mut stream = Screen::new("Stream".to_owned(), Output::Ndi("Stream".to_owned()));
    stream.theme = Some(own.id);
    let health = [good(&stream)];
    state.screens = vec![stream];
    let looked_at = |state: &HomeState| {
        with(std::slice::from_ref(&own), |themes| {
            let mut gather = Gather::new(&show, state, themes);
            gather.screens(&health, crate::on_screen::OnScreen::NOTHING);
            gather.items(&items);
            gather.facts.files.into_iter().map(|file| (file.name, file.goto)).collect::<Vec<_>>()
        })
    };
    let goto = Goto::Theme(own.id);
    let named = |file: &str| (format!("{file} in the theme Lower third"), goto);
    assert_eq!(looked_at(&state), [named("back.png"), named("logo.png")], "and not the layout nobody uses");
    state.screens[0].output = Output::Off;
    assert!(looked_at(&state).is_empty(), "a screen that is off shows none of them");
}

/// The same song twice has its faults once.
#[test]
fn a_song_twice_in_the_playlist_is_told_of_once() {
    let (show, state, items) = with_song(|slide| slide.macros.push(Uuid::new_v4()));
    let twice = [items[0].clone(), items[0].clone()];
    assert_eq!(codes(&of_items(&show, &state, &twice)), ["action_gone"]);
    let (show, state, items) = with_song(|slide| slide.enabled = false);
    assert_eq!(codes(&of_items(&show, &state, &[items[0].clone(), items[0].clone()])), ["nothing_to_show"]);
}

/// Done every second on the window's thread while the answer is on show: the media bin and the
/// library are each gone through once, however many of their files and songs the playlist names.
#[test]
fn the_bin_and_the_library_are_gone_through_once_for_a_look() {
    let count = 5000;
    let song = Arc::new(a_song(|_| {}));
    let mut show = Show::new(vec![song; count]);
    for at in 0..2000 {
        show.add_media(MediaItem::new(at.to_string(), format!("/nowhere/a folder of the bin/{at}.png").into()));
    }
    let keys: Vec<String> = (0..count).map(|at| format!("{at}.json")).collect();
    let files = show.media().iter().rev().take(300).map(|item| item.path.clone()).collect();
    let list = crate::media::Playlist { files, ..crate::media::Playlist::new("Walk-in".to_owned()) };
    let mut items = vec![Item::MediaPlaylist { id: list.id, name: list.name.clone() }];
    items.extend(keys.iter().rev().take(30).map(|key| Item::song(key.clone(), "Hymn")));
    items.extend(show.media().iter().rev().take(30).map(|item| Item::Media { id: item.id, name: item.name.clone() }));
    let state = HomeState { song_keys: keys, media_playlists: vec![list], ..HomeState::default() };
    with(&[], |themes| {
        let began = std::time::Instant::now();
        let mut gather = Gather::new(&show, &state, themes);
        gather.items(&items);
        eprintln!("a look at 300 files of a bin of 2000, and 30 songs of {count}: {:?}", began.elapsed());
        assert_eq!(gather.facts.files.len(), 330);
        assert_eq!(gather.facts.decks.len(), 30);
        assert_eq!(gather.library.walks.get(), 3, "by path, by id, and the songs");
    });
    // And nothing here goes through them, or asks the disk for FFmpeg, by another way.
    let source = include_str!("../gather.rs");
    assert_eq!(source.matches(".media().iter()").count(), 2);
    assert_eq!(source.matches("studio::playlist_song(").count(), 1);
    assert!(!source.contains("needs_missing_ffmpeg"));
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

/// The audio playlist shown is tried, and the files of the others are looked for: a second one that
/// is whole doesn't keep a church from "All good".
#[test]
fn the_files_of_every_audio_playlist_are_looked_for() {
    let (show, mut state, items) = with_song(|_| {});
    let list = |name: &str| crate::audio::Playlist {
        tracks: vec![crate::audio::Track::of(format!("/nowhere/{name}.mp3").into())],
        ..crate::audio::Playlist::new(name.to_owned())
    };
    state.audio.playlists = vec![list("After"), list("Before")];
    state.audio.current = 1;
    let facts = of_items(&show, &state, &items);
    assert_eq!((codes(&facts), unchecked(&facts)), (vec![], vec![]));
    let files: Vec<_> = facts.files.iter().map(|file| (file.kind, file.list.as_deref())).collect();
    assert_eq!(files, [(FileKind::Sound, None), (FileKind::OtherSound, Some("After"))]);
    let seen: Vec<&str> = facts.report.checked.iter().map(|(_, words)| words.as_str()).collect();
    assert!(seen.contains(&"The audio playlist “Before”") && seen.contains(&"The files of 1 other audio playlist"));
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
    assert_eq!(known(&state, &video), Known::Video(Plays::Unknown));
    state.files.check_gave_up(&video);
    assert_eq!(known(&state, &video), Known::Unreadable);
    // One being copied, and one that has gone since, are each a change of what the report stands on.
    state.files.being_copied(&video);
    assert_eq!(known(&state, &video), Known::Copying);
    assert_eq!(known(&state, &picture), Known::Nothing);
    state.files.no_picture(&picture, Unavailable::Missing);
    assert_eq!(known(&state, &picture), Known::Missing);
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

/// The wall test picture is a test picture like any other: on every screen it is said as the test
/// pattern is, and on one screen it is said by its name, with that screen's settings to go to.
#[test]
fn a_wall_test_picture_left_on_is_named_with_its_screen() {
    let show = Show::new(Vec::new());
    let screens = ["Hall", "Wall"].map(|name| Screen::new(name.to_owned(), Output::Display("Projector".to_owned())));
    let wall = screens[1].id;
    let mut state = HomeState { screens: screens.to_vec(), ..HomeState::default() };
    let tests = |state: &HomeState| {
        let facts = part(&show, state, |gather| gather.screens(&[], crate::on_screen::OnScreen::NOTHING));
        let found = facts.report.findings.into_iter().filter(|finding| finding.fault.code().starts_with("test_p"));
        found.map(|finding| (finding.fault.code(), finding.fault.text(), finding.goto)).collect::<Vec<_>>()
    };
    assert!(tests(&state).is_empty());

    state.wall_test = Some(WallTest::One(wall));
    let found = tests(&state);
    let [(code, words, goto)] = found.as_slice() else { panic!("one finding: {found:?}") };
    assert_eq!((*code, *goto), ("test_picture_on", Goto::Screen(wall)));
    assert!(words.contains("Wall") && !words.contains("Hall"), "{words}");

    state.wall_test = Some(WallTest::All);
    let found = tests(&state);
    let [(code, _, goto)] = found.as_slice() else { panic!("one finding: {found:?}") };
    assert_eq!((*code, *goto), ("test_pattern", Goto::Window(crate::ready::Control::Playing)));

    state.wall_test = Some(WallTest::One(Uuid::new_v4()));
    assert!(tests(&state).is_empty(), "its screen was taken away: nobody sees it");
}

/// A screen that uses a part of its display is good, and said to; one whose part has no room
/// there is found, with its settings to go to.
#[test]
fn a_screens_part_is_said_and_found_when_its_display_has_no_room_for_it() {
    let show = Show::new(Vec::new());
    let mut wall = Screen::new("Wall".to_owned(), Output::Display("Processor".to_owned()));
    wall.part = Some(crate::screens::Part { used: true, wide: 1920, high: 384, left: 0, top: 0 });
    let id = wall.id;
    let good = [(id, Health { state: HealthState::Good, reason: None })];
    let mut state = HomeState { screens: vec![wall], ..HomeState::default() };
    let look =
        |state: &HomeState| part(&show, state, |gather| gather.screens(&good, crate::on_screen::OnScreen::NOTHING));
    for (size, fits) in [(None, true), (Some((1920, 1080)), true), (Some((1280, 720)), false)] {
        state.screen_sizes = vec![size];
        let facts = look(&state);
        assert_eq!(codes(&facts), if fits { vec![] } else { vec!["part_doesnt_fit"] }, "{size:?}");
        assert!(facts.report.findings.iter().all(|finding| finding.goto == Goto::Screen(id)));
        let said = &facts.report.checked;
        assert!(said.iter().any(|(_, words)| words.contains("1920 \u{d7} 384")), "{said:?}");
    }
}

/// Songs still coming in, and an app about to start again, keep the check from being good until
/// they are over.
#[test]
fn what_is_still_under_way_is_said_to_be_waited_for() {
    let (show, mut state) = (Show::new(Vec::new()), HomeState::default());
    let found = |state: &HomeState, coming, leaving| {
        let facts = part(&show, state, |gather| gather.under_way(coming, leaving));
        assert!(facts.report.findings.iter().all(|finding| finding.goto == Goto::Again));
        codes(&facts)
    };
    assert_eq!(found(&state, false, false), [""; 0]);
    assert_eq!(found(&state, true, false), ["coming_in"]);
    assert_eq!(found(&state, false, true), ["about_to_restart"]);
    state.notices.under_way(7, "The song pack is being opened.");
    assert_eq!(found(&state, false, false), ["coming_in"]);
    state.notices.came_that_far(7);
    assert_eq!(found(&state, false, false), [""; 0]);
}

/// Why a video failed is said with its name, never with where it is kept.
#[test]
fn a_videos_failure_doesnt_tell_its_folder() {
    let path = Path::new("/Users/someone/Movies/Welcome.mov");
    let mut files = FileFacts::default();
    files.play_failed(path, format!("{} has no picture.", path.display()));
    assert_eq!(plays(&files, path, "Welcome.mov"), Plays::No("Welcome.mov has no picture.".to_owned()));
}

/// AirPlay matters only where something shows it, by its tile or in a box: switched off, not
/// running or not there it is found, and with nobody showing a screen yet it is never good.
#[test]
fn airplay_is_said_as_itself_and_only_where_something_shows_it() {
    let source = sp_model::AIRPLAY_SOURCE.to_owned();
    let ready = |on, device: Option<&str>| {
        let name = "Youth Hall".to_owned();
        Some(crate::ndi_in::AirPlay { source: source.clone(), on, name, device: device.map(str::to_owned) })
    };
    let (show, mut state, items) = with_song(|slide| slide.objects.push(sp_model::Object::mirror()));
    state.mirror.ask = true;
    let settings = Goto::Settings(Pane::PhoneScreens);

    let missing = of_items(&show, &state, &items);
    assert_eq!(codes(&missing), ["airplay_missing"]);
    state.ndi.airplay = ready(false, None);
    let off = of_items(&show, &state, &items);
    assert_eq!((codes(&off), off.report.findings[0].goto), (vec!["airplay_off"], settings));
    state.ndi.airplay = ready(true, None);
    state.mirror.problem = Some("it stopped".to_owned());
    let trouble = of_items(&show, &state, &items);
    assert_eq!((codes(&trouble), trouble.report.findings[0].goto), (vec!["airplay_trouble"], settings));

    state.mirror.problem = None;
    let waiting = of_items(&show, &state, &items);
    assert_eq!((codes(&waiting), unchecked(&waiting)), (vec![], vec!["airplay_waiting"]));
    assert_eq!(waiting.camera, None, "no camera's permission is asked about for it");
    never_good(&waiting, Area::Files, "AirPlay that nobody uses yet");
    state.ndi.airplay = ready(true, Some("Anna's iPhone"));
    let shown = of_items(&show, &state, &items);
    assert_eq!((codes(&shown), unchecked(&shown)), (vec![], vec![]));
    let said = |facts: &Facts| facts.report.checked.iter().filter(|(_, words)| words.contains("AirPlay")).count();
    assert_eq!(said(&shown), 1);
    assert!(!format!("{:?}", shown.report).contains("Anna"), "whose it is, is told to nobody");
    state.mirror.ask = false;
    let open = of_items(&show, &state, &items);
    assert_eq!((codes(&open), said(&open)), (vec![], 2), "devices let in without a question: named, no fault");

    // Its tile is the same input, said once.
    let settings = sp_model::NdiMedia { source: Some(source.clone()), ..sp_model::NdiMedia::default() };
    let tile = MediaItem::ndi(Uuid::new_v4(), "AirPlay".to_owned(), settings);
    state.ndi.airplay = ready(false, None);
    let both = part(&show, &state, |gather| {
        gather.media(&tile, Goto::Playlist);
        gather.items(&items);
    });
    assert_eq!(codes(&both), ["airplay_off"]);

    let (show, _, items) = with_song(|_| {});
    let none = of_items(&show, &state, &items);
    assert_eq!((codes(&none), unchecked(&none)), (vec![], vec![]), "nothing shows it");
}

/// A song is asked for what the strictest screen that shows it in its usual look needs, and for
/// nothing while no screen has measures.
#[test]
fn the_screen_that_needs_the_largest_words_decides_for_a_song() {
    let (show, mut state, items) = with_song(|_| {});
    let own = Arc::new(Theme { id: Uuid::new_v4(), ..Theme::builtin() });
    let tv = |name: &str, metres: f32| {
        let picture = sp_model::PictureSize::Diagonal(75.0 * 0.0254);
        let last_row = Some(sp_model::LastRow { picture, distance: metres });
        Screen { last_row, ..Screen::new(name.to_owned(), Output::Display(name.to_owned())) }
    };
    let asked = |state: &HomeState| {
        with(std::slice::from_ref(&own), |themes| {
            let mut gather = Gather::new(&show, state, themes);
            gather.items(&items);
            gather.facts.decks.iter().map(|deck| (deck.screen.is_some(), deck.last_row)).collect::<Vec<_>>()
        })
    };
    let needs = |screen: Screen| crate::screens::letters_needed(&[screen], |_| false);
    state.screens = vec![Screen { last_row: None, ..tv("Hall", 1.0) }];
    assert_eq!(asked(&state), [(false, None)]);
    for order in [[6.0, 10.0], [10.0, 6.0]] {
        state.screens = vec![tv("Hall", order[0]), tv("Balcony", order[1])];
        assert_eq!(asked(&state), [(false, needs(tv("Balcony", 10.0)))]);
    }
    // One with a theme of its own shows other sizes, and is measured in that theme.
    state.screens = vec![tv("Hall", 6.0), Screen { theme: Some(own.id), ..tv("Lobby", 30.0) }];
    assert_eq!(asked(&state), [(true, None), (false, needs(tv("Hall", 6.0)))]);
}
