use std::sync::atomic::AtomicUsize;

use super::*;

/// A computer where all is well.
fn well() -> Tools {
    Tools {
        file: Box::new(|_, _, _| FileState::Good),
        copying: Box::new(|_| false),
        needs_ffmpeg: Box::new(|_| false),
        sound: Box::new(|| Sound::On { output: Some("Speakers".to_owned()) }),
        free: Box::new(|| Some(200 << 30)),
        save: Box::new(|| Ok(())),
        fonts: Box::new(sp_render::Fonts::new),
        missing_fonts: Box::new(sp_render::missing_fonts),
        camera: Box::new(|| Access::Allowed),
    }
}

/// What the app's own state gives where all is well: each area it has a say in, with what it saw.
fn seen() -> Facts {
    let checked = [Area::Playlist, Area::Screens, Area::Notices].map(|area| (area, area.name().to_owned())).to_vec();
    let fonts = Arc::new(vec![sp_model::DEFAULT_FONT_FAMILY.to_owned()]);
    Facts { report: Report { checked, ..Report::default() }, fonts, ..Facts::default() }
}

/// Never "All good", in words or for a script.
fn not_good(report: &Report, what: &str) {
    assert!(!report.headline().contains("All good"), "{what}: {}", report.headline());
    assert!(!report.all_good(), "{what}");
    assert_eq!(report.data(&|text| text)["all_good"], false, "{what}");
}

fn here() -> Place {
    Place { at: 0, name: "Sunday".to_owned() }
}

/// The whole check on a thread of its own, as the app runs it, to its report.
fn checked(facts: Facts, tools: Tools) -> Report {
    let mut checks = Checks::default();
    let (woke, wakes) = std::sync::mpsc::channel();
    checks.begin(here(), facts, tools, vec![Asker::Window], move || woke.send(()).unwrap());
    wakes.recv_timeout(Duration::from_secs(60)).expect("the check is done");
    match checks.take(Instant::now()) {
        Ok((report, running)) if matches!(running.askers[..], [Asker::Window]) => report,
        _ => panic!("no report"),
    }
}

fn codes(report: &Report) -> Vec<&'static str> {
    report.findings.iter().map(|finding| finding.fault.code()).collect()
}

fn file(name: &str, kind: FileKind, known: Known) -> FileUse {
    FileUse {
        path: PathBuf::from("/nowhere").join(name),
        name: name.to_owned(),
        kind,
        known,
        looked: None,
        goto: Goto::Item(0, None),
        list: None,
    }
}

fn song(title: &str, words: &str) -> Arc<Presentation> {
    Arc::new(sp_model::parse_song_text(title, words))
}

fn deck(item: usize, song: &Arc<Presentation>) -> DeckUse {
    let theme = Arc::new(Theme::builtin());
    DeckUse {
        goto: Goto::Item(item, None),
        own: true,
        name: song.title.clone(),
        deck: Deck::Song(song.clone()),
        theme,
        version: None,
        screen: None,
        last_row: None,
    }
}

fn too_long() -> String {
    "Verse 1\nWords\n\nVerse 2\n".to_owned() + &"More words than any slide has room for\n".repeat(60)
}

#[test]
fn a_computer_where_all_is_well_is_all_good_and_says_what_it_looked_at() {
    let facts = Facts {
        files: vec![file("a.png", FileKind::Picture, Known::Nothing)],
        decks: vec![deck(0, &song("Short", "Verse 1\nAmazing grace"))],
        ..seen()
    };
    let report = checked(facts, well());
    assert_eq!(codes(&report), [""; 0]);
    assert_eq!(report.unchecked, []);
    assert_eq!(report.headline(), "All good");
    assert!(report.all_good() && report.at.is_some());
    assert!(Area::ALL.iter().all(|area| report.checked.iter().any(|(seen, _)| seen == area)));
}

/// Each fault of the computer is found, and only it.
#[test]
fn each_fault_of_the_computer_is_found_alone() {
    let named = || Some("Speakers".to_owned());
    let place = |code: &str| if code.contains("sound") { Goto::SoundSettings } else { Goto::Folder };
    let cases: Vec<(&str, Tools)> = vec![
        ("cant_save", Tools { save: Box::new(|| Err("No.".to_owned())), ..well() }),
        ("disk_full", Tools { free: Box::new(|| Some(500 << 20)), ..well() }),
        ("disk_low", Tools { free: Box::new(|| Some(3 << 30)), ..well() }),
        ("no_sound_output", Tools { sound: Box::new(|| Sound::None), ..well() }),
        ("sound_muted", Tools { sound: Box::new(move || Sound::Muted { output: named() }), ..well() }),
        ("sound_down", Tools { sound: Box::new(|| Sound::Down { output: None }), ..well() }),
        ("sound_low", Tools { sound: Box::new(|| Sound::Low { output: None, percent: 1 }), ..well() }),
    ];
    for (code, tools) in cases {
        let report = checked(seen(), tools);
        assert_eq!(codes(&report), [code]);
        assert_eq!(report.findings[0].goto, place(code), "{code}: where it is put right");
        not_good(&report, code);
    }
}

/// The rule itself: an area nothing was said of is not checked, whichever it is, and one with
/// something unchecked isn't good for what else was seen of it.
#[test]
fn an_area_is_good_only_with_something_seen_and_nothing_left_open() {
    for area in Area::ALL {
        let all = || Area::ALL.iter().map(|area| (*area, area.name().to_owned()));
        let silent = Report { checked: all().filter(|(seen, _)| seen != area).collect(), ..Report::default() };
        assert_eq!(silent.verdict(*area), Verdict::NotChecked);
        assert_eq!(silent.not_checked(), [Unchecked::NotLooked { area: *area }]);
        assert_eq!(silent.headline(), "Nothing wrong found, but 1 thing couldn't be checked");
        not_good(&silent, area.code());
        let late = Unchecked::TooLong { area: *area };
        let open = Report { checked: all().collect(), unchecked: vec![late.clone()], ..Report::default() };
        assert_eq!(open.not_checked(), [late]);
        not_good(&open, area.code());
    }
    not_good(&Report::default(), "nothing at all");
}

/// What the computer keeps to itself is said, and never good: no
/// word of the sound, no word of the room on the disk, no list of the fonts, and a camera it
/// doesn't tell of, or asks about just now.
#[test]
fn what_the_computer_does_not_say_is_never_good() {
    let camera = || Some(("Camera 1".to_owned(), Goto::Item(0, None)));
    let short = || deck(0, &song("Short", "Verse 1\nAmazing grace"));
    let cases: Vec<(&str, Facts, Tools)> = vec![
        ("sound", seen(), Tools { sound: Box::new(|| Sound::Unknown("busy".to_owned())), ..well() }),
        ("disk_room", seen(), Tools { free: Box::new(|| None), ..well() }),
        ("fonts", Facts { fonts: Arc::default(), decks: vec![short()], ..seen() }, well()),
        // Said once, and not for each song.
        (
            "fonts",
            Facts { decks: vec![short(), short()], ..seen() },
            Tools { missing_fonts: Box::new(|_, _| None), ..well() },
        ),
        (
            "camera_access",
            Facts { camera: camera(), ..seen() },
            Tools { camera: Box::new(|| Access::Unknown), ..well() },
        ),
        (
            "camera_asking",
            Facts { camera: camera(), ..seen() },
            Tools { camera: Box::new(|| Access::Asking), ..well() },
        ),
    ];
    for (code, facts, tools) in cases {
        let report = checked(facts, tools);
        assert_eq!(codes(&report), [""; 0], "{code}");
        assert_eq!(report.not_checked().iter().map(Unchecked::code).collect::<Vec<_>>(), [code]);
        assert_eq!(report.headline(), "Nothing wrong found, but 1 thing couldn't be checked");
        not_good(&report, code);
    }
}

/// A camera that isn't allowed, or was never asked about, is said now and not when it goes on the
/// screens; with no camera in the playlist nobody asks.
#[test]
fn a_camera_not_allowed_yet_is_found_at_the_calm_moment() {
    for (access, code, goto) in [
        (Access::NotAsked, "camera_not_asked", Goto::AskForCamera),
        (Access::Refused, "camera_refused", Goto::CameraSettings),
        (Access::Restricted, "camera_restricted", Goto::Item(3, None)),
    ] {
        let tools = || Tools { camera: Box::new(move || access), ..well() };
        let facts = Facts { camera: Some(("Camera 1".to_owned(), Goto::Item(3, None))), ..seen() };
        let report = checked(facts, tools());
        assert_eq!(codes(&report), [code]);
        assert_eq!(report.findings[0].goto, goto);
        not_good(&report, code);
        assert!(checked(seen(), tools()).all_good());
    }
}

/// Words that fit on the main screen and not on the stream's lower third, or on the stage; and a
/// font that isn't here.
#[test]
fn words_are_measured_on_every_screen_and_their_fonts_looked_for() {
    let four = song(
        "Four",
        "Verse 1\nAmazing grace how sweet the sound\nThat saved a soul like me\nI once was lost\nBut now am found",
    );
    let squeezed = |theme: &mut Theme| {
        for style in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
            (style.rect.h, style.min_size) = (60.0, 60.0);
        }
    };
    let mut strip = Theme { id: Uuid::new_v4(), ..Theme::builtin() };
    squeezed(&mut strip);
    let on_stream = DeckUse { theme: Arc::new(strip), screen: Some("Stream".to_owned()), ..deck(0, &four) };
    let report = checked(Facts { decks: vec![on_stream, deck(0, &four)], ..seen() }, well());
    assert_eq!(codes(&report), ["words_dont_fit_screen"]);
    not_good(&report, "a lower third");

    let mut layout = crate::stage::builtin_layouts().remove(0);
    let stages = |layout: &sp_model::ThemeTemplate| vec![("Stage".to_owned(), layout.clone())];
    let report = checked(Facts { decks: vec![deck(0, &four)], stages: stages(&layout), ..seen() }, well());
    assert_eq!(codes(&report), [""; 0], "a usual stage layout has room for a usual slide");
    layout.objects = crate::stage::objects(&layout).into_owned();
    for object in &mut layout.objects {
        if let Some(frame) = &mut object.frame {
            frame.h = 12.0;
        }
    }
    let report = checked(Facts { decks: vec![deck(0, &four)], stages: stages(&layout), ..seen() }, well());
    assert_eq!(codes(&report), ["words_dont_fit_screen"]);
    not_good(&report, "the stage");

    let fonts = Arc::new(vec!["Another".to_owned()]);
    let report = checked(Facts { decks: vec![deck(0, &four), deck(1, &four)], fonts, ..seen() }, well());
    assert_eq!(codes(&report), ["font_missing"], "once for each font");
    not_good(&report, "a font that isn't here");
}

#[test]
fn each_fault_of_a_file_is_found_and_a_video_nobody_looked_at_is_said_unchecked() {
    use FileKind::{Picture, Video};
    let said = |state: FileState, kind, known: Known| {
        let facts = Facts { files: vec![file("a", kind, known)], ..seen() };
        let report = checked(facts, Tools { file: Box::new(move |_, _, _| state), ..well() });
        (codes(&report), report.unchecked.iter().map(Unchecked::code).collect::<Vec<_>>())
    };
    let why = || "Convert it.".to_owned();
    assert_eq!(said(FileState::Broken, FileKind::Sound, Known::Nothing), (vec!["sound_cant_play"], vec![]));
    assert_eq!(said(FileState::Good, Picture, Known::Nothing), (vec![], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Yes)), (vec![], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Unknown)), (vec![], vec!["videos"]));
    assert_eq!(said(FileState::Missing, Picture, Known::Nothing), (vec!["file_missing"], vec![]));
    assert_eq!(said(FileState::Broken, Picture, Known::Nothing), (vec!["file_unreadable"], vec![]));
    assert_eq!(said(FileState::Good, Picture, Known::Unreadable), (vec!["file_unreadable"], vec![]));
    assert_eq!(said(FileState::Cut, Picture, Known::Nothing), (vec!["picture_cut"], vec![]));
    assert_eq!(said(FileState::InCloud, Video, Known::Video(Plays::Unknown)), (vec!["file_in_cloud"], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::No(why()))), (vec!["video_cant_play"], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Poorly(why()))), (vec!["video_poor"], vec![]));
    // Missing goes first: what was known of the video no longer matters.
    assert_eq!(said(FileState::Missing, Video, Known::Video(Plays::No(why()))), (vec!["file_missing"], vec![]));
}

/// An output that never tells its level is there: a church with one still hears "All good", with
/// the words to listen.
#[test]
fn a_sound_output_that_never_tells_its_level_is_named_and_leaves_all_good() {
    for output in [Some("HDMI".to_owned()), None] {
        let report =
            checked(seen(), Tools { sound: Box::new(move || Sound::Untold { output: output.clone() }), ..well() });
        assert_eq!(report.headline(), "All good");
        assert!(report.checked.iter().any(|(area, words)| *area == Area::Sound && words.ends_with("and listen")));
    }
}

/// A file that is still being copied is never good, nor said to be bad, whichever kind it is: one
/// that changed a moment ago, one the media bin knows of, and one that grows while the check runs.
#[test]
fn a_file_still_being_copied_is_never_good() {
    let folder = crate::test_folder::folder().join(format!("sp-ready-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    for kind in [FileKind::Picture, FileKind::Video, FileKind::Sound, FileKind::OtherSound] {
        for (known, lately, grows) in
            [(Known::Nothing, true, false), (Known::Copying, false, false), (Known::Nothing, false, true)]
        {
            let path = folder.join(format!("{kind:?}"));
            std::fs::write(&path, b"half").unwrap();
            let known =
                if known == Known::Nothing && kind == FileKind::Video { Known::Video(Plays::Yes) } else { known };
            let what = format!("{kind:?}, {known:?}, lately {lately}, grows {grows}");
            let tools = Tools {
                file: Box::new(move |path, _, _| {
                    if grows {
                        std::fs::write(path, b"half and the rest").unwrap();
                        return FileState::Good;
                    }
                    FileState::Broken
                }),
                copying: Box::new(move |_| lately),
                ..well()
            };
            let file = FileUse { path, ..file("a", kind, known) };
            let report = checked(Facts { files: vec![file], ..seen() }, tools);
            assert_eq!(codes(&report), [""; 0], "{what}");
            assert_eq!(report.unchecked, [Unchecked::Copying { name: "a".to_owned(), count: 1 }], "{what}");
            not_good(&report, &what);
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Without FFmpeg a video is said to need it, whatever the media bin made of it, and it is looked
/// for once for each kind of video; one lost and back is looked at anew.
#[test]
fn a_video_that_needs_ffmpeg_is_known_on_the_checks_own_thread() {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let tools = Tools {
        needs_ffmpeg: Box::new(move |path| {
            count.fetch_add(1, Ordering::SeqCst);
            assert_eq!(std::thread::current().name(), Some("ready check"));
            path.extension().is_some_and(|ending| ending == "mkv")
        }),
        ..well()
    };
    let files = vec![
        file("a.mkv", FileKind::Video, Known::Unreadable),
        file("b.mkv", FileKind::Video, Known::Video(Plays::Unknown)),
        file("c.mp4", FileKind::Video, Known::Missing),
    ];
    let report = checked(Facts { files, ..seen() }, tools);
    assert_eq!(codes(&report), ["video_cant_play", "video_cant_play"]);
    assert_eq!(report.unchecked, [Unchecked::Videos { count: 1 }]);
    assert_eq!(asked.load(Ordering::SeqCst), 2, "once for each kind");
}

/// A track of an audio playlist that isn't shown is looked for, and one that is gone is no more
/// than a thing to look at.
#[test]
fn a_track_gone_from_another_audio_playlist_is_told_with_its_playlist() {
    for state in [FileState::Missing, FileState::Broken] {
        let track =
            FileUse { list: Some("Christmas".to_owned()), ..file("a.mp3", FileKind::OtherSound, Known::Nothing) };
        let report =
            checked(Facts { files: vec![track], ..seen() }, Tools { file: Box::new(move |_, _, _| state), ..well() });
        assert_eq!(codes(&report), ["other_music"]);
        assert_eq!(report.headline(), "1 thing to look at");
        assert!(report.findings[0].fault.text().contains("“Christmas”"));
    }
}

/// `ready` tells nobody what their other commands are kept from: an assistant no name of a room, a
/// camera or an input, nor that there is a switcher; a page no name of a room. Nor is anything
/// left out as if it were good.
#[test]
fn a_reply_tells_no_more_than_its_reader_may_ask_for() {
    let named = |name: &str| name.to_owned();
    let input = |fault| Finding { fault, goto: Goto::Item(0, None) };
    let gear = |fault| Finding { fault, goto: Goto::Again };
    let report = |findings: Vec<Finding>, unchecked: Vec<Unchecked>| Report { findings, unchecked, ..seen().report };
    let all = report(
        vec![
            gear(Fault::RoomNotConnected { name: named("Overflow") }),
            gear(Fault::RoomLacks { name: named("Overflow") }),
            gear(Fault::SwitcherOff),
            input(Fault::InputGone { name: named("Pulpit") }),
            input(Fault::NdiMissing { name: named("Pulpit") }),
            input(Fault::CameraRefused { name: named("Pulpit") }),
            input(Fault::CameraRestricted { name: named("Pulpit") }),
            input(Fault::CameraNotAsked { name: named("Pulpit") }),
        ],
        vec![
            Unchecked::RoomDisplay { name: named("Overflow") },
            Unchecked::RoomLetGo { name: named("Overflow") },
            Unchecked::InputNotLooked { name: named("Pulpit") },
            Unchecked::InputPicture { name: named("Pulpit") },
        ],
    );
    let told = |report: &Report, reader| {
        let reply = report.reply(reader);
        format!("{}{}", reply.text, reply.data).to_lowercase()
    };
    let everything = told(&all, Reader::Computer);
    assert!(["overflow", "pulpit", "switcher"].iter().all(|word| everything.contains(word)));
    let page = told(&all, Reader::Page);
    assert!(!page.contains("overflow") && page.contains("pulpit") && page.contains("switcher"), "{page}");
    let assistant = told(&all, Reader::Assistant);
    for word in ["overflow", "pulpit", "switcher", "room"] {
        assert!(!assistant.replace("disk_room", "").contains(word), "{word}: {assistant}");
    }
    // A program paired to read, and a key of a Stream Deck, are told the same; a page and a device
    // that runs the show are told more.
    use crate::remote::policy::{Role, Via};
    for from in [(Role::Read, Via::Paired), (Role::Control, Via::Deck), (Role::Buttons, Via::Deck)] {
        assert_eq!(Reader::of(false, Some(from)), Reader::Program, "{from:?}");
    }
    for from in [(Role::Control, Via::Password), (Role::Control, Via::Paired)] {
        assert_eq!(Reader::of(false, Some(from)), Reader::Page, "{from:?}");
        assert_eq!(Reader::of(true, Some(from)), Reader::Assistant);
    }
    assert_eq!(Reader::of(false, None), Reader::Computer);
    assert_eq!(all.told_to(Reader::Program), all.told_to(Reader::Assistant));
    // The switcher off, or a room: an assistant can't tell which, and doesn't hear that all is good.
    let one = |fault| report(vec![gear(fault)], vec![]);
    let switcher = one(Fault::SwitcherOff);
    let room = one(Fault::RoomNotConnected { name: named("Overflow") });
    assert_eq!(told(&switcher, Reader::Assistant), told(&room, Reader::Assistant));
    not_good(&switcher.told_to(Reader::Assistant), "a switcher that is off");
}

/// A long passage is measured in the slides the window splits it into, so it fits. Where it can't,
/// it isn't told to be shortened, and its key goes to the box: in the theme, or on the Stage tab.
#[test]
fn a_long_passage_is_measured_as_it_is_split_and_told_what_a_passage_can_do() {
    let theme = Arc::new(Theme::builtin());
    let mut state = crate::home::HomeState::default();
    state.bible.template = Some(sp_model::BIBLE_TEMPLATE);
    let saved = crate::service::SavedPassage {
        lookup: "Psalm 119:1-24".to_owned(),
        numbering: None,
        counted_by: None,
        rows: vec![crate::service::SavedRow {
            bible: "kjv".to_owned(),
            verse: Some("primary".to_owned()),
            reference: Some("reference".to_owned()),
        }],
        show_verse_numbers: false,
        break_on_new_verse: false,
        display_translation: false,
        reference_style: "verse".to_owned(),
        show_with: None,
    };
    let passage = |state: &crate::home::HomeState, theme: &Arc<Theme>, screen: Option<&str>| DeckUse {
        goto: Goto::Item(0, None),
        own: true,
        name: "Psalm 119:1-24".to_owned(),
        deck: Deck::Passage(Box::new(state.bible.passage_to_make(&saved))),
        theme: theme.clone(),
        version: None,
        screen: screen.map(str::to_owned),
        last_row: None,
    };
    let slides = |report: &Report| {
        let (_, words) = report.checked.iter().find(|(area, _)| *area == Area::Words).expect("looked at");
        words.chars().filter(char::is_ascii_digit).collect::<String>().parse::<usize>().unwrap()
    };

    // Nothing splits it here: one slide, with far too much on it.
    let report = checked(Facts { decks: vec![passage(&state, &theme, None)], ..seen() }, well());
    assert_eq!((codes(&report), slides(&report)), (vec!["passage_doesnt_fit"], 1));
    assert_eq!(report.findings[0].goto, Goto::Theme(theme.id));
    let said = report.findings[0].fault.text();
    assert!(said.contains("slide 1") && said.contains("Bible template") && !said.contains("horten"), "{said}");
    not_good(&report, "a passage that doesn't fit");

    // As the app runs it is split, by the theme it is shown in.
    state.bible.splits = crate::passage_split::Splits::starting(&theme, &egui::Context::default());
    let report = checked(Facts { decks: vec![passage(&state, &theme, None)], ..seen() }, well());
    assert_eq!(codes(&report), [""; 0]);
    let split = slides(&report);
    assert!(split > 2, "{split}");

    // For a last row that needs larger words, in the slides the window has then; and what was
    // found before is taken back.
    let before = Facts { decks: vec![passage(&state, &theme, None)], ..seen() }.basis();
    state.bible.splits.set_letters(Some(theme.templates[theme.bible_template_index()].boxes[0].size));
    let facts = Facts { decks: vec![passage(&state, &theme, None)], ..seen() };
    assert!(before != facts.basis());
    let larger = slides(&checked(facts, well()));
    assert!(larger > split, "{larger} {split}");
    let window = |state: &mut crate::home::HomeState| {
        let began = Instant::now();
        loop {
            let (made, missed) = state.bible.item_made(&saved, true).expect("made");
            if !missed {
                break made.slides;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "the split never came");
        }
    };
    assert_eq!(larger, window(&mut state).slide_count());

    // So are they, word for word, where the last row needs less than the full size: a 75-inch TV
    // at 10 m.
    let picture = sp_model::PictureSize::Diagonal(75.0 * 0.0254);
    let hall = sp_model::LastRow { picture, distance: 10.0 };
    state.bible.splits.set_letters(hall.letter_height((1920, 1080), sp_model::Placing::Whole));
    let to_make = state.bible.passage_to_make(&saved);
    let (mut fonts, mut go_on) = (sp_render::Fonts::new(), || true);
    let by = to_make.splitting_by.as_ref().expect("split");
    let mut asking = crate::passage_split::Asking::measuring_while(&mut fonts, by, &mut go_on);
    let check = to_make.make(&mut Default::default(), &mut asking).expect("made");
    let said = |deck: &sp_model::Presentation| -> Vec<(String, Option<String>)> {
        let words = |slide: &sp_model::Slide| slide.text_for(&sp_model::Role::primary()).map(str::to_owned);
        deck.slides().map(|(group, slide)| (group.name.clone(), words(slide))).collect()
    };
    assert_eq!(said(&check), said(&window(&mut state)));
    // And the last row reads them all: nothing is said of slides split for it.
    let report = checked(Facts { decks: vec![passage(&state, &theme, None)], ..seen() }, bundled());
    assert_eq!(codes(&report), [""; 0]);

    // Words it can't read at the template's full size, and a box too narrow for a word at the size
    // it needs, are no cut's to cure: said once, of the theme, however many verses and passages.
    let mut narrow = Theme::builtin();
    let at = narrow.bible_template_index();
    narrow.templates[at].boxes.iter_mut().for_each(|style| (style.rect.w, style.min_size) = (260.0, 20.0));
    for (theme, distance) in [(theme.clone(), 15.0), (Arc::new(narrow), 10.0)] {
        let mut state = crate::home::HomeState::default();
        state.bible.template = Some(sp_model::BIBLE_TEMPLATE);
        state.bible.splits = crate::passage_split::Splits::starting(&theme, &egui::Context::default());
        state.bible.splits.set_letters(a_tv(distance));
        let decks = vec![passage(&state, &theme, None), passage(&state, &theme, None)];
        let report = checked(Facts { decks, ..seen() }, bundled());
        assert_eq!(codes(&report), ["theme_too_small"], "{distance} m");
        assert_eq!(report.findings[0].goto, Goto::Theme(theme.id));
        assert!(report.findings[0].fault.text().contains("Bible template"), "{}", report.findings[0].fault.text());
    }
    // As it is today: shown in a version of the theme with a lower box, words made small by it are
    // missed, for passages are split by the usual template. Words too small in full are seen there too.
    for (low, found) in [(true, vec![]), (false, vec!["theme_too_small"])] {
        let mut theme = Theme::builtin();
        let mut template = theme.templates[theme.bible_template_index()].clone();
        template.id = Uuid::new_v4();
        for style in &mut template.boxes {
            style.min_size = 1.0;
            if low { style.rect.h = 90.0 } else { style.size = 40.0 }
        }
        let version = sp_model::ThemeVersion { id: Uuid::new_v4(), name: "Low".to_owned(), templates: vec![template] };
        let shown_in = Some(version.id);
        theme.versions.push(version);
        let theme = Arc::new(theme);
        state.bible.splits = crate::passage_split::Splits::starting(&theme, &egui::Context::default());
        state.bible.splits.set_letters(a_tv(10.0));
        let deck = DeckUse { version: shown_in, ..passage(&state, &theme, None) };
        assert_eq!(codes(&checked(Facts { decks: vec![deck], ..seen() }, bundled())), found);
    }
    state.bible.splits = crate::passage_split::Splits::starting(&theme, &egui::Context::default());

    // A screen with a theme of its own, and the stage, show those same slides.
    let mut strip = Theme { id: Uuid::new_v4(), ..Theme::builtin() };
    for style in strip.templates.iter_mut().flat_map(|template| &mut template.boxes) {
        (style.rect.h, style.min_size) = (60.0, 60.0);
    }
    let strip = Arc::new(strip);
    let mut layout = crate::stage::builtin_layouts().remove(0);
    layout.objects = crate::stage::objects(&layout).into_owned();
    layout.objects.iter_mut().filter_map(|object| object.frame.as_mut()).for_each(|frame| frame.h = 12.0);
    let decks = vec![passage(&state, &strip, Some("Stream")), passage(&state, &theme, None)];
    let report = checked(Facts { decks, stages: vec![("Stage".to_owned(), layout)], ..seen() }, well());
    assert_eq!(codes(&report), ["passage_doesnt_fit_screen"; 2]);
    assert_eq!(slides(&report), split, "made once");
    let [stream, stage] = [0, 1].map(|at| &report.findings[at]);
    assert_eq!((stream.goto, stage.goto), (Goto::Theme(strip.id), Goto::Stage));
    assert!(stream.fault.text().contains("that screen's theme"), "{}", stream.fault.text());
    assert!(stage.fault.text().contains("stage layout"), "{}", stage.fault.text());
}

/// A slide is called by the number its tile has: its place in the order sung.
#[test]
fn a_slide_is_named_by_the_number_on_its_tile() {
    let mut song = sp_model::parse_song_text(
        "Hymn",
        &format!("[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Chorus]\n{}", "Long words\n".repeat(60)),
    );
    let chorus = song.slide_count() - 1;
    let order: Vec<_> = [0, 2, 1].map(|at| song.groups[at].id).to_vec();
    let arrangement = sp_model::Arrangement { id: Uuid::new_v4(), name: "Sung".to_owned(), groups: order, auto: false };
    song.arrangement = Some(arrangement.id);
    song.arrangements.push(arrangement);
    let report = checked(Facts { decks: vec![deck(0, &Arc::new(song))], ..seen() }, well());
    let Fault::WordsTooLong { slides, .. } = &report.findings[0].fault else { panic!("{:?}", report.findings) };
    assert_eq!(slides[0], 2, "the second tile");
    assert!(matches!(report.findings[0].goto, Goto::Item(0, Some(at)) if at <= chorus && at >= 2), "that very slide");
}

/// Under an arrangement the key goes to the slide with the lowest number named, wherever the song
/// has it written.
#[test]
fn the_key_opens_the_first_slide_named_as_it_is_sung() {
    let mut song = (*of_lines("Hymn", &[8, 4, 8])).clone();
    let order = [2, 1, 0].map(|at| song.groups[at].id).to_vec();
    let arrangement = sp_model::Arrangement { id: Uuid::new_v4(), name: "Sung".to_owned(), groups: order, auto: false };
    song.arrangement = Some(arrangement.id);
    song.arrangements.push(arrangement);
    let report = in_hall(vec![asked(&Arc::new(song), a_tv(10.0))]);
    let [finding] = report.findings.as_slice() else { panic!("{:?}", report.findings) };
    assert!(finding.fault.text().contains("slides 1 and 3 are"), "{}", finding.fault.text());
    assert_eq!(finding.goto, Goto::Item(0, Some(2)), "the slide sung first is written last");
}

#[test]
fn words_that_dont_fit_are_found_with_their_slide_and_a_song_twice_is_measured_once() {
    let long = song("Long", &too_long());
    let short = song("Short", "Verse 1\nAmazing grace");
    let facts = Facts { decks: vec![deck(0, &short), deck(1, &long), deck(2, &long)], ..seen() };
    let report = checked(facts, well());
    let [finding] = report.findings.as_slice() else { panic!("{:?}", report.findings) };
    let Fault::WordsTooLong { name, slides } = &finding.fault else { panic!("{finding:?}") };
    assert_eq!(name, "Long");
    assert_eq!(finding.goto, Goto::Item(1, Some(slides[0] - 1)), "the key goes to that very slide");
    // A slide switched off isn't shown, so it isn't measured.
    let mut off = (*long).clone();
    for slide in off.groups.iter_mut().flat_map(|group| &mut group.slides) {
        slide.enabled = false;
    }
    let report = checked(Facts { decks: vec![deck(0, &Arc::new(off))], ..seen() }, well());
    assert_eq!(codes(&report), [""; 0]);
}

fn state_of(path: &Path, kind: FileKind) -> FileState {
    look_at_file(path, kind, &Wanted::default())
}

/// A song in two languages is found when only the second one's words don't fit.
#[test]
fn the_second_languages_words_are_measured_too() {
    let with = |second: &str| {
        let mut song = (*song("Two", "Verse 1\nAmazing grace")).clone();
        let slide = &mut song.groups[0].slides[0];
        slide.objects.push(sp_model::Object::text(sp_model::Role::translation(), second));
        let report = checked(Facts { decks: vec![deck(0, &Arc::new(song))], ..seen() }, well());
        codes(&report)
    };
    assert_eq!(with("О, благодать"), [""; 0]);
    assert_eq!(with(&"О, благодать, спасён тобой я из пучины бед\n".repeat(40)), ["words_dont_fit"]);
}

/// The real look at files: good, cut short, empty, not a picture, and gone.
#[test]
fn real_files_are_opened_and_a_bad_one_is_known() {
    let folder = crate::test_folder::folder().join(format!("sp-ready-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let good = folder.join("good.png");
    let dots = |x: u32, y: u32| image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8]);
    image::RgbImage::from_fn(400, 300, dots).save(&good).unwrap();
    let bytes = std::fs::read(&good).unwrap();
    let good_photo = folder.join("good.jpg");
    image::RgbImage::from_fn(400, 300, dots).save(&good_photo).unwrap();
    let photo = std::fs::read(&good_photo).unwrap();
    let put = |name: &str, bytes: &[u8]| {
        std::fs::write(folder.join(name), bytes).unwrap();
        folder.join(name)
    };
    let cut = put("cut.png", &bytes[..bytes.len() / 2]);
    let empty = put("empty.mp4", b"");
    let words = put("words.jpg", b"This is no picture at all, only words.");
    let video = put("video.mp4", b"some bytes of a video");
    assert_eq!(state_of(&good, FileKind::Picture), FileState::Good);
    // Half a PNG is shown on a Mac, whose own reader draws what there is. The app's decoder, the only
    // one elsewhere, refuses it: nothing of it is shown there, so it is broken and not only cut.
    let half = if cfg!(target_os = "macos") { FileState::Cut } else { FileState::Broken };
    assert_eq!(state_of(&cut, FileKind::Picture), half);
    let ours = |path: &Path| crate::picture_reading::decode_file(path, 64, &Default::default()).is_ok();
    assert!(ours(&good) && !ours(&cut), "the app's own decoder, on a Mac too");
    // Half a JPEG is shown everywhere, and its file doesn't say that it is cut (many a good one has no
    // end mark): neither this check nor the media bin can tell it from a whole one.
    assert_eq!(state_of(&good_photo, FileKind::Picture), FileState::Good);
    let cut_photo = put("cut.jpg", &photo[..photo.len() / 2]);
    assert_eq!(state_of(&cut_photo, FileKind::Picture), FileState::Good);
    assert!(ours(&cut_photo));
    // With not a row of it, nothing is shown.
    assert_eq!(state_of(&put("head.png", &bytes[..40]), FileKind::Picture), FileState::Broken);
    assert_eq!(state_of(&words, FileKind::Picture), FileState::Broken);
    assert_eq!(state_of(&empty, FileKind::Video), FileState::Broken);
    assert_eq!(state_of(&video, FileKind::Video), FileState::Good);
    // A picture whose kind the app's own decoders leave to others, and a sound file with no sound.
    let heic = put("notes.heic", b"ftypheic and nothing after it");
    let tiff = put("scan.tiff", b"II*\0 and nothing after it");
    let sound = put("song.mp3", b"This is no music at all, only words.");
    for bad in [&heic, &tiff] {
        assert_eq!(state_of(bad, FileKind::Picture), FileState::Broken, "{bad:?}");
    }
    assert_eq!(state_of(&sound, FileKind::Sound), FileState::Broken);
    let mut wav =
        b"RIFF\x24\x10\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\0\x10\0\0".to_vec();
    wav.resize(wav.len() + 4096, 7);
    assert_eq!(state_of(&put("tone.wav", &wav), FileKind::Sound), FileState::Good);
    assert_eq!(state_of(&folder.join("gone.png"), FileKind::Picture), FileState::Missing);
    assert_eq!(state_of(&folder, FileKind::Picture), FileState::Broken, "a folder in its place");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// What the media bin found of a video holds for the file it looked at. Another saved under the same name
/// hasn't been looked at, whatever was said of the first, and the bin is to look again.
#[test]
fn a_video_saved_again_under_its_name_is_not_known_to_play() {
    let path = crate::test_folder::folder().join(format!("sp-ready-{}.mp4", Uuid::new_v4()));
    std::fs::write(&path, b"the first").unwrap();
    let looked = Stamp::of(&path);
    assert!(looked.is_some());
    let check = |plays: Plays| {
        let video = FileUse { path: path.clone(), looked, ..file("a.mp4", FileKind::Video, Known::Video(plays)) };
        let mut checks = Checks::default();
        let (woke, wakes) = std::sync::mpsc::channel();
        let facts = Facts { files: vec![video], ..seen() };
        checks.begin(here(), facts, well(), vec![Asker::Window], move || woke.send(()).unwrap());
        wakes.recv_timeout(Duration::from_secs(60)).unwrap();
        let Ok((report, running)) = checks.take(Instant::now()) else { panic!("done") };
        let again = lock(&running.shared).saved_again.clone();
        (codes(&report), report.unchecked, again)
    };
    assert_eq!(check(Plays::Yes), (vec![], vec![], vec![]));
    std::fs::write(&path, b"another, and longer").unwrap();
    for plays in [Plays::Yes, Plays::Poorly("slow".to_owned()), Plays::No("no".to_owned())] {
        assert_eq!(check(plays), (vec![], vec![Unchecked::Videos { count: 1 }], vec![path.clone()]));
    }
    std::fs::remove_file(&path).unwrap();
}

/// Of a file that can't be shown, the check says what the media bin says when it is asked for, in every
/// language: they differ only in what to do.
#[test]
fn a_file_that_cannot_be_read_is_told_of_as_in_the_media_bin() {
    use crate::i18n::Language;
    for language in Language::ALL {
        crate::i18n::with_language(language, || {
            let said = Fault::FileBroken { name: "Sea".to_owned() }.text();
            let bin = crate::media::Unavailable::Unreadable.refusal("Sea");
            let first = |words: &str| words.split_once(". ").expect("two sentences").0.to_owned();
            assert_eq!(first(&said), first(&bin), "{language:?}");
        });
    }
}

/// A drive that never answers: the check ends at its limit and says so, and the next one doesn't
/// wait for the same drive again.
#[test]
fn a_drive_that_does_not_answer_leaves_the_files_unchecked_never_the_check_waiting() {
    let mut checks = Checks::default();
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = Mutex::new(held);
    let (at_it, reached) = std::sync::mpsc::channel();
    let tools = Tools {
        file: Box::new(move |_, _, _| {
            at_it.send(()).unwrap();
            let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(60));
            FileState::Good
        }),
        ..well()
    };
    let facts = || Facts { files: vec![file("a.png", FileKind::Picture, Known::Nothing)], ..seen() };
    checks.begin(here(), facts(), tools, vec![Asker::Window], || {});
    reached.recv_timeout(Duration::from_secs(60)).expect("it asks for the file");
    let Err(Some(until)) = checks.take(Instant::now()) else { panic!("not done, and not out of time") };
    let Ok((report, _)) = checks.take(until) else { panic!("out of time") };
    assert_eq!(report.unchecked, [Unchecked::FileSlow { name: "a.png".to_owned() }]);
    assert_eq!(codes(&report), [""; 0]);
    assert_eq!(report.headline(), "Nothing wrong found, but 1 thing couldn't be checked");
    not_good(&report, "a drive that doesn't answer");

    let (woke, wakes) = std::sync::mpsc::channel();
    checks.begin(here(), facts(), well(), vec![Asker::Window], move || woke.send(()).unwrap());
    wakes.recv_timeout(Duration::from_secs(60)).unwrap();
    let Ok((report, _)) = checks.take(Instant::now()) else { panic!("done") };
    assert_eq!(report.unchecked, [Unchecked::FilesWaiting]);
    release.send(()).unwrap();
}

#[test]
fn stop_ends_the_windows_check_at_its_next_step_and_leaves_a_commands() {
    let looked = Arc::new(AtomicUsize::new(0));
    let (go, gate) = std::sync::mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let (at_it, reached) = std::sync::mpsc::channel();
    let counted = looked.clone();
    let tools = Tools {
        file: Box::new(move |_, _, _| {
            counted.fetch_add(1, Ordering::SeqCst);
            at_it.send(()).unwrap();
            gate.lock().unwrap().recv_timeout(Duration::from_secs(60)).unwrap();
            FileState::Good
        }),
        ..well()
    };
    let files = ["a", "b", "c"].map(|name| file(name, FileKind::Picture, Known::Nothing)).to_vec();
    let mut checks = Checks::default();
    let (woke, wakes) = std::sync::mpsc::channel();
    checks.begin(here(), Facts { files, ..seen() }, tools, vec![Asker::Window], move || woke.send(()).unwrap());
    reached.recv_timeout(Duration::from_secs(60)).unwrap();
    checks.stop_window();
    assert!(checks.running.is_none() && !checks.for_window());
    go.send(()).unwrap();
    wakes.recv_timeout(Duration::from_secs(60)).unwrap();
    assert!(!checks.drive.load(Ordering::Acquire), "the files are free for the next check");
    assert_eq!(looked.load(Ordering::SeqCst), 1, "the files after it weren't looked at");

    checks.begin(here(), seen(), well(), vec![Asker::Command(Box::new(|_| {}), Reader::Computer)], || {});
    checks.stop_window();
    assert!(checks.running.is_some(), "closing the window leaves a command its answer");
}

/// Whoever asks again and again has one check at work, not one for each question: a question joins
/// the check that has only just begun, or the one that waits for the same playlist, and a check
/// for a command begins only after a rest. The window's stop leaves those who joined their
/// answer, and the window itself never waits for the rest.
#[test]
fn a_question_joins_a_check_and_the_next_one_waits_for_a_rest() {
    let command = || Asker::Command(Box::new(|_| {}), Reader::Page);
    let waiting = |checks: &Checks| checks.waiting.iter().map(|(_, askers)| askers.len()).collect::<Vec<_>>();
    let mut checks = Checks::default();
    checks.begin(here(), seen(), well(), vec![Asker::Window], || {});
    let began = checks.running.as_ref().unwrap().began;
    assert!(checks.just_begun(&here(), began).is_some_and(|basis| *basis == seen().basis()));
    let other = Place { at: 1, ..here() };
    assert!(checks.just_begun(&other, began).is_none(), "another playlist");
    assert!(checks.just_begun(&here(), began + JUST_BEGUN).is_none(), "it may have looked at the files already");

    assert!(checks.ask(here(), command(), true).is_ok());
    assert_eq!(waiting(&checks), [0; 0], "it joined the one running");
    for _ in 0..3 {
        assert!(checks.ask(here(), command(), false).is_ok());
    }
    assert!(checks.ask(other, command(), false).is_ok());
    assert_eq!(waiting(&checks), [3, 1]);

    checks.stop_window();
    assert!(!checks.for_window());
    let now = began + LIMIT;
    let Ok((_, done)) = checks.take(now) else { panic!("out of time") };
    assert_eq!(done.askers.len(), 1, "the one that joined has its answer");
    assert!(checks.next_up(now).is_none());
    assert_eq!(checks.resting(now), Some(now + REST_BETWEEN));
    checks.waiting.push_front((here(), vec![Asker::Window]));
    assert!(checks.next_up(now).is_some_and(|(_, askers)| askers[0].is_window()), "a person doesn't wait");
    assert!(checks.next_up(now).is_none());
    assert_eq!(checks.next_up(now + REST_BETWEEN).map(|(_, askers)| askers.len()), Some(3));

    let refused = (0..2 * MOST_ASKING).filter(|_| checks.ask(here(), command(), false).is_err()).count();
    assert_eq!(refused, MOST_ASKING + 1, "with the one for the other playlist, no more than so many wait");
}

/// The worst first, several of one kind in one line of the window, and all of them in the reply.
#[test]
fn the_worst_goes_first_and_many_of_a_kind_are_one_line() {
    let report = made_up("many").unwrap();
    let levels: Vec<Level> = report.findings.iter().map(|finding| finding.fault.level()).collect();
    assert!(levels.is_sorted(), "{levels:?}");
    let lines = report.lines();
    assert!(lines.iter().map(|line| line.level).is_sorted());
    let files: Vec<&str> = lines.iter().map(|line| line.text.as_str()).filter(|text| text.contains("where")).collect();
    assert_eq!(
        files,
        ["5 files aren't where they were, “Announcement 1.png” first. \
          Connect the drive or the computer they are on, or choose the files again."]
    );
    let reply = serde_json::to_value(report.data(&|text| text)).unwrap();
    let missing = reply["findings"].as_array().unwrap().iter().filter(|one| one["code"] == "file_missing").count();
    assert_eq!(missing, 5);
    assert_eq!(reply["all_good"], false);
    assert_eq!(reply["all_checked"], false);
}

/// `sp` has its data in English whatever the app speaks; a page has the app's language.
#[test]
fn the_data_is_in_english_for_sp_and_in_the_apps_language_for_a_page() {
    with_language(Language::Russian, || {
        let report = made_up("few").unwrap();
        let text = |page| {
            let reply = serde_json::to_value(report.reply(if page { Reader::Page } else { Reader::Computer })).unwrap();
            reply["data"]["findings"][0]["text"].as_str().unwrap().to_owned()
        };
        assert!(text(false).starts_with("The display for"), "{}", text(false));
        assert!(text(true).starts_with("Монитор для"), "{}", text(true));
    });
}

/// A playlist of 200 items with five slides each and 200 pictures, measured: a few seconds at
/// most, also while something is on the screens and the check rests half the time.
#[test]
fn a_playlist_of_200_items_takes_a_few_seconds_at_most() {
    let folder = crate::test_folder::folder().join(format!("sp-ready-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let words: String =
        (1..=5).map(|n| format!("Verse {n}\nAmazing grace how sweet the sound\nThat saved a soul\n\n")).collect();
    let facts = |live| Facts {
        files: (0..200)
            .map(|at| {
                let path = folder.join(format!("{at}.png"));
                if !path.exists() {
                    image::RgbImage::from_pixel(640, 360, image::Rgb([at as u8, 9, 9])).save(&path).unwrap();
                }
                FileUse {
                    path,
                    name: at.to_string(),
                    kind: FileKind::Picture,
                    known: Known::Nothing,
                    looked: None,
                    goto: Goto::Item(at, None),
                    list: None,
                }
            })
            .collect(),
        decks: (0..200).map(|at| deck(at, &song(&format!("Song {at}"), &words))).collect(),
        live,
        ..seen()
    };
    for live in [false, true] {
        let report = checked(facts(live), Tools { file: Box::new(look_at_file), ..well() });
        eprintln!("200 songs (1000 slides) and 200 pictures, live {live}: {:?}", report.took);
        assert_eq!(report.findings, []);
        assert_eq!(report.unchecked, [], "all of it within the time");
        assert!(report.took < if live { LIMIT_WHILE_LIVE } else { LIMIT }, "{:?}", report.took);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// What a 75-inch TV asks for with the last row so many metres away.
fn a_tv(distance: f32) -> Option<f32> {
    let picture = sp_model::PictureSize::Diagonal(75.0 * 0.0254);
    sp_model::LastRow { picture, distance }.letter_height((1920, 1080), sp_model::Placing::Whole)
}

/// The fonts that come with the app alone, so that words are as large on every computer.
fn bundled() -> Tools {
    Tools { fonts: Box::new(sp_render::Fonts::bundled_only), ..well() }
}

/// Slides of so many short lines each, one after another.
fn of_lines(title: &str, lines: &[usize]) -> Arc<Presentation> {
    let verse = |(at, lines): (usize, &usize)| format!("[Verse {}]\n{}", at + 1, "Amazing grace\n".repeat(*lines));
    let song = song(title, &lines.iter().enumerate().map(verse).collect::<Vec<_>>().join("\n"));
    assert_eq!(song.slide_count(), lines.len(), "a slide for each");
    song
}

fn asked(song: &Arc<Presentation>, letters: Option<f32>) -> DeckUse {
    DeckUse { last_row: letters, ..deck(0, song) }
}

fn in_hall(decks: Vec<DeckUse>) -> Report {
    checked(Facts { decks, ..seen() }, bundled())
}

/// At 10 m words must be 70 high: four lines are and eight aren't, said in one line for the song,
/// with a slide switched off passed over. With no measures the reply is what it always was.
#[test]
fn a_songs_slides_the_last_row_cant_read_are_named_in_one_line() {
    let song = of_lines("Grace", &[4, 8, 4, 8, 8]);
    let report = in_hall(vec![asked(&song, a_tv(10.0)), asked(&song, a_tv(10.0))]);
    let [finding] = report.findings.as_slice() else { panic!("{:?}", report.findings) };
    assert_eq!((finding.fault.code(), finding.fault.level()), ("hard_to_read", Level::Look));
    let said = finding.fault.text();
    assert!(said.contains("slides 2, 4 and 5 are hard to read from the last row"), "{said}");
    assert!(said.ends_with(" Put fewer lines on a slide."), "{said}");
    assert_eq!(finding.goto, Goto::Item(0, Some(1)));
    not_good(&report, "words the last row can't read");

    let mut off = (*song).clone();
    off.groups[1].slides[0].enabled = false;
    let report = in_hall(vec![asked(&Arc::new(off), a_tv(10.0))]);
    let said = report.findings[0].fault.text();
    assert!(said.contains("slides 4 and 5 are"), "{said}");

    // Two songs have a line each in the window; more have one, with their names and what to do.
    let songs = |titles: &[&str]| {
        let song = |(at, title): (usize, &&str)| DeckUse {
            goto: Goto::Item(at, None),
            ..asked(&of_lines(title, &[4, 8, 8]), a_tv(10.0))
        };
        in_hall(titles.iter().enumerate().map(song).collect())
    };
    let lines = songs(&["One", "Two"]).lines();
    assert!(lines.len() == 2 && lines.iter().all(|line| line.text.contains("slides 2 and 3 are")), "{lines:?}");
    let report = songs(&["One", "Two", "Three", "Four"]);
    let lines = report.lines();
    let [line] = lines.as_slice() else { panic!("{lines:?}") };
    let names = ["One", "Two", "Three", "Four"].map(crate::i18n::quoted);
    let all = format!(
        "4 items have slides that are hard to read from the last row: {}, {}, {} and {}.",
        names[0], names[1], names[2], names[3]
    ) + " Put fewer lines on a slide.";
    assert_eq!((line.text.as_str(), line.goto), (all.as_str(), Goto::Item(0, Some(1))));
    assert_eq!(report.reply(Reader::Computer).text.matches("slides 2 and 3 are").count(), 4, "`sp` has them all");

    // Of forty, the first eight; and where they need different things, what helps them all.
    let many = |cure: &dyn Fn(usize) -> Cure| {
        let fault = |at| Fault::HardToRead { name: format!("Song {at}"), slides: vec![2], cure: cure(at) };
        let findings = (1..=40).map(|at| Finding { fault: fault(at), goto: Goto::Item(at, Some(1)) }).collect();
        let lines = Report { findings, ..Report::default() }.lines();
        let [line] = lines.as_slice() else { panic!("{lines:?}") };
        line.text.clone()
    };
    let said = many(&|_| Cure::ShorterLines);
    assert!(said.starts_with("40 items have slides") && said.contains("Song 8") && !said.contains("Song 9"), "{said}");
    assert!(said.ends_with(" and 32 more. Break the long lines in two."), "{said}");
    let said = many(&|at| if at == 40 { Cure::FewerLines } else { Cure::ShorterLines });
    assert!(said.ends_with(" Put fewer lines on a slide, or break long lines in two."), "{said}");
    let said = many(&|at| if at == 40 { Cure::LargerWords } else { Cure::ShorterLines });
    assert!(said.ends_with(" break long lines in two, or make the words larger."), "{said}");

    let report = in_hall(vec![asked(&song, None)]);
    assert!(report.all_good(), "{:?}", report.findings);
    assert_eq!(codes(&in_hall(vec![asked(&song, a_tv(5.0))])), [""; 0], "a smaller room");
}

/// The report is taken back when a screen is given measures.
#[test]
fn a_last_row_given_or_moved_takes_the_report_back() {
    let song = of_lines("Grace", &[4]);
    let basis = |letters| Facts { decks: vec![asked(&song, letters)], ..seen() }.basis();
    assert!(basis(None) == basis(None) && basis(a_tv(10.0)) == basis(a_tv(10.0)));
    assert!(basis(None) != basis(a_tv(10.0)) && basis(a_tv(10.0)) != basis(a_tv(12.0)));
}

/// A second language that is too small at its full size is the theme's to mend: said once, and of no
/// song.
#[test]
fn words_the_theme_has_too_small_are_said_once_about_the_theme() {
    let two = |title: &str| {
        let mut song = (*of_lines(title, &[2, 2])).clone();
        for slide in song.groups.iter_mut().flat_map(|group| &mut group.slides) {
            slide.objects.push(sp_model::Object::text(sp_model::Role::translation(), "О, благодать"));
        }
        asked(&Arc::new(song), a_tv(10.0))
    };
    let report = in_hall(vec![two("One"), two("Two"), two("Three")]);
    assert_eq!(codes(&report), ["theme_too_small"]);
    let Finding { fault, goto } = &report.findings[0];
    assert_eq!((fault.level(), *goto), (Level::Look, Goto::Theme(Theme::builtin().id)));
    assert_eq!(fault.text(), "The second language is too small for the last row. Make it larger in the theme.");
    // Two themes are told apart by their names.
    let other = Arc::new(Theme { id: Uuid::new_v4(), name: "Evening".to_owned(), ..Theme::builtin() });
    let report = in_hall(vec![two("One"), DeckUse { theme: other.clone(), ..two("Two") }]);
    let said: Vec<String> = report.findings.iter().map(|finding| finding.fault.text()).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].ends_with(&format!("in the theme {}.", crate::i18n::quoted(&Theme::builtin().name))), "{said:?}");
    assert!(said[1].ends_with(&format!("in the theme {}.", crate::i18n::quoted("Evening"))), "{said:?}");
    assert_eq!(report.findings[1].goto, Goto::Theme(other.id));
    // Both languages where the hall is longer still, each once.
    let far = |title| DeckUse { last_row: a_tv(15.0), ..two(title) };
    assert_eq!(codes(&in_hall(vec![far("One"), far("Two")])), ["theme_too_small"; 2]);
}

/// Two lines as long as the box is wide are kept on one row each by smaller words: fewer lines help
/// nothing there, shorter ones do. A song with both kinds of slides is told of both.
#[test]
fn long_lines_are_told_apart_from_many() {
    let long = "Praise God, from whom all blessings flow, praise Him, all creatures here below";
    let cut = &long[..50];
    let report = |words: String| in_hall(vec![asked(&song("Doxology", &words), a_tv(12.0))]);
    let said = |report: Report| {
        let [finding] = report.findings.as_slice() else { panic!("{:?}", report.findings) };
        finding.fault.text()
    };
    let two = format!("[Verse 1]\n{cut}\n{cut}");
    let many = format!("[Verse 2]\n{}", "Praise God\n".repeat(8));
    assert!(
        said(report(two.clone())).ends_with("slide 1 is hard to read from the last row. Break the long lines in two.")
    );
    assert!(said(report(many.clone())).ends_with(" Put fewer lines on a slide."));
    let both = said(report(format!("{two}\n\n{many}")));
    assert!(both.ends_with(" Put fewer lines on a slide, or break long lines in two."), "{both}");
    // Words written as one line have no fewer lines to be put in.
    let one = format!("[Verse 3]\n{}", "Praise God from whom all blessings flow ".repeat(12).trim_end());
    let alone = said(report(one.clone()));
    assert!(alone.ends_with(" Put fewer words on a slide."), "{alone}");
    let all = said(report(format!("{two}\n\n{many}\n\n{one}")));
    assert!(all.ends_with(" Put fewer words on a slide, or break long lines in two."), "{all}");
    // What it says helps: the same words with each line broken in two.
    let (first, second) = cut.split_at(cut[..26].rfind(' ').expect("a space"));
    let broken = format!("[Verse 1]\n{first}\n{second}\n{first}\n{second}");
    assert_eq!(codes(&report(broken)), [""; 0]);
}

/// The verses of a third Bible are in a box of the template's own, and the room reads them too.
#[test]
fn a_verse_in_a_box_of_its_own_is_measured() {
    let role = sp_model::Role("es-verse".to_owned());
    let row = |bible: &str, verse: &str| crate::service::SavedRow {
        bible: bible.to_owned(),
        verse: Some(verse.to_owned()),
        reference: None,
    };
    let saved = crate::service::SavedPassage {
        lookup: "John 11:35".to_owned(),
        numbering: None,
        counted_by: None,
        rows: vec![row("kjv", "primary"), row("web", &role.0)],
        show_verse_numbers: false,
        break_on_new_verse: false,
        display_translation: false,
        reference_style: "verse".to_owned(),
        show_with: None,
    };
    for (size, found) in [(40.0, vec!["theme_too_small"]), (96.0, vec![])] {
        let mut theme = Theme::builtin();
        let at = theme.bible_template_index();
        let mut own = theme.templates[at].boxes[0].clone();
        (own.role, own.size, own.min_size, own.scaling) = (role.clone(), size, 20.0, sp_model::Scaling::TextDown);
        (own.rect.x, own.rect.w, own.rect.h) = (120.0, 1680.0, 300.0);
        theme.templates[at].boxes.push(own);
        let theme = Arc::new(theme);
        let mut state = crate::home::HomeState::default();
        state.bible.boxes = crate::home::layout_boxes(&theme, at);
        state.bible.template = Some(sp_model::BIBLE_TEMPLATE);
        state.bible.splits = crate::passage_split::Splits::starting(&theme, &egui::Context::default());
        state.bible.splits.set_letters(a_tv(10.0));
        let deck = DeckUse {
            goto: Goto::Item(0, None),
            own: true,
            name: "John 11:35".to_owned(),
            deck: Deck::Passage(Box::new(state.bible.passage_to_make(&saved))),
            theme,
            version: None,
            screen: None,
            last_row: None,
        };
        let report = in_hall(vec![deck]);
        assert_eq!(codes(&report), found, "at {size}");
        assert!(report.findings.iter().all(|finding| finding.fault.text().contains("Bible words")));
    }
}

/// The theme with its main words at another size.
fn sized(size: f32) -> Theme {
    let mut theme = Theme { id: Uuid::new_v4(), name: format!("Size {size}"), ..Theme::builtin() };
    for style in theme.templates.iter_mut().flat_map(|template| &mut template.boxes) {
        if style.role == sp_model::Role::primary() {
            style.size = size;
        }
    }
    theme
}

/// A theme whose full size is a little less than the last row needs gets its one line, not one for
/// every song whose words were made a step smaller to fit.
#[test]
fn a_theme_just_too_small_is_said_and_not_its_songs() {
    let theme = Arc::new(sized(68.0));
    let song = |title| DeckUse { theme: theme.clone(), ..asked(&of_lines(title, &[2, 7, 8]), a_tv(10.0)) };
    let report = in_hall(vec![song("One"), song("Two"), song("Three")]);
    assert_eq!(codes(&report), ["theme_too_small"], "{:?}", report.findings);
}

/// Words a theme has a box of their own for, as a copyright line, are no words the room reads along
/// with, along the bottom or elsewhere.
#[test]
fn a_copyright_line_in_a_box_of_its_own_is_passed_over() {
    let role = sp_model::Role("copyright".to_owned());
    for y in [1000.0, 60.0] {
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            let mut style =
                template.boxes.first().cloned().unwrap_or_else(|| Theme::builtin().templates[0].boxes[0].clone());
            (style.role, style.size, style.min_size) = (role.clone(), 30.0, 20.0);
            (style.rect.y, style.rect.h) = (y, 60.0);
            template.boxes.push(style);
        }
        let mut song = (*of_lines("Grace", &[2])).clone();
        song.groups[0].slides[0].objects.push(sp_model::Object::text(role.clone(), "Public domain"));
        let deck = DeckUse { theme: Arc::new(theme), ..asked(&Arc::new(song), a_tv(10.0)) };
        assert_eq!(codes(&in_hall(vec![deck])), [""; 0], "at {y}");
    }
}

/// The slides of a PowerPoint file, as they come in: the one with small words is named, and told
/// nothing of the theme, which doesn't give their size. Its footer, and a page that is a picture,
/// are passed over.
#[test]
fn a_powerpoint_files_words_are_measured_and_pictures_are_passed_over() {
    let mut save = |_: &[u8], _: &str, _: Option<[f32; 4]>| Ok(("picture.png".to_owned(), 2));
    let bytes = crate::pptx::tests::sample();
    let mut slides = crate::pptx::read(&bytes, "Sample.pptx", 300, &mut save, &|| false).expect("read").slides;
    // Where a deck's footer comes in.
    let footer = |y: f32| {
        let mut object = sp_model::Object::text(sp_model::Role::primary(), "Our Church, 2026");
        object.role = None;
        object.frame = Some(sp_model::SlideRect { x: 640.0, y, w: 640.0, h: 58.0 });
        if let sp_model::ObjectKind::Text { style, .. } = &mut object.kind {
            style.size = Some(24.0);
        }
        object
    };
    slides[0].objects.push(footer(1001.0));
    let mut made = (*of_lines("Sermon", &[1])).clone();
    made.groups[0].slides = slides;
    // (The file's own fonts aren't here, which is said too.)
    let hard = |made: &Presentation| {
        let mut found = in_hall(vec![asked(&Arc::new(made.clone()), a_tv(10.0))]).findings;
        found.retain(|finding| finding.fault.code() != "font_missing");
        let [finding] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!(finding.fault.code(), "hard_to_read");
        finding.fault.text()
    };
    // There is room for larger words in its box.
    let said = hard(&made);
    assert!(said.contains("slide 2 is hard to read") && said.ends_with(" Make the words larger."), "{said}");
    // In one no larger than its words, making them larger isn't all there is to do.
    let mut tight = made.clone();
    for object in &mut tight.groups[0].slides[1].objects {
        if let (sp_model::ObjectKind::Text { .. }, Some(frame)) = (&object.kind, &mut object.frame) {
            frame.h = 130.0;
        }
    }
    let said = hard(&tight);
    assert!(said.contains("slide 2 is hard to read") && said.contains("fewer lines on a slide, break"), "{said}");
    // The same words higher up are words like any other.
    made.groups[0].slides[0].objects.push(footer(500.0));
    let said = hard(&made);
    assert!(said.contains("slides 1 and 2"), "{said}");
}

/// `sp` is answered in English whatever the window speaks, the slides' numbers with it.
#[test]
fn slides_hard_to_read_are_said_in_the_windows_language_and_in_english_to_sp() {
    let fault = Fault::HardToRead { name: "Grace".to_owned(), slides: vec![2, 5], cure: Cure::ShorterLines };
    let said = with_language(Language::Russian, || fault.text());
    assert!(said.contains("слайды 2 и 5") && said.contains("с последнего ряда"), "{said}");
    let english = english_of(&said);
    assert!(english.contains("slides 2 and 5 are hard to read from the last row. Break the long"), "{english}");
}
