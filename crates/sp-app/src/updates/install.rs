//! Putting a fetched version in place of the one running: the one install step every updater
//! shares. An updater fetches and checks a version its own way; this says whether the copy
//! running can be replaced from inside at all ([`where_it_runs`]), and, once the app quits,
//! puts the new version in through a helper that outlives it ([`start_helper`]).
//!
//! The helper waits for the app to quit, checks the download's SHA-256 once more (the file may
//! have changed since the updater checked it), unpacks it beside the old copy, checks the
//! system's own signature on the unpacked copy when the plan asks for one ([`Plan::signed_by`]:
//! on a Mac `codesign --verify` against a requirement, on Windows Authenticode through
//! WinVerifyTrust with the signer's name), and only then swaps the two. If any step fails the old
//! copy stays (or is put back), and the helper writes how it went in `result.json`, which the
//! next start reads ([`finish_previous`]).
//!
//! - **A Mac** runs a small `/bin/sh` script ([`helper_script_mac`]) with `ditto`, `shasum` and
//!   `codesign`; nothing from outside is built into the script, everything comes as an argument.
//! - **Windows** runs this program itself, copied beside the download as `updater.exe` and
//!   started with [`APPLY_UPDATE`] ([`apply_update`]): a program that ran can be renamed but not
//!   written over, so each file it replaces is set aside first and put back on any failure.
//! - **Linux** never replaces itself: a copy from the .deb is updated by the system's own updates,
//!   and one built from source by whoever built it.
//!
//! Nothing here writes words for the window: each failure is a few plain words for the log and
//! `result.json`, and [`Cant`] says why a copy can't update itself, for the updater to word.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// The argument that starts this program as the Windows updater ([`apply_update`]).
#[cfg_attr(not(windows), allow(dead_code))]
pub const APPLY_UPDATE: &str = "--apply-update";

/// The largest a version may be once unpacked (the Windows updater's own unpacking).
const MOST_UNPACKED: u64 = 1024 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------
// Can this copy replace itself?

/// Where a copy that can replace itself runs from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A Mac app bundle (`…/SoftPresenter.app`) in a folder this user can write to.
    MacApp(PathBuf),
    /// The program in a folder this user can write to (Windows).
    WindowsFolder(PathBuf),
}

/// Why a copy can't replace itself from inside, so the updater can say so before offering a
/// version rather than fail at quit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cant {
    /// A Mac copy still on the disk image it came on (read-only).
    DiskImage,
    /// A Mac copy macOS runs from a hidden read-only copy (App Translocation), because it was
    /// opened where it was downloaded or unzipped without being moved first.
    Translocated,
    /// A Mac copy in the Downloads folder.
    Downloads,
    /// A Mac program not inside an app bundle (a build run from its build folder).
    NotAnApp,
    /// The folder it runs from can't be written by this user (Program Files, or an Applications
    /// folder an administrator keeps): only an administrator can update it.
    NotWritable,
    /// Installed by the system's package manager (the Linux .deb): the system's updates update it.
    SystemPackage,
    /// Installed by the Linux .deb, with SoftPresenter's apt source turned off ("Enabled: no", as
    /// Ubuntu's release upgrade sets on other vendors' sources) or gone: the system's updates
    /// don't bring it ([`apt_source_on`]).
    PackageOff,
    /// Anything else that has no way to replace itself (a Linux copy built from source).
    SourceBuild,
}

/// The system a copy runs on, for [`judge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    /// This one.
    pub fn now() -> System {
        if cfg!(target_os = "macos") {
            System::Mac
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        }
    }
}

/// Whether this copy can replace itself, and where it runs from. Asks the disk (a file made and
/// deleted beside the copy), so call it off the window's thread when it matters.
pub fn where_it_runs() -> Result<Place, Cant> {
    let exe = std::env::current_exe().map_err(|_| Cant::SourceBuild)?;
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    match judge(System::now(), &exe, home.as_deref(), &can_write_in) {
        // Only a package that brings the source (its key is one of the package's files): one from
        // before has no source to turn off.
        Err(Cant::SystemPackage)
            if Path::new(APT_KEYRING).exists()
                && !apt_source_on(std::fs::read_to_string(APT_SOURCE).ok().as_deref()) =>
        {
            Err(Cant::PackageOff)
        }
        other => other,
    }
}

/// The apt source the Linux package writes when it is installed (scripts/linux-deb-apt.sh), so
/// that new versions come with the system's updates.
pub const APT_SOURCE: &str = "/etc/apt/sources.list.d/softpresenter.sources";

/// The key of that source, a file of the package that writes it.
const APT_KEYRING: &str = "/usr/share/keyrings/softpresenter.gpg";

/// What an administrator runs to turn SoftPresenter's updates back on, the source written again
/// as a fresh install writes it (scripts/linux-deb-apt.sh says the same).
pub const APT_TURN_ON: &str =
    "sudo rm -f /etc/apt/sources.list.d/softpresenter.sources && sudo dpkg-reconfigure softpresenter";

/// Whether apt takes SoftPresenter's updates, from the words of [`APT_SOURCE`] (`None`: there is
/// no such file): one of its entries (deb822: entries apart by a blank line, a field's name in
/// any case, `#` starting a comment) names an address and isn't turned off, as apt reads
/// "Enabled": no, false, off, without or disable.
pub fn apt_source_on(text: Option<&str>) -> bool {
    let Some(text) = text else { return false };
    let mut entries: Vec<Vec<(String, String)>> = vec![Vec::new()];
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            entries.push(Vec::new());
        } else if !line.starts_with('#')
            && !line.starts_with(char::is_whitespace)
            && let Some((name, value)) = line.split_once(':')
            && let Some(entry) = entries.last_mut()
        {
            entry.push((name.trim().to_ascii_lowercase(), value.trim().to_ascii_lowercase()));
        }
    }
    entries.iter().any(|entry| {
        let field = |name: &str| entry.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str());
        field("uris").is_some_and(|uris| !uris.is_empty())
            && !matches!(field("enabled"), Some("no" | "false" | "off" | "without" | "disable"))
    })
}

/// The decision of [`where_it_runs`], from the program's path, the user's home folder and a way
/// to tell whether a folder can be written in, so a test can make any case.
pub fn judge(system: System, exe: &Path, home: Option<&Path>, writable: &dyn Fn(&Path) -> bool) -> Result<Place, Cant> {
    match system {
        System::Mac => {
            let bundle = mac_bundle(exe).ok_or(Cant::NotAnApp)?;
            if bundle.components().any(|part| part.as_os_str() == "AppTranslocation") {
                return Err(Cant::Translocated);
            }
            let folder = bundle.parent().ok_or(Cant::NotAnApp)?;
            let on_volume = bundle.starts_with("/Volumes");
            if home.is_some_and(|home| bundle.starts_with(home.join("Downloads"))) {
                return Err(Cant::Downloads);
            }
            if !writable(folder) {
                return Err(if on_volume { Cant::DiskImage } else { Cant::NotWritable });
            }
            Ok(Place::MacApp(bundle.to_owned()))
        }
        System::Windows => {
            let folder = exe.parent().ok_or(Cant::SourceBuild)?;
            if !writable(folder) {
                return Err(Cant::NotWritable);
            }
            Ok(Place::WindowsFolder(exe.to_owned()))
        }
        System::Linux => {
            if exe.starts_with("/usr") {
                Err(Cant::SystemPackage)
            } else {
                Err(Cant::SourceBuild)
            }
        }
    }
}

/// The app bundle a Mac program runs in: `X.app/Contents/MacOS/program` gives `X.app`.
fn mac_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|got| got == name);
    (named(macos, "MacOS") && named(contents, "Contents") && bundle.extension().is_some_and(|ext| ext == "app"))
        .then_some(bundle)
}

/// Whether this user can make a file in `folder`: one is made there, new, and deleted at once.
/// Permission bits alone don't tell (a read-only volume, a folder an administrator locked, an
/// access list on Windows), so the disk is asked.
pub fn can_write_in(folder: &Path) -> bool {
    let probe = folder.join(format!(".softpresenter-update-check-{}", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            true
        }
        // Left behind by a copy that stopped part way: it was made, so the folder is writable.
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------------------------
// The plan, and starting the helper

/// What the helper is to do: put `zip` (whose SHA-256 the updater checked is `sha256`) in place
/// of the copy running, as version `to` over `from`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub zip: PathBuf,
    pub sha256: String,
    pub from: String,
    pub to: String,
    /// What the system's own signature on the unpacked copy must say, checked by the helper just
    /// before the swap: on a Mac a code requirement (`codesign -R`), on Windows the name its
    /// programs must be signed by. `None` checks none (a development build's, signed with the
    /// build machine's own certificate).
    pub signed_by: Option<String>,
}

/// How the helper ends: the app started again, or not (installed as the app quits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Start the new version (Update and Restart).
    StartAgain,
    /// Start nothing (the app was quitting anyway).
    Nothing,
}

/// Where the helper writes how it went, read at the next start ([`finish_previous`]).
pub fn result_file(folder: &Path) -> PathBuf {
    folder.join("result.json")
}

/// Starts the helper that puts `plan`'s version in once this process has quit, from `folder` (the
/// updater's own folder, in the data folder). Where this copy runs must be one it can replace
/// ([`where_it_runs`]).
pub fn start_helper(plan: &Plan, folder: &Path, then: Then) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("could not make the updates folder: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| format!("could not tell where the program is: {e}"))?;
    let pid = std::process::id().to_string();
    let result = result_file(folder);
    let _ = std::fs::remove_file(&result);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::process::CommandExt;
        let bundle =
            mac_bundle(&exe).ok_or("this copy does not run from an app, so it can't replace itself")?.to_owned();
        let script = folder.join("update-helper.sh");
        let _ = std::fs::remove_file(&script);
        std::fs::write(&script, helper_script_mac()).map_err(|e| format!("could not write the update helper: {e}"))?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        // A copy started with its own data folder or in a quiet run (a test) is started again
        // as itself, with the same environment; any other is opened as a Mac app is.
        let direct =
            std::env::var_os("SOFTPRESENTER_DATA").is_some() || std::env::var_os("SOFTPRESENTER_QUIET").is_some();
        let how = match then {
            Then::Nothing => "none",
            Then::StartAgain if direct => "direct",
            Then::StartAgain => "open",
        };
        std::process::Command::new("/bin/sh")
            .arg(&script)
            .arg(&pid)
            .arg(&plan.zip)
            .arg(&bundle)
            .arg(&result)
            .args([plan.from.as_str(), plan.to.as_str(), how, plan.sha256.as_str()])
            .arg(plan.signed_by.as_deref().unwrap_or(""))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not start the update helper: {e}"))
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The updater is this program itself, copied beside the download and started with
        // `APPLY_UPDATE`: it starts at once (Windows PowerShell can take minutes on a busy PC),
        // and the copy isn't the file it replaces.
        let updater = folder.join("updater.exe");
        std::fs::copy(&exe, &updater).map_err(|e| format!("could not copy the updater: {e}"))?;
        let spawn = |flags: u32| {
            std::process::Command::new(&updater)
                .arg(APPLY_UPDATE)
                .arg(&pid)
                .arg(&plan.zip)
                .arg(&exe)
                .arg(&result)
                .args([plan.from.as_str(), plan.to.as_str(), plan.sha256.as_str()])
                .arg(if then == Then::StartAgain { "yes" } else { "no" })
                .arg(plan.signed_by.as_deref().unwrap_or("-"))
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(flags)
                .spawn()
        };
        // No console window, not in this process's group, and out of any job this process is in
        // (Task Scheduler puts what it starts in one), so it outlives the app; where a job
        // doesn't allow leaving it, without that.
        const NO_WINDOW: u32 = 0x0800_0000;
        const NEW_GROUP: u32 = 0x0000_0200;
        const BREAKAWAY: u32 = 0x0100_0000;
        spawn(NO_WINDOW | NEW_GROUP | BREAKAWAY)
            .or_else(|_| spawn(NO_WINDOW | NEW_GROUP))
            .map(|_| ())
            .map_err(|e| format!("could not start the updater: {e}"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (plan, exe, pid, result, then);
        Err("this system can't update itself".to_owned())
    }
}

/// The Mac helper. Arguments: the app's process, the zip, the running app bundle, the result
/// file, from, to, how it ends ("direct": started again as itself, with the same environment;
/// "open": opened as a Mac app; "none": nothing is started), the zip's SHA-256, and the code
/// requirement the new copy must meet (empty: none is checked). Nothing is built into the script
/// from outside: everything comes as an argument, quoted. It waits for the app to quit, checks
/// the zip once more, unpacks it beside the old copy (`ditto`, which keeps the signature, and a
/// file our own downloader made is never marked as downloaded from the internet), copies the app
/// out as `X.app.new`, checks that copy's signature against the requirement, swaps the two, and
/// starts the new one; if any step fails the old copy stays, or is put back, and is started.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn helper_script_mac() -> &'static str {
    r#"#!/bin/sh
pid="$1"; zip="$2"; app="$3"; result="$4"; from="$5"; to="$6"; how="$7"; sha="$8"; requirement="$9"
say() { printf '{"from":"%s","to":"%s","ok":%s,"why":"%s"}\n' "$from" "$to" "$1" "$2" > "$result"; }
start() {
    if [ "$how" = "none" ]; then
        return 0
    elif [ "$how" = "direct" ]; then
        ("$1/Contents/MacOS/softpresenter" >/dev/null 2>&1 &)
    else
        /usr/bin/open "$1"
    fi
}
# Wait for the app to quit (a minute at the most).
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 300 ]; do sleep 0.2; n=$((n + 1)); done
if kill -0 "$pid" 2>/dev/null; then say false "the app did not quit"; start "$app"; exit 1; fi
# The file is checked once more here, in case it was changed since the app checked it.
got=$(/usr/bin/shasum -a 256 "$zip" | cut -d' ' -f1)
if [ "$got" != "$sha" ]; then say false "the download changed before it was installed"; start "$app"; exit 1; fi
work="$app.update.$$"
rm -rf "$work" "$app.new"
mkdir -p "$work"
if ! /usr/bin/ditto -x -k "$zip" "$work"; then rm -rf "$work"; say false "the download could not be unpacked"; start "$app"; exit 1; fi
new=$(find "$work" -maxdepth 2 -name SoftPresenter.app -type d | head -1)
if [ -z "$new" ] || [ ! -x "$new/Contents/MacOS/softpresenter" ]; then rm -rf "$work"; say false "the download has no SoftPresenter app"; start "$app"; exit 1; fi
if ! /usr/bin/ditto "$new" "$app.new"; then rm -rf "$work" "$app.new"; say false "the new build could not be copied"; start "$app"; exit 1; fi
rm -rf "$work"
# The system's own signature, on the very copy that goes in.
if [ -n "$requirement" ] && ! /usr/bin/codesign --verify --deep --strict -R="$requirement" "$app.new" >/dev/null 2>&1; then
    rm -rf "$app.new"; say false "the new build is not signed as SoftPresenter"; start "$app"; exit 1
fi
rm -rf "$app.old"
if mv "$app" "$app.old" && mv "$app.new" "$app"; then
    say true ""
    start "$app"
else
    # Put the old one back.
    if [ -d "$app.old" ]; then rm -rf "$app"; mv "$app.old" "$app"; fi
    rm -rf "$app.new"
    say false "the new build could not be put in place"
    start "$app"
    exit 1
fi
"#
}

// ---------------------------------------------------------------------------------------------
// The Windows updater

/// What the Windows updater is told: the app's process, the checked download, the program it
/// replaces, where to write how it went, the versions, the SHA-256 the updater checked the
/// download has, whether to start the app again, and whose signature its programs must carry.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Apply {
    pub pid: u32,
    pub zip: PathBuf,
    pub exe: PathBuf,
    pub result: PathBuf,
    pub from: String,
    pub to: String,
    pub sha256: String,
    pub start_again: bool,
    pub signed_by: Option<String>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Apply {
    /// From the updater's arguments, after [`APPLY_UPDATE`].
    pub fn from_args(args: &[String]) -> Option<Apply> {
        let [pid, zip, exe, result, from, to, sha256, start, signed_by] = args else { return None };
        Some(Apply {
            pid: pid.parse().ok()?,
            zip: PathBuf::from(zip),
            exe: PathBuf::from(exe),
            result: PathBuf::from(result),
            from: from.clone(),
            to: to.clone(),
            sha256: sha256.to_lowercase(),
            start_again: start == "yes",
            signed_by: (signed_by != "-" && !signed_by.is_empty()).then(|| signed_by.clone()),
        })
    }
}

/// The Windows updater: this program started again with [`APPLY_UPDATE`], from a copy beside the
/// download. It waits for the app to quit, checks the download once more, unpacks it, checks the
/// Authenticode signature of its SoftPresenter.exe, sets aside each file it replaces or the new
/// version no longer has, puts the new ones in, brings the installer's entry in Installed apps to
/// the new version, and starts the app again if asked; on any failure what was set aside is put
/// back. Each step goes in a log beside the result.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn apply_update(args: &[String]) -> std::process::ExitCode {
    let Some(plan) = Apply::from_args(args) else { return std::process::ExitCode::from(2) };
    let steps = plan.result.with_extension("log");
    let began = std::time::Instant::now();
    let mut note = |what: &str| {
        let line = format!("{:>8.3} s  {what}\n", began.elapsed().as_secs_f64());
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&steps) {
            let _ = file.write_all(line.as_bytes());
        }
    };
    let outcome = apply_with(&plan, sp_winapi::wait_for_process, &windows_signature, &mut note);
    let (ok, why) = match &outcome {
        Ok(()) => (true, String::new()),
        Err(why) => (false, why.clone()),
    };
    // A copy the installer put in: Installed apps shows the new version.
    if ok && let Some(folder) = plan.exe.parent() {
        let read = |name: &str| sp_winapi::user_text(INSTALLED_ENTRY, name);
        let mut write = |name: &str, value: EntryValue| match value {
            EntryValue::Text(text) => sp_winapi::set_user_text(INSTALLED_ENTRY, name, &text),
            EntryValue::Number(number) => sp_winapi::set_user_number(INSTALLED_ENTRY, name, number),
        };
        match update_installed_entry(folder, &plan.to, &read, &mut write) {
            Ok(true) => note(&format!("Installed apps says {}", plan.to)),
            Ok(false) => {}
            Err(why) => note(&format!("Installed apps couldn't be brought up to date: {why}")),
        }
    }
    note(if ok { "done" } else { "failed; the old build stays" });
    let said = serde_json::json!({ "from": plan.from, "to": plan.to, "ok": ok, "why": why });
    let _ = std::fs::write(&plan.result, said.to_string());
    if plan.start_again {
        let _ = std::process::Command::new(&plan.exe).spawn();
    }
    if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}

/// The entry the Windows installer (packaging/windows/SoftPresenter.nsi) makes in Installed apps,
/// in the user's own part of the registry.
pub const INSTALLED_ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SoftPresenter";

/// A value written to that entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryValue {
    Text(String),
    Number(u32),
}

/// Brings the installer's entry in Installed apps to the version just put in, when there is one
/// and it is this copy's (its InstallLocation is `folder`): what the installer writes there that
/// changes from one version to the next, DisplayVersion and EstimatedSize (the folder's size in
/// KB, as NSIS's GetSize gives it). `Ok(false)`: no entry for this folder (a copy from the zip,
/// or one installed elsewhere), and nothing is written. The registry through `read` (a value's
/// text) and `write`, so a test can stand in for it.
pub fn update_installed_entry(
    folder: &Path,
    version: &str,
    read: &dyn Fn(&str) -> Option<String>,
    write: &mut dyn FnMut(&str, EntryValue) -> Result<(), String>,
) -> Result<bool, String> {
    let Some(location) = read("InstallLocation") else { return Ok(false) };
    let plain = |text: &str| {
        let text = text.trim();
        let text = text.strip_prefix(r"\\?\").unwrap_or(text);
        text.replace('/', "\\").trim_end_matches('\\').to_lowercase()
    };
    if plain(&location) != plain(&folder.to_string_lossy()) {
        return Ok(false);
    }
    write("DisplayVersion", EntryValue::Text(version.to_owned()))?;
    write("EstimatedSize", EntryValue::Number(size_kb(folder)))?;
    Ok(true)
}

/// The size of the files in a program's folder, in KB, but for what the updater sets aside or
/// works in (`.update-…`, gone at the next start).
fn size_kb(folder: &Path) -> u32 {
    let bytes: u64 = files_in(folder)
        .iter()
        .filter(|file| {
            !file.components().next().is_some_and(|first| first.as_os_str().to_string_lossy().starts_with(".update-"))
        })
        .filter_map(|file| std::fs::metadata(folder.join(file)).ok())
        .map(|meta| meta.len())
        .sum();
    u32::try_from(bytes / 1024).unwrap_or(u32::MAX)
}

/// Whether the new version's program is signed as it must be: by `signer`, through
/// WinVerifyTrust, which checks the signature and that Windows trusts it, and the signer's name
/// read from that same check. Only SoftPresenter.exe is asked: FFmpeg's two programs ship
/// unsigned (the app pins their SHA-256s, which a signature would change) and WebView2's loader
/// comes signed by Microsoft; every file is covered by the release's signed manifest, through
/// the download's SHA-256.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_signature(file: &Path, signer: &str) -> Result<(), String> {
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match sp_winapi::authenticode_signer(file) {
        Ok(got) if got == signer => Ok(()),
        Ok(got) => Err(format!("{name} is signed by {got}, not {signer}")),
        Err(why) => Err(format!("{name} was refused: {why}")),
    }
}

/// The updater's work, given how to wait for a process and how to check a program's signature
/// (so a test can run it anywhere).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn apply_with(
    plan: &Apply,
    wait: impl Fn(u32, u32) -> bool,
    signature: &dyn Fn(&Path, &str) -> Result<(), String>,
    note: &mut impl FnMut(&str),
) -> Result<(), String> {
    note(&format!("waiting for {} to quit ({} to {})", plan.pid, plan.from, plan.to));
    if !wait(plan.pid, 90_000) {
        return Err("the app did not quit".to_owned());
    }
    note("it has quit");
    if sha256_of(&plan.zip)? != plan.sha256 {
        return Err("the download changed before it was installed".to_owned());
    }
    note("checksum matches; unpacking");
    let folder = plan.exe.parent().ok_or("the program has no folder")?.to_path_buf();
    let work = folder.join(format!(".update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let swapped = unpack(&plan.zip, &work).and_then(|()| {
        let source = new_folder(&work)?;
        if let Some(signer) = &plan.signed_by {
            signature(&new_program(&source)?, signer)?;
            note(&format!("SoftPresenter.exe is signed by {signer}"));
        }
        note("unpacked; swapping");
        swap_in(&source, &plan.exe)
    });
    let _ = std::fs::remove_dir_all(&work);
    swapped?;
    note("swapped in");
    Ok(())
}

/// The SHA-256 of a file, as 64 lowercase hex digits.
pub fn sha256_of(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path).map_err(|_| "the download is not there".to_owned())?;
    let (mut hash, mut buffer) = (Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(got) => hash.update(&buffer[..got]),
            Err(_) => return Err("the download could not be read".to_owned()),
        }
    }
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Unpacks the zip into `work`, refusing any name that would land outside it, and stopping at
/// `MOST_UNPACKED`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn unpack(zip: &Path, work: &Path) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|_| "the download is not there".to_owned())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| "the download could not be unpacked".to_owned())?;
    let mut total = 0u64;
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at).map_err(|_| "the download could not be unpacked".to_owned())?;
        let Some(name) = entry.enclosed_name() else {
            return Err("the download names a file outside itself".to_owned());
        };
        let target = work.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| format!("could not unpack: {e}"))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("could not unpack: {e}"))?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| format!("could not unpack: {e}"))?;
        let left = MOST_UNPACKED.saturating_sub(total);
        let copied =
            std::io::copy(&mut (&mut entry).take(left + 1), &mut out).map_err(|e| format!("could not unpack: {e}"))?;
        total += copied;
        if total > MOST_UNPACKED {
            return Err("the download is too large once unpacked".to_owned());
        }
    }
    Ok(())
}

/// The folder of the unpacked version that holds its program (the zip's top folder, or the zip
/// itself).
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn new_folder(work: &Path) -> Result<PathBuf, String> {
    let program = find_named(work, "SoftPresenter.exe", 3).ok_or("the download has no SoftPresenter.exe")?;
    program.parent().map(Path::to_path_buf).ok_or_else(|| "the download has no folder".to_owned())
}

/// The new version's program in the folder [`new_folder`] found.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn new_program(source: &Path) -> Result<PathBuf, String> {
    find_named(source, "SoftPresenter.exe", 0).ok_or_else(|| "the download has no SoftPresenter.exe".to_owned())
}

/// Every file in `folder` and the folders in it, as paths relative to it, in a steady order.
#[cfg_attr(not(windows), allow(dead_code))]
fn files_in(folder: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, at: &Path, into: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(root.join(at)) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let inside = at.join(entry.file_name());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => walk(root, &inside, into),
                Ok(kind) if kind.is_file() => into.push(inside),
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    walk(folder, Path::new(""), &mut files);
    files
}

/// What a Windows package has beside its program (scripts/windows-package.sh): the files at its
/// top, and the folders whose every file is the package's. Only these are taken out when a new
/// version no longer has them; nothing else in the program's folder is touched (the installer's
/// uninstall.exe, or anything a person put there).
const PACKAGE_FILES: [&str; 4] = ["ffmpeg.exe", "ffprobe.exe", "WebView2Loader.dll", "READ ME.txt"];
const PACKAGE_FOLDERS: [&str; 2] = ["Backgrounds", "Licences"];

/// Whether a Windows program's folder is the package's (or the installer's), with the files it
/// came with: WebView2's loader, which every package has, beside the program. A program copied
/// out on its own (onto the Desktop, say) is not, and nothing beside it is taken out.
#[cfg_attr(not(windows), allow(dead_code))]
fn package_folder(folder: &Path) -> bool {
    folder.join("WebView2Loader.dll").is_file()
}

/// Whether a file at `path` (relative to the program's folder) is one of the package's.
#[cfg_attr(not(windows), allow(dead_code))]
fn package_owned(path: &Path) -> bool {
    let parts: Vec<String> = path.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.as_slice() {
        [name] => PACKAGE_FILES.iter().any(|own| own.eq_ignore_ascii_case(name)),
        [folder, _, ..] => PACKAGE_FOLDERS.iter().any(|own| own.eq_ignore_ascii_case(folder)),
        [] => false,
    }
}

/// A relative path as Windows compares names: without regard to case, either slash.
#[cfg_attr(not(windows), allow(dead_code))]
fn compared(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Puts the unpacked version (`source`, the folder holding its program) in place of the one at
/// `exe`: every file of it goes into the program's folder, at the same place, the program renamed
/// to the running one's name, and, in a package's folder ([`package_folder`]), every file of the
/// package ([`package_owned`]) that the new version no longer has is taken out. Each file it
/// replaces or takes out is first set aside in `.update-old/` beside the program (a program that
/// ran can be renamed, not written over), and on any failure the files put in are taken out and
/// those set aside put back. What was set aside is deleted at the next start
/// ([`finish_previous`]).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn swap_in(source: &Path, exe: &Path) -> Result<(), String> {
    let folder = exe.parent().ok_or("the program has no folder")?;
    let program = exe.file_name().ok_or("the program has no name")?;
    let aside = folder.join(".update-old");
    let _ = std::fs::remove_dir_all(&aside);
    std::fs::create_dir_all(&aside).map_err(|e| format!("could not make room to set the old files aside: {e}"))?;
    let set_aside = |to: &Path| -> Result<(), String> {
        let kept = aside.join(to);
        let shown = to.display();
        if let Some(parent) = kept.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{shown} could not be set aside: {e}"))?;
        }
        std::fs::rename(folder.join(to), &kept).map_err(|e| format!("{shown} could not be set aside: {e}"))
    };
    // Each file of the new version, and where it goes.
    let files: Vec<(PathBuf, PathBuf)> = files_in(source)
        .into_iter()
        .map(|file| {
            let to = if file.file_name().is_some_and(|name| name.eq_ignore_ascii_case("SoftPresenter.exe"))
                && file.parent().is_some_and(|parent| parent.as_os_str().is_empty())
            {
                PathBuf::from(program)
            } else {
                file.clone()
            };
            (file, to)
        })
        .collect();
    let new: std::collections::HashSet<String> = files.iter().map(|(_, to)| compared(to)).collect();
    let package = package_folder(folder);
    // (where it is, whether a new file was put there, and whether an old one was set aside)
    let mut done: Vec<(PathBuf, bool, bool)> = Vec::new();
    let mut put_in = || -> Result<(), String> {
        // What the old version had and the new one doesn't, first.
        for file in if package { files_in(folder) } else { Vec::new() } {
            if package_owned(&file) && !new.contains(&compared(&file)) {
                set_aside(&file)?;
                done.push((file, false, true));
            }
        }
        for (file, to) in &files {
            let target = folder.join(to);
            let shown = to.display().to_string();
            let was_there = target.exists();
            if was_there {
                set_aside(to)?;
            } else if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{shown} could not be put in place: {e}"))?;
            }
            done.push((to.clone(), true, was_there));
            std::fs::copy(source.join(file), &target).map_err(|e| format!("{shown} could not be put in place: {e}"))?;
        }
        Ok(())
    };
    let outcome = put_in();
    if outcome.is_err() {
        // Back as it was: the new files out, the old ones in, last first.
        for (to, placed, was_there) in done.iter().rev() {
            let target = folder.join(to);
            if *placed {
                let _ = std::fs::remove_file(&target);
            }
            if *was_there {
                let _ = std::fs::rename(aside.join(to), &target);
            }
        }
        let _ = std::fs::remove_dir_all(&aside);
    }
    outcome
}

#[cfg_attr(not(windows), allow(dead_code))]
fn find_named(folder: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(folder).ok()?.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    let mut folders = Vec::new();
    for entry in entries {
        let path = entry.path();
        if path.is_file() && path.file_name().is_some_and(|got| got.eq_ignore_ascii_case(name)) {
            return Some(path);
        }
        if path.is_dir() {
            folders.push(path);
        }
    }
    if depth == 0 {
        return None;
    }
    folders.into_iter().find_map(|inside| find_named(&inside, name, depth - 1))
}

// ---------------------------------------------------------------------------------------------
// The next start

/// What the helper wrote of how it went.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Outcome {
    pub from: String,
    pub to: String,
    pub ok: bool,
    pub why: String,
}

/// At the next start: how the last install went (once: its file is deleted), and the copy it
/// replaced, kept until now, deleted (`X.app.old` beside a Mac app; on Windows `.update-old/`
/// beside the program, and the development updater's `SoftPresenter.old.exe`).
pub fn finish_previous(folder: &Path) -> Option<Outcome> {
    let result = result_file(folder);
    let outcome = std::fs::read_to_string(&result).ok().and_then(|text| serde_json::from_str::<Outcome>(&text).ok());
    let _ = std::fs::remove_file(&result);
    if let Ok(exe) = std::env::current_exe() {
        if cfg!(target_os = "macos") {
            if let Some(bundle) = mac_bundle(&exe) {
                let mut old = bundle.as_os_str().to_owned();
                old.push(".old");
                let _ = std::fs::remove_dir_all(PathBuf::from(old));
            }
        } else if cfg!(windows)
            && let Some(folder) = exe.parent()
        {
            let _ = std::fs::remove_dir_all(folder.join(".update-old"));
            let stem =
                exe.file_stem().map_or_else(|| "SoftPresenter".into(), |stem| stem.to_string_lossy().into_owned());
            let _ = std::fs::remove_file(exe.with_file_name(format!("{stem}.old.exe")));
        }
    }
    outcome
}

#[cfg(test)]
mod tests;
