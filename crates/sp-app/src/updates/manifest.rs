//! A release's update manifest: the signed list of its files that lets a public copy fetch a
//! newer version itself. `scripts/release-manifest.sh` makes it on the Mac that holds the release
//! key and attaches it to the GitHub release as [`NAME`]; the copy downloads it, checks its
//! Ed25519 signature against [`RELEASE_KEY`], built in here, and believes nothing in it before
//! that: the version, and for each platform the file's name, size and SHA-256.
//!
//! The manifest is lines of text. The signature is over the exact bytes of every line before the
//! last, which is `signature=<128 hex>`:
//!
//! ```text
//! softpresenter-update 1
//! version=0.9.1
//! file=mac SoftPresenter-0.9.1-mac.zip 104762332 <64 hex>
//! file=windows SoftPresenter-0.9.1-windows.zip 71166517 <64 hex>
//! signature=<128 hex>
//! ```
//!
//! The signature is checked first, on the bytes as they came; only then are the lines read, and
//! strictly: anything out of shape refuses the whole manifest.

use std::collections::BTreeMap;

use super::Version;

/// The release key's public half, as 64 hex digits: what every manifest must be signed with.
/// Its private half is on the owner's Mac only (`~/.config/softpresenter/release-signing/`), and
/// `scripts/release-manifest.sh` refuses to sign with any other. The development builds' key is
/// another.
pub const RELEASE_KEY: &str = "07e3f34815b1c91a0924ae5492723b62392e7b8af5f642d1e01ef7a5587faf75";

/// The public half of a throwaway key, whose private half was deleted once it had signed the
/// tests' manifest (`testdata/update-manifest.txt`, made by `scripts/release-manifest.sh`). Only
/// the tests know it: no build that runs ever believes it.
#[cfg(test)]
pub const TEST_KEY: &str = "37315255603e2145b864cf825e46379a6c30e7d4bcc9d3989cc83f1021fe8022";

/// The manifest's name among a release's files.
pub const NAME: &str = "softpresenter-update.txt";
/// The most of a manifest that is read.
pub const MOST_MANIFEST: u64 = 16 * 1024;
/// The most a file may be (the Mac's universal zip was 105 MB at 0.9.0-dev.34). The script
/// refuses to list a larger one, and the app to fetch one.
pub const MOST_DOWNLOAD: u64 = 400 * 1024 * 1024;

/// The manifest's first line.
const FIRST: &str = "softpresenter-update 1";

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

/// Why a manifest was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The signature is missing, out of shape, or not the key's over these bytes.
    NotSigned,
    /// Signed, but not in the shape this build reads (a newer manifest format, a bad line).
    Shape(&'static str),
}

/// Reads a manifest as it came, checking its signature against `key` (64 hex digits) before
/// anything else.
pub fn read(bytes: &[u8], key: &str) -> Result<Manifest, Refused> {
    if bytes.len() as u64 > MOST_MANIFEST {
        return Err(Refused::Shape("too long"));
    }
    // The last line is the signature; the signed bytes are everything before it.
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let at = body.iter().rposition(|byte| *byte == b'\n').ok_or(Refused::NotSigned)?;
    let (signed, last) = (&bytes[..=at], &body[at + 1..]);
    let signature = last.strip_prefix(b"signature=").ok_or(Refused::NotSigned)?;
    let signature = std::str::from_utf8(signature).ok().and_then(from_hex).filter(|sig| sig.len() == 64);
    let key = from_hex(key).filter(|key| key.len() == 32).ok_or(Refused::NotSigned)?;
    let signature = signature.ok_or(Refused::NotSigned)?;
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, &key)
        .verify(signed, &signature)
        .map_err(|_| Refused::NotSigned)?;
    parse(signed)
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
    use super::*;

    /// The manifest `scripts/release-manifest.sh` made with the throwaway key.
    const MADE: &[u8] = include_bytes!("../testdata/update-manifest.txt");

    #[test]
    fn a_manifest_the_script_signed_is_read() {
        let manifest = read(MADE, TEST_KEY).expect("the script's manifest verifies");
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
        assert!(read(MADE.strip_suffix(b"\n").unwrap(), TEST_KEY).is_ok());
    }

    #[test]
    fn a_bad_signature_refuses_the_whole_manifest() {
        // Another key: the release key itself refuses what the throwaway key signed.
        assert_eq!(read(MADE, RELEASE_KEY), Err(Refused::NotSigned));
        // Any byte changed, in what is signed or in the signature.
        for at in [30, 60, 100, MADE.len() - 20] {
            let mut changed = MADE.to_vec();
            changed[at] = if changed[at] == b'1' { b'2' } else { b'1' };
            assert_eq!(read(&changed, TEST_KEY), Err(Refused::NotSigned), "byte {at} changed");
        }
        // A line added after the signature, or before it.
        let mut after = MADE.to_vec();
        after.extend_from_slice(b"file=mac Evil.zip 5 aaaa\n");
        assert_eq!(read(&after, TEST_KEY), Err(Refused::NotSigned));
        let text = std::str::from_utf8(MADE).unwrap();
        let before = text.replacen("version=0.9.1\n", "version=0.9.1\nfile=mac Evil.zip 5 aaaa\n", 1);
        assert_eq!(read(before.as_bytes(), TEST_KEY), Err(Refused::NotSigned));
        // No signature, half a one, or an empty key.
        let unsigned = text.rsplit_once("signature=").unwrap().0;
        assert_eq!(read(unsigned.as_bytes(), TEST_KEY), Err(Refused::NotSigned));
        let half = &text[..text.len() - 40];
        assert_eq!(read(half.as_bytes(), TEST_KEY), Err(Refused::NotSigned));
        assert_eq!(read(MADE, ""), Err(Refused::NotSigned));
        assert_eq!(read(b"", TEST_KEY), Err(Refused::NotSigned));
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
        ] {
            assert!(ok(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_oversized_manifest_or_file_is_refused() {
        let long = vec![b'x'; MOST_MANIFEST as usize + 1];
        assert_eq!(read(&long, TEST_KEY), Err(Refused::Shape("too long")));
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
    fn the_release_key_is_a_key() {
        assert_eq!(from_hex(RELEASE_KEY).map(|key| key.len()), Some(32));
        assert_ne!(RELEASE_KEY, TEST_KEY);
    }
}
