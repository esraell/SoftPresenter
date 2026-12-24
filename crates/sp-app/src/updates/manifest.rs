//! A release's update manifest: the signed list of its files that lets a public copy fetch a
//! newer version itself. `scripts/release-manifest.sh` makes it on the Mac that holds the release
//! key and attaches it to the GitHub release as [`NAME`]; the copy downloads it, checks its
//! Ed25519 signature against the keys it trusts ([`Keys`]), and believes nothing in it before
//! that: the version, and for each platform the file's name, size and SHA-256.
//!
//! The manifest is lines of text. The signature is over the exact bytes of every line before the
//! last, which is `signature=<128 hex>`:
//!
//! ```text
//! softpresenter-update 1
//! version=0.9.1
//! release-key=2 <64 hex> <128 hex>        (only once the release key has been replaced)
//! file=mac SoftPresenter-0.9.1-mac.zip 104762332 <64 hex>
//! file=windows SoftPresenter-0.9.1-windows.zip 71166517 <64 hex>
//! signature=<128 hex>
//! ```
//!
//! **Two keys** are built in: the release key, which signs every release, and a backup key,
//! which signs none routinely and is kept apart from it. A manifest either signed is accepted.
//! The backup key's one other use is to replace the release key, if it is ever lost or stolen:
//! it signs a [`Record`] naming the new release key and a number higher than the one before,
//! and every manifest from then on carries that record as its `release-key=` line. A copy that
//! meets one checks the record against the backup key, trusts the new key from then on (it keeps
//! the record in its data folder, [`trusted`]) and no longer the one it replaced; a record with a
//! lower number, or one the backup key didn't sign, refuses the whole manifest. Because the
//! record rides in every later manifest, a copy that missed the release that changed the key
//! still learns it.
//!
//! The signature is checked first, on the bytes as they came; only then are the lines read, and
//! strictly: anything out of shape refuses the whole manifest.

use std::collections::BTreeMap;
use std::path::Path;

use super::Version;

/// The release key's public half, as 64 hex digits: what every release's manifest is signed
/// with. Its private half is the owner's alone (`scripts/release-manifest.sh` reads it from his
/// login Keychain), and the script refuses to sign with any other. The development builds' key is
/// another.
pub const RELEASE_KEY: &str = "07e3f34815b1c91a0924ae5492723b62392e7b8af5f642d1e01ef7a5587faf75";
/// Which release key [`RELEASE_KEY`] is: 1 for the first, and the [`Record`] that replaces it
/// carries a higher number. A build made after a replacement has the new key here, and its
/// number.
pub const RELEASE_KEY_NUMBER: u32 = 1;
/// The backup key's public half: it signs no release routinely, only a [`Record`] replacing the
/// release key (or, should the release key be lost, a manifest). Its private half is kept
/// offline, apart from the release key's.
pub const BACKUP_KEY: &str = "72913ad1d031af87337fced793c9a7c9eabbddbf3221184727d5ca35e771a999";

/// The keys built into a test build instead (`SOFTPRESENTER_UPDATE_TEST_KEYS`, "release-hex
/// backup-hex", read when the program is built): only a build whose version says it is one
/// (`-updatetest.`) may have them, or it doesn't build. A release build never does.
const TEST_BUILD_KEYS: Option<&str> = match option_env!("SOFTPRESENTER_UPDATE_TEST_KEYS") {
    Some(keys) if !keys.is_empty() => Some(keys),
    _ => None,
};
const _: () = assert!(
    TEST_BUILD_KEYS.is_none() || contains(super::VERSION.as_bytes(), b"-updatetest."),
    "SOFTPRESENTER_UPDATE_TEST_KEYS is only for a build whose version has -updatetest. in it"
);

/// Whether `text` has `part` in it (for a check made while the program is built).
const fn contains(text: &[u8], part: &[u8]) -> bool {
    let mut at = 0;
    while at + part.len() <= text.len() {
        let mut same = 0;
        while same < part.len() && text[at + same] == part[same] {
            same += 1;
        }
        if same == part.len() {
            return true;
        }
        at += 1;
    }
    false
}

/// The manifest's name among a release's files.
pub const NAME: &str = "softpresenter-update.txt";
/// The most of a manifest that is read.
pub const MOST_MANIFEST: u64 = 16 * 1024;
/// The most a file may be (the Mac's universal zip was 105 MB at 0.9.0-dev.34). The script
/// refuses to list a larger one, and the app to fetch one.
pub const MOST_DOWNLOAD: u64 = 400 * 1024 * 1024;
/// Where a copy keeps the record of a replaced release key, in its data folder.
pub const RECORD_FILE: &str = "release-key.txt";

/// The manifest's first line.
pub(super) const FIRST: &str = "softpresenter-update 1";
/// What the backup key signs to name a new release key: this, a space, the number, a space, the
/// key. Never the start of a manifest, so neither signature can pass for the other.
const RECORD_SIGNED: &str = "softpresenter-release-key";

/// What a manifest says, once its signature has been checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    /// Each platform's file (`mac`, `windows`, `linux-amd64`, `linux-arm64`).
    pub files: BTreeMap<String, File>,
}

/// One platform's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// The keys a copy trusts: the release key it has now (its number and public half, 64 hex
/// digits), and the backup key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub release: (u32, String),
    pub backup: String,
}

impl Keys {
    /// The keys built in (a test build's, if it is one).
    pub fn built_in() -> Keys {
        if let Some((release, backup)) = TEST_BUILD_KEYS.and_then(|keys| keys.split_once(' ')) {
            return Keys { release: (RELEASE_KEY_NUMBER, release.to_owned()), backup: backup.to_owned() };
        }
        Keys { release: (RELEASE_KEY_NUMBER, RELEASE_KEY.to_owned()), backup: BACKUP_KEY.to_owned() }
    }

    /// These keys with the release key `record` names, if the backup key signed it and its
    /// number is higher than the release key's; else as they are.
    pub fn with(self, record: Option<&Record>) -> Keys {
        match record {
            Some(record) if record.number > self.release.0 => {
                Keys { release: (record.number, record.key.clone()), ..self }
            }
            _ => self,
        }
    }
}

/// A replacement of the release key, signed by the backup key: the line
/// `release-key=<number> <new key, 64 hex> <signature, 128 hex>`, the signature over
/// `softpresenter-release-key <number> <new key>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub number: u32,
    pub key: String,
    /// The whole line, as it came (what a copy keeps).
    pub line: String,
}

impl Record {
    /// A `release-key=` line, if it is one in shape and the backup key (`backup`) signed it.
    pub fn read(line: &str, backup: &str) -> Option<Record> {
        let [number, key, signature] = line.strip_prefix("release-key=")?.split(' ').collect::<Vec<_>>()[..] else {
            return None;
        };
        let number = (safe(number, 4, |b| b.is_ascii_digit()) && !number.starts_with('0'))
            .then(|| number.parse::<u32>().ok())
            .flatten()?;
        let lower_hex =
            |text: &str, len: usize| text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !lower_hex(key, 64) || !lower_hex(signature, 128) {
            return None;
        }
        let signed = format!("{RECORD_SIGNED} {number} {key}");
        verifies(backup, signed.as_bytes(), &from_hex(signature)?).then(|| Record {
            number,
            key: key.to_owned(),
            line: line.to_owned(),
        })
    }
}

/// Which key signed a manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedBy {
    Release,
    Backup,
}

/// A manifest accepted: what it says, which key signed it, and the record of a new release key
/// it carried that this copy didn't have yet (to keep, [`keep`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Accepted {
    pub manifest: Manifest,
    pub signed_by: SignedBy,
    pub new_key: Option<Record>,
}

/// Why a manifest was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The signature is missing, out of shape, or not a trusted key's over these bytes.
    NotSigned,
    /// Its `release-key=` line isn't one the backup key signed, or names a key older than the
    /// one this copy has.
    Key(&'static str),
    /// Signed, but not in the shape this build reads (a newer manifest format, a bad line).
    Shape(&'static str),
}

/// Whether `signature` is `key`'s (64 hex digits) over `signed`.
fn verifies(key: &str, signed: &[u8], signature: &[u8]) -> bool {
    let Some(key) = from_hex(key).filter(|key| key.len() == 32) else { return false };
    signature.len() == 64
        && aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, &key)
            .verify(signed, signature)
            .is_ok()
}

/// Reads a manifest as it came, checking its signature against `keys` before anything else: the
/// release key (or the one a `release-key=` line the backup key signed names, if its number is
/// higher), else the backup key.
pub fn read(bytes: &[u8], keys: &Keys) -> Result<Accepted, Refused> {
    if bytes.len() as u64 > MOST_MANIFEST {
        return Err(Refused::Shape("too long"));
    }
    // The last line is the signature; the signed bytes are everything before it.
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let at = body.iter().rposition(|byte| *byte == b'\n').ok_or(Refused::NotSigned)?;
    let (signed, last) = (&bytes[..=at], &body[at + 1..]);
    let signature = last.strip_prefix(b"signature=").ok_or(Refused::NotSigned)?;
    let signature = std::str::from_utf8(signature)
        .ok()
        .and_then(from_hex)
        .filter(|sig| sig.len() == 64)
        .ok_or(Refused::NotSigned)?;
    // A new release key, if a line names one: believed only as the backup key signed it.
    let mut release = keys.release.clone();
    let mut new_key = None;
    let named = signed.split(|byte| *byte == b'\n').find(|line| line.starts_with(b"release-key="));
    if let Some(line) = named {
        let line = std::str::from_utf8(line).map_err(|_| Refused::Key("not text"))?;
        let record = Record::read(line, &keys.backup).ok_or(Refused::Key("not signed by the backup key"))?;
        if record.number > release.0 {
            release = (record.number, record.key.clone());
            new_key = Some(record);
        } else if record.number != release.0 || record.key != release.1 {
            return Err(Refused::Key("older than the release key this copy has"));
        }
    }
    let signed_by = if verifies(&release.1, signed, &signature) {
        SignedBy::Release
    } else if verifies(&keys.backup, signed, &signature) {
        SignedBy::Backup
    } else {
        return Err(Refused::NotSigned);
    };
    Ok(Accepted { manifest: parse(signed)?, signed_by, new_key })
}

/// The keys this copy trusts: those built in, with the release key a record kept in `data` (its
/// data folder) names, if the backup key signed that record and it is newer than the one built
/// in. The record is checked again each time it is read: a file written there by anything else
/// changes nothing.
pub fn trusted(data: Option<&Path>) -> Keys {
    let keys = Keys::built_in();
    let kept = data.and_then(|data| std::fs::read_to_string(data.join(RECORD_FILE)).ok());
    let record = kept.as_deref().and_then(|text| Record::read(text.trim_end_matches('\n'), &keys.backup));
    keys.with(record.as_ref())
}

/// Keeps `record` in `data` (the copy's data folder), for [`trusted`]: written beside, then put
/// in place, so a half-written one is never read.
pub fn keep(data: &Path, record: &Record) -> Result<(), String> {
    std::fs::create_dir_all(data).map_err(|e| format!("the data folder could not be made: {e}"))?;
    let part = data.join(format!("{RECORD_FILE}.part"));
    std::fs::write(&part, format!("{}\n", record.line))
        .map_err(|e| format!("{RECORD_FILE} could not be written: {e}"))?;
    std::fs::rename(&part, data.join(RECORD_FILE)).map_err(|e| format!("{RECORD_FILE} could not be put in place: {e}"))
}

/// The signed lines, read strictly.
fn parse(signed: &[u8]) -> Result<Manifest, Refused> {
    let text = std::str::from_utf8(signed).map_err(|_| Refused::Shape("not text"))?;
    let text = text.strip_suffix('\n').ok_or(Refused::Shape("no last newline"))?;
    let mut lines = text.split('\n');
    if lines.next() != Some(FIRST) {
        return Err(Refused::Shape("not a manifest this version reads"));
    }
    let version = lines
        .next()
        .and_then(|line| line.strip_prefix("version="))
        .filter(|version| safe(version, 40, |b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')))
        .filter(|version| Version::parse(version).is_some())
        .ok_or(Refused::Shape("no version"))?;
    let mut files = BTreeMap::new();
    let mut lines = lines.peekable();
    // The record of a new release key, read (and its signature checked) by [`read`]: only here.
    lines.next_if(|line| line.starts_with("release-key="));
    for line in lines {
        let entry = line.strip_prefix("file=").ok_or(Refused::Shape("a line that isn't a file"))?;
        let [platform, name, size, sha256] = entry.split(' ').collect::<Vec<_>>()[..] else {
            return Err(Refused::Shape("a file line out of shape"));
        };
        if !safe(platform, 20, |b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err(Refused::Shape("a bad platform"));
        }
        if !safe(name, 100, |b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) || name.starts_with('.') {
            return Err(Refused::Shape("a bad file name"));
        }
        let size = (safe(size, 10, |b| b.is_ascii_digit()) && !size.starts_with('0'))
            .then(|| size.parse::<u64>().ok())
            .flatten()
            .filter(|size| (1..=MOST_DOWNLOAD).contains(size))
            .ok_or(Refused::Shape("a bad size"))?;
        if sha256.len() != 64 || !sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(Refused::Shape("a bad checksum"));
        }
        let file = File { name: name.to_owned(), size, sha256: sha256.to_owned() };
        if files.insert(platform.to_owned(), file).is_some() {
            return Err(Refused::Shape("a platform twice"));
        }
    }
    if files.is_empty() {
        return Err(Refused::Shape("no files"));
    }
    Ok(Manifest { version: version.to_owned(), files })
}

/// Whether `text` is 1 to `most` bytes, each allowed.
fn safe(text: &str, most: usize, allowed: impl Fn(u8) -> bool) -> bool {
    !text.is_empty() && text.len() <= most && text.bytes().all(allowed)
}

/// Bytes from hex digits (either case); `None` if they aren't.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok()).collect()
}

/// This system's platform in a manifest: the one a copy here can put in itself. `None` where
/// copies never replace themselves (Linux: the system's updates, or whoever built it).
pub fn platform() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("mac")
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some("windows")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    /// Throwaway keys whose private halves were deleted once `scripts/release-manifest.sh` had
    /// signed the tests' manifests with them (`testdata/update-manifest*.txt`): a release key, a
    /// backup key, and the release key the backup key named in its place. Only the tests know
    /// them: no build that runs ever believes them.
    const TEST_KEY: &str = "37315255603e2145b864cf825e46379a6c30e7d4bcc9d3989cc83f1021fe8022";
    const TEST_BACKUP_KEY: &str = "0ee5e51aac5c9695b1d6ebed984991f9ef548f842a15e13c850b845cc994178b";
    const TEST_NEW_KEY: &str = "adf097649c48644d103a84d23b2894781f9c1ad33df06cced166a05610063a26";

    /// The manifests the script made: with the release key; with the release key it named in
    /// its place, carrying the backup key's record of that; with the backup key.
    const MADE: &[u8] = include_bytes!("../testdata/update-manifest.txt");
    const MADE_REPLACED: &[u8] = include_bytes!("../testdata/update-manifest-replaced.txt");
    const MADE_BACKUP: &[u8] = include_bytes!("../testdata/update-manifest-backup.txt");

    fn script_keys() -> Keys {
        Keys { release: (1, TEST_KEY.to_owned()), backup: TEST_BACKUP_KEY.to_owned() }
    }

    /// A key made here, from a seed.
    struct Key(Ed25519KeyPair);

    impl Key {
        fn new(seed: u8) -> Key {
            Key(Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap())
        }
        fn public(&self) -> String {
            hex(self.0.public_key().as_ref())
        }
        fn sign(&self, bytes: &[u8]) -> String {
            hex(self.0.sign(bytes).as_ref())
        }
        /// `body` (the signed lines), signed.
        fn manifest(&self, body: &str) -> Vec<u8> {
            format!("{body}signature={}\n", self.sign(body.as_bytes())).into_bytes()
        }
        /// The line naming `key` release key `number`, signed by this key.
        fn record(&self, number: u32, key: &Key) -> String {
            let signed = format!("{RECORD_SIGNED} {number} {}", key.public());
            format!("release-key={number} {} {}", key.public(), self.sign(signed.as_bytes()))
        }
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn body(record: Option<&str>) -> String {
        let record = record.map(|line| format!("{line}\n")).unwrap_or_default();
        format!("{FIRST}\nversion=0.9.2\n{record}file=mac A.zip 10 {}\n", "a".repeat(64))
    }

    const RELEASE: u8 = 1;
    const BACKUP: u8 = 2;
    const NEW: u8 = 3;
    const NEWER: u8 = 4;
    const STRANGER: u8 = 9;

    fn keys_with(number: u32, release: &Key) -> Keys {
        Keys { release: (number, release.public()), backup: Key::new(BACKUP).public() }
    }

    fn built_in_like() -> Keys {
        keys_with(1, &Key::new(RELEASE))
    }

    #[test]
    fn a_manifest_the_script_signed_is_read() {
        let accepted = read(MADE, &script_keys()).expect("the script's manifest verifies");
        assert_eq!(accepted.signed_by, SignedBy::Release);
        assert_eq!(accepted.new_key, None);
        let manifest = accepted.manifest;
        assert_eq!(manifest.version, "0.9.1");
        assert_eq!(
            manifest.files.get("mac"),
            Some(&File {
                name: "SoftPresenter-0.9.1-mac.zip".to_owned(),
                size: 27,
                sha256: "2f2760c3721fc597a7295edaca642381e5000b2355bc12d71e2dcda25a038bb1".to_owned(),
            })
        );
        assert_eq!(manifest.files.keys().collect::<Vec<_>>(), ["linux-amd64", "mac", "windows"]);
        // Without its last newline too.
        assert!(read(MADE.strip_suffix(b"\n").unwrap(), &script_keys()).is_ok());
    }

    #[test]
    fn the_scripts_backup_signed_and_replacing_manifests_are_read() {
        // The backup key signed it.
        let accepted = read(MADE_BACKUP, &script_keys()).expect("the backup key's manifest verifies");
        assert_eq!(accepted.signed_by, SignedBy::Backup);
        // Signed by the release key the backup key named in its place, with its record.
        let accepted = read(MADE_REPLACED, &script_keys()).expect("the replaced key's manifest verifies");
        assert_eq!(accepted.signed_by, SignedBy::Release);
        let record = accepted.new_key.expect("it names a new release key");
        assert_eq!((record.number, record.key.as_str()), (2, TEST_NEW_KEY));
        // Once that key is kept, the old one is refused.
        let after = script_keys().with(Some(&record));
        assert_eq!(after.release, (2, TEST_NEW_KEY.to_owned()));
        assert_eq!(read(MADE, &after), Err(Refused::NotSigned));
        assert!(read(MADE_REPLACED, &after).is_ok_and(|accepted| accepted.new_key.is_none()));
    }

    #[test]
    fn a_manifest_signed_by_either_key_is_accepted_and_by_no_other() {
        let keys = built_in_like();
        let release = read(&Key::new(RELEASE).manifest(&body(None)), &keys).unwrap();
        assert_eq!((release.signed_by, release.new_key), (SignedBy::Release, None));
        let backup = read(&Key::new(BACKUP).manifest(&body(None)), &keys).unwrap();
        assert_eq!((backup.signed_by, backup.new_key), (SignedBy::Backup, None));
        assert_eq!(read(&Key::new(STRANGER).manifest(&body(None)), &keys), Err(Refused::NotSigned));
        // A trusted key's signature over other bytes.
        let mut moved = Key::new(RELEASE).manifest(&body(None));
        let at = moved.iter().position(|byte| *byte == b'9').unwrap();
        moved[at] = b'8';
        assert_eq!(read(&moved, &keys), Err(Refused::NotSigned));
    }

    #[test]
    fn the_backup_key_replaces_the_release_key_and_the_old_one_is_refused_from_then_on() {
        let (release, backup, new) = (Key::new(RELEASE), Key::new(BACKUP), Key::new(NEW));
        let keys = built_in_like();
        let record = backup.record(2, &new);
        // A manifest the backup key signed, carrying the new key.
        let accepted = read(&backup.manifest(&body(Some(&record))), &keys).unwrap();
        assert_eq!(accepted.signed_by, SignedBy::Backup);
        let kept = accepted.new_key.expect("the new key");
        assert_eq!((kept.number, kept.key.clone(), kept.line.clone()), (2, new.public(), record.clone()));
        // And as every later release does it: signed by the new key, carrying the record. A copy
        // that missed the release that changed the key still takes it.
        let accepted = read(&new.manifest(&body(Some(&record))), &keys).unwrap();
        assert_eq!((accepted.signed_by, accepted.new_key.as_ref()), (SignedBy::Release, Some(&kept)));
        // Without the record, a copy that never heard of the new key refuses it.
        assert_eq!(read(&new.manifest(&body(None)), &keys), Err(Refused::NotSigned));
        // Once kept: the new key is the release key, with the record or without it; the old one
        // is refused, whether or not it carries the record; the backup key still signs.
        let after = keys.clone().with(Some(&kept));
        assert_eq!(after.release, (2, new.public()));
        assert!(read(&new.manifest(&body(None)), &after).is_ok_and(|a| a.new_key.is_none()));
        assert!(read(&new.manifest(&body(Some(&record))), &after).is_ok_and(|a| a.new_key.is_none()));
        assert_eq!(read(&release.manifest(&body(None)), &after), Err(Refused::NotSigned));
        assert_eq!(read(&release.manifest(&body(Some(&record))), &after), Err(Refused::NotSigned));
        assert!(read(&backup.manifest(&body(None)), &after).is_ok());
        // A third key later, number 3, replaces the second.
        let newer = Key::new(NEWER);
        let third = read(&newer.manifest(&body(Some(&backup.record(3, &newer)))), &after).unwrap();
        assert_eq!(third.new_key.map(|record| record.number), Some(3));
    }

    #[test]
    fn only_the_backup_key_may_name_a_new_release_key() {
        let (release, backup, new) = (Key::new(RELEASE), Key::new(BACKUP), Key::new(NEW));
        let keys = built_in_like();
        let refused = Err(Refused::Key("not signed by the backup key"));
        // The release key naming another in its place, in a manifest it signs: refused, whole.
        let by_release = release.record(2, &new);
        assert_eq!(read(&release.manifest(&body(Some(&by_release))), &keys), refused);
        assert_eq!(read(&new.manifest(&body(Some(&by_release))), &keys), refused);
        // Even under the backup key's own signature, the record must be the backup key's.
        assert_eq!(read(&backup.manifest(&body(Some(&by_release))), &keys), refused);
        // A stranger's record; the backup key's record with its key or number changed.
        let by_stranger = Key::new(STRANGER).record(2, &new);
        assert_eq!(read(&new.manifest(&body(Some(&by_stranger))), &keys), refused);
        let record = backup.record(2, &new);
        let other_key = record.replace(&new.public(), &Key::new(STRANGER).public());
        assert_eq!(read(&Key::new(STRANGER).manifest(&body(Some(&other_key))), &keys), refused);
        let other_number = record.replacen("release-key=2", "release-key=5", 1);
        assert_eq!(read(&new.manifest(&body(Some(&other_number))), &keys), refused);
        // The record's signature can't pass for a manifest's.
        let signature = record.rsplit(' ').next().unwrap();
        let posing = format!("{}signature={signature}\n", body(None));
        assert_eq!(read(posing.as_bytes(), &keys), Err(Refused::NotSigned));
    }

    #[test]
    fn a_record_older_than_the_key_a_copy_has_refuses_the_manifest() {
        let (backup, new, newer) = (Key::new(BACKUP), Key::new(NEW), Key::new(NEWER));
        let keys = keys_with(3, &newer);
        // Number 2 again, after 3: a replay of an older replacement.
        let old = backup.record(2, &new);
        let older = Err(Refused::Key("older than the release key this copy has"));
        assert_eq!(read(&new.manifest(&body(Some(&old))), &keys), older);
        assert_eq!(read(&backup.manifest(&body(Some(&old))), &keys), older);
        // The same number naming another key.
        let other = backup.record(3, &new);
        assert_eq!(read(&new.manifest(&body(Some(&other))), &keys), older);
        // The same record as the key it has: nothing new.
        let same = backup.record(3, &newer);
        assert!(read(&newer.manifest(&body(Some(&same))), &keys).is_ok_and(|a| a.new_key.is_none()));
        // A build whose own key is number 1 takes no record numbered 1 for another key.
        let one = backup.record(1, &new);
        assert_eq!(read(&new.manifest(&body(Some(&one))), &built_in_like()), older);
    }

    #[test]
    fn a_record_is_read_only_after_the_version_and_only_once() {
        let (backup, new) = (Key::new(BACKUP), Key::new(NEW));
        let record = backup.record(2, &new);
        let sha = "a".repeat(64);
        let late = format!("{FIRST}\nversion=0.9.2\nfile=mac A.zip 10 {sha}\n{record}\n");
        assert_eq!(read(&new.manifest(&late), &built_in_like()), Err(Refused::Shape("a line that isn't a file")));
        let twice = format!("{FIRST}\nversion=0.9.2\n{record}\n{record}\nfile=mac A.zip 10 {sha}\n");
        assert_eq!(read(&new.manifest(&twice), &built_in_like()), Err(Refused::Shape("a line that isn't a file")));
        for bad in [
            format!("release-key=02 {} {}", new.public(), "0".repeat(128)),
            format!("release-key=2 {}", new.public()),
            format!("release-key=2 {} {} x", new.public(), "0".repeat(128)),
            record.replace(&new.public(), &new.public().to_uppercase()),
            record.replacen("release-key=2", "release-key=99999", 1),
        ] {
            assert_eq!(Record::read(&bad, &backup.public()), None, "{bad}");
        }
        assert!(Record::read(&record, &backup.public()).is_some());
    }

    #[test]
    fn a_kept_record_is_checked_again_each_time_it_is_read() {
        let root = crate::test_folder::folder().join(format!("sp-release-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Nothing kept: the built-in keys.
        assert_eq!(trusted(Some(&root)), Keys::built_in());
        assert_eq!(trusted(None), Keys::built_in());
        // A record the built-in backup key didn't sign, or out of shape: the built-in keys.
        let new = Key::new(NEW);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(RECORD_FILE), format!("{}\n", Key::new(BACKUP).record(2, &new))).unwrap();
        assert_eq!(trusted(Some(&root)), Keys::built_in());
        std::fs::write(root.join(RECORD_FILE), "release-key=2 nonsense\n").unwrap();
        assert_eq!(trusted(Some(&root)), Keys::built_in());
        // What `keep` writes is read back as written, with nothing left beside it.
        let record = Record { number: 2, key: new.public(), line: Key::new(BACKUP).record(2, &new) };
        keep(&root, &record).unwrap();
        assert_eq!(std::fs::read_to_string(root.join(RECORD_FILE)).unwrap(), format!("{}\n", record.line));
        assert!(!root.join(format!("{RECORD_FILE}.part")).exists());
        // Keys::with takes a record only if its number is higher than the release key's.
        let keys = built_in_like();
        assert_eq!(keys.clone().with(Some(&record)).release, (2, new.public()));
        let older = Record { number: 1, ..record.clone() };
        assert_eq!(keys.clone().with(Some(&older)), keys);
        assert_eq!(keys.clone().with(None), keys);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_bad_signature_refuses_the_whole_manifest() {
        let keys = script_keys();
        // Other keys: the built-in ones refuse what the throwaway key signed.
        assert_eq!(read(MADE, &Keys::built_in()), Err(Refused::NotSigned));
        // Any byte changed, in what is signed or in the signature.
        for at in [30, 60, 100, MADE.len() - 20] {
            let mut changed = MADE.to_vec();
            changed[at] = if changed[at] == b'1' { b'2' } else { b'1' };
            assert_eq!(read(&changed, &keys), Err(Refused::NotSigned), "byte {at} changed");
        }
        // A line added after the signature, or before it.
        let mut after = MADE.to_vec();
        after.extend_from_slice(b"file=mac Evil.zip 5 aaaa\n");
        assert_eq!(read(&after, &keys), Err(Refused::NotSigned));
        let text = std::str::from_utf8(MADE).unwrap();
        let before = text.replacen("version=0.9.1\n", "version=0.9.1\nfile=mac Evil.zip 5 aaaa\n", 1);
        assert_eq!(read(before.as_bytes(), &keys), Err(Refused::NotSigned));
        // No signature, half a one, or empty keys.
        let unsigned = text.rsplit_once("signature=").unwrap().0;
        assert_eq!(read(unsigned.as_bytes(), &keys), Err(Refused::NotSigned));
        let half = &text[..text.len() - 40];
        assert_eq!(read(half.as_bytes(), &keys), Err(Refused::NotSigned));
        let empty = Keys { release: (1, String::new()), backup: String::new() };
        assert_eq!(read(MADE, &empty), Err(Refused::NotSigned));
        assert_eq!(read(b"", &keys), Err(Refused::NotSigned));
    }

    #[test]
    fn signed_lines_out_of_shape_are_refused() {
        let ok = |text: &str| parse(text.as_bytes());
        let sha = "a".repeat(64);
        let good = format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {sha}\n");
        assert!(ok(&good).is_ok());
        for bad in [
            format!("softpresenter-update 2\nversion=0.9.1\nfile=mac A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=bibles-4\nfile=mac A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {sha}"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {sha}\n\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac ../A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac .A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=Mac A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 010 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 0 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip {} {sha}\n", MOST_DOWNLOAD + 1),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {}\n", "A".repeat(64)),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {sha}\nfile=mac B.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nnotes=hello\nfile=mac A.zip 10 {sha}\n"),
            format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip 10 {sha}\nrelease-key=2 x y\n"),
        ] {
            assert!(ok(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_oversized_manifest_or_file_is_refused() {
        let long = vec![b'x'; MOST_MANIFEST as usize + 1];
        assert_eq!(read(&long, &script_keys()), Err(Refused::Shape("too long")));
        let sha = "a".repeat(64);
        let too_big = format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip {} {sha}\n", MOST_DOWNLOAD + 1);
        assert_eq!(parse(too_big.as_bytes()), Err(Refused::Shape("a bad size")));
        let at_most = format!("{FIRST}\nversion=0.9.1\nfile=mac A.zip {MOST_DOWNLOAD} {sha}\n");
        assert!(parse(at_most.as_bytes()).is_ok());
    }

    #[test]
    fn hex_is_read_strictly() {
        assert_eq!(from_hex("00ff"), Some(vec![0, 255]));
        assert_eq!(from_hex("ABcd"), Some(vec![0xab, 0xcd]));
        for bad in ["0", "0g", "+1", " 1"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_built_in_keys_are_two_keys() {
        for key in [RELEASE_KEY, BACKUP_KEY] {
            assert_eq!(from_hex(key).map(|key| key.len()), Some(32), "{key}");
            assert!(![TEST_KEY, TEST_BACKUP_KEY, TEST_NEW_KEY].contains(&key));
        }
        assert_ne!(RELEASE_KEY, BACKUP_KEY);
        assert_eq!(RELEASE_KEY_NUMBER, 1);
        // A build without test keys trusts the built-in ones.
        assert_eq!(TEST_BUILD_KEYS, None);
        assert_eq!(Keys::built_in(), Keys { release: (1, RELEASE_KEY.to_owned()), backup: BACKUP_KEY.to_owned() });
        // Only a test version may carry test keys (checked while the program is built).
        assert!(contains(b"0.9.0-updatetest.2", b"-updatetest."));
        assert!(!contains(b"0.9.0-dev.37", b"-updatetest."));
        assert!(!contains(b"0.9.0", b"-updatetest."));
    }
}
