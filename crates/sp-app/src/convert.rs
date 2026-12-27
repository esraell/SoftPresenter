//! Presentation files from other programs turned into a PDF by an app on this Mac that can
//! open them, so their slides come in as pictures that look exactly as that app draws them (the
//! "As Pictures" way of bringing a presentation in; the other way reads a `.pptx` directly, see
//! [`crate::pptx`]). Which apps are tried, in order, depends on the kind of file: a `.pptx`
//! (or `.ppt`, `.pps`, `.ppsx`, `.potx`) goes to the apps that open those, a `.key` to the one that does,
//! an `.odp` to the ones that open OpenDocument.
//!
//! Two of the three are asked through AppleScript, which macOS lets SoftPresenter do once the
//! person allows it (it asks the first time). They are started with `launch` (hidden, with no
//! window and not brought to the front) and never `activate`d; the file is opened and exported
//! without a window being shown where the app allows it. The third is run headless. An app
//! SoftPresenter started is quit again afterwards; one that was already open is left alone. Each
//! attempt gets two minutes (five on Windows, where saving a long deck takes longer).
//!
//! The exporting app exists twice: an older one and a newer one, which a Mac can have side by
//! side, and both answer to one name. So neither is found or asked by name, only by the bundle id
//! that tells them apart ([`Program::exporter_id`]): the id is what the app's own Info.plist
//! says, and scripts speak to `application id "…"`. The older one is asked first, because it is
//! the one these scripts were tried on; the newer one is asked where the older isn't installed, or
//! couldn't make the pictures.
//!
//! On Windows the saving app is asked through Windows PowerShell instead (its own automation,
//! opened read-only and without a window, hidden slides left out, saved as a PDF and closed), and
//! the headless app is run the same way as on a Mac; their PDFs are drawn by Windows' own PDF
//! reader (`sp_video::pdf_draw`).
//!
//! What the person is told never names an app: the apps are named here, in code, only because
//! they have to be started by the names they are installed under.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};

/// An app that can turn presentations into PDFs, by how it is asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    /// Asked by script to open the file and save a PDF in its own folder.
    ScriptSaves,
    /// Asked by script to open the file and export a PDF where it is told.
    ScriptExports,
    /// The newer app of the same name, asked the same way.
    ScriptExportsNewer,
    /// Run without a window, to convert the file.
    Headless,
}

impl Program {
    /// Where the app is when it is installed.
    #[cfg(target_os = "macos")]
    fn app(self) -> Option<PathBuf> {
        let mut folders = vec![PathBuf::from("/Applications")];
        folders.extend(std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications")));
        let name = match self {
            Program::ScriptSaves => "Microsoft PowerPoint.app",
            Program::ScriptExports | Program::ScriptExportsNewer => {
                return exporter_in(&folders, self.exporter_id()?, bundle_id);
            }
            Program::Headless => "LibreOffice.app",
        };
        folders.iter().map(|folder| folder.join(name)).find(|app| app.exists())
    }

    /// Where the app's program is when it is installed: the saving one where Windows' own list
    /// of programs says, or where it installs by default; the headless one in Program Files.
    #[cfg(windows)]
    fn app(self) -> Option<PathBuf> {
        let program_files = |name: &str| {
            ["ProgramFiles", "ProgramFiles(x86)"]
                .iter()
                .filter_map(std::env::var_os)
                .map(|root| PathBuf::from(root).join(name))
                .find(|place| place.is_file())
        };
        match self {
            Program::ScriptSaves => registered("POWERPNT.EXE")
                .or_else(|| program_files(r"Microsoft Office\root\Office16\POWERPNT.EXE"))
                .or_else(|| program_files(r"Microsoft Office\Office16\POWERPNT.EXE")),
            Program::Headless => program_files(r"LibreOffice\program\soffice.exe"),
            Program::ScriptExports | Program::ScriptExportsNewer => None,
        }
    }

    /// The headless app, where Linux packages put it; the others don't run there.
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    fn app(self) -> Option<PathBuf> {
        match self {
            Program::Headless => ["/usr/bin/soffice", "/usr/bin/libreoffice", "/usr/local/bin/soffice"]
                .iter()
                .map(PathBuf::from)
                .find(|place| place.is_file()),
            Program::ScriptSaves | Program::ScriptExports | Program::ScriptExportsNewer => None,
        }
    }

    /// The bundle id of an exporting app: the one sure way to tell the two of that name apart.
    /// These are the only ids a script is ever given.
    fn exporter_id(self) -> Option<&'static str> {
        match self {
            Program::ScriptExports => Some("com.apple.iWork.Keynote"),
            Program::ScriptExportsNewer => Some("com.apple.Keynote"),
            Program::ScriptSaves | Program::Headless => None,
        }
    }

    /// The name the app runs under, for asking whether it is running. The exporting apps are asked
    /// about by their id instead ([`Program::running`]).
    fn process(self) -> &'static str {
        match self {
            Program::ScriptSaves if cfg!(windows) => "POWERPNT.EXE",
            Program::ScriptSaves => "Microsoft PowerPoint",
            Program::ScriptExports | Program::ScriptExportsNewer => EXPORTERS_NAME,
            Program::Headless if cfg!(windows) => "soffice.bin",
            Program::Headless => "soffice",
        }
    }

    /// Whether the program is running now. An exporting app is asked about by its id, since a
    /// process name can't say which of the two it is; when that can't be told, it counts as
    /// running, so an app the person may have open is never quit.
    #[cfg(not(windows))]
    fn running(self) -> bool {
        if let Some(id) = self.exporter_id() {
            let script = format!("if application id \"{id}\" is not running then error \"{NOT_RUNNING}\"");
            let said = run_for(osascript(&script, &[]), Duration::from_secs(15));
            return !said.is_err_and(|said| said.contains(NOT_RUNNING));
        }
        Command::new("/usr/bin/pgrep")
            .args(["-x", self.process()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[cfg(windows)]
    fn running(self) -> bool {
        let mut command = windows_tool("tasklist.exe");
        command.args(["/FI", &format!("IMAGENAME eq {}", self.process()), "/NH", "/FO", "CSV"]);
        command.output().is_ok_and(|out| {
            String::from_utf8_lossy(&out.stdout).to_lowercase().contains(&self.process().to_lowercase())
        })
    }

    /// Asks a program SoftPresenter started to quit, when its script didn't get to (it was
    /// stopped for taking too long, or failed part way).
    fn quit(self) {
        #[cfg(any(target_os = "macos", windows))]
        if self != Program::Headless {
            #[cfg(target_os = "macos")]
            {
                let app = match self.exporter_id() {
                    Some(id) => format!("application id \"{id}\""),
                    None => format!("application \"{}\"", self.process()),
                };
                let script = format!("tell {app} to quit");
                let _ = run_for(osascript(&script, &[]), Duration::from_secs(15));
            }
            #[cfg(windows)]
            {
                let mut command = windows_tool("taskkill.exe");
                command.args(["/IM", self.process()]);
                let _ = run_for(command, Duration::from_secs(15));
            }
        }
        // Elsewhere only the headless app runs, and it quits by itself.
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = self;
    }

    /// Installed, on a system whose PDFs SoftPresenter can draw (not Linux yet).
    fn installed(self) -> bool {
        // Testing aid: SOFTPRESENTER_HIDE_PICTURE_APPS=1 behaves as on a computer where no app can
        // open a presentation to draw it (what New Slides and an import's notice then say).
        DRAWS_PDFS && !crate::testing_aids::set("SOFTPRESENTER_HIDE_PICTURE_APPS") && self.app().is_some()
    }
}

/// What both exporting apps are called: their files' names start with it, whatever follows.
const EXPORTERS_NAME: &str = "Keynote";

/// What the script says when the app it asks about isn't running.
#[cfg(not(windows))]
const NOT_RUNNING: &str = "softpresenter-not-running";

/// The app in `folders` whose bundle id is `id`, among those named like the exporting apps.
/// `id_of` reads an app's id.
#[cfg(any(target_os = "macos", test))]
fn exporter_in(folders: &[PathBuf], id: &str, id_of: impl Fn(&Path) -> Option<String>) -> Option<PathBuf> {
    folders.iter().find_map(|folder| {
        let mut apps: Vec<PathBuf> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.starts_with(EXPORTERS_NAME) && name.ends_with(".app")
            })
            .map(|entry| entry.path())
            .collect();
        apps.sort();
        apps.into_iter().find(|app| id_of(app).as_deref() == Some(id))
    })
}

/// The bundle id an app's own Info.plist gives.
#[cfg(target_os = "macos")]
fn bundle_id(app: &Path) -> Option<String> {
    let mut command = Command::new("/usr/libexec/PlistBuddy");
    command.args(["-c", "Print :CFBundleIdentifier"]).arg(app.join("Contents/Info.plist")).stdin(Stdio::null());
    let out = command.output().ok().filter(|out| out.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// One of Windows' own programs, from its own folder, with no console window.
#[cfg(windows)]
pub(crate) fn windows_tool(name: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut command = Command::new(root.join("System32").join(name));
    command.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    command
}

/// Where Windows' own list of installed programs ("App Paths") says a program is.
#[cfg(windows)]
fn registered(program: &str) -> Option<PathBuf> {
    let key = format!(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{program}");
    let mut command = windows_tool("reg.exe");
    command.args(["query", &key, "/ve"]);
    let out = command.output().ok().filter(|out| out.status.success())?;
    path_from_reg(&String::from_utf8_lossy(&out.stdout))
}

/// The path in what `reg query … /ve` prints: "(Default)    REG_SZ    C:\…\POWERPNT.EXE".
#[cfg(any(windows, test))]
fn path_from_reg(printed: &str) -> Option<PathBuf> {
    let line = printed.lines().find(|line| line.contains("REG_SZ") || line.contains("REG_EXPAND_SZ"))?;
    let (_, value) = line.split_once("REG_SZ").or_else(|| line.split_once("REG_EXPAND_SZ"))?;
    let value = value.trim().trim_matches('"');
    let path = PathBuf::from(value);
    (!value.is_empty() && (cfg!(test) || path.is_file())).then_some(path)
}

/// How long one program gets to make the PDF. Windows' saving app takes about a second and a
/// half a slide on an ordinary office PC (20 slides: 45 seconds, starting it included), so a long
/// deck gets longer there.
const TIME_ALLOWED: Duration = Duration::from_secs(if cfg!(windows) { 300 } else { 120 });

/// The programs that can open a presentation file, best first.
pub fn programs_for(path: &Path) -> &'static [Program] {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        // The exporting ones first, the older before the newer: the older has been tried and
        // works. The one that saves is asked when neither is there, until it has been tried.
        "pptx" | "ppt" | "pps" | "ppsx" | "potx" => {
            &[Program::ScriptExports, Program::ScriptExportsNewer, Program::ScriptSaves, Program::Headless]
        }
        // A file saved by the newer app may be more than the older one can open: then the newer
        // one is asked.
        // One that may hold macros: never by the app that could run them, but on Windows, where it
        // is told not to. The others know nothing of them, or leave them alone.
        "pptm" | "ppsm" if cfg!(windows) => &[Program::ScriptSaves, Program::Headless],
        "pptm" | "ppsm" => &[Program::ScriptExports, Program::ScriptExportsNewer, Program::Headless],
        "key" => &[Program::ScriptExports, Program::ScriptExportsNewer],
        "odp" => &[Program::Headless, Program::ScriptSaves],
        _ => &[],
    }
}

/// Whether SoftPresenter can make slides of a PDF's pages here (not on Linux yet). An app's way to
/// pictures goes through a PDF too.
pub const DRAWS_PDFS: bool = cfg!(any(target_os = "macos", windows));

/// Testing aid: SOFTPRESENTER_PRETEND_PICTURE_APPS=<folder of pictures> behaves as on a computer
/// whose apps draw every kind of presentation file, on any system: no app is asked, and the
/// pictures in that folder are what "the app" drew.
pub fn pretend_drawn() -> Option<PathBuf> {
    crate::testing_aids::var_os("SOFTPRESENTER_PRETEND_PICTURE_APPS").map(PathBuf::from)
}

/// Whether an app on this computer can draw this presentation file. It looks at the disk (and
/// asks Windows' list of programs, or an app for its id): not from the code that draws the window.
pub fn draws(path: &Path) -> bool {
    pretend_drawn().is_some() || programs_for(path).iter().any(|program| program.installed())
}

/// What this computer can make pictures of, by the kind of file ([`crate::deck::kind_of`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanDraw {
    /// `.pptx`, `.ppsx`, `.ppt` and those like them: the same apps open them all (but for one
    /// with macros: what can't be drawn then is said when it is chosen).
    pub pptx: bool,
    pub key: bool,
    pub odp: bool,
    pub pdf: bool,
}

impl CanDraw {
    /// Looks at this computer; as slow as [`draws`].
    fn look() -> CanDraw {
        let draws = |name: &str| draws(Path::new(name));
        CanDraw { pptx: draws("a.pptx"), key: draws("a.key"), odp: draws("a.odp"), pdf: DRAWS_PDFS }
    }

    /// Whether no app here draws any presentation file.
    pub fn no_app(self) -> bool {
        !(self.pptx || self.key || self.odp)
    }

    /// The endings no app here draws, where one draws others.
    pub fn others(self) -> Vec<&'static str> {
        let kinds = [(self.pptx, ".pptx, .ppt"), (self.key, ".key"), (self.odp, ".odp")];
        kinds.into_iter().filter(|(drawn, _)| !drawn && !self.no_app()).map(|(_, ending)| ending).collect()
    }
}

/// What this computer can draw, looked at once, on a thread, while a window that says it is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn(Option<std::sync::Arc<std::sync::OnceLock<CanDraw>>>);

impl Drawn {
    /// What was found: `None` until it is. The first call starts looking, and calls `wake` once
    /// it is known. (The tests look at no computer: what one can draw is given them.)
    pub fn now(&mut self, wake: impl FnOnce() + Send + 'static) -> Option<CanDraw> {
        if self.0.is_none() {
            let found = std::sync::Arc::new(std::sync::OnceLock::new());
            self.0 = Some(found.clone());
            if !cfg!(test) {
                let look = move || {
                    let _ = found.set(CanDraw::look());
                    wake();
                };
                let _ = std::thread::Builder::new().name("picture apps".to_owned()).spawn(look);
            }
        }
        self.0.as_ref()?.get().copied()
    }

    #[cfg(test)]
    pub fn known(can: CanDraw) -> Drawn {
        Drawn(Some(std::sync::Arc::new(std::sync::OnceLock::from(can))))
    }
}

/// What to say when no app on this computer can open the file to draw it, in plain words.
pub fn none_installed(path: &Path) -> String {
    none_installed_where(path, DRAWS_PDFS)
}

/// The same, on a computer where a PDF can be made into slides (`pdfs`), or can't.
fn none_installed_where(path: &Path, pdfs: bool) -> String {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let ending = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let quoted = crate::i18n::quoted(&name);
    let args: &[(&str, &str)] = &[("ending", &ending), ("name", &quoted)];
    match (crate::deck::reads_as_slides(path), pdfs) {
        (true, true) => tf(
            "notices.convert.no_app_pptx",
            "No app on this computer can open {ending} files to draw them, so {name} can\u{2019}t come in as pictures. Bring it in as slides instead (it needs no app), or export it as a PDF and drop that here.",
            args,
        ),
        (false, true) => tf(
            "notices.convert.no_app",
            "No app on this computer can open {ending} files to draw them, so {name} can\u{2019}t come in as pictures. Saved as .pptx it could come in as slides, or export it as a PDF and drop that here.",
            args,
        ),
        (true, false) => tf(
            "notices.convert.no_app_pptx_no_pdf",
            "This computer can\u{2019}t draw {ending} files, so {name} can\u{2019}t come in as pictures. Bring it in as slides instead, or save its slides as pictures where it was made and import those.",
            args,
        ),
        (false, false) => tf(
            "notices.convert.no_app_no_pdf",
            "This computer can\u{2019}t draw {ending} files, so {name} can\u{2019}t come in. Save it as .pptx where it was made and it comes in as slides, or save its slides as pictures and import those.",
            args,
        ),
    }
}

/// What the notice of a presentation that didn't come in whole as slides adds where no app here can
/// draw it: how to have it just as it looked all the same.
pub fn looks_same_words(pdfs: bool) -> &'static str {
    if pdfs {
        t(
            "notices.convert.looks_same_pdf",
            "To have it exactly as it looked, save it as a PDF where it was made and import the PDF.",
        )
    } else {
        t(
            "notices.convert.looks_same_pictures",
            "To have it exactly as it looked, save its slides as pictures where it was made and import those.",
        )
    }
}

/// Turns a presentation file into a PDF in `folder`, with the installed program best for it,
/// trying the next when one fails. Returns the PDF and the program that made it.
pub fn to_pdf(path: &Path, folder: &Path) -> Result<(PathBuf, Program), String> {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let full = plain(&path.canonicalize().map_err(|e| {
        tf(
            "notices.import.not_found",
            "{name} could not be found ({error}).",
            &[("name", &name), ("error", &e.to_string())],
        )
    })?);
    std::fs::create_dir_all(folder).map_err(|e| {
        tf(
            "notices.convert.no_work_folder",
            "Could not make a folder to work in: {error}",
            &[("error", &e.to_string())],
        )
    })?;
    let mut problems = Vec::new();
    for program in programs_for(path).iter().copied().filter(|p| p.installed()) {
        let was_running = program.running();
        let made = match (program, program.exporter_id()) {
            (_, Some(id)) => by_exporting(id, &full, folder),
            (Program::Headless, None) => by_headless(&full, folder),
            _ if cfg!(windows) => by_saving_on_windows(&full, folder),
            _ => by_saving(&full),
        };
        match made {
            Ok(pdf) if pdf.is_file() => return Ok((pdf, program)),
            Ok(_) => problems.push(t("notices.convert.no_pdf", "it made no PDF").to_owned()),
            Err(problem) => problems.push(problem),
        }
        // A program this started stays out of the way: closed again if it didn't close itself.
        if !was_running && program.running() {
            program.quit();
        }
    }
    if problems.is_empty() {
        return Err(none_installed(path));
    }
    Err(tf(
        "notices.convert.not_drawn",
        "{name} could not be drawn as pictures (the app that opened it said: {said}). Export it as a PDF and drop that here.",
        &[("name", &name), ("said", &problems.join("; "))],
    ))
}

/// The script the exporting app with this bundle id gets: open, export as a PDF (skipped slides
/// left out, as in the show), close. The file names go to it as arguments, never into its text:
/// only the id is written in, one of the two [`Program::exporter_id`] knows.
///
/// What `open` gives back is never used: for a file it converts (a `.pptx`), that is not the
/// document it made, and exporting it made the app quit with an error. Instead the documents open
/// before are noted, and the one that appears after (the one named after the file, if several
/// do) is exported and closed. A document the person had open is never exported or closed.
fn exporting_script(id: &'static str) -> String {
    const SCRIPT: &str = r#"on run argv
    set inFile to POSIX file (item 1 of argv)
    set outFile to POSIX file (item 2 of argv)
    set baseName to item 3 of argv
    set wasOpen to application id "EXPORTER" is running
    if not wasOpen then launch application id "EXPORTER"
    tell application id "EXPORTER"
        set openBefore to id of every document
        open inFile
        set newId to missing value
        repeat 500 times
            set openNow to id of every document
            repeat with place from 1 to count of openNow
                set docId to item place of openNow
                if openBefore does not contain {docId} then
                    if newId is missing value or (name of document id docId) starts with baseName then set newId to docId
                end if
            end repeat
            if newId is not missing value then exit repeat
            delay 0.2
        end repeat
        if newId is missing value then error "The file didn't open (if it is open there already, close it and try again)."
        set theDocument to document id newId
        export theDocument to outFile as PDF
        close theDocument saving no
    end tell
    if not wasOpen then tell application id "EXPORTER" to quit
end run"#;
    SCRIPT.replace("EXPORTER", id)
}

/// The exporting app with this bundle id, asked by [`exporting_script`].
fn by_exporting(id: &'static str, path: &Path, folder: &Path) -> Result<PathBuf, String> {
    let pdf = folder.join("slides.pdf");
    // What another app left half made is never taken for this one's.
    if pdf.exists() {
        std::fs::remove_file(&pdf).map_err(|e| e.to_string())?;
    }
    // The file's name without its ending, to tell its document from others that open at once.
    let stem = Path::new(path.file_stem().unwrap_or_default());
    run_script(&exporting_script(id), &[path, &pdf, stem])?;
    Ok(pdf)
}

/// The saving app: open, save as a PDF, close. It may only write inside its own folder
/// without asking the person, so the PDF is made there and read from there.
fn by_saving(path: &Path) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or(t("notices.convert.no_home", "no home folder"))?;
    let folder =
        PathBuf::from(home).join("Library/Containers/com.microsoft.Powerpoint/Data/Library/Caches/SoftPresenter");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let pdf = folder.join(format!("{}.pdf", sp_model::Uuid::new_v4()));
    let script = r#"on run argv
    set inFile to POSIX file (item 1 of argv)
    set outFile to (item 2 of argv)
    set wasOpen to application "Microsoft PowerPoint" is running
    if not wasOpen then launch application "Microsoft PowerPoint"
    tell application "Microsoft PowerPoint"
        open inFile
        set thePresentation to active presentation
        save thePresentation in outFile as save as PDF
        close thePresentation saving no
    end tell
    if not wasOpen then tell application "Microsoft PowerPoint" to quit
end run"#;
    run_script(script, &[path, &pdf])?;
    Ok(pdf)
}

/// The saving app on Windows, asked through its own automation from Windows PowerShell: the file
/// opened read-only and without a window, its macros off, its hidden slides left out (in that copy, never the
/// file), saved as a PDF in `folder`, closed. The app is quit again only if it wasn't running and
/// has nothing else open. The paths go to the script in environment variables, never its text.
#[cfg(windows)]
fn by_saving_on_windows(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
try {
  $wasRunning = [bool](Get-Process -Name POWERPNT -ErrorAction SilentlyContinue)
  $app = New-Object -ComObject PowerPoint.Application
  $macros = $app.AutomationSecurity
  try {
    # 3: no macro in a file opened from here runs, nor is anything asked about them.
    $app.AutomationSecurity = 3
    # Open(FileName, ReadOnly, Untitled, WithWindow): read-only, keeping its name, no window.
    $presentation = $app.Presentations.Open($env:SP_PPT_IN, -1, 0, 0)
    try {
      for ($at = $presentation.Slides.Count; $at -ge 1; $at--) {
        $slide = $presentation.Slides.Item($at)
        if ($slide.SlideShowTransition.Hidden -eq -1) { $slide.Delete() }
      }
      if ($presentation.Slides.Count -eq 0) { throw 'every slide in it is hidden' }
      # 32: save as PDF.
      $presentation.SaveAs($env:SP_PPT_OUT, 32)
    } finally {
      $presentation.Close()
    }
  } finally {
    $app.AutomationSecurity = $macros
    if (-not $wasRunning -and $app.Presentations.Count -eq 0) { $app.Quit() }
    [void][Runtime.InteropServices.Marshal]::ReleaseComObject($app)
  }
} catch {
  [Console]::Error.WriteLine($_.Exception.Message)
  exit 1
}
"#;
    let pdf = folder.join("slides.pdf");
    let mut command = sp_video::powershell(SCRIPT)?;
    command.env("SP_PPT_IN", path).env("SP_PPT_OUT", &pdf);
    run(command)?;
    Ok(pdf)
}

#[cfg(not(windows))]
fn by_saving_on_windows(_path: &Path, _folder: &Path) -> Result<PathBuf, String> {
    Err(t("notices.convert.windows_only", "it runs on Windows only").to_owned())
}

/// A path as people, windows and other programs write it: on Windows without the `\\?\` that
/// `canonicalize` puts in front (see [`usual`]).
pub fn plain(path: &Path) -> PathBuf {
    let usual = if cfg!(windows) { path.to_str().and_then(usual) } else { None };
    usual.map_or_else(|| path.to_path_buf(), PathBuf::from)
}

/// The usual way to write a Windows path given in the long form (`\\?\C:\a.png` is `C:\a.png`,
/// `\\?\UNC\server\share` is `\\server\share`). `None` for one that isn't in that form, or that
/// only that form can name: a very long one, or one with a name ending in a dot or a space.
fn usual(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    let short = match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None if rest.as_bytes().get(1..3) == Some(br":\") => rest.to_owned(),
        None => return None,
    };
    let named = !short.split('\\').any(|name| name.ends_with(['.', ' ']));
    (named && short.encode_utf16().count() < 260).then_some(short)
}

/// The headless app, without a window.
fn by_headless(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    let app = Program::Headless.app().ok_or(t("notices.convert.not_installed", "it isn't installed"))?;
    let soffice = if cfg!(target_os = "macos") { app.join("Contents/MacOS/soffice") } else { app };
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new(soffice);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"]).arg(folder).arg(path);
    run(command)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(folder.join(format!("{stem}.pdf")))
}

fn run_script(script: &str, paths: &[&Path]) -> Result<(), String> {
    run(osascript(script, paths))
}

fn osascript(script: &str, paths: &[&Path]) -> Command {
    let mut command = Command::new("/usr/bin/osascript");
    command.arg("-e").arg(script);
    for path in paths {
        command.arg(path);
    }
    command
}

/// Runs a program for at most [`TIME_ALLOWED`], and says in plain words why it failed.
fn run(command: Command) -> Result<(), String> {
    run_for(command, TIME_ALLOWED)
}

/// Runs a program for at most `allowed`, and says in plain words why it failed.
fn run_for(mut command: Command, allowed: Duration) -> Result<(), String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| {
        tf("notices.convert.not_started", "could not be started ({error})", &[("error", &e.to_string())])
    })?;
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut said = String::new();
        if let Some(stderr) = stderr.as_mut() {
            use std::io::Read;
            let _ = stderr.take(16 * 1024).read_to_string(&mut said);
        }
        said
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() > allowed => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(t("notices.convert.too_long", "it took too long").to_owned());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let said = reader.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    // macOS refuses with -1743 until the person allows SoftPresenter to control the program.
    if said.contains("-1743") || said.contains("Not authorized") {
        return Err(t(
            "notices.convert.not_allowed",
            "SoftPresenter isn't allowed to use it yet. Allow it in System Settings › Privacy & Security › Automation",
        )
        .to_owned());
    }
    let said = said.lines().last().unwrap_or("").trim().to_owned();
    Err(if said.is_empty() {
        tf("notices.convert.stopped", "it stopped ({status})", &[("status", &status.to_string())])
    } else {
        said
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_path_in_the_long_form_is_written_the_usual_way_where_it_can_be() {
        assert_eq!(usual(r"\\?\C:\Loops\Blue.png").as_deref(), Some(r"C:\Loops\Blue.png"));
        assert_eq!(usual(r"\\?\UNC\server\share\a.mp4").as_deref(), Some(r"\\server\share\a.mp4"));
        for as_it_is in [r"C:\Loops\Blue.png", r"\\server\share\a.mp4", "/m/a.png", r"\\?\Volume{1}\a.png"] {
            assert_eq!(usual(as_it_is), None, "{as_it_is}");
        }
        // Only the long form can name these.
        assert_eq!(usual(r"\\?\C:\Loops.\Blue.png"), None);
        assert_eq!(usual(&format!(r"\\?\C:\{}.png", "a".repeat(260))), None);
    }

    #[test]
    fn each_kind_of_file_has_its_programs_best_first() {
        let exporters = [Program::ScriptExports, Program::ScriptExportsNewer];
        let all = [&exporters[..], &[Program::ScriptSaves, Program::Headless]].concat();
        assert_eq!(programs_for(Path::new("a.PPTX")), all);
        assert_eq!(programs_for(Path::new("a.potx")), all);
        // A file with macros is never given to the app that would ask about them, or run them.
        let with_macros = programs_for(Path::new("a.pptm"));
        assert_eq!(programs_for(Path::new("a.ppsm")), with_macros);
        assert_eq!(with_macros.contains(&Program::ScriptSaves), cfg!(windows));
        assert!(with_macros.contains(&Program::Headless));
        assert_eq!(programs_for(Path::new("a.key")), exporters);
        assert_eq!(programs_for(Path::new("a.odp")), &[Program::Headless, Program::ScriptSaves]);
        assert!(programs_for(Path::new("a.pdf")).is_empty());
    }

    /// Two apps of one name: the id in each app tells which it is, whatever its file is called.
    #[test]
    fn the_exporting_app_is_found_by_its_id_whether_one_or_both_are_installed() {
        let older = Program::ScriptExports.exporter_id().unwrap();
        let newer = Program::ScriptExportsNewer.exporter_id().unwrap();
        assert_ne!(older, newer);
        let folder = crate::test_folder::folder();
        let install = |name: &str, id: &str| {
            let app = folder.join(name);
            std::fs::create_dir_all(&app).unwrap();
            std::fs::write(app.join("id"), id).unwrap();
            app
        };
        let id_of = |app: &Path| std::fs::read_to_string(app.join("id")).ok();
        let folders = [folder.join("not there"), folder.clone()];
        let found = |id: &str| exporter_in(&folders, id, id_of);
        install("Another App.app", older);
        assert_eq!((found(older), found(newer)), (None, None), "neither installed");
        // Only the newer one, under the plain name too: it is not taken for the older.
        let plain = install("Keynote.app", newer);
        assert_eq!((found(older), found(newer)), (None, Some(plain.clone())), "only the newer");
        install("Keynote.app", older);
        assert_eq!((found(older), found(newer)), (Some(plain.clone()), None), "only the older");
        let second = install("Keynote Another Name.app", newer);
        assert_eq!((found(older), found(newer)), (Some(plain), Some(second)), "both");
    }

    /// The script names the app by its id alone, never by the name two apps share, and holds
    /// nothing of the file: a file's name can't become part of it.
    #[test]
    fn the_exporting_script_names_one_app_by_its_id_and_no_file() {
        for program in [Program::ScriptExports, Program::ScriptExportsNewer] {
            let id = program.exporter_id().unwrap();
            let script = exporting_script(id);
            let named = script.matches("application ").count();
            assert_eq!(script.matches(&format!("application id \"{id}\"")).count(), named, "{script}");
            assert!(named >= 4 && !script.contains("EXPORTER"));
        }
        let hostile = Path::new("/x/\" & (do shell script \"true\") & \".pptx");
        let command = osascript(&exporting_script("com.example"), &[hostile]);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.len(), 3, "-e, the script, the file");
        assert!(!args[1].to_string_lossy().contains("do shell script"));
        assert_eq!(args[2], hostile.as_os_str(), "the name is an argument, as it is");
    }

    #[test]
    fn windows_list_of_programs_gives_the_saving_apps_path() {
        let printed = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\POWERPNT.EXE\r\n    (Default)    REG_SZ    C:\\Program Files\\Microsoft Office\\Root\\Office16\\POWERPNT.EXE\r\n";
        assert_eq!(
            path_from_reg(printed),
            Some(PathBuf::from("C:\\Program Files\\Microsoft Office\\Root\\Office16\\POWERPNT.EXE"))
        );
        assert_eq!(path_from_reg("ERROR: The system was unable to find the specified registry key"), None);
        assert_eq!(path_from_reg("    (Default)    REG_SZ    \r\n"), None, "an empty value is no program");
    }

    /// What is said before a file is chosen: nothing is missing, some kinds are, or all.
    #[test]
    fn the_kinds_nothing_here_draws_are_named_only_where_others_are_drawn() {
        let can = |pptx, key, odp| CanDraw { pptx, key, odp, pdf: true };
        assert_eq!(can(true, true, true).others(), Vec::<&str>::new());
        assert_eq!(can(true, true, false).others(), [".odp"]);
        assert_eq!(can(true, false, true).others(), [".key"]);
        assert!(can(false, false, false).others().is_empty() && can(false, false, false).no_app());
        assert!(!can(false, false, true).no_app());
    }

    #[test]
    fn with_no_app_the_message_says_what_would_do_and_names_no_product() {
        let said = none_installed_where(Path::new("/x/Sermon.pptx"), true);
        assert!(said.contains("\u{201c}Sermon.pptx\u{201d}") && said.contains(".pptx files") && said.contains("PDF"));
        assert!(said.contains("as slides instead"));
        let key = none_installed_where(Path::new("Talk.key"), true);
        assert!(key.contains("open .key files to draw them") && key.contains("as .pptx") && key.contains("PDF"));
        // Where PDFs can't be made into slides, one is never what is proposed.
        let deck = none_installed_where(Path::new("/x/Sermon.pptx"), false);
        let other = none_installed_where(Path::new("Talk.key"), false);
        assert!(deck.contains("as slides instead") && other.contains("as .pptx"));
        for words in [&deck, &other, looks_same_words(false)] {
            assert!(words.contains("as pictures") && !words.contains("PDF"), "{words}");
        }
        for words in [said, key, deck, other, looks_same_words(true).to_owned()] {
            for product in ["Keynote", "PowerPoint", "LibreOffice", "Microsoft", "Office"] {
                assert!(!words.contains(product), "{words}");
            }
        }
    }
}
