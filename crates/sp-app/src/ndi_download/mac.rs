//! NDI's runtime for a Mac, taken out of NDI's own package without installing it.
//!
//! NDI publishes its Mac runtime as an installer package (`libNDI_for_Mac.pkg`, 4.8 MB in
//! November 2026), signed with NDI's Developer ID and notarized by Apple. Its installer would
//! put `libndi.dylib` in `/usr/local/lib`, which needs an administrator. SoftPresenter doesn't
//! run it: once the package's signature is checked, macOS's own `pkgutil --expand-full` lays
//! its contents out in a scratch folder (no installer runs, no administrator is asked), and
//! the one `libndi.dylib` in it, itself signed by the same team and built for this processor,
//! is copied into the app's own folder with the notices beside it.
//!
//! What is trusted, in order: the fixed HTTPS address on NDI's server; the package's signature
//! (a Developer ID Installer certificate of NDI's team, as `pkgutil --check-signature` reads
//! it, which also checks the package is whole); then the library's own signature
//! (`codesign --verify --strict`, and its team). Nothing from the package is run, nothing is
//! written under a name the package gives, and links in it are never followed.
//!
//! The package as NDI ships it holds the library and `libndi_licenses.txt` only: NDI's licence
//! text is not in it, so [`Contents::licence`] is empty until it is decided where a Mac reads
//! the licence from.
//!
//! **macOS before 13** can't load NDI 6's library (it is built for macOS 13), and NDI's short
//! link for NDI 5's runtime package now leads to NDI 6's. NDI 5's runtime package is still on
//! NDI's server inside NDI 5's SDK for Mac ([`SDK5_ADDRESS`], 419 MB), which no longer changes:
//! the download must be that very file, to the byte and by its SHA-256, before anything reads
//! it. Then [`package_from_sdk5`] takes the one runtime package out of it (`pkgutil --expand`
//! lays the SDK out flat, `tar` takes the one file from its payload), the SDK is deleted, and
//! the package is checked and laid out as NDI 6's is.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::sdk::{Problem, write_whole};

/// NDI's fixed address for its Mac runtime (where `ndi.link/NDIRedistV6Apple` leads).
pub const ADDRESS: &str = "https://downloads.ndi.tv/SDK/NDI_SDK_Mac/libNDI_for_Mac.pkg";
/// The team NDI signs its Mac software with ("NewTek, Inc."), read from NDI's package and its
/// library on 27 November 2026.
pub const TEAM: &str = "W8U66ET244";
/// The name the runtime has in the package, and is kept under.
pub const RUNTIME_FILE: &str = "libndi.dylib";
pub const NOTICES_FILE: &str = "libndi_licenses.txt";
/// The largest package read. NDI's was 4,794,396 bytes in November 2026.
pub const LARGEST_DOWNLOAD: u64 = 256 * 1024 * 1024;
/// NDI 5's SDK for Mac on NDI's server: the one place NDI still offers NDI 5's runtime package.
pub const SDK5_ADDRESS: &str = "https://downloads.ndi.tv/SDK/NDI_SDK_Mac/Install_NDI_SDK_v5_Apple.pkg";
/// Its size to the byte and its SHA-256, read on 16 December 2026 (NDI 5.6.1, published by NDI
/// in February 2024). Nothing else is laid out.
pub const SDK5_SIZE: u64 = 418_995_391;
pub const SDK5_SHA256: &str = "cf252cad19e4e0477f3a7a1ad23282218559d9e9dc6734f18d50b998b9b15ba8";
/// The NDI in it. (Its runtime package says only version 0.)
pub const SDK5_VERSION: &str = "5.6.1";
/// The first macOS that NDI 6's library loads on.
pub const NDI6_MACOS: u32 = 13;
/// The SDK's one component's payload, once laid out flat, and the runtime package in it.
const SDK5_PAYLOAD: &str = "NDI_SDK_Component.pkg/Payload";
const SDK5_PACKAGE: &str = "./NDI SDK for Apple/redist/libNDI_for_Mac.pkg";
const SMALLEST_RUNTIME: u64 = 64 * 1024;
const LARGEST_RUNTIME: u64 = 512 * 1024 * 1024;
const LARGEST_NOTICES: u64 = 4 * 1024 * 1024;
/// How deep, and through how many entries, the expanded package is looked through.
const DEEPEST: usize = 6;
const MOST_ENTRIES: usize = 5000;
/// How long one of macOS's tools may take.
const TOOL_TIME: Duration = Duration::from_secs(120);

/// macOS's own tools, by their full paths (a test gives stand-ins).
pub struct Tools {
    pub pkgutil: PathBuf,
    pub codesign: PathBuf,
    pub tar: PathBuf,
}

impl Tools {
    pub fn system() -> Tools {
        Tools {
            pkgutil: PathBuf::from("/usr/sbin/pkgutil"),
            codesign: PathBuf::from("/usr/bin/codesign"),
            tar: PathBuf::from("/usr/bin/tar"),
        }
    }
}

/// True for a macOS whose first number is `major` that can't load NDI 6, and takes NDI 5 from
/// NDI 5's SDK. An unknown version counts as a newer one.
pub fn needs_ndi5(major: Option<u32>) -> bool {
    major.is_some_and(|major| major < NDI6_MACOS)
}

/// macOS' first number (11, 12, 26…), read from the file macOS keeps its version in: no program
/// is run, as the app starts. None where it can't be read.
pub fn macos_major() -> Option<u32> {
    let text = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
    major_in_version_file(&text)
}

/// The first number of `ProductVersion` in macOS' version file.
fn major_in_version_file(text: &str) -> Option<u32> {
    let after = text.split_once("<key>ProductVersion</key>")?.1;
    let value = after.split_once("<string>")?.1.split_once("</string>")?.0;
    value.trim().split('.').next()?.parse().ok()
}

/// What the package holds that SoftPresenter takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contents {
    /// NDI's licence, where the package has it (NDI's doesn't).
    pub licence: Option<String>,
    notices: Option<String>,
    /// Where the runtime lies in the scratch folder, with its size and SHA-256 as read.
    runtime: PathBuf,
    runtime_size: u64,
    runtime_sha256: [u8; 32],
    pub version: String,
}

/// Runs one of macOS's tools with the words given and nothing of this program's environment,
/// and gives what it printed (both streams, at most 64 KB) and whether it ended well.
fn run(
    tool: &Path,
    words: &[&std::ffi::OsStr],
    scratch: &Path,
    cancel: &AtomicBool,
) -> Result<(bool, String), Problem> {
    let said = scratch.join(".tool-said");
    let out = std::fs::File::create(&said).map_err(Problem::disk)?;
    let err = out.try_clone().map_err(Problem::disk)?;
    let mut child = Command::new(tool)
        .args(words)
        .env_clear()
        .current_dir(scratch)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| Problem::Layout(format!("{} could not be run: {e}", tool.display())))?;
    let began = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if cancel.load(Ordering::Relaxed) || began.elapsed() > TOOL_TIME => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&said);
                return Err(if cancel.load(Ordering::Relaxed) {
                    Problem::Cancelled
                } else {
                    Problem::Layout(format!("{} took too long", tool.display()))
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(Problem::Layout(e.to_string())),
        }
    };
    let mut text = Vec::new();
    let _ = std::fs::File::open(&said).map(|file| file.take(64 * 1024).read_to_end(&mut text));
    let _ = std::fs::remove_file(&said);
    Ok((status.success(), String::from_utf8_lossy(&text).into_owned()))
}

/// True when what `pkgutil --check-signature` printed says the package is signed with a
/// Developer ID Installer certificate of `team`, issued by Apple.
pub fn package_signed_by(said: &str, team: &str) -> bool {
    let apple = said.lines().any(|line| {
        line.trim().starts_with("Status:") && line.contains("signed by a developer certificate issued by Apple")
    });
    let ending = format!("({team})");
    let first = said.lines().map(str::trim).find(|line| line.starts_with("1. "));
    apple && first.is_some_and(|line| line.starts_with("1. Developer ID Installer: ") && line.ends_with(&ending))
}

/// The version a package's `PackageInfo` gives: its first two to four numbers
/// ("6.4.0.2.261117", whose last is a date, is 6.4.0.2; a fourth that is 0 is left off).
pub fn package_version(info: &str) -> Option<String> {
    let rest = info.split_once("<pkg-info")?.1;
    let rest = rest.split_once(" version=\"")?.1;
    let whole = rest.split_once('"')?.0;
    let mut parts: Vec<&str> = whole.split('.').take(4).collect();
    let numbers =
        parts.iter().all(|part| !part.is_empty() && part.len() <= 5 && part.bytes().all(|b| b.is_ascii_digit()));
    if !numbers || parts.len() < 2 {
        return None;
    }
    if parts.len() == 4 && parts[3] == "0" {
        parts.pop();
    }
    Some(parts.join("."))
}

/// True when the bytes start a Mach-O shared library for `processor`: one for several
/// processors that has it, or one for it alone.
pub fn library_for(head: &[u8], processor: &str) -> bool {
    let wanted: u32 = match processor {
        "x86_64" => 0x0100_0007,
        "aarch64" => 0x0100_000c,
        _ => return false,
    };
    let be = |at: usize| head.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let le = |at: usize| head.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    match be(0) {
        // Several processors: a count, then each one's kind in an entry of 20 bytes.
        Some(0xcafe_babe) => {
            let count = be(4).unwrap_or(0).min(8) as usize;
            (0..count).any(|n| be(8 + 20 * n) == Some(wanted))
        }
        // One 64-bit processor (little-endian): its kind, and file type 6, a shared library.
        Some(0xcffa_edfe) => le(4) == Some(wanted) && le(12) == Some(6),
        _ => false,
    }
}

/// What a library's code signature must be for macOS to call it NDI's: a certificate chain
/// that ends at Apple, through Apple's Developer ID authority, with a Developer ID Application
/// certificate of NDI's team. This is asked of the certificates themselves. (The team a
/// signature merely *says* it has, which `codesign -dv` prints, proves nothing: a signature
/// made with no certificate at all can say any team.)
pub const REQUIREMENT: &str = "=anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"W8U66ET244\"";

/// Whether macOS finds `library`'s code signature whole and meeting [`REQUIREMENT`]
/// (`codesign --verify --strict -R …`): asked when the library is installed, and again each
/// time before it is loaded.
pub fn signed_by_ndi(codesign: &Path, library: &Path) -> Result<(), String> {
    let asked = Command::new(codesign)
        .args(["--verify", "--strict", "-R", REQUIREMENT])
        .arg(library)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("codesign could not be run: {e}"))?;
    if asked.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&asked.stderr);
    let why = said.lines().last().unwrap_or("").rsplit(": ").next().unwrap_or("").trim();
    Err(format!("its code signature is not NDI's, or not whole ({})", why.chars().take(120).collect::<String>()))
}

/// The plain files named `name` under `folder`, never following a link, looking no deeper than
/// [`DEEPEST`] and at no more than [`MOST_ENTRIES`] entries.
fn files_named(folder: &Path, name: &str) -> Result<Vec<PathBuf>, Problem> {
    let mut found = Vec::new();
    let mut seen = 0usize;
    let mut waiting = vec![(folder.to_path_buf(), 0usize)];
    while let Some((at, depth)) = waiting.pop() {
        for entry in std::fs::read_dir(&at).map_err(|e| Problem::Layout(e.to_string()))?.flatten() {
            seen += 1;
            if seen > MOST_ENTRIES {
                return Err(Problem::Layout("the package holds far more than NDI's does".to_owned()));
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() && depth < DEEPEST {
                waiting.push((entry.path(), depth + 1));
            } else if kind.is_file() && entry.file_name() == name {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// A file's size and SHA-256, read through once.
fn measure(file: &Path) -> Result<(u64, [u8; 32]), Problem> {
    let mut hasher = Sha256::new();
    let mut reader = std::fs::File::open(file).map_err(|e| Problem::Damaged(e.to_string()))?;
    let size = std::io::copy(&mut reader, &mut hasher).map_err(|e| Problem::Damaged(e.to_string()))?;
    Ok((size, hasher.finalize().into()))
}

/// Takes NDI's runtime package out of NDI 5's SDK (`sdk`, as downloaded) into `scratch` (a new,
/// empty folder of the app's own) and gives its path. Installs nothing. The SDK must be the
/// very file NDI published, `pin` (its size and SHA-256 as hexadecimal: [`SDK5_SIZE`],
/// [`SDK5_SHA256`]), before any tool reads it. macOS's `pkgutil --expand` then lays the SDK out
/// flat (its parts, not what they hold), `tar` takes the one package out of its payload, and
/// the laid-out SDK is deleted at once: nothing else in the SDK is ever written.
pub fn package_from_sdk5(
    tools: &Tools,
    sdk: &Path,
    scratch: &Path,
    pin: (u64, &str),
    cancel: &AtomicBool,
) -> Result<PathBuf, Problem> {
    let (size, sha256) = measure(sdk)?;
    let sha256: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
    if (size, sha256.as_str()) != pin {
        return Err(Problem::Damaged(format!("not NDI 5's SDK as NDI published it ({size} bytes)")));
    }
    let word = std::ffi::OsStr::new;
    let flat = scratch.join("sdk");
    let laid = run(&tools.pkgutil, &[word("--expand"), sdk.as_os_str(), flat.as_os_str()], scratch, cancel);
    let taken = scratch.join("taken");
    let took = laid.and_then(|(well, said)| {
        if !well {
            return Err(Problem::Layout(format!(
                "NDI's SDK couldn't be laid out: {}",
                said.lines().next().unwrap_or("")
            )));
        }
        std::fs::create_dir_all(&taken).map_err(Problem::disk)?;
        let payload = flat.join(SDK5_PAYLOAD);
        let words = [word("-xf"), payload.as_os_str(), word("-C"), taken.as_os_str(), word(SDK5_PACKAGE)];
        run(&tools.tar, &words, scratch, cancel)
    });
    let _ = std::fs::remove_dir_all(&flat);
    let (well, said) = took?;
    let package = taken.join(SDK5_PACKAGE);
    // A file of its own, never a link.
    if !well || !std::fs::symlink_metadata(&package).is_ok_and(|about| about.is_file()) {
        return Err(Problem::Layout(format!(
            "NDI's runtime package wasn't in NDI's SDK: {}",
            said.lines().next().unwrap_or("")
        )));
    }
    Ok(package)
}

/// Checks NDI's package and lays it out in `scratch` (a new, empty folder of the app's own),
/// and finds the runtime for `processor` in it. Installs nothing.
pub fn read(
    tools: &Tools,
    package: &Path,
    scratch: &Path,
    processor: &str,
    cancel: &AtomicBool,
) -> Result<Contents, Problem> {
    let word = std::ffi::OsStr::new;
    let (well, said) = run(&tools.pkgutil, &[word("--check-signature"), package.as_os_str()], scratch, cancel)?;
    if !well || !package_signed_by(&said, TEAM) {
        let first = said.lines().nth(1).unwrap_or("").trim().to_owned();
        return Err(Problem::Unsigned(format!("the package: {first}")));
    }
    let expanded = scratch.join("expanded");
    let (well, said) =
        run(&tools.pkgutil, &[word("--expand-full"), package.as_os_str(), expanded.as_os_str()], scratch, cancel)?;
    if !well {
        return Err(Problem::Layout(format!(
            "the package couldn't be laid out: {}",
            said.lines().next().unwrap_or("")
        )));
    }
    let runtimes = files_named(&expanded, RUNTIME_FILE)?;
    let [runtime] = runtimes.as_slice() else {
        return Err(Problem::Layout(format!("{} files named {RUNTIME_FILE}", runtimes.len())));
    };
    let mut head = [0u8; 256];
    let read = std::fs::File::open(runtime)
        .and_then(|mut file| file.read(&mut head))
        .map_err(|e| Problem::Damaged(e.to_string()))?;
    if !library_for(&head[..read], processor) {
        return Err(Problem::NoRuntime(processor.to_owned()));
    }
    signed_by_ndi(&tools.codesign, runtime).map_err(|why| Problem::Unsigned(format!("the library: {why}")))?;
    let (runtime_size, runtime_sha256) = measure(runtime)?;
    if !(SMALLEST_RUNTIME..=LARGEST_RUNTIME).contains(&runtime_size) {
        return Err(Problem::Layout(format!("{RUNTIME_FILE} is {runtime_size} bytes")));
    }
    let notices = runtime
        .parent()
        .map(|beside| beside.join(NOTICES_FILE))
        .filter(|file| {
            std::fs::symlink_metadata(file).is_ok_and(|about| about.is_file() && about.len() <= LARGEST_NOTICES)
        })
        .and_then(|file| std::fs::read(file).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let version = runtime
        .parent()
        .and_then(Path::parent)
        .map(|component| component.join("PackageInfo"))
        .filter(|file| std::fs::symlink_metadata(file).is_ok_and(|about| about.is_file() && about.len() < 64 * 1024))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|info| package_version(&info))
        .unwrap_or_default();
    Ok(Contents { licence: None, notices, runtime: runtime.clone(), runtime_size, runtime_sha256, version })
}

/// Copies what [`read`] found into `into`: the notices, then the runtime as [`RUNTIME_FILE`],
/// last and in one step, and only if it is still the file that was checked. Only ever writes
/// those names, in `into`.
pub fn install(contents: &Contents, into: &Path) -> Result<(), Problem> {
    std::fs::create_dir_all(into).map_err(Problem::disk)?;
    let part = into.join(format!(".{RUNTIME_FILE}.part"));
    let _ = std::fs::remove_file(&part);
    let copied = (|| {
        let mut from = std::fs::File::open(&contents.runtime).map_err(|e| Problem::Damaged(e.to_string()))?;
        // A new file (never written through something already at that name).
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(Problem::disk)?;
        let mut hasher = Sha256::new();
        let (mut size, mut buffer) = (0u64, vec![0u8; 256 * 1024]);
        loop {
            let read = from.read(&mut buffer).map_err(|e| Problem::Damaged(e.to_string()))?;
            if read == 0 {
                break;
            }
            size += read as u64;
            if size > contents.runtime_size {
                break;
            }
            hasher.update(&buffer[..read]);
            to.write_all(&buffer[..read]).map_err(Problem::disk)?;
        }
        let same: [u8; 32] = hasher.finalize().into();
        if size != contents.runtime_size || same != contents.runtime_sha256 {
            return Err(Problem::Damaged("the library changed after it was checked".to_owned()));
        }
        to.sync_all().map_err(Problem::disk)?;
        if let Some(notices) = &contents.notices {
            write_whole(into, NOTICES_FILE, notices.as_bytes())?;
        }
        std::fs::rename(&part, into.join(RUNTIME_FILE)).map_err(Problem::disk)
    })();
    if copied.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `pkgutil --check-signature` printed for NDI's package on 27 November 2026 (the
    /// fingerprints left out).
    const NDIS_SIGNATURE: &str = "Package \"libNDI_for_Mac.pkg\":\n   Status: signed by a developer certificate issued by Apple for distribution\n   Notarization: trusted by the Apple notary service\n   Signed with a trusted timestamp on: 2026-11-17 20:15:34 +0000\n   Certificate Chain:\n    1. Developer ID Installer: NewTek, Inc. (W8U66ET244)\n       Expires: 2028-01-04 21:27:55 +0000\n    2. Developer ID Certification Authority\n    3. Apple Root CA\n";

    #[test]
    fn only_a_package_signed_by_ndis_team_counts() {
        assert!(package_signed_by(NDIS_SIGNATURE, TEAM));
        let other = NDIS_SIGNATURE.replace("W8U66ET244", "ABCDE12345");
        assert!(!package_signed_by(&other, TEAM));
        // The team named further down the chain, or in the package's name, proves nothing.
        let named = other
            .replace("libNDI_for_Mac.pkg", "(W8U66ET244)")
            .replace("2. Developer ID Certification Authority", "2. Developer ID Installer: NewTek, Inc. (W8U66ET244)");
        assert!(!package_signed_by(&named, TEAM));
        assert!(!package_signed_by("Package \"x.pkg\":\n   Status: no signature\n", TEAM));
        let untrusted = NDIS_SIGNATURE.replace("issued by Apple for distribution", "that is not trusted");
        assert!(!package_signed_by(&untrusted, TEAM));
        // An application's certificate is not an installer's.
        assert!(!package_signed_by(
            &NDIS_SIGNATURE.replace("Developer ID Installer", "Developer ID Application"),
            TEAM
        ));
    }

    #[test]
    fn the_packages_version_is_read_and_the_librarys_signature_is_asked_of_its_certificates() {
        // The requirement names Apple's root, the Developer ID authority, a Developer ID
        // Application certificate and NDI's team: never the team a signature only says.
        for part in [
            "anchor apple generic",
            "certificate 1[field.1.2.840.113635.100.6.2.6] exists",
            "certificate leaf[field.1.2.840.113635.100.6.1.13] exists",
            "certificate leaf[subject.OU] = \"W8U66ET244\"",
        ] {
            assert!(REQUIREMENT.contains(part), "{part}");
        }
        let info = "<?xml version=\"1.0\"?>\n<pkg-info overwrite-permissions=\"true\" identifier=\"com.newtek.libndi\" version=\"6.4.0.2.261117\" format-version=\"2\">";
        assert_eq!(package_version(info).as_deref(), Some("6.4.0.2"));
        assert_eq!(package_version(&info.replace("6.4.0.2.261117", "6.3.2.0")).as_deref(), Some("6.3.2"));
        assert_eq!(package_version(&info.replace("6.4.0.2.261117", "six")), None);
        assert_eq!(package_version("<installer-gui-script/>"), None);
    }

    /// A made-up library for two processors (x86_64 and arm64), `size` bytes long.
    fn library(size: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; size];
        bytes[..4].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
        bytes[4..8].copy_from_slice(&2u32.to_be_bytes());
        bytes[8..12].copy_from_slice(&0x0100_0007_u32.to_be_bytes());
        bytes[28..32].copy_from_slice(&0x0100_000c_u32.to_be_bytes());
        for (at, byte) in bytes.iter_mut().enumerate().skip(64) {
            *byte = (at % 249) as u8;
        }
        bytes
    }

    #[test]
    fn a_library_must_be_for_this_processor() {
        let both = library(4096);
        assert!(library_for(&both, "x86_64") && library_for(&both, "aarch64"));
        assert!(!library_for(&both, "riscv64"));
        let mut one = vec![0u8; 64];
        one[..4].copy_from_slice(&[0xcf, 0xfa, 0xed, 0xfe]);
        one[4..8].copy_from_slice(&0x0100_000c_u32.to_le_bytes());
        one[12..16].copy_from_slice(&6u32.to_le_bytes());
        assert!(library_for(&one, "aarch64") && !library_for(&one, "x86_64"));
        // A program, not a shared library; and something that isn't Mach-O at all.
        one[12..16].copy_from_slice(&2u32.to_le_bytes());
        assert!(!library_for(&one, "aarch64"));
        assert!(!library_for(b"\x7fELF and more", "x86_64") && !library_for(&[], "x86_64"));
    }

    /// Stand-ins for macOS's two tools, as shell scripts: `pkgutil` prints `signature` for
    /// `--check-signature` and copies `payload` to where `--expand-full` is told; `codesign`
    /// says `team`.
    #[cfg(unix)]
    fn stand_ins(folder: &Path, signature: &str, payload: &Path, team: &str) -> Tools {
        use std::os::unix::fs::PermissionsExt;
        let script = |name: &str, body: String| {
            let path = folder.join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        std::fs::write(folder.join("signature.txt"), signature).unwrap();
        let pkgutil = script(
            "pkgutil",
            format!(
                "#!/bin/sh\nif [ \"$1\" = --check-signature ]; then /bin/cat '{}'; exit 0; fi\nif [ \"$1\" = --expand-full ]; then /bin/cp -R '{}' \"$3\"; exit $?; fi\nexit 1\n",
                folder.join("signature.txt").display(),
                payload.display()
            ),
        );
        // It passes a library only when asked with the requirement, and only for NDI's team.
        let codesign = script(
            "codesign",
            format!(
                "#!/bin/sh\ncase \"$*\" in *'-R =anchor apple generic'*W8U66ET244*) [ '{team}' = W8U66ET244 ] && exit 0;; esac\necho 'test-requirement: code failed to satisfy specified code requirement(s)' >&2\nexit 3\n"
            ),
        );
        // NDI 5's SDK: `pkgutil --expand` lays out a payload, and `tar` takes the package from it.
        let tar = script("tar", "#!/bin/sh\nexit 1\n".to_owned());
        Tools { pkgutil, codesign, tar }
    }

    /// Stand-ins for NDI 5's SDK: `pkgutil --expand` lays out its one component's payload (and
    /// notes that it ran), and `tar` takes `package` out of that payload to where it is told,
    /// only when asked for the runtime package by its place in NDI's SDK.
    #[cfg(unix)]
    fn sdk5_stand_ins(folder: &Path, package: &Path) -> Tools {
        use std::os::unix::fs::PermissionsExt;
        let script = |name: &str, body: String| {
            let path = folder.join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let ran = folder.join("pkgutil-ran");
        let pkgutil = script(
            "pkgutil",
            format!(
                "#!/bin/sh\n/usr/bin/touch '{}'\n[ \"$1\" = --expand ] || exit 1\n/bin/mkdir -p \"$3/NDI_SDK_Component.pkg\" && echo payload > \"$3/{SDK5_PAYLOAD}\"\n",
                ran.display()
            ),
        );
        let tar = script(
            "tar",
            format!(
                "#!/bin/sh\n[ \"$1\" = -xf ] && [ -f \"$2\" ] && [ \"$3\" = -C ] && [ \"$5\" = '{SDK5_PACKAGE}' ] || exit 1\n/bin/mkdir -p \"$4/$(/usr/bin/dirname \"$5\")\" && /bin/cp '{}' \"$4/$5\"\n",
                package.display()
            ),
        );
        Tools { pkgutil, codesign: PathBuf::from("/usr/bin/false"), tar }
    }

    #[test]
    fn only_a_mac_before_13_takes_ndi_5() {
        assert!(needs_ndi5(Some(11)) && needs_ndi5(Some(12)));
        assert!(!needs_ndi5(Some(13)) && !needs_ndi5(Some(26)) && !needs_ndi5(None));
        // As macOS 11.6 keeps it (read on the Mac mini of 2014), and as macOS 27 does.
        let file = "<dict>\n\t<key>ProductUserVisibleVersion</key>\n\t<string>11.6</string>\n\t<key>ProductVersion</key>\n\t<string>11.6</string>\n\t<key>iOSSupportVersion</key>\n\t<string>14.7</string>\n</dict>";
        assert_eq!(major_in_version_file(file), Some(11));
        assert_eq!(major_in_version_file(&file.replace("11.6", "27.0.1")), Some(27));
        assert_eq!(major_in_version_file("<key>ProductName</key><string>macOS</string>"), None);
        assert_eq!(major_in_version_file("<key>ProductVersion</key><string>macOS</string>"), None);
        assert!(SDK5_ADDRESS.starts_with("https://downloads.ndi.tv/"));
        assert_eq!(SDK5_SHA256.len(), 64);
    }

    #[cfg(unix)]
    #[test]
    fn ndi_5s_runtime_package_is_taken_only_from_the_sdk_ndi_published() {
        let here = folder("sdk5");
        let package = here.join("made-up runtime package");
        std::fs::write(&package, b"a stand-in for NDI's runtime package").unwrap();
        let tools = sdk5_stand_ins(&here, &package);
        let sdk = here.join("Install_NDI_SDK_v5_Apple.pkg");
        std::fs::write(&sdk, b"a stand-in for NDI 5's SDK").unwrap();
        let (size, sha256) = measure(&sdk).unwrap();
        let sha256: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
        let none = AtomicBool::new(false);
        // Any other file than the one pinned: refused before any tool reads it.
        let scratch = here.join("scratch");
        let problem = package_from_sdk5(&tools, &sdk, &scratch, (SDK5_SIZE, SDK5_SHA256), &none).err().unwrap();
        assert!(matches!(problem, Problem::Damaged(_)), "{problem:?}");
        let other = "0".repeat(64);
        let problem = package_from_sdk5(&tools, &sdk, &scratch, (size, &other), &none).err().unwrap();
        assert!(matches!(problem, Problem::Damaged(_)), "{problem:?}");
        assert!(!here.join("pkgutil-ran").exists());
        // The very file: the one package is taken out, and the laid-out SDK is gone.
        let taken = package_from_sdk5(&tools, &sdk, &scratch, (size, &sha256), &none).unwrap();
        assert!(taken.starts_with(&scratch));
        assert_eq!(taken.file_name().unwrap(), "libNDI_for_Mac.pkg");
        assert_eq!(std::fs::read(&taken).unwrap(), b"a stand-in for NDI's runtime package");
        assert!(!scratch.join("sdk").exists());
        // An SDK laid out without the package: said, and nothing is given.
        let empty = folder("sdk5-empty");
        let tools = sdk5_stand_ins(&empty, &empty.join("missing"));
        let problem = package_from_sdk5(&tools, &sdk, &empty.join("scratch"), (size, &sha256), &none).err().unwrap();
        assert!(matches!(problem, Problem::Layout(_)), "{problem:?}");
        assert!(!empty.join("scratch/sdk").exists());
        for done in [here, empty] {
            let _ = std::fs::remove_dir_all(done);
        }
    }

    #[cfg(unix)]
    fn folder(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("softpresenter-ndi-mac-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("scratch")).unwrap();
        folder
    }

    /// A package laid out as NDI's is once expanded, made up for the tests.
    #[cfg(unix)]
    fn payload(folder: &Path) -> PathBuf {
        let payload = folder.join("payload");
        let component = payload.join("libNDIComponent.pkg");
        std::fs::create_dir_all(component.join("Payload")).unwrap();
        std::fs::write(payload.join("Distribution"), "<installer-gui-script/>").unwrap();
        std::fs::write(
            component.join("PackageInfo"),
            "<pkg-info identifier=\"com.newtek.libndi\" version=\"6.4.0.2.261117\" install-location=\"/usr/local/lib\">",
        )
        .unwrap();
        std::fs::write(component.join("Payload").join(RUNTIME_FILE), library(100_000)).unwrap();
        std::fs::write(component.join("Payload").join(NOTICES_FILE), "Test notices.\n").unwrap();
        payload
    }

    #[cfg(unix)]
    #[test]
    fn a_signed_package_is_laid_out_and_its_library_installed_under_fixed_names() {
        let folder = folder("whole");
        let tools = stand_ins(&folder, NDIS_SIGNATURE, &payload(&folder), TEAM);
        let package = folder.join("libNDI_for_Mac.pkg");
        std::fs::write(&package, b"a stand-in package").unwrap();
        let none = AtomicBool::new(false);
        let contents = read(&tools, &package, &folder.join("scratch"), "aarch64", &none).unwrap();
        assert_eq!(contents.version, "6.4.0.2");
        assert_eq!(contents.licence, None, "NDI's package holds no licence text");
        let into = folder.join("NDI");
        install(&contents, &into).unwrap();
        let mut names: Vec<String> =
            std::fs::read_dir(&into).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, [RUNTIME_FILE, NOTICES_FILE]);
        assert_eq!(std::fs::read(into.join(RUNTIME_FILE)).unwrap(), library(100_000));
        // Changed after it was checked, it is not installed, and what was there stays.
        std::fs::write(&contents.runtime, library(100_001)).unwrap();
        assert!(matches!(install(&contents, &into), Err(Problem::Damaged(_))));
        assert_eq!(std::fs::read(into.join(RUNTIME_FILE)).unwrap(), library(100_000));
        assert!(!into.join(format!(".{RUNTIME_FILE}.part")).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_package_or_library_not_signed_by_ndi_is_refused_before_anything_is_taken() {
        let none = AtomicBool::new(false);
        // Another team's package: refused before it is even laid out.
        let folder_a = folder("other-team");
        let other = NDIS_SIGNATURE.replace("W8U66ET244", "ABCDE12345");
        let tools = stand_ins(&folder_a, &other, &payload(&folder_a), TEAM);
        let package = folder_a.join("x.pkg");
        std::fs::write(&package, b"x").unwrap();
        let problem = read(&tools, &package, &folder_a.join("scratch"), "aarch64", &none).err().unwrap();
        assert!(matches!(problem, Problem::Unsigned(_)), "{problem:?}");
        assert!(!folder_a.join("scratch/expanded").exists());
        // NDI's package, but a library some other team signed.
        let folder_b = folder("other-library");
        let tools = stand_ins(&folder_b, NDIS_SIGNATURE, &payload(&folder_b), "ABCDE12345");
        let problem = read(&tools, &package, &folder_b.join("scratch"), "aarch64", &none).err().unwrap();
        assert!(matches!(problem, Problem::Unsigned(_)), "{problem:?}");
        // A library that is only a link to one elsewhere is never followed: none is found.
        let folder_c = folder("link");
        let laid = payload(&folder_c);
        let inside = laid.join("libNDIComponent.pkg/Payload").join(RUNTIME_FILE);
        std::fs::rename(&inside, folder_c.join("elsewhere.dylib")).unwrap();
        std::os::unix::fs::symlink(folder_c.join("elsewhere.dylib"), &inside).unwrap();
        let tools = stand_ins(&folder_c, NDIS_SIGNATURE, &laid, TEAM);
        let problem = read(&tools, &package, &folder_c.join("scratch"), "aarch64", &none).err().unwrap();
        assert!(matches!(problem, Problem::Layout(_)), "{problem:?}");
        // A library for another processor.
        let folder_d = folder("processor");
        let tools = stand_ins(&folder_d, NDIS_SIGNATURE, &payload(&folder_d), TEAM);
        let problem = read(&tools, &package, &folder_d.join("scratch"), "riscv64", &none).err().unwrap();
        assert_eq!(problem, Problem::NoRuntime("riscv64".to_owned()));
        for folder in [folder_a, folder_b, folder_c, folder_d] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// With macOS's own tools and NDI's own package: `SOFTPRESENTER_NDI_MAC_PACKAGE=<the
    /// package> cargo test -p sp-app ndis_real_package -- --ignored --nocapture`, on a Mac.
    /// Installs nothing outside a folder of its own in the temporary folder.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs NDI's own package, downloaded from NDI by whoever runs it"]
    fn ndis_real_package_is_checked_laid_out_and_its_library_taken() {
        let package = PathBuf::from(std::env::var_os("SOFTPRESENTER_NDI_MAC_PACKAGE").expect("the package's path"));
        let folder = crate::test_folder::folder().join(format!("softpresenter-ndi-mac-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("scratch")).unwrap();
        let none = AtomicBool::new(false);
        let contents =
            read(&Tools::system(), &package, &folder.join("scratch"), std::env::consts::ARCH, &none).unwrap();
        println!(
            "version {}; library {} bytes; notices: {}",
            contents.version,
            contents.runtime_size,
            contents.notices.is_some()
        );
        assert_eq!(contents.licence, None);
        let into = folder.join("NDI");
        install(&contents, &into).unwrap();
        let mut names: Vec<String> =
            std::fs::read_dir(&into).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        println!("installed: {names:?}");
        assert_eq!(names, [RUNTIME_FILE, NOTICES_FILE]);
        // A package that is not NDI's (this one with a byte changed) is refused.
        let mut bytes = std::fs::read(&package).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        let changed = folder.join("changed.pkg");
        std::fs::write(&changed, bytes).unwrap();
        std::fs::create_dir_all(folder.join("scratch2")).unwrap();
        let refused = read(&Tools::system(), &changed, &folder.join("scratch2"), std::env::consts::ARCH, &none);
        println!("a changed package: {refused:?}");
        assert!(refused.is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// With macOS's own codesign and an NDI library already on the Mac (only read):
    /// `SOFTPRESENTER_NDI_MAC_LIBRARY=/usr/local/lib/libndi.dylib cargo test -p sp-app
    /// ndis_real_library -- --ignored --nocapture`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs an NDI library on this Mac"]
    fn ndis_real_library_passes_the_check_made_before_each_load_and_another_does_not() {
        let library = PathBuf::from(std::env::var_os("SOFTPRESENTER_NDI_MAC_LIBRARY").expect("the library's path"));
        let codesign = Tools::system().codesign;
        assert_eq!(signed_by_ndi(&codesign, &library), Ok(()));
        // This test program is nobody's library: signed with no certificate at all.
        let other = signed_by_ndi(&codesign, &std::env::current_exe().unwrap());
        println!("another program: {other:?}");
        assert!(other.is_err());
        // NDI's library with one byte changed no longer has a whole signature.
        let changed =
            crate::test_folder::folder().join(format!("softpresenter-ndi-changed-{}.dylib", std::process::id()));
        let mut bytes = std::fs::read(&library).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xff;
        std::fs::write(&changed, bytes).unwrap();
        let refused = signed_by_ndi(&codesign, &changed);
        println!("a changed library: {refused:?}");
        let _ = std::fs::remove_file(&changed);
        assert!(refused.is_err());
    }

    /// With macOS's own codesign: a signature made with no certificate that only says it is
    /// NDI's team's must be refused. (Before the requirement was asked, what `codesign -dv`
    /// printed as the team was believed, and such a signature passed.)
    #[cfg(target_os = "macos")]
    #[test]
    fn a_signature_that_only_says_it_is_ndis_team_is_refused() {
        let codesign = Tools::system().codesign;
        let made_up =
            crate::test_folder::folder().join(format!("softpresenter-ndi-made-up-{}.dylib", std::process::id()));
        std::fs::copy(std::env::current_exe().unwrap(), &made_up).unwrap();
        let sign = |words: &[&str]| {
            Command::new(&codesign)
                .args(words)
                .arg(&made_up)
                .output()
                .map(|done| done.status.success())
                .unwrap_or(false)
        };
        // Ad hoc, saying NDI's team; where this codesign can't say a team, plain ad hoc.
        let said_team = sign(&["--force", "--sign", "-", "--team-identifier", TEAM]);
        if !said_team {
            assert!(sign(&["--force", "--sign", "-"]), "the copy could not be signed at all");
        }
        let about = Command::new(&codesign).arg("-dv").arg(&made_up).output().unwrap();
        let about = String::from_utf8_lossy(&about.stderr).into_owned();
        println!("signed saying NDI's team: {said_team}; codesign -dv says: {:?}", about.lines().last());
        let refused = signed_by_ndi(&codesign, &made_up);
        let _ = std::fs::remove_file(&made_up);
        assert!(refused.is_err(), "a made-up signature passed: {about}");
    }
}
