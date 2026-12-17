//! Tests of the shared install step: whether a copy can replace itself, the Windows updater's
//! swap (with what it refuses), and, on a Mac, the helper script run for real on a made-up app.

use super::*;

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A folder of its own under the system's temporary folder.
fn temp(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "sp-install-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

// ---------------------------------------------------------------------------------------------
// Can this copy replace itself?

#[test]
fn this_test_program_is_judged_where_it_runs() {
    // Built in the build's own folder, outside any app and outside /usr: a copy that can't
    // replace itself on a Mac or on Linux, and on Windows one in a folder this user writes in.
    let answer = where_it_runs();
    match System::now() {
        System::Mac => assert_eq!(answer, Err(Cant::NotAnApp)),
        System::Linux => assert_eq!(answer, Err(Cant::SourceBuild)),
        System::Windows => assert!(matches!(answer, Ok(Place::WindowsFolder(_))), "{answer:?}"),
    }
}

#[test]
fn a_mac_copy_in_a_folder_it_can_write_can_replace_itself() {
    let exe = Path::new("/Applications/SoftPresenter.app/Contents/MacOS/softpresenter");
    let home = Path::new("/Users/someone");
    assert_eq!(
        judge(System::Mac, exe, Some(home), &|_| true),
        Ok(Place::MacApp(PathBuf::from("/Applications/SoftPresenter.app")))
    );
    // The Desktop, an external disk: fine while they can be written.
    let desktop = Path::new("/Users/someone/Desktop/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert!(judge(System::Mac, desktop, Some(home), &|_| true).is_ok());
    let external = Path::new("/Volumes/Work/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert!(judge(System::Mac, external, Some(home), &|_| true).is_ok());
}

#[test]
fn a_mac_copy_on_its_disk_image_in_downloads_or_translocated_is_told_to_move() {
    let home = Path::new("/Users/someone");
    // Still on the disk image it came on: a read-only volume.
    let dmg = Path::new("/Volumes/SoftPresenter/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert_eq!(judge(System::Mac, dmg, Some(home), &|_| false), Err(Cant::DiskImage));
    // In Downloads, even where it could write.
    let downloads = Path::new("/Users/someone/Downloads/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert_eq!(judge(System::Mac, downloads, Some(home), &|_| true), Err(Cant::Downloads));
    let deeper =
        Path::new("/Users/someone/Downloads/SoftPresenter-0.9.1/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert_eq!(judge(System::Mac, deeper, Some(home), &|_| true), Err(Cant::Downloads));
    // Opened where it was unzipped, without being moved: macOS runs it from a hidden copy.
    let hidden = Path::new(
        "/private/var/folders/x/T/AppTranslocation/0A1B2C3D/d/SoftPresenter.app/Contents/MacOS/softpresenter",
    );
    assert_eq!(judge(System::Mac, hidden, Some(home), &|_| true), Err(Cant::Translocated));
}

#[test]
fn a_copy_that_cant_write_where_it_runs_says_an_administrator_must_update_it() {
    let home = Path::new("/Users/someone");
    let mac = Path::new("/Applications/SoftPresenter.app/Contents/MacOS/softpresenter");
    assert_eq!(judge(System::Mac, mac, Some(home), &|_| false), Err(Cant::NotWritable));
    let windows = Path::new("/Program Files/SoftPresenter/SoftPresenter.exe");
    assert_eq!(judge(System::Windows, windows, None, &|_| false), Err(Cant::NotWritable));
    assert_eq!(
        judge(System::Windows, windows, None, &|_| true),
        Ok(Place::WindowsFolder(windows.to_owned())),
        "a folder it can write in"
    );
    // The folder asked about is the one the copy is in.
    let asked = std::sync::Mutex::new(Vec::new());
    let _ = judge(System::Mac, mac, Some(home), &|folder| {
        asked.lock().unwrap().push(folder.to_owned());
        true
    });
    assert_eq!(*asked.lock().unwrap(), [PathBuf::from("/Applications")]);
}

#[test]
fn a_mac_program_outside_an_app_and_linux_copies_never_replace_themselves() {
    let built = Path::new("/Users/someone/sp/target/release/softpresenter");
    assert_eq!(judge(System::Mac, built, None, &|_| true), Err(Cant::NotAnApp));
    let deb = Path::new("/usr/lib/softpresenter/softpresenter");
    assert_eq!(judge(System::Linux, deb, None, &|_| true), Err(Cant::SystemPackage));
    let source = Path::new("/home/someone/sp/target/release/softpresenter");
    assert_eq!(judge(System::Linux, source, None, &|_| true), Err(Cant::SourceBuild));
}

#[test]
fn the_linux_packages_updates_are_on_only_while_its_apt_source_is_there_and_not_turned_off() {
    // As scripts/linux-deb-apt.sh writes it.
    let written = "# SoftPresenter's own repository, added by the softpresenter package.\n\
        # To stop SoftPresenter's updates, add the line \"Enabled: no\".\n\
        Types: deb\nURIs: https://apt.softpresenter.com\nSuites: stable\nComponents: main\n\
        Architectures: amd64\nSigned-By: /usr/share/keyrings/softpresenter.gpg\n";
    assert!(apt_source_on(Some(written)));
    // Gone (removed by hand, or never written).
    assert!(!apt_source_on(None));
    // Turned off, as an administrator or Ubuntu's release upgrade does it, in any case and with
    // any of the words apt reads as off.
    for off in ["Enabled: no", "enabled: No", "ENABLED:no", "Enabled: false", "Enabled: off"] {
        assert!(!apt_source_on(Some(&format!("{written}{off}\n"))), "{off}");
    }
    assert!(apt_source_on(Some(&format!("{written}Enabled: yes\n"))));
    // A comment that says it, or the line in another entry, turns nothing off.
    assert!(apt_source_on(Some(&format!("# Enabled: no\n{written}"))));
    assert!(apt_source_on(Some(&format!("Types: deb\nURIs: https://example.org\nEnabled: no\n\n{written}"))));
    // Windows' line ends, as an editor may leave them.
    assert!(!apt_source_on(Some(&format!("{written}Enabled: no\n").replace('\n', "\r\n"))));
    // An empty file, or one with no address, brings nothing.
    assert!(!apt_source_on(Some("")));
    assert!(!apt_source_on(Some("# nothing here\nTypes: deb\n")));
}

#[test]
fn the_disk_is_asked_whether_a_folder_can_be_written() {
    let root = temp("write");
    assert!(can_write_in(&root));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "the probe is deleted");
    assert!(!can_write_in(&root.join("no such folder")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A folder this user can't write in (root writes anywhere, so only checked when not root).
        let locked = root.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let probe = locked.join("probe");
        let root_user = std::fs::write(&probe, b"x").is_ok();
        let _ = std::fs::remove_file(&probe);
        if !root_user {
            assert!(!can_write_in(&locked));
            let exe = locked.join("SoftPresenter.app/Contents/MacOS/softpresenter");
            assert_eq!(judge(System::Mac, &exe, None, &can_write_in), Err(Cant::NotWritable));
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

// ---------------------------------------------------------------------------------------------
// The Windows updater

/// A Windows install folder in a temporary place: an old program, an old FFmpeg, WebView2's
/// loader and a background; and a download (a zip, as the Windows package is) holding newer ones.
fn windows_install_and_download(name: &str, zip_entries: &[(&str, &[u8])]) -> (PathBuf, PathBuf, PathBuf, String) {
    let root = temp(name);
    let install = root.join("install");
    std::fs::create_dir_all(install.join("Backgrounds")).unwrap();
    std::fs::write(install.join("SoftPresenter.exe"), b"old program").unwrap();
    std::fs::write(install.join("ffmpeg.exe"), b"old ffmpeg").unwrap();
    std::fs::write(install.join("WebView2Loader.dll"), b"old loader").unwrap();
    std::fs::write(install.join("Backgrounds").join("Still.jpg"), b"old still").unwrap();
    let zip_path = root.join("SoftPresenter-0.9.1-windows.zip");
    let mut writer = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (entry, bytes) in zip_entries {
        writer.start_file(*entry, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap();
    let sha = sha(&std::fs::read(&zip_path).unwrap());
    (root, install, zip_path, sha)
}

fn plan_for(install: &Path, zip: &Path, sha: &str, signed_by: Option<&str>) -> Apply {
    Apply {
        pid: 1,
        zip: zip.to_owned(),
        exe: install.join("SoftPresenter.exe"),
        result: install.join("result.json"),
        from: "0.9.0".to_owned(),
        to: "0.9.1".to_owned(),
        sha256: sha.to_owned(),
        start_again: false,
        signed_by: signed_by.map(str::to_owned),
    }
}

const NEW_BUILD: &[(&str, &[u8])] = &[
    ("SoftPresenter-Windows/SoftPresenter.exe", b"new program"),
    ("SoftPresenter-Windows/ffmpeg.exe", b"new ffmpeg"),
    ("SoftPresenter-Windows/WebView2Loader.dll", b"new loader"),
    ("SoftPresenter-Windows/Backgrounds/Still.jpg", b"new still"),
    ("SoftPresenter-Windows/Backgrounds/Olive.jpg", b"new olive"),
    ("SoftPresenter-Windows/READ ME.txt", b"read me"),
];

/// A stand-in for Windows' check: a program "signed" by whoever its words say after "by ".
fn stand_in_signature(file: &Path, signer: &str) -> Result<(), String> {
    let words = std::fs::read_to_string(file).unwrap_or_default();
    match words.split_once(" by ") {
        Some((_, by)) if by == signer => Ok(()),
        Some((_, by)) => Err(format!("signed by {by}, not {signer}")),
        None => Err("it has no signature".to_owned()),
    }
}

fn no_signature_asked(_: &Path, _: &str) -> Result<(), String> {
    panic!("no signature is asked for without a signer")
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn the_windows_updater_puts_every_file_in_and_keeps_what_it_replaced_aside() {
    let (root, install, zip, sha) = windows_install_and_download("swap", NEW_BUILD);
    let mut steps = Vec::new();
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |step: &str| {
        steps.push(step.to_owned())
    })
    .unwrap();
    assert_eq!(read(install.join("SoftPresenter.exe")), "new program");
    assert_eq!(read(install.join("ffmpeg.exe")), "new ffmpeg");
    assert_eq!(read(install.join("WebView2Loader.dll")), "new loader", "every file of the package, the loader too");
    assert_eq!(read(install.join("Backgrounds").join("Olive.jpg")), "new olive");
    assert_eq!(read(install.join("READ ME.txt")), "read me");
    let aside = install.join(".update-old");
    assert_eq!(read(aside.join("SoftPresenter.exe")), "old program", "the old program is set aside");
    assert_eq!(read(aside.join("Backgrounds").join("Still.jpg")), "old still");
    assert!(!aside.join("READ ME.txt").exists(), "only what was replaced is set aside");
    assert!(steps.iter().any(|step| step == "swapped in"), "{steps:?}");
    assert!(
        !std::fs::read_dir(&install).unwrap().flatten().any(|e| e
            .file_name()
            .to_string_lossy()
            .starts_with(".update-")
            && e.file_name() != ".update-old"),
        "the work folder is gone"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_changes_nothing_when_the_download_is_wrong_or_the_app_still_runs() {
    let untouched = |install: &Path| {
        assert_eq!(read(install.join("SoftPresenter.exe")), "old program");
        assert_eq!(read(install.join("ffmpeg.exe")), "old ffmpeg");
        assert!(!install.join(".update-old").exists());
    };
    // A download that isn't the file that was checked.
    let (root, install, zip, _) = windows_install_and_download("checksum", NEW_BUILD);
    let wrong = "0".repeat(64);
    let said = apply_with(&plan_for(&install, &zip, &wrong, None), |_, _| true, &no_signature_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("changed before"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
    // The app never quit.
    let (root, install, zip, sha) = windows_install_and_download("running", NEW_BUILD);
    let said = apply_with(&plan_for(&install, &zip, &sha, None), |_, _| false, &no_signature_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("did not quit"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
    // A download without the program in it.
    let (root, install, zip, sha) = windows_install_and_download("empty", &[("readme.txt", b"x")]);
    let said = apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("no SoftPresenter.exe"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_refuses_a_program_not_signed_by_who_the_plan_names() {
    // Only SoftPresenter.exe is asked: FFmpeg's programs ship unsigned, the loader is Microsoft's.
    let signed: &[(&str, &[u8])] = &[
        ("SoftPresenter-Windows/SoftPresenter.exe", b"new program by Esrael Natekin"),
        ("SoftPresenter-Windows/ffmpeg.exe", b"new ffmpeg, unsigned"),
        ("SoftPresenter-Windows/WebView2Loader.dll", b"new loader by Microsoft Corporation"),
        ("SoftPresenter-Windows/Backgrounds/Olive.jpg", b"not a program, not asked"),
    ];
    let (root, install, zip, sha) = windows_install_and_download("signed", signed);
    let asked = std::cell::RefCell::new(Vec::new());
    let signature = |file: &Path, signer: &str| {
        asked.borrow_mut().push(file.file_name().unwrap().to_string_lossy().into_owned());
        stand_in_signature(file, signer)
    };
    let plan = plan_for(&install, &zip, &sha, Some("Esrael Natekin"));
    apply_with(&plan, |_, _| true, &signature, &mut |_: &str| {}).unwrap();
    assert_eq!(read(install.join("SoftPresenter.exe")), "new program by Esrael Natekin");
    assert_eq!(read(install.join("ffmpeg.exe")), "new ffmpeg, unsigned");
    assert_eq!(asked.into_inner(), ["SoftPresenter.exe"], "only the program is asked");
    std::fs::remove_dir_all(root).unwrap();
    // The program signed by someone else, or not at all: nothing is put in.
    for (program, said) in
        [(&b"new program by Somebody Else"[..], "Somebody Else"), (&b"new program"[..], "no signature")]
    {
        let entries: &[(&str, &[u8])] = &[
            ("SoftPresenter-Windows/SoftPresenter.exe", program),
            ("SoftPresenter-Windows/ffmpeg.exe", b"new ffmpeg by Esrael Natekin"),
        ];
        let (root, install, zip, sha) = windows_install_and_download("unsigned", entries);
        let plan = plan_for(&install, &zip, &sha, Some("Esrael Natekin"));
        let why = apply_with(&plan, |_, _| true, &stand_in_signature, &mut |_: &str| {}).unwrap_err();
        assert!(why.contains(said), "{why}");
        assert_eq!(read(install.join("SoftPresenter.exe")), "old program", "nothing was changed");
        assert_eq!(read(install.join("ffmpeg.exe")), "old ffmpeg");
        assert_eq!(read(install.join("WebView2Loader.dll")), "old loader");
        assert!(!install.join(".update-old").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    // Off Windows nothing is ever taken as signed.
    #[cfg(not(windows))]
    assert!(windows_signature(Path::new("SoftPresenter.exe"), "Esrael Natekin").is_err());
}

#[test]
fn the_windows_updater_takes_out_the_packages_files_the_new_version_no_longer_has() {
    let (root, install, zip, sha) = windows_install_and_download("gone", NEW_BUILD);
    // The old version had these, and the new one doesn't.
    std::fs::write(install.join("ffprobe.exe"), b"old ffprobe").unwrap();
    std::fs::write(install.join("Backgrounds").join("Gone.jpg"), b"old gone").unwrap();
    std::fs::create_dir_all(install.join("Licences")).unwrap();
    std::fs::write(install.join("Licences").join("Old.txt"), b"old licence").unwrap();
    // Not the package's: the installer's uninstaller, and the person's own.
    std::fs::write(install.join("uninstall.exe"), b"uninstaller").unwrap();
    std::fs::write(install.join("My notes.txt"), b"mine").unwrap();
    std::fs::create_dir_all(install.join("Mine")).unwrap();
    std::fs::write(install.join("Mine").join("ffmpeg.exe"), b"my own ffmpeg").unwrap();
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |_: &str| {}).unwrap();
    for gone in [
        install.join("ffprobe.exe"),
        install.join("Backgrounds").join("Gone.jpg"),
        install.join("Licences").join("Old.txt"),
    ] {
        assert!(!gone.exists(), "{} is taken out", gone.display());
    }
    let aside = install.join(".update-old");
    assert_eq!(read(aside.join("ffprobe.exe")), "old ffprobe", "set aside until the next start");
    assert_eq!(read(aside.join("Backgrounds").join("Gone.jpg")), "old gone");
    assert_eq!(read(install.join("uninstall.exe")), "uninstaller");
    assert_eq!(read(install.join("My notes.txt")), "mine");
    assert_eq!(read(install.join("Mine").join("ffmpeg.exe")), "my own ffmpeg");
    for (entry, bytes) in NEW_BUILD {
        let to = install.join(entry.strip_prefix("SoftPresenter-Windows/").unwrap());
        assert_eq!(std::fs::read(&to).unwrap(), *bytes, "{entry} is in place");
    }
    std::fs::remove_dir_all(root).unwrap();
    // A program copied out on its own (no WebView2 loader beside it): nothing beside it goes.
    let (root, install, zip, sha) = windows_install_and_download("alone", NEW_BUILD);
    std::fs::remove_file(install.join("WebView2Loader.dll")).unwrap();
    std::fs::write(install.join("Backgrounds").join("Mine.jpg"), b"my picture").unwrap();
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |_: &str| {}).unwrap();
    assert_eq!(read(install.join("Backgrounds").join("Mine.jpg")), "my picture");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_puts_everything_back_when_a_file_cant_go_in() {
    // The last file of the package goes in a folder `zz`, where the install has a file of that
    // name: it can't be put in, after all the others have been.
    let mut entries = NEW_BUILD.to_vec();
    entries.push(("SoftPresenter-Windows/zz/last.txt", b"last"));
    let (root, install, zip, sha) = windows_install_and_download("back", &entries);
    std::fs::write(install.join("zz"), b"in the way").unwrap();
    // A file the new version no longer has, taken out first: it comes back too.
    std::fs::write(install.join("ffprobe.exe"), b"old ffprobe").unwrap();
    let why = apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(why.contains("last.txt"), "{why}");
    assert_eq!(read(install.join("SoftPresenter.exe")), "old program", "the old program is back");
    assert_eq!(read(install.join("ffmpeg.exe")), "old ffmpeg");
    assert_eq!(read(install.join("WebView2Loader.dll")), "old loader");
    assert_eq!(read(install.join("Backgrounds").join("Still.jpg")), "old still");
    assert!(!install.join("Backgrounds").join("Olive.jpg").exists(), "what was put in is taken out");
    assert!(!install.join("READ ME.txt").exists());
    assert_eq!(read(install.join("zz")), "in the way");
    assert_eq!(read(install.join("ffprobe.exe")), "old ffprobe", "what was taken out is back");
    assert!(!install.join(".update-old").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_refuses_a_download_that_names_a_place_outside_itself() {
    let (root, install, zip, sha) =
        windows_install_and_download("escape", &[("../outside.txt", b"x"), ("SoftPresenter.exe", b"new program")]);
    let said = apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_signature_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("outside"), "{said}");
    assert!(!root.join("outside.txt").exists() && !install.join("outside.txt").exists());
    assert_eq!(read(install.join("SoftPresenter.exe")), "old program");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn installed_apps_shows_the_new_version_only_for_the_installers_own_copy() {
    let root = temp("entry");
    let folder = root.join("Programs").join("SoftPresenter");
    std::fs::create_dir_all(folder.join("Backgrounds")).unwrap();
    std::fs::write(folder.join("SoftPresenter.exe"), vec![0u8; 3 * 1024]).unwrap();
    std::fs::write(folder.join("Backgrounds").join("Still.jpg"), vec![0u8; 2 * 1024]).unwrap();
    // What the updater set aside isn't counted: it is gone at the next start.
    std::fs::create_dir_all(folder.join(".update-old")).unwrap();
    std::fs::write(folder.join(".update-old").join("SoftPresenter.exe"), vec![0u8; 9 * 1024]).unwrap();
    let run = |location: Option<String>| {
        let mut written = Vec::new();
        let read = |name: &str| (name == "InstallLocation").then(|| location.clone()).flatten();
        let said = update_installed_entry(&folder, "0.9.1", &read, &mut |name: &str, value: EntryValue| {
            written.push((name.to_owned(), value));
            Ok(())
        });
        (said, written)
    };
    let shown = folder.to_string_lossy().into_owned();
    let expected = vec![
        ("DisplayVersion".to_owned(), EntryValue::Text("0.9.1".to_owned())),
        ("EstimatedSize".to_owned(), EntryValue::Number(5)),
    ];
    // The installer wrote this folder: as it is, in other letters, with a slash at the end.
    for location in [shown.clone(), shown.to_uppercase(), format!("{shown}/"), format!("{shown}\\")] {
        assert_eq!(run(Some(location.clone())), (Ok(true), expected.clone()), "{location}");
    }
    // No entry (a copy from the zip), or the entry is another copy's: nothing is written.
    assert_eq!(run(None), (Ok(false), vec![]));
    assert_eq!(run(Some(root.join("Elsewhere").to_string_lossy().into_owned())), (Ok(false), vec![]));
    assert_eq!(run(Some(format!("{shown}-old"))), (Ok(false), vec![]));
    // A value that can't be written is said.
    let read = |_: &str| Some(shown.clone());
    let said = update_installed_entry(&folder, "0.9.1", &read, &mut |_: &str, _| Err("refused".to_owned()));
    assert_eq!(said, Err("refused".to_owned()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_updaters_arguments_are_read_in_order() {
    let args = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<String>>();
    let given =
        args(&["42", "a.zip", "C:\\SP\\SoftPresenter.exe", "r.json", "0.9.0", "0.9.1", "ABC", "no", "Esrael Natekin"]);
    let plan = Apply::from_args(&given).unwrap();
    assert_eq!((plan.pid, plan.sha256.as_str(), plan.start_again), (42, "abc", false));
    assert_eq!(plan.signed_by.as_deref(), Some("Esrael Natekin"));
    let unsigned = args(&["42", "a.zip", "x.exe", "r.json", "0.9.0", "0.9.1", "abc", "yes", "-"]);
    let plan = Apply::from_args(&unsigned).unwrap();
    assert_eq!((plan.start_again, plan.signed_by), (true, None));
    assert!(Apply::from_args(&given[1..]).is_none(), "too few arguments");
}

#[test]
fn how_the_last_install_went_is_read_once() {
    let folder = temp("outcome");
    std::fs::write(result_file(&folder), r#"{"from":"0.9.0","to":"0.9.1","ok":false,"why":"the app did not quit"}"#)
        .unwrap();
    let outcome = finish_previous(&folder).unwrap();
    assert_eq!((outcome.ok, outcome.why.as_str()), (false, "the app did not quit"));
    assert_eq!(finish_previous(&folder), None, "once");
    std::fs::remove_dir_all(folder).unwrap();
}

// ---------------------------------------------------------------------------------------------
// The Mac helper

#[test]
fn the_helper_script_takes_everything_as_arguments() {
    // Nothing from outside is pasted into the script's text: no placeholders, no paths.
    let script = helper_script_mac();
    assert!(!script.contains("/Users/") && !script.contains("C:\\Users"));
    assert!(script.contains(r#"requirement="$9""#) && script.contains(r#"-R="$requirement""#));
}

/// A made-up app whose program is a shell script that writes `what` to `marker`.
#[cfg(target_os = "macos")]
fn fake_app(dir: &Path, what: &str, marker: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let macos = dir.join("SoftPresenter.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    let exe = macos.join("softpresenter");
    std::fs::write(&exe, format!("#!/bin/sh\necho {what} > '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(target_os = "macos")]
fn zipped(staging: &Path, zip: &Path) {
    let made = std::process::Command::new("/usr/bin/ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(staging)
        .arg(zip)
        .status()
        .unwrap();
    assert!(made.success());
}

/// Runs the helper as the app would, for an app that has already quit, and waits for what it
/// started.
#[cfg(target_os = "macos")]
fn run_helper(root: &Path, zip: &Path, app: &Path, result: &Path, sha: &str, requirement: &str) {
    let script = root.join("helper.sh");
    std::fs::write(&script, helper_script_mac()).unwrap();
    // A process that has already ended: the helper must not wait for it.
    let mut quick = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    quick.wait().unwrap();
    let _ = std::process::Command::new("/bin/sh")
        .arg(&script)
        .arg(quick.id().to_string())
        .arg(zip)
        .arg(app)
        .arg(result)
        .args(["0.9.0", "0.9.1", "direct", sha, requirement])
        .status()
        .unwrap();
    // The started program writes its marker a moment later.
    std::thread::sleep(std::time::Duration::from_millis(600));
}

#[cfg(target_os = "macos")]
fn said(result: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(result).unwrap()).unwrap()
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_swaps_the_build_in_starts_it_and_keeps_the_old_one_aside() {
    let root = temp("helper-ok");
    let (old_marker, new_marker) = (root.join("old.txt"), root.join("new.txt"));
    let apps = root.join("apps");
    fake_app(&apps, "old", &old_marker);
    let staging = root.join("stage");
    fake_app(&staging, "new", &new_marker);
    let zip = root.join("new.zip");
    zipped(&staging.join("SoftPresenter.app"), &zip);
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    run_helper(&root, &zip, &app, &result, &sha(&std::fs::read(&zip).unwrap()), "");
    let said = said(&result);
    assert_eq!(said["ok"], true, "{said}");
    assert_eq!((said["from"].as_str(), said["to"].as_str()), (Some("0.9.0"), Some("0.9.1")));
    assert_eq!(read(new_marker).trim(), "new", "the new build was started");
    assert!(!old_marker.exists());
    assert!(apps.join("SoftPresenter.app.old").exists(), "the old build waits aside until the new has started");
    assert!(!apps.join("SoftPresenter.app.new").exists());
    // No mark of having come from the internet, which Gatekeeper would act on.
    let attributes = std::process::Command::new("/usr/bin/xattr").arg(&app).output().unwrap();
    assert!(!String::from_utf8_lossy(&attributes.stdout).contains("quarantine"));
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_refuses_a_build_not_signed_as_the_requirement_says() {
    let root = temp("helper-sign");
    let (old_marker, new_marker) = (root.join("old.txt"), root.join("new.txt"));
    let apps = root.join("apps");
    fake_app(&apps, "old", &old_marker);
    let staging = root.join("stage");
    fake_app(&staging, "new", &new_marker);
    let zip = root.join("new.zip");
    zipped(&staging.join("SoftPresenter.app"), &zip);
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    // The made-up app carries no signature at all; any requirement refuses it.
    let requirement = r#"anchor apple generic and certificate leaf[subject.OU] = "Y6KYLALRVK""#;
    run_helper(&root, &zip, &app, &result, &sha(&std::fs::read(&zip).unwrap()), requirement);
    let said = said(&result);
    assert_eq!(said["ok"], false, "{said}");
    assert!(said["why"].as_str().unwrap().contains("not signed"), "{said}");
    assert_eq!(read(old_marker).trim(), "old", "the old build runs again");
    assert!(!new_marker.exists(), "nothing of the new build was started");
    assert!(app.join("Contents/MacOS/softpresenter").exists());
    assert!(!apps.join("SoftPresenter.app.new").exists() && !apps.join("SoftPresenter.app.old").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_puts_the_old_build_back_when_the_download_is_no_good() {
    let root = temp("helper-bad");
    let (old_marker, new_marker) = (root.join("old.txt"), root.join("new.txt"));
    let apps = root.join("apps");
    fake_app(&apps, "old", &old_marker);
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    // Not a zip.
    let zip = root.join("bad.zip");
    std::fs::write(&zip, b"this is not a zip").unwrap();
    run_helper(&root, &zip, &app, &result, &sha(b"this is not a zip"), "");
    assert_eq!(said(&result)["ok"], false);
    assert_eq!(read(old_marker.clone()).trim(), "old", "the old build was started again");
    assert!(app.join("Contents/MacOS/softpresenter").exists());
    // A zip with no app in it.
    std::fs::remove_file(&old_marker).unwrap();
    let empty = root.join("stage/Other");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(empty.join("a.txt"), "x").unwrap();
    let zip = root.join("empty.zip");
    zipped(&empty, &zip);
    run_helper(&root, &zip, &app, &result, &sha(&std::fs::read(&zip).unwrap()), "");
    let said = said(&result);
    assert_eq!(said["ok"], false);
    assert!(said["why"].as_str().unwrap().contains("no SoftPresenter app"));
    assert_eq!(read(old_marker).trim(), "old");
    assert!(!new_marker.exists());
    assert!(!apps.join("SoftPresenter.app.old").exists() && !apps.join("SoftPresenter.app.new").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_refuses_a_zip_that_is_not_the_one_that_was_checked() {
    let root = temp("helper-sha");
    let old_marker = root.join("old.txt");
    let apps = root.join("apps");
    fake_app(&apps, "old", &old_marker);
    let staging = root.join("stage");
    fake_app(&staging, "new", &root.join("new.txt"));
    let zip = root.join("new.zip");
    zipped(&staging.join("SoftPresenter.app"), &zip);
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    run_helper(&root, &zip, &app, &result, &sha(b"something else"), "");
    let said = said(&result);
    assert_eq!(said["ok"], false);
    assert!(said["why"].as_str().unwrap().contains("changed before"));
    assert_eq!(read(old_marker).trim(), "old", "the old build runs again");
    assert!(!root.join("new.txt").exists(), "nothing of the new build was used");
    std::fs::remove_dir_all(root).unwrap();
}
