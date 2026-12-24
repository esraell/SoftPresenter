//! Every control has a hint: the windows drawn in the states a person meets, with Quick Help off,
//! and every control the toolkit knows of in each (everything it made focusable: each key, field,
//! switch, tab, slide, row and card that takes a click or a drag) must have something to show
//! with Quick Help on, through `quick_help::Hint`: what it does, why it is greyed while it is, a
//! picture key's name, or that it is no control.
//!
//! A closed menu is never drawn, so its items (which need no hint) drop out by themselves. A
//! state a person meets that isn't drawn here isn't checked: a new view, page or sheet adds its
//! case.

use std::sync::Arc;

use egui::{Rect, pos2, vec2};
use sp_engine::{Command, Show, SlideRef};

use super::tests::{Silent, controls, forget, list, silent};
use crate::home::{HomeState, NewStart, Pane, Preview};

/// A window drawn: its controls that said nothing, and how many controls it had.
struct Drawn {
    silent: Vec<Silent>,
    controls: usize,
}

/// Draws `body` a few frames in a window `size` large (later frames lay out what the first
/// measured), and gives the controls that said nothing in the last.
fn draw(size: egui::Vec2, mut body: impl FnMut(&mut egui::Ui)) -> Drawn {
    let ctx = egui::Context::default();
    crate::studio::apply_style(&ctx);
    ctx.enable_accesskit();
    let mut last = Drawn { silent: Vec::new(), controls: 0 };
    for frame in 0..3 {
        forget();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            time: Some(f64::from(frame) * 0.1),
            ..egui::RawInput::default()
        };
        let output = ctx.run_ui(raw, &mut body);
        if frame == 2 {
            last = Drawn { silent: silent(&output), controls: controls(&output) };
        }
        output.drop_without_applying_deltas();
    }
    last
}

/// The operator's window, 1440 × 900, in `state`.
fn home(show: &Show, state: &mut HomeState) -> Drawn {
    draw(vec2(1440.0, 900.0), |ui| {
        crate::home::home_ui(ui, show, state, &sp_model::Theme::builtin(), &mut |_| None, Preview::default(), None);
    })
}

/// The Settings window at `pane`, tall enough for a whole page to lay out.
fn settings(show: &Show, state: &mut HomeState, pane: Pane) -> Drawn {
    state.preferences_pane = pane;
    draw(vec2(1100.0, 3200.0), |ui| crate::home::settings_ui(ui, state, show))
}

/// The Screens window.
fn screens(state: &mut HomeState) -> Drawn {
    draw(vec2(1100.0, 1600.0), |ui| {
        crate::home::screens_ui(ui, state, true);
    })
}

/// Three songs of three slides (two in a group), the first open with its second slide on screen, and two pictures
/// in the media bin.
fn sample() -> Show {
    let songs = ["Morning Song", "Evening Song", "A Third Song"]
        .iter()
        .map(|title| {
            Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nWords one\n\nWords two\n\n[Chorus]\nWords three\n"))
        })
        .collect();
    let mut show = Show::new(songs);
    for name in ["a.png", "b.png"] {
        show.add_media(sp_model::MediaItem::new(name.into(), name.into()));
    }
    show.apply(Command::GoTo(SlideRef { presentation: 0, slide: 1 }));
    show
}

/// The tool tabs open at `tab`, with one of each thing in them and its card's settings folded
/// out: a timer, a message (leaving by itself), a prop, a macro, a stage screen with the layouts,
/// two tracks in the audio playlist (the first playing) and a translation's screen.
fn one_of_each(tab: usize) -> HomeState {
    use crate::screens::{Output, Screen};
    let mut state = HomeState { live_tab: tab, ..HomeState::default() };
    let timer = crate::timers::Timer::new("Sermon".to_owned());
    state.timer_open = Some(timer.id);
    state.timers.push(timer);
    let mut message = crate::messages::Message::new("Notice".to_owned());
    message.text = "Parents to the hall".to_owned();
    message.dismiss_after = Some(15);
    state.message_selected = Some(message.id);
    state.messages.push(message);
    let prop = crate::props::Prop::new("Logo".to_owned());
    state.prop_open = Some(prop.id);
    state.props.push(prop);
    let made = crate::macros::Macro::new("Start".to_owned());
    state.macro_open = Some(made.id);
    state.macros.push(made);
    state.screens =
        vec![Screen::new("Room".to_owned(), Output::Window), Screen::stage("Band".to_owned(), Output::Window)];
    state.stage_layouts = crate::stage::builtin_layouts();
    let tracks: Vec<crate::audio::Track> =
        ["Prelude", "Offering"].iter().map(|name| crate::audio::Track::of(format!("{name}.wav").into())).collect();
    state.audio_playing.track = tracks.first().map(|track| track.id);
    state.audio.shown_mut().name = "Walk-in".to_owned();
    state.audio.shown_mut().tracks = tracks;
    state.voxlive.screens = vec![crate::voxlive::Screen {
        name: "Spanish".to_owned(),
        language: "es".to_owned(),
        mode: "captions".to_owned(),
        url: "https://voxlive.app/listen/example/screen/abc2345".to_owned(),
        ..Default::default()
    }];
    state
}

/// Every case: its name and its drawing.
fn cases() -> Vec<(String, Drawn)> {
    let show = sample();
    let mut cases = Vec::new();
    let mut case = |name: &str, drawn: Drawn| cases.push((name.to_owned(), drawn));

    // The Show view, each tool tab of the right column in turn: empty, and with one of each
    // thing in it, its card's settings folded out (a timer running, a message leaving by itself).
    for tab in 0..7 {
        let mut state = HomeState { live_tab: tab, ..HomeState::default() };
        case(&format!("Show view, tool tab {tab}"), home(&show, &mut state));
        let mut state = one_of_each(tab);
        case(&format!("Show view, tool tab {tab}, one of each, folded out"), home(&show, &mut state));
    }
    // Timers with a timer running and one counting to a time of day, folded away; a message on
    // screen.
    let mut state = one_of_each(0);
    state.timer_open = None;
    state.timers[0].start(std::time::Instant::now());
    let mut until = crate::timers::Timer::new("Doors".to_owned());
    until.kind = crate::timers::Kind::CountdownTo { hour: 10, minute: 30, second: 0 };
    state.timers.push(until);
    case("Show view, timers running, folded away", home(&show, &mut state));
    // One that counts to a time of day, on days of the week, its settings folded out.
    let mut state = one_of_each(0);
    state.timers[0] = serde_json::from_value(serde_json::json!({
        "id": sp_model::Uuid::from_u128(1), "name": "Service", "days": ["sun"],
        "kind": {"type": "countdown_to", "hour": 10, "minute": 0, "second": 0},
    }))
    .expect("a timer");
    state.timer_open = Some(state.timers[0].id);
    case("Show view, a countdown to a time of day, folded out", home(&show, &mut state));
    let mut state = one_of_each(1);
    state.message_live = state.messages.first().map(|message| (message.clone(), std::time::Instant::now()));
    case("Show view, a message on screen", home(&show, &mut state));
    // A media item whose file is missing (its tile's Locate…), one that can't be read, and a song
    // file that can't be read (its row after the songs).
    let mut state = HomeState {
        unreadable_songs: vec![crate::load::Unreadable {
            path: "Songs/x.sppres".into(),
            title: "A Song From A Newer Version".to_owned(),
            id: None,
            reason: "saved by a newer version".to_owned(),
        }],
        ..HomeState::default()
    };
    state.files.no_picture(&show.media()[0].path, crate::media::Unavailable::Missing);
    state.files.no_picture(&show.media()[1].path, crate::media::Unavailable::Unreadable);
    case("Show view, media missing and a song that can't be read", home(&show, &mut state));
    // A media playlist's own view, with its line of keys: as it is, and while it plays.
    let mut playlist = crate::media::Playlist::new("Loop".to_owned());
    playlist.files = show.media().iter().map(|item| item.path.clone()).collect();
    for playing in [false, true] {
        let mut state = HomeState {
            media_playlist_shown: Some(playlist.id),
            media_playing: playing.then_some(playlist.id),
            media_playlists: vec![playlist.clone()],
            ..HomeState::default()
        };
        case(&format!("Show view, a media playlist shown, playing: {playing}"), home(&show, &mut state));
    }
    let mut state = HomeState::default();
    case("Empty media bin Add Video Input", home(&Show::new(show.presentations().to_vec()), &mut state));
    let mut ndi_show = sample();
    let ndi_settings = sp_model::NdiMedia { source: Some("Network (Camera)".into()), muted: false };
    let ndi = sp_model::MediaItem::ndi(sp_model::Uuid::new_v4(), "Camera".into(), ndi_settings);
    ndi_show.add_media(ndi.clone());
    let mut state = HomeState::default();
    case("Missing NDI media tile", home(&ndi_show, &mut state));
    state.ndi.sources.push("Network (Other Camera)".into());
    // The window that chooses a video input: adding one, and changing a tile's.
    state.choosing_input = Some(crate::video_inputs::Choosing { item: None });
    case("Add a video input", home(&ndi_show, &mut state));
    state.choosing_input = Some(crate::video_inputs::Choosing { item: Some(ndi.id) });
    case("Choose the input for a tile", home(&ndi_show, &mut state));
    // The offer to move into the Applications folder (a Mac's), as it asks and after Move: the
    // copy there open, the move failed, and moving.
    use crate::move_app::{Destination, Offer, Origin, State};
    for (name, shown) in [
        ("asking", State::Asking),
        ("the copy there open", State::Open),
        ("failed", State::Failed("the copy couldn't be made".to_owned())),
        ("moving", State::Moving),
    ] {
        let to = Destination { folder: "/Applications".into(), system: true, replaces: true, left_behind: false };
        let image = Origin::DiskImage("/Volumes/SoftPresenter".into());
        let bundle = std::path::PathBuf::from("/Volumes/SoftPresenter/SoftPresenter.app");
        let mut offer = Offer::new(bundle.clone(), bundle, image, to);
        offer.state = shown;
        let mut state = HomeState { move_offer: Some(offer), ..HomeState::default() };
        case(&format!("Move to Applications, {name}"), home(&show, &mut state));
    }
    // A song pack's two windows: one to be made, with a video, small and with its list of songs; and one
    // that came, with a song that is different here.
    let songs = (0..20).map(|n| sp_model::parse_song_text(&format!("Song {n}"), "Light over the bay\n")).collect();
    let mut export = crate::pack::Export::plan(songs, &[], None, |_| None, &|_| None, |_| None);
    export.videos.push(("Media/a.mp4".to_owned(), std::path::PathBuf::from("no such video.mp4")));
    let taking = crate::home::pack_sheet::Taking::new(export, "Sunday".into(), Vec::new(), None);
    let mut state = HomeState { pack_to_take: Some(taking), ..HomeState::default() };
    case("Take to Another Computer", home(&show, &mut state));
    state.pack_to_take.as_mut().expect("the pack").choosing = true;
    case("Take to Another Computer, Choose Songs", home(&show, &mut state));
    let mut state = HomeState::default();
    state.packs_to_bring.push_back(crate::home::pack_sheet::Bringing::sample(2));
    case("Bring In", home(&show, &mut state));
    // With its list, a field to look for a title, and a song that is different here.
    let mut choosing = crate::home::pack_sheet::Bringing::sample(20);
    choosing.choosing = true;
    let mut state = HomeState::default();
    state.packs_to_bring.push_back(choosing);
    case("Bring In, Choose Songs", home(&show, &mut state));
    // What an import brought.
    let report = crate::import_report::tests::report();
    let songs = crate::home::pack_sheet::SongsIn::of(&report, &std::collections::HashMap::new());
    let mut state = HomeState { songs_in: Some(songs), ..HomeState::default() };
    case("What Came In", home(&show, &mut state));
    // A video input on the screens: its meter, its SOUND key and its stats under the preview.
    let mut state = HomeState { input_stats_open: true, ..HomeState::default() };
    state.input_live = Some(crate::video_inputs::Live {
        item: ndi.id,
        source: "Network (Camera)".into(),
        muted: false,
        signal: crate::video_inputs::Signal::Live,
        since: Some(std::time::Instant::now()),
        seconds: 3,
        stream: crate::ndi_in::Stream::default(),
        meter: crate::ndi_in::Meter::default(),
    });
    case("A video input on screen", home(&ndi_show, &mut state));
    // The left column listing a playlist.
    let mut state = HomeState { playlist_open: true, ..HomeState::default() };
    case("Show view, a playlist", home(&show, &mut state));
    // The chooser the name over the left column opens: the playlists, the libraries, Import
    // Folder… and Free Songbooks….
    let mut state = HomeState { chooser_open: true, ..HomeState::default() };
    case("Show view, the chooser", home(&show, &mut state));
    // The Bible view.
    let mut state = HomeState { bible_open: true, ..HomeState::default() };
    case("Bible view", home(&show, &mut state));
    // The Bible view with verses found by their words: the page's list, and under Slides their slides.
    for (name, view) in [("the list", crate::home::BibleView::Page), ("slides", crate::home::BibleView::Slides)] {
        let mut state = HomeState { bible_open: true, ..HomeState::default() };
        state.bible.view = view;
        state.bible.found = state.bible.verses_with("the beginning").unwrap_or_default();
        assert!(!state.bible.found.is_empty(), "verses to list");
        case(&format!("Bible view, verses found as {name}"), home(&show, &mut state));
    }
    // Edit: a song's slide.
    let editing = crate::editor::EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 });
    let mut state = HomeState { editing, ..HomeState::default() };
    case("Edit, a slide", home(&show, &mut state));
    // Edit: a box picked on the slide, each tab of the inspector.
    use crate::inspector::InspectorTab;
    for tab in [InspectorTab::Own, InspectorTab::Box, InspectorTab::Animation] {
        let mut editing = crate::editor::EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 });
        if let Some(draft) = editing.as_mut() {
            draft.select_only(draft.slide.objects.first().map(|object| object.id));
        }
        let mut state = HomeState { editing, ..HomeState::default() };
        state.inspector.tab = tab;
        case(&format!("Edit, a box picked, {tab:?}"), home(&show, &mut state));
    }
    // Edit: a rounded rectangle picked, with its Shape tab's rows (Corners among them).
    let mut editing = crate::editor::EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 });
    if let Some(draft) = editing.as_mut() {
        draft.add_shape(sp_model::Shape::RoundedRect);
    }
    let mut state = HomeState { editing, ..HomeState::default() };
    state.inspector.tab = InspectorTab::Own;
    case("Edit, a rounded rectangle picked", home(&show, &mut state));
    // Edit: a box that shows a timer, with its Format row and Auto-start's switch.
    let mut editing = crate::editor::EditDraft::of(&show, SlideRef { presentation: 0, slide: 0 });
    let timer = crate::timers::Timer::new("Countdown".to_owned());
    if let Some(draft) = editing.as_mut() {
        draft.select_only(draft.slide.objects.first().map(|object| object.id));
        if let Some(object) = draft.selected_object_mut() {
            object.link =
                Some(sp_model::TextLink::Timer { id: Some(timer.id), format: sp_model::TimerFormat::Automatic });
        }
    }
    let mut state = HomeState { editing, timers: vec![timer], ..HomeState::default() };
    state.inspector.tab = InspectorTab::Own;
    case("Edit, a box that shows a timer", home(&show, &mut state));
    // Edit › Themes.
    let mut state = HomeState {
        theme_edit: Some(crate::home::ThemeEdit::of(0, sp_model::Theme::builtin())),
        ..HomeState::default()
    };
    case("Edit, Themes", home(&show, &mut state));
    // Edit › Stage and Edit › Props.
    let mut state = HomeState { stage_editor_open: true, ..HomeState::default() };
    case("Edit, Stage", home(&show, &mut state));
    let mut state = HomeState { props_editor_open: true, ..HomeState::default() };
    case("Edit, Props", home(&show, &mut state));
    // The Install NDI window, at its first step.
    let mut state = HomeState::default();
    state.ndi_download.open(crate::ndi_download::Place::Home);
    case("The Install NDI window", home(&show, &mut state));
    // The list of every key.
    let mut state = HomeState { key_sheet: true, ..HomeState::default() };
    case("The list of keys", home(&show, &mut state));
    // Each step of the first-time setup.
    use crate::setup::Step;
    for step in [Step::Welcome, Step::Languages, Step::Songs, Step::Bibles, Step::Screens, Step::Ready] {
        let mut setup = crate::setup::Setup::new();
        setup.step = step;
        let mut state = HomeState { setup: Some(setup), ..HomeState::default() };
        case(&format!("Setup, {step:?}"), home(&show, &mut state));
    }
    // Every page of Settings.
    let panes = [
        Pane::Screens,
        Pane::PhoneScreens,
        Pane::Sound,
        Pane::Slides,
        Pane::Groups,
        Pane::Language,
        Pane::Integrations,
        Pane::AiAssistants,
        Pane::PhoneRemote,
        Pane::Keys,
        Pane::CommandLine,
        Pane::SongFiles,
        Pane::About,
    ];
    for pane in panes {
        let mut state = HomeState::default();
        case(&format!("Settings, {pane:?}"), settings(&show, &mut state, pane));
    }
    // Phone remote while it is on: the code to scan, the address and the switch.
    let mut state = HomeState::default();
    state.remote.on = true;
    state.remote.has_password = true;
    state.remote.address = Some("https://church-mac.local:4316".to_owned());
    state.remote.door = crate::remote::PhoneDoor::Open("https://192.168.1.20:4316".to_owned());
    case("Settings, PhoneRemote, on", settings(&show, &mut state, Pane::PhoneRemote));
    // Song files: what was found, then its songs to choose from.
    let mut state = HomeState::default();
    state.find_songs.phase = crate::find_songs::Phase::Found;
    state.find_songs.add(crate::home::settings::find_card::tests::library());
    case("Settings, Songs found", settings(&show, &mut state, Pane::SongFiles));
    state.find_songs.choosing = Some(crate::find_songs::Choosing::of(0));
    case("Settings, Choose Songs", settings(&show, &mut state, Pane::SongFiles));
    let mut state = HomeState::default();
    state.find_songs.phase = crate::find_songs::Phase::Found;
    state.find_songs.add(crate::home::settings::find_card::tests::library_with_playlists());
    case("Settings, Playlists found", settings(&show, &mut state, Pane::SongFiles));
    state.find_songs.choosing = Some(crate::find_songs::Choosing::lists_of(0));
    case("Settings, Choose Playlists", settings(&show, &mut state, Pane::SongFiles));
    let mut state = HomeState::default();
    state.canva.open = true;
    state.canva.status = crate::canva::Status::NotConnected;
    state.canva.sign_in_denied = true;
    case("Settings, Canva Sync sign-in read turned down", settings(&show, &mut state, Pane::Integrations));
    // Settings' window for a report or a request: the form, and See What's Sent in its place.
    let mut state = HomeState::default();
    state.report_request.open(None);
    case("Settings, Report a Problem or Ask for Something", settings(&show, &mut state, Pane::About));
    // The safety copies, and the questions before one is put back or a version is gone back to.
    let mut state = HomeState::default();
    state.safety.open_list();
    case("Settings, Safety copies", settings(&show, &mut state, Pane::About));
    state.safety.open_put_back();
    case("Settings, Put this copy back?", settings(&show, &mut state, Pane::About));
    state.safety.open_go_back();
    case("Settings, Go back to the last version?", settings(&show, &mut state, Pane::About));
    let mut state = HomeState::default();
    state.report_request.demo("see");
    case("Settings, Report a Problem, See What's Sent", settings(&show, &mut state, Pane::About));
    // The New Presentation window, at each of its starts (with words, so a song's details show).
    for (start, theme) in [
        (NewStart::Words, None),
        (NewStart::Blank, Some(crate::theme_store::BLANK_THEME_ID)),
        (NewStart::Blank, None),
        (NewStart::Files, None),
    ] {
        let asked = crate::home::NewSong {
            title: "New Song".to_owned(),
            words: "Words\n".to_owned(),
            start,
            theme,
            ..crate::home::NewSong::default()
        };
        let mut state = HomeState {
            template_names: vec![crate::template_names(&sp_model::Theme::builtin())],
            new_song_sheet: Some(asked),
            ..HomeState::default()
        };
        case(&format!("New Song, {start:?}, theme {theme:?}"), home(&show, &mut state));
    }
    // The Song Report window: on This month, and on Custom range with its date fields, with
    // dates it can use and with dates it can't (Save CSV… greyed).
    for (name, sheet) in [
        ("This month", crate::home::SongReportSheet::default()),
        ("Custom range", crate::home::SongReportSheet::custom("2026-11-01", "2026-11-30")),
        ("dates out of order", crate::home::SongReportSheet::custom("2026-11-30", "2026-11-01")),
    ] {
        let mut state = HomeState { song_report_sheet: Some(sheet), ..HomeState::default() };
        case(&format!("Song Report, {name}"), home(&show, &mut state));
    }
    // The window of "Ready for the service?", in each of its states.
    for word in ["good", "good-but", "few", "many", "changed", "checking", "stopped"] {
        let mut state = HomeState { ready_sheet: crate::home::ReadySheet::made_up(word), ..HomeState::default() };
        case(&format!("Ready for the service, {word}"), home(&show, &mut state));
    }
    // The Screens window.
    let mut state = HomeState::default();
    case("Screens window", screens(&mut state));
    // Settings › Screens and the Screens window with screens set up: an audience screen in a
    // window, a stage screen, and an audience screen switched off; each picked in turn.
    let three = || {
        use crate::screens::{Output, Screen};
        let mut off = Screen::new("Lobby".to_owned(), Output::Window);
        off.on = false;
        vec![Screen::new("Room".to_owned(), Output::Window), Screen::stage("Band".to_owned(), Output::Window), off]
    };
    let mut state = HomeState { screens: three(), ..HomeState::default() };
    case("Settings, Screens with three screens", settings(&show, &mut state, Pane::Screens));
    for picked in 0..3 {
        let mut state = HomeState { screens: three(), screen_selected: picked, ..HomeState::default() };
        case(&format!("Screens window, screen {picked} of three picked"), screens(&mut state));
    }
    cases
}

#[test]
fn every_control_has_a_hint() {
    let cases = cases();
    let count = |name: &str| {
        cases.iter().find(|(case, _)| case == name).map(|(_, drawn)| drawn.controls).unwrap_or_else(|| panic!("{name}"))
    };
    for (name, drawn) in &cases {
        eprintln!("{name}: {} controls", drawn.controls);
    }
    // The states filled in reach the controls that only show with something there.
    let mut more = vec![
        ("Settings, Screens".to_owned(), "Settings, Screens with three screens".to_owned()),
        // An audience screen picked (a stage screen has fewer settings here).
        ("Screens window".to_owned(), "Screens window, screen 0 of three picked".to_owned()),
    ];
    more.extend((0..7).map(|tab| {
        (format!("Show view, tool tab {tab}"), format!("Show view, tool tab {tab}, one of each, folded out"))
    }));
    for (empty, filled) in more {
        assert!(count(&filled) > count(&empty), "{filled}: {} controls, {empty}: {}", count(&filled), count(&empty));
    }
    let report: Vec<String> = cases
        .iter()
        .filter(|(_, drawn)| !drawn.silent.is_empty())
        .map(|(name, drawn)| format!("{name}: {} without a hint\n{}", drawn.silent.len(), list(&drawn.silent)))
        .collect();
    let total: usize = cases.iter().map(|(_, drawn)| drawn.silent.len()).sum();
    assert!(report.is_empty(), "{total} controls say nothing (quick_help::Hint):\n{}", report.join("\n"));
}
