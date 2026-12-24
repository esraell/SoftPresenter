use std::cell::Cell;

use super::*;

const NOW: i64 = 1_798_000_000;
const DAY: i64 = 24 * 60 * 60;

/// A library in a folder with Cyrillic letters and spaces in its name.
fn library(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sp-safety \u{41c}\u{43e}\u{438} \u{43f}\u{435}\u{441}\u{43d}\u{438} {name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for (file, words) in [
        (
            "Songs/\u{411}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c} 1.sppres",
            "{\"id\":\"a\",\"words\":\"\u{41e} \u{431}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c}\"}",
        ),
        ("Songs/Amazing Grace.sppres", "{\"id\":\"b\"}"),
        ("Themes/Main theme.sptheme", "{\"id\":\"t\"}"),
        ("preferences.json", "{\"language\":\"ru\",\"screens\":[{\"id\":1,\"name\":\"Hall\"}]}"),
        ("playlists.json", "[{\"id\":\"p\",\"items\":[\"a\",\"b\"]}]"),
        ("themes-in-use.txt", "t\n"),
        ("ai-assistants.json", "{\"secret\":true}"),
        ("Media/picture.jpg", "a picture"),
        ("remote/devices.json", "{}"),
    ] {
        put(&dir, file, words);
    }
    dir
}

fn put(library: &Path, name: &str, words: &str) {
    let path = library.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, words).unwrap();
}

fn text(library: &Path, name: &str) -> String {
    std::fs::read_to_string(library.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn free(_: Step) -> io::Result<()> {
    Ok(())
}

fn update<'a>(from: &'a str, to: &'a str, now: i64) -> Ask<'a> {
    Ask { why: Why::Update, from, to, now }
}

/// Every file of the library but the copies themselves, with its bytes.
fn whole(library: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, folder: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if name == FOLDER {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, found)
            } else {
                found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(library, library, &mut found);
    found
}

/// What is in the folder of the copies, hidden names too.
fn in_folder(library: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(library.join(FOLDER)) else { return Vec::new() };
    let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
fn a_copy_holds_the_work_and_nothing_else() {
    let library = library("holds");
    let before = whole(&library);
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    assert!(copy.name.ends_with("before 1.2.0"), "{}", copy.name);
    assert_eq!((copy.record.songs, copy.record.files), (2, 6));
    let mut held: Vec<String> = names(&library, &copy).unwrap().into_iter().collect();
    held.sort();
    assert_eq!(
        held,
        [
            "Songs/Amazing Grace.sppres",
            "Songs/\u{411}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c} 1.sppres",
            "Themes/Main theme.sptheme",
            "playlists.json",
            "preferences.json",
            "themes-in-use.txt",
        ],
        "no picture, no remote devices, no assistants' permissions"
    );
    for (name, file) in read(&library, &copy).unwrap() {
        assert_eq!(file.bytes, before[&name], "{name}");
    }
    assert_eq!(whole(&library), before, "the library is as it was");
    assert_eq!(list(&library), [copy]);
}

#[test]
fn the_last_three_before_updates_are_kept() {
    let library = library("three");
    for (at, (from, to)) in
        [("1.0.1", "1.1.0"), ("1.1.0", "1.2.0"), ("1.2.0", "1.3.0"), ("1.3.0", "1.4.0"), ("1.4.0", "1.5.0")]
            .into_iter()
            .enumerate()
    {
        put(&library, "playlists.json", &format!("[{at}]"));
        make(&library, &update(from, to, NOW + at as i64 * 7 * DAY), &free).unwrap();
    }
    let kept: Vec<String> = list(&library).into_iter().map(|copy| copy.record.to).collect();
    assert_eq!(kept, ["1.5.0", "1.4.0", "1.3.0"]);
    assert_eq!(in_folder(&library).len(), 3, "nothing of the others is left");
    // The work done since, kept when something was put back, is never one of the three.
    let oldest = list(&library).pop().unwrap();
    let back = put_back(&library, &oldest.name, "1.5.0", NOW + 40 * DAY, &free).unwrap();
    for (at, to) in ["1.6.0", "1.7.0", "1.8.0", "1.9.0"].into_iter().enumerate() {
        put(&library, "playlists.json", &format!("[1{at}]"));
        make(&library, &update("1.5.0", to, NOW + (50 + at as i64) * DAY), &free).unwrap();
    }
    assert!(list(&library).contains(&back.before));
    assert_eq!(list(&library).len(), 4);
}

#[test]
fn an_update_tried_again_takes_one_place_only() {
    let library = library("again");
    let first = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    assert_eq!(make(&library, &update("1.1.0", "1.2.0", NOW + 60), &free).unwrap(), first, "nothing changed");
    put(&library, "playlists.json", "[\"changed\"]");
    let second = make(&library, &update("1.1.0", "1.2.0", NOW + 120), &free).unwrap();
    assert_eq!(list(&library), [second]);
}

#[test]
fn a_full_disk_says_so_and_changes_nothing() {
    let library = library("full");
    make(&library, &update("1.0.1", "1.1.0", NOW), &free).unwrap();
    put(&library, "playlists.json", "[\"new\"]");
    let (before, copies) = (whole(&library), in_folder(&library));
    for full_at in [Step::Folder, Step::File(0), Step::File(4), Step::Record, Step::Name] {
        let gate = |step| if step == full_at { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
        let failed = make(&library, &update("1.1.0", "1.2.0", NOW + 30 * DAY), &gate).unwrap_err();
        assert_eq!(failed.why, Problem::Full, "{full_at:?}: {}", failed.detail);
        assert_eq!(whole(&library), before);
        assert_eq!(in_folder(&library), copies, "{full_at:?}: nothing half-made is left, the older copy stays");
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_may_not_be_written_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let library = library("rights");
    let may = |mode| std::fs::set_permissions(&library, std::fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    // An administrator writes everywhere: nothing to see then.
    let writable = std::fs::write(library.join("probe"), "").is_ok();
    let made = make(&library, &update("1.1.0", "1.2.0", NOW), &free);
    may(0o755);
    if !writable {
        assert_eq!(made.unwrap_err().why, Problem::NotAllowed);
        assert!(list(&library).is_empty());
    }
    // And a song that may not be read: never a copy without it.
    let song = library.join("Songs/Amazing Grace.sppres");
    std::fs::set_permissions(&song, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&song).is_err() {
        let failed = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap_err();
        assert_eq!(failed.why, Problem::NotAllowed);
        assert!(list(&library).is_empty());
    }
}

/// Whatever a program ended without warning leaves is never offered, and goes at the next start.
#[test]
fn a_copy_stopped_half_way_is_never_offered() {
    let library = library("half");
    let good = make(&library, &update("1.0.1", "1.1.0", NOW), &free).unwrap();
    // As a kill leaves it, at two moments: the zip begun; everything but the name.
    let making = library.join(FOLDER).join(format!("{MAKING}1"));
    std::fs::create_dir(&making).unwrap();
    std::fs::write(making.join(ZIP), "PK half").unwrap();
    assert_eq!(list(&library), std::slice::from_ref(&good));
    std::fs::copy(library.join(FOLDER).join(&good.name).join(RECORD), making.join(RECORD)).unwrap();
    assert_eq!(list(&library), std::slice::from_ref(&good));
    // A named one whose zip was cut short, or that has no record, neither.
    for (name, record) in [("2026-12-01 cut", true), ("2026-12-02 bare", false)] {
        let folder = library.join(FOLDER).join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join(ZIP), "PK half").unwrap();
        if record {
            std::fs::copy(library.join(FOLDER).join(&good.name).join(RECORD), folder.join(RECORD)).unwrap();
        }
    }
    assert_eq!(list(&library), std::slice::from_ref(&good));
    at_start(&library, "1.1.0", Some("1.1.0"), NOW, &free);
    assert!(!making.exists());
    assert_eq!(list(&library), [good]);
}

#[test]
fn a_copy_called_off_or_too_slow_stops() {
    let library = library("stopped");
    let gate = |step| if step == Step::File(2) { Err(io::ErrorKind::Interrupted.into()) } else { Ok(()) };
    assert_eq!(make(&library, &update("1.1.0", "1.2.0", NOW), &gate).unwrap_err().why, Problem::Stopped);
    let late = within(Instant::now().checked_sub(Duration::from_millis(5)).unwrap());
    assert_eq!(make(&library, &update("1.1.0", "1.2.0", NOW), &late).unwrap_err().why, Problem::TooLong);
    assert!(in_folder(&library).is_empty());
}

#[test]
fn a_damaged_copy_is_refused_and_the_library_stays() {
    let library = library("damaged");
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    let zip = library.join(FOLDER).join(&copy.name).join(ZIP);
    let mut bytes = std::fs::read(&zip).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&zip, bytes).unwrap();
    put(&library, "playlists.json", "[\"since\"]");
    let before = whole(&library);
    assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW + 1, &free).unwrap_err().why, Problem::Damaged);
    assert_eq!(whole(&library), before);
}

/// A copy someone else made, with a name that leads out of the library or to a file no copy
/// holds, is refused whole.
#[test]
fn a_copy_never_writes_outside_its_own_files() {
    for (at, bad) in [
        "../outside.json",
        "Songs/../../outside.sppres",
        "/etc/outside.json",
        "C:\\outside.json",
        "Songs\\outside.sppres",
        "ai-assistants.json",
        "remote/devices.json",
        "Safety copies/x.json",
        "Songs/run.sh",
        ".hidden.json",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(!is_covered(bad), "{bad}");
        let library = library(&format!("outside{at}"));
        let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
        let folder = library.join(FOLDER).join(&copy.name);
        let mut zip = zip::ZipWriter::new(std::fs::File::create(folder.join(ZIP)).unwrap());
        zip.start_file(bad, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap();
        let mut record = copy.record.clone();
        record.sha256 = sha256_of(&folder.join(ZIP)).unwrap();
        record.bytes = std::fs::metadata(folder.join(ZIP)).unwrap().len();
        std::fs::write(folder.join(RECORD), serde_json::to_vec(&record).unwrap()).unwrap();
        let before = whole(&library);
        assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW, &free).unwrap_err().why, Problem::Damaged, "{bad}");
        assert_eq!(whole(&library), before);
    }
}

#[test]
fn putting_back_keeps_what_was_done_since_as_a_copy() {
    let library = library("since");
    let was = whole(&library);
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    // Since: a song changed, one new, one deleted, settings changed.
    put(&library, "Songs/Amazing Grace.sppres", "{\"id\":\"b\",\"changed\":true}");
    put(
        &library,
        "Songs/\u{41d}\u{43e}\u{432}\u{430}\u{44f} \u{43f}\u{435}\u{441}\u{43d}\u{44f}.sppres",
        "{\"id\":\"new\"}",
    );
    std::fs::remove_file(
        library.join("Songs/\u{411}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c} 1.sppres"),
    )
    .unwrap();
    put(&library, "preferences.json", "{\"language\":\"de\"}");
    put(&library, "Media/new picture.jpg", "new");
    let since = whole(&library);

    let back = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &free).unwrap();
    let mut expected = was.clone();
    expected.insert("Media/new picture.jpg".to_owned(), b"new".to_vec());
    assert_eq!(whole(&library), expected, "songs and settings as then, pictures as now");
    assert_eq!((back.written, back.removed), (3, 1));
    assert_eq!(back.before.record.why, Why::PutBack);

    // And the other way: nothing of what was done since is lost.
    put_back(&library, &back.before.name, "1.2.0", NOW + 2 * DAY, &free).unwrap();
    assert_eq!(whole(&library), since);
}

#[test]
fn putting_back_that_fails_leaves_the_library_as_it_was() {
    let library = library("undo");
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":1}");
    put(&library, "Songs/New.sppres", "{\"new\":1}");
    put(&library, "preferences.json", "{\"changed\":1}");
    let since = whole(&library);
    for at in 0..6 {
        let gate = move |step| if step == Step::File(at) { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
        assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW + DAY, &gate).unwrap_err().why, Problem::Full);
        assert_eq!(whole(&library), since, "stopped at file {at}");
        assert!(!library.join(FOLDER).join(PUTTING_BACK).exists());
    }
    // Without the copy of what was done since, nothing is put back.
    let none = |step| if step == Step::Folder { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(()) };
    put(&library, "preferences.json", "{\"changed\":2}");
    let since = whole(&library);
    assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW + DAY, &none).unwrap_err().why, Problem::NotAllowed);
    assert_eq!(whole(&library), since);
}

/// The power goes while a copy is put back: the next start finishes it.
#[test]
fn a_power_cut_while_putting_back_is_finished_at_the_next_start() {
    let library = library("power");
    let was = whole(&library);
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":1}");
    put(&library, "Songs/New.sppres", "{\"new\":1}");
    put(&library, "preferences.json", "{\"changed\":1}");
    let reached = Cell::new(false);
    let cut = |step| {
        if step == Step::File(1) {
            reached.set(true);
            panic!("the power goes");
        }
        Ok(())
    };
    let gone = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &cut);
    }));
    assert!(gone.is_err() && reached.get());
    assert!(library.join(FOLDER).join(PUTTING_BACK).exists());
    let (said, _) = at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free);
    assert_eq!(said, [Said::Finished]);
    assert_eq!(whole(&library), was);
    assert_eq!(at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free).0, [], "said once");
}

#[test]
fn a_newer_version_copies_the_library_before_it_reads_it() {
    let library = library("start");
    let (said, log) = at_start(&library, "1.2.0", Some("1.1.0"), NOW, &free);
    assert_eq!(said, [], "{log:?}");
    let copies = list(&library);
    assert_eq!(copies.len(), 1);
    assert_eq!((copies[0].record.from.as_str(), copies[0].record.to.as_str()), ("1.1.0", "1.2.0"));
    assert_eq!(version_before(&library, "1.2.0").as_deref(), Some("1.1.0"));
    // The same version again, an older one, or none known: nothing to copy.
    put(&library, "playlists.json", "[]");
    for last in [Some("1.2.0"), Some("1.3.0"), None, Some("rubbish")] {
        at_start(&library, "1.2.0", last, NOW + DAY, &free);
        assert_eq!(list(&library), copies, "{last:?}");
    }
    // The one made as the update went in is enough, though the quit saved something after.
    make(&library, &update("1.2.0", "1.3.0", NOW + 2 * DAY), &free).unwrap();
    put(&library, "playlists.json", "[1]");
    at_start(&library, "1.3.0", Some("1.2.0"), NOW + 2 * DAY + 60, &free);
    assert_eq!(list(&library).len(), 2);
    // A start is never stopped by it, and says it.
    let full = |_| Err(io::ErrorKind::StorageFull.into());
    let (said, _) = at_start(&library, "1.4.0", Some("1.3.0"), NOW + 9 * DAY, &full);
    assert_eq!(said, [Said::NotCopied { to: "1.4.0".to_owned(), why: Problem::Full }]);
}

/// The version gone back to saves its settings without those it doesn't know; the newer one, put in
/// again, finds them back, with what was changed meanwhile.
#[test]
fn settings_an_older_version_drops_come_back_with_the_newer_one() {
    let library = library("dropped");
    let old = r#"{"language":"ru","usual":true,"screens":[{"id":1,"name":"Hall"}]}"#;
    put(&library, "preferences.json", old);
    at_start(&library, "1.2.0", Some("1.1.0"), NOW, &free);
    // The newer version's own: a new setting, one inside a screen, and one in a new group.
    let new = r#"{"language":"ru","usual":true,"captions":"big","live":{"rate":24},"screens":[{"id":1,"name":"Hall","glow":7},{"id":2,"name":"Stage","glow":8}]}"#;
    put(&library, "preferences.json", new);
    put(&library, "Songs/Amazing Grace.sppres", r#"{"id":"b","new field":[1,2]}"#);
    let copy = make(&library, &Ask { why: Why::GoingBack, from: "1.2.0", to: "1.1.0", now: NOW + DAY }, &free).unwrap();
    note_going_back(&library, &copy).unwrap();

    // The older version runs, and saves what it knows: the language changed, one screen deleted,
    // "usual" left out for being as usual.
    let (said, _) = at_start(&library, "1.1.0", Some("1.2.0"), NOW + DAY, &free);
    assert_eq!(said, [], "the older one brings nothing back");
    put(&library, "preferences.json", r#"{"language":"de","screens":[{"id":1,"name":"Main hall"}]}"#);
    put(&library, "Songs/Amazing Grace.sppres", r#"{"id":"b","words":"new words"}"#);

    let (said, log) = at_start(&library, "1.3.0", Some("1.1.0"), NOW + 5 * DAY, &free);
    assert_eq!(said, [Said::BroughtBack], "{log:?}");
    let now: Value = serde_json::from_str(&text(&library, "preferences.json")).unwrap();
    let expected: Value = serde_json::from_str(
        r#"{"language":"de","captions":"big","live":{"rate":24},"screens":[{"id":1,"name":"Main hall","glow":7}]}"#,
    )
    .unwrap();
    assert_eq!(now, expected, "the new settings are back, what was changed since stays");
    let song: Value = serde_json::from_str(&text(&library, "Songs/Amazing Grace.sppres")).unwrap();
    assert_eq!(song, serde_json::json!({"id": "b", "words": "new words", "new field": [1, 2]}));
    // Once.
    assert_eq!(at_start(&library, "1.3.0", Some("1.3.0"), NOW + 6 * DAY, &free).0, []);
}

#[test]
fn timelychurch_stays_connected_as_it_is_now() {
    let now = br#"{"church_id":7,"key_known":true,"songs":["n"],"allow":"all"}"#;
    let then = br#"{"church_id":7,"key_known":false,"songs":["t"],"let_go":["x"]}"#;
    let got: Value = serde_json::from_slice(&with_lists_of(now, then).unwrap()).unwrap();
    assert_eq!(got, serde_json::json!({"church_id":7,"key_known":true,"songs":["t"],"let_go":["x"],"allow":"all"}));
    assert!(with_lists_of(now, br#"{"church_id":8,"songs":["t"]}"#).is_none(), "another church's lists");
    // Not connected now: a copy never connects it.
    let library = library("timely");
    put(&library, TIMELYCHURCH, std::str::from_utf8(then).unwrap());
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    std::fs::remove_file(library.join(TIMELYCHURCH)).unwrap();
    put_back(&library, &copy.name, "1.2.0", NOW + 1, &free).unwrap();
    assert!(!library.join(TIMELYCHURCH).exists());
}

#[cfg(unix)]
#[test]
fn only_this_user_can_read_a_copy() {
    use std::os::unix::fs::PermissionsExt;
    let library = library("private");
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    let folder = library.join(FOLDER).join(&copy.name);
    assert_eq!(std::fs::metadata(&folder).unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(std::fs::metadata(folder.join(ZIP)).unwrap().permissions().mode() & 0o077, 0);
}

/// 10,000 songs of an ordinary size, timed. Run by hand:
/// `cargo test --release -p sp-app a_big_library -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, run by hand"]
fn a_big_library() {
    let library = library("big");
    let verse = "{\"text\":\"\u{41e} \u{431}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c}, spasen toboy ya iz puchiny bed\",\"size\":72,\"box\":[0.1,0.2,0.8,0.6]},";
    for at in 0..10_000 {
        let slides = verse.repeat(40);
        put(
            &library,
            &format!("Songs/\u{41f}\u{435}\u{441}\u{43d}\u{44f} {at}.sppres"),
            &format!("{{\"id\":\"{at}\",\"slides\":[{slides}{at}]}}"),
        );
    }
    let size: u64 = covered(&library).unwrap().iter().map(|item| item.size).sum();
    let began = Instant::now();
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    eprintln!(
        "10,000 songs, {} MB: copied in {:.2} s to {} KB",
        size / 1_000_000,
        began.elapsed().as_secs_f64(),
        copy.record.bytes / 1000
    );
    let began = Instant::now();
    at_start(&library, "1.2.0", Some("1.1.0"), NOW + 60, &free);
    eprintln!("a start that finds it made: {:.2} s", began.elapsed().as_secs_f64());
    for at in 0..5_000 {
        put(&library, &format!("Songs/\u{41f}\u{435}\u{441}\u{43d}\u{44f} {at}.sppres"), "{}");
    }
    let began = Instant::now();
    let back = put_back(&library, &copy.name, "1.2.0", NOW + 120, &free).unwrap();
    eprintln!("put back, {} files changed since: {:.2} s", back.written, began.elapsed().as_secs_f64());
    assert_eq!(back.written, 5_000);
    std::fs::remove_dir_all(&library).unwrap();
}
