//! The public updater: a copy from GitHub's releases that finds a newer version fetches it
//! itself, checks it, and puts it in when the operator says so, at quit or with Update and
//! Restart, never while anything is on the screens.
//!
//! The chain, each step only once the one before it passed:
//!
//! 1. **The check** ([`super::ask_github`]) finds the newest release, and with it the release's
//!    files. A release whose files have no manifest is offered as its download page, as before.
//! 2. **Can this copy replace itself?** ([`itself`], asked once): a Mac app in a folder it can
//!    write to, a Windows program in a folder it can write to. Any other copy is told why not and
//!    offered the download page ([`install::Cant`]).
//! 3. **The manifest** ([`begin`]): downloaded (at most [`manifest::MOST_MANIFEST`]), its
//!    signature checked against the keys the app trusts ([`manifest::trusted`]: the release key,
//!    or one the backup key named in its place, and the backup key),
//!    and only then read.
//! 4. **The version** ([`choose`]): the manifest's must be the release's, and newer than the one
//!    running (never the same, never older), and it must list a file for this system, which the
//!    release must have, at GitHub's own download address. From here on the version is the
//!    manifest's, which is signed, never the release's tag.
//! 5. **The download** ([`download`]): at most the manifest's size (itself at most
//!    [`manifest::MOST_DOWNLOAD`]), exactly that size, and its SHA-256 the manifest's.
//! 6. **The system's signature and the version** ([`os_check`]), on what the download unpacks
//!    to: on a Mac `codesign --verify --deep --strict` against [`MAC_REQUIREMENT`] (Developer ID,
//!    team Y6KYLALRVK, notarized by Apple), and its Info.plist must say the manifest's version;
//!    on Windows every program and library through WinVerifyTrust with revocation checked
//!    ([`install::check_windows_files`]: SoftPresenter's own signature, pinned to its signing
//!    identity, on SoftPresenter.exe and any other program, Microsoft's on WebView2's loader,
//!    the app's own FFmpeg or SoftPresenter's signature on FFmpeg's two, nothing else Windows
//!    runs), and SoftPresenter.exe must say the manifest's version. Only then is it ready.
//! 7. **The yes** ([`agree`]): it goes in only once the operator has said so, at quit, or now
//!    with Update and Restart when nothing is on the screens ([`start_install`]). A run that ends
//!    without its Quit (the system ends it at a log-off or a shut-down, where nothing is put in: the
//!    helper could be ended half way) leaves the yes in the updates folder ([`YES`]). The next run
//!    looks for the version soon after its start, every step above made again, and it goes in at
//!    that run's Quit without being asked about twice.
//! 8. **The install** ([`install::start_helper`]): the version is checked newer once more, the
//!    file's SHA-256 once more, and the helper, after the app has quit, checks the SHA-256 again
//!    and the system's signature and the version again on the unpacked copy before it swaps it
//!    in.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::install::{self, Cant, Place, Refusal, Then};
use super::manifest::{self, Manifest};
use super::{Fetch, Newest, Trouble, VERSION, Version};

/// What the system's signature on a new Mac version must say: Apple's Developer ID, issued to
/// the team Y6KYLALRVK, on the app SoftPresenter, and notarized by Apple (`codesign -R`; the
/// ticket stapled to the app, which a shared build always has, or one macOS has already seen).
/// An app signed any other way, or not at all, or not notarized, is refused.
pub const MAC_REQUIREMENT: &str = "identifier \"com.softpresenter.app\" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"Y6KYLALRVK\" and notarized";

/// Whom a new Windows version's programs must be signed by: SoftPresenter's own signature
/// ([`install::OURS`], whose other pins the updater checks too).
pub const WINDOWS_SIGNER: &str = install::OURS.name;

/// Where a release's files are downloaded from (GitHub sends each on to its own storage).
const DOWNLOADS: &str = "https://github.com/esraell/SoftPresenter/releases/download/";

// ---------------------------------------------------------------------------------------------
// Whether this copy fetches its own versions

/// Whether the copy running can replace itself, and if not why not: asked once. A copy on a
/// system it never replaces itself on (Linux) can't, whatever folder it is in.
pub fn itself() -> Result<&'static Place, Cant> {
    static ITSELF: OnceLock<Result<Place, Cant>> = OnceLock::new();
    ITSELF
        .get_or_init(|| match install::where_it_runs() {
            Ok(_) if manifest::platform().is_none() => Err(Cant::SourceBuild),
            other => other,
        })
        .as_ref()
        .map_err(|cant| *cant)
}

/// Whether this build's own updater is the public one: a build from the public source (a
/// development build's updater answers through its hook instead), on a system it can replace
/// itself on, from a place it can.
pub fn on() -> bool {
    super::DEV_VERSION.is_none() && !super::updater_set() && manifest::platform().is_some() && itself().is_ok()
}

/// The folder downloads and the helper's files are kept in: a test copy's data folder, else the
/// user's caches (never the library's folder, which may be synced to the cloud).
pub fn folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let base = if let Some(data) = var("SOFTPRESENTER_DATA") {
        data
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Caches/SoftPresenter")
    } else if let Some(local) = var("LOCALAPPDATA").filter(|_| cfg!(windows)) {
        local.join("SoftPresenter")
    } else {
        crate::bible_store::data_dir()?
    };
    Some(base.join("updates"))
}

// ---------------------------------------------------------------------------------------------
// The version chosen

/// A version to fetch: what the manifest says of this system's file, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub version: String,
    pub file: manifest::File,
    pub url: String,
}

/// Whether a file may be downloaded from `url`: GitHub's download address for this repository,
/// or a server on this computer when the test's list of releases is one (`local`).
fn allowed(url: &str, local: bool) -> bool {
    let plain = url.chars().all(|c| c.is_ascii_graphic()) && !url.contains("/../") && !url.contains('\\');
    plain && (url.starts_with(DOWNLOADS) || (local && super::on_this_computer(url)))
}

/// What a signed manifest gives this system, for the release `newest` and a build of version
/// `own`: the version to fetch; `None` when it lists nothing for this system, or the release has
/// no such file (the release's page is offered instead); refused when the manifest is another
/// release's, or its version isn't newer than `own`.
pub fn choose(
    newest: &Newest,
    manifest: &Manifest,
    own: &str,
    platform: &str,
    local: bool,
) -> Result<Option<Job>, Trouble> {
    let (Some(listed), Some(release)) = (Version::parse(&manifest.version), Version::parse(&newest.version)) else {
        return Err(Trouble::NotNewer);
    };
    if listed != release {
        // A manifest copied from another release onto this one.
        return Err(Trouble::NotNewer);
    }
    if Version::parse(own).is_none_or(|own| listed <= own) {
        return Err(Trouble::NotNewer);
    }
    let Some(file) = manifest.files.get(platform) else { return Ok(None) };
    let Some(asset) = newest.assets.iter().find(|asset| asset.name == file.name) else { return Ok(None) };
    if !allowed(&asset.browser_download_url, local) {
        return Ok(None);
    }
    // The manifest's version, which is signed: never the tag's text.
    Ok(Some(Job { version: manifest.version.clone(), file: file.clone(), url: asset.browser_download_url.clone() }))
}

// ---------------------------------------------------------------------------------------------
// Fetching

/// A download under way (so a check meanwhile starts no second one).
static BUSY: AtomicBool = AtomicBool::new(false);
/// The version [`begin`] chose, for [`run`].
static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// The version fetched and checked, and whether the operator has said yes to it.
static READY: Mutex<Option<Ready>> = Mutex::new(None);
/// The helper has been started (once, whichever way).
static STARTED: AtomicBool = AtomicBool::new(false);
/// Update and Restart was pressed, for the window's thread to act on.
static RESTART: AtomicBool = AtomicBool::new(false);

/// A version fetched and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ready {
    version: String,
    zip: PathBuf,
    sha256: String,
    agreed: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// After a check found `newest`, on the check's thread: fetches and checks its manifest, and
/// chooses this system's file. Whether a download is to follow ([`run`], once the check's
/// answer is given); if not, the release's page is offered, or why it was refused is reported.
pub fn begin(newest: &Newest) -> bool {
    let Some(platform) = manifest::platform().filter(|_| on()) else { return false };
    if BUSY.swap(true, Relaxed) {
        return false;
    }
    let chosen = choose_for(newest, platform);
    let fetching = match chosen {
        Ok(Some(job)) => {
            super::report(Fetch::Downloading { version: job.version.clone(), done: 0, total: job.file.size });
            *lock(&JOB) = Some(job);
            true
        }
        Ok(None) => false,
        Err(why) => {
            super::report(Fetch::Failed { version: newest.version.clone(), why, retries: false });
            false
        }
    };
    if !fetching {
        BUSY.store(false, Relaxed);
    }
    fetching
}

/// [`begin`]'s work: `None` when there is nothing to fetch (no manifest, nothing for this system,
/// or this version is in hand already).
fn choose_for(newest: &Newest, platform: &str) -> Result<Option<Job>, Trouble> {
    if lock(&READY).as_ref().is_some_and(|ready| Version::parse(&ready.version) == Version::parse(&newest.version)) {
        return Ok(None);
    }
    let local = super::local_releases().is_some();
    let Some(asset) = newest.assets.iter().find(|asset| asset.name == manifest::NAME) else { return Ok(None) };
    if !allowed(&asset.browser_download_url, local) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    get(&asset.browser_download_url, local, true)?
        .take(manifest::MOST_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Trouble::Unreached)?;
    let data = crate::bible_store::data_dir();
    let accepted = manifest::read(&bytes, &manifest::trusted(data.as_deref())).map_err(|why| {
        crate::applog::event("update", &format!("the manifest of {} was refused: {why:?}", newest.version));
        Trouble::NotSigned
    })?;
    // A new release key, named by the backup key: trusted from now on, whatever is chosen.
    if let (Some(record), Some(data)) = (&accepted.new_key, &data) {
        match manifest::keep(data, record) {
            Ok(()) => crate::applog::event("update", &format!("the release key is now key {}", record.number)),
            Err(why) => crate::applog::event("update", &format!("the new release key couldn't be kept: {why}")),
        }
    }
    choose(newest, &accepted.manifest, VERSION, platform, local)
}

/// A file from `url`, as it comes: https only (but for a server on this computer, in a test), a
/// few redirects (GitHub sends a release's files on to its storage), and the User-Agent only.
fn get(url: &str, local: bool, small: bool) -> Result<impl Read + use<>, Trouble> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(if small { super::WITHIN } else { Duration::from_secs(60 * 60) }))
        .https_only(!local)
        .max_redirects(5)
        .http_status_as_error(false)
        .user_agent(format!("SoftPresenter/{VERSION}"))
        .build()
        .into();
    let response = agent.get(url).call().map_err(|error| super::trouble_of(&error))?;
    match response.status().as_u16() {
        200 => Ok(response.into_body().into_reader()),
        code => Err(Trouble::Other(crate::i18n::tf(
            "settings.updates.why.answered",
            "the server answered {code}",
            &[("code", &code.to_string())],
        ))),
    }
}

/// Why a download stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The row's Cancel.
    Cancelled,
    Trouble(Trouble),
}

/// Writes what `from` gives to `to`, saying how far it is (`progress`, in bytes), and checks it
/// as it comes: never more than `size` (the manifest's), then exactly `size`, and its SHA-256
/// `sha256`. Stops when `stop` says so. On anything but success, nothing of it is left.
pub fn download(
    from: impl Read,
    size: u64,
    sha256: &str,
    to: &Path,
    stop: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), Stop> {
    let went = (|| {
        let mut out = std::fs::File::create(to).map_err(|e| Stop::Trouble(Trouble::Other(e.to_string())))?;
        let (mut hash, mut done, mut buffer) = (Sha256::new(), 0u64, vec![0u8; 64 * 1024]);
        // One byte more than the size, to tell a longer file from the right one.
        let mut from = from.take(size + 1);
        loop {
            if stop() {
                return Err(Stop::Cancelled);
            }
            let got = match from.read(&mut buffer) {
                Ok(0) => break,
                Ok(got) => got,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Stop::Trouble(io_trouble(&error))),
            };
            done += got as u64;
            if done > size {
                return Err(Stop::Trouble(Trouble::Damaged));
            }
            hash.update(&buffer[..got]);
            out.write_all(&buffer[..got]).map_err(|e| Stop::Trouble(Trouble::Other(e.to_string())))?;
            progress(done);
        }
        out.flush().map_err(|e| Stop::Trouble(Trouble::Other(e.to_string())))?;
        let got: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        if done != size || got != sha256 {
            return Err(Stop::Trouble(Trouble::Damaged));
        }
        Ok(())
    })();
    if went.is_err() {
        let _ = std::fs::remove_file(to);
    }
    went
}

/// What kind of trouble a broken download is.
fn io_trouble(error: &std::io::Error) -> Trouble {
    match error.kind() {
        std::io::ErrorKind::TimedOut => Trouble::Timeout,
        _ => Trouble::Unreached,
    }
}

/// After the check's answer is given, on its thread: downloads the version [`begin`] chose,
/// checks it, and reports it ready, or why not.
pub fn run() {
    let job = lock(&JOB).take();
    if let Some(job) = job {
        let outcome = fetch_and_check(&job);
        match outcome {
            Ok(zip) => {
                *lock(&READY) =
                    Some(Ready { version: job.version.clone(), zip, sha256: job.file.sha256.clone(), agreed: false });
                crate::applog::event("update", &format!("{} is downloaded and checked", job.version));
                super::report(Fetch::Ready { version: job.version.clone() });
                // Said yes to in an earlier run, which ended without putting it in.
                if folder().and_then(|folder| yes_kept(&folder, VERSION)).as_ref() == Some(&job.version) {
                    agree(true);
                }
                // Testing aid: SOFTPRESENTER_UPDATES_AGREE (a test copy only) gives the yes
                // Update When I Quit gives, or with `restart` (or `restart-open`, which has a Mac
                // copy opened again as a Mac app is) presses Update and Restart, so a test on a
                // machine nobody sits at can see a real version go in. Every check before and
                // after it is the same.
                match crate::testing_aids::var("SOFTPRESENTER_UPDATES_AGREE").as_deref() {
                    Some("restart" | "restart-open") => ask_restart(),
                    Some(_) => agree(true),
                    None => {}
                }
            }
            Err(Stop::Cancelled) => super::report(Fetch::Cancelled { version: job.version }),
            Err(Stop::Trouble(why)) => {
                crate::applog::event("update", &format!("{} was not fetched: {why:?}", job.version));
                super::report(Fetch::Failed { version: job.version, why, retries: false });
            }
        }
    }
    BUSY.store(false, Relaxed);
}

fn fetch_and_check(job: &Job) -> Result<PathBuf, Stop> {
    let other = |e: std::io::Error| Stop::Trouble(Trouble::Other(e.to_string()));
    let folder = folder().ok_or_else(|| Stop::Trouble(Trouble::Other("no folder for downloads".to_owned())))?;
    std::fs::create_dir_all(&folder).map_err(other)?;
    clear_downloads(&folder, Some(&job.file.name));
    let zip = folder.join(&job.file.name);
    // Fetched already (by an earlier run): used once it is checked again.
    let kept = std::fs::metadata(&zip).is_ok_and(|meta| meta.len() == job.file.size)
        && install::sha256_of(&zip).is_ok_and(|sha| sha == job.file.sha256);
    if !kept {
        let part = folder.join(format!("{}.part", job.file.name));
        let from = get(&job.url, super::local_releases().is_some(), false).map_err(Stop::Trouble)?;
        let total = job.file.size;
        download(from, total, &job.file.sha256, &part, &super::cancel_asked, &mut |done| {
            super::report(Fetch::Downloading { version: job.version.clone(), done, total });
        })?;
        std::fs::rename(&part, &zip).map_err(other)?;
    }
    if let Err(why) = os_check(&zip, &folder, &job.file.sha256, &job.version) {
        crate::applog::event("update", &format!("{} was refused: {why}", job.version));
        let _ = std::fs::remove_file(&zip);
        return Err(Stop::Trouble(trouble_of_refusal(&why)));
    }
    Ok(zip)
}

/// What the notice says of a refusal: not signed, or (signed, but another version than its
/// release names) not newer than the version running.
fn trouble_of_refusal(why: &Refusal) -> Trouble {
    match why {
        Refusal::Unsigned(_) => Trouble::NotSigned,
        Refusal::OtherVersion(_) => Trouble::NotNewer,
    }
}

/// Deletes what earlier downloads left in the folder (but `keep`): versions fetched and not put
/// in, and pieces of ones broken off.
fn clear_downloads(folder: &Path, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let download = name.starts_with("SoftPresenter-") && (name.ends_with(".zip") || name.ends_with(".zip.part"));
        if download && Some(name.as_str()) != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The system's own signature on what the download (whose SHA-256 is `sha256`) unpacks to, and
/// that it is `version`, before it is called ready (the helper checks both again just before the
/// swap, in case the file changed meanwhile).
fn os_check(zip: &Path, folder: &Path, sha256: &str, version: &str) -> Result<(), Refusal> {
    let stage = folder.join(format!(".check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    let checked = os_check_in(zip, &stage, sha256, version);
    let _ = std::fs::remove_dir_all(&stage);
    checked
}

#[cfg(target_os = "macos")]
fn os_check_in(zip: &Path, stage: &Path, _sha256: &str, version: &str) -> Result<(), Refusal> {
    let unpacked = install::system_tool("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(stage)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| Refusal::Unsigned(format!("could not unpack: {e}")))?;
    if !unpacked.success() {
        return Err(Refusal::Unsigned("the download could not be unpacked".to_owned()));
    }
    let app = stage.join("SoftPresenter.app");
    if !app.is_dir() {
        return Err(Refusal::Unsigned("the download has no SoftPresenter app".to_owned()));
    }
    mac_signature(&app, MAC_REQUIREMENT).map_err(Refusal::Unsigned)?;
    match mac_version(&app) {
        Some(got) if got == version => Ok(()),
        Some(got) => Err(Refusal::OtherVersion(format!("it is version {got}, not {version}"))),
        None => Err(Refusal::OtherVersion("it doesn\u{2019}t say its version".to_owned())),
    }
}

/// The version a Mac app says it is (its Info.plist's CFBundleShortVersionString).
#[cfg(target_os = "macos")]
pub fn mac_version(app: &Path) -> Option<String> {
    let read = install::system_tool("/usr/libexec/PlistBuddy")
        .args(["-c", "Print :CFBundleShortVersionString"])
        .arg(app.join("Contents/Info.plist"))
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let version = String::from_utf8(read.stdout).ok()?.trim().to_owned();
    (read.status.success() && !version.is_empty()).then_some(version)
}

/// Whether a Mac app is signed as `requirement` says (and its signature is whole), by codesign.
#[cfg(target_os = "macos")]
pub fn mac_signature(app: &Path, requirement: &str) -> Result<(), String> {
    let checked = install::system_tool("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(format!("-R={requirement}"))
        .arg(app)
        .output()
        .map_err(|e| format!("could not check the signature: {e}"))?;
    if checked.status.success() {
        Ok(())
    } else {
        let said = String::from_utf8_lossy(&checked.stderr);
        Err(format!("it is not signed as SoftPresenter ({})", said.lines().last().unwrap_or("").trim()))
    }
}

#[cfg(windows)]
fn os_check_in(zip: &Path, stage: &Path, sha256: &str, version: &str) -> Result<(), Refusal> {
    let began = std::time::Instant::now();
    let source = install::open_checked(zip, sha256)
        .and_then(|zip| install::unpack(zip, stage))
        .and_then(|()| install::new_folder(stage))
        .map_err(Refusal::Unsigned)?;
    let said = |line: &str| crate::applog::event("update", &format!("{version}: {line}"));
    said(&format!("checksum matches and unpacked ({:.2} s)", began.elapsed().as_secs_f64()));
    install::windows_files_checked(&source, version, &mut |line: &str| said(line))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_check_in(_zip: &Path, _stage: &Path, _sha256: &str, _version: &str) -> Result<(), Refusal> {
    Err(Refusal::Unsigned("this system's copies don't replace themselves".to_owned()))
}

// ---------------------------------------------------------------------------------------------
// The yes, and putting it in

/// The operator says yes to the version ready (Update When I Quit), or takes the yes back
/// (Don't Update): the row shows which.
pub fn agree(yes: bool) {
    let version = {
        let mut ready = lock(&READY);
        let Some(ready) = ready.as_mut() else { return };
        ready.agreed = yes;
        ready.version.clone()
    };
    crate::applog::event("update", &format!("{version}: {}", if yes { "to go in at quit" } else { "not to go in" }));
    if let Some(folder) = folder() {
        keep_yes(&folder, yes.then_some(&version));
    }
    super::report(if yes { Fetch::Agreed { version } } else { Fetch::Ready { version } });
}

/// The version said yes to and not put in yet, in the updates folder: for the run after this one,
/// should this one end without its Quit.
const YES: &str = "yes.txt";

/// Keeps the yes to `version` for the next run, or takes away what was kept.
fn keep_yes(folder: &Path, version: Option<&String>) {
    let kept = folder.join(YES);
    let done = match version {
        Some(version) => std::fs::write(kept, version),
        None => std::fs::remove_file(kept),
    };
    if let Err(why) = done
        && why.kind() != std::io::ErrorKind::NotFound
    {
        crate::applog::event("update", &format!("the yes to a version couldn't be kept for the next run: {why}"));
    }
}

/// The version an earlier run was told yes to and didn't put in, if it is newer than `own`. It is
/// only the yes: the version is looked for, fetched and checked as any other.
fn yes_kept(folder: &Path, own: &str) -> Option<String> {
    let kept = std::fs::read_to_string(folder.join(YES)).ok()?;
    let newer = Version::parse(&kept).is_some_and(|kept| Version::parse(own).is_some_and(|own| kept > own));
    newer.then_some(kept)
}

/// Whether an earlier run left a version to put in: it is looked for without waiting out the day.
pub fn yes_waits() -> bool {
    folder().is_some_and(|folder| yes_kept(&folder, VERSION).is_some())
}

/// The version ready that the operator said yes to, if there is one.
pub fn agreed() -> Option<String> {
    lock(&READY).as_ref().filter(|ready| ready.agreed).map(|ready| ready.version.clone())
}

/// Update and Restart was pressed (on the window's thread, which must not wait): the window's
/// next pass puts the version in, if the screens are still clear ([`take_restart`]).
pub fn ask_restart() {
    if lock(&READY).is_some() {
        RESTART.store(true, Relaxed);
    }
}

/// Whether Update and Restart was pressed since the last look.
pub fn take_restart() -> bool {
    RESTART.swap(false, Relaxed)
}

/// Starts the helper that puts the ready version in once the app has quit: with `StartAgain`
/// (Update and Restart, the yes given by pressing it), or with `Nothing` at quit, only if the
/// operator said yes. Never twice; never a version that isn't newer than the one running; never
/// a file that changed since it was checked. `Ok(false)`: nothing to put in.
pub fn start_install(then: Then) -> Result<bool, String> {
    let Some(ready) = lock(&READY).clone() else { return Ok(false) };
    if then == Then::Nothing && !ready.agreed {
        return Ok(false);
    }
    if STARTED.swap(true, Relaxed) {
        return Ok(false);
    }
    let started = (|| {
        if Version::parse(VERSION).is_none_or(|own| Version::parse(&ready.version).is_none_or(|new| new <= own)) {
            return Err(format!("{} isn't newer than {VERSION}", ready.version));
        }
        if install::sha256_of(&ready.zip)? != ready.sha256 {
            let _ = std::fs::remove_file(&ready.zip);
            *lock(&READY) = None;
            return Err("the download changed since it was checked".to_owned());
        }
        let folder = folder().ok_or("no folder for the helper")?;
        let signed_by = if cfg!(windows) { WINDOWS_SIGNER } else { MAC_REQUIREMENT };
        let plan = install::Plan {
            zip: ready.zip.clone(),
            sha256: ready.sha256.clone(),
            from: VERSION.to_owned(),
            to: ready.version.clone(),
            signed_by: Some(signed_by.to_owned()),
        };
        install::start_helper(&plan, &folder, then)?;
        // From here on it is the helper's; if that fails, the next run says so, and asks again.
        keep_yes(&folder, None);
        crate::applog::event(
            "update",
            &format!("putting {} in place of {VERSION} once the app has quit", ready.version),
        );
        Ok(true)
    })();
    if started.is_err() {
        STARTED.store(false, Relaxed);
    }
    started
}

/// At the start: how the last install went (said once in the notices), and what earlier runs
/// left. `None` when there was none.
pub fn start_up() -> Option<install::Outcome> {
    let folder = folder()?;
    let outcome = install::finish_previous(&folder);
    clear_downloads(&folder, None);
    let _ = std::fs::remove_file(folder.join("updater.exe"));
    outcome
}

#[cfg(test)]
mod tests {
    use super::super::Asset;
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn newest(version: &str, assets: &[(&str, &str)]) -> Newest {
        Newest {
            version: version.to_owned(),
            page: String::new(),
            assets: assets
                .iter()
                .map(|(name, url)| Asset { name: (*name).to_owned(), browser_download_url: (*url).to_owned() })
                .collect(),
        }
    }

    fn listing(version: &str) -> Manifest {
        let file = |name: &str| manifest::File { name: name.to_owned(), size: 10, sha256: "a".repeat(64) };
        Manifest {
            version: version.to_owned(),
            files: [
                ("mac".to_owned(), file(&format!("SoftPresenter-{version}-mac.zip"))),
                ("windows".to_owned(), file(&format!("SoftPresenter-{version}-windows.zip"))),
            ]
            .into(),
        }
    }

    const MAC_URL: &str =
        "https://github.com/esraell/SoftPresenter/releases/download/v0.9.1/SoftPresenter-0.9.1-mac.zip";

    #[test]
    fn a_newer_version_for_this_system_is_chosen_from_the_signed_list() {
        let release = newest("0.9.1", &[("SoftPresenter-0.9.1-mac.zip", MAC_URL)]);
        let job = choose(&release, &listing("0.9.1"), "0.9.0", "mac", false).unwrap().unwrap();
        assert_eq!((job.version.as_str(), job.url.as_str(), job.file.size), ("0.9.1", MAC_URL, 10));
        // Listed for Windows, but the release hasn't the file: its page instead.
        assert_eq!(choose(&release, &listing("0.9.1"), "0.9.0", "windows", false), Ok(None));
        assert_eq!(choose(&release, &listing("0.9.1"), "0.9.0", "linux-amd64", false), Ok(None));
    }

    #[test]
    fn a_build_that_isnt_the_version_its_release_names_is_told_apart_from_an_unsigned_one() {
        let older = Refusal::OtherVersion("it is version 0.9.0, not 0.9.1".to_owned());
        assert_eq!(trouble_of_refusal(&older), Trouble::NotNewer);
        assert_eq!(trouble_of_refusal(&Refusal::Unsigned("it has no signature".to_owned())), Trouble::NotSigned);
        assert_eq!(older.to_string(), "it is version 0.9.0, not 0.9.1");
    }

    #[test]
    fn the_version_fetched_is_the_signed_manifests_never_the_tags_text() {
        // A tag with text after a `+`, which the version comparison passes over.
        let release = newest("0.9.1+<b>notice</b>", &[("SoftPresenter-0.9.1-mac.zip", MAC_URL)]);
        let job = choose(&release, &listing("0.9.1"), "0.9.0", "mac", false).unwrap().unwrap();
        assert_eq!(job.version, "0.9.1");
    }

    #[test]
    fn a_new_mac_version_must_be_signed_by_the_team_and_notarized() {
        assert!(MAC_REQUIREMENT.contains(r#"leaf[subject.OU] = "Y6KYLALRVK""#));
        assert!(MAC_REQUIREMENT.ends_with(" and notarized"));
        assert_eq!(WINDOWS_SIGNER, install::OURS.name);
    }

    /// On a Mac: codesign takes the requirement as written (a syntax error would refuse every
    /// app alike), and refuses an app that isn't notarized: Apple's own, which isn't, or one
    /// signed ad hoc.
    #[cfg(target_os = "macos")]
    #[test]
    fn codesign_reads_the_requirement_and_refuses_an_app_that_isnt_notarized() {
        let calculator = Path::new("/System/Applications/Calculator.app");
        if calculator.is_dir() {
            let why = mac_signature(calculator, MAC_REQUIREMENT).unwrap_err();
            assert!(!why.contains("syntax") && !why.contains("unexpected"), "{why}");
            assert!(mac_signature(calculator, "anchor apple").is_ok(), "codesign itself works");
        }
        let notarized_only = mac_signature(calculator, "notarized");
        assert!(notarized_only.is_err());
    }

    #[test]
    fn an_older_or_the_same_version_is_never_fetched() {
        let release = newest("0.9.1", &[("SoftPresenter-0.9.1-mac.zip", MAC_URL)]);
        for own in ["0.9.1", "0.9.2", "1.0.0", "0.9.1-dev.40"] {
            let older = Version::parse(own).unwrap() >= Version::parse("0.9.1").unwrap();
            let chosen = choose(&release, &listing("0.9.1"), own, "mac", false);
            assert_eq!(chosen.is_err(), older, "{own}");
        }
        // A manifest that says another version than its release (copied from an older one).
        let older = newest("0.9.2", &[("SoftPresenter-0.9.1-mac.zip", MAC_URL)]);
        assert_eq!(choose(&older, &listing("0.9.1"), "0.9.0", "mac", false), Err(Trouble::NotNewer));
        assert!(Trouble::NotNewer.refused());
    }

    #[test]
    fn a_file_is_fetched_only_from_githubs_download_address() {
        let elsewhere = [
            "https://example.com/SoftPresenter-0.9.1-mac.zip",
            "http://github.com/esraell/SoftPresenter/releases/download/v0.9.1/SoftPresenter-0.9.1-mac.zip",
            "https://github.com/someone/SoftPresenter/releases/download/v0.9.1/SoftPresenter-0.9.1-mac.zip",
            "https://github.com/esraell/SoftPresenter/releases/download/../../x/SoftPresenter-0.9.1-mac.zip",
            "http://127.0.0.1:8000/SoftPresenter-0.9.1-mac.zip",
        ];
        for url in elsewhere {
            let release = newest("0.9.1", &[("SoftPresenter-0.9.1-mac.zip", url)]);
            assert_eq!(choose(&release, &listing("0.9.1"), "0.9.0", "mac", false), Ok(None), "{url}");
        }
        // A server on this computer only stands in when the test's list of releases is one.
        let local =
            newest("0.9.1", &[("SoftPresenter-0.9.1-mac.zip", "http://127.0.0.1:8000/SoftPresenter-0.9.1-mac.zip")]);
        assert!(choose(&local, &listing("0.9.1"), "0.9.0", "mac", true).unwrap().is_some());
    }

    fn temp(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("sp-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn a_download_is_kept_only_when_it_is_the_size_and_the_checksum_the_list_says() {
        let bytes = b"the new version".as_slice();
        let to = temp("good");
        let mut said = Vec::new();
        download(bytes, bytes.len() as u64, &sha(bytes), &to, &|| false, &mut |done| said.push(done)).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), bytes);
        assert_eq!(said.last(), Some(&(bytes.len() as u64)));
        std::fs::remove_file(&to).unwrap();
        // A wrong checksum.
        let to = temp("hash");
        let wrong = download(bytes, bytes.len() as u64, &sha(b"something else"), &to, &|| false, &mut |_| {});
        assert_eq!(wrong, Err(Stop::Trouble(Trouble::Damaged)));
        assert!(!to.exists(), "nothing is left of it");
        // Shorter than the list says.
        let to = temp("short");
        let short = download(bytes, bytes.len() as u64 + 1, &sha(bytes), &to, &|| false, &mut |_| {});
        assert_eq!(short, Err(Stop::Trouble(Trouble::Damaged)));
        assert!(!to.exists());
    }

    #[test]
    fn an_oversized_download_is_stopped_as_soon_as_it_passes_its_size() {
        // An endless stream: stopped one piece past the size, not read to the end.
        let endless = std::io::repeat(7);
        let to = temp("big");
        let mut most = 0;
        let went = download(endless, 100_000, &"0".repeat(64), &to, &|| false, &mut |done| most = done);
        assert_eq!(went, Err(Stop::Trouble(Trouble::Damaged)));
        assert!(most <= 100_000, "never more than the size is written ({most})");
        assert!(!to.exists());
    }

    #[test]
    fn cancel_stops_a_download_and_deletes_it() {
        let to = temp("cancel");
        let went = download(std::io::repeat(1), 1_000_000, &"0".repeat(64), &to, &|| true, &mut |_| {});
        assert_eq!(went, Err(Stop::Cancelled));
        assert!(!to.exists());
    }

    #[test]
    fn only_earlier_downloads_are_cleared_from_the_folder() {
        let folder = std::env::temp_dir().join(format!("sp-fetch-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for name in [
            "SoftPresenter-0.9.1-mac.zip",
            "SoftPresenter-0.9.2-mac.zip.part",
            "SoftPresenter-0.9.2-mac.zip",
            "result.json",
            "daily.json",
        ] {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        clear_downloads(&folder, Some("SoftPresenter-0.9.2-mac.zip"));
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["SoftPresenter-0.9.2-mac.zip", "daily.json", "result.json"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_yes_is_kept_for_the_next_run_until_the_version_goes_in_or_it_is_taken_back() {
        let folder = temp("yes");
        std::fs::create_dir_all(&folder).unwrap();
        let version = "1.0.2".to_owned();
        assert_eq!(yes_kept(&folder, "1.0.1"), None, "nobody said yes");
        keep_yes(&folder, None);
        keep_yes(&folder, Some(&version));
        // The start clears old downloads, not the yes.
        clear_downloads(&folder, None);
        assert_eq!(yes_kept(&folder, "1.0.1"), Some(version.clone()));
        // It went in, or a newer version came another way.
        assert_eq!(yes_kept(&folder, "1.0.2"), None);
        assert_eq!(yes_kept(&folder, "1.1.0"), None);
        keep_yes(&folder, None);
        assert_eq!(yes_kept(&folder, "1.0.1"), None, "taken back");
        std::fs::write(folder.join(YES), "no version").unwrap();
        assert_eq!(yes_kept(&folder, "1.0.1"), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_app_not_signed_with_the_developer_id_is_refused() {
        // A made-up app: no signature at all; then signed ad hoc, as a build off this repository
        // is by default, which is whole but not SoftPresenter's.
        let root = std::env::temp_dir().join(format!("sp-fetch-sign-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let macos = root.join("SoftPresenter.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::write(macos.join("softpresenter"), "#!/bin/sh\nexit 0\n").unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(macos.join("softpresenter"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(
            root.join("SoftPresenter.app/Contents/Info.plist"),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>",
                "<key>CFBundleExecutable</key><string>softpresenter</string>",
                "<key>CFBundleIdentifier</key><string>com.softpresenter.app</string>",
                "<key>CFBundlePackageType</key><string>APPL</string></dict></plist>\n"
            ),
        )
        .unwrap();
        let app = root.join("SoftPresenter.app");
        assert!(mac_signature(&app, MAC_REQUIREMENT).is_err(), "unsigned");
        let signed = std::process::Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&app)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{}", String::from_utf8_lossy(&signed.stderr));
        let why = mac_signature(&app, MAC_REQUIREMENT).unwrap_err();
        assert!(why.contains("not signed as SoftPresenter"), "{why}");
        // The same app passes a requirement it does meet: the check itself works.
        assert!(mac_signature(&app, "always").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }
}
