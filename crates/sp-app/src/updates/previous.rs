//! The version before the one running, to go back to.
//!
//! The public updater keeps the download of the version it put in, with the release's signed
//! manifest ([`keep_manifest`], [`settle`]), so that when the next version goes in this one can be
//! gone back to without a network. Two are kept at the most, the running version's own and the
//! one before it; every other is deleted at the start, and neither is kept on a disk with less
//! than [`ROOM`] free. A version not kept (the first that came from an installer, say) is
//! downloaded again from its release.
//!
//! **Why the downloads, and not the old app the helper sets aside.** What it sets aside could be
//! kept as one copy, but not checked as well: only a download has a size and a SHA-256 in the
//! signed manifest. On a Mac the app's own signature would say it is SoftPresenter's, not that
//! it is the file released. On Windows only the programs and libraries are signed, the fonts and
//! other files not at all, and only the files that changed are set aside, so an unpacked folder
//! is neither whole nor vouched for. (The Linux package is the system's, and neither is kept.)
//!
//! **The checks are the updater's own, all of them, made again each time** ([`ready`]): the
//! manifest's Ed25519 signature against the keys the app trusts, the file's size and SHA-256 as
//! that manifest has them, and the system's signature and the version on what it unpacks to. Then
//! the same helper puts it in ([`start`]), and checks the SHA-256, the system's signature and the
//! version again on the very copy that goes in.
//!
//! **What is different from an update** is the one rule turned round: the version must be the one
//! asked for, exactly, older than the one running and no older than [`LOWEST`]. The updater's own
//! rule, that only a newer version ever goes in, is untouched and knows nothing of this: this
//! path is reached only from the window's Go Back, or `sp update go-back` at the computer.
//!
//! The version gone back from is noted ([`went_back_from`]): the older one offers it again,
//! saying that the person went back from it, and it goes in only when they say so.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::Ordering::Relaxed;

use serde::{Deserialize, Serialize};

use super::fetch::{self, Job, Stop};
use super::install::{self, Then};
use super::manifest::{self, Manifest};
use super::{Newest, Trouble, VERSION, Version};

/// The oldest version that can be gone back to.
pub const LOWEST: &str = "1.0.1";
/// The room a disk must have free for the programs to be kept.
const ROOM: u64 = 1024 * 1024 * 1024;
/// The folder in the updates folder they are kept in, each in a folder of its version.
const KEPT: &str = "kept";
/// What is known of the versions, in that folder.
const VERSIONS: &str = "versions.json";
/// The note of a version gone back from, in the updates folder.
const WENT_BACK: &str = "went-back.json";

/// [`VERSIONS`]: the version running, and the one it took the place of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Versions {
    this: String,
    before: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WentBack {
    from: String,
    to: String,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_json(path: &Path, value: &impl Serialize) {
    let written = serde_json::to_vec(value).map_err(std::io::Error::other).and_then(|text| {
        path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        crate::whole_file::replace_note(path, &text)
    });
    if let Err(e) = written {
        crate::applog::event("update", &format!("{} could not be written: {e}", path.display()));
    }
}

/// Whether `version` may be a folder's name here.
fn plain(version: &str) -> bool {
    version.len() <= 64
        && Version::parse(version).is_some()
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// At a start, once the version that used the library last (`last`) is known: notes which one came
/// before `this`, when that changed. After going back there is none: the one before is the newer.
pub fn note_versions(folder: &Path, this: &str, last: Option<&str>) {
    let file = folder.join(KEPT).join(VERSIONS);
    let (Some(last), Some(version)) = (last.filter(|last| *last != this && plain(last)), Version::parse(this)) else {
        return;
    };
    let before = Version::parse(last).is_some_and(|last| last < version).then(|| last.to_owned());
    write_json(&file, &Versions { this: this.to_owned(), before });
}

/// The version `this` one took the place of, if it is known.
pub fn before(folder: &Path, this: &str) -> Option<String> {
    read_json::<Versions>(&folder.join(KEPT).join(VERSIONS)).filter(|kept| kept.this == this)?.before
}

/// Whether `version` can be gone back to from `own`: older, and no older than [`LOWEST`].
pub fn may_go_back(version: &str, own: &str) -> bool {
    let (Some(version), Some(own), Some(lowest)) =
        (Version::parse(version), Version::parse(own), Version::parse(LOWEST))
    else {
        return false;
    };
    version < own && version >= lowest
}

/// Keeps a release's manifest, whose signature was just checked, for the day its version is the
/// one before.
pub fn keep_manifest(folder: &Path, version: &str, bytes: &[u8]) {
    if !plain(version) {
        return;
    }
    let to = folder.join(KEPT).join(version);
    let kept =
        std::fs::create_dir_all(&to).and_then(|()| crate::whole_file::replace_note(&to.join(manifest::NAME), bytes));
    if let Err(e) = kept {
        crate::applog::event("update", &format!("the manifest of {version} could not be kept: {e}"));
    }
}

/// At the start, before the downloads are cleared: the download of the version running, if it is
/// still there, goes to where it is kept; then only it and the one before it are left, or none on
/// a disk without `room`.
pub fn settle(folder: &Path, this: &str, room: bool) {
    let kept = folder.join(KEPT);
    if room
        && plain(this)
        && let Ok(bytes) = std::fs::read(kept.join(this).join(manifest::NAME))
        && let Ok(accepted) = manifest::read(&bytes, &trusted())
        && let Some(file) = manifest::platform().and_then(|platform| accepted.manifest.files.get(platform))
        && std::fs::symlink_metadata(folder.join(&file.name))
            .is_ok_and(|meta| meta.is_file() && meta.len() == file.size)
    {
        let _ = std::fs::rename(folder.join(&file.name), kept.join(this).join(&file.name));
    }
    let before = before(folder, this);
    let Ok(entries) = std::fs::read_dir(&kept) else { return };
    for entry in entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stays = room && (name == this || Some(&name) == before.as_ref());
        // Only what is ours to delete: a folder named for a version.
        if !stays && plain(&name) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether the disk has room for the programs to be kept.
pub fn has_room(folder: &Path) -> bool {
    crate::pack::free_space(folder).is_none_or(|free| free >= ROOM)
}

fn trusted() -> manifest::Keys {
    manifest::trusted(crate::bible_store::data_dir().as_deref())
}

/// How many bytes the programs kept take, for Settings.
pub fn kept_bytes(folder: &Path) -> u64 {
    let inside = |folder: PathBuf| std::fs::read_dir(folder).into_iter().flatten().flatten();
    inside(folder.join(KEPT))
        .flat_map(|version| inside(version.path()))
        .filter_map(|file| file.metadata().ok())
        .filter(std::fs::Metadata::is_file)
        .map(|meta| meta.len())
        .sum()
}

/// Whether `version`'s program is kept on this computer (checked only as it is used).
pub fn is_kept(folder: &Path, version: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(folder.join(KEPT).join(version)) else { return false };
    plain(version) && entries.flatten().any(|entry| entry.path().extension().is_some_and(|ext| ext == "zip"))
}

/// A version fetched or kept, and checked, to go back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub version: String,
    zip: PathBuf,
    sha256: String,
}

/// This system's file in a signed manifest, when it is `wanted`'s and `wanted` can be gone back
/// to from `own`.
fn chosen(manifest: &Manifest, wanted: &str, own: &str, platform: &str) -> Result<manifest::File, Trouble> {
    if manifest.version != wanted || !may_go_back(wanted, own) {
        return Err(Trouble::Damaged);
    }
    manifest.files.get(platform).cloned().ok_or(Trouble::Unreached)
}

/// `version`'s program, checked: the one kept here, or else its release's, downloaded. On a thread
/// of its own; `progress` is told the bytes done and in all, and `stop` ends a download.
pub fn ready(version: &str, stop: &dyn Fn() -> bool, progress: &mut dyn FnMut(u64, u64)) -> Result<Program, Stop> {
    let other = |e: std::io::Error| Stop::Trouble(Trouble::Other(crate::notices::write_problem(&e)));
    let platform =
        manifest::platform().filter(|_| fetch::on() && plain(version)).ok_or(Stop::Trouble(Trouble::Unreached))?;
    let folder = fetch::folder().ok_or(Stop::Trouble(Trouble::Unreached))?;
    let place = folder.join(KEPT).join(version);
    let said = |line: &str| crate::applog::event("update", &format!("going back to {version}: {line}"));
    if let Ok(bytes) = std::fs::read(place.join(manifest::NAME)) {
        match kept(&bytes, &trusted(), version, VERSION, platform, &place) {
            Ok(file) => {
                let zip = place.join(&file.name);
                match fetch::os_check(&zip, &folder, &file.sha256, version) {
                    Ok(()) => {
                        said("the download kept here is checked");
                        return Ok(Program { version: version.to_owned(), zip, sha256: file.sha256 });
                    }
                    Err(why) => said(&format!("the download kept here was refused: {why}")),
                }
            }
            Err(why) => said(&format!("nothing kept here can be used: {why}")),
        }
    }
    // From its release.
    let local = super::local_releases().is_some();
    let release = super::release_named(version).map_err(Stop::Trouble)?;
    let bytes = manifest_of(&release, local).map_err(Stop::Trouble)?;
    let accepted = manifest::read(&bytes, &trusted()).map_err(|why| {
        said(&format!("its manifest was refused: {why:?}"));
        Stop::Trouble(Trouble::NotSigned)
    })?;
    let file = chosen(&accepted.manifest, version, VERSION, platform).map_err(Stop::Trouble)?;
    let url = release
        .assets
        .iter()
        .find(|asset| asset.name == file.name && fetch::allowed(&asset.browser_download_url, local))
        .map(|asset| asset.browser_download_url.clone())
        .ok_or(Stop::Trouble(Trouble::Unreached))?;
    keep_manifest(&folder, version, &bytes);
    std::fs::create_dir_all(&place).map_err(other)?;
    let zip = place.join(&file.name);
    let part = place.join(format!("{}.part", file.name));
    let job = Job { version: version.to_owned(), file: file.clone(), url };
    let from = fetch::get(&job.url, local, false).map_err(Stop::Trouble)?;
    fetch::download(from, file.size, &file.sha256, &part, stop, &mut |done| progress(done, file.size))?;
    std::fs::rename(&part, &zip).map_err(other)?;
    fetch::os_check(&zip, &folder, &file.sha256, version).map_err(|why| {
        said(&format!("its download was refused: {why}"));
        let _ = std::fs::remove_file(&zip);
        Stop::Trouble(fetch::trouble_of_refusal(&why))
    })?;
    said("its download is checked");
    Ok(Program { version: version.to_owned(), zip, sha256: file.sha256 })
}

/// The file kept in `place` for `version`, when the manifest beside it is signed by a trusted key
/// and names it, and the file is the size and SHA-256 it says.
fn kept(
    bytes: &[u8],
    keys: &manifest::Keys,
    version: &str,
    own: &str,
    platform: &str,
    place: &Path,
) -> Result<manifest::File, String> {
    let accepted = manifest::read(bytes, keys).map_err(|why| format!("its manifest: {why:?}"))?;
    let file = chosen(&accepted.manifest, version, own, platform).map_err(|why| format!("{why:?}"))?;
    let zip = place.join(&file.name);
    if std::fs::metadata(&zip).map_err(|e| e.to_string())?.len() != file.size {
        return Err("it is another size".to_owned());
    }
    if install::sha256_of(&zip)? != file.sha256 {
        return Err("it isn't the file its manifest names".to_owned());
    }
    Ok(file)
}

fn manifest_of(release: &Newest, local: bool) -> Result<Vec<u8>, Trouble> {
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == manifest::NAME && fetch::allowed(&asset.browser_download_url, local))
        .ok_or(Trouble::Unreached)?;
    let mut bytes = Vec::new();
    fetch::get(&asset.browser_download_url, local, true)?
        .take(manifest::MOST_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Trouble::Unreached)?;
    Ok(bytes)
}

/// Starts the helper that puts `program` in place of this version once the app has quit, and
/// starts it. Never twice, never with an update started; the version and the file are looked at
/// once more here, and by the helper after.
pub fn start(program: &Program) -> Result<(), String> {
    if fetch::STARTED.swap(true, Relaxed) {
        return Err("another version is going in already".to_owned());
    }
    let started = (|| {
        if !may_go_back(&program.version, VERSION) {
            return Err(format!("{} can't be gone back to from {VERSION}", program.version));
        }
        if install::sha256_of(&program.zip)? != program.sha256 {
            return Err("the download changed since it was checked".to_owned());
        }
        let folder = fetch::folder().ok_or("no folder for the helper")?;
        let signed_by = if cfg!(windows) { fetch::WINDOWS_SIGNER } else { fetch::MAC_REQUIREMENT };
        let plan = install::Plan {
            zip: program.zip.clone(),
            sha256: program.sha256.clone(),
            from: VERSION.to_owned(),
            to: program.version.clone(),
            signed_by: Some(signed_by.to_owned()),
        };
        install::start_helper(&plan, &folder, Then::StartAgain)?;
        write_json(&folder.join(WENT_BACK), &WentBack { from: VERSION.to_owned(), to: program.version.clone() });
        crate::applog::event(
            "update",
            &format!("going back from {VERSION} to {} once the app has quit", program.version),
        );
        Ok(())
    })();
    if started.is_err() {
        fetch::STARTED.store(false, Relaxed);
    }
    started
}

/// Going back couldn't be started: said at the next start as an update that didn't go in is.
pub fn note_not_started(version: &str, why: &str) {
    if let Some(folder) = fetch::folder() {
        let went = serde_json::json!({ "from": VERSION, "to": version, "ok": false, "why": why });
        write_json(&install::result_file(&folder), &went);
    }
}

/// Whether the person went back from `version` to the one running, which then offers it again
/// saying so.
pub fn went_back_from(version: &str) -> bool {
    static WENT: OnceLock<Option<String>> = OnceLock::new();
    WENT.get_or_init(|| went_back(&fetch::folder()?, VERSION)).as_deref() == Some(version)
}

/// The version gone back from to `this` one, as it was noted.
fn went_back(folder: &Path, this: &str) -> Option<String> {
    read_json::<WentBack>(&folder.join(WENT_BACK)).filter(|went| went.to == this).map(|went| went.from)
}

#[cfg(test)]
#[path = "previous_tests.rs"]
mod tests;
