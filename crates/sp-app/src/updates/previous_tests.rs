use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = crate::test_folder::folder()
        .join(format!("sp-previous \u{41f}\u{435}\u{441}\u{43d}\u{438} {name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A key made here, trusted by [`keys`] alone.
fn key(seed: u8) -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
}

fn keys() -> manifest::Keys {
    let public = |seed| hex(key(seed).public_key().as_ref());
    manifest::Keys { release: (1, public(1)), backup: public(2) }
}

/// A signed manifest naming one zip for the Mac, and that zip in `place`.
fn kept_version(place: &Path, version: &str, bytes: &[u8], signer: u8) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    std::fs::create_dir_all(place).unwrap();
    let name = format!("SoftPresenter-{version}-mac.zip");
    std::fs::write(place.join(&name), bytes).unwrap();
    let sha = hex(&Sha256::digest(bytes));
    let body = format!("{}\nversion={version}\nfile=mac {name} {} {sha}\n", manifest::FIRST, bytes.len());
    let signature = hex(key(signer).sign(body.as_bytes()).as_ref());
    format!("{body}signature={signature}\n").into_bytes()
}

#[test]
fn only_an_older_version_from_the_lowest_up_can_be_gone_back_to() {
    for (version, own, may) in [
        ("1.0.1", "1.1.0", true),
        ("1.1.0", "1.2.0", true),
        ("1.1.0-rc.1", "1.1.0", true),
        // Never a newer one, nor the same.
        ("1.2.0", "1.1.0", false),
        ("1.1.0", "1.1.0", false),
        // Never below the lowest, a pre-release of it neither.
        ("1.0.0", "1.1.0", false),
        ("1.0.1-rc.1", "1.1.0", false),
        ("0.9.0-dev.39", "1.1.0", false),
        ("", "1.1.0", false),
        ("../1.0.1", "1.1.0", false),
    ] {
        assert_eq!(may_go_back(version, own), may, "{version} from {own}");
    }
}

#[test]
fn a_kept_version_is_used_only_when_everything_about_it_is_as_signed() {
    let place = temp("kept");
    let good = b"the program".as_slice();
    let bytes = kept_version(&place, "1.1.0", good, 1);
    let zip = place.join("SoftPresenter-1.1.0-mac.zip");
    let ask = |bytes: &[u8], wanted: &str, own: &str| kept(bytes, &keys(), wanted, own, "mac", &place);
    assert!(ask(&bytes, "1.1.0", "1.2.0").is_ok());

    // Asked for another version, or from a version it isn't older than.
    assert!(ask(&bytes, "1.1.1", "1.2.0").is_err());
    assert!(ask(&bytes, "1.1.0", "1.1.0").is_err());
    // No file for this system.
    assert!(kept(&bytes, &keys(), "1.1.0", "1.2.0", "windows", &place).is_err());
    // One byte of the manifest changed; signed by a stranger.
    let changed = String::from_utf8(bytes.clone()).unwrap().replace("file=mac", "file=mac ").into_bytes();
    assert!(ask(&changed, "1.1.0", "1.2.0").is_err());
    let strangers = kept_version(&place, "1.1.0", good, 9);
    assert!(ask(&strangers, "1.1.0", "1.2.0").is_err());

    // The zip changed: another of the same size, a shorter one, none.
    std::fs::write(&zip, b"The program").unwrap();
    assert!(ask(&bytes, "1.1.0", "1.2.0").unwrap_err().contains("manifest names"));
    std::fs::write(&zip, b"the prog").unwrap();
    assert!(ask(&bytes, "1.1.0", "1.2.0").unwrap_err().contains("size"));
    std::fs::remove_file(&zip).unwrap();
    assert!(ask(&bytes, "1.1.0", "1.2.0").is_err());
}

#[test]
fn the_version_before_is_noted_when_a_newer_one_takes_its_place() {
    let folder = temp("before");
    note_versions(&folder, "1.1.0", None);
    assert_eq!(before(&folder, "1.1.0"), None, "nothing is known of the first");
    note_versions(&folder, "1.2.0", Some("1.1.0"));
    assert_eq!(before(&folder, "1.2.0").as_deref(), Some("1.1.0"));
    // The same version's next starts keep it.
    note_versions(&folder, "1.2.0", Some("1.2.0"));
    assert_eq!(before(&folder, "1.2.0").as_deref(), Some("1.1.0"));
    // Gone back: there is no earlier one, never the newer.
    note_versions(&folder, "1.1.0", Some("1.2.0"));
    assert_eq!(before(&folder, "1.1.0"), None);
    // A name that is no version is never a folder's name.
    note_versions(&folder, "1.3.0", Some("../../1.2.0"));
    assert_eq!(before(&folder, "1.3.0"), None);
}

#[test]
fn only_the_running_version_and_the_one_before_are_kept() {
    let folder = temp("settle");
    for version in ["1.0.1", "1.1.0", "1.2.0"] {
        kept_version(&folder.join(KEPT).join(version), version, b"zip", 1);
    }
    std::fs::create_dir_all(folder.join(KEPT).join("not a version")).unwrap();
    note_versions(&folder, "1.2.0", Some("1.1.0"));
    settle(&folder, "1.2.0", true);
    assert!(!is_kept(&folder, "1.0.1"), "one older than the one before goes");
    assert!(is_kept(&folder, "1.1.0") && is_kept(&folder, "1.2.0"));
    assert_eq!(kept_bytes(&folder), 6, "the two zips, three bytes each");
    assert!(folder.join(KEPT).join("not a version").exists(), "what isn't ours stays");
    // On a full disk none is kept.
    settle(&folder, "1.2.0", false);
    assert!(!is_kept(&folder, "1.1.0") && !is_kept(&folder, "1.2.0"));
    assert_eq!(before(&folder, "1.2.0").as_deref(), Some("1.1.0"), "it can still be downloaded");
}

#[test]
fn the_version_gone_back_from_is_known_to_the_one_gone_back_to_only() {
    let folder = temp("went");
    assert_eq!(went_back(&folder, "1.1.0"), None);
    write_json(&folder.join(WENT_BACK), &WentBack { from: "1.2.0".to_owned(), to: "1.1.0".to_owned() });
    assert_eq!(went_back(&folder, "1.1.0").as_deref(), Some("1.2.0"));
    assert_eq!(went_back(&folder, "1.2.0"), None, "once in again, nothing is said of it");
}
