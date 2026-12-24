//! Start SoftPresenter when this computer starts: Settings › About's switch, and
//! `sp settings set start_at_login=on|off`. The system opens the app when someone signs in.
//!
//! Each system has its own place for it. Turning it on adds one thing there, and turning it off
//! takes that one thing away, nothing else:
//! - a Mac: a launch agent, `~/Library/LaunchAgents/com.softpresenter.app.start-at-login.plist`,
//!   that opens the app (`/usr/bin/open` with the app's own folder) in each sign-in to the
//!   desktop. It works on every macOS the app runs on (11 and later); macOS 13's own way for an
//!   app to start at sign-in (`SMAppService`) needs code this crate doesn't allow;
//! - Windows: the value `SoftPresenter` under the user's
//!   `Software\Microsoft\Windows\CurrentVersion\Run` key: the program's path, in quotes. Task
//!   Manager's Startup apps can turn it off there; that counts as off, and turning it on here
//!   takes Task Manager's mark away too, as its own switch would;
//! - Linux: `softpresenter.desktop` in the desktop's autostart folder (`~/.config/autostart`, or
//!   under `$XDG_CONFIG_HOME`). One a desktop's own settings turned off (`Hidden=true`,
//!   `X-GNOME-Autostart-enabled=false`) counts as off.
//!
//! Whether it is on is read from the system each time, never remembered. A test copy (its own
//! data folder or socket) changes none of it, and nor does a copy run from somewhere it isn't
//! installed (a disk image, Downloads, a build folder), which the system would start from there.

use std::path::{Path, PathBuf};

use crate::i18n::t;

/// The launch agent's label, and its file's name without `.plist`.
pub const MAC_LABEL: &str = "com.softpresenter.app.start-at-login";
/// The user's key Windows starts programs from at sign-in.
#[cfg_attr(not(windows), allow(dead_code))]
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager's Startup apps marks a value of [`RUN_KEY`] it turned off.
#[cfg_attr(not(windows), allow(dead_code))]
pub const STARTUP_APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// The app's value under [`RUN_KEY`].
#[cfg_attr(not(windows), allow(dead_code))]
pub const RUN_VALUE: &str = "SoftPresenter";
/// The autostart file's name.
pub const DESKTOP_FILE: &str = "softpresenter.desktop";

/// Why this copy leaves the system as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A test copy: its own data folder or socket (or a test run of the program).
    TestCopy,
    /// Not run from where the app is installed: a disk image, Downloads, a build folder.
    NotInstalled,
}

impl Refusal {
    /// What a reply says (the replies stay in English).
    pub fn reply(self) -> &'static str {
        match self {
            Refusal::TestCopy => {
                "A test copy (one with its own data folder or socket) doesn't start with the computer."
            }
            Refusal::NotInstalled if cfg!(target_os = "macos") => {
                "Only SoftPresenter in Applications starts with the computer: move it there first."
            }
            Refusal::NotInstalled => {
                "Only SoftPresenter installed on this computer starts with it, not a copy run from elsewhere."
            }
        }
    }

    /// What Settings › About says under the switch, in the app's language.
    pub fn words(self) -> &'static str {
        match self {
            Refusal::TestCopy => {
                t("settings.start_at_login.test_copy", "Not in a test copy (one with its own data folder or socket)")
            }
            Refusal::NotInstalled if cfg!(target_os = "macos") => t(
                "settings.start_at_login.not_installed.mac",
                "Only SoftPresenter in Applications can start with the computer",
            ),
            Refusal::NotInstalled => t(
                "settings.start_at_login.not_installed",
                "Only SoftPresenter installed on this computer can start with it",
            ),
        }
    }
}

/// Why this copy may not turn it on or off, or none: asked once (the program and its variables
/// stay as they are while it runs, and the About page asks at every frame).
pub fn refusal() -> Option<Refusal> {
    static REFUSAL: std::sync::OnceLock<Option<Refusal>> = std::sync::OnceLock::new();
    *REFUSAL.get_or_init(refusal_now)
}

fn refusal_now() -> Option<Refusal> {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if cfg!(test) || set("SOFTPRESENTER_DATA") || set("SOFTPRESENTER_CONTROL_SOCKET") {
        return Some(Refusal::TestCopy);
    }
    let Some(program) = crate::cli_install::this_program() else { return Some(Refusal::NotInstalled) };
    let home = std::env::var("HOME").unwrap_or_default();
    let temp = std::env::temp_dir();
    let temp = if cfg!(windows) { temp } else { std::fs::canonicalize(&temp).unwrap_or(temp) };
    let installed = crate::cli_install::installed_place(
        &program.display().to_string(),
        &home,
        &temp.display().to_string(),
        cfg!(target_os = "macos"),
        cfg!(windows),
    );
    let started = if cfg!(target_os = "macos") { app_of(&program).is_some() } else { true };
    (!installed || !started).then_some(Refusal::NotInstalled)
}

/// Whether the system starts SoftPresenter at sign-in now, as the system has it.
pub fn is_on() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(mac_is_on(&home()?))
    }
    #[cfg(windows)]
    {
        Ok(windows_is_on())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(linux_is_on(&config_home()?))
    }
}

/// Turns it on or off for this copy, as [`refusal`] allows, and reads it back from the system.
pub fn set(on: bool) -> Result<bool, String> {
    if let Some(why) = refusal() {
        return Err(format!("{} Nothing was changed.", why.reply()));
    }
    let program = crate::cli_install::this_program().ok_or("SoftPresenter's own program could not be found.")?;
    #[cfg(target_os = "macos")]
    {
        let app = app_of(&program).ok_or_else(|| format!("{} Nothing was changed.", Refusal::NotInstalled.reply()))?;
        let home = home()?;
        if on { mac_on(&home, &app) } else { mac_off(&home).map(|_| ()) }?;
    }
    #[cfg(windows)]
    {
        if on { windows_on(&program) } else { windows_off().map(|_| ()) }?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let config = config_home()?;
        if on { linux_on(&config, &program) } else { linux_off(&config).map(|_| ()) }?;
    }
    is_on()
}

// ---------------------------------------------------------------------------------------------
// A Mac

/// The app a program is the program of (`…/SoftPresenter.app/Contents/MacOS/softpresenter`).
fn app_of(program: &Path) -> Option<PathBuf> {
    let macos = program.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|it| it == name);
    (named(macos, "MacOS") && named(contents, "Contents") && app.extension().is_some_and(|it| it == "app"))
        .then(|| app.to_path_buf())
}

#[cfg(target_os = "macos")]
fn home() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or_else(|| "This account's home folder is not known.".to_owned())
}

/// Where the launch agent is, under a home folder.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_agent(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents").join(format!("{MAC_LABEL}.plist"))
}

/// The launch agent that opens the app at each sign-in to the desktop (`Aqua`, not a remote
/// shell), as `open` would from the Finder.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn launch_agent(app: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>{MAC_LABEL}</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>/usr/bin/open</string>\n\
         \t\t<string>{}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         \t<key>LimitLoadToSessionType</key>\n\
         \t<string>Aqua</string>\n\
         \t<key>ProcessType</key>\n\
         \t<string>Interactive</string>\n\
         </dict>\n\
         </plist>\n",
        xml_text(&app.to_string_lossy())
    )
}

/// Text as it goes between a plist's tags.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_is_on(home: &Path) -> bool {
    mac_agent(home).is_file()
}

/// Writes the launch agent for the app (written again, for an app that moved).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_on(home: &Path, app: &Path) -> Result<(), String> {
    write_whole(&mac_agent(home), &launch_agent(app))
}

/// Removes the launch agent, and only it: true when it was there.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn mac_off(home: &Path) -> Result<bool, String> {
    remove_file(&mac_agent(home))
}

// ---------------------------------------------------------------------------------------------
// Windows

/// The program as the Run value starts it: its path in quotes, so spaces in it are kept.
#[cfg_attr(not(windows), allow(dead_code))]
fn run_value(program: &Path) -> String {
    format!("\"{}\"", program.display())
}

/// Whether Task Manager's mark on a Run value says it is turned off: its first byte odd (2 is
/// on, 3 off).
#[cfg_attr(not(windows), allow(dead_code))]
fn turned_off_in_task_manager(mark: Option<&[u8]>) -> bool {
    mark.and_then(|mark| mark.first()).is_some_and(|first| first & 1 == 1)
}

#[cfg(windows)]
fn windows_is_on() -> bool {
    let mark = sp_winapi::user_bytes(STARTUP_APPROVED_KEY, RUN_VALUE);
    sp_winapi::user_text(RUN_KEY, RUN_VALUE).is_some() && !turned_off_in_task_manager(mark.as_deref())
}

/// Sets the Run value, and takes away Task Manager's mark if it turned it off.
#[cfg(windows)]
fn windows_on(program: &Path) -> Result<(), String> {
    sp_winapi::set_user_text(RUN_KEY, RUN_VALUE, &run_value(program))?;
    if turned_off_in_task_manager(sp_winapi::user_bytes(STARTUP_APPROVED_KEY, RUN_VALUE).as_deref()) {
        sp_winapi::remove_user_value(STARTUP_APPROVED_KEY, RUN_VALUE)?;
    }
    Ok(())
}

/// Removes the Run value, and only it: true when it was there.
#[cfg(windows)]
fn windows_off() -> Result<bool, String> {
    sp_winapi::remove_user_value(RUN_KEY, RUN_VALUE)
}

// ---------------------------------------------------------------------------------------------
// Linux

/// The desktop's settings folder: `$XDG_CONFIG_HOME` when it is a whole path, else `~/.config`.
#[cfg(all(unix, not(target_os = "macos")))]
fn config_home() -> Result<PathBuf, String> {
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute());
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .ok_or_else(|| "This account's home folder is not known.".to_owned())
}

/// Where the autostart file is, under the desktop's settings folder.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn linux_entry(config: &Path) -> PathBuf {
    config.join("autostart").join(DESKTOP_FILE)
}

/// The autostart file that starts the program at sign-in.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn desktop_entry(program: &Path) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=SoftPresenter\n\
         Exec={}\n\
         Icon=softpresenter\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        exec_argument(&program.to_string_lossy())
    )
}

/// A program's path as a desktop file's `Exec` takes it: in quotes, with `"`, `` ` ``, `$` and
/// `\` escaped inside them, then each `\` doubled as a desktop file's text has it, and `%`
/// doubled so it isn't a field code.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn exec_argument(path: &str) -> String {
    let mut quoted = String::from("\"");
    for letter in path.chars() {
        if matches!(letter, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(letter);
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\").replace('%', "%%")
}

/// Whether an autostart file starts its program: not one a desktop's settings turned off.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn desktop_entry_starts(text: &str) -> bool {
    let off = |key: &str, value: &str| {
        text.lines().any(|line| {
            line.split_once('=').is_some_and(|(k, v)| k.trim() == key && v.trim().eq_ignore_ascii_case(value))
        })
    };
    !off("Hidden", "true") && !off("X-GNOME-Autostart-enabled", "false")
}

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn linux_is_on(config: &Path) -> bool {
    std::fs::read_to_string(linux_entry(config)).is_ok_and(|text| desktop_entry_starts(&text))
}

/// Writes the autostart file for the program (written again, so one turned off starts again).
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn linux_on(config: &Path, program: &Path) -> Result<(), String> {
    write_whole(&linux_entry(config), &desktop_entry(program))
}

/// Removes the autostart file, and only it: true when it was there.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
fn linux_off(config: &Path) -> Result<bool, String> {
    remove_file(&linux_entry(config))
}

// ---------------------------------------------------------------------------------------------
// Files

/// Writes a file whole: its folder made if it isn't there, the words written beside it and
/// renamed into place, so the system never reads half of one.
#[cfg_attr(windows, allow(dead_code))]
fn write_whole(file: &Path, text: &str) -> Result<(), String> {
    let folder = file.parent().ok_or("No folder for the file.")?;
    std::fs::create_dir_all(folder).map_err(|err| format!("{} could not be made: {err}", folder.display()))?;
    let name = file.file_name().ok_or("No name for the file.")?.to_string_lossy();
    let beside = folder.join(format!(".{name}.new"));
    std::fs::write(&beside, text).map_err(|err| format!("{} could not be written: {err}", beside.display()))?;
    std::fs::rename(&beside, file).map_err(|err| {
        let _ = std::fs::remove_file(&beside);
        format!("{} could not be written: {err}", file.display())
    })
}

/// Removes one file: true when it was there.
#[cfg_attr(windows, allow(dead_code))]
fn remove_file(file: &Path) -> Result<bool, String> {
    match std::fs::remove_file(file) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(format!("{} could not be removed: {err}", file.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, standing in for a home folder.
    fn temp_home(name: &str) -> PathBuf {
        let home = crate::test_folder::folder().join(format!("sp-start-at-login-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        home
    }

    /// Every file under a folder, by its path from there.
    fn files(folder: &Path) -> Vec<String> {
        let mut found = Vec::new();
        let mut folders = vec![folder.to_path_buf()];
        while let Some(at) = folders.pop() {
            for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    found.push(path.strip_prefix(folder).unwrap_or(&path).to_string_lossy().replace('\\', "/"));
                }
            }
        }
        found.sort();
        found
    }

    #[test]
    fn a_test_run_changes_nothing_on_the_system() {
        assert_eq!(refusal(), Some(Refusal::TestCopy));
        let refused = Err(format!("{} Nothing was changed.", Refusal::TestCopy.reply()));
        assert_eq!(set(true), refused);
        assert_eq!(set(false), refused);
    }

    #[test]
    fn the_app_is_found_from_its_program() {
        let app = app_of(Path::new("/Applications/SoftPresenter.app/Contents/MacOS/softpresenter"));
        assert_eq!(app.as_deref(), Some(Path::new("/Applications/SoftPresenter.app")));
        assert_eq!(app_of(Path::new("/Users/a/dev/target/release/softpresenter")), None);
        assert_eq!(app_of(Path::new("/Applications/SoftPresenter/Contents/MacOS/softpresenter")), None);
    }

    #[test]
    fn the_launch_agent_opens_the_app_at_each_sign_in() {
        let plist = launch_agent(Path::new("/Users/a b/Applications/Soft & <Presenter>.app"));
        assert!(plist.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist"), "{plist}");
        assert!(plist.contains("<key>Label</key>\n\t<string>com.softpresenter.app.start-at-login</string>"), "{plist}");
        assert!(
            plist.contains(
                "<array>\n\t\t<string>/usr/bin/open</string>\n\t\t<string>/Users/a b/Applications/Soft &amp; &lt;Presenter&gt;.app</string>\n\t</array>"
            ),
            "{plist}"
        );
        assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"), "{plist}");
        assert!(plist.contains("<key>LimitLoadToSessionType</key>\n\t<string>Aqua</string>"), "{plist}");
        assert!(plist.ends_with("</dict>\n</plist>\n"), "{plist}");
    }

    #[test]
    fn on_adds_the_launch_agent_and_off_takes_only_it_away() {
        let home = temp_home("mac");
        let agents = home.join("Library/LaunchAgents");
        std::fs::create_dir_all(&agents).expect("the folder");
        std::fs::write(agents.join("com.example.other.plist"), "another app's").expect("another app's agent");
        assert!(!mac_is_on(&home));
        mac_on(&home, Path::new("/Applications/SoftPresenter.app")).expect("on");
        assert!(mac_is_on(&home));
        assert_eq!(
            files(&home),
            [
                "Library/LaunchAgents/com.example.other.plist",
                "Library/LaunchAgents/com.softpresenter.app.start-at-login.plist"
            ]
        );
        // On again, for an app that moved: the one file, written again.
        mac_on(&home, Path::new("/Users/a/Applications/SoftPresenter.app")).expect("on again");
        let written = std::fs::read_to_string(mac_agent(&home)).expect("the agent");
        assert!(written.contains("<string>/Users/a/Applications/SoftPresenter.app</string>"), "{written}");
        assert_eq!(files(&home).len(), 2, "{:?}", files(&home));
        assert_eq!(mac_off(&home), Ok(true));
        assert!(!mac_is_on(&home));
        assert_eq!(files(&home), ["Library/LaunchAgents/com.example.other.plist"], "only its own file goes");
        assert_eq!(mac_off(&home), Ok(false), "off again: nothing there");
        std::fs::remove_dir_all(&home).expect("the test's folder");
    }

    #[test]
    fn the_run_value_is_the_program_in_quotes() {
        let program = Path::new(r"C:\Users\Office PC\AppData\Local\Programs\SoftPresenter\softpresenter.exe");
        assert_eq!(
            run_value(program),
            r#""C:\Users\Office PC\AppData\Local\Programs\SoftPresenter\softpresenter.exe""#
        );
    }

    #[test]
    fn task_managers_mark_turns_it_off_when_odd() {
        assert!(!turned_off_in_task_manager(None));
        assert!(!turned_off_in_task_manager(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!turned_off_in_task_manager(Some(&[6, 0, 0, 0])));
        assert!(turned_off_in_task_manager(Some(&[3, 0, 0, 0, 0x2a, 0x1b, 0, 0, 0, 0, 0, 0])));
        assert!(!turned_off_in_task_manager(Some(&[])));
    }

    #[test]
    fn the_desktop_entry_starts_the_program() {
        let entry = desktop_entry(Path::new("/usr/bin/softpresenter"));
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\nName=SoftPresenter\n"), "{entry}");
        assert!(entry.contains("\nExec=\"/usr/bin/softpresenter\"\n"), "{entry}");
        assert!(entry.contains("\nX-GNOME-Autostart-enabled=true\n"), "{entry}");
        assert!(desktop_entry_starts(&entry));
        // A path with the letters an Exec line escapes.
        assert_eq!(exec_argument("/opt/my $app/100%/a\"b"), "\"/opt/my \\\\$app/100%%/a\\\\\"b\"");
        assert_eq!(exec_argument(r"/opt/back\slash"), r#""/opt/back\\\\slash""#);
    }

    #[test]
    fn a_desktop_entry_turned_off_by_the_desktop_is_off() {
        let entry = desktop_entry(Path::new("/usr/bin/softpresenter"));
        assert!(!desktop_entry_starts(
            &entry.replace("X-GNOME-Autostart-enabled=true", "X-GNOME-Autostart-enabled=false")
        ));
        assert!(!desktop_entry_starts(&format!("{entry}Hidden=true\n")));
        assert!(desktop_entry_starts(&format!("{entry}Hidden=false\n")));
    }

    #[test]
    fn on_adds_the_autostart_file_and_off_takes_only_it_away() {
        let config = temp_home("linux");
        let autostart = config.join("autostart");
        std::fs::create_dir_all(&autostart).expect("the folder");
        std::fs::write(autostart.join("other.desktop"), "[Desktop Entry]\n").expect("another program's");
        assert!(!linux_is_on(&config));
        linux_on(&config, Path::new("/usr/bin/softpresenter")).expect("on");
        assert!(linux_is_on(&config));
        assert_eq!(files(&config), ["autostart/other.desktop", "autostart/softpresenter.desktop"]);
        // Turned off by the desktop's settings: off, and on again here starts it again.
        let file = linux_entry(&config);
        let text = std::fs::read_to_string(&file).expect("the file");
        std::fs::write(&file, text.replace("enabled=true", "enabled=false")).expect("turned off");
        assert!(!linux_is_on(&config));
        linux_on(&config, Path::new("/usr/bin/softpresenter")).expect("on again");
        assert!(linux_is_on(&config));
        assert_eq!(linux_off(&config), Ok(true));
        assert!(!linux_is_on(&config));
        assert_eq!(files(&config), ["autostart/other.desktop"], "only its own file goes");
        assert_eq!(linux_off(&config), Ok(false));
        std::fs::remove_dir_all(&config).expect("the test's folder");
    }

    #[test]
    fn on_makes_the_folder_when_there_is_none() {
        let home = temp_home("fresh");
        mac_on(&home, Path::new("/Applications/SoftPresenter.app")).expect("on");
        linux_on(&home, Path::new("/usr/bin/softpresenter")).expect("on");
        assert_eq!(
            files(&home),
            ["Library/LaunchAgents/com.softpresenter.app.start-at-login.plist", "autostart/softpresenter.desktop"]
        );
        std::fs::remove_dir_all(&home).expect("the test's folder");
    }

    /// On this computer's own system, for the real-machine check (never in a usual run): turns
    /// it on and off as `set` does. Run by hand with `--ignored`, after checking the system has
    /// none of it; `SP_START_AT_LOGIN_STEP=on`, then `off`, stops between them so what the system
    /// shows can be looked at; with neither, on then off at once (on Windows with Task Manager's
    /// mark tried too).
    #[test]
    #[ignore = "changes this computer's sign-in items; run by hand on a test machine"]
    fn on_this_computer_on_then_off() {
        let step = std::env::var("SP_START_AT_LOGIN_STEP").unwrap_or_default();
        let (on, off) = (step != "off", step != "on");
        let program = crate::cli_install::this_program().expect("this program");
        #[cfg(target_os = "macos")]
        {
            let home = home().expect("home");
            let agent = mac_agent(&home);
            if on {
                assert!(!mac_is_on(&home), "there is one already: {}", agent.display());
                mac_on(&home, &program).expect("on");
                assert!(mac_is_on(&home));
                eprintln!("on: {}\n{}", agent.display(), std::fs::read_to_string(&agent).unwrap_or_default());
            }
            if off {
                assert!(mac_is_on(&home), "none to take away");
                assert_eq!(mac_off(&home), Ok(true));
                assert!(!mac_is_on(&home));
                eprintln!("off: {} is gone", agent.display());
            }
        }
        #[cfg(windows)]
        {
            if on {
                assert!(sp_winapi::user_text(RUN_KEY, RUN_VALUE).is_none(), "there is one already");
                assert!(sp_winapi::user_bytes(STARTUP_APPROVED_KEY, RUN_VALUE).is_none(), "Task Manager has one");
                windows_on(&program).expect("on");
                assert!(windows_is_on());
                eprintln!("on: {}", sp_winapi::user_text(RUN_KEY, RUN_VALUE).unwrap_or_default());
            }
            if on && off {
                // Turned off in Task Manager: off; on again here takes its mark away.
                let marked = std::process::Command::new("reg")
                    .args(["add", &format!(r"HKCU\{STARTUP_APPROVED_KEY}"), "/v", RUN_VALUE, "/t", "REG_BINARY"])
                    .args(["/d", "030000000000000000000000", "/f"])
                    .status()
                    .expect("reg");
                assert!(marked.success());
                assert!(!windows_is_on(), "turned off in Task Manager");
                windows_on(&program).expect("on again");
                assert!(windows_is_on());
                assert!(sp_winapi::user_bytes(STARTUP_APPROVED_KEY, RUN_VALUE).is_none(), "the mark is gone");
                eprintln!("Task Manager's off mark: read as off, and taken away by on");
            }
            if off {
                assert!(windows_is_on(), "none to take away");
                assert_eq!(windows_off(), Ok(true));
                assert!(!windows_is_on());
                assert!(sp_winapi::user_text(RUN_KEY, RUN_VALUE).is_none());
                eprintln!("off: the Run value is gone");
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let config = config_home().expect("config");
            if on {
                assert!(!linux_is_on(&config), "there is one already");
                linux_on(&config, &program).expect("on");
                assert!(linux_is_on(&config));
            }
            if off {
                assert_eq!(linux_off(&config), Ok(true));
                assert!(!linux_is_on(&config));
            }
        }
    }
}
