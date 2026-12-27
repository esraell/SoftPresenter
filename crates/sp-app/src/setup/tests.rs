//! The setup's checks: each step's flow, the languages choosing what is recommended, reports
//! starting off in the EU, the EEA and the UK, every step fitting a window of 1100 by 700 with
//! nothing to scroll (as invariants of the layout, never one system's text widths), and an
//! existing user's settings left alone.

use egui::Rect;
use sp_engine::Show;

use super::screens::{
    OneDisplayChoice, audience_displays, one_display_choice, one_display_words, several_displays_words,
};
use super::*;
use crate::displays::DisplayInfo;
use crate::i18n::{Language, tf, with_language};
use crate::ndi_download::testing::{click, drawn};
use crate::reports::Standing;
use crate::screens::Output;

const SYSTEMS: [System; 3] = [System::Mac, System::Windows, System::Linux];
const EVERY_LANGUAGE: [Language; 5] =
    [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German];

/// How reports stand where they start on (`on`), or off (the EU, the EEA, the UK).
fn standing(on: bool) -> Standing {
    Standing { enabled: on, starts_on: on, may_send: false, ..Standing::default() }
}

/// A computer of `system`, in a pre-release, with reports as they start outside Europe, no
/// song catalog, and Bibles to download.
fn env(system: System) -> Env {
    Env {
        system,
        reports: Some(standing(true)),
        catalog: false,
        bibles_download: true,
        version: "0.9.0-dev.30".to_owned(),
        computer_languages: Vec::new(),
    }
}

/// A window's state with three displays and the setup open, as a first start has it.
fn home(name: &str) -> HomeState {
    let display = |index: usize, name: &str, main: bool| DisplayInfo {
        index,
        name: name.into(),
        x: 1920 * index as i32,
        w: 1920,
        h: 1080,
        main,
        ..Default::default()
    };
    let data = crate::test_folder::folder().join(format!("softpresenter-setup-five-{name}-{}", std::process::id()));
    HomeState {
        ndi_download: crate::ndi_download::NdiDownload::in_folder(data),
        displays: vec![display(0, "Built-in", true), display(1, "Projector", false), display(2, "Stage TV", false)],
        ndi_available: false,
        setup: Some(Setup::new()),
        ..HomeState::default()
    }
}

/// Draws the setup twice in a window of 1100 by 700 (the second drawing has the sizes the
/// first worked out) and gives every text drawn, and where.
fn draw(ctx: &egui::Context, state: &mut HomeState, env: &Env) -> Vec<(String, Rect)> {
    let show = Show::new(Vec::new());
    let mut body = |ui: &mut egui::Ui| {
        let mut commands = Vec::new();
        setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
    };
    drawn(ctx, Vec::new(), &mut body);
    drawn(ctx, Vec::new(), &mut body)
}

/// Clicks the key or the words that say exactly `words`.
fn press(ctx: &egui::Context, state: &mut HomeState, env: &Env, words: &str) -> bool {
    let show = Show::new(Vec::new());
    click(ctx, words, &mut |ui| {
        let mut commands = Vec::new();
        setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
    })
}

/// Clicks at a place in the window.
fn press_at(ctx: &egui::Context, state: &mut HomeState, env: &Env, at: egui::Pos2) {
    let show = Show::new(Vec::new());
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]] {
        drawn(ctx, events, &mut |ui| {
            let mut commands = Vec::new();
            setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
        });
    }
}

fn said(words: &[(String, Rect)], wanted: &str) -> bool {
    words.iter().any(|(text, _)| text.contains(wanted))
}

fn place(words: &[(String, Rect)], wanted: &str) -> Rect {
    words
        .iter()
        .find(|(text, _)| text.contains(wanted))
        .map(|(_, place)| *place)
        .unwrap_or_else(|| panic!("{wanted:?} isn't drawn: {words:?}"))
}

fn step_of(state: &HomeState) -> Step {
    state.setup.as_ref().map(|setup| setup.step).expect("the setup is open")
}

/// The setup's card, as the window last placed it.
fn card(ctx: &egui::Context) -> Rect {
    ctx.memory(|memory| memory.area_rect(egui::Id::unique("setup"))).expect("the setup is drawn")
}

#[test]
fn five_steps_follow_the_welcome_on_every_system() {
    with_language(Language::English, || {
        let names: Vec<&str> = STEPS.iter().map(|step| step.name()).collect();
        assert_eq!(names, ["Welcome", "Languages", "Songs", "Bibles", "Screens", "Ready"]);
    });
    // A testing aid opens it at a step by name, or by its number along the top.
    for (name, step) in [
        ("languages", Step::Languages),
        ("Songs", Step::Songs),
        ("bibles", Step::Bibles),
        ("screens", Step::Screens),
        ("ready", Step::Ready),
        ("3", Step::Bibles),
        ("1", Step::Languages),
        ("anything else", Step::Welcome),
        // The steps there were before open where their part went.
        ("free-songs", Step::Songs),
        ("permissions", Step::Ready),
        ("reports", Step::Ready),
        ("reports-open", Step::Ready),
        ("done", Step::Ready),
    ] {
        assert_eq!(Setup::opened_at(name).step, step, "{name}");
    }
    assert_eq!(Setup::opened_at("permissions").fold, Some(Fold::Asks));
    assert_eq!(Setup::opened_at("reports-open").fold, Some(Fold::Reports));
    assert_eq!(Setup::opened_at("ready-reports").fold, Some(Fold::Reports));
    assert_eq!(Setup::opened_at("ready").fold, None);
}

#[test]
fn the_welcome_says_a_pre_release_is_one_and_a_release_says_nothing() {
    with_language(Language::English, || {
        let (heading, words) = pre_release_note("0.9.0-dev.16").expect("a pre-release says so");
        assert_eq!(heading, "This is a pre-release (0.9.0-dev.16)");
        assert_eq!(
            words,
            "Things may still change: the core of how SoftPresenter works and looks will stay, and bugs will be fixed in the versions that come next. Check for updates (Settings \u{203a} About) tells you when one is out."
        );
        assert!(!heading.contains('!') && !words.contains('!'), "calm, not alarming");
        // The welcome draws the card in a pre-release, and nothing of it in a release.
        let ctx = egui::Context::default();
        let mut state = home("prerelease");
        let words = draw(&ctx, &mut state, &env(System::Mac));
        assert!(said(&words, "Welcome to SoftPresenter") && said(&words, "This is a pre-release (0.9.0-dev.30)"));
        assert!(said(&words, "Language of SoftPresenter") && said(&words, "your languages, your songs, your Bibles"));
        let ctx = egui::Context::default();
        let mut state = home("release");
        let release = Env { version: "1.0.0".to_owned(), ..env(System::Mac) };
        assert!(!said(&draw(&ctx, &mut state, &release), "pre-release"));
    });
    for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
        let said = with_language(language, || pre_release_note("1.0.0-beta.1"));
        let (heading, words) = said.expect("a pre-release says so in every language");
        assert!(heading.contains("1.0.0-beta.1"), "{language:?}: {heading}");
        assert!(!words.contains("Things may"), "{language:?} has its own words: {words}");
    }
    assert_eq!(pre_release_note("0.9.0"), None);
    assert_eq!(pre_release_note("1.0.0"), None);
}

#[test]
fn a_first_start_goes_through_the_five_steps_to_the_end() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("flow");
        let words = draw(&ctx, &mut state, &env);
        // The welcome: no steps along the top, Skip Setup and Get Started.
        assert!(said(&words, "Skip Setup") && said(&words, "Get Started") && !said(&words, "Languages"), "{words:?}");
        assert!(press(&ctx, &mut state, &env, "Get Started"));
        assert_eq!(step_of(&state), Step::Languages);
        let words = draw(&ctx, &mut state, &env);
        for wanted in [
            "Which languages does your church show?",
            "English",
            "Espa\u{f1}ol",
            "Русский",
            "Українська",
            "On top",
            "Below",
            "None (one language)",
        ] {
            assert!(said(&words, wanted), "Languages lacks {wanted:?}: {words:?}");
        }
        // Nothing is kept until the step is passed.
        assert!(state.church_languages.is_empty());
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(step_of(&state), Step::Songs);
        assert_eq!(state.church_languages, ["en"]);
        let words = draw(&ctx, &mut state, &env);
        for wanted in [
            "Bring your songs in",
            "Already on this computer",
            "It looks in",
            "Look on This Computer",
            "Choose Song Files\u{2026}",
            "Free songbooks",
            "Recommended",
            "macOS may ask",
        ] {
            assert!(said(&words, wanted), "Songs lacks {wanted:?}: {words:?}");
        }
        // Look on This Computer asks for the search Settings' Find songs makes.
        assert!(press(&ctx, &mut state, &env, "Look on This Computer"));
        assert_eq!(state.find_songs.asks, [crate::find_songs::Ask::Find]);
        state.find_songs.asks.clear();
        // Continue installs the songbook ticked: the first English one.
        assert!(state.free_songbooks.asks.is_empty());
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(step_of(&state), Step::Bibles);
        assert_eq!(state.free_songbooks.asks, [crate::free_songbooks::Ask::Install("christian-hymns")]);
        let words = draw(&ctx, &mut state, &env);
        // One language: one translation, no On top or Below.
        for wanted in [
            "Your Bible",
            "Choose the translation passages show.",
            "FOR YOUR LANGUAGES",
            "King James",
            "On this computer",
            "More Bibles",
        ] {
            assert!(said(&words, wanted), "Bibles lacks {wanted:?}: {words:?}");
        }
        assert!(!said(&words, "On top"), "{words:?}");
        let kjv = state.bible.shelf.position("kjv");
        assert_ne!(state.bible.rows[0].bible, kjv, "the Bible page starts with another on top");
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(step_of(&state), Step::Screens);
        // Continue gave the Bible page the choice: the King James alone.
        assert_eq!(state.bible.rows[0].bible, kjv);
        assert_eq!(state.bible.rows.get(1).and_then(|row| row.bible), None);
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, "Identify Screens") && said(&words, "Install NDI\u{2026}") && said(&words, "Projector"));
        assert!(press(&ctx, &mut state, &env, "Projector"));
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(step_of(&state), Step::Ready);
        let words = draw(&ctx, &mut state, &env);
        for wanted in [
            "Ready for Sunday",
            "LANGUAGES",
            "SONGS",
            "BIBLES",
            "SCREENS",
            "KEYS",
            "Standard keys",
            "REPORTS",
            "The congregation: Projector",
            "Anonymous: speeds and crashes.",
            "What macOS will ask",
            "What the reports send",
            "Click a slide to put it on screen",
            "Show a Test Slide",
            "Start Using SoftPresenter",
        ] {
            assert!(said(&words, wanted), "Ready lacks {wanted:?}: {words:?}");
        }
        assert!(!state.setup_done);
        assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"));
        assert!(state.setup.is_none() && state.setup_done);
    });
}

#[test]
fn skip_changes_nothing_but_the_bibles_and_ready_says_what_is_missing() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        let mut state = home("skip");
        for screen in &mut state.screens {
            screen.output = Output::Off;
        }
        assert!(press(&ctx, &mut state, &env, "Get Started"));
        for step in [Step::Languages, Step::Songs, Step::Bibles, Step::Screens] {
            assert_eq!(step_of(&state), step);
            assert!(press(&ctx, &mut state, &env, "Skip"), "{step:?} has Skip");
        }
        assert_eq!(step_of(&state), Step::Ready);
        assert!(state.church_languages.is_empty() && state.free_songbooks.asks.is_empty());
        assert!(state.find_songs.asks.is_empty() && state.bible.wanted.is_empty());
        // Skip on Bibles, on a first start, took the recommended Bible on this computer for
        // the languages the step started with (English): the King James alone, downloaded
        // from nowhere (skip_on_bibles_takes_the_recommended_on_this_computer_on_a_first_start_only).
        assert_eq!(state.bible.rows[0].bible, state.bible.shelf.position("kjv"));
        assert_eq!(state.bible.rows.get(1).and_then(|row| row.bible), None);
        let words = draw(&ctx, &mut state, &env);
        // No screen chosen is the one thing Ready warns about, with Choose; no songs says so.
        assert!(said(&words, "No screen chosen yet: slides won\u{2019}t show anywhere until one is."), "{words:?}");
        assert!(said(&words, "Choose") && said(&words, "None yet. Your own songs, or free songbooks"), "{words:?}");
        // Languages, skipped with none kept, has Choose too: the first goes there, and the one
        // on the Screens line to Screens.
        assert!(press(&ctx, &mut state, &env, "Choose"));
        assert_eq!(step_of(&state), Step::Languages);
        assert!(press(&ctx, &mut state, &env, "Ready"));
        let words = draw(&ctx, &mut state, &env);
        let line = place(&words, "No screen chosen yet").center().y;
        let choose = words
            .iter()
            .filter(|(text, _)| text == "Choose")
            .map(|(_, at)| at.center())
            .min_by(|a, b| (a.y - line).abs().total_cmp(&(b.y - line).abs()))
            .expect("the Screens line has Choose");
        press_at(&ctx, &mut state, &env, choose);
        assert_eq!(step_of(&state), Step::Screens);
        // Back goes back a step, and a step along the top that was reached can be clicked.
        assert!(press(&ctx, &mut state, &env, "Back"));
        assert_eq!(step_of(&state), Step::Bibles);
        assert!(press(&ctx, &mut state, &env, "Ready"));
        assert_eq!(step_of(&state), Step::Ready);
        // Skip Setup, from the welcome, closes it and says where it lives.
        let mut state = home("skip-setup");
        assert!(press(&ctx, &mut state, &env, "Skip Setup"));
        assert!(state.setup.is_none() && state.setup_done);
        assert!(state.notices.said_since(0).is_some_and(|said| said.contains("Set up SoftPresenter\u{2026}")));
    });
}

#[test]
fn the_languages_choose_what_is_recommended() {
    // The computer's languages start chosen, those the step offers; kept answers come back.
    let tags = |tags: &[&str]| tags.iter().map(|tag| (*tag).to_owned()).collect::<Vec<String>>();
    assert_eq!(languages::starting(&[], &[], &tags(&["ru-RU", "en-US", "fr-FR"])), ["ru", "en"]);
    // German is offered too: a German computer starts with German chosen.
    assert_eq!(languages::starting(&[], &[], &tags(&["ru-RU", "en-US", "de-DE"])), ["ru", "en", "de"]);
    assert_eq!(languages::starting(&[], &[], &tags(&["de-AT"])), ["de"]);
    assert_eq!(languages::starting(&[], &[], &tags(&["cs-CZ"])), ["en"]);
    assert_eq!(languages::starting(&[], &[], &[]), ["en"]);
    assert_eq!(languages::starting(&tags(&["uk", "ru"]), &tags(&["en"]), &tags(&["en-US"])), ["uk", "ru"]);
    // The song catalog: the church's languages, not the app's own.
    let church = tags(&["ru", "uk"]);
    assert_eq!(crate::songbooks::recommended_for(&church), ["ru", "uk"]);
    assert!(crate::songbooks::recommended_for(&[]).is_empty());
    // The free songbooks: the first of each of the church's languages.
    assert_eq!(crate::free_songbooks::church_languages_offered(&church), ["ru", "uk"]);
    // The Bibles: the first in each language, one on this computer before one to download.
    let shelf = crate::bible::Shelf::shipped();
    let all = bibles::every(&shelf, true);
    let name = |language: &str| bibles::recommended(&all, language).map(|bible| (bible.id.as_str(), bible.here));
    assert_eq!(name("en"), Some(("kjv", true)));
    assert_eq!(name("ru"), Some(("syn", true)));
    let (ukrainian, here) = name("uk").expect("a Ukrainian Bible is offered");
    assert!(!here || shelf.position(ukrainian).is_some());
    assert_eq!(name("xx"), None);
    // German: Luther 1912 to download, and Elberfelder 1905 the next German one offered.
    assert_eq!(name("de"), Some(("lut1912", false)));
    let german: Vec<&str> = all.iter().filter(|bible| bible.language == "de").map(|bible| bible.id.as_str()).collect();
    assert_eq!(german[..2], ["lut1912", "elb1905"]);
    // Without downloads, only what is here is listed.
    assert!(bibles::every(&shelf, false).iter().all(|bible| bible.here));
    let recommended: Vec<&str> = bibles::recommended_for(&all, &church).iter().map(|bible| bible.id.as_str()).collect();
    assert_eq!(recommended, ["syn", ukrainian]);
    // A first start puts the first language's on top and the second's below.
    let mut choice = bibles::Choice::default();
    choice.follow(&all, &church);
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("syn"), Some(ukrainian)));
    // A Bible chosen in the right language stays when the step is passed again.
    choice.put_on_top("syn");
    choice.follow(&all, &tags(&["ru", "en"]));
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("syn"), Some("kjv")));
    choice.put_below("web");
    choice.follow(&all, &tags(&["ru", "en"]));
    assert_eq!(choice.below.as_deref(), Some("web"), "another English one chosen stays");
    // One language leaves one translation.
    choice.follow(&all, &tags(&["en"]));
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("kjv"), None));
}

#[test]
fn on_top_and_below_swap_and_below_again_leaves_one() {
    let mut choice = bibles::Choice::default();
    choice.top = Some("syn".to_owned());
    choice.below = Some("kjv".to_owned());
    choice.put_on_top("kjv");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("kjv"), Some("syn")));
    choice.put_below("kjv");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("syn"), Some("kjv")));
    choice.put_on_top("web");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("web"), Some("kjv")));
    choice.put_below("kjv");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("web"), None));
    // The one on top can't go below with nothing to take its place.
    choice.put_below("web");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("web"), None));
    choice.only("bsb");
    assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("bsb"), None));
}

#[test]
fn a_russian_and_ukrainian_church_is_recommended_its_songbooks_and_bibles() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("ru-uk");
        // The app is in English; the church shows Russian on top and Ukrainian below.
        state.setup = Some(Setup::opened_at("languages"));
        draw(&ctx, &mut state, &env);
        state.setup.as_mut().unwrap().languages = vec!["ru".to_owned(), "uk".to_owned()];
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, "How a song will look.") && said(&words, "Слова песни") && said(&words, "Слова пісні"));
        assert!(place(&words, "Слова песни").center().y < place(&words, "Слова пісні").center().y, "Russian is on top");
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(state.church_languages, ["ru", "uk"]);
        assert_eq!(crate::songbooks::church_languages(), ["ru", "uk"]);
        crate::songbooks::set_church_languages(&[]);
        // Songs: the first Russian and the first Ukrainian songbook are ticked and say
        // Recommended, and no English one is.
        let words = draw(&ctx, &mut state, &env);
        let setup = state.setup.as_ref().unwrap();
        assert_eq!(setup.shared.ticked, ["pv3300", "evangelski-pisni"]);
        let recommended: Vec<&String> =
            words.iter().map(|(text, _)| text).filter(|text| text.contains("Recommended")).collect();
        assert_eq!(recommended.len(), 2, "{recommended:?}");
        assert!(
            recommended.iter().all(|line| line.contains("Русский") || line.contains("Українська")),
            "{recommended:?}"
        );
        // The list starts with the church's languages, Russian first.
        let first = |name: &str| place(&words, name).min.y;
        assert!(first("Песнь Возрождения 3300") < first("Євангельські Пісні"));
        // The others wait under them, in the part that opens.
        assert!(first("Євангельські Пісні") < first("Other languages"));
        assert!(!said(&words, "Christian Hymns"), "{words:?}");
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(
            state.free_songbooks.asks,
            [crate::free_songbooks::Ask::Install("pv3300"), crate::free_songbooks::Ask::Install("evangelski-pisni")]
        );
        // Bibles: the Synodal on top, a Ukrainian one below, which downloads with Continue.
        let words = draw(&ctx, &mut state, &env);
        for wanted in [
            "Your Bibles",
            "On top",
            "Below",
            "Русский \u{b7} On this computer",
            "Українська \u{b7} Downloads with Continue",
            "Recommended",
        ] {
            assert!(said(&words, wanted), "Bibles lacks {wanted:?}: {words:?}");
        }
        let choice = &state.setup.as_ref().unwrap().bibles;
        assert_eq!(choice.top.as_deref(), Some("syn"));
        let ukrainian = choice.below.clone().expect("a Ukrainian Bible is chosen below");
        assert!(state.bible.shelf.position(&ukrainian).is_none(), "it is still to download");
    });
}

#[test]
fn bibles_reach_the_bible_page_only_with_continue_and_one_to_download_when_it_is_here() {
    let mut state = home("bibles");
    let mut setup = Setup::new();
    setup.bibles.top = Some("kjv".to_owned());
    setup.bibles.below = Some("no-such-bible".to_owned());
    let rows = state.bible.rows.clone();
    // Where Bibles can't be downloaded, one that isn't here is left out; the top goes on.
    let nowhere = Env { bibles_download: false, ..env(System::Linux) };
    bibles::passed(&mut setup, &mut state, &nowhere, &egui::Context::default());
    assert_eq!(state.bible.rows[0].bible, state.bible.shelf.position("kjv"));
    assert_eq!(state.bible.rows[1], rows[1], "the row below keeps what it had");
    assert!(state.bible.wanted.is_empty());
    // One the setup waits for takes its row once it is on the shelf.
    let web = state.bible.shelf.position("web").unwrap();
    state.bible.wanted = vec![("web".to_owned(), 1)];
    place_downloaded(&mut state.bible);
    assert_eq!(state.bible.rows[1].bible, Some(web));
    assert!(state.bible.wanted.is_empty());
    // One whose download ended without it is waited for no longer, and the row stays.
    state.bible.wanted = vec![("never-came".to_owned(), 0)];
    assert_eq!(place_downloaded(&mut state.bible), ["never-came"]);
    assert!(state.bible.wanted.is_empty());
    state.bible.wanted_failed.clear();
    assert_eq!(state.bible.rows[0].bible, state.bible.shelf.position("kjv"));
    // Ready names the Bibles as they stand, top first.
    assert_eq!(bibles::names(&state).len(), 2);
}

#[test]
fn reports_start_off_in_the_eu_the_eea_and_the_uk() {
    use crate::reports::region::starts_on;
    for country in ["DE", "FR", "NO", "IS", "LI", "GB", "PL"] {
        assert!(!starts_on(Some(country)), "{country}");
    }
    for country in ["US", "CA", "UA", "BR"] {
        assert!(starts_on(Some(country)), "{country}");
    }
    with_language(Language::English, || {
        // The line follows the region, never the switch; the mark follows the switch.
        let off = ready::reports_line(&standing(false));
        assert_eq!(off.mark, ready::Mark::Dash);
        assert_eq!(
            off.words,
            "Off until turned on; they help us fix problems. Never your songs, Bible text, file names or anything about you."
        );
        let on = ready::reports_line(&standing(true));
        assert_eq!(on.mark, ready::Mark::Tick);
        assert_eq!(
            on.words,
            "Anonymous: speeds and crashes. Never your songs, Bible text, file names or anything about you."
        );
        let turned_on = Standing { enabled: true, ..standing(false) };
        assert_eq!(ready::reports_line(&turned_on).words, off.words);
        assert_eq!(ready::reports_line(&turned_on).mark, ready::Mark::Tick);
        // Drawn: a computer in Germany sees them off, with the line for there; the switch acts
        // at once and moves nothing.
        let ctx = egui::Context::default();
        let german = Env { reports: Some(standing(starts_on(Some("DE")))), ..env(System::Windows) };
        let mut state = home("reports-eu");
        state.setup = Some(Setup::opened_at("ready"));
        let words = draw(&ctx, &mut state, &german);
        assert!(said(&words, "Off until turned on; they help us fix problems.") && !said(&words, "Anonymous: speeds"));
        let line = place(&words, "Off until turned on");
        let key = words.iter().find(|(text, _)| text == "Off").map(|(_, place)| *place).expect("the switch says Off");
        assert!(!words.iter().any(|(text, _)| text == "On"));
        assert!(press(&ctx, &mut state, &german, "Off"));
        assert!(state.setup.as_ref().unwrap().reports.as_ref().unwrap().enabled, "the switch acts at once");
        // The reporter says how it stands at the next drawing.
        let now_on = Env { reports: Some(Standing { enabled: true, ..standing(false) }), ..german.clone() };
        let words = draw(&ctx, &mut state, &now_on);
        assert!(words.iter().any(|(text, _)| text == "On"), "{words:?}");
        assert_eq!(place(&words, "Off until turned on"), line, "the line keeps its words and its place");
        let on_key = words.iter().find(|(text, _)| text == "On").map(|(_, place)| *place).unwrap();
        // The key is one size whichever word it says: the two words share a middle.
        assert!((on_key.center().x - key.center().x).abs() < 2.0 && (on_key.center().y - key.center().y).abs() < 2.0);
        // Elsewhere they are on, and say so.
        let mut state = home("reports-us");
        state.setup = Some(Setup::opened_at("ready"));
        let words = draw(&ctx, &mut state, &env(System::Mac));
        assert!(said(&words, "Anonymous: speeds and crashes.") && words.iter().any(|(text, _)| text == "On"));
        // A build without the reports has no line and no fold for them.
        let none = Env { reports: None, ..env(System::Mac) };
        let mut state = home("reports-none");
        state.setup = Some(Setup::opened_at("ready"));
        let words = draw(&ctx, &mut state, &none);
        assert!(
            !said(&words, "REPORTS") && !said(&words, "What the reports send") && said(&words, "What macOS will ask")
        );
    });
}

#[test]
fn ready_folds_what_the_system_asks_one_open_at_a_time() {
    with_language(Language::English, || {
        let titles = |system, reports| {
            ready::fold_titles(system, reports).into_iter().map(|(_, title)| title).collect::<Vec<_>>()
        };
        assert_eq!(titles(System::Mac, true), ["What macOS will ask", "What the reports send"]);
        assert_eq!(titles(System::Windows, true), ["What Windows will ask", "What the reports send"]);
        // Nothing asks on Linux.
        assert_eq!(titles(System::Linux, true), ["What the reports send"]);
        assert!(titles(System::Linux, false).is_empty());
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("folds");
        state.setup = Some(Setup::opened_at("ready"));
        let closed = draw(&ctx, &mut state, &env);
        assert!(!said(&closed, "Local Network") && !said(&closed, "The next report, as it stands now"));
        assert!(press(&ctx, &mut state, &env, "What macOS will ask"));
        let open = draw(&ctx, &mut state, &env);
        for wanted in [
            "macOS asks before an app does some things",
            "Local Network",
            "Files in your Documents folder",
            "Controlling the app that opens a presentation",
            "SoftPresenter never asks for your password",
        ] {
            assert!(said(&open, wanted), "{wanted:?}: {open:?}");
        }
        // The fold's key keeps its place and size, open or closed.
        assert_eq!(place(&open, "What macOS will ask").size(), place(&closed, "What macOS will ask").size());
        // Opening the other closes this one (once the opened fold has come into view).
        for _ in 0..40 {
            draw(&ctx, &mut state, &env);
        }
        assert!(press(&ctx, &mut state, &env, "What the reports send"));
        for _ in 0..40 {
            draw(&ctx, &mut state, &env);
        }
        let other = draw(&ctx, &mut state, &env);
        assert!(!said(&other, "Local Network") && said(&other, "The next report, as it stands now"), "{other:?}");
        assert!(said(&other, "Read the privacy page") && said(&other, "This is a test copy"));
        // Windows hears only of its firewall.
        let windows = Env { system: System::Windows, ..env.clone() };
        let mut state = home("folds-windows");
        state.setup = Some(Setup::opened_at("permissions"));
        let words = draw(&ctx, &mut state, &windows);
        for wanted in ["What Windows will ask", "Windows Defender Firewall", "private networks", "Remote Control"] {
            assert!(said(&words, wanted), "{wanted:?}: {words:?}");
        }
        assert!(!said(&words, "macOS"));
    });
}

/// Every word the setup draws on `system`, step by step, in English.
fn all_words(system: System) -> String {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(system);
        let mut out = Vec::new();
        for step in ["welcome", "languages", "songs", "bibles", "screens", "ready", "permissions", "reports-open"] {
            let mut state = home("words");
            state.setup = Some(Setup::opened_at(step));
            out.extend(draw(&ctx, &mut state, &env).into_iter().map(|(text, _)| text));
        }
        out.join("\n")
    })
}

#[test]
fn off_a_mac_the_setup_never_speaks_of_one() {
    for system in [System::Windows, System::Linux] {
        let words = all_words(system);
        for mac in ["Mac", "macOS", "Finder", "System Settings", "\u{2318}", "Command-", "menu bar", "File menu"] {
            // The displays' sample names aside, nothing names a Mac.
            assert!(!words.replace("Built-in", "").contains(mac), "{system:?} says {mac:?}:\n{words}");
        }
    }
    let mac = all_words(System::Mac);
    for said in ["macOS may ask whether SoftPresenter can look in each folder", "What macOS will ask", "Local Network"]
    {
        assert!(mac.contains(said), "a Mac doesn't hear {said:?}:\n{mac}");
    }
    let windows = all_words(System::Windows);
    assert!(windows.contains("What Windows will ask") && windows.contains("Windows Defender Firewall"));
    let linux = all_words(System::Linux);
    assert!(!linux.contains("will ask") && linux.contains("What the reports send"));
}

/// A source the search found, with `songs` new songs.
fn source(name: &str, songs: usize) -> crate::find_songs::Source {
    use crate::find_songs::{Kind, PlaceName, Read, Usual, Where};
    crate::find_songs::Source {
        name: name.to_owned(),
        kind: Kind::Songbook,
        from: None,
        place: Where { place: PlaceName::Usual(Usual::SoftProjector), parts: Vec::new() },
        path: std::path::PathBuf::from(name),
        read: Read::Nothing,
        songs,
        here: 0,
        by_name: 0,
        twice: 0,
        why: None,
        caution: None,
        said: Vec::new(),
        cloud: false,
        new: (0..songs as u64).map(|n| n + songs as u64 * 1000).collect(),
        listed: Vec::new(),
        playlists: Vec::new(),
        left: Vec::new(),
        libraries: crate::find_songs::Libraries::default(),
    }
}

#[test]
fn songs_found_are_ticked_and_come_in_with_bring_in_and_continue() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        let mut state = home("found");
        state.setup = Some(Setup::opened_at("songs"));
        let before = draw(&ctx, &mut state, &env);
        assert!(said(&before, "Continue") && !said(&before, "Bring In and Continue"));
        assert!(!said(&before, "macOS"), "only a Mac is told what macOS asks");
        // The search found two songbooks: both are ticked, and the key says what it does.
        state.find_songs.phase = crate::find_songs::Phase::Found;
        state.find_songs.add(source("Песнь Возрождения", 3301));
        state.find_songs.add(source("Hymns", 12));
        let found = draw(&ctx, &mut state, &env);
        for wanted in [
            "Песнь Возрождения",
            "Hymns",
            "from SoftProjector",
            "3,313 songs come in with Continue, each library under its own name.",
            "Bring In and Continue",
        ] {
            assert!(said(&found, wanted), "{wanted:?}: {found:?}");
        }
        // The card's own line goes once there are results.
        assert!(said(&before, "Song libraries, EasyWorship and SoftProjector songs, and song files"));
        assert!(!said(&found, "Song libraries, EasyWorship and SoftProjector songs, and song files"));
        // The key keeps its place and size whatever it says.
        let (was, now) = (place(&before, "Continue"), place(&found, "Bring In and Continue"));
        assert!((was.center().x - now.center().x).abs() < 2.0 && (was.center().y - now.center().y).abs() < 2.0);
        assert!(state.find_songs.asks.is_empty(), "nothing comes in until the key is pressed");
        assert!(press(&ctx, &mut state, &env, "Bring In and Continue"));
        assert_eq!(step_of(&state), Step::Bibles);
        assert_eq!(state.find_songs.asks, [crate::find_songs::Ask::Import]);
        // Unticked, nothing comes in and the key says Continue.
        let mut state = home("found-unticked");
        state.setup = Some(Setup::opened_at("songs"));
        state.find_songs.phase = crate::find_songs::Phase::Found;
        state.find_songs.add(source("Hymns", 12));
        state.find_songs.ticked[0] = false;
        let unticked = draw(&ctx, &mut state, &env);
        assert!(said(&unticked, "Tick what to bring in.") && !said(&unticked, "Bring In and Continue"));
        assert!(press(&ctx, &mut state, &env, "Skip"));
        assert!(state.find_songs.asks.is_empty() && state.free_songbooks.asks.is_empty());
        // What came in is said on Ready.
        state.find_songs.phase = crate::find_songs::Phase::Done;
        state.find_songs.brought = Some(crate::find_songs::Brought {
            came: 3313,
            from: vec![("Песнь Возрождения".to_owned(), 3301), ("Hymns".to_owned(), 12)],
            ..Default::default()
        });
        assert_eq!(ready::songs_line(&state).words, "3,313 songs from this computer, in 2 libraries");
        // A download that failed turns the line amber; Try Again is there only for a songbook
        // confirmed in this setup (try_again_asks_again_only_for_the_songbooks_confirmed).
        state.free_songbooks.problem = Some("Песнь Возрождения 3300 didn\u{2019}t download.".to_owned());
        assert_eq!(ready::songs_line(&state).mark, ready::Mark::Care);
        state.setup = Some(Setup::opened_at("ready"));
        assert!(said(&draw(&ctx, &mut state, &env), "didn\u{2019}t download."));
    });
}

#[test]
fn a_search_cut_short_says_so_in_every_language_in_the_smallest_window() {
    use crate::find_songs::{Ended, Phase, PlaceName};
    for language in Language::ALL {
        with_language(language, || {
            for ended in [Ended::Stopped, Ended::TooMany, Ended::TooLong, Ended::Failed] {
                let cut = ended.words().expect("words for a search cut short");
                let ctx = egui::Context::default();
                let env = env(System::Mac);
                let mut state = home("cut-short");
                state.setup = Some(Setup::opened_at("songs"));
                state.find_songs.phase = Phase::Found;
                state.find_songs.ended = ended;
                state.find_songs.looked = vec![PlaceName::Folder("Choir".to_owned())];
                // Nothing found until then: it doesn't say there are no songs.
                let none = draw(&ctx, &mut state, &env);
                assert!(said(&none, &cut), "{language:?}, {ended:?}: {none:?}");
                let there_are_none = tf(
                    "setup.songs.none_found",
                    "No song libraries or song files were found in {places}.",
                    &[("places", "Choir")],
                );
                assert!(!said(&none, &there_are_none), "{language:?}, {ended:?}: {none:?}");
                // A search that did look everywhere says it.
                state.find_songs.ended = Ended::Everywhere;
                let everywhere = draw(&ctx, &mut state, &env);
                assert!(said(&everywhere, &there_are_none), "{language:?}: {everywhere:?}");
                state.find_songs.ended = ended;
                // Something found: it is still on view under the words.
                state.find_songs.add(source("Hymns", 12));
                let found = drawn_smallest(&ctx, &mut state, &env);
                let whole = |wanted: &str| found.iter().any(|(text, _, whole)| text.contains(wanted) && *whole);
                assert!(whole(&cut) && whole("Hymns"), "{language:?}, {ended:?}: {found:?}");
            }
        });
    }
}

#[test]
fn what_opens_on_ready_comes_on_view_in_the_smallest_window() {
    for language in Language::ALL {
        with_language(language, || {
            for fold in [Fold::Asks, Fold::Reports] {
                let ctx = egui::Context::default();
                let env = env(System::Mac);
                let mut state = home("fold-smallest");
                state.setup = Some(Setup::opened_at("ready"));
                drawn_smallest(&ctx, &mut state, &env);
                // As a click on its key leaves it.
                let setup = state.setup.as_mut().expect("open");
                (setup.fold, setup.fold_opened) = (Some(fold), true);
                let titles: Vec<&str> =
                    ready::fold_titles(System::Mac, true).into_iter().map(|(_, title)| title).collect();
                // The list goes there over some frames.
                let mut drawn = Vec::new();
                for _ in 0..40 {
                    drawn = drawn_smallest(&ctx, &mut state, &env);
                }
                let at = |title: &str| drawn.iter().position(|(text, _, whole)| text == title && *whole);
                assert_eq!(titles.len(), 2);
                let last =
                    titles.iter().map(|title| at(title).unwrap_or_else(|| panic!("{language:?} {title}: {drawn:?}")));
                let last = last.max().expect("two keys");
                // At least the first two texts under the keys.
                assert!(
                    drawn[last + 1..].iter().take(2).all(|(_, _, whole)| *whole),
                    "{language:?}, {fold:?}: {drawn:?}"
                );
            }
        });
    }
}

/// The report is made on another thread, and on a slow computer comes after the list has gone to
/// it: what stands there meanwhile is as high, so nothing is pushed out of view.
#[test]
fn the_report_comes_without_moving_what_is_under_it() {
    let ctx = egui::Context::default();
    let env = env(System::Windows);
    let mut state = home("report-height");
    // Drawn once: the setup's fonts and looks are set.
    state.setup = Some(Setup::opened_at("ready"));
    drawn_smallest(&ctx, &mut state, &env);
    let height = |report: Option<&str>| {
        let mut height = 0.0;
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let report = report.map(str::to_owned);
                height = ui.scope(|ui| crate::reports::ui::setup_report(ui, report)).response.rect.height();
            });
            output.textures_delta.clear();
        }
        height
    };
    let (making, made) = (height(None), height(Some(&"\"v\": 1,\n".repeat(60))));
    assert!((making - made).abs() < 0.5, "{making} while it is made, {made} with it");
}

/// The middle of the key `key` on the line of Ready's list that says `line`.
fn key_on_line(words: &[(String, Rect)], line: &str, key: &str) -> egui::Pos2 {
    let y = place(words, line).center().y;
    words
        .iter()
        .filter(|(text, _)| text == key)
        .map(|(_, at)| at.center())
        .min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs()))
        .unwrap_or_else(|| panic!("no {key:?} beside {line:?}: {words:?}"))
}

#[test]
fn try_again_asks_again_only_for_the_songbooks_confirmed() {
    use crate::free_songbooks::Ask;
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        let failed = "Christian Hymns wasn\u{2019}t installed: the connection dropped part way.";
        // A first start whose Songs step was skipped: its recommended songbook was ticked but
        // never confirmed. A songbook's download failed all the same (asked for elsewhere).
        let mut state = home("retry-skipped");
        state.setup = Some(Setup::opened_at("songs"));
        draw(&ctx, &mut state, &env);
        assert_eq!(state.setup.as_ref().unwrap().shared.ticked, ["christian-hymns"]);
        assert!(press(&ctx, &mut state, &env, "Skip"));
        state.free_songbooks.problem = Some(failed.to_owned());
        state.setup.as_mut().unwrap().step = Step::Ready;
        let words = draw(&ctx, &mut state, &env);
        // Said in amber, with Change rather than Try Again: nothing the person asked for is
        // there to ask for again.
        assert_eq!(ready::songs_line(&state).mark, ready::Mark::Care);
        assert!(said(&words, failed) && !said(&words, "Try Again"), "{words:?}");
        press_at(&ctx, &mut state, &env, key_on_line(&words, failed, "Change"));
        assert_eq!(step_of(&state), Step::Songs);
        assert!(state.free_songbooks.asks.is_empty(), "nothing is installed unasked");
        // Confirmed with Continue, it is asked for. When its download fails, Try Again asks
        // for it again, and not for one ticked later and never confirmed.
        let mut state = home("retry-confirmed");
        state.setup = Some(Setup::opened_at("songs"));
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(state.free_songbooks.asks, [Ask::Install("christian-hymns")]);
        state.free_songbooks.asks.clear();
        state.free_songbooks.problem = Some(failed.to_owned());
        state.setup.as_mut().unwrap().step = Step::Songs;
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Worship Songs"));
        assert!(state.setup.as_ref().unwrap().shared.ticked.contains(&"worship-songs"));
        assert!(press(&ctx, &mut state, &env, "Skip"));
        state.setup.as_mut().unwrap().step = Step::Ready;
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, failed), "{words:?}");
        assert!(press(&ctx, &mut state, &env, "Try Again"));
        assert_eq!(state.free_songbooks.asks, [Ask::Install("christian-hymns")], "only the one confirmed");
        assert!(state.free_songbooks.problem.is_none(), "asking again takes back what went wrong");
        // Once it is on its way again, there is nothing to try again.
        state.free_songbooks.asks.clear();
        state.free_songbooks.known.busy.insert("christian-hymns", None);
        state.free_songbooks.problem = Some(failed.to_owned());
        assert!(!said(&draw(&ctx, &mut state, &env), "Try Again"));
    });
}

#[test]
fn songs_from_this_computer_that_did_not_all_come_in_are_said_on_ready() {
    use crate::find_songs::{Brought, Phase};
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        // Songs found on this computer came in, but not all: what did, then what went wrong, as
        // the notices said it (a first start's backdrop hides them), in amber.
        let mut state = home("import-wrong");
        state.find_songs.phase = Phase::Done;
        state.find_songs.brought = Some(Brought {
            came: 3313,
            from: vec![("Песнь Возрождения".to_owned(), 3301), ("Hymns".to_owned(), 12)],
            failed: true,
            ..Default::default()
        });
        state.find_songs.import_ended(true, None);
        let line = ready::songs_line(&state);
        assert_eq!(line.mark, ready::Mark::Care);
        assert_eq!(
            line.words,
            "3,313 songs from this computer, in 2 libraries. Something went wrong, so it stopped before every song had come in. Report or Request\u{2026} can send us what happened."
        );
        // On Ready its key is Change, back to Songs: nothing is brought in or downloaded unasked.
        state.setup = Some(Setup::opened_at("ready"));
        let words = draw(&ctx, &mut state, &env);
        let start = "3,313 songs from this computer, in 2 libraries. Something went wrong";
        assert!(said(&words, start) && !said(&words, "Try Again"), "{words:?}");
        press_at(&ctx, &mut state, &env, key_on_line(&words, start, "Change"));
        assert_eq!(step_of(&state), Step::Songs);
        assert!(state.find_songs.asks.is_empty() && state.free_songbooks.asks.is_empty());
        // A songbook confirmed on Songs and not here yet changes nothing of that: no songbook
        // failed, so the line still has Change, not Try Again.
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(state.free_songbooks.asks, [crate::free_songbooks::Ask::Install("christian-hymns")]);
        state.free_songbooks.asks.clear();
        assert!(state.free_songbooks.problem.is_none());
        state.setup.as_mut().unwrap().step = Step::Ready;
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, start) && !said(&words, "Try Again"), "{words:?}");
        // Bringing them in couldn't start: why, alone.
        let mut state = home("import-refused");
        state.find_songs.phase = Phase::Found;
        state.find_songs.add(source("Hymns", 12));
        state.find_songs.import_refused("Songs are being brought in already.");
        assert_eq!(ready::songs_line(&state).words, "Songs are being brought in already.");
        // And a songbook that didn't download as well: both, the songs from this computer first.
        state.free_songbooks.problem = Some("Christian Hymns wasn\u{2019}t installed: no connection.".to_owned());
        let line = ready::songs_line(&state);
        assert_eq!(
            (line.words.as_str(), line.mark),
            (
                "Songs are being brought in already. Christian Hymns wasn\u{2019}t installed: no connection.",
                ready::Mark::Care
            )
        );
    });
}

/// Draws the setup once more, after `draw` has given it its sizes, and gives each text drawn with
/// whether its lines were cut short and where it was drawn, and every filled rectangle (the cards).
fn cut_short(ctx: &egui::Context, state: &mut HomeState, env: &Env) -> (Vec<(String, bool, Rect)>, Vec<Rect>) {
    draw(ctx, state, env);
    let show = Show::new(Vec::new());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let mut commands = Vec::new();
        setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
    });
    output.textures_delta.clear();
    let mut found = Vec::new();
    let mut cards = Vec::new();
    for clipped in &output.shapes {
        match &clipped.shape {
            egui::Shape::Text(text) => {
                let at = text.galley.rect.translate(text.pos.to_vec2());
                found.push((text.galley.text().to_owned(), text.galley.elided, at));
            }
            egui::Shape::Rect(rect) if rect.fill.a() > 0 => cards.push(rect.rect),
            _ => {}
        }
    }
    (found, cards)
}

#[test]
fn an_import_that_stopped_part_way_is_said_whole_on_ready_in_every_language() {
    use crate::find_songs::{Brought, Phase};
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for system in SYSTEMS {
                for again in [false, true] {
                    let what = format!("{language:?} {system:?} again={again}");
                    let ctx = egui::Context::default();
                    let mut state = home("import-whole");
                    state.setup_done = again;
                    state.find_songs.phase = Phase::Done;
                    state.find_songs.brought = Some(Brought {
                        came: 4372,
                        from: (0..6).map(|n| (format!("Library {n}"), 700)).collect(),
                        failed: true,
                        ..Default::default()
                    });
                    state.find_songs.import_ended(true, None);
                    state.setup = Some(Setup::opened_at("ready"));
                    let line = ready::songs_line(&state).words;
                    assert!(line.ends_with(crate::find_songs::import_failed_words()), "{what}: {line}");
                    let (drawn, cards) = cut_short(&ctx, &mut state, &env(system));
                    let shown = drawn.iter().find(|(text, _, _)| *text == line);
                    let Some((_, cut, at)) = shown else { panic!("{what}: Ready doesn't show {line:?}: {drawn:?}") };
                    assert!(!cut, "{what}: Ready cuts {line:?} short");
                    // Its own card is the smallest one round its words' middle, and holds them
                    // whole, however many lines the system's fonts make of them.
                    let card = cards
                        .iter()
                        .filter(|card| card.contains(at.center()))
                        .min_by(|a, b| a.area().total_cmp(&b.area()))
                        .unwrap_or_else(|| panic!("{what}: no card round {line:?}"));
                    assert!(card.expand(0.5).contains_rect(*at), "{what}: {line:?} at {at:?} passes its card {card:?}");
                }
            }
        });
    }
}

/// The states Ready is checked in: how reports stand, a download that failed, songs brought
/// in from this computer, no screen chosen.
type ReadyCase = (&'static str, Option<Standing>, fn(&mut HomeState));

fn ready_cases() -> Vec<ReadyCase> {
    vec![
        ("reports on", Some(standing(true)), |_| {}),
        ("reports off", Some(standing(false)), |_| {}),
        ("no reports", None, |_| {}),
        ("a download failed", Some(standing(true)), |state| {
            state.free_songbooks.problem = Some(
                "Песнь Возрождения 3300 couldn\u{2019}t be downloaded: the connection dropped part way. Try again later."
                    .to_owned(),
            );
        }),
        ("songs brought in", Some(standing(false)), |state| {
            state.find_songs.phase = crate::find_songs::Phase::Done;
            state.find_songs.brought = Some(crate::find_songs::Brought {
                came: 4372,
                from: (0..6).map(|n| (format!("Library {n}"), 700)).collect(),
                ..Default::default()
            });
            state.free_songbooks.known.busy.insert("pv3300", Some(38));
        }),
        // The longest Keys line, with the reports' longer line under it.
        ("SoftProjector\u{2019}s keys and the end mark", Some(standing(false)), |state| {
            state.keys.set_style(crate::key_table::KeyStyle::SoftProjector);
            state.end_mark = true;
        }),
        // The longest Songs lines: songs from this computer that didn't all come in, and a
        // songbook that didn't download as well.
        ("an import went wrong", Some(standing(true)), |state| {
            state.find_songs.phase = crate::find_songs::Phase::Done;
            state.find_songs.brought = Some(crate::find_songs::Brought {
                came: 4372,
                from: (0..6).map(|n| (format!("Library {n}"), 700)).collect(),
                failed: true,
                ..Default::default()
            });
            let problems: Vec<String> =
                (1..=5).map(|n| format!("Песнь Возрождения {n}.sps: its latest changes may be missing")).collect();
            state.find_songs.import_ended(true, crate::find_songs::problems_words(&problems).as_deref());
        }),
        ("an import and a songbook went wrong", Some(standing(false)), |state| {
            state.find_songs.import_refused("Couldn\u{2019}t start looking: the system refused a thread.");
            state.free_songbooks.problem = Some(
                "Песнь Возрождения 3300 couldn\u{2019}t be downloaded: the connection dropped part way. Try again later."
                    .to_owned(),
            );
        }),
        // The tips (on a first start) naming a click with SoftProjector's Esc, and a double-click
        // with the Standard keys' Esc.
        ("One Click with SoftProjector\u{2019}s keys", Some(standing(false)), |state| {
            state.keys.set_style(crate::key_table::KeyStyle::SoftProjector);
            state.choose_slide_click(crate::key_table::SlideClick::One);
        }),
        ("a double-click with the Standard keys", Some(standing(true)), |state| {
            state.choose_slide_click(crate::key_table::SlideClick::Double);
        }),
        // Bibles skipped on a first start, the two longest names on this computer said as the
        // recommended ones.
        ("the recommended Bibles", Some(standing(true)), |state| {
            let mut names: Vec<(usize, usize)> = state
                .bible
                .shelf
                .bibles
                .iter()
                .enumerate()
                .map(|(at, bible)| (bible.name.chars().count(), at))
                .collect();
            names.sort();
            let longest: Vec<usize> = names.iter().rev().take(2).map(|(_, at)| *at).collect();
            state.bible.rows[0].bible = longest.first().copied();
            state.bible.rows[1].bible = longest.get(1).copied();
            let mut setup = Setup::opened_at("ready");
            setup.skipped.push(Step::Bibles);
            setup.bibles.recommended = Some(vec!["ru".to_owned(), "uk".to_owned()]);
            state.setup = Some(setup);
        }),
        ("a Bible failed to download", Some(standing(true)), |state| {
            let offered = crate::bible::OFFERED.iter().find(|bible| state.bible.shelf.position(bible.id).is_none());
            state.bible.wanted_failed = offered.map(|bible| (bible.id.to_owned(), 0)).into_iter().collect();
        }),
        ("no screen chosen", Some(standing(true)), |state| {
            for screen in &mut state.screens {
                screen.output = Output::Off;
            }
        }),
    ]
}

/// Checks one drawing of a step: the card is inside the window, the step's content is no
/// taller than its room (nothing to scroll), and no words run past the card's sides.
fn check_fit(ctx: &egui::Context, words: &[(String, Rect)], what: &str) {
    let whole = card(ctx);
    assert!(whole.min.y >= 0.0 && whole.max.y <= 700.0, "{what}: the card is {whole:?}");
    assert!(whole.min.x >= 0.0 && whole.max.x <= 1100.0, "{what}: the card is {whole:?}");
    let fit = fit(ctx);
    assert!(fit.room > 300.0, "{what}: {fit:?}");
    assert!(fit.content <= fit.room + 0.5, "{what}: the step is {} tall in a room of {}", fit.content, fit.room);
    for (text, at) in words {
        if whole.contains(at.center()) {
            assert!(
                at.min.x >= whole.min.x - 0.5 && at.max.x <= whole.max.x + 0.5,
                "{what}: {text:?} runs past the card ({at:?} in {whole:?})"
            );
        }
    }
}

#[test]
fn every_step_fits_a_window_of_1100_by_700_with_nothing_to_scroll() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for system in SYSTEMS {
                for again in [false, true] {
                    for church in [vec!["en"], vec!["ru", "uk"], vec!["en", "es", "ru", "uk", "de"]] {
                        for step in ["welcome", "languages", "songs", "bibles", "screens"] {
                            let ctx = egui::Context::default();
                            let mut state = home("fit");
                            state.setup_done = again;
                            state.church_languages = church.iter().map(|code| (*code).to_owned()).collect();
                            if again {
                                // Someone whose Bibles are the recommended ones: one chosen from
                                // More Bibles opens it, and an open fold may scroll.
                                let all = bibles::every(&state.bible.shelf, false);
                                let on_shelf = |at: usize| {
                                    church
                                        .get(at)
                                        .and_then(|language| bibles::recommended(&all, language))
                                        .and_then(|bible| state.bible.shelf.position(&bible.id))
                                };
                                let (top, below) = (on_shelf(0), on_shelf(1));
                                state.bible.rows[0].bible = top;
                                state.bible.rows[1].bible = below;
                            }
                            state.setup = Some(Setup::opened_at(step));
                            let what = format!("{language:?} {system:?} again={again} {church:?} {step}");
                            let words = draw(&ctx, &mut state, &env(system));
                            check_fit(&ctx, &words, &what);
                            if step == "songs" {
                                let card = songs::card_fit(&ctx);
                                assert!(card.content <= card.room + 0.5, "{what}: the songs card holds {card:?}");
                            }
                        }
                    }
                    // Ready, with both folds closed, in each of its states.
                    for (case, reports, prepare) in ready_cases() {
                        let ctx = egui::Context::default();
                        let mut state = home("fit-ready");
                        state.setup_done = again;
                        state.church_languages = vec!["ru".to_owned(), "uk".to_owned()];
                        prepare(&mut state);
                        if state.setup.is_none() {
                            state.setup = Some(Setup::opened_at("ready"));
                        }
                        let env = Env { reports, ..env(system) };
                        let words = draw(&ctx, &mut state, &env);
                        check_fit(&ctx, &words, &format!("{language:?} {system:?} again={again} Ready, {case}"));
                    }
                }
            }
            // The Songs step with a search's finds, and with the song catalog offered too.
            for catalog in [false, true] {
                let ctx = egui::Context::default();
                let mut state = home("fit-songs");
                state.find_songs.phase = crate::find_songs::Phase::Found;
                for n in 0..7 {
                    state.find_songs.add(source(&format!("Песнь Возрождения {n}"), 3301));
                }
                state.setup = Some(Setup::opened_at("songs"));
                let env = Env { catalog, ..env(System::Mac) };
                let words = draw(&ctx, &mut state, &env);
                check_fit(&ctx, &words, &format!("{language:?} Songs with finds, catalog={catalog}"));
                let card = songs::card_fit(&ctx);
                assert!(
                    card.content <= card.room + 0.5,
                    "{language:?} catalog={catalog}: the songs card holds {card:?}"
                );
            }
        });
    }
}

#[test]
fn the_foot_keys_keep_their_places_and_sizes_on_every_step() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            let ctx = egui::Context::default();
            let env = env(System::Mac);
            let mut cards = Vec::new();
            let mut ons = Vec::new();
            let mut backs = Vec::new();
            let mut skips = Vec::new();
            for step in STEPS {
                let mut state = home("foot");
                state.setup = Some(Setup::opened_at(&format!("{step:?}")));
                let words = draw(&ctx, &mut state, &env);
                cards.push(card(&ctx));
                let centre = |wanted: &str| words.iter().find(|(text, _)| text == wanted).map(|(_, at)| at.center());
                ons.push(
                    centre(on_words(step, false, false))
                        .unwrap_or_else(|| panic!("{language:?} {step:?} has no way on")),
                );
                if step != Step::Welcome {
                    let back = centre(t("setup.back", "Back"));
                    backs.push(back.unwrap_or_else(|| panic!("{language:?} {step:?} has no Back")));
                }
                let beside = match step {
                    Step::Welcome => skip_setup_words(),
                    Step::Ready => test_slide_words(),
                    _ => t("setup.skip_step", "Skip"),
                };
                skips.push(centre(beside).unwrap_or_else(|| panic!("{language:?} {step:?} has no {beside}")));
            }
            // Words in the middle of one key share a middle, to within what their letters' shapes differ by.
            let same = |a: egui::Pos2, b: egui::Pos2| (a.x - b.x).abs() < 2.0 && (a.y - b.y).abs() < 2.0;
            assert!(cards.windows(2).all(|pair| pair[0] == pair[1]), "{language:?}: the card changes size: {cards:?}");
            assert!(ons.windows(2).all(|pair| same(pair[0], pair[1])), "{language:?}: the way on moves: {ons:?}");
            assert!(skips.windows(2).all(|pair| same(pair[0], pair[1])), "{language:?}: Skip moves: {skips:?}");
            assert!(backs.windows(2).all(|pair| same(pair[0], pair[1])), "{language:?}: Back moves: {backs:?}");
            // Every wording of the way on fits its key, and every side key's fits its own.
            let whole = cards[0];
            assert!(ons[0].x < whole.max.x && ons[0].y < whole.max.y);
        });
    }
}

#[test]
fn what_yes_keeps_is_one_line_in_every_language_and_yes_and_no_stand_apart() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for system in SYSTEMS {
                for again in [false, true] {
                    let ctx = egui::Context::default();
                    let mut state = home("from-line");
                    state.setup_done = again;
                    let words = draw(&ctx, &mut state, &env(system));
                    let what = format!("{language:?} {system:?} again={again}");
                    let line = at_exactly(&words, from_softprojector_words(system));
                    assert!(line.height() < FROM_LINE * 1.5, "{what}: more than one line: {line:?}");
                    // Its middle is the step's.
                    let whole = card(&ctx);
                    assert!((line.center().x - whole.center().x).abs() < 2.0, "{what}: {line:?} in {whole:?}");
                }
            }
        });
    }
}

/// Where each text stands in a drawing, with where its own words end.
fn at_exactly(words: &[(String, Rect)], wanted: &str) -> Rect {
    let found = words.iter().find(|(text, _)| text == wanted).map(|(_, at)| *at);
    found.unwrap_or_else(|| panic!("{wanted:?} isn't drawn: {words:?}"))
}

#[test]
fn every_steps_title_and_the_line_under_it_start_at_one_height() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for displays in [1, 3] {
                let ctx = egui::Context::default();
                let env = env(System::Windows);
                let mut starts = Vec::new();
                for (step, title) in [
                    ("languages", t("setup.languages.title", "Which languages does your church show?")),
                    ("songs", t("setup.songs.title", "Bring your songs in")),
                    ("bibles", t("setup.bibles.title_one", "Your Bible")),
                    ("screens", t("setup.screens.title", "Which screen does the congregation see?")),
                    ("ready", t("setup.ready.title", "Ready for Sunday")),
                ] {
                    let mut state = home("title-height");
                    state.displays.truncate(displays);
                    state.church_languages = vec!["en".to_owned()];
                    state.setup = Some(Setup::opened_at(step));
                    let words = draw(&ctx, &mut state, &env);
                    let title = at_exactly(&words, title);
                    // The line is the first text under the title, at its left edge.
                    let line = words
                        .iter()
                        .map(|(_, at)| *at)
                        .filter(|at| at.min.y > title.center().y && (at.min.x - title.min.x).abs() < 4.0)
                        .map(|at| at.min.y)
                        .fold(f32::INFINITY, f32::min);
                    starts.push((step, title.min.y, line));
                }
                let first = starts[0];
                for (step, title, line) in &starts {
                    let same = (title - first.1).abs() < 1.0 && (line - first.2).abs() < 2.0;
                    assert!(same, "{language:?} {displays} displays: {step} starts elsewhere: {starts:?}");
                }
            }
        });
    }
}

#[test]
fn songs_shows_the_churchs_songbooks_and_keeps_the_others_in_a_closed_part() {
    use crate::free_songbooks::{OFFERED, church_languages_offered};
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for church in [vec!["ru"], vec!["es"], vec!["es", "uk"]] {
                let what = format!("{language:?} {church:?}");
                let ctx = egui::Context::default();
                let env = env(System::Mac);
                let mut state = home("other-languages");
                state.church_languages = church.iter().map(|code| (*code).to_owned()).collect();
                state.setup = Some(Setup::opened_at("songs"));
                let theirs = church_languages_offered(&state.church_languages);
                let (own, others): (Vec<&crate::free_songbooks::Offered>, Vec<_>) =
                    OFFERED.iter().partition(|book| theirs.contains(&book.language));
                let closed = draw(&ctx, &mut state, &env);
                for book in &own {
                    assert!(said(&closed, book.name), "{what}: {} is the church's", book.name);
                }
                for book in &others {
                    assert!(!closed.iter().any(|(text, _)| text == book.name), "{what}: {} is not", book.name);
                }
                // A language with none is said, in its own name.
                let none = tf(
                    "setup.songs.none_in",
                    "{languages}: no free songbook yet.",
                    &[("languages", &language_own_name("es"))],
                );
                assert_eq!(said(&closed, &none), church.contains(&"es"), "{what}: {none}");
                // The part opens to all of them, and closes again.
                let count = crate::i18n::count(others.len() as u64);
                let title = tf("setup.songs.other_languages", "Other languages {n}", &[("n", &count)]);
                assert!(press(&ctx, &mut state, &env, &title), "{what}: no {title}");
                assert!(said(&draw(&ctx, &mut state, &env), others[0].name), "{what}: it opens");
                assert!(press(&ctx, &mut state, &env, &title));
                assert!(!said(&draw(&ctx, &mut state, &env), others[0].name), "{what}: it closes");
            }
        });
    }
}

/// The setup drawn in the smallest window there is (`HOME_LEAST_LOW`, in the window's own
/// points): every text, whether it was cut short with "\u{2026}", and whether all of it is on view.
fn drawn_smallest(ctx: &egui::Context, state: &mut HomeState, env: &Env) -> Vec<(String, bool, bool)> {
    let show = Show::new(Vec::new());
    let mut found = Vec::new();
    for _ in 0..3 {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1056.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            let mut commands = Vec::new();
            setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
        });
        output.textures_delta.clear();
        found.clear();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let at = text.galley.rect.translate(text.pos.to_vec2());
                let whole = clipped.clip_rect.expand(1.0).contains_rect(at) && screen.contains_rect(at);
                found.push((text.galley.text().to_owned(), text.galley.elided, whole));
            }
        }
    }
    found
}

#[test]
fn nothing_on_ready_is_cut_or_out_of_sight_in_the_smallest_window() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for system in SYSTEMS {
                for on in [true, false] {
                    let ctx = egui::Context::default();
                    let mut state = home("smallest");
                    state.church_languages = vec!["ru".to_owned(), "uk".to_owned()];
                    state.setup = Some(Setup::opened_at("ready"));
                    let env = Env { reports: Some(standing(on)), ..env(system) };
                    let words = drawn_smallest(&ctx, &mut state, &env);
                    let what = format!("{language:?} {system:?} reports={on}, {:?}", fit(&ctx));
                    let tips = tips_shown(&state);
                    assert!(words.iter().any(|(text, _, _)| *text == tips), "{what}: no tips: {words:?}");
                    for (text, cut, whole) in &words {
                        assert!(!cut && *whole, "{what}: {text:?} cut={cut} whole={whole}");
                    }
                }
            }
        });
    }
}

#[test]
fn the_other_languages_come_on_view_when_opened_in_the_smallest_window() {
    with_language(Language::Russian, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let show = Show::new(Vec::new());
        let mut state = home("others-smallest");
        state.church_languages = vec!["ru".to_owned()];
        state.setup = Some(Setup::opened_at("songs"));
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1056.0, 600.0));
        // One frame: where each text that is wholly on view stands.
        let frame = |state: &mut HomeState, events: Vec<egui::Event>| -> Vec<(String, Rect)> {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                let mut commands = Vec::new();
                setup_ui_in(ui.ctx(), &show, state, &mut commands, &env);
            });
            output.textures_delta.clear();
            let texts = output.shapes.iter().filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    let at = text.galley.rect.translate(text.pos.to_vec2());
                    clipped.clip_rect.expand(1.0).contains_rect(at).then(|| (text.galley.text().to_owned(), at))
                }
                _ => None,
            });
            texts.collect()
        };
        frame(&mut state, Vec::new());
        let words = frame(&mut state, Vec::new());
        assert!(!said(&words, "Christian Hymns"), "{words:?}");
        let title = tf("setup.songs.other_languages", "Other languages {n}", &[("n", "")]);
        let at = place(&words, title.trim()).center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
            frame(&mut state, vec![event]);
        }
        // The list goes there over some frames.
        for _ in 0..90 {
            frame(&mut state, Vec::new());
        }
        let words = frame(&mut state, Vec::new());
        assert!(said(&words, "Christian Hymns"), "{words:?}");
    });
}

/// How many lines `wanted` takes in the smallest window.
fn rows_smallest(ctx: &egui::Context, state: &mut HomeState, env: &Env, wanted: &str) -> usize {
    let show = Show::new(Vec::new());
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1056.0, 600.0));
    let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    let mut output = ctx.run_ui(input, |ui| {
        let mut commands = Vec::new();
        setup_ui_in(ui.ctx(), &show, state, &mut commands, env);
    });
    output.textures_delta.clear();
    let rows = output.shapes.iter().find_map(|clipped| match &clipped.shape {
        egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.galley.rows.len()),
        _ => None,
    });
    rows.unwrap_or_else(|| panic!("{wanted:?} isn't drawn"))
}

/// What the tips on Ready say, as `state` stands.
fn tips_shown(state: &HomeState) -> String {
    let setup = state.setup.as_ref().expect("the setup is open");
    let clear_slide = keys_will_be(setup, state).0 == crate::key_table::KeyStyle::SoftProjector;
    ready::tips_words(click_will_be(setup, state), clear_slide)
}

#[test]
fn nothing_moves_when_a_language_is_chosen() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("still");
        state.setup = Some(Setup::opened_at("languages"));
        let one = draw(&ctx, &mut state, &env);
        assert!(said(&one, "One language on screen."));
        assert!(press(&ctx, &mut state, &env, "Русский"));
        let two = draw(&ctx, &mut state, &env);
        assert_eq!(state.setup.as_ref().unwrap().languages, ["en", "ru"]);
        assert!(said(&two, "How a song will look."));
        for fixed in ["English", "Українська", "On top", "Below", "Continue", "Back", "Skip"] {
            let at = |words: &[(String, Rect)]| words.iter().find(|(text, _)| text == fixed).map(|(_, at)| *at);
            assert_eq!(at(&one), at(&two), "{fixed:?} moved");
        }
        // The fourth language says the third's songs and Bibles are there too.
        assert!(press(&ctx, &mut state, &env, "Українська"));
        assert!(said(&draw(&ctx, &mut state, &env), "Українська songs and Bibles are there too"));
        // With none chosen the way on waits.
        for name in ["English", "Русский", "Українська"] {
            assert!(press(&ctx, &mut state, &env, name));
        }
        assert!(said(&draw(&ctx, &mut state, &env), "Choose at least one."));
        press(&ctx, &mut state, &env, "Continue");
        assert_eq!(step_of(&state), Step::Languages, "no language, no going on");
    });
}

#[test]
fn opened_again_it_changes_nothing_of_an_existing_users_settings_unless_asked() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        // Someone who set SoftPresenter up before there were church languages.
        let mut state = home("again");
        state.setup = None;
        state.setup_done = true;
        let before = state.prefs();
        assert!(before.setup_done && before.church_languages.is_empty());
        let rows = state.bible.rows.clone();
        let screens = state.screens.clone();
        // Their preferences file has no such line, and gains none.
        let written = serde_json::to_string(&before).unwrap();
        assert!(!written.contains("church_languages"), "{written}");
        let read: crate::service::Prefs = serde_json::from_str(&written).unwrap();
        assert!(read.church_languages.is_empty());
        // Opened from Settings: a sheet with their answers, Close and Continue.
        state.setup = Some(Setup::new());
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, "Set up SoftPresenter") && said(&words, "Your answers are filled in."));
        assert!(said(&words, "Close") && !said(&words, "Skip Setup") && !said(&words, "Welcome to"));
        // Walked through with Skip and Back, then closed with Escape: nothing changed.
        assert!(press(&ctx, &mut state, &env, "Continue"));
        for _ in 0..4 {
            draw(&ctx, &mut state, &env);
            assert!(press(&ctx, &mut state, &env, "Skip"));
        }
        assert_eq!(step_of(&state), Step::Ready);
        let ready = draw(&ctx, &mut state, &env);
        // The sheet leaves the first-timer's tips out.
        assert!(!said(&ready, "Click a slide to put it on screen"));
        for _ in 0..3 {
            assert!(press(&ctx, &mut state, &env, "Back"));
            draw(&ctx, &mut state, &env);
        }
        assert_eq!(step_of(&state), Step::Songs);
        let show = Show::new(Vec::new());
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        drawn(&ctx, vec![escape], &mut |ui| {
            let mut commands = Vec::new();
            setup_ui_in(ui.ctx(), &show, &mut state, &mut commands, &env);
        });
        assert!(state.setup.is_none());
        assert_eq!(state.prefs(), before, "the preferences are as they were");
        assert_eq!(state.bible.rows, rows);
        assert_eq!(state.screens, screens);
        assert!(state.free_songbooks.asks.is_empty() && state.songbooks.asks.is_empty());
        assert!(state.find_songs.asks.is_empty() && state.bible.wanted.is_empty());
        assert!(state.notices.said_since(0).is_none(), "nothing is said to someone who knows where it is");
        // The Bibles step shows their Bibles as they stand, and Continue with nothing changed
        // leaves them.
        state.setup = Some(Setup::opened_at("bibles"));
        draw(&ctx, &mut state, &env);
        let choice = state.setup.as_ref().unwrap().bibles.clone();
        let id = |row: usize| rows[row].bible.map(|at| state.bible.shelf.bibles[at].id.clone());
        assert_eq!((choice.top, choice.below), (id(0), id(1)));
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(state.bible.rows, rows);
        // Close, from the welcome, changes nothing either.
        state.setup = Some(Setup::new());
        assert!(press(&ctx, &mut state, &env, "Close"));
        assert_eq!(state.prefs(), before);
    });
}

fn display(index: usize, name: &str, main: bool) -> DisplayInfo {
    DisplayInfo { index, name: name.to_owned(), main, w: 1920, h: 1080, ..Default::default() }
}

#[test]
fn one_display_is_never_offered_to_the_audience() {
    // The owner's Wayland computer: one display, which nothing says is the main one.
    let one = [display(0, "DP-1", false)];
    assert!(audience_displays(&one, &[]).is_empty());
    assert!(audience_displays(&one, &[0]).is_empty());
    let words = with_language(Language::English, || one_display_words(Some("DP-1"), false));
    assert!(words.contains("(DP-1)") && words.contains("where you work") && words.contains("TV or projector"));
    assert!(!words.contains("NDI"), "{words}");
    assert!(one_display_words(None, true).contains("NDI"));
    // What happens until a TV is plugged in depends on the choice, so the words don't say it.
    assert!(!words.contains("window") && !words.contains("straight away"), "{words}");
}

#[test]
fn with_one_display_exactly_the_right_choice_is_lit() {
    use OneDisplayChoice::*;
    let ndi = || Output::Ndi("SoftPresenter Audience".to_owned());
    for (output, installed, lit) in [
        (Output::Automatic, true, Automatic),
        // An earlier setup's "In a window": shown as what it is, never as Automatic.
        (Output::Window, true, Window),
        (ndi(), true, Ndi),
        // NDI without NDI installed shows nowhere.
        (ndi(), false, NotNow),
        (Output::Off, true, NotNow),
        // A projector that isn't plugged in.
        (Output::Display("Projector".to_owned()), true, NotNow),
    ] {
        assert_eq!(one_display_choice(&output, installed), lit, "{output:?}");
    }
}

#[test]
fn several_displays_offer_all_but_the_operators() {
    let mac = [display(0, "Built-in", true), display(1, "Projector", false)];
    assert_eq!(audience_displays(&mac, &[0]), [("Projector".to_owned(), "1920 × 1080".to_owned())]);
    // Wayland: the display the home window is on stands for the main one, once it is known.
    let wayland = [display(0, "DP-1", false), display(1, "HDMI-1", false)];
    let names = |list: Vec<(String, String)>| list.into_iter().map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(names(audience_displays(&wayland, &[0])), ["HDMI-1"]);
    assert_eq!(names(audience_displays(&wayland, &[])), ["DP-1", "HDMI-1"]);
    let (main, window) = with_language(Language::English, || {
        (several_displays_words(Some(Some("Built-in"))), several_displays_words(None))
    });
    assert!(main.starts_with("The main display (Built-in) is kept"));
    assert!(window.starts_with("The display SoftPresenter's own window is on is kept"));
}

#[test]
fn a_display_without_a_name_is_never_shown_as_a_number() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for (count, step) in [(1, "screens"), (3, "screens"), (3, "ready")] {
                let ctx = egui::Context::default();
                let mut state = home("nameless");
                state.displays.truncate(count);
                for display in &mut state.displays {
                    display.name = format!("Monitor #{}", 1986622068 + display.index);
                }
                if let Some(audience) =
                    state.screens.iter_mut().find(|screen| screen.kind == crate::screens::Kind::Audience)
                {
                    audience.output = Output::Display(format!("Monitor #{}", 1986622069));
                }
                state.setup = Some(Setup::opened_at(step));
                let words = draw(&ctx, &mut state, &env(System::Mac));
                assert!(!said(&words, "Monitor #") && !said(&words, "19866"), "{language:?} {count} {step}: {words:?}");
            }
        });
    }
}

#[test]
fn the_screens_step_has_ndi_beside_identify() {
    with_language(Language::English, || {
        for (ndi, key, line) in [
            (false, "Install NDI\u{2026}", "NDI sends the slides over your network, for a live stream"),
            (true, "NDI is installed", "choose NDI for it in Settings \u{203a} Screens"),
        ] {
            let ctx = egui::Context::default();
            let mut state = home("ndi");
            state.ndi_available = ndi;
            state.setup = Some(Setup::opened_at("screens"));
            let words = draw(&ctx, &mut state, &env(System::Mac));
            assert!(said(&words, "Identify Screens") && said(&words, key) && said(&words, line), "{ndi}: {words:?}");
            assert!(said(&words, "Identify shows each screen\u{2019}s name on it."));
            // Identify and NDI share one row: the key (or the line that NDI is here) starts
            // level with Identify Screens, to its right.
            let (identify, beside) = (place(&words, "Identify Screens"), place(&words, key));
            assert!(beside.min.x > identify.max.x, "{identify:?} {beside:?}");
            assert!((beside.center().y - identify.center().y).abs() < 4.0, "{identify:?} {beside:?}");
            check_fit(&ctx, &words, &format!("Screens, NDI {ndi}"));
        }
    });
}

#[test]
fn install_ndi_in_the_setup_opens_the_window_over_the_home_window() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let mut state = home("open");
        state.setup = Some(Setup::opened_at("screens"));
        let words = draw(&ctx, &mut state, &env(System::Mac));
        assert!(press(&ctx, &mut state, &env(System::Mac), "Install NDI\u{2026}"), "the key is drawn: {words:?}");
        assert_eq!(state.ndi_download.shown_in(), Some(crate::ndi_download::Place::Home));
        // The setup keeps its step, to come back to when the window is left.
        assert!(state.setup.as_ref().is_some_and(|setup| setup.step == Step::Screens));
    });
}

#[test]
fn coming_from_softprojector_changes_the_keys_only_at_the_end_and_only_when_answered() {
    use crate::key_table::{KeyStyle, SlideClick};
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        // A first start: unanswered, and what Yes selects is said under it.
        let mut state = home("from");
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, "Coming from SoftProjector?"));
        assert!(said(
            &words,
            "Yes keeps SoftProjector\u{2019}s keys, double-click and *\u{a0}*\u{a0}*. You can change it later in Settings."
        ));
        assert_eq!(state.setup.as_ref().unwrap().from_softprojector, None);
        assert!(press(&ctx, &mut state, &env, "Yes"));
        // Nothing changes until the setup is finished.
        assert_eq!(state.keys.style, KeyStyle::SoftPresenter);
        assert_eq!(state.slide_click(), SlideClick::One);
        assert!(!state.end_mark);
        state.setup.as_mut().unwrap().step = Step::Ready;
        let ready = draw(&ctx, &mut state, &env);
        assert!(said(&ready, "SoftProjector\u{2019}s keys \u{b7} *\u{a0}*\u{a0}* at a song\u{2019}s end"), "{ready:?}");
        assert!(
            said(&ready, "Double-click a slide to put it on screen, Space for the next, Esc to clear the slide"),
            "{ready:?}"
        );
        assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"));
        assert_eq!(state.keys.style, KeyStyle::SoftProjector);
        // A double-click shows a slide now, as in SoftProjector.
        assert_eq!(state.slide_click(), SlideClick::Double);
        assert!(state.end_mark);
        // Left early, the answer changes nothing.
        let mut state = home("from-left");
        assert!(press(&ctx, &mut state, &env, "Yes"));
        assert!(press(&ctx, &mut state, &env, "Skip Setup"));
        assert_eq!(state.keys.style, KeyStyle::SoftPresenter);
        assert_eq!(state.slide_click(), SlideClick::One);
        assert!(!state.end_mark);
        // Answered as things stand, nothing changes: someone with SoftProjector's keys, no end
        // mark and one click chosen in Settings who runs it again keeps all three.
        let mut state = home("from-again");
        state.setup_done = true;
        state.keys.set_style(KeyStyle::SoftProjector);
        state.choose_slide_click(SlideClick::One);
        state.setup = Some(Setup::opened_at("ready"));
        let ready = draw(&ctx, &mut state, &env);
        assert_eq!(state.setup.as_ref().unwrap().from_softprojector, Some(true));
        assert!(said(&ready, "SoftProjector\u{2019}s keys") && !said(&ready, "*\u{a0}*\u{a0}*"), "{ready:?}");
        assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"));
        assert_eq!(state.keys.style, KeyStyle::SoftProjector);
        assert_eq!(state.slide_click(), SlideClick::One);
        assert!(!state.end_mark);
        // Run again and answered No: the Standard keys, one click, and the mark off.
        let mut state = home("from-no");
        state.setup_done = true;
        state.keys.set_style(KeyStyle::SoftProjector);
        state.end_mark = true;
        assert_eq!(state.slide_click(), SlideClick::Double);
        state.setup = Some(Setup::new());
        assert!(press(&ctx, &mut state, &env, "No"));
        state.setup.as_mut().unwrap().step = Step::Ready;
        assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"));
        assert_eq!(state.keys.style, KeyStyle::SoftPresenter);
        assert_eq!(state.slide_click(), SlideClick::One);
        assert!(!state.end_mark);
        // A Mac hears of Esc alone, its F keys being its own.
        let mut state = home("from-mac");
        let mac = draw(&ctx, &mut state, &Env { system: System::Mac, ..env.clone() });
        assert!(
            said(&mac, "Yes keeps SoftProjector\u{2019}s Esc, double-click and *\u{a0}*\u{a0}*.")
                && !said(&mac, "SoftProjector\u{2019}s keys")
        );
    });
}

#[test]
fn the_tips_name_the_click_that_will_show_a_slide() {
    use crate::key_table::{KeyStyle, SlideClick};
    with_language(Language::English, || {
        let env = env(System::Windows);
        // Every key layout, Show a slide with as it was left in Settings (following the layout,
        // or chosen), and every answer to "Coming from SoftProjector?", on a first start: the
        // tips say the click the window will have once the setup is finished, and Esc as the
        // layout will have it.
        for style in [KeyStyle::SoftPresenter, KeyStyle::SoftProjector] {
            for chosen in [None, Some(SlideClick::One), Some(SlideClick::Double)] {
                for answer in [None, Some(true), Some(false)] {
                    let what = format!("{style:?}, {chosen:?} chosen, answered {answer:?}");
                    let ctx = egui::Context::default();
                    let mut state = home("tips");
                    state.keys.set_style(style);
                    state.slide_click_chosen = chosen;
                    state.setup = Some(Setup::opened_at("ready"));
                    draw(&ctx, &mut state, &env);
                    state.setup.as_mut().unwrap().from_softprojector = answer;
                    let words = draw(&ctx, &mut state, &env);
                    let tips = words
                        .iter()
                        .map(|(text, _)| text.as_str())
                        .find(|text| text.contains("a slide to put it on screen"))
                        .unwrap_or_else(|| panic!("{what}: no tips: {words:?}"))
                        .to_owned();
                    assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"), "{what}");
                    let click = if state.slide_click() == SlideClick::One { "Click" } else { "Double-click" };
                    let esc = if state.keys.style == KeyStyle::SoftProjector { "clear the slide" } else { "clear" };
                    let wanted = format!("{click} a slide to put it on screen, Space for the next, Esc to {esc}.");
                    assert!(tips.starts_with(&wanted), "{what}: the tips say {tips:?}, not {wanted:?}");
                }
            }
        }
        // The two that say one and not the other: SoftProjector's keys with One Click chosen,
        // and the Standard keys with a double-click chosen, each left as it was.
        assert!(
            ready::tips_words(SlideClick::One, true)
                .starts_with("Click a slide to put it on screen, Space for the next, Esc to clear the slide.")
        );
        assert!(
            ready::tips_words(SlideClick::Double, false)
                .starts_with("Double-click a slide to put it on screen, Space for the next, Esc to clear.")
        );
    });
}

#[test]
fn opened_again_and_continued_through_it_still_changes_nothing() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        // Someone with the Synodal on top and the King James below, on an English computer,
        // who was never asked their church's languages.
        let mut state = home("again-continue");
        state.setup_done = true;
        let before = state.prefs();
        let rows = state.bible.rows.clone();
        let (style, mark) = (state.keys.style, state.end_mark);
        state.setup = Some(Setup::new());
        draw(&ctx, &mut state, &env);
        // Their languages are those of the Bibles they show, top first.
        assert_eq!(state.setup.as_ref().unwrap().languages, ["ru", "en"]);
        assert_eq!(languages::starting(&[], &["ru".to_owned(), "en".to_owned()], &["en-US".to_owned()]), ["ru", "en"]);
        for step in [Step::Welcome, Step::Languages, Step::Songs, Step::Bibles, Step::Screens] {
            assert_eq!(step_of(&state), step);
            let words = draw(&ctx, &mut state, &env);
            if step == Step::Songs {
                // Recommended is said, but nothing is ticked for them.
                assert!(said(&words, "Recommended"));
                assert!(state.setup.as_ref().unwrap().shared.ticked.is_empty());
            }
            assert!(press(&ctx, &mut state, &env, "Continue"), "{step:?}");
        }
        assert_eq!(step_of(&state), Step::Ready);
        assert!(press(&ctx, &mut state, &env, "Start Using SoftPresenter"));
        assert!(state.setup.is_none());
        assert_eq!(state.prefs(), before, "the preferences are as they were");
        assert_eq!(state.bible.rows, rows);
        assert!(state.free_songbooks.asks.is_empty() && state.songbooks.asks.is_empty());
        assert!(state.find_songs.asks.is_empty() && state.bible.wanted.is_empty());
        assert_eq!((state.keys.style, state.end_mark), (style, mark));
        // Changing the languages there is asking: the Bibles then follow them.
        state.setup = Some(Setup::opened_at("languages"));
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Русский"));
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(state.church_languages, ["en"]);
        let choice = &state.setup.as_ref().unwrap().bibles;
        assert_eq!((choice.top.as_deref(), choice.below.as_deref()), (Some("kjv"), None));
        crate::songbooks::set_church_languages(&[]);
    });
}

/// The Bible page's two rows, as the short names of their Bibles.
fn rows_of(state: &HomeState) -> (Option<String>, Option<String>) {
    let id = |row: usize| {
        state.bible.rows.get(row).and_then(|row| row.bible).map(|at| state.bible.shelf.bibles[at].id.clone())
    };
    (id(0), id(1))
}

fn bible_name(state: &HomeState, id: &str) -> String {
    let at = state.bible.shelf.position(id).expect("the Bible is on the shelf");
    state.bible.shelf.bibles[at].name.clone()
}

#[test]
fn skip_on_bibles_takes_the_recommended_on_this_computer_on_a_first_start_only() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let some = |id: &str| Some(id.to_owned());
        // Skips the Bibles step of a setup opened there for a church showing `languages`, and
        // gives what Ready's Bibles line says.
        let skip = |state: &mut HomeState, languages: &[&str]| {
            state.church_languages = languages.iter().map(|code| (*code).to_owned()).collect();
            state.setup = Some(Setup::opened_at("bibles"));
            draw(&ctx, state, &env);
            assert!(press(&ctx, state, &env, "Skip"));
            assert_eq!(step_of(state), Step::Screens);
            assert!(state.bible.wanted.is_empty(), "nothing is downloaded");
            state.setup.as_mut().unwrap().step = Step::Ready;
            let words = draw(&ctx, state, &env);
            let theirs = bibles::skipped_without_theirs(state.setup.as_ref().unwrap(), state);
            let line = if theirs.is_empty() {
                ready::bibles_ready_line(state).words
            } else {
                ready::none_of_theirs_line(&theirs, &bibles::languages_standing(state)).words
            };
            let shown = words.iter().find(|(text, _)| text.starts_with(&line)).map(|(text, _)| text.clone());
            shown.unwrap_or_else(|| panic!("Ready doesn't say {line:?}: {words:?}"))
        };
        // A first start, an English church: the King James alone, the recommended one.
        let mut state = home("skip-bibles-en");
        let said_now = skip(&mut state, &["en"]);
        assert_eq!(rows_of(&state), (some("kjv"), None));
        assert_eq!(said_now, format!("{} (the recommended)", bible_name(&state, "kjv")));
        // Back to Languages, a second chosen and passed: the Bible page still has the King James
        // alone, which is no longer what those languages recommend, so Ready doesn't say so.
        assert!(press(&ctx, &mut state, &env, "Languages"));
        assert!(press(&ctx, &mut state, &env, "Русский"));
        assert!(press(&ctx, &mut state, &env, "Continue"));
        state.setup.as_mut().unwrap().step = Step::Ready;
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, &bible_name(&state, "kjv")) && !said(&words, "(the recommended)"), "{words:?}");
        // English on top, Russian below: the King James on top, the Synodal below.
        let mut state = home("skip-bibles-en-ru");
        let said_now = skip(&mut state, &["en", "ru"]);
        assert_eq!(rows_of(&state), (some("kjv"), some("syn")));
        let both = format!("{} on top, {} below", bible_name(&state, "kjv"), bible_name(&state, "syn"));
        assert_eq!(said_now, format!("{both} (the recommended)"));
        // Ukrainian on top, English below: the Ukrainian Bible is a download, so the King James
        // is the one, alone.
        let mut state = home("skip-bibles-uk-en");
        assert!(bibles::recommended(&bibles::every(&state.bible.shelf, false), "uk").is_none());
        skip(&mut state, &["uk", "en"]);
        assert_eq!(rows_of(&state), (some("kjv"), None));
        // Ukrainian alone: no Bible of it on this computer, so nothing changes, and Ready says so.
        let mut state = home("skip-bibles-uk");
        let rows = state.bible.rows.clone();
        let said_now = skip(&mut state, &["uk"]);
        assert_eq!(state.bible.rows, rows);
        assert_eq!(said_now, "Українська: no Bible yet. Until you choose one, passages show in Русский and English.");
        // Passed with a choice of its own first, a Skip after it changes nothing.
        let mut state = home("skip-bibles-passed");
        state.setup = Some(Setup::opened_at("bibles"));
        draw(&ctx, &mut state, &env);
        state.setup.as_mut().unwrap().bibles.only("web");
        assert!(press(&ctx, &mut state, &env, "Continue"));
        assert_eq!(rows_of(&state), (some("web"), None));
        assert!(press(&ctx, &mut state, &env, "Back"));
        assert!(press(&ctx, &mut state, &env, "Skip"));
        assert_eq!(rows_of(&state), (some("web"), None));
        state.setup.as_mut().unwrap().step = Step::Ready;
        assert!(!said(&draw(&ctx, &mut state, &env), "(the recommended)"));
        // A first start on a computer set up before there was a setup: its Bible page is the
        // church's own (here the World English on top and the Synodal below, or the Synodal
        // alone), and Skip leaves it, whatever the languages recommend.
        let mut state = home("skip-bibles-set-up-before");
        assert!(bibles::as_a_new_install_leaves_it(&state.bible), "a new install's Bible page");
        state.bible.rows[0].bible = state.bible.shelf.position("web");
        state.bible.rows[1].bible = state.bible.shelf.position("syn");
        assert!(!bibles::as_a_new_install_leaves_it(&state.bible));
        let rows = state.bible.rows.clone();
        let said_now = skip(&mut state, &["en"]);
        assert_eq!(state.bible.rows, rows, "the church's own Bible page is kept");
        assert!(!said_now.contains("recommended"), "{said_now}");
        let mut state = home("skip-bibles-one-before");
        state.bible.rows[1].bible = None;
        assert!(!bibles::as_a_new_install_leaves_it(&state.bible), "one translation, chosen");
        let rows = state.bible.rows.clone();
        skip(&mut state, &["en"]);
        assert_eq!(state.bible.rows, rows);
        // Even a Bible page saved as a new install shows it (the Synodal and the King James) is
        // the church's own: a Russian church on an English computer keeps both.
        let mut state = home("skip-bibles-saved-before");
        state.bible.set_up_before = true;
        assert!(!bibles::as_a_new_install_leaves_it(&state.bible));
        let rows = state.bible.rows.clone();
        let said_now = skip(&mut state, &["en"]);
        assert_eq!(state.bible.rows, rows);
        assert!(!said_now.contains("recommended"), "{said_now}");
        // Opened again, Skip changes nothing, whatever the languages recommend.
        let mut state = home("skip-bibles-again");
        state.setup_done = true;
        state.bible.rows[0].bible = state.bible.shelf.position("bsb");
        state.bible.rows[1].bible = state.bible.shelf.position("web");
        let rows = state.bible.rows.clone();
        let said_now = skip(&mut state, &["en"]);
        assert_eq!(state.bible.rows, rows);
        assert!(!said_now.contains("recommended"), "{said_now}");
    });
}

#[test]
fn ready_ticks_the_bibles_only_of_a_church_that_has_one_in_its_language() {
    for language in EVERY_LANGUAGE {
        with_language(language, || {
            for (church, has) in [
                (vec!["uk"], false),
                (vec!["de"], false),
                (vec!["de", "uk"], false),
                (vec!["en"], true),
                (vec!["ru"], true),
                (vec!["ru", "en"], true),
                (vec!["uk", "en"], true),
            ] {
                let what = format!("{language:?} {church:?}");
                let ctx = egui::Context::default();
                let env = env(System::Mac);
                let mut state = home("theirs");
                state.church_languages = church.iter().map(|code| (*code).to_owned()).collect();
                state.setup = Some(Setup::opened_at("bibles"));
                assert!(press(&ctx, &mut state, &env, t("setup.skip_step", "Skip")), "{what}");
                state.setup.as_mut().unwrap().step = Step::Ready;
                let words = draw(&ctx, &mut state, &env);
                let theirs = bibles::skipped_without_theirs(state.setup.as_ref().unwrap(), &state);
                assert_eq!(theirs.is_empty(), has, "{what}: {theirs:?}");
                let standing = bibles::languages_standing(&state);
                if has {
                    assert_eq!(ready::bibles_ready_line(&state).mark, ready::Mark::Tick, "{what}");
                    assert!(said(&words, &ready::bibles_ready_line(&state).words), "{what}: {words:?}");
                    assert!(church.iter().any(|code| standing.iter().any(|have| have == code)), "{what}: {standing:?}");
                    continue;
                }
                // It says so, with a dash, and names the languages the Bible page really shows.
                let line = ready::none_of_theirs_line(&theirs, &standing);
                assert_eq!(line.mark, ready::Mark::Dash);
                assert!(!standing.is_empty(), "{what}");
                for code in theirs.iter().chain(&standing) {
                    assert!(line.words.contains(&language_own_name(code)), "{what}: {}", line.words);
                }
                // Two lines at the most in the smallest window, and on view.
                let small = drawn_smallest(&ctx, &mut state, &env);
                let shown = small.iter().find(|(text, _, _)| *text == line.words);
                assert!(shown.is_some_and(|(_, cut, whole)| !cut && *whole), "{what}: {small:?}");
                assert!(rows_smallest(&ctx, &mut state, &env, &line.words) <= 2, "{what}: {}", line.words);
                // Its key goes to the step, and Continue there puts the tick back once one is chosen.
                let at = place(&draw(&ctx, &mut state, &env), &line.words).center().y;
                let words = draw(&ctx, &mut state, &env);
                let choose = words
                    .iter()
                    .filter(|(text, _)| text == t("setup.ready.choose", "Choose"))
                    .map(|(_, at)| at.center())
                    .find(|key| (key.y - at).abs() < 12.0);
                press_at(&ctx, &mut state, &env, choose.unwrap_or_else(|| panic!("{what}: no Choose")));
                assert_eq!(step_of(&state), Step::Bibles, "{what}");
            }
        });
    }
}

/// A Bible offered that isn't on this computer.
fn to_download(state: &HomeState) -> &'static crate::bible::Offered {
    crate::bible::OFFERED
        .iter()
        .find(|bible| state.bible.shelf.position(bible.id).is_none())
        .expect("a Bible is offered that isn't here")
}

/// As a screens-only copy takes a download in: `App::finish_bible_jobs` ends its job once the Bible
/// is on the shelf, or once nothing downloads it any more, with why.
#[test]
fn a_downloaded_bible_goes_on_the_shelf_with_no_window_drawn() {
    let mut state = home("bible-no-window");
    let offered = to_download(&state);
    let info = sp_bible::Info {
        id: offered.id.to_owned(),
        name: offered.name.to_owned(),
        short: offered.short.to_owned(),
        language: "en".to_owned(),
        terms: "Public domain".to_owned(),
        credit: String::new(),
        source: "made for a test".to_owned(),
        numbering: sp_bible::Numbering::English,
        loose: false,
    };
    state.bible.downloads.end(offered.id, Err("no network".to_owned()));
    assert!(state.bible.downloads.is_busy(offered.id));
    state.take_answers(crate::on_screen::OnScreen::NOTHING, &crate::repaints::WakeLoop::default());
    assert!(!state.bible.downloads.is_busy(offered.id) && state.bible.shelf.position(offered.id).is_none());
    assert_eq!(state.bible.options.problem.as_deref(), Some("no network"));
    // Asked for again, and here.
    state.bible.downloads.end(offered.id, Ok((std::path::PathBuf::from("made-for-a-test.spbible"), info)));
    state.take_answers(crate::on_screen::OnScreen::NOTHING, &crate::repaints::WakeLoop::default());
    assert!(!state.bible.downloads.is_busy(offered.id) && state.bible.shelf.position(offered.id).is_some());
    assert_eq!(state.bible.options.problem, None);
}

#[test]
fn a_bible_that_fails_to_download_leaves_the_bible_page_as_it_was_and_says_so() {
    with_language(Language::English, || {
        let mut state = home("bible-fails");
        let rows = state.bible.rows.clone();
        assert!(rows[1].bible.is_some(), "the Bible page starts with two translations");
        let offered = to_download(&state);
        // A church with one language whose Bible is still to download: one translation chosen.
        let mut choice = bibles::Choice::default();
        choice.only(offered.id);
        let mut started = Vec::new();
        bibles::apply(&choice, &mut state.bible, true, &mut |bible| started.push(bible.id));
        assert_eq!(started, [offered.id]);
        // Nothing moves until it is here: both rows as they were, the row below too.
        assert_eq!(state.bible.rows, rows);
        assert!(state.bible.wanted_alone);
        assert_eq!(state.bible.wanted, [(offered.id.to_owned(), 0)]);
        // Ready says it is downloading, by its name alone (the row below goes when it comes).
        let line = ready::bibles_ready_line(&state);
        assert_eq!(line.words, format!("{} \u{b7} downloading", offered.name));
        assert_eq!(line.mark, ready::Mark::Tick);
        // The download ends without it (nothing is downloading it): the rows stay, its name
        // comes back for the notice, and Ready says so in amber with Try Again.
        let failed = place_downloaded(&mut state.bible);
        assert_eq!(failed, [offered.name.to_owned()]);
        assert_eq!(state.bible.rows, rows, "the Bible page keeps the Bibles it had");
        assert!(state.bible.wanted.is_empty() && !state.bible.wanted_alone);
        assert!(
            bible_failed_words(offered.name).starts_with(&format!("{} couldn\u{2019}t be downloaded", offered.name))
        );
        assert!(place_downloaded(&mut state.bible).is_empty(), "said once");
        let line = ready::bibles_ready_line(&state);
        assert_eq!(line.mark, ready::Mark::Care);
        assert_eq!(
            line.words,
            format!("{} didn\u{2019}t download. The Bible page keeps the Bibles it had.", offered.name)
        );
        let ctx = egui::Context::default();
        let env = env(System::Windows);
        state.setup = Some(Setup::opened_at("ready"));
        let words = draw(&ctx, &mut state, &env);
        assert!(said(&words, "didn\u{2019}t download") && said(&words, "Try Again"), "{words:?}");
        // Choosing again in the step forgets the failure.
        let mut choice = bibles::Choice::default();
        choice.only("kjv");
        bibles::apply(&choice, &mut state.bible, true, &mut |_| panic!("nothing to download"));
        assert!(state.bible.wanted_failed.is_empty());
        assert_eq!(state.bible.rows[0].bible, state.bible.shelf.position("kjv"));
        assert_eq!(state.bible.rows[1].bible, None, "one on this computer leaves one translation at once");
    });
}

#[test]
fn the_bibles_preview_is_read_off_the_window_and_drawn_when_it_comes() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("bible-preview");
        // The setup is drawn first on the step before, so the card is in place (a window's first
        // drawing of it only works out its size).
        state.setup = Some(Setup::opened_at("songs"));
        draw(&ctx, &mut state, &env);
        let kjv = state.bible.shelf.position("kjv").expect("the King James is built in");
        let read = |state: &HomeState| state.bible.shelf.reader(kjv).is_some_and(|reader| reader.loaded.is_some());
        assert!(!read(&state), "nothing has read it yet");
        // One drawing of the Bibles step: an English church's one translation, the King James,
        // is chosen, and its John 3:16 is asked for on a thread of its own. The window hasn't
        // read the Bible, the picture waits, empty, with its caption, and the window asks to be
        // drawn again shortly, to take the verse (no thread can wake it).
        state.setup.as_mut().expect("the setup is open").step = Step::Bibles;
        let show = Show::new(Vec::new());
        let frame = |state: &mut HomeState| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let mut commands = Vec::new();
                setup_ui_in(ui.ctx(), &show, state, &mut commands, &env);
            });
            output.textures_delta.clear();
            let mut texts = Vec::new();
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    texts.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
                }
            }
            texts
        };
        // Whether the Bibles step asked to be drawn again in the drawing before the last (egui
        // keeps the callers of the drawing before).
        let asked = |ctx: &egui::Context| {
            ctx.repaint_causes().iter().any(|cause| cause.file.replace('\\', "/").ends_with("setup/bibles.rs"))
        };
        let once = frame(&mut state);
        let top = state.setup.as_ref().and_then(|setup| setup.bibles.top.clone());
        assert_eq!(top.as_deref(), Some("kjv"), "the King James is chosen");
        assert!(!read(&state), "the window's thread didn't read the Bible");
        frame(&mut state);
        assert!(asked(&ctx), "the window is drawn again shortly while the Bible is read");
        assert!(!once.iter().any(|(text, _)| text == "John 3:16"), "the verse waits: {once:?}");
        assert!(said(&once, "John 3:16, as passages will show.") && !said(&once, "once downloaded"), "{once:?}");
        let waiting = place(&once, "John 3:16, as passages will show.");
        // It comes: drawn, in the same place, and kept on the shelf for the Bible page.
        let began = std::time::Instant::now();
        let words = loop {
            let words = draw(&ctx, &mut state, &env);
            if words.iter().any(|(text, _)| text == "John 3:16") {
                break words;
            }
            assert!(began.elapsed() < std::time::Duration::from_secs(30), "John 3:16 never came: {words:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(read(&state), "the Bible read is kept on the shelf");
        assert_eq!(place(&words, "John 3:16, as passages will show."), waiting, "nothing moved when it came");
        // Come, the step asks for no more drawings.
        frame(&mut state);
        frame(&mut state);
        assert!(!asked(&ctx), "nothing is waited for any more");
        // Kept: no thread is asked for it again.
        assert!(state.setup.as_ref().is_some_and(|setup| setup.bibles.reading.is_empty()));
    });
}

#[test]
fn a_bible_whose_reading_went_wrong_is_waited_for_no_longer() {
    with_language(Language::English, || {
        // The thread reading a Bible for the picture panics: its hold marks the reading done,
        // with nothing read.
        let reading = bibles::Reading::default();
        let done = bibles::ReadingDone(reading.clone());
        let ended = std::thread::spawn(move || {
            let _done = done;
            panic!("a Bible that couldn't be read (a test)");
        })
        .join();
        assert!(ended.is_err(), "the thread panicked");
        assert!(matches!(reading.0.get(), Some((None, None))), "{reading:?}");
        // The step takes that as a Bible it can't show (named, as one still to come is), and
        // stops asking to be drawn again.
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("bible-read-panics");
        state.setup = Some(Setup::opened_at("songs"));
        draw(&ctx, &mut state, &env);
        let setup = state.setup.as_mut().expect("the setup is open");
        assert_eq!(setup.bibles.top.as_deref(), Some("kjv"));
        setup.bibles.reading.insert("kjv".to_owned(), reading);
        setup.step = Step::Bibles;
        let words = draw(&ctx, &mut state, &env);
        assert!(!words.iter().any(|(text, _)| text == "John 3:16"), "{words:?}");
        assert!(said(&words, "John 3:16 shows here once it is downloaded"), "{words:?}");
        let asked = ctx.repaint_causes().iter().any(|cause| cause.file.replace('\\', "/").ends_with("setup/bibles.rs"));
        assert!(!asked, "nothing is waited for");
        assert!(state.setup.as_ref().is_some_and(|setup| setup.bibles.reading.is_empty()));
    });
}

#[test]
fn one_translation_empties_the_row_below_once_its_bible_is_here() {
    let mut state = home("bible-arrives");
    let web = state.bible.shelf.position("web").unwrap();
    // As if World English had been asked for alone and has just landed on the shelf.
    state.bible.wanted = vec![("web".to_owned(), 0)];
    state.bible.wanted_alone = true;
    assert!(place_downloaded(&mut state.bible).is_empty());
    assert_eq!(state.bible.rows[0].bible, Some(web));
    assert_eq!(state.bible.rows[1].bible, None);
    assert!(!state.bible.wanted_alone && state.bible.wanted_failed.is_empty());
    // Two translations, the one below still to come: the top goes on now, the row below keeps
    // what it had and is waited for.
    let mut state = home("bible-below-waits");
    let rows = state.bible.rows.clone();
    let offered = to_download(&state);
    let mut choice = bibles::Choice::default();
    choice.top = Some("kjv".to_owned());
    choice.below = Some(offered.id.to_owned());
    bibles::apply(&choice, &mut state.bible, true, &mut |_| {});
    assert_eq!(state.bible.rows[0].bible, state.bible.shelf.position("kjv"));
    assert_eq!(state.bible.rows[1], rows[1]);
    assert_eq!(state.bible.wanted, [(offered.id.to_owned(), 1)]);
    assert!(!state.bible.wanted_alone);
}

#[test]
fn a_step_clicked_along_the_top_takes_the_choices_as_the_key_does() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = Env { bibles_download: false, ..env(System::Windows) };
        // Every step has been reached, so each can be clicked along the top.
        let mut state = home("top");
        state.setup = Some(Setup::opened_at("ready"));
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Songs"));
        // Going back took nothing.
        assert!(state.free_songbooks.asks.is_empty());
        draw(&ctx, &mut state, &env);
        assert_eq!(state.setup.as_ref().unwrap().shared.ticked, ["christian-hymns"]);
        // Bibles, clicked from Songs: the songbook ticked is asked for, as Continue asks.
        assert!(press(&ctx, &mut state, &env, "Bibles"));
        assert_eq!(step_of(&state), Step::Bibles);
        assert_eq!(state.free_songbooks.asks, [crate::free_songbooks::Ask::Install("christian-hymns")]);
        // Ready, clicked from Bibles: the Bible page has the choice (the King James alone).
        let kjv = state.bible.shelf.position("kjv");
        assert_ne!(state.bible.rows[0].bible, kjv);
        assert!(press(&ctx, &mut state, &env, "Ready"));
        assert_eq!(step_of(&state), Step::Ready);
        assert_eq!(state.bible.rows[0].bible, kjv);
        // Languages with none chosen can't be left by the steps along the top either.
        let mut state = home("top-languages");
        state.setup = Some(Setup::opened_at("ready"));
        draw(&ctx, &mut state, &env);
        assert!(press(&ctx, &mut state, &env, "Languages"));
        assert!(press(&ctx, &mut state, &env, "English"));
        assert!(state.setup.as_ref().unwrap().languages.is_empty());
        press(&ctx, &mut state, &env, "Songs");
        assert_eq!(step_of(&state), Step::Languages);
    });
}

#[test]
fn ready_does_not_tick_languages_that_were_skipped_and_never_kept() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let mut state = home("no-languages");
        assert!(press(&ctx, &mut state, &env, "Get Started"));
        for _ in 0..4 {
            assert!(press(&ctx, &mut state, &env, "Skip"));
        }
        let words = draw(&ctx, &mut state, &env);
        assert!(state.church_languages.is_empty());
        assert!(
            said(
                &words,
                "Not chosen yet. Songbooks and Bibles are recommended by the app\u{2019}s language until they are."
            ),
            "{words:?}"
        );
        let line = ready::languages_line(&["en".to_owned()], false);
        assert_eq!(line.mark, ready::Mark::Dash);
        // Answered, they are named and ticked.
        let line = ready::languages_line(&["ru".to_owned(), "en".to_owned()], true);
        assert_eq!((line.words.as_str(), line.mark), ("Русский on top, English below", ready::Mark::Tick));
    });
}

#[test]
fn escape_closes_an_open_menu_and_not_the_setup() {
    with_language(Language::English, || {
        let ctx = egui::Context::default();
        let env = env(System::Mac);
        let show = Show::new(Vec::new());
        let escape = || egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut state = home("escape-menu");
        state.setup = Some(Setup::opened_at("languages"));
        draw(&ctx, &mut state, &env);
        state.setup.as_mut().unwrap().languages = vec!["en".to_owned(), "ru".to_owned()];
        draw(&ctx, &mut state, &env);
        // Open On top's menu (its box shows the language on top), then press Escape.
        let boxes: Vec<Rect> =
            draw(&ctx, &mut state, &env).into_iter().filter(|(text, _)| text == "English").map(|(_, at)| at).collect();
        let menu = boxes.iter().copied().max_by(|a, b| a.min.x.total_cmp(&b.min.x)).expect("On top shows English");
        let press_at = |pressed| egui::Event::PointerButton {
            pos: menu.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for events in
            [vec![egui::Event::PointerMoved(menu.center())], vec![press_at(true)], vec![press_at(false)], vec![]]
        {
            drawn(&ctx, events, &mut |ui| {
                let mut commands = Vec::new();
                setup_ui_in(ui.ctx(), &show, &mut state, &mut commands, &env);
            });
        }
        assert!(egui::Popup::is_any_open(&ctx), "the menu is open");
        drawn(&ctx, vec![escape()], &mut |ui| {
            let mut commands = Vec::new();
            setup_ui_in(ui.ctx(), &show, &mut state, &mut commands, &env);
        });
        assert!(state.setup.is_some(), "Escape closed the menu, not the setup");
        // With no menu open, Escape closes the setup.
        draw(&ctx, &mut state, &env);
        assert!(!egui::Popup::is_any_open(&ctx));
        drawn(&ctx, vec![escape()], &mut |ui| {
            let mut commands = Vec::new();
            setup_ui_in(ui.ctx(), &show, &mut state, &mut commands, &env);
        });
        assert!(state.setup.is_none());
    });
}
