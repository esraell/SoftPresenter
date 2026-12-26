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
    let path = crate::test_folder::folder().join(format!(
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

/// The pins the tests check against: stand-ins for the signers' roots (the SHA-256 of a few
/// words, which the stand-in chains end in) and for the app's own FFmpeg.
const TEST_PINS: Pins = Pins {
    ours: Signed {
        name: "Esrael Natekin",
        usages: &["1.3.6.1.4.1.311.97.1.2.3"],
        // "a test root"
        roots: &["cac1197f205ec22be94150f50f2d7c5ef2a0701d1402c3df38fd3c132e2362f3"],
    },
    microsoft: Signed {
        name: "Microsoft Corporation",
        usages: &[],
        // "a test microsoft root"
        roots: &["669f5374045603b2ae086cd018afa71ec09e624a92f88301e9414fc85f7f73d2"],
    },
    // "the app's own ffmpeg", "the app's own ffprobe"
    ffmpeg: "aeee0a1ad600bc1ffeff3b303e6ecfbdcc5c28927f5c22ea56f957825e54f465",
    ffprobe: "afdf287d3fae163516b333c44c253e3347e676fdb85af8ea78bd664650dd05f7",
};

/// A stand-in for WinVerifyTrust: a file "signed" as its words say after " by ". "Esrael
/// Natekin" is the signer the pins name; ", another" is someone else of that name (another
/// identity's key usage), ", elsewhere" a certificate from another authority.
fn stand_in_signer(file: &Path) -> Result<sp_winapi::Signer, String> {
    let words = std::fs::read_to_string(file).unwrap_or_default();
    let Some((_, by)) = words.split_once(" by ") else { return Err("it has no signature".to_owned()) };
    let (name, how) = by.split_once(", ").unwrap_or((by, ""));
    let root: &[u8] = match (name, how) {
        (_, "elsewhere") => b"another root",
        ("Microsoft Corporation", _) => b"a test microsoft root",
        _ => b"a test root",
    };
    let usages = match (name, how) {
        ("Esrael Natekin", "another") => vec!["1.3.6.1.4.1.311.97.9.9.9".to_owned()],
        ("Esrael Natekin", _) => vec!["1.3.6.1.5.5.7.3.3".to_owned(), "1.3.6.1.4.1.311.97.1.2.3".to_owned()],
        _ => vec!["1.3.6.1.5.5.7.3.3".to_owned()],
    };
    Ok(sp_winapi::Signer { name: name.to_owned(), usages, chain: vec![b"a leaf".to_vec(), root.to_vec()] })
}

/// A stand-in for a program's version resource: the word after "version ".
fn stand_in_version(file: &Path) -> Option<String> {
    let words = std::fs::read_to_string(file).ok()?;
    words.split_once("version ").and_then(|(_, rest)| rest.split_whitespace().next()).map(str::to_owned)
}

/// The checks a release's updater makes, with the stand-ins.
fn stand_in_check(source: &Path, version: &str, note: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
    check_windows_files(source, version, &TEST_PINS, &stand_in_signer, &stand_in_version, note)
}

fn no_check_asked(_: &Path, _: &str, _: &mut dyn FnMut(&str)) -> Result<(), Refusal> {
    panic!("nothing is checked without a signer")
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// A new Windows version as a release has it.
const SIGNED_BUILD: &[(&str, &[u8])] = &[
    ("SoftPresenter.exe", b"MZ program version 0.9.1 by Esrael Natekin"),
    ("WebView2Loader.dll", b"MZ loader by Microsoft Corporation"),
    ("ffmpeg.exe", b"the app's own ffmpeg"),
    ("ffprobe.exe", b"the app's own ffprobe"),
    ("Backgrounds/Still.jpg", b"a picture"),
    ("Licences/FFmpeg-LICENSE.md", b"a licence"),
    ("READ ME.txt", b"read me"),
];

/// [`check_windows_files`] on `files` (the signed build, with each of `changes` put in, or taken
/// out when it has no bytes), for version 0.9.1, and which files' signatures it asked for.
fn checked(name: &str, changes: &[(&str, &[u8])]) -> (Result<(), Refusal>, Vec<String>) {
    let folder = temp(name);
    let mut files: Vec<(&str, &[u8])> = SIGNED_BUILD.to_vec();
    for (path, bytes) in changes {
        files.retain(|(have, _)| have != path);
        if !bytes.is_empty() {
            files.push((path, bytes));
        }
    }
    for (path, bytes) in &files {
        let to = folder.join(path);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, bytes).unwrap();
    }
    let asked = std::sync::Mutex::new(Vec::new());
    let signer = |file: &Path| {
        asked.lock().unwrap().push(file.strip_prefix(&folder).unwrap().to_string_lossy().replace('\\', "/"));
        stand_in_signer(file)
    };
    let said = check_windows_files(&folder, "0.9.1", &TEST_PINS, &signer, &stand_in_version, &mut |_: &str| {});
    std::fs::remove_dir_all(folder).unwrap();
    let mut asked = asked.into_inner().unwrap();
    asked.sort();
    (said, asked)
}

fn refused(name: &str, changes: &[(&str, &[u8])], why: &str) {
    let (said, _) = checked(name, changes);
    let said = said.expect_err(name).to_string();
    assert!(said.contains(why), "{name}: {said}");
}

#[test]
fn every_program_and_library_of_a_new_windows_version_carries_the_signature_its_place_asks_for() {
    let (said, asked) = checked("good", &[]);
    assert_eq!(said, Ok(()));
    // FFmpeg's two are the app's own, by their SHA-256s: no signature is asked of them.
    assert_eq!(asked, ["SoftPresenter.exe", "WebView2Loader.dll"]);
    // WebView2's loader changed (the zip swapped on GitHub with a genuine program beside it), or
    // signed by anyone but Microsoft.
    refused("loader", &[("WebView2Loader.dll", b"MZ a changed loader")], "WebView2Loader.dll: it has no signature");
    refused(
        "loader-ours",
        &[("WebView2Loader.dll", b"MZ loader by Esrael Natekin")],
        "WebView2Loader.dll: it is signed by Esrael Natekin, not Microsoft Corporation",
    );
    refused(
        "loader-elsewhere",
        &[("WebView2Loader.dll", b"MZ loader by Microsoft Corporation, elsewhere")],
        "doesn\u{2019}t come from Microsoft Corporation\u{2019}s certificate authority",
    );
    // The program signed by someone else, or not at all.
    refused("program", &[("SoftPresenter.exe", b"MZ program version 0.9.1")], "SoftPresenter.exe: it has no signature");
    refused(
        "program-else",
        &[("SoftPresenter.exe", b"MZ program version 0.9.1 by Somebody Else")],
        "signed by Somebody Else, not Esrael Natekin",
    );
}

#[test]
fn a_signer_is_known_by_its_identitys_key_usage_and_root_not_by_its_name_alone() {
    // Another identity of the same name (its own key usage), or our name from another authority.
    refused(
        "same-name",
        &[("SoftPresenter.exe", b"MZ program version 0.9.1 by Esrael Natekin, another")],
        "isn\u{2019}t Esrael Natekin\u{2019}s own",
    );
    refused(
        "other-root",
        &[("SoftPresenter.exe", b"MZ program version 0.9.1 by Esrael Natekin, elsewhere")],
        "doesn\u{2019}t come from Esrael Natekin\u{2019}s certificate authority",
    );
    // The real pins: the identity's own key usage, and Microsoft's ID Verified root.
    let usage = OURS.usages[0].to_owned();
    let ours = sp_winapi::Signer {
        name: "Esrael Natekin".to_owned(),
        usages: vec![usage.clone()],
        chain: vec![b"a leaf".to_vec(), b"not Microsoft's root".to_vec()],
    };
    assert!(signed_as(&ours, &OURS).unwrap_err().contains("certificate authority"));
    let other = sp_winapi::Signer { usages: vec!["1.3.6.1.5.5.7.3.3".to_owned()], ..ours.clone() };
    assert!(signed_as(&other, &OURS).unwrap_err().contains("own"));
    assert!(usage.starts_with("1.3.6.1.4.1.311.97.") && usage != "1.3.6.1.4.1.311.97.1.0");
    assert!(OURS.roots.iter().chain(MICROSOFT.roots).all(|root| root.len() == 64));
}

#[test]
fn nothing_else_windows_runs_goes_in_unless_it_is_signed_as_softpresenter() {
    // A library Windows would load from beside the program, unsigned.
    refused("planted-dll", &[("version.dll", b"MZ planted")], "version.dll: it has no signature");
    // A program under another name, found by how it starts.
    refused("renamed", &[("Backgrounds/notes.txt", b"MZ a program named as text")], "notes.txt: it has no signature");
    // Kinds of file Windows runs, or that change how it loads the program, signed or not.
    for (name, file) in [
        ("bat", "start.bat"),
        ("ps1", "Licences/setup.ps1"),
        ("lnk", "SoftPresenter.lnk"),
        ("local", "SoftPresenter.exe.local"),
        ("manifest", "SoftPresenter.exe.manifest"),
    ] {
        refused(name, &[(file, b"words by Esrael Natekin")], "is a kind of file no version has");
    }
    // A helper of ours, signed as SoftPresenter, goes in wherever it is.
    let (said, asked) = checked("helper", &[("Helpers/helper.exe", b"MZ helper by Esrael Natekin")]);
    assert_eq!(said, Ok(()));
    assert!(asked.contains(&"Helpers/helper.exe".to_owned()), "{asked:?}");
}

#[test]
fn files_checked_side_by_side_are_refused_as_one_by_one_would_be() {
    // Two unsigned libraries and a program of another version: the first in the files' order is
    // what is said, whichever check ends first.
    refused(
        "order",
        &[
            ("Helpers/a.dll", b"MZ unsigned"),
            ("Helpers/b.dll", b"MZ unsigned too"),
            ("SoftPresenter.exe", b"MZ program version 0.9.0 by Esrael Natekin"),
        ],
        "a.dll: it has no signature",
    );
    // More programs than are checked at once: each one still is.
    let many: Vec<(String, Vec<u8>)> =
        (0..20).map(|at| (format!("Helpers/h{at:02}.dll"), b"MZ helper by Esrael Natekin".to_vec())).collect();
    let changes: Vec<(&str, &[u8])> = many.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
    let (said, asked) = checked("many", &changes);
    assert_eq!(said, Ok(()));
    assert_eq!(asked.len(), 22, "{asked:?}");
    let mut last = changes.clone();
    last.push(("Helpers/h99.dll", b"MZ unsigned"));
    refused("many-last", &last, "h99.dll: it has no signature");
}

#[test]
fn ffmpeg_goes_in_only_as_the_apps_own_or_signed_as_softpresenter() {
    refused("ffmpeg", &[("ffmpeg.exe", b"MZ another ffmpeg")], "isn\u{2019}t the app\u{2019}s own FFmpeg");
    refused("ffprobe", &[("ffprobe.exe", b"the app's own ffmpeg")], "isn\u{2019}t the app\u{2019}s own FFmpeg");
    // A new FFmpeg, signed for its release.
    let (said, asked) = checked("new-ffmpeg", &[("ffmpeg.exe", b"MZ a new ffmpeg by Esrael Natekin")]);
    assert_eq!(said, Ok(()));
    assert!(asked.contains(&"ffmpeg.exe".to_owned()));
}

#[test]
fn a_new_windows_program_must_say_it_is_the_version_the_release_names() {
    // An older one (a downgrade), a development build, or one that says no version.
    refused(
        "older",
        &[("SoftPresenter.exe", b"MZ program version 0.9.0 by Esrael Natekin")],
        "SoftPresenter.exe is version 0.9.0, not 0.9.1",
    );
    refused(
        "dev",
        &[("SoftPresenter.exe", b"MZ program version 0.9.1-dev.40 by Esrael Natekin")],
        "is version 0.9.1-dev.40, not 0.9.1",
    );
    refused("none", &[("SoftPresenter.exe", b"MZ program by Esrael Natekin")], "doesn\u{2019}t say its version");
    refused("missing", &[("SoftPresenter.exe", b"")], "no SoftPresenter.exe");
    // A wrong version is told apart from a missing signature (the notice says which).
    let (older, _) = checked("older-kind", &[("SoftPresenter.exe", b"MZ program version 0.9.0 by Esrael Natekin")]);
    assert!(matches!(older, Err(Refusal::OtherVersion(_))), "{older:?}");
    let (unsigned, _) = checked("unsigned-kind", &[("SoftPresenter.exe", b"MZ program version 0.9.1")]);
    assert!(matches!(unsigned, Err(Refusal::Unsigned(_))), "{unsigned:?}");
}

#[test]
fn names_windows_would_change_are_refused() {
    for kept in ["SoftPresenter.exe", "READ ME.txt", "Backgrounds", "FFmpeg-LICENSE.md", ".update-old"] {
        assert!(kept_as_named(kept), "{kept}");
    }
    for changed in ["version.dll.", "version.dll ", "x.dll::$DATA", "a:b", "a*b", "a\u{1}b", ""] {
        assert!(!kept_as_named(changed), "{changed:?}");
    }
}

#[test]
fn the_download_is_checked_and_unpacked_through_one_opened_file() {
    let root = temp("one-handle");
    let zip = root.join("a.zip");
    std::fs::write(&zip, b"the download").unwrap();
    let mut file = open_checked(&zip, &sha(b"the download")).unwrap();
    let mut read_back = Vec::new();
    file.read_to_end(&mut read_back).unwrap();
    assert_eq!(read_back, b"the download", "it comes back from its start");
    // While it is open on Windows, nothing else may change it.
    #[cfg(windows)]
    assert!(std::fs::OpenOptions::new().write(true).open(&zip).is_err());
    drop(file);
    let said = open_checked(&zip, &sha(b"something else")).unwrap_err();
    assert!(said.contains("changed before"), "{said}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_puts_every_file_in_and_keeps_what_it_replaced_aside() {
    let (root, install, zip, sha) = windows_install_and_download("swap", NEW_BUILD);
    let mut steps = Vec::new();
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |step: &str| {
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
    let said = apply_with(&plan_for(&install, &zip, &wrong, None), |_, _| true, &no_check_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("changed before"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
    // The app never quit.
    let (root, install, zip, sha) = windows_install_and_download("running", NEW_BUILD);
    let said = apply_with(&plan_for(&install, &zip, &sha, None), |_, _| false, &no_check_asked, &mut |_: &str| {})
        .unwrap_err();
    assert!(said.contains("did not quit"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
    // A download without the program in it.
    let (root, install, zip, sha) = windows_install_and_download("empty", &[("readme.txt", b"x")]);
    let said =
        apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |_: &str| {}).unwrap_err();
    assert!(said.contains("no SoftPresenter.exe"), "{said}");
    untouched(&install);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_windows_updater_checks_every_file_before_anything_goes_in() {
    let zipped = |files: &[(&str, &[u8])]| -> Vec<(String, Vec<u8>)> {
        files.iter().map(|(name, bytes)| (format!("SoftPresenter-Windows/{name}"), bytes.to_vec())).collect()
    };
    fn entries(files: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
        files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect()
    }
    let good = zipped(SIGNED_BUILD);
    let (root, install, zip, sha) = windows_install_and_download("checked", &entries(&good));
    let plan = plan_for(&install, &zip, &sha, Some("Esrael Natekin"));
    let mut steps = Vec::new();
    apply_with(&plan, |_, _| true, &stand_in_check, &mut |step: &str| steps.push(step.to_owned())).unwrap();
    assert_eq!(read(install.join("SoftPresenter.exe")), "MZ program version 0.9.1 by Esrael Natekin");
    assert!(steps.iter().any(|step| step.contains("signed as it must be")), "{steps:?}");
    // The log says what each program and library was found to be, and how long that took.
    for said in [
        "SoftPresenter.exe: signed by Esrael Natekin, version 0.9.1 (",
        "WebView2Loader.dll: signed by Microsoft Corporation (",
        "ffmpeg.exe: the app\u{2019}s own FFmpeg (",
        "ffprobe.exe: the app\u{2019}s own FFmpeg (",
    ] {
        assert!(steps.iter().any(|step| step.starts_with(said) && step.ends_with(" s)")), "{said} {steps:?}");
    }
    assert!(!steps.iter().any(|step| step.contains("Still.jpg")), "data isn't listed: {steps:?}");
    std::fs::remove_dir_all(root).unwrap();
    // WebView2's loader changed beside a genuine program, a library added, an older version, a
    // name Windows would change (on Windows the zip reader already takes it for a name outside
    // the folder): nothing is put in.
    let changed_name = if cfg!(windows) { "outside itself" } else { "keep as named" };
    let swaps: [(&str, &[u8], &str); 4] = [
        ("WebView2Loader.dll", b"MZ a changed loader", "WebView2Loader.dll"),
        ("version.dll", b"MZ planted", "version.dll"),
        ("SoftPresenter.exe", b"MZ program version 0.9.0 by Esrael Natekin", "version 0.9.0, not 0.9.1"),
        ("version.dll.", b"MZ planted", changed_name),
    ];
    for (name, bytes, why) in swaps {
        let mut files: Vec<(&str, &[u8])> = SIGNED_BUILD.iter().copied().filter(|(have, _)| *have != name).collect();
        files.push((name, bytes));
        let changed = zipped(&files);
        let (root, install, zip, sha) = windows_install_and_download("refused", &entries(&changed));
        let plan = plan_for(&install, &zip, &sha, Some("Esrael Natekin"));
        let said = apply_with(&plan, |_, _| true, &stand_in_check, &mut |_: &str| {}).unwrap_err();
        assert!(said.contains(why), "{name}: {said}");
        assert_eq!(read(install.join("SoftPresenter.exe")), "old program", "nothing was changed");
        assert_eq!(read(install.join("WebView2Loader.dll")), "old loader");
        assert!(!install.join("version.dll").exists());
        assert!(!install.join(".update-old").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
    // Off Windows nothing is ever taken as signed.
    #[cfg(not(windows))]
    {
        let folder = temp("off-windows");
        std::fs::write(folder.join("SoftPresenter.exe"), b"MZ program").unwrap();
        assert!(windows_files_checked(&folder, "0.9.1", &mut |_: &str| {}).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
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
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |_: &str| {}).unwrap();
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
    apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |_: &str| {}).unwrap();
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
    let why =
        apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |_: &str| {}).unwrap_err();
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
    let said =
        apply_with(&plan_for(&install, &zip, &sha, None), |_, _| true, &no_check_asked, &mut |_: &str| {}).unwrap_err();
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

/// The helper is the old version's, so it must outwait that version's own quit. (It waited 60 s on a
/// Mac where a quit may take 58.)
#[test]
fn the_helper_waits_longer_than_the_slowest_quit_may_take() {
    let slowest = limits::at_most(true);
    assert!(APP_GONE_WITHIN >= slowest + Duration::from_secs(30), "{APP_GONE_WITHIN:?} for {slowest:?}");
    let asked = std::cell::Cell::new(0);
    let (root, install, zip, sha) = windows_install_and_download("waits", NEW_BUILD);
    let wait = |_, within| {
        asked.set(within);
        false
    };
    apply_with(&plan_for(&install, &zip, &sha, None), wait, &no_check_asked, &mut |_: &str| {}).unwrap_err();
    assert_eq!(Duration::from_millis(asked.get().into()), APP_GONE_WITHIN);
    std::fs::remove_dir_all(root).unwrap();
}

/// An app that goes only after the helper gave the update up is started again then, and not before:
/// started beside the one still ending it was turned away, and nothing was open in the end.
#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_starts_the_old_build_again_once_it_has_gone_after_all() {
    let root = temp("helper-late");
    let marker = root.join("old.txt");
    fake_app(&root, "old", &marker);
    let (app, result, script) = (root.join("SoftPresenter.app"), root.join("result.json"), root.join("helper.sh"));
    std::fs::write(&script, helper_script_mac()).unwrap();
    for (how, starts) in [("direct", true), ("none", false)] {
        let _ = std::fs::remove_file(&result);
        let mut closing = std::process::Command::new("/bin/sleep").arg("600").spawn().unwrap();
        let mut helper = helper_shell(true)
            .arg(&script)
            .arg(closing.id().to_string())
            .args([&root.join("no.zip"), &app, &result])
            .args(["0.9.0", "0.9.1", how, "", "", "1", "60"])
            .spawn()
            .unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while !std::fs::read_to_string(&result).is_ok_and(|words| words.ends_with('\n')) {
            assert!(std::time::Instant::now() < until, "{how}: the helper never gave up");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!((said(&result)["ok"].as_bool(), said(&result)["why"].as_str()), (Some(false), Some(DID_NOT_QUIT)));
        std::thread::sleep(Duration::from_millis(600));
        assert!(!marker.exists(), "{how}: started while the old one still ends");
        closing.kill().unwrap();
        closing.wait().unwrap();
        assert!(!helper.wait().unwrap().success(), "{how}");
        if starts {
            assert_eq!(written(&marker).trim(), "old", "started again");
            std::fs::remove_file(&marker).unwrap();
        } else {
            std::thread::sleep(Duration::from_millis(600));
            assert!(!marker.exists(), "nothing is started after Update When I Quit");
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_helper_script_takes_everything_as_arguments() {
    // Nothing from outside is pasted into the script's text: no placeholders, no paths.
    let script = helper_script_mac();
    assert!(!script.contains("/Users/") && !script.contains("C:\\Users"));
    assert!(script.contains(r#"requirement="$9""#) && script.contains(r#"-R="$requirement""#));
    // What goes into the result file is escaped; the new copy's version is read from it.
    assert!(script.contains(r#""$(esc "$to")""#) && script.contains("CFBundleShortVersionString"));
    // Launch Services looks at the new copy before it is opened (macOS 11 fails the first open of
    // an app replaced at the same place otherwise).
    let register = script.find("lsregister -f \"$1\"").expect("lsregister");
    assert!(register < script.find("open_app \"$1\"").unwrap());
    assert!(script.contains(
        "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
    ));
}

/// Installed as the app quits, nothing is started, but Launch Services still looks at the new copy:
/// on macOS 11 the person's next open fails otherwise.
#[cfg(target_os = "macos")]
#[test]
fn the_helper_registers_the_new_copy_also_when_it_starts_nothing() {
    let root = crate::test_folder::folder().join(format!("sp-register-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // The helper's own start(), with lsregister and opening standing in as notes of what was asked.
    let script = helper_script_mac();
    let start = &script[script.find("start() {").unwrap()..];
    let start = &start[..start.find("\n}\n").unwrap() + 3];
    let said = root.join("said");
    let note = |what: &str| format!("printf '%s\\n' {what} >> '{}'; : ", said.display());
    let start = start
        .replace(
            "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister",
            &note("registered"),
        )
        .replace("open_app ", &note("opened"));
    for (how, asked) in [("none", "registered\n"), ("open", "registered\nopened\n")] {
        let _ = std::fs::remove_file(&said);
        std::fs::write(root.join("start.sh"), format!("how={how}\n{start}\nstart /some/SoftPresenter.app\n")).unwrap();
        let status = std::process::Command::new("/bin/sh").arg(root.join("start.sh")).status().unwrap();
        assert!(status.success(), "{how}");
        assert_eq!(std::fs::read_to_string(&said).unwrap(), asked, "{how}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// Opened as a Mac app, a test copy's own settings go with it, as `open --env`; nothing else of
/// the helper's environment does.
#[cfg(target_os = "macos")]
#[test]
fn the_helper_opens_a_test_copy_with_its_own_settings_only() {
    let root = crate::test_folder::folder().join(format!("sp-open-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // The helper's own open_app, with `open` standing in as a script that lists its arguments.
    let script = helper_script_mac();
    let open_app = &script[script.find("open_app() {").unwrap()..];
    let open_app = &open_app[..open_app.find("\n}\n").unwrap() + 3];
    let said = root.join("said");
    let stand_in = format!(
        "{}\nopen_app /some/SoftPresenter.app\n",
        open_app.replace("/usr/bin/open \"$@\"", &format!("printf '%s\\n' \"$@\" > '{}'; : ", said.display()))
    );
    std::fs::write(root.join("open.sh"), stand_in).unwrap();
    let status = system_tool("/bin/sh")
        .arg(root.join("open.sh"))
        .env("SOFTPRESENTER_DATA", "/tmp/a data folder")
        .env("SOFTPRESENTER_NDI_FOUND", "")
        .env("OTHER", "kept out")
        .status()
        .unwrap();
    assert!(status.success());
    let args = std::fs::read_to_string(&said).unwrap();
    let args: Vec<&str> = args.lines().collect();
    std::fs::remove_dir_all(&root).unwrap();
    assert!(args.windows(2).any(|pair| pair == ["--env", "SOFTPRESENTER_DATA=/tmp/a data folder"]), "{args:?}");
    assert!(args.windows(2).any(|pair| pair == ["--env", "SOFTPRESENTER_NDI_FOUND="]), "{args:?}");
    assert!(!args.iter().any(|arg| arg.contains("OTHER")), "{args:?}");
}

/// The system's own tools start with nothing of the app's environment but a plain PATH, the
/// home folder and the temporary folder.
#[cfg(unix)]
#[test]
fn the_systems_tools_start_with_a_cleared_environment() {
    let said = system_tool("/usr/bin/env").output().unwrap();
    let names: Vec<String> = String::from_utf8_lossy(&said.stdout)
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.to_owned()))
        .collect();
    assert!(names.iter().all(|name| ["PATH", "HOME", "TMPDIR"].contains(&name.as_str())), "{names:?}");
    assert!(String::from_utf8_lossy(&said.stdout).contains("PATH=/usr/bin:/bin\n"));
}

/// A made-up app whose program is a shell script that writes `what` to `marker`, and whose
/// Info.plist names it com.softpresenter.app, version 0.9.1.
#[cfg(target_os = "macos")]
fn fake_app(dir: &Path, what: &str, marker: &Path) {
    fake_app_of(dir, what, marker, "0.9.1");
}

#[cfg(target_os = "macos")]
fn fake_app_of(dir: &Path, what: &str, marker: &Path, version: &str) {
    use std::os::unix::fs::PermissionsExt;
    let macos = dir.join("SoftPresenter.app/Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    let exe = macos.join("softpresenter");
    std::fs::write(&exe, format!("#!/bin/sh\necho {what} > '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>CFBundleIdentifier</key><string>com.softpresenter.app</string>\
         <key>CFBundleExecutable</key><string>softpresenter</string>\
         <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
    );
    std::fs::write(dir.join("SoftPresenter.app/Contents/Info.plist"), plist).unwrap();
}

/// Signs a made-up app ad hoc: its identifier is its Info.plist's, which a requirement naming
/// only the identifier accepts.
#[cfg(target_os = "macos")]
fn sign_ad_hoc(app: &Path) {
    let signed = std::process::Command::new("/usr/bin/codesign").args(["-s", "-", "--force"]).arg(app).status();
    assert!(signed.unwrap().success());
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
    run_helper_to(root, zip, app, result, sha, requirement, "0.9.1");
}

#[cfg(target_os = "macos")]
fn run_helper_to(root: &Path, zip: &Path, app: &Path, result: &Path, sha: &str, requirement: &str, to: &str) {
    let script = root.join("helper.sh");
    std::fs::write(&script, helper_script_mac()).unwrap();
    // A process that has already ended: the helper must not wait for it.
    let mut quick = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    quick.wait().unwrap();
    // In the shell the app starts it in (its environment cleared), as a test copy is.
    let _ = helper_shell(true)
        .arg(&script)
        .arg(quick.id().to_string())
        .arg(zip)
        .arg(app)
        .arg(result)
        .args(["0.9.0", to, "direct", sha, requirement, "60", "60"])
        .status()
        .unwrap();
    // Time for a program that must not have been started to show itself.
    std::thread::sleep(std::time::Duration::from_millis(600));
}

/// What the program the helper started wrote: it runs by itself, on a busy computer seconds later.
#[cfg(target_os = "macos")]
fn written(file: &Path) -> String {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match std::fs::read_to_string(file) {
            Ok(words) if words.ends_with('\n') => return words,
            _ if std::time::Instant::now() > until => {
                panic!("the started program wrote nothing whole to {}", file.display())
            }
            _ => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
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
    assert_eq!(written(&new_marker).trim(), "new", "the new build was started");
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
fn the_mac_helper_and_the_copy_it_starts_again_have_none_of_the_apps_environment() {
    let root = temp("helper-env");
    let (old_marker, env_file) = (root.join("old.txt"), root.join("env.txt"));
    let apps = root.join("apps");
    fake_app(&apps, "old", &old_marker);
    let staging = root.join("stage");
    fake_app(&staging, "new", &env_file);
    // The new build's program writes the environment it was started with.
    let program = staging.join("SoftPresenter.app/Contents/MacOS/softpresenter");
    std::fs::write(&program, format!("#!/bin/sh\n/usr/bin/env > '{}'\n", env_file.display())).unwrap();
    let zip = root.join("new.zip");
    zipped(&staging.join("SoftPresenter.app"), &zip);
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    run_helper(&root, &zip, &app, &result, &sha(&std::fs::read(&zip).unwrap()), "");
    assert_eq!(said(&result)["ok"], true);
    let env = written(&env_file);
    let names: Vec<&str> = env.lines().filter_map(|line| line.split_once('=').map(|(name, _)| name)).collect();
    let kept = ["PATH", "HOME", "TMPDIR", "USER", "LOGNAME", "LANG", "PWD", "OLDPWD", "SHLVL", "_"];
    assert!(names.iter().all(|name| kept.contains(name) || name.starts_with("SOFTPRESENTER_")), "{names:?}");
    assert!(env.contains("PATH=/usr/bin:/bin\n"), "{env}");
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
    assert_eq!(written(&old_marker).trim(), "old", "the old build runs again");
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
    assert_eq!(written(&old_marker).trim(), "old", "the old build was started again");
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
    assert_eq!(written(&old_marker).trim(), "old");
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
    assert_eq!(written(&old_marker).trim(), "old", "the old build runs again");
    assert!(!root.join("new.txt").exists(), "nothing of the new build was used");
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helper_refuses_a_build_that_isnt_the_version_it_was_told() {
    // A requirement this ad hoc signature meets, so only the version decides.
    let requirement = r#"identifier "com.softpresenter.app""#;
    for (version, goes_in) in [("0.9.0", false), ("0.9.1-dev.40", false), ("0.9.1", true)] {
        let root = temp("helper-version");
        let (old_marker, new_marker) = (root.join("old.txt"), root.join("new.txt"));
        let apps = root.join("apps");
        fake_app(&apps, "old", &old_marker);
        let staging = root.join("stage");
        fake_app_of(&staging, "new", &new_marker, version);
        sign_ad_hoc(&staging.join("SoftPresenter.app"));
        let zip = root.join("new.zip");
        zipped(&staging.join("SoftPresenter.app"), &zip);
        let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
        run_helper(&root, &zip, &app, &result, &sha(&std::fs::read(&zip).unwrap()), requirement);
        let said = said(&result);
        assert_eq!(said["ok"], goes_in, "{version}: {said}");
        if goes_in {
            assert_eq!(written(&new_marker).trim(), "new");
        } else {
            assert!(said["why"].as_str().unwrap().contains(&format!("version {version}, not 0.9.1")), "{said}");
            assert_eq!(written(&old_marker).trim(), "old", "the old build runs again");
            assert!(!new_marker.exists());
            assert!(!apps.join("SoftPresenter.app.new").exists() && !apps.join("SoftPresenter.app.old").exists());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_mac_helpers_result_is_json_whatever_the_versions_say() {
    let root = temp("helper-json");
    let apps = root.join("apps");
    fake_app(&apps, "old", &root.join("old.txt"));
    let zip = root.join("bad.zip");
    std::fs::write(&zip, b"not a zip").unwrap();
    let (app, result) = (apps.join("SoftPresenter.app"), root.join("result.json"));
    let to = "0.9.1\",\"ok\":true,\"x\":\"\\";
    run_helper_to(&root, &zip, &app, &result, &sha(b"not a zip"), "", to);
    let said = said(&result);
    assert_eq!(said["ok"], false, "{said}");
    assert_eq!(said["to"].as_str(), Some(to));
    std::fs::remove_dir_all(root).unwrap();
}
