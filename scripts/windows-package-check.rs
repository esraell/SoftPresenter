//! Checks a Windows package folder against the rules the app's updater applies to every new
//! version before it puts one in (crates/sp-app/src/updates/install/rules.rs, compiled in from
//! there), so that no release goes out that installed copies would refuse. scripts/windows-package.sh
//! builds and runs it before it zips the package, and scripts/release-manifest.sh, with --signed,
//! on the signed package before the manifest vouches for it:
//!
//!   rustc --edition 2024 -O scripts/windows-package-check.rs -o CHECK && CHECK FOLDER VERSION [--signed]
//!
//! Whose a signature is only Windows can tell, as the updater asks it. So this lists what the
//! updater will ask of each file, and stops at any file it would refuse whatever the signing does:
//!
//! - a kind of file no version may hold, or a name Windows wouldn't keep as it is;
//! - a program or library that must carry SoftPresenter's signature, and that the signing step
//!   (scripts/windows-sign.sh, which signs each .exe and .dll that carries no signature, but
//!   FFmpeg's) won't sign: one already signed by someone else, or a program under another name;
//!   with --signed, one that carries no signature;
//! - WebView2's loader without a signature;
//! - no SoftPresenter.exe, one that doesn't say it is VERSION (its version resource, which the
//!   updater reads), or more than the updater unpacks.
//!
//! WebView2's loader and FFmpeg's two programs are checked by their SHA-256 too, by the scripts.

#[path = "../crates/sp-app/src/updates/install/rules.rs"]
mod rules;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rules::Must;

/// Every file in `folder` and the folders in it, relative to it, in a steady order.
fn files_in(root: &Path, at: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root.join(at)) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let inside = at.join(entry.file_name());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files_in(root, &inside, into),
            Ok(_) => into.push(inside),
            Err(_) => {}
        }
    }
}

/// Whether a Windows program's version resource names `version` as its ProductVersion: both as
/// UTF-16 text, the version ending in the NUL its string has (a longer version doesn't pass).
fn says_version(path: &Path, version: &str) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let has = |needle: &[u8]| bytes.windows(needle.len()).any(|window| window == needle);
    let mut value = wide(version);
    value.extend_from_slice(&[0, 0]);
    has(&wide("ProductVersion")) && has(&value)
}

/// Whether a Windows program or library carries an Authenticode signature: its certificate table
/// (the fifth of the optional header's data directories) isn't empty.
fn carries_signature(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let Some(pe) = u32_at(0x3c).map(|at| at as usize) else { return false };
    if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return false;
    }
    let optional = pe + 24;
    let directories = match u16_at(optional) {
        Some(0x10b) => optional + 96,
        Some(0x20b) => optional + 112,
        _ => return false,
    };
    u32_at(directories + 4 * 8 + 4).is_some_and(|size| size > 0)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, version, signed) = match args.as_slice() {
        [folder, version] => (folder, version, false),
        [folder, version, flag] if flag == "--signed" => (folder, version, true),
        _ => {
            eprintln!("usage: windows-package-check FOLDER VERSION [--signed]");
            return ExitCode::from(2);
        }
    };
    let folder = Path::new(folder);
    let mut files = Vec::new();
    files_in(folder, Path::new(""), &mut files);
    let (mut wrong, mut total, mut has_program) = (Vec::new(), 0u64, false);
    for file in &files {
        let path = folder.join(file);
        let shown = file.display();
        total += std::fs::symlink_metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            wrong.push(format!("{shown}: not a plain file"));
            continue;
        }
        if !file.components().all(|part| rules::kept_as_named(&part.as_os_str().to_string_lossy())) {
            wrong.push(format!("{shown}: a name Windows wouldn't keep as it is"));
            continue;
        }
        match rules::must_for(file, rules::starts_as_a_program(&path)) {
            Must::Nothing => {}
            Must::Refused => wrong.push(format!("{shown}: a kind of file the updater refuses in any version")),
            Must::Microsoft if carries_signature(&path) => println!("updater: {shown} must be signed by Microsoft"),
            Must::Microsoft => wrong.push(format!("{shown}: the updater asks Microsoft's signature of it, and it has none")),
            Must::PinnedOrOurs(_) => println!("updater: {shown} must be the app's own FFmpeg"),
            Must::Ours => {
                let kind = file.extension().map(|kind| kind.to_string_lossy().to_lowercase()).unwrap_or_default();
                let has = carries_signature(&path);
                match (signed, has) {
                    (true, true) => println!("updater: {shown} must be signed as SoftPresenter (it carries a signature)"),
                    (true, false) => wrong.push(format!(
                        "{shown}: the updater asks SoftPresenter's signature of it, and it carries none"
                    )),
                    (false, true) => wrong.push(format!(
                        "{shown}: the updater asks SoftPresenter's signature of it, and it is signed already, so the signing step leaves it"
                    )),
                    (false, false) if kind == "exe" || kind == "dll" => {
                        println!("updater: {shown} must be signed as SoftPresenter (the signing step signs it)")
                    }
                    (false, false) => wrong.push(format!(
                        "{shown}: the updater asks SoftPresenter's signature of it, and the signing step signs only .exe and .dll files"
                    )),
                }
                if rules::is_the_program(file) {
                    has_program = true;
                    if says_version(&path, version) {
                        println!("updater: {shown} says it is {version}");
                    } else {
                        wrong.push(format!("{shown} doesn't say it is version {version} (its version resource)"));
                    }
                }
            }
        }
    }
    if !has_program {
        wrong.push("no SoftPresenter.exe at the package's top".to_owned());
    }
    if total > rules::MOST_UNPACKED {
        wrong.push(format!("{total} bytes, more than the updater unpacks ({})", rules::MOST_UNPACKED));
    }
    for why in &wrong {
        eprintln!("error: installed copies would refuse this package: {why}");
    }
    if wrong.is_empty() {
        println!("updater: every file of the package passes its rules ({} files, {} MB)", files.len(), total / 1_000_000);
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
