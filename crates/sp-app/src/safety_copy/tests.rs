use std::cell::Cell;
use std::collections::BTreeSet;

use serde_json::json;
use sp_model::Uuid;

use super::*;

const NOW: i64 = 1_798_000_000;
const DAY: i64 = 24 * 60 * 60;

/// A library in a folder with Cyrillic letters and spaces in its name.
fn library(name: &str) -> PathBuf {
    let dir = crate::test_folder::folder().join(format!(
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

        // The other way round: brought back at the newer version's first start, with a field the
        // older one didn't know, which comes back in a file of the work.
        for (name, _) in ALLOWED_THEN {
            put(&library, name, r#"{"objects":[{"id":1,"value_links":{}}]}"#);
        }
        let ask = Ask { why: Why::GoingBack, from: "1.2.0", to: "1.0.2", now: NOW + 3 * DAY };
        let going = make(&library, &ask, &free).unwrap();
        note_going_back(&library, &going).unwrap();
        for (name, _) in ALLOWED_THEN {
            if now.contains_key(name) {
                put(&library, name, r#"{"objects":[{"id":1}]}"#)
            } else {
                std::fs::remove_file(library.join(name)).unwrap()
            }
        }
        let before = whole(&library);
        at_start(&library, "1.2.0", Some("1.0.2"), NOW + 4 * DAY, &free);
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

/// Whether "foo" and "Foo" are one file in this folder, tried there: a Mac's disk can be either.
fn ignores_capitals(folder: &Path) -> bool {
    let probe = folder.join("a probe");
    std::fs::write(&probe, "").unwrap();
    let same = folder.join("A PROBE").exists();
    std::fs::remove_file(probe).unwrap();
    same
}

/// The files in Songs of a name, whatever its capitals.
fn songs_named(library: &Path, name: &str) -> Vec<String> {
    let songs = std::fs::read_dir(library.join("Songs")).unwrap();
    let mut found: Vec<String> = songs.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    found.retain(|song| song.to_lowercase() == name);
    found.sort();
    found
}

/// A song renamed only in its capitals since the copy, on a disk where that is the same file: it
/// is never taken away as one that came since, and one changed too gets the copy's words, or its
/// own again where the putting back fails.
#[test]
fn a_song_renamed_in_its_capitals_only_stays() {
    for (words, fails) in
        [("{\"id\":\"f\"}", false), ("{\"id\":\"f\",\"new\":1}", false), ("{\"id\":\"f\",\"new\":1}", true)]
    {
        let library = library("capitals");
        if !ignores_capitals(&library) {
            return;
        }
        put(&library, "Songs/foo.sppres", "{\"id\":\"f\"}");
        let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
        std::fs::rename(library.join("Songs/foo.sppres"), library.join("Songs/Foo.sppres")).unwrap();
        put(&library, "Songs/Foo.sppres", words);
        put(&library, "services.json", "[]");
        // The song is swapped first; the services fail.
        let gate = |step| if fails && step == Step::Swap(1) { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
        let back = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &gate);
        assert_eq!(songs_named(&library, "foo.sppres").len(), 1, "{words}, {fails}");
        if fails {
            assert!(back.is_err());
            assert_eq!(text(&library, "Songs/Foo.sppres"), words, "undone");
            assert_eq!(text(&library, "services.json"), "[]", "undone");
        } else {
            let written = if words.contains("new") { 2 } else { 1 };
            assert_eq!(back.unwrap().changed, Changed { written, removed: 0, left: 0 });
            assert_eq!(text(&library, "Songs/Foo.sppres"), "{\"id\":\"f\"}");
        }
    }
}

/// Songs of these names in a copy, each with these words.
fn songs(names: &[&str], words: &str) -> Files {
    let held = || Held { bytes: words.as_bytes().to_vec(), mode: None };
    names.iter().map(|name| (format!("Songs/{name}.sppres"), held())).collect()
}

/// The song isn't there as the putting back begins (a synced folder, a power cut before): what is
/// written then is the copy's, though the library as it was calls it by other capitals.
#[test]
fn a_song_just_written_is_never_taken_away_by_its_other_capitals() {
    let library = library("capitals missing");
    if !ignores_capitals(&library) {
        return;
    }
    let changed = write_back(&library, &songs(&["foo"], "{}"), &songs(&["Foo"], "{}"), &free).unwrap();
    assert_eq!(changed, Changed { written: 1, removed: 0, left: 0 });
    assert_eq!(text(&library, "Songs/foo.sppres"), "{}");
}

/// The same on every disk of a Mac and Linux: a name that leads nowhere as the paths are compared,
/// and to the copy's song after the writes, stays.
#[cfg(unix)]
#[test]
fn a_name_that_comes_to_the_copys_song_while_it_is_written_stays() {
    let library = library("there again");
    let link = library.join("Songs/other.sppres");
    let gate = |step: Step| -> io::Result<()> {
        if step == Step::File(0) {
            assert!(!library.join("Songs/foo.sppres").exists());
            std::os::unix::fs::symlink("foo.sppres", &link)?;
        }
        Ok(())
    };
    let changed = write_back(&library, &songs(&["foo"], "{}"), &songs(&["other"], "{}"), &gate).unwrap();
    assert_eq!(changed, Changed { written: 1, removed: 0, left: 0 });
    assert_eq!(text(&library, "Songs/other.sppres"), "{}");
}

/// A song of the copy is gone again after the writes (another computer took it away): whether
/// another name was that song can't be told any more, so it stays.
#[test]
fn what_cant_be_told_is_kept() {
    let library = library("not told");
    put(&library, "Songs/a.sppres", "{}");
    put(&library, "Songs/came since.sppres", "{}");
    let gate = |step: Step| -> io::Result<()> {
        if step == Step::Swap(0) {
            std::fs::remove_file(library.join("Songs/a.sppres"))?;
        }
        Ok(())
    };
    let changed = write_back(&library, &songs(&["a", "b"], "{}"), &songs(&["a", "came since"], "{}"), &gate).unwrap();
    assert_eq!(changed, Changed { written: 1, removed: 0, left: 1 });
    assert_eq!(text(&library, "Songs/came since.sppres"), "{}");
}

/// Two spellings of one file are one, told on every disk: a second name of it stands in for other
/// capitals on a Mac and Linux, where a file is told by its number.
#[test]
fn two_spellings_of_one_file_are_one() {
    let library = library("one file");
    let at = |name: &str| file_at(&library.join(format!("Songs/{name}.sppres"))).ok();
    put(&library, "Songs/foo.sppres", "{}");
    put(&library, "Songs/same words.sppres", "{}");
    let other = if cfg!(unix) { "other" } else { "FOO" };
    if cfg!(unix) {
        std::fs::hard_link(library.join("Songs/foo.sppres"), library.join("Songs/other.sppres")).unwrap();
    }
    assert!(at("foo").is_some());
    assert_eq!(at("foo"), at(other));
    assert_ne!(at("foo"), at("same words"));
    assert_eq!(at("none"), None);

    // And none that is a file of the copy is taken away; one that only holds the same is.
    let since = songs(&[other, "same words"], "{}");
    let changed = write_back(&library, &songs(&["foo"], "{}"), &since, &free).unwrap();
    assert_eq!(changed, Changed { written: 0, removed: 1, left: 0 });
    assert!(at("foo").is_some() && at("foo") == at(other));
    assert_eq!(at("same words"), None);

    // One changed since as well gets the copy's words: it was the library's by its other name.
    put(&library, "Songs/foo.sppres", "{\"new\":1}");
    let since = songs(&[other], "{\"new\":1}");
    let changed = write_back(&library, &songs(&["foo"], "{}"), &since, &free).unwrap();
    assert_eq!((changed.written, changed.left), (1, 0));
    assert_eq!(text(&library, "Songs/foo.sppres"), "{}");
}

/// Two names in Songs that lead to one file, and the song changed since: it is put back once, and
/// undone once.
#[cfg(unix)]
#[test]
fn two_names_of_one_song_are_put_back() {
    let library = library("links");
    put(&library, "Songs/a.sppres", "{\"was\":1}");
    std::os::unix::fs::symlink("a.sppres", library.join("Songs/b.sppres")).unwrap();
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/a.sppres", "{\"new\":1}");
    put(&library, "services.json", "[]");
    let is_link = || std::fs::symlink_metadata(library.join("Songs/b.sppres")).unwrap().is_symlink();
    // The song is swapped first; the services fail.
    let full = |step| if step == Step::Swap(1) { Err(io::ErrorKind::StorageFull.into()) } else { Ok(()) };
    let failed = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &full).unwrap_err();
    assert_eq!(failed.why, Problem::Full);
    assert_eq!(text(&library, "Songs/a.sppres"), "{\"new\":1}", "undone");
    assert!(!library.join(FOLDER).join(PUTTING_BACK).exists(), "undone to its end");
    let back = put_back(&library, &copy.name, "1.2.0", NOW + 2 * DAY, &free).unwrap();
    assert_eq!(back.changed, Changed { written: 2, removed: 0, left: 0 });
    assert_eq!(text(&library, "Songs/a.sppres"), "{\"was\":1}");
    assert!(is_link());

    // A copy that has two songs where there is one now: the first is put back, the other is said.
    let mut two = songs(&["a"], "{\"a\":1}");
    two.extend(songs(&["b"], "{\"b\":1}"));
    let changed = write_back(&library, &two, &songs(&["a", "b"], "{\"was\":1}"), &free).unwrap();
    assert_eq!(changed, Changed { written: 1, removed: 0, left: 1 });
    assert_eq!(text(&library, "Songs/a.sppres"), "{\"a\":1}");
    assert!(is_link());
}

/// What the version gone back to left out of a song with two names comes back by one write.
#[cfg(unix)]
#[test]
fn a_song_of_two_names_gets_its_fields_back() {
    let library = library("links brought back");
    let full = r#"{"objects":[{"id":1,"value_links":{}}]}"#;
    put(&library, "Songs/a.sppres", full);
    std::os::unix::fs::symlink("a.sppres", library.join("Songs/b.sppres")).unwrap();
    went(&library, "1.1.0", "1.0.2", NOW);
    put(&library, "Songs/a.sppres", r#"{"objects":[{"id":1}]}"#);
    let (said, log) = at_start(&library, "1.1.0", Some("1.0.2"), NOW + DAY, &free);
    assert_eq!(said, [Said::BroughtBack], "{log:?}");
    assert_eq!(value(&library, "Songs/b.sppres"), serde_json::from_str::<Value>(full).unwrap());
}

/// Two hard links to one song are two places on the disk: each gets the copy's words.
#[cfg(unix)]
#[test]
fn two_hard_links_to_one_song_are_both_put_back() {
    let library = library("hard links");
    put(&library, "Songs/a.sppres", "{\"was\":1}");
    std::fs::hard_link(library.join("Songs/a.sppres"), library.join("Songs/b.sppres")).unwrap();
    let copy = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/a.sppres", "{\"new\":1}");
    assert_eq!(text(&library, "Songs/b.sppres"), "{\"new\":1}");
    let back = put_back(&library, &copy.name, "1.2.0", NOW + DAY, &free).unwrap();
    assert_eq!(back.changed, Changed { written: 2, removed: 0, left: 0 });
    for name in ["Songs/a.sppres", "Songs/b.sppres"] {
        assert_eq!(text(&library, name), "{\"was\":1}", "{name}");
    }
}

/// Whether `Songs/Foo` may go where the copy has `Songs/foo` and the folder lists these files.
fn capitals_may_go(listed: &[&str]) -> bool {
    let copy = songs(&["foo", "same words"], "{}");
    let listed = |folder: &str| -> io::Result<Vec<String>> {
        assert_eq!(folder, "Songs");
        Ok(listed.iter().map(|name| format!("{name}.sppres")).collect())
    };
    may_go("Songs/Foo.sppres", &by_letters(&copy), &listed).unwrap()
}

/// A disk that ignores capitals has one of the two, by either name: it is the copy's song.
#[test]
fn one_file_by_two_capitals_never_goes() {
    assert!(!capitals_may_go(&["foo", "same words"]), "listed as the copy calls it");
    assert!(!capitals_may_go(&["Foo", "same words"]), "listed as it was renamed");
}

/// Which it is can't be told where the folder can't be listed.
#[test]
fn capitals_never_go_where_the_folder_cant_be_listed() {
    let copy = songs(&["foo"], "{}");
    let refused = |_: &str| -> io::Result<Vec<String>> { Err(io::ErrorKind::PermissionDenied.into()) };
    assert!(may_go("Songs/Foo.sppres", &by_letters(&copy), &refused).is_err());
}

/// A disk that tells capitals apart has both: the one that isn't the copy's may go. And one the
/// copy has by no capitals may, without the folder being asked.
#[test]
fn two_files_by_two_capitals_are_two() {
    assert!(capitals_may_go(&["Foo", "foo", "same words"]));
    let copy = songs(&["foo"], "{}");
    let never = |_: &str| -> io::Result<Vec<String>> { panic!("asked") };
    assert!(may_go("Songs/bar.sppres", &by_letters(&copy), &never).unwrap());
}

/// Where capitals make two files, they are two: one that came since is taken away though it holds
/// the same, and the copy's own stays; and both stay where the copy has both.
#[test]
fn two_songs_that_differ_in_capitals_stay_two() {
    let library = library("two capitals");
    if ignores_capitals(&library) {
        return;
    }
    put(&library, "Songs/foo.sppres", "{\"id\":\"f\"}");
    let one = make(&library, &update("1.1.0", "1.2.0", NOW), &free).unwrap();
    put(&library, "Songs/Foo.sppres", "{\"id\":\"f\"}");
    let both = make(&library, &update("1.2.0", "1.3.0", NOW + DAY), &free).unwrap();
    let back = put_back(&library, &one.name, "1.3.0", NOW + 2 * DAY, &free).unwrap();
    assert_eq!(back.changed, Changed { written: 0, removed: 1, left: 0 });
    assert_eq!(songs_named(&library, "foo.sppres"), ["foo.sppres"]);
    let back = put_back(&library, &both.name, "1.3.0", NOW + 3 * DAY, &free).unwrap();
    assert_eq!(back.changed, Changed { written: 1, removed: 0, left: 0 });
    assert_eq!(songs_named(&library, "foo.sppres"), ["Foo.sppres", "foo.sppres"]);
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

/// What 1.0.2 saves, by type (see the file's head).
const SHAPE_1_0_2: &str = include_str!("shape-1.0.2.txt");

/// Each type (or kind of one) in [`SHAPE_1_0_2`]: the source it is in, its name, its fields.
fn shape() -> impl Iterator<Item = (&'static str, &'static str, BTreeSet<&'static str>)> {
    SHAPE_1_0_2.lines().filter(|line| !line.starts_with('#')).map(|line| {
        let (of, fields) = line.split_once(": ").expect(line);
        let (source, name) = of.split_once(' ').expect(line);
        (source, name, fields.split(' ').collect())
    })
}

/// The fields 1.0.2 saves of a type.
fn known(name: &str) -> BTreeSet<&'static str> {
    shape().find(|(_, of, _)| *of == name).unwrap_or_else(|| panic!("no {name}")).2
}

/// The sources [`SHAPE_1_0_2`] names, as they are now.
fn source(path: &str) -> &'static str {
    match path {
        "sp-app/src/audio.rs" => include_str!("../audio.rs"),
        "sp-app/src/backdrop.rs" => include_str!("../backdrop.rs"),
        "sp-app/src/key_table.rs" => include_str!("../key_table.rs"),
        "sp-app/src/libraries.rs" => include_str!("../libraries.rs"),
        "sp-app/src/macros.rs" => include_str!("../macros.rs"),
        "sp-app/src/media.rs" => include_str!("../media.rs"),
        "sp-app/src/messages.rs" => include_str!("../messages.rs"),
        "sp-app/src/props.rs" => include_str!("../props.rs"),
        "sp-app/src/screens.rs" => include_str!("../screens.rs"),
        "sp-app/src/service.rs" => include_str!("../service.rs"),
        "sp-app/src/timers.rs" => include_str!("../timers.rs"),
        "sp-model/src/action.rs" => include_str!("../../../sp-model/src/action.rs"),
        "sp-model/src/build.rs" => include_str!("../../../sp-model/src/build.rs"),
        "sp-model/src/format.rs" => include_str!("../../../sp-model/src/format.rs"),
        "sp-model/src/link.rs" => include_str!("../../../sp-model/src/link.rs"),
        "sp-model/src/spans.rs" => include_str!("../../../sp-model/src/spans.rs"),
        "sp-model/src/theme.rs" => include_str!("../../../sp-model/src/theme.rs"),
        "sp-model/src/transition.rs" => include_str!("../../../sp-model/src/transition.rs"),
        "sp-model/src/types.rs" => include_str!("../../../sp-model/src/types.rs"),
        _ => panic!("{path} isn't read"),
    }
}

/// The fields of a type in its source, and of each kind of it (`ObjectKind.Image`), but for those
/// never saved.
fn fields_in(source: &'static str, name: &str) -> BTreeMap<String, BTreeSet<&'static str>> {
    let opens = |line: &&str| {
        let head = line.split(['{', '<']).next().unwrap_or_default().trim_end();
        let head = head.strip_prefix("pub(crate) ").or(head.strip_prefix("pub ")).unwrap_or(head);
        line.ends_with('{') && (head == format!("struct {name}") || head == format!("enum {name}"))
    };
    let field = |words: &'static str| {
        let name = words.split_once(": ")?.0.rsplit(' ').next()?;
        name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_').then_some(name)
    };
    let mut lines = source.lines().skip_while(|line| !opens(line));
    assert!(lines.next().is_some(), "{name} is no longer in its source");
    let (mut at, mut unsaved) = (name.to_owned(), false);
    let mut found: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    for line in lines.take_while(|line| *line != "}") {
        let words = line.trim();
        if words.starts_with("//") {
            continue;
        }
        if words.starts_with("#[") {
            unsaved |= ["(skip)", "(skip,", " skip)"].iter().any(|skip| words.contains(skip));
            continue;
        }
        let kind = line.strip_prefix("    ").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
        if kind {
            let (kind, inside) = words.split_once(" {").unwrap_or((words, ""));
            at = format!("{name}.{kind}");
            unsaved = false;
            let inside = inside.split([',', '}']).filter_map(|words| field(words.trim()));
            found.entry(at.clone()).or_default().extend(inside);
        } else if let Some(field) = field(words)
            && !std::mem::take(&mut unsaved)
        {
            found.entry(at.clone()).or_default().insert(field);
        }
    }
    found
}

/// Every field the work is saved with now and wasn't by 1.0.2 is in [`ADDED`], and nothing else
/// is. One a version adds turns this red until it is named there, with that version.
#[test]
fn every_field_added_since_1_0_2_is_on_the_list() {
    let mut added = BTreeSet::new();
    for (path, name, known) in shape() {
        let of = name.split('.').next().unwrap();
        let mut now = fields_in(source(path), of);
        let now = now.remove(name).unwrap_or_else(|| panic!("{path} has no {name} with fields"));
        added.extend(now.difference(&known).map(|field| format!("{name} {field}")));
    }
    let listed: BTreeSet<String> = ADDED
        .iter()
        // (1.0.2 knows no looks of lines, and drops them whole.)
        .filter(|added| added.of != Holder::Line)
        .map(|added| {
            let name = match added.of {
                Holder::Preferences => "Prefs".to_owned(),
                Holder::Screen => "Screen".to_owned(),
                Holder::Object => "Object".to_owned(),
                Holder::Gradient => "Gradient".to_owned(),
                Holder::Timer => "Timer".to_owned(),
                Holder::ObjectOf(kind) => kind_named(kind),
                Holder::Style => "TextStyle".to_owned(),
                Holder::Words => "SpanStyle".to_owned(),
                Holder::Line => unreachable!(),
                Holder::MediaPlaylist => "Playlist".to_owned(),
                Holder::MediaItem => "Entry".to_owned(),
                Holder::Passage => "SavedPassage".to_owned(),
                Holder::HistoryEntry => "HistoryEntry".to_owned(),
            };
            format!("{name} {}", added.field)
        })
        .collect();
    assert_eq!(added, listed);
    assert!(ADDED.iter().all(|added| Version::parse(added.version).is_some()));
}

/// `image` as [`SHAPE_1_0_2`] names it.
fn kind_named(kind: &str) -> String {
    format!("ObjectKind.{}{}", kind[..1].to_uppercase(), &kind[1..])
}

const SONG: &str = "Songs/Amazing Grace.sppres";
const THEME: &str = "Themes/Main theme.sptheme";

/// The files of a library with every field of [`ADDED`] filled, as this version writes them; and
/// a shape's corner, an NDI box's sound, a slide's label and its notes, which 1.0.2 knows too.
fn all_filled() -> Vec<(&'static str, Value)> {
    let id = Uuid::from_u128;
    let objects: Vec<sp_model::Object> = serde_json::from_value(json!([
        {"id": id(1), "name": "Photo", "kind": "image", "file": "speaker.jpg", "mask": "rounded",
            "corner": 0.25, "value_links": {"picture": "speaker.photo", "show_when": "speaker.name"}},
        {"id": id(2), "name": "Bar", "kind": "shape", "shape": "rounded_rect", "corner": 0.5,
            "outline": {"paths": [{"path": "M0 0L1 0.5L0 1Z", "fill": "darker"}]},
            "value_links": {"fill": {"value": "fund.raised", "out_of": "fund.goal"}}},
        {"id": id(3), "name": "Phone", "kind": "mirror", "sound": true},
        {"id": id(4), "name": "Camera", "kind": "ndi", "source": "PC (Camera)", "sound": true,
            "stroke": {"width": 4.0, "color": {"r": 0, "g": 0, "b": 0, "a": 255}}, "line_look": {"dashes": [4.0, 3.0]},
            "fill": {"r": 200, "g": 0, "b": 0, "a": 255}, "gradient": {
                "kind": "radial", "to": {"r": 0, "g": 0, "b": 200, "a": 255}, "angle": 0.0, "smooth": true,
                "stops": [{"at": 0.5, "color": {"r": 0, "g": 200, "b": 0, "a": 255}}],
                "path": {"form": "circle", "from": [0.5, 0.0, 0.5, 0.0], "to": [0.0, 0.0, 1.0, 1.0]}}},
        {"id": id(6), "name": "Points", "kind": "text", "text": "Hope\nin him\nПесня",
            "style": {"align": "left", "gradient": {"kind": "linear", "to": {"r": 0, "g": 0, "b": 200, "a": 255},
                "angle": 90.0, "stops": [{"at": 0.3, "color": {"r": 0, "g": 200, "b": 0, "a": 255}}]}},
            "paragraphs": [{"list": "bullets", "marker_color": {"r": 255, "g": 0, "b": 0, "a": 255}, "indent": 40.0, "hang": 40.0}, {"continued": true},
                {"align": "right", "before": 12.0}]},
        {"id": id(11), "name": "Verse", "kind": "text", "text": "Holy1 is the LORD",
            "style": {"size": 60.0, "columns": {"count": 2, "gap": 24}}, "spans": [
            {"start": 0, "end": 4, "weight": 700}, {"start": 4, "end": 5, "weight": 700, "raised": 0.3},
            {"start": 6, "end": 8, "highlight": sp_model::Rgba::WHITE}, {"start": 13, "end": 17, "capitals": "small"}]},
        {"id": id(12), "name": "Film", "kind": "image", "file": "film.mp4", "plays_once": true},
        {"id": id(13), "name": "Arch", "kind": "text", "text": "Welcome",
            "words_along": {"paths": [{"path": "M0 0.5C0 0 1 0 1 0.5", "fill": "none"}]}},
    ]))
    .unwrap();
    let mut slide = sp_model::Slide::new(objects.clone());
    (slide.label, slide.notes) = (Some("Opening".to_owned()), Some("Lights down".to_owned()));
    let song = crate::deck::presentation("Amazing Grace".to_owned(), vec![slide]);
    let mut theme = sp_model::Theme::builtin();
    theme.templates[0].objects = objects.clone();
    let layouts = vec![theme.templates[0].clone()];
    theme.versions.push(sp_model::ThemeVersion { id: id(5), name: "Evening".to_owned(), templates: layouts.clone() });
    let mut prop = crate::props::Prop::new("Lower third".to_owned());
    prop.slide.objects = objects;
    let screen: crate::screens::Screen = serde_json::from_value(json!({
        "id": id(6), "name": "Wall", "output": {"display": "LED"}, "picture": {"fill": "start"}, "format": "1080p50",
        "part": {"used": true, "wide": 1920, "high": 320, "left": 0, "top": 40},
        "last_row": {"picture": {"diagonal": 1.905}, "distance": 12.0},
        "seen": {"on": {"display": "LED"}, "wide": 1920, "high": 1080},
    }))
    .unwrap();
    let prefs: crate::service::Prefs = serde_json::from_value(json!({
        "language": "ru", "room_name": "Hall", "pictures_lost": ["speaker.jpg"], "songbooks_part_in": ["ru"],
        "packs_part_in": [{"pack": id(7), "new": [id(8)]}], "pack_folder": "/sticks/church",
        "slow_screens_closed": "Microsoft Basic Render Driver",
    }))
    .unwrap();
    let timer: crate::timers::Timer = serde_json::from_value(json!({
        "id": id(9), "name": "Service", "kind": {"type": "countdown_to", "hour": 10, "minute": 0, "second": 0},
        "days": ["sun", "wed"], "clear_after_zero": true,
    }))
    .unwrap();
    let mut playlist = crate::media::Playlist::new("Before church".to_owned());
    (playlist.files, playlist.seconds, playlist.announce) = (vec!["/m/a.png".into()], Some(5), true);
    let entry: crate::media::Entry = serde_json::from_value(json!({
        "id": id(10), "path": "/stick/Sky.mp4", "name": "Sky.mp4 (evening)",
        "to_library": {"wish": "asked", "file": {"size": 7, "changed": 8}},
        "copied_from": {"path": "/stick/Sky.mp4", "file": {"size": 7, "changed": 8}},
    }))
    .unwrap();
    let media = crate::media::List { entries: vec![entry], playlists: vec![playlist], ..Default::default() };
    let kept_in = crate::bible::KeptIn { numbering: sp_bible::Numbering::Original, bible: Some("lsg".to_owned()) };
    let passage: crate::service::SavedPassage =
        serde_json::from_value(json!({"lookup": "", "rows": [{"bible": "lsg"}], "reference_style": "verse"})).unwrap();
    let mut playlists = crate::service::Services::default();
    playlists.add(crate::service::Item::song("amazing", "Amazing Grace"));
    playlists.add(crate::service::Item::Passage(passage.with_passage("Exodus 22:5".to_owned(), Some(kept_in))));
    let history = [crate::service::HistoryEntry {
        passage: "Exodus 22:5".to_owned(),
        at: "2026-12-24T10:42:05".to_owned(),
        numbering: Some("original".to_owned()),
        counted_by: Some("lsg".to_owned()),
    }];
    let read = |text: String| serde_json::from_str(&text).unwrap();
    vec![
        (SONG, read(sp_model::to_library_json(&song))),
        (THEME, read(theme.to_json())),
        ("props.json", read(serde_json::to_string(&[prop]).unwrap())),
        ("stage-layouts.json", read(serde_json::to_string(&layouts).unwrap())),
        (SCREENS, read(crate::screens::to_json(&[screen]))),
        (PREFERENCES, read(serde_json::to_string(&prefs).unwrap())),
        (TIMERS, read(serde_json::to_string(&[timer]).unwrap())),
        (MEDIA, read(serde_json::to_string(&media).unwrap())),
        (SERVICES, read(playlists.to_json())),
        (BIBLE_HISTORY, read(serde_json::to_string(&history).unwrap())),
    ]
}

/// What 1.0.2 makes of a file it reads and saves again: only the fields it knows stay
/// ([`SHAPE_1_0_2`]). Those it drops go into `lost`, each with the list its thing is in.
fn saved_by_1_0_2(file: &str, list: &str, value: &mut Value, lost: &mut BTreeSet<(String, String)>) {
    match value {
        Value::Object(fields) => {
            let keep = match (file, list) {
                (PREFERENCES, "") => Some(known("Prefs")),
                (SCREENS, "screens") => Some(known("Screen")),
                (TIMERS, "") => Some(known("Timer")),
                (MEDIA, "entries") => Some(known("Entry")),
                // (A track list of the audio's has the same name: this is the media bin's.)
                (MEDIA, "playlists") => shape()
                    .find(|(from, of, _)| from.ends_with("media.rs") && *of == "Playlist")
                    .map(|(.., fields)| fields),
                (SERVICES, "items") if fields["kind"] == "passage" => {
                    Some(known("SavedPassage").into_iter().chain(["kind"]).collect())
                }
                (BIBLE_HISTORY, "") => Some(known("HistoryEntry")),
                (_, "gradient") => Some(known("Gradient")),
                (_, "style") => Some(known("TextStyle")),
                (_, "spans") => Some(known("SpanStyle").into_iter().chain(["start", "end"]).collect()),
                (_, "objects") => {
                    let kind = known(&kind_named(fields["kind"].as_str().unwrap()));
                    Some(known("Object").into_iter().chain(kind).collect())
                }
                _ => None,
            };
            if let Some(keep) = keep {
                let gone: Vec<String> = fields.keys().filter(|name| !keep.contains(name.as_str())).cloned().collect();
                for name in gone {
                    fields.remove(&name);
                    lost.insert((list.to_owned(), name));
                }
            }
            fields.iter_mut().for_each(|(name, inside)| saved_by_1_0_2(file, name, inside, lost));
            // (Spans are put right as they are read: one that sets nothing goes, two alike are one.)
            if list == "objects" && fields.contains_key("spans") {
                let object: sp_model::Object = serde_json::from_value(Value::Object(fields.clone())).unwrap();
                fields["spans"] = json!(object.spans());
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| saved_by_1_0_2(file, list, item, lost)),
        _ => {}
    }
}

/// Gone back from one version to another: what the copy made then is, and the note of it.
fn went(library: &Path, from: &str, to: &str, now: i64) {
    let copy = make(library, &Ask { why: Why::GoingBack, from, to, now }, &free).unwrap();
    note_going_back(library, &copy).unwrap();
}

fn value(library: &Path, name: &str) -> Value {
    serde_json::from_str(&text(library, name)).unwrap()
}

/// A slide of the song, and an object of it by its place.
const SLIDE: &str = "/groups/0/slides/0";

/// 1.0.2 saves songs, themes, props, stage layouts, screens, settings and media playlists without
/// what it doesn't know: exactly the fields of [`ADDED`]. The newer version, put in again, finds
/// every one of them back, with what was changed meanwhile.
#[test]
fn what_1_0_2_drops_comes_back_with_the_newer_version() {
    let library = library("dropped");
    at_start(&library, "1.2.0", Some("1.0.2"), NOW, &free);
    let filled = all_filled();
    for (name, file) in &filled {
        put(&library, name, &file.to_string());
    }
    went(&library, "1.2.0", "1.0.2", NOW + DAY);
    let (said, _) = at_start(&library, "1.0.2", Some("1.2.0"), NOW + DAY, &free);
    assert_eq!(said, [], "the older one brings nothing back");

    // Everything is changed there, and one screen's name.
    let mut lost = BTreeSet::new();
    for (name, file) in &filled {
        let mut file = file.clone();
        saved_by_1_0_2(name, "", &mut file, &mut lost);
        match *name {
            SONG => file["title"] = json!("Amazing"),
            SCREENS => file["screens"][0]["name"] = json!("Main hall"),
            PREFERENCES => file["language"] = json!("de"),
            _ => {}
        }
        put(&library, name, &file.to_string());
    }
    let listed: BTreeSet<(String, String)> = ADDED
        .iter()
        // (1.0.2 knows no looks of lines, and drops them whole.)
        .filter(|added| added.of != Holder::Line)
        .map(|added| {
            let list = match added.of {
                Holder::Preferences | Holder::Timer | Holder::HistoryEntry => "",
                Holder::Screen => "screens",
                Holder::Object | Holder::ObjectOf(_) => "objects",
                Holder::Gradient => "gradient",
                Holder::Style => "style",
                Holder::Words => "spans",
                Holder::Line => unreachable!(),
                Holder::MediaPlaylist => "playlists",
                Holder::MediaItem => "entries",
                Holder::Passage => "items",
            };
            (list.to_owned(), added.field.to_owned())
        })
        .collect();
    assert_eq!(lost, listed, "what 1.0.2 drops is what the list names");

    let (said, log) = at_start(&library, "1.2.0", Some("1.0.2"), NOW + 5 * DAY, &free);
    assert_eq!(said, [Said::BroughtBack], "{log:?}");
    for (name, mut file) in filled {
        match name {
            SONG => file["title"] = json!("Amazing"),
            SCREENS => file["screens"][0]["name"] = json!("Main hall"),
            PREFERENCES => file["language"] = json!("de"),
            _ => {}
        }
        assert_eq!(value(&library, name), file, "{name}");
    }
    // Once.
    assert_eq!(at_start(&library, "1.2.0", Some("1.2.0"), NOW + 6 * DAY, &free).0, []);
}

/// A label, a note, a corner and a box's sound cleared in the version gone back to, which knows
/// them, stay cleared; also where no version before ever wrote them, so that no earlier copy could
/// say it knows them (1.0.1, then 1.1, then 1.0.2 for the first time).
#[test]
fn what_was_cleared_in_the_older_version_stays_cleared() {
    let library = library("cleared");
    at_start(&library, "1.1.0", Some("1.0.1"), NOW, &free);
    let full = all_filled().swap_remove(0).1;
    put(&library, SONG, &full.to_string());
    went(&library, "1.1.0", "1.0.2", NOW + DAY);
    let mut song = full;
    let clear = |song: &mut Value| {
        let slide = song.pointer_mut(SLIDE).unwrap();
        for field in ["label", "notes"] {
            assert!(slide.as_object_mut().unwrap().remove(field).is_some(), "{field}");
        }
        for (object, field) in [(1_usize, "corner"), (3, "sound")] {
            assert!(slide["objects"][object].as_object_mut().unwrap().remove(field).is_some(), "{field}");
        }
    };
    let mut expected = song.clone();
    clear(&mut expected);
    // (With its corners changed since, the bar's outline isn't its own any more.)
    assert!(expected.pointer_mut(SLIDE).unwrap()["objects"][1].as_object_mut().unwrap().remove("outline").is_some());
    saved_by_1_0_2(SONG, "", &mut song, &mut BTreeSet::new());
    clear(&mut song);
    put(&library, SONG, &song.to_string());
    let (said, log) = at_start(&library, "1.1.0", Some("1.0.2"), NOW + 2 * DAY, &free);
    assert_eq!(said, [Said::BroughtBack], "{log:?}");
    assert_eq!(value(&library, SONG), expected, "the links and the round picture only");
}

/// The pictures before lines, which 1.2.0 drops while it keeps the rest of the lines' looks, come back
/// to a box whose text and looks were left as they were, and to no other.
#[test]
fn the_pictures_before_lines_come_back_after_a_time_in_1_2() {
    let library = library("line-pictures");
    let picture = sp_model::MarkPicture::new(2, 1, &[255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
    let points = format!("{SLIDE}/objects/4");
    let mut song = all_filled().swap_remove(0).1;
    let lines = song.pointer_mut(&points).unwrap()["paragraphs"].as_array_mut().unwrap();
    for line in lines.iter_mut() {
        line["marker_picture"] = json!(picture.saved());
    }
    let came_back = |change: &dyn Fn(&mut Value)| {
        put(&library, SONG, &song.to_string());
        went(&library, "1.3.0", "1.2.0", NOW);
        let mut older = song.clone();
        let object = older.pointer_mut(&points).unwrap();
        for line in object["paragraphs"].as_array_mut().unwrap() {
            assert!(line.as_object_mut().unwrap().remove("marker_picture").is_some());
        }
        change(object);
        let left = object["paragraphs"].clone();
        put(&library, SONG, &older.to_string());
        at_start(&library, "1.3.0", Some("1.2.0"), NOW + DAY, &free);
        let object = value(&library, SONG).pointer(&points).unwrap().clone();
        let all = object["paragraphs"] == song.pointer(&points).unwrap()["paragraphs"];
        assert!(all || object["paragraphs"] == left, "all of them, or nothing changed: {object}");
        all
    };
    assert!(came_back(&|_| {}));
    assert!(came_back(&|object| object["name"] = json!("Three points")));
    assert!(!came_back(&|object| object["text"] = json!("Hope\nin her\nПесня")));
    assert!(!came_back(&|object| object["paragraphs"][0]["indent"] = json!(41.0)));
    assert!(!came_back(&|object| object["style"] = json!({"align": "center"})));
}

/// The looks of single lines come back to the words they were given to, and to no others: not where
/// the older version changed the words, took a line out or put one in, or changed the box's look.
#[test]
fn looks_of_lines_never_come_back_to_other_lines() {
    let library = library("lines");
    let song = all_filled().swap_remove(0).1;
    let points = format!("{SLIDE}/objects/4");
    let came_back = |change: &dyn Fn(&mut Value)| {
        put(&library, SONG, &song.to_string());
        went(&library, "1.2.0", "1.1.0", NOW);
        let mut older = song.clone();
        let object = older.pointer_mut(&points).unwrap();
        assert!(object.as_object_mut().unwrap().remove("paragraphs").is_some());
        change(object);
        let words = object["text"].clone();
        put(&library, SONG, &older.to_string());
        at_start(&library, "1.2.0", Some("1.1.0"), NOW + DAY, &free);
        let object = value(&library, SONG).pointer(&points).unwrap().clone();
        assert_eq!(object["text"], words, "every word as it was left");
        serde_json::from_value::<sp_model::Object>(object).unwrap().paragraphs().len()
    };
    assert_eq!(came_back(&|_| {}), 3);
    assert_eq!(came_back(&|object| object["name"] = json!("Three points")), 3);
    for words in ["Hope\nПесня", "Hope\nin him\nand\nПесня", "Песня\nHope\nin him"] {
        assert_eq!(came_back(&|object| object["text"] = json!(words)), 0, "{words}");
    }
    assert_eq!(came_back(&|object| object["style"] = json!({"align": "center"})), 0);
}

/// The looks of single words come back to the words that had them: not where the older version
/// changed the words or how any of them look.
#[test]
fn looks_of_words_come_back_only_to_a_box_left_as_it_was() {
    let library = library("words");
    let song = all_filled().swap_remove(0).1;
    let verse = format!("{SLIDE}/objects/5");
    let came_back = |change: &dyn Fn(&mut Value)| {
        put(&library, SONG, &song.to_string());
        went(&library, "1.2.0", "1.1.0", NOW);
        let mut older = song.clone();
        saved_by_1_0_2(SONG, "", &mut older, &mut BTreeSet::new());
        change(older.pointer_mut(&verse).unwrap());
        put(&library, SONG, &older.to_string());
        at_start(&library, "1.2.0", Some("1.1.0"), NOW + DAY, &free);
        value(&library, SONG).pointer(&verse).unwrap()["spans"] == song.pointer(&verse).unwrap()["spans"]
    };
    assert!(came_back(&|_| {}) && came_back(&|object| object["name"] = json!("Psalm")));
    assert!(!came_back(&|object| object["text"] = json!("Holy2 is the LORD")));
    assert!(!came_back(&|object| object["spans"][0]["weight"] = json!(400)));
    assert!(!came_back(&|object| object["spans"] = json!([])));
}

/// A video that plays once does so again after the older version, but one chosen there in its place goes
/// round, as every video did.
#[test]
fn playing_once_comes_back_to_the_same_video_only() {
    let library = library("once");
    let song = all_filled().swap_remove(0).1;
    let film = format!("{SLIDE}/objects/6");
    let came_back = |file: &str| {
        put(&library, SONG, &song.to_string());
        went(&library, "1.2.0", "1.1.0", NOW);
        let mut older = song.clone();
        let object = older.pointer_mut(&film).unwrap();
        assert!(object.as_object_mut().unwrap().remove("plays_once").is_some());
        object["file"] = json!(file);
        put(&library, SONG, &older.to_string());
        at_start(&library, "1.2.0", Some("1.1.0"), NOW + DAY, &free);
        value(&library, SONG).pointer(&film).unwrap().get("plays_once").cloned()
    };
    assert_eq!(came_back("film.mp4"), Some(json!(true)));
    assert_eq!(came_back("other.mp4"), None);
}

/// 1.2.0 doesn't know bent words: a library with them counts as newer than it, and the lines they
/// are bent along, which it drops as it saves, come back with the version after it.
#[test]
fn bent_words_come_back_after_1_2_0() {
    let library = library("bent");
    let song = all_filled().swap_remove(0).1;
    let arch = format!("{SLIDE}/objects/7");
    let field = ADDED.iter().find(|added| added.field == "words_along").unwrap();
    let version = |text: &str| Version::parse(text).unwrap();
    assert!(field.since(&version("1.2.0")) && !field.since(&version("1.3.0")));
    put(&library, SONG, &song.to_string());
    went(&library, "1.3.0", "1.2.0", NOW);
    let mut older = song.clone();
    let object = older.pointer_mut(&arch).unwrap();
    assert!(object.as_object_mut().unwrap().remove("words_along").is_some());
    object["text"] = json!("Welcome home");
    put(&library, SONG, &older.to_string());
    at_start(&library, "1.3.0", Some("1.2.0"), NOW + DAY, &free);
    let back = value(&library, SONG).pointer(&arch).unwrap().clone();
    assert_eq!(back["text"], "Welcome home");
    assert_eq!(back["words_along"], song.pointer(&arch).unwrap()["words_along"]);
}

/// An outline comes back with the colour written beside it, but not over a colour or another shape
/// chosen in the older version.
#[test]
fn an_outline_comes_back_with_its_colour_but_not_over_what_was_chosen_since() {
    let library = library("outlined");
    let mut song = all_filled().swap_remove(0).1;
    let bar = |song: &mut Value| song.pointer_mut(&format!("{SLIDE}/objects/1")).unwrap().take();
    let mut was: sp_model::Object = serde_json::from_value(bar(&mut song.clone())).unwrap();
    was.fill = Some(sp_model::Rgba::rgb(200, 0, 0));
    song.pointer_mut(SLIDE).unwrap()["objects"][1] = serde_json::to_value(&was).unwrap();
    let green = json!({"r": 0, "g": 200, "b": 0, "a": 255});
    let came_back = |change: &dyn Fn(&mut Value)| -> sp_model::Object {
        put(&library, SONG, &song.to_string());
        went(&library, "1.2.0", "1.1.0", NOW);
        let mut older = song.clone();
        let object = &mut older.pointer_mut(SLIDE).unwrap()["objects"][1];
        assert!(object.get("fill").is_none(), "the older version sees no fill");
        object.as_object_mut().unwrap().remove("outline");
        change(object);
        put(&library, SONG, &older.to_string());
        at_start(&library, "1.2.0", Some("1.1.0"), NOW + DAY, &free);
        serde_json::from_value(bar(&mut value(&library, SONG))).unwrap()
    };
    assert_eq!(came_back(&|_| {}), was);
    let coloured = came_back(&|bar| bar["fill"] = green.clone());
    assert_eq!((coloured.fill, &coloured.outline), (Some(sp_model::Rgba::rgb(0, 200, 0)), &was.outline));
    let star = came_back(&|bar| {
        bar["shape"] = json!("star");
        bar["fill"] = green.clone();
    });
    assert_eq!((star.outline, star.fill), (None, Some(sp_model::Rgba::rgb(0, 200, 0))));
}

/// Gone back from 1.2 to 1.1, which knows 1.1's own fields: one cleared there stays cleared. And
/// gone back again from there, to 1.0.2: 1.1 finds the rest of its own, and 1.2 after it clears
/// nothing and brings nothing of 1.1's back.
#[test]
fn a_version_gone_back_to_knows_its_own_fields() {
    let library = library("twice");
    let full = all_filled();
    let (song, prefs) = (&full[0].1, &full[5].1);
    put(&library, SONG, &song.to_string());
    put(&library, PREFERENCES, &prefs.to_string());
    went(&library, "1.2.0", "1.1.0", NOW);
    let (mut song, mut prefs) = (song.clone(), prefs.clone());
    let photo = song.pointer_mut(&format!("{SLIDE}/objects/0")).unwrap().as_object_mut().unwrap();
    assert!(photo.remove("value_links").is_some() && photo.remove("mask").is_some());
    assert!(prefs.as_object_mut().unwrap().remove("pictures_lost").is_some());
    let in_1_1 = |library: &Path| {
        assert_eq!(value(library, SONG), song);
        assert_eq!(value(library, PREFERENCES), prefs);
    };
    put(&library, SONG, &song.to_string());
    put(&library, PREFERENCES, &prefs.to_string());

    went(&library, "1.1.0", "1.0.2", NOW + DAY);
    for (name, file) in [(SONG, &song), (PREFERENCES, &prefs)] {
        let mut file = file.clone();
        saved_by_1_0_2(name, "", &mut file, &mut BTreeSet::new());
        put(&library, name, &file.to_string());
    }
    assert_eq!(at_start(&library, "1.1.0", Some("1.0.2"), NOW + 2 * DAY, &free).0, [Said::BroughtBack]);
    in_1_1(&library);
    assert_eq!(at_start(&library, "1.2.0", Some("1.1.0"), NOW + 3 * DAY, &free).0, []);
    in_1_1(&library);
    assert!(!library.join(FOLDER).join(WENT_BACK).exists());

    let new_to = |version: &str| {
        let version = Version::parse(version).unwrap();
        ADDED.iter().filter(|added| added.version == "1.1.0-0" && added.since(&version)).count()
    };
    let all = ADDED.iter().filter(|added| added.version == "1.1.0-0").count();
    assert_eq!(["1.0.1", "1.0.2", "1.1.0-dev.1", "1.1.0", "1.2.0"].map(new_to), [all, all, 0, 0, 0]);
}

/// Gone back from 1.2 to 1.1, which doesn't know that a media playlist's clicks go to the
/// Announcements layer and saves the list without it: 1.2 finds it again, with what was changed
/// there.
#[test]
fn a_media_playlists_clicks_come_back_after_a_time_in_1_1() {
    let library = library("clicks");
    let full = all_filled();
    let (_, media) = full.iter().find(|(name, _)| *name == MEDIA).expect("the media list");
    put(&library, MEDIA, &media.to_string());
    went(&library, "1.2.0", "1.1.0", NOW);
    let mut there = media.clone();
    let playlist = there["playlists"][0].as_object_mut().unwrap();
    assert_eq!(playlist.remove("announce"), Some(json!(true)));
    playlist["name"] = json!("Before the service");
    put(&library, MEDIA, &there.to_string());
    assert_eq!(at_start(&library, "1.2.0", Some("1.1.0"), NOW + DAY, &free).0, [Said::BroughtBack]);
    there["playlists"][0]["announce"] = json!(true);
    assert_eq!(value(&library, MEDIA), there);
}

/// What a screen's part and format were for is the display it was on, and a round corner is a
/// picture's: a screen sent elsewhere meanwhile, or an object made another kind, gets none back.
#[test]
fn nothing_comes_back_to_what_became_something_else() {
    let lost: Vec<&Added> = ADDED.iter().collect();
    let was = json!({"screens": [{"id": 1, "output": {"display": "LED"}, "part": {"used": true}},
        {"id": 2, "output": "window", "format": "auto"}, {"id": 3, "output": "off", "format": "auto"}]});
    let mut now = json!({"screens": [{"id": 1, "output": {"display": "TV"}}, {"id": 2, "output": "window"}]});
    assert_eq!(bring_in(&was, &mut now, SCREENS, "", &lost), 1);
    let expected = json!({"screens": [{"id": 1, "output": {"display": "TV"}},
        {"id": 2, "output": "window", "format": "auto"}]});
    assert_eq!(now, expected, "nor does a screen removed since");
    let was = json!({"objects": [{"id": 1, "kind": "image", "corner": 0.5, "mask": "rounded"}]});
    let mut now = json!({"objects": [{"id": 1, "kind": "shape"}]});
    assert_eq!(bring_in(&was, &mut now, SONG, "", &lost), 0);
}

/// A passage has no id: it gets its Bible back wherever it is now, in another playlist too, while
/// its reference and numbering are as they were, and while only one Bible is said for them.
#[test]
fn a_passage_is_known_again_by_its_reference_and_numbering() {
    let lost: Vec<&Added> = ADDED.iter().collect();
    let passage = |lookup: &str, numbering: &str, counted_by: Option<&str>| {
        let mut passage = json!({"kind": "passage", "lookup": lookup, "numbering": numbering, "rows": []});
        if let Some(bible) = counted_by {
            passage["counted_by"] = json!(bible);
        }
        passage
    };
    let song = json!({"kind": "song", "key": "amazing", "title": "Amazing Grace"});
    let was = json!({"list": [
        {"name": "Friday", "items": [song, passage("Exodus 22:5", "original", Some("lsg")),
            passage("Exodus 22:6", "original", Some("lsg"))]},
        {"name": "Sunday", "items": [passage("Exodus 22:6", "original", Some("lut")),
            passage("John 3:16", "english", Some("kjv")), passage("John 3:17", "english", None)]}]});
    let now = |bible: Option<&str>| {
        json!({"list": [{"name": "Sunday", "items": [
            passage("John 3:16", "synodal", None), passage("Exodus 22:6", "original", None),
            passage("John 3:17", "english", None), song, passage("Exodus 22:5", "original", bible)]}]})
    };
    let mut there = now(None);
    assert_eq!(bring_in_passages(was.clone(), &mut there, SERVICES, &lost), 1);
    assert_eq!(there, now(Some("lsg")));
    // What is said there already stays.
    let mut there = now(Some("lut"));
    assert_eq!(bring_in_passages(was, &mut there, SERVICES, &lost), 0);
    assert_eq!(there, now(Some("lut")));

    let entry = |passage: &str| json!({"passage": passage, "at": "2026-12-24T10:42:05", "numbering": "english"});
    let mut was = json!([entry("John 3:16")]);
    was[0]["counted_by"] = json!("kjv");
    let mut there = json!([entry("John 3:17"), entry("John 3:16")]);
    assert_eq!(bring_in_passages(was, &mut there, BIBLE_HISTORY, &lost), 1);
    assert_eq!((&there[0], &there[1]["counted_by"]), (&entry("John 3:17"), &json!("kjv")));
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
