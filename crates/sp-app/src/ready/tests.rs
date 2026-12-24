use std::sync::atomic::AtomicUsize;

use super::*;

/// A computer where all is well.
fn well() -> Tools {
    Tools {
        file: Box::new(|_, _| FileState::Good),
        sound: Box::new(|| Sound::On { output: Some("Speakers".to_owned()) }),
        free: Box::new(|| Some(200 << 30)),
        save: Box::new(|| Ok(())),
        fonts: Box::new(sp_render::Fonts::new),
    }
}

/// The whole check on a thread of its own, as the app runs it, to its report.
fn checked(facts: Facts, tools: Tools) -> Report {
    let mut checks = Checks::default();
    let (woke, wakes) = std::sync::mpsc::channel();
    checks.begin(facts, tools, Asker::Window, move || woke.send(()).unwrap());
    wakes.recv_timeout(Duration::from_secs(60)).expect("the check is done");
    match checks.take(Instant::now()) {
        Ok((report, Asker::Window)) => report,
        _ => panic!("no report"),
    }
}

fn codes(report: &Report) -> Vec<&'static str> {
    report.findings.iter().map(|finding| finding.fault.code()).collect()
}

fn file(name: &str, kind: FileKind, known: Known) -> FileUse {
    FileUse { path: PathBuf::from("/nowhere").join(name), name: name.to_owned(), kind, known, goto: None }
}

fn song(title: &str, words: &str) -> Arc<Presentation> {
    Arc::new(sp_model::parse_song_text(title, words))
}

fn deck(item: usize, song: &Arc<Presentation>) -> DeckUse {
    let theme = Arc::new(Theme::builtin());
    DeckUse { item, name: song.title.clone(), deck: Deck::Song(song.clone()), theme, version: None }
}

fn too_long() -> String {
    "Verse 1\nWords\n\nVerse 2\n".to_owned() + &"More words than any slide has room for\n".repeat(60)
}

#[test]
fn a_computer_where_all_is_well_is_all_good_and_says_what_it_looked_at() {
    let facts = Facts {
        files: vec![file("a.png", FileKind::Picture, Known::Nothing)],
        decks: vec![deck(0, &song("Short", "Verse 1\nAmazing grace"))],
        ..Facts::default()
    };
    let report = checked(facts, well());
    assert_eq!(codes(&report), [""; 0]);
    assert_eq!(report.unchecked, []);
    assert_eq!(report.headline(), "All good");
    let areas: Vec<Area> = report.checked.iter().map(|(area, _)| *area).collect();
    assert_eq!(areas, ON_THE_THREAD);
}

/// Each fault of the computer is found, and only it.
#[test]
fn each_fault_of_the_computer_is_found_alone() {
    let named = || Some("Speakers".to_owned());
    let cases: Vec<(&str, Tools)> = vec![
        ("cant_save", Tools { save: Box::new(|| Err("No.".to_owned())), ..well() }),
        ("disk_full", Tools { free: Box::new(|| Some(500 << 20)), ..well() }),
        ("disk_low", Tools { free: Box::new(|| Some(3 << 30)), ..well() }),
        ("no_sound_output", Tools { sound: Box::new(|| Sound::None), ..well() }),
        ("sound_muted", Tools { sound: Box::new(move || Sound::Muted { output: named() }), ..well() }),
        ("sound_down", Tools { sound: Box::new(|| Sound::Down { output: None }), ..well() }),
    ];
    for (code, tools) in cases {
        let report = checked(Facts::default(), tools);
        assert_eq!(codes(&report), [code]);
        assert!(!report.headline().contains("All good"), "{code}: {}", report.headline());
    }
    // A sound output that doesn't say is no fault, and never "All good" alone.
    let report = checked(Facts::default(), Tools { sound: Box::new(|| Sound::Unknown("busy".to_owned())), ..well() });
    assert_eq!(codes(&report), [""; 0]);
    assert_eq!(report.headline(), "All good, 1 thing couldn't be checked");
    assert!(!report.checked.iter().any(|(area, _)| *area == Area::Sound), "never said to be checked");
}

#[test]
fn each_fault_of_a_file_is_found_and_a_video_nobody_looked_at_is_said_unchecked() {
    use FileKind::{Picture, Video};
    let said = |state: FileState, kind, known: Known| {
        let facts = Facts { files: vec![file("a", kind, known)], ..Facts::default() };
        let report = checked(facts, Tools { file: Box::new(move |_, _| state), ..well() });
        (codes(&report), report.unchecked.iter().map(Unchecked::code).collect::<Vec<_>>())
    };
    let why = || "Convert it.".to_owned();
    assert_eq!(said(FileState::Good, Picture, Known::Nothing), (vec![], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Yes)), (vec![], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Unknown)), (vec![], vec!["videos"]));
    assert_eq!(said(FileState::Missing, Picture, Known::Nothing), (vec!["file_missing"], vec![]));
    assert_eq!(said(FileState::Broken, Picture, Known::Nothing), (vec!["file_unreadable"], vec![]));
    assert_eq!(said(FileState::Good, Picture, Known::Unreadable), (vec!["file_unreadable"], vec![]));
    assert_eq!(said(FileState::InCloud, Video, Known::Video(Plays::Unknown)), (vec!["file_in_cloud"], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::No(why()))), (vec!["video_cant_play"], vec![]));
    assert_eq!(said(FileState::Good, Video, Known::Video(Plays::Poorly(why()))), (vec!["video_poor"], vec![]));
    // Missing goes first: what was known of the video no longer matters.
    assert_eq!(said(FileState::Missing, Video, Known::Video(Plays::No(why()))), (vec!["file_missing"], vec![]));
}

#[test]
fn words_that_dont_fit_are_found_with_their_slide_and_a_song_twice_is_measured_once() {
    let long = song("Long", &too_long());
    let short = song("Short", "Verse 1\nAmazing grace");
    let facts = Facts { decks: vec![deck(0, &short), deck(1, &long), deck(2, &long)], ..Facts::default() };
    let report = checked(facts, well());
    let [finding] = report.findings.as_slice() else { panic!("{:?}", report.findings) };
    let Fault::WordsTooLong { name, slides } = &finding.fault else { panic!("{finding:?}") };
    assert_eq!(name, "Long");
    assert_eq!(finding.goto, Some(Goto::Item(1, Some(slides[0] - 1))), "the key goes to that very slide");
    // A slide switched off isn't shown, so it isn't measured.
    let mut off = (*long).clone();
    for slide in off.groups.iter_mut().flat_map(|group| &mut group.slides) {
        slide.enabled = false;
    }
    let report = checked(Facts { decks: vec![deck(0, &Arc::new(off))], ..Facts::default() }, well());
    assert_eq!(codes(&report), [""; 0]);
}

/// The real look at files: good, cut short, empty, not a picture, and gone.
#[test]
fn real_files_are_opened_and_a_bad_one_is_known() {
    let folder = std::env::temp_dir().join(format!("sp-ready-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let good = folder.join("good.png");
    image::RgbImage::from_pixel(400, 300, image::Rgb([9, 99, 200])).save(&good).unwrap();
    let bytes = std::fs::read(&good).unwrap();
    let put = |name: &str, bytes: &[u8]| {
        std::fs::write(folder.join(name), bytes).unwrap();
        folder.join(name)
    };
    let cut = put("cut.png", &bytes[..bytes.len() / 2]);
    let empty = put("empty.mp4", b"");
    let words = put("words.jpg", b"This is no picture at all, only words.");
    let video = put("video.mp4", b"some bytes of a video");
    assert_eq!(look_at_file(&good, FileKind::Picture), FileState::Good);
    assert_eq!(look_at_file(&cut, FileKind::Picture), FileState::Broken);
    assert_eq!(look_at_file(&words, FileKind::Picture), FileState::Broken);
    assert_eq!(look_at_file(&empty, FileKind::Video), FileState::Broken);
    assert_eq!(look_at_file(&video, FileKind::Video), FileState::Good);
    assert_eq!(look_at_file(&folder.join("gone.png"), FileKind::Picture), FileState::Missing);
    assert_eq!(look_at_file(&folder, FileKind::Picture), FileState::Broken, "a folder in its place");
    std::fs::remove_dir_all(&folder).unwrap();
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
        file: Box::new(move |_, _| {
            at_it.send(()).unwrap();
            let _ = held.lock().unwrap().recv_timeout(Duration::from_secs(60));
            FileState::Good
        }),
        ..well()
    };
    let facts = || Facts { files: vec![file("a.png", FileKind::Picture, Known::Nothing)], ..Facts::default() };
    checks.begin(facts(), tools, Asker::Window, || {});
    reached.recv_timeout(Duration::from_secs(60)).expect("it asks for the file");
    let Err(Some(until)) = checks.take(Instant::now()) else { panic!("not done, and not out of time") };
    let Ok((report, _)) = checks.take(until) else { panic!("out of time") };
    assert_eq!(report.unchecked, [Unchecked::FileSlow { name: "a.png".to_owned() }]);
    assert_eq!(codes(&report), [""; 0]);
    assert!(report.headline().starts_with("All good, 1 thing"), "{}", report.headline());

    let (woke, wakes) = std::sync::mpsc::channel();
    checks.begin(facts(), well(), Asker::Window, move || woke.send(()).unwrap());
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
        file: Box::new(move |_, _| {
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
    checks.begin(Facts { files, ..Facts::default() }, tools, Asker::Window, move || woke.send(()).unwrap());
    reached.recv_timeout(Duration::from_secs(60)).unwrap();
    checks.stop_window();
    assert!(checks.running.is_none() && !checks.for_window());
    go.send(()).unwrap();
    wakes.recv_timeout(Duration::from_secs(60)).unwrap();
    assert_eq!(looked.load(Ordering::SeqCst), 1, "the files after it weren't looked at");

    checks.begin(Facts::default(), well(), Asker::Command(Box::new(|_| {}), false), || {});
    checks.stop_window();
    assert!(checks.running.is_some(), "closing the window leaves a command its answer");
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
          Plug in their drive, or choose the files again."]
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
            let reply = serde_json::to_value(report.reply(page)).unwrap();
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
    let folder = std::env::temp_dir().join(format!("sp-ready-{}", Uuid::new_v4()));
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
                FileUse { path, name: at.to_string(), kind: FileKind::Picture, known: Known::Nothing, goto: None }
            })
            .collect(),
        decks: (0..200).map(|at| deck(at, &song(&format!("Song {at}"), &words))).collect(),
        live,
        ..Facts::default()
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
