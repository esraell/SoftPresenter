//! On made-up folders in a temporary directory only, with files that hold nothing the program
//! would know: what is there is told by names and times.

use super::*;
use crate::find_songs::tests::Tree;
use crate::i18n::{Language, with_language};

/// A day of these tests' own calendar.
fn day(n: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs((20_000 + n) * 24 * 60 * 60)
}

/// The day the tests look on.
const TODAY: u64 = 400;

/// Writes a file, last changed that day.
fn put(tree: &Tree, name: &str, changed: u64) -> PathBuf {
    let path = tree.write(name, b"made for a test");
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(day(changed)).unwrap();
    path
}

/// The system's word, as these tests give it: a name with "(cloud)" is only in the cloud.
fn by_name(entry: &DirEntry) -> Marks {
    Marks { hidden: false, cloud: entry.file_name().to_string_lossy().contains("(cloud)") }
}

fn survey(places: &[Place]) -> Survey {
    let survey = look(places, LIMITS, day(TODAY), by_name, &|| false);
    assert_eq!(survey.ended, Ended::Everywhere);
    survey
}

/// The program's places on a made-up computer whose home folder the tree is.
fn usual(tree: &Tree, windows: bool) -> Vec<Place> {
    usual_places(&[tree.0.join("Documents")], Some(&tree.0.join("Support")), windows)
}

fn chosen(folder: PathBuf) -> Vec<Place> {
    vec![Place { folder, holds: Holds::Chosen }]
}

/// A library kept as files: three songs in two libraries (one inside the other), playlists, two
/// themes and two media files, last changed that day.
fn files(tree: &Tree, at: &str, changed: u64) {
    put(tree, &format!("{at}/Libraries/Main/One.pro"), changed - 3);
    put(tree, &format!("{at}/Libraries/Main/Two.pro"), changed);
    put(tree, &format!("{at}/Libraries/Main/Youth/Three.pro"), changed - 1);
    put(tree, &format!("{at}/Libraries/Main/Notes.txt"), changed + 5);
    put(tree, &format!("{at}/Playlists/Library"), changed - 2);
    put(tree, &format!("{at}/Themes/Plain/Theme"), changed - 9);
    put(tree, &format!("{at}/Themes/Plain/Assets/Paper.png"), changed - 9);
    put(tree, &format!("{at}/Themes/Sets/Dark/Theme"), changed - 9);
    put(tree, &format!("{at}/Media/Sky.jpg"), changed + 6);
    put(tree, &format!("{at}/Media/Assets/Sea.mp4"), changed + 6);
}

/// Version 22's store with two workspaces, the second changed that day.
fn store(tree: &Tree, changed: u64) {
    let at = "Support/RenewedVision/ProPresenter/Workspaces";
    put(tree, &format!("{at}/{REGISTRY}"), changed);
    put(tree, &format!("{at}/A1/data.sqlite3"), changed - 30);
    put(tree, &format!("{at}/B2/data.sqlite3"), changed - 2);
    put(tree, &format!("{at}/B2/data.sqlite3-wal"), changed);
}

fn in_english(survey: &Survey) -> String {
    with_language(Language::English, || survey.lines().join("\n"))
}

#[test]
fn a_folder_library_is_counted_and_dated_by_its_newest_file() {
    let tree = Tree::new("which-folder");
    files(&tree, "Documents/ProPresenter", 100);
    let survey = survey(&usual(&tree, true));
    assert_eq!(survey.libraries.len(), 1, "{survey:#?}");
    let library = &survey.libraries[0];
    assert_eq!((library.kind, library.name.as_deref()), (Kind::Folder, Some("ProPresenter")));
    assert!(library.sure && library.usual && !library.songs_only && !library.cut);
    let counts = Counts { songs: 3, in_cloud: 0, libraries: 2, playlist_file: true, themes: 2, media: 2 };
    assert_eq!(library.counts, Some(counts));
    // The newest song's day: neither the notes' nor the media's.
    assert_eq!(library.changed, Some(day(100)));
    assert_eq!(library.unseen, Unseen::default());
    assert_eq!((survey.beside(0), survey.caution_for(&library.path)), (None, None));
    let said = in_english(&survey);
    assert!(said.contains("3 songs in 2 libraries \u{b7} 2 themes \u{b7} 2 media files"), "{said}");
    assert!(said.contains("playlists, all in one file, so not counted"), "{said}");
}

#[test]
fn an_old_folder_beside_version_22_says_so_and_that_an_export_is_needed() {
    let tree = Tree::new("which-22");
    files(&tree, "Documents/ProPresenter", 100);
    store(&tree, 300);
    let survey = survey(&usual(&tree, false));
    let kinds: Vec<(Kind, Option<SystemTime>)> =
        survey.libraries.iter().map(|library| (library.kind, library.changed)).collect();
    assert_eq!(
        kinds,
        [(Kind::Database, Some(day(300))), (Kind::Database, Some(day(270))), (Kind::Folder, Some(day(100)))]
    );
    // Nothing is made up of what is in the database.
    assert!(survey.libraries[..2].iter().all(|library| library.name.is_none() && library.counts.is_none()));
    assert_eq!(survey.beside(2), Some(Beside::Older(0)));
    assert_eq!((survey.beside(0), survey.beside(1)), (None, None));
    let caution = with_language(Language::English, || {
        survey.caution_for(&survey.libraries[2].path.join("Libraries").join("Main")).unwrap()
    });
    assert!(caution.contains("older") && caution.contains("version 22") && caution.contains("export"), "{caution}");
    assert_eq!(survey.caution_for(&tree.0.join("Documents")), None);
    let said = in_english(&survey);
    assert!(said.contains(&caution), "{said}");
    assert!(said.contains("Export it from ProPresenter to a folder"), "{said}");
    let json = survey.json();
    assert_eq!(json["libraries"][0]["needs_export"], true);
    assert_eq!(json["libraries"][0]["songs"], serde_json::Value::Null);
    assert_eq!(json["libraries"][2]["beside"], "older");
}

#[test]
fn an_old_folder_changed_after_the_newer_kind_is_left_to_the_church() {
    // They tried 22 and went back, or keep 21's library in the old place.
    let tree = Tree::new("which-back");
    files(&tree, "Documents/ProPresenter", 350);
    store(&tree, 300);
    let survey = survey(&usual(&tree, true));
    assert_eq!(survey.libraries[0].kind, Kind::Folder);
    assert_eq!(survey.beside(0), Some(Beside::Unsure(1)));
}

#[test]
fn every_workspace_is_listed_the_newest_first_and_none_is_called_old() {
    let tree = Tree::new("which-workspaces");
    for (name, changed) in [("Main", 200), ("Youth", 250), ("Camp", 50)] {
        files(&tree, &format!("Support/RenewedVision/ProPresenter/LocalWorkspaces/{name}"), changed);
    }
    std::fs::create_dir_all(tree.0.join("Support/RenewedVision/ProPresenter/LocalWorkspaces/Empty")).unwrap();
    files(&tree, "Documents/ProPresenter", 90);
    let found = survey(&usual(&tree, true));
    let names: Vec<&str> = found.libraries.iter().filter_map(|library| library.name.as_deref()).collect();
    assert_eq!(names, ["Youth", "Main", "ProPresenter", "Camp", "Empty"]);
    let beside: Vec<Option<Beside>> = (0..5).map(|at| found.beside(at)).collect();
    assert_eq!(beside, [None, None, Some(Beside::Older(0)), None, None]);
    assert!(found.libraries.iter().all(|library| library.sure));
    // The caution names the folder to look in instead.
    let caution = with_language(Language::English, || found.caution_for(&found.libraries[2].path).unwrap());
    assert!(caution.contains("Youth"), "{caution}");
}

/// A library as a look would give it, with one song when it is kept as files.
fn one(kind: Kind, changed: u64) -> Library {
    Library {
        kind,
        name: None,
        path: PathBuf::from(format!("{kind:?}")),
        sure: true,
        usual: true,
        changed: Some(day(changed)),
        counts: (kind != Kind::Database).then(|| Counts { songs: 1, ..Counts::default() }),
        songs_only: false,
        unseen: Unseen::default(),
        cut: false,
    }
}

/// How the first of these two stands to the second.
fn stands(this: Library, other: Library) -> Option<Beside> {
    Survey { libraries: vec![this, other], ..Survey::default() }.beside(0)
}

#[test]
fn a_library_is_called_older_only_two_weeks_behind_a_newer_kind() {
    let old = || one(Kind::Folder, 100);
    for newer in [Kind::Workspace, Kind::Database] {
        assert_eq!(stands(old(), one(newer, 114)), Some(Beside::Older(1)), "{newer:?}");
        // The new version tried once, or a church moving this week.
        assert_eq!(stands(old(), one(newer, 113)), Some(Beside::Unsure(1)), "{newer:?}");
        assert_eq!(stands(old(), one(newer, 90)), Some(Beside::Unsure(1)), "{newer:?}");
    }
    assert_eq!(stands(one(Kind::Workspace, 100), one(Kind::Database, 114)), Some(Beside::Older(1)));
}

#[test]
fn a_newer_kind_with_no_song_or_unread_doesnt_make_a_library_older() {
    let old = || one(Kind::Folder, 100);
    let empty = Library { counts: Some(Counts::default()), ..one(Kind::Workspace, 300) };
    assert_eq!(stands(old(), empty), Some(Beside::Unsure(1)));
    let unread = Library { counts: None, changed: None, ..one(Kind::Workspace, 300) };
    assert_eq!(stands(old(), unread), Some(Beside::Unsure(1)));
}

#[test]
fn a_time_not_known_on_either_side_doesnt_make_a_library_older() {
    let undated = |library: Library| Library { changed: None, ..library };
    let (old, new) = (one(Kind::Folder, 100), one(Kind::Database, 300));
    assert_eq!(stands(undated(old.clone()), new.clone()), Some(Beside::Unsure(1)));
    assert_eq!(stands(old, undated(new)), Some(Beside::Unsure(1)));
}

#[test]
fn a_place_not_sure_doesnt_make_a_library_older() {
    let found = Library { sure: false, ..one(Kind::Workspace, 300) };
    assert_eq!(stands(one(Kind::Folder, 100), found), Some(Beside::Unsure(1)));
}

#[test]
fn of_two_documents_folders_neither_is_called_older() {
    // The one with the later dates may be a backup.
    let (own, copy) = (one(Kind::Folder, 100), one(Kind::Folder, 300));
    assert_eq!(stands(own.clone(), copy.clone()), Some(Beside::Unsure(1)));
    assert_eq!(stands(copy, own), Some(Beside::Unsure(1)));
}

#[test]
fn a_library_not_seen_whole_isnt_called_older() {
    let with = |unseen: Unseen| Library { unseen, ..one(Kind::Folder, 100) };
    let cases = [
        ("cut", Library { cut: true, ..one(Kind::Folder, 100) }),
        ("closed", with(Unseen { closed: vec![PathBuf::from("Shut")], ..Unseen::default() })),
        ("cloud", with(Unseen { in_cloud: 1, ..Unseen::default() })),
        ("deeper", with(Unseen { deeper: 1, ..Unseen::default() })),
        ("links", with(Unseen { links: 1, ..Unseen::default() })),
    ];
    for (case, this) in cases {
        assert_eq!(stands(this, one(Kind::Database, 300)), Some(Beside::Unsure(1)), "{case}");
    }
}

#[test]
fn a_new_workspace_with_settings_and_no_song_is_left_to_the_church() {
    let tree = Tree::new("which-settings");
    files(&tree, "Documents/ProPresenter", 100);
    put(&tree, "Support/RenewedVision/ProPresenter/LocalWorkspaces/Main/Configuration/Workspace", 300);
    let survey = survey(&usual(&tree, true));
    assert_eq!((survey.libraries[0].kind, survey.beside(1)), (Kind::Workspace, Some(Beside::Unsure(0))));
}

#[test]
fn a_new_empty_workspace_doesnt_make_the_folder_in_use_an_old_one() {
    let tree = Tree::new("which-empty");
    files(&tree, "Documents/ProPresenter", 390);
    std::fs::create_dir_all(tree.0.join("Support/RenewedVision/ProPresenter/LocalWorkspaces/Main")).unwrap();
    let survey = survey(&usual(&tree, true));
    assert_eq!(survey.beside(0), Some(Beside::Unsure(1)));
}

#[test]
fn a_place_known_from_one_project_only_is_said_as_found() {
    let tree = Tree::new("which-mac");
    files(&tree, "Support/RenewedVision/ProPresenter/UserWorkspaces/Main", 200);
    // Workspaces of 22 without the list beside them.
    put(&tree, "Support/RenewedVision/ProPresenter/Workspaces/A1/data.sqlite3", 210);
    let survey = survey(&usual(&tree, false));
    let found: Vec<(Kind, bool)> = survey.libraries.iter().map(|library| (library.kind, library.sure)).collect();
    assert_eq!(found, [(Kind::Database, false), (Kind::Workspace, false)]);
    assert!(in_english(&survey).contains("not confirmed by the program"));
}

#[test]
fn a_folder_chosen_at_any_level_is_the_same_library() {
    let tree = Tree::new("which-level");
    files(&tree, "Stick/Copy", 100);
    for level in ["", "Stick", "Stick/Copy", "Stick/Copy/Libraries", "Stick/Copy/Libraries/Main"] {
        let survey = survey(&chosen(tree.0.join(level)));
        assert_eq!(survey.libraries.len(), 1, "{level}: {survey:#?}");
        let library = &survey.libraries[0];
        assert_eq!(library.path, tree.0.join("Stick").join("Copy"), "{level}");
        assert_eq!(library.counts.unwrap().songs, 3, "{level}");
        assert!(!library.usual, "{level}");
    }
    // The folder of songs copied alone says what isn't with it.
    put(&tree, "Alone/Libraries/Main/One.pro", 100);
    let alone = survey(&chosen(tree.0.join("Alone").join("Libraries")));
    assert!(alone.libraries[0].songs_only);
    assert_eq!(alone.libraries[0].counts.unwrap().songs, 1);
    assert!(in_english(&alone).contains("Only its songs are here"));
    // A folder of that name with no song in it is no library, nor is a folder of anything else.
    put(&tree, "Code/Libraries/zlib/readme.txt", 100);
    assert!(survey(&chosen(tree.0.join("Code"))).is_empty());
}

#[test]
fn a_chosen_folder_is_listed_once_and_an_export_isnt_called_old() {
    let tree = Tree::new("which-export");
    files(&tree, "Documents/ProPresenter", 100);
    files(&tree, "Export", 310);
    store(&tree, 305);
    let mut places = chosen(tree.0.join("Documents").join("ProPresenter"));
    places.extend(chosen(tree.0.join("Export")));
    places.extend(usual(&tree, true));
    let survey = survey(&places);
    assert_eq!(survey.libraries.len(), 4, "{survey:#?}");
    let export = &survey.libraries[0];
    assert_eq!((export.name.as_deref(), export.usual), (Some("Export"), false));
    assert!(matches!(survey.beside(0), Some(Beside::Unsure(_))));
    let old = survey.libraries.iter().position(|library| library.name.as_deref() == Some("ProPresenter")).unwrap();
    assert!(survey.libraries[old].usual, "chosen, and known all the same as the program's own place");
    assert!(matches!(survey.beside(old), Some(Beside::Older(_))));
    // SoftPresenter's own library is no other program's.
    files(&tree, "Own", 100);
    tree.write(&format!("Own/{}", crate::library_folder::MARKER), b"");
    assert!(look(&chosen(tree.0.join("Own")), LIMITS, day(TODAY), by_name, &|| false).is_empty());
}

#[test]
fn what_is_only_in_the_cloud_is_counted_and_never_gone_into() {
    let tree = Tree::new("which-cloud");
    put(&tree, "Documents/ProPresenter/Libraries/Main/Here.pro", 100);
    put(&tree, "Documents/ProPresenter/Libraries/Main/Away (cloud).pro", 100);
    put(&tree, "Documents/ProPresenter/Libraries/Far (cloud)/Unknown.pro", 100);
    let survey = survey(&usual(&tree, true));
    let library = &survey.libraries[0];
    let counts = library.counts.unwrap();
    assert_eq!((counts.songs, counts.in_cloud, library.unseen.in_cloud), (2, 1, 1));
    let said = in_english(&survey);
    assert!(said.contains("1 folder is only in the cloud, so not looked in."), "{said}");
}

#[test]
fn a_time_ahead_of_the_clock_doesnt_make_a_library_the_newest() {
    let tree = Tree::new("which-clock");
    files(&tree, "Documents/ProPresenter", 100);
    put(&tree, "Documents/ProPresenter/Libraries/Main/Tomorrow.pro", TODAY + 900);
    assert_eq!(survey(&usual(&tree, true)).libraries[0].changed, Some(day(100)));
}

#[test]
fn a_look_ends_when_stopped_and_at_its_limits_and_says_so() {
    let tree = Tree::new("which-limits");
    files(&tree, "Documents/ProPresenter", 100);
    let places = usual(&tree, true);
    let stopped = look(&places, LIMITS, day(TODAY), by_name, &|| true);
    assert_eq!((stopped.libraries.len(), stopped.ended), (0, Ended::Stopped));
    // Stopped part way: at the ninth time it is asked.
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 8
    };
    assert_eq!(look(&places, LIMITS, day(TODAY), by_name, &stop).ended, Ended::Stopped);
    let few = look(&places, Limits { entries: 6, ..LIMITS }, day(TODAY), by_name, &|| false);
    assert_eq!(few.ended, Ended::TooMany);
    assert!(few.libraries[0].cut);
    assert!(in_english(&few).contains("there may be more"));
    let short = look(&places, Limits { time: Duration::ZERO, ..LIMITS }, day(TODAY), by_name, &|| false);
    assert_eq!(short.ended, Ended::TooLong);
    // Folders inside folders end too.
    let deep = ["Down"; MOST_DEPTH + 3].join("/");
    put(&tree, &format!("Documents/ProPresenter/Libraries/{deep}/Deep.pro"), 100);
    let survey = survey(&places);
    assert_eq!((survey.libraries[0].counts.unwrap().songs, survey.libraries[0].unseen.deeper), (3, 1));
}

#[test]
fn a_look_stopped_inside_a_folder_hands_on_no_more_of_its_files() {
    let tree = Tree::new("which-inside");
    for n in 0..10 {
        put(&tree, &format!("Songs/{n}.pro"), 100);
    }
    let given = std::cell::Cell::new(0);
    let stop = || given.get() >= 3;
    let mut look = Look {
        limits: LIMITS,
        now: day(TODAY),
        marks: by_name,
        stop: &stop,
        began: Instant::now(),
        entries: 0,
        survey: Survey::default(),
    };
    look.through(&tree.0, &mut Unseen::default(), &mut |one, _, _| given.set(given.get() + usize::from(!one.folder)));
    assert_eq!(given.get(), 3);
}

#[test]
fn a_look_that_runs_out_has_looked_in_the_newest_places_first() {
    let tree = Tree::new("which-first");
    files(&tree, "Documents/ProPresenter", 100);
    store(&tree, 300);
    let places = usual(&tree, true);
    let kinds: Vec<Holds> = places.iter().map(|place| place.holds).collect();
    assert_eq!(kinds, [Holds::Databases, Holds::Workspaces { sure: true }, Holds::Library]);
    // Enough for the store, and not for the old folder.
    let few = look(&places, Limits { entries: 8, ..LIMITS }, day(TODAY), by_name, &|| false);
    assert_eq!(few.ended, Ended::TooMany);
    assert!(few.libraries.iter().any(|library| library.kind == Kind::Database), "{few:#?}");
    // Songs in a folder it never got to say that it doesn't know.
    let nothing = Survey { ended: Ended::TooMany, ..Survey::default() };
    let caution = with_language(Language::English, || nothing.caution_for(&tree.0)).unwrap();
    assert!(caution.contains("ended early") && !nothing.is_empty(), "{caution}");
    assert!(in_english(&nothing).contains("ended early"));
}

#[test]
fn a_drive_that_doesnt_answer_holds_neither_the_search_nor_a_second_thread() {
    static HELD: AtomicBool = AtomicBool::new(true);
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    // The first folder asked about hangs until the test lets it go (half a minute at most).
    fn hangs(_: &DirEntry) -> Marks {
        ASKED.fetch_add(1, Ordering::SeqCst);
        let began = Instant::now();
        while HELD.load(Ordering::SeqCst) && began.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Marks::default()
    }
    let tree = Tree::new("which-hangs");
    files(&tree, "Documents/ProPresenter", 100);
    let asked = Asked { places: usual(&tree, true), busy: Arc::default() };
    // A look whose thread hangs, for certain, is stopped, and its caller goes on.
    let stop = Arc::new(AtomicBool::new(false));
    let (of_first, stop_first) = (asked.clone(), stop.clone());
    let first = std::thread::spawn(move || look_apart(of_first, hangs, &stop_first, Duration::from_secs(60)));
    until(|| ASKED.load(Ordering::SeqCst) == 1);
    stop.store(true, Ordering::SeqCst);
    assert_eq!(first.join().unwrap().ended, Ended::Stopped);
    assert!(asked.busy.load(Ordering::SeqCst), "its thread hangs");
    // Another look starts no thread, and Stop ends its wait.
    let go = Arc::new(AtomicBool::new(false));
    let second = look_apart(asked.clone(), hangs, &go, WAIT);
    assert_eq!((second.libraries.len(), second.ended), (0, Ended::TooLong));
    assert_eq!(look_apart(asked.clone(), hangs, &stop, WAIT).ended, Ended::Stopped);
    assert_eq!(ASKED.load(Ordering::SeqCst), 1, "one thread only");
    // Nobody stops this one: it is waited for only so long.
    let other = Asked { busy: Arc::default(), ..asked.clone() };
    assert_eq!(look_apart(other.clone(), hangs, &go, Duration::ZERO).ended, Ended::TooLong);
    HELD.store(false, Ordering::SeqCst);
    until(|| !asked.busy.load(Ordering::SeqCst) && !other.busy.load(Ordering::SeqCst));
    let again = look_apart(asked, by_name, &go, Duration::from_secs(60));
    assert_eq!((again.libraries.len(), again.ended), (1, Ended::Everywhere));
}

/// Waits until this is so, half a minute at most.
fn until(so: impl Fn() -> bool) {
    let began = Instant::now();
    while !so() {
        assert!(began.elapsed() < Duration::from_secs(30), "it took too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_look_that_goes_wrong_says_so_and_leaves_the_next_free() {
    let tree = Tree::new("which-wrong");
    files(&tree, "Documents/ProPresenter", 100);
    let asked = Asked { places: usual(&tree, true), busy: Arc::default() };
    let go = Arc::new(AtomicBool::new(false));
    let wrong = |_: &DirEntry| -> Marks { panic!("a folder the look couldn't take (a test)") };
    assert_eq!(look_apart(asked.clone(), wrong, &go, Duration::from_secs(30)).ended, Ended::Failed);
    until(|| !asked.busy.load(Ordering::SeqCst));
    assert_eq!(look_apart(asked, by_name, &go, Duration::from_secs(30)).ended, Ended::Everywhere);
}

#[test]
fn signs_that_hide_or_turn_text_round_are_left_out_of_names() {
    let name = "Ma\u{202e}in\u{200b}\u{1b}";
    let library = Library { name: Some(name.to_owned()), path: PathBuf::from(name), ..one(Kind::Folder, 100) };
    let survey = Survey { libraries: vec![library], ..Survey::default() };
    assert_eq!(survey.json()["libraries"][0]["name"], "Main");
    assert_eq!(survey.json()["libraries"][0]["path"], "Main");
    let said = in_english(&survey);
    assert!(said.contains("Main") && !said.contains(['\u{202e}', '\u{200b}', '\u{1b}']), "{said}");
}

#[test]
fn nothing_there_is_nothing_said() {
    let tree = Tree::new("which-none");
    tree.write("Documents/ProPresenter/Readme.txt", b"not a library");
    let survey = survey(&usual(&tree, false));
    assert!(survey.is_empty() && survey.lines().is_empty(), "{survey:#?}");
}

#[cfg(unix)]
#[test]
fn a_link_isnt_followed_out_of_the_folder_and_is_said() {
    let tree = Tree::new("which-link");
    let elsewhere = Tree::new("which-link-elsewhere");
    files(&elsewhere, "Other", 200);
    files(&tree, "Documents/ProPresenter", 100);
    let link = tree.0.join("Documents/ProPresenter/Libraries/Linked");
    std::os::unix::fs::symlink(elsewhere.0.join("Other/Libraries/Main"), link).unwrap();
    let survey = survey(&usual(&tree, true));
    let library = &survey.libraries[0];
    assert_eq!((library.counts.unwrap().songs, library.unseen.links), (3, 1));
    assert_eq!(library.changed, Some(day(100)));
    assert!(in_english(&survey).contains("1 link was not followed."));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_read_is_named_and_the_database_is_never_opened() {
    use std::os::unix::fs::PermissionsExt;
    let allow = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let tree = Tree::new("which-closed");
    files(&tree, "Documents/ProPresenter", 100);
    store(&tree, 300);
    let locked = tree.0.join("Documents/ProPresenter/Libraries/Locked");
    std::fs::create_dir_all(&locked).unwrap();
    let whole = tree.0.join("Support/RenewedVision/ProPresenter/UserWorkspaces/Shut");
    std::fs::create_dir_all(&whole).unwrap();
    let registry = tree.0.join("Support/RenewedVision/ProPresenter/Workspaces").join(REGISTRY);
    for path in [&locked, &whole, &registry] {
        allow(path, 0o000);
    }
    // An administrator reads them all the same.
    let readable = std::fs::read_dir(&locked).is_ok();
    let survey = survey(&usual(&tree, false));
    allow(&locked, 0o755);
    allow(&whole, 0o755);
    allow(&registry, 0o644);
    assert_eq!(survey.libraries.iter().filter(|library| library.kind == Kind::Database).count(), 2);
    assert_eq!(survey.unseen.closed, Vec::<PathBuf>::new(), "a file not opened can't be refused");
    if readable {
        return;
    }
    let old = survey.libraries.iter().find(|library| library.kind == Kind::Folder).unwrap();
    assert_eq!((old.counts.unwrap().songs, &old.unseen.closed), (3, &vec![locked]));
    let shut = survey.libraries.iter().find(|library| library.kind == Kind::Workspace).unwrap();
    assert_eq!((shut.name.as_deref(), shut.counts, &shut.unseen.closed), (Some("Shut"), None, &vec![whole]));
    let said = in_english(&survey);
    assert!(said.contains("Couldn\u{2019}t look in") && said.contains("Locked"), "{said}");
}
