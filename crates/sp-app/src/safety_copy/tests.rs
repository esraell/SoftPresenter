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
        ("services.json", "[{\"id\":\"p\",\"items\":[\"a\",\"b\"]}]"),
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
    let held: Vec<String> = read(&library, &copy).unwrap().into_keys().collect();
    assert_eq!(
        held,
        [
            "Songs/Amazing Grace.sppres",
            "Songs/\u{411}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c} 1.sppres",
            "Themes/Main theme.sptheme",
            "preferences.json",
            "services.json",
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
        put(&library, "services.json", &format!("[{at}]"));
        make(&library, &update(from, to, NOW + at as i64 * 7 * DAY), &free).unwrap();
    }
    let kept: Vec<String> = list(&library).into_iter().map(|copy| copy.record.to).collect();
    assert_eq!(kept, ["1.5.0", "1.4.0", "1.3.0"]);
    assert_eq!(in_folder(&library).len(), 3, "nothing of the others is left");
    // The work done since, kept when something was put back, is never one of the three.
    let oldest = list(&library).pop().unwrap();
    let back = put_back(&library, &oldest.name, "1.5.0", NOW + 40 * DAY, &free).unwrap();
    for (at, to) in ["1.6.0", "1.7.0", "1.8.0", "1.9.0"].into_iter().enumerate() {
        put(&library, "services.json", &format!("[1{at}]"));
        make(&library, &update("1.5.0", to, NOW + (50 + at as i64) * DAY), &free).unwrap();
    }
    assert!(list(&library).contains(&back.before));
    assert_eq!(list(&library).len(), 4);
}

/// A copy of the work done since, made on day `day`, with something of its own in it.
fn since_copy(library: &Path, why: Why, day: i64) -> Copy {
    put(library, "services.json", &format!("[\"day {day}\"]"));
    make(library, &Ask { why, from: "1.2.0", to: "1.1.0", now: NOW + day * DAY }, &free).unwrap()
}

/// One byte in the middle of a copy's zip is another.
fn damage(library: &Path, copy: &Copy) {
    let zip = library.join(FOLDER).join(&copy.name).join(ZIP);
    let mut bytes = std::fs::read(&zip).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&zip, bytes).unwrap();
}

#[test]
fn the_last_five_made_before_putting_back_are_kept() {
    let library = library("five");
    let first = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    for day in 1..=8 {
        put(&library, "services.json", &format!("[{day}]"));
        put_back(&library, &first.name, "1.2.0", NOW + day * DAY, &free).unwrap();
    }
    let days: Vec<i64> = list(&library).iter().map(|copy| (copy.record.made - NOW) / DAY).collect();
    assert_eq!(days, [8, 7, 6, 5, 4, 0], "and the one made before the update");
    assert_eq!(in_folder(&library).len(), 6, "nothing of the others is left");
    let bytes: u64 = list(&library).iter().map(|copy| copy.record.bytes).sum();
    assert!(room_taken(&library) > bytes, "the zips and what is said of them");
}

/// What a putting back under way goes by, and what a newer version is still to find its settings
/// in, stay however old they are, until they are done with.
#[test]
fn a_copy_still_needed_is_never_one_too_many() {
    let library = library("needed");
    let copies: Vec<Copy> = (1..=9).map(|day| since_copy(&library, Why::PutBack, day)).collect();
    let under = Under { copy: copies[0].name.clone(), before: copies[1].name.clone(), undo: false };
    let note = library.join(FOLDER).join(PUTTING_BACK);
    std::fs::write(&note, "not a note").unwrap();
    prune_since(&library);
    assert_eq!(list(&library).len(), 9, "nobody knows what it needs");
    std::fs::write(&note, serde_json::to_vec(&under).unwrap()).unwrap();
    note_going_back(&library, &copies[2]).unwrap();
    prune_since(&library);
    let kept = |ones: &[usize]| {
        let mut names: Vec<String> = ones.iter().map(|at| copies[*at].name.clone()).collect();
        let mut have: Vec<String> = list(&library).into_iter().map(|copy| copy.name).collect();
        names.sort();
        have.sort();
        assert_eq!(have, names);
    };
    kept(&[0, 1, 2, 4, 5, 6, 7, 8]);
    std::fs::remove_file(&note).unwrap();
    note_went_back(&library, &[]).unwrap();
    at_start(&library, "1.2.0", Some("1.2.0"), NOW + 10 * DAY, &free);
    kept(&[4, 5, 6, 7, 8]);
}

/// Damaged copies, and ones of a library that lost its songs, never push the last good one out.
#[test]
fn the_last_good_copy_is_never_one_too_many() {
    let without = library("last with songs");
    let good = since_copy(&without, Why::PutBack, 1);
    std::fs::remove_dir_all(without.join("Songs")).unwrap();
    for day in 2..=8 {
        since_copy(&without, Why::GoingBack, day);
    }
    prune_since(&without);
    assert!(list(&without).contains(&good), "the only one with songs");
    assert_eq!(list(&without).len(), 6);

    let library = library("last whole");
    let good = since_copy(&library, Why::PutBack, 1);
    for day in 2..=8 {
        let copy = since_copy(&library, Why::PutBack, day);
        damage(&library, &copy);
    }
    prune_since(&library);
    assert!(list(&library).contains(&good), "the newer ones are damaged");
}

#[test]
fn an_update_tried_again_takes_one_place_only() {
    let library = library("again");
    let first = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    assert_eq!(make(&library, &update("1.1.0", "1.2.0", NOW + 60), &free).unwrap(), first, "nothing changed");
    put(&library, "services.json", "[\"changed\"]");
    let second = make(&library, &update("1.1.0", "1.2.0", NOW + 120), &free).unwrap();
    assert_eq!(list(&library), [second]);
}

#[test]
fn a_full_disk_says_so_and_changes_nothing() {
    let library = library("full");
    make(&library, &update("1.0.1", "1.1.0", NOW), &free).unwrap();
    put(&library, "services.json", "[\"new\"]");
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
    put(&library, "services.json", "[\"since\"]");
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
    assert_eq!(back.changed, Changed { written: 3, removed: 1, left: 0 });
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
    for full_at in [Step::File(0), Step::File(1), Step::Swap(0), Step::Swap(1)] {
        let gate = move |step| if step == full_at { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
        assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW + DAY, &gate).unwrap_err().why, Problem::Full);
        assert_eq!(whole(&library), since, "stopped at {full_at:?}, and nothing half-written is left");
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
    for (at, cut_at) in [Step::File(1), Step::Swap(0), Step::Swap(1)].into_iter().enumerate() {
        let library = library(&format!("power{at}"));
        let was = whole(&library);
        let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
        put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":1}");
        put(&library, "Songs/New.sppres", "{\"new\":1}");
        put(&library, "preferences.json", "{\"changed\":1}");
        let since = whole(&library);
        let reached = Cell::new(false);
        let cut = |step| {
            if step == cut_at {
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
        // Each file is the one it was or the one it is to be, never a part of one.
        for (name, bytes) in whole(&library).iter().filter(|(name, _)| !name.ends_with(".part")) {
            assert!(was.get(name) == Some(bytes) || since.get(name) == Some(bytes), "{name}");
        }
        let (said, _) = at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free);
        assert_eq!(said, [Said::Finished]);
        assert_eq!(whole(&library), was);
        assert_eq!(at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free).0, [], "said once");
    }
}

/// The disk stays full, so not even the undoing can be done: the next start does it.
#[test]
fn an_undoing_that_fails_too_is_done_at_the_next_start() {
    let library = library("undo later");
    put(&library, "atem.json", r#"{"address":"10.0.0.9","allowed":["cut"]}"#);
    put(&library, TIMELYCHURCH, r#"{"church_id":7,"connected":true,"songs":["old"]}"#);
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    std::fs::remove_file(library.join("atem.json")).unwrap();
    put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":1}");
    put(&library, "Songs/New.sppres", "{\"new\":1}");
    put(&library, "preferences.json", "{\"updates_daily\":false}");
    put(&library, TIMELYCHURCH, r#"{"church_id":7,"connected":false,"songs":["new"]}"#);
    put(&library, "Songs/\u{411}\u{43b}\u{430}\u{433}\u{43e}\u{434}\u{430}\u{442}\u{44c} 1.sppres", "{\"c\":1}");
    let since = whole(&library);
    // Four files differ: three are replaced when the disk fills.
    let full = |step| match step {
        Step::Swap(3) | Step::Undo => Err(io::ErrorKind::StorageFull.into()),
        _ => Ok(()),
    };
    assert_eq!(put_back(&library, &copy.name, "1.2.0", NOW + DAY, &full).unwrap_err().why, Problem::Full);
    assert_ne!(whole(&library), since, "half put back");
    let (said, log) = at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free);
    assert_eq!(said, [], "{log:?}");
    assert_eq!(whole(&library), since, "to the byte, and nothing allowed again");
    assert!(!library.join(FOLDER).join(PUTTING_BACK).exists());
}

/// What says who or what may do something, or connects to something, as it was when the copy was
/// made; each was taken away or made stricter since.
const ALLOWED_THEN: [(&str, &str); 12] = [
    ("mixer.json", r#"{"address":"10.0.0.5","allow":{"mutes":true},"follow":[{"camera":1}]}"#),
    (
        "mixer-on-0a1b.json",
        r#"{"connect":true,"automations":true,"settings":{"address":"10.0.0.5","allow":{"mutes":true}}}"#,
    ),
    ("mixer-on-another.json", r#"{"connect":true,"automations":true,"settings":{"address":"10.0.0.6"}}"#),
    ("atem.json", r#"{"address":"10.0.0.9","allowed":{"cut":true}}"#),
    ("atem-on-0a1b.json", r#"{"connect":true,"settings":{"address":"10.0.0.9","allowed":{"cut":true}}}"#),
    ("outputs.json", r#"[{"id":"webhook-1","kind":"webhook","target":"https://example.com/key"}]"#),
    ("outputs-on-0a1b.json", r#"{"on":["webhook-1"]}"#),
    ("sources.json", r#"[{"name":"giving","kind":"fetch","url":"https://example.com/x"}]"#),
    ("sources-on-0a1b.json", r#"{"on":["giving"]}"#),
    ("deck.json", r#"{"role":"control","on":["CL1"]}"#),
    ("mirror.json", r#"{"on":true,"ask":false}"#),
    ("a-later-versions-doors.json", r#"{"open":true}"#),
];

/// Putting a copy back, undoing that, finishing it and bringing back what an older version left out
/// never give a permission or a connection back: not one removed, nor one made stricter.
#[test]
fn nothing_taken_away_since_is_allowed_again() {
    for gone in [true, false] {
        let library = library(&format!("allowed {gone}"));
        for (name, then) in ALLOWED_THEN {
            put(&library, name, then);
        }
        put(&library, "canva-sync.json", r#"{"design":"x"}"#);
        put(&library, TIMELYCHURCH, r#"{"church_id":7,"connected":true,"scopes":["all"]}"#);
        let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
        let old = read(&library, &copy).unwrap();
        assert!(!old.contains_key("ai-assistants.json") && !old.contains_key("remote/devices.json"));

        let taken_away: Vec<&str> =
            ALLOWED_THEN.iter().map(|(name, _)| *name).chain(["canva-sync.json", TIMELYCHURCH]).collect();
        for name in &taken_away {
            if gone {
                std::fs::remove_file(library.join(name)).unwrap();
            } else {
                put(&library, name, r#"{"church_id":7,"off":true}"#);
            }
        }
        std::fs::remove_file(library.join("ai-assistants.json")).unwrap();
        std::fs::remove_file(library.join("remote/devices.json")).unwrap();
        put(&library, "preferences.json", r#"{"language":"de","updates_daily":false}"#);
        put(&library, "a-new-door.json", "{}");
        let now = whole(&library);
        let same = |when: &str| {
            let got = whole(&library);
            for name in taken_away.iter().chain(&["ai-assistants.json", "remote/devices.json", "a-new-door.json"]) {
                assert_eq!(got.get(*name), now.get(*name), "{name}, {when}");
            }
            let prefs: Value = serde_json::from_slice(&got["preferences.json"]).unwrap();
            assert_eq!(prefs["updates_daily"], false, "{when}");
        };

        // Undone, then cut off and finished, then done.
        let fails = |step| if step == Step::Swap(0) { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
        put_back(&library, &copy.name, "1.2.0", NOW + DAY, &fails).unwrap_err();
        same("undone");
        let cut = |step| if step == Step::Swap(0) { panic!("the power goes") } else { Ok(()) };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &cut);
        }))
        .unwrap_err();
        assert_eq!(at_start(&library, "1.2.0", Some("1.2.0"), NOW + DAY, &free).0, [Said::Finished]);
        same("finished");
        let prefs: Value = serde_json::from_str(&text(&library, "preferences.json")).unwrap();
        assert_eq!(prefs["language"], "ru", "the other choices are the copy's");
        put(&library, "preferences.json", r#"{"language":"de","updates_daily":false}"#);
        put_back(&library, &copy.name, "1.2.0", NOW + 2 * DAY, &free).unwrap();
        same("put back");

        // The other way round: brought back at the newer version's first start, with a switch the
        // older one didn't know.
        for (name, _) in ALLOWED_THEN {
            put(&library, name, r#"{"a_newer_switch":true}"#);
        }
        let ask = Ask { why: Why::GoingBack, from: "1.2.0", to: "1.1.0", now: NOW + 3 * DAY };
        let going = make(&library, &ask, &free).unwrap();
        note_going_back(&library, &going).unwrap();
        for (name, _) in ALLOWED_THEN {
            if now.contains_key(name) {
                put(&library, name, "{\"off\":true}")
            } else {
                std::fs::remove_file(library.join(name)).unwrap()
            }
        }
        let before = whole(&library);
        at_start(&library, "1.2.0", Some("1.1.0"), NOW + 4 * DAY, &free);
        let after = whole(&library);
        for (name, _) in ALLOWED_THEN {
            assert_eq!(after.get(name), before.get(name), "{name}, brought back");
        }
    }
}

/// Every settings file the app reads whole is either work, which goes back, or stays as it is. A
/// new one doesn't compile here until it is said which.
#[test]
fn every_settings_file_goes_back_or_stays_on_purpose() {
    use crate::whole_file::What;
    let said = |what: What| match what {
        What::Screens => ("screens.json", true),
        What::Settings => ("preferences.json", true),
        What::MediaList => ("media.json", true),
        What::Audio => ("audio.json", true),
        What::Macros => ("macros.json", true),
        What::Timers => ("timers.json", true),
        What::LiveValues => ("live-values.json", true),
        What::Playlists => ("services.json", true),
        What::Libraries => ("libraries.json", true),
        What::Messages => ("messages.json", true),
        What::Props => ("props.json", true),
        What::StageLayouts => ("stage-layouts.json", true),
        What::BiblePage => ("bible-page.json", true),
        What::BibleHistory => ("bible-history.json", true),
        What::Mixer => (crate::mixer::store::FILE, false),
        What::Atem => (crate::atem::FILE, false),
        What::Sources => ("sources.json", false),
        What::Outputs => (crate::outputs::config::FILE_NAME, false),
    };
    use What::*;
    for what in [
        Screens,
        Settings,
        MediaList,
        Audio,
        Macros,
        Timers,
        LiveValues,
        Playlists,
        Libraries,
        Messages,
        Props,
        StageLayouts,
        BiblePage,
        BibleHistory,
        Mixer,
        Atem,
        Sources,
        Outputs,
    ] {
        let (name, back) = said(what);
        assert!(is_covered(name), "{name}");
        assert_eq!(goes_back(name), back, "{name}");
    }
    for name in ["mirror.json", "deck.json", "canva-sync.json", "ai-assistants.json", "anything-new.json"] {
        assert!(!goes_back(name), "{name}");
    }
}

/// The update spoiled the library, the person went back, and it goes in again the same day: the
/// copy from before it first went in is the only one with the work whole, and stays.
#[test]
fn the_copy_from_before_a_version_that_was_used_is_never_replaced() {
    let library = library("spoiled");
    let good = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    at_start(&library, "1.2.0", Some("1.1.0"), NOW + 60, &free);
    assert_eq!(list(&library), std::slice::from_ref(&good), "the start needs no other");
    put(&library, "services.json", "[\"spoiled\"]");
    // Gone back to 1.1.0, and 1.2.0 comes again within the hour, by hand and then by the updater.
    at_start(&library, "1.2.0", Some("1.1.0"), NOW + 600, &free);
    assert_eq!(list(&library).len(), 2, "the work done since is copied too");
    put(&library, "services.json", "[\"spoiled more\"]");
    make(&library, &update("1.1.0", "1.2.0", NOW + 1200), &free).unwrap();
    assert!(list(&library).contains(&good));
}

/// A library whose songs are gone never takes a copy that has them away.
#[test]
fn a_copy_without_songs_deletes_none() {
    let library = library("no songs");
    for (at, to) in ["1.1.0", "1.2.0", "1.3.0"].into_iter().enumerate() {
        put(&library, "services.json", &format!("[{at}]"));
        make(&library, &update("1.0.1", to, NOW + at as i64 * 7 * DAY), &free).unwrap();
    }
    std::fs::remove_dir_all(library.join("Songs")).unwrap();
    make(&library, &update("1.3.0", "1.4.0", NOW + 30 * DAY), &free).unwrap();
    assert_eq!(list(&library).len(), 4);
}

/// The library's drive is unplugged: said, and no empty copy or folder is made in its place.
#[test]
fn a_library_that_isnt_there_is_never_copied() {
    let library = library("unplugged");
    std::fs::remove_dir_all(&library).unwrap();
    assert!(make(&library, &update("1.1.0", "1.2.0", NOW), &free).is_err());
    assert!(!library.exists());
}

/// A song another computer saves in the synced library after the copy of it was made: no copy has
/// it, so it stays.
#[test]
fn a_file_changed_meanwhile_stays_as_it_is() {
    let library = library("meanwhile");
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":1}");
    put(&library, "Songs/New.sppres", "{\"new\":1}");
    put(&library, "services.json", "[]");
    let gate = |step| {
        if step == Step::Name {
            put(&library, "Songs/Amazing Grace.sppres", "{\"changed\":2}");
            put(&library, "Songs/New.sppres", "{\"new\":2}");
        }
        Ok(())
    };
    let back = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &gate).unwrap();
    assert_eq!(back.changed, Changed { written: 1, removed: 0, left: 2 });
    assert_eq!(text(&library, "Songs/Amazing Grace.sppres"), "{\"changed\":2}");
    assert_eq!(text(&library, "Songs/New.sppres"), "{\"new\":2}");
}

#[test]
fn a_damaged_copy_isnt_listed() {
    let library = library("not listed");
    let first = make(&library, &update("1.0.1", "1.1.0", NOW), &free).unwrap();
    put(&library, "services.json", "[]");
    let second = make(&library, &update("1.1.0", "1.2.0", NOW + 7 * DAY), &free).unwrap();
    assert_eq!(list_checked(&library).len(), 2);
    let zip = library.join(FOLDER).join(&second.name).join(ZIP);
    let mut bytes = std::fs::read(&zip).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::remove_file(&zip).unwrap();
    std::fs::write(&zip, bytes).unwrap();
    std::fs::File::options().write(true).open(&zip).unwrap().set_modified(UNIX_EPOCH + START_WAITS).unwrap();
    assert_eq!(list_checked(&library), [first]);
}

/// Gone back twice, 1.3 to 1.2 and then to 1.1: each newer version finds its own settings again.
#[test]
fn going_back_twice_loses_no_settings() {
    let library = library("twice");
    put(&library, "preferences.json", r#"{"language":"ru","two":2,"three":3}"#);
    let back = |from, to, now| {
        let copy = make(&library, &Ask { why: Why::GoingBack, from, to, now }, &free).unwrap();
        note_going_back(&library, &copy).unwrap();
    };
    back("1.3.0", "1.2.0", NOW);
    put(&library, "preferences.json", r#"{"language":"ru","two":2}"#);
    back("1.2.0", "1.1.0", NOW + DAY);
    put(&library, "preferences.json", r#"{"language":"de"}"#);
    let prefs = || serde_json::from_str::<Value>(&text(&library, "preferences.json")).unwrap();
    assert_eq!(at_start(&library, "1.2.0", Some("1.1.0"), NOW + 2 * DAY, &free).0, [Said::BroughtBack]);
    assert_eq!(prefs(), serde_json::json!({"language": "de", "two": 2}));
    assert_eq!(at_start(&library, "1.3.0", Some("1.2.0"), NOW + 3 * DAY, &free).0, [Said::BroughtBack]);
    assert_eq!(prefs(), serde_json::json!({"language": "de", "two": 2, "three": 3}));
    assert!(!library.join(FOLDER).join(WENT_BACK).exists());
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
    put(&library, "services.json", "[]");
    for last in [Some("1.2.0"), Some("1.3.0"), None, Some("rubbish")] {
        at_start(&library, "1.2.0", last, NOW + DAY, &free);
        assert_eq!(list(&library), copies, "{last:?}");
    }
    // The one made as the update went in is enough, though the quit saved something after.
    make(&library, &update("1.2.0", "1.3.0", NOW + 2 * DAY), &free).unwrap();
    put(&library, "services.json", "[1]");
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
    eprintln!("put back, {} files changed since: {:.2} s", back.changed.written, began.elapsed().as_secs_f64());
    assert_eq!(back.changed.written, 5_000);
    std::fs::remove_dir_all(&library).unwrap();
}
