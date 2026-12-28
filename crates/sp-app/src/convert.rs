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
//! without a window being shown where the app allows it. The third is run headless. Each attempt
//! gets two minutes (five on Windows, where saving a long deck takes longer).
//!
//! These apps may hold the person's own work, before or while they are asked. So:
//! - one file is drawn at a time, whoever asks ([`to_pdf`]);
//! - a scripted app is given a copy of the file under a name no other document has ([`Ours`]),
//!   and only a document with that name is ever exported, changed or closed;
//! - an app that wasn't running is quit afterwards only when it says nothing is open in it any
//!   more. When it can't say, it is left running. The next file waits until it is gone: found
//!   while it still closes, it would be taken for one the person has open, and stay.
//!
//! The exporting app exists twice: an older one and a newer one, which a Mac can have side by
//! side, and both answer to one name. So neither is found or asked by name, only by the bundle id
//! that tells them apart ([`Program::exporter_id`]): the id is what the app's own Info.plist
//! says, and scripts speak to `application id "…"`. The newer one is asked first: beside it, the older
//! can ask at its start whether to go over to the newer, and then neither finishes nor quits until somebody
//! answers. The older one is asked where the newer isn't installed, or couldn't make the pictures.
//!
//! On Windows the saving app is asked through Windows PowerShell instead (its own automation,
//! opened read-only and without a window, hidden slides left out, saved as a PDF and closed), and
//! the headless app is run the same way as on a Mac; their PDFs are drawn by Windows' own PDF
//! reader (`sp_video::pdf_draw`).
//!
//! What the person is told names an app only where they have to open it themselves (one that doesn't
//! answer, [`Draws::to_open`]), and then as it is called on their computer: the apps are named here, in
//! code, only because they have to be started by the names they are installed under.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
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

    /// Whether the program is running now: whether there is a process of it. What scripts are told isn't
    /// enough: an app with no window left is ended by macOS after a while and still listed as running,
    /// and answers nothing. An exporting app is told from the other of its name by its id; when that
    /// can't be told, it counts as running, so an app the person may have open is never quit.
    #[cfg(not(windows))]
    fn running(self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(id) = self.exporter_id() {
            let listed = Command::new("/bin/ps").args(["-axww", "-o", "comm="]).stdin(Stdio::null()).output();
            let Some(listed) = listed.ok().filter(|listed| listed.status.success()) else { return true };
            return runs_among(&String::from_utf8_lossy(&listed.stdout), id, bundle_id);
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

    /// After an attempt: closes the document named `ours` if the app still has it (its script was
    /// stopped, or failed part way), and with `quit` quits the app, if nothing else is open in it.
    /// An app that can't be asked is left as it is.
    fn tidy(self, ours: &str, quit: bool) -> Left {
        // The headless app quits by itself.
        #[cfg(target_os = "macos")]
        if let Some(script) = tidying_script(self) {
            let then = if quit { "quit" } else { "stay" };
            let left = run_for(osascript(&script, &[Path::new(ours), Path::new(then)]), Duration::from_secs(15));
            return left_as(left, quit);
        }
        #[cfg(windows)]
        if self == Program::ScriptSaves
            && let Ok(mut command) = sp_video::powershell(TIDYING_ON_WINDOWS)
        {
            command.env("SP_PPT_OURS", ours).env("SP_PPT_THEN", if quit { "quit" } else { "stay" });
            return left_as(run_for(command, Duration::from_secs(30)), quit);
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        let _ = (ours, quit);
        Left::Stays
    }

    /// Installed, on a system whose PDFs SoftPresenter can draw (not Linux yet).
    fn installed(self) -> bool {
        // Testing aid: SOFTPRESENTER_HIDE_PICTURE_APPS=1 behaves as on a computer where no app can
        // open a presentation to draw it (what New Slides and an import's notice then say).
        // SOFTPRESENTER_ONLY_PICTURE_APP=<bundle id> leaves only that exporting app, where both are.
        let only = crate::testing_aids::var_os("SOFTPRESENTER_ONLY_PICTURE_APP");
        DRAWS_PDFS
            && !crate::testing_aids::set("SOFTPRESENTER_HIDE_PICTURE_APPS")
            && only.is_none_or(|only| self.exporter_id().is_some_and(|id| *only == *id))
            && self.app().is_some()
    }
}

/// What came of leaving an app ([`Program::tidy`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
enum Left {
    /// It was told to quit, and does.
    Quits,
    /// It stays: it wasn't to quit, something is open in it, or it can't be asked.
    Stays,
    /// It wouldn't quit yet, as one does that was started seconds ago, or it went away meanwhile.
    NotYet,
}

#[cfg(any(target_os = "macos", windows, test))]
fn left_as(said: Result<(), String>, quit: bool) -> Left {
    match said {
        Ok(()) if quit => Left::Quits,
        Err(said) if said.contains("(-128)") || wasnt_there(&said) => Left::NotYet,
        _ => Left::Stays,
    }
}

/// What [`to_pdf`] asks of an app. The tests have a stand-in for one.
trait Draws: Copy + std::fmt::Debug {
    fn is_installed(self) -> bool;
    fn is_running(self) -> bool;
    /// Whether it is given a copy of the file under a name of its own ([`Ours`]).
    fn takes_a_copy(self) -> bool;
    /// Makes a PDF of `file`, in `folder` where it can.
    fn draw(self, file: &Path, folder: &Path) -> Result<PathBuf, String>;
    /// See [`Program::tidy`].
    fn leave(self, ours: &str, quit: bool) -> Left;
    /// What the app is called here, where the person can open it to see what it asks.
    fn to_open(self) -> Option<String>;
}

/// How the scripted apps on a Mac are asked. (Not on Windows, whose running app is asked otherwise.)
impl Program {
    /// Asks a scripted app to draw `file`, our copy, and once more if it wasn't there. macOS ends one
    /// that has no window left, whatever it tells scripts, and only opening it by its path brings it back:
    /// so one that doesn't run is opened with the file, hidden and behind the person's windows. With a
    /// document it isn't ended again before it is asked.
    ///
    /// Of its starts about one in twenty comes up knowing no documents, and stays so ([`KNOWS_NO_DOCUMENTS`]):
    /// one we started is quit then and started again.
    fn ask_to_draw(self, script: &str, file: &Path, pdf: &Path, name: &Path) -> Result<(), String> {
        let ask = || {
            let open = if self.running() {
                "open"
            } else {
                let mut open = Command::new("/usr/bin/open");
                open.args(["-g", "-j", "-a"]).arg(self.app().unwrap_or_default()).arg(file);
                opened(|| run_for(again(&open), Duration::from_secs(60)), TIME_TO_GO, Duration::from_millis(500))?;
                "is open"
            };
            run(osascript(script, &[file, pdf, name, Path::new(open)]))
        };
        let ours = !self.running();
        asked(ask, || {
            if ours {
                leave(self, &name.to_string_lossy(), true, BEFORE_ASKING_AGAIN);
            }
            ours && !self.running()
        })
    }

    /// The exporting app with this bundle id, asked by [`exporting_script`].
    fn by_exporting(self, id: &'static str, path: &Path, folder: &Path) -> Result<PathBuf, String> {
        let pdf = folder.join("slides.pdf");
        // What another app left half made is never taken for this one's.
        if pdf.exists() {
            std::fs::remove_file(&pdf).map_err(|e| e.to_string())?;
        }
        // Our copy's name without its ending: what its document is called.
        let stem = Path::new(path.file_stem().unwrap_or_default());
        self.ask_to_draw(&exporting_script(id), path, &pdf, stem)?;
        Ok(pdf)
    }

    /// The saving app: open, save as a PDF, close. It may only write inside its own folder
    /// without asking the person, so the PDF is made there, and moved into the work folder at once.
    fn by_saving(self, path: &Path, work: &Path) -> Result<PathBuf, String> {
        let home = std::env::var_os("HOME").ok_or(t("notices.convert.no_home", "no home folder"))?;
        let folder =
            PathBuf::from(home).join("Library/Containers/com.microsoft.Powerpoint/Data/Library/Caches/SoftPresenter");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let pdf = folder.join(format!("{}.pdf", sp_model::Uuid::new_v4()));
        let stem = Path::new(path.file_stem().unwrap_or_default());
        let to = work.join("slides.pdf");
        let made = self.ask_to_draw(SAVING_SCRIPT, path, &pdf, stem).and_then(|()| {
            let moved = std::fs::rename(&pdf, &to).or_else(|_| copy_bytes(&pdf, &to));
            moved.map_err(|e| e.to_string())
        });
        // Moved, this is gone; else nothing of it stays there.
        let _ = std::fs::remove_file(&pdf);
        made.map(|()| to)
    }
}

impl Draws for Program {
    fn is_installed(self) -> bool {
        self.installed()
    }

    fn is_running(self) -> bool {
        self.running()
    }

    fn takes_a_copy(self) -> bool {
        self != Program::Headless
    }

    fn to_open(self) -> Option<String> {
        let app = self.app().filter(|_| cfg!(target_os = "macos") && self != Program::Headless)?;
        Some(app.file_stem()?.to_string_lossy().into_owned())
    }

    fn draw(self, file: &Path, folder: &Path) -> Result<PathBuf, String> {
        match (self, self.exporter_id()) {
            (_, Some(id)) => self.by_exporting(id, file, folder),
            (Program::Headless, None) => by_headless(file, folder),
            _ if cfg!(windows) => by_saving_on_windows(file, folder),
            _ => self.by_saving(file, folder),
        }
    }

    fn leave(self, ours: &str, quit: bool) -> Left {
        self.tidy(ours, quit)
    }
}

/// What both exporting apps are called: their files' names start with it, whatever follows.
const EXPORTERS_NAME: &str = "Keynote";

/// Whether a program of the exporting app with this id is among `processes`, the paths of all that run.
/// `id_of` reads an app's id; one it can't read counts as the one asked about.
#[cfg(any(target_os = "macos", test))]
fn runs_among(processes: &str, id: &str, id_of: impl Fn(&Path) -> Option<String>) -> bool {
    processes.lines().any(|process| {
        let Some((app, program)) = process.trim().rsplit_once("/Contents/MacOS/") else { return false };
        let app = Path::new(app);
        let named = app.file_name().is_some_and(|name| name.to_string_lossy().starts_with(EXPORTERS_NAME));
        (named || program == EXPORTERS_NAME) && id_of(app).is_none_or(|found| found == id)
    })
}

/// Whether a script failed because the app it spoke to wasn't there, or went away (macOS' errors
/// -600 and -609): it is worth asking once more, which starts it again.
fn wasnt_there(said: &str) -> bool {
    // (Scripts write it the first way, `open` the second.)
    ["-600", "-609"].iter().any(|code| said.contains(&format!("({code})")) || said.contains(&format!("error {code} ")))
}

/// What our scripts say of an app that runs and answers, but to which "every document" means nothing.
const KNOWS_NO_DOCUMENTS: &str = "It knows no documents.";

/// How often one like that is started again.
const STARTED_AGAIN: usize = 3;

/// Asks an app by `ask`, once more if it wasn't there, and again where it knew no documents and
/// `quit` could quit it.
fn asked(ask: impl Fn() -> Result<(), String>, quit: impl Fn() -> bool) -> Result<(), String> {
    let (mut gone, mut unknowing) = (0, 0);
    loop {
        match ask() {
            Err(said) if wasnt_there(&said) && gone == 0 => {
                gone += 1;
                crate::applog::event("slides", &format!("The app wasn't there ({said}): asked once more"));
            }
            Err(said) if said.contains(KNOWS_NO_DOCUMENTS) && unknowing < STARTED_AGAIN && quit() => {
                unknowing += 1;
                crate::applog::event("slides", "The app came up knowing no documents: started again");
            }
            done => return done,
        }
    }
}

/// Opens an app by `open`, again every `pause` for at most `allowed` while macOS says that it isn't
/// there: it refuses to open one that quit a moment ago, though no process of it is left, as after the
/// file before.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn opened(open: impl Fn() -> Result<(), String>, allowed: Duration, pause: Duration) -> Result<(), String> {
    let began = Instant::now();
    loop {
        match open() {
            Err(said) if wasnt_there(&said) && began.elapsed() < allowed => std::thread::sleep(pause),
            done => return done,
        }
    }
}

/// The same command once more.
fn again(command: &Command) -> Command {
    let mut same = Command::new(command.get_program());
    same.args(command.get_args());
    same
}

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

/// How long an app is asked to quit, how long between, and how long it then gets to be gone.
const TIME_TO_QUIT: Duration = Duration::from_secs(20);
const BEFORE_ASKING_AGAIN: Duration = Duration::from_secs(2);
const TIME_TO_GO: Duration = Duration::from_secs(10);

/// Leaves an app after an attempt ([`Draws::leave`]), and where it is told to quit, returns only once it
/// is gone. One that isn't running is never spoken to: that would start it.
fn leave<D: Draws>(program: D, ours: &str, quit: bool, again: Duration) {
    let began = Instant::now();
    while program.is_running() {
        match program.leave(ours, quit) {
            Left::Quits => return wait_until_gone(|| program.is_running(), TIME_TO_GO),
            Left::Stays => return,
            Left::NotYet if began.elapsed() >= TIME_TO_QUIT => {
                return crate::applog::event("slides", &format!("{program:?} would not quit: left running"));
            }
            Left::NotYet => std::thread::sleep(again),
        }
    }
}

/// Waits until an app that was told to quit runs no more, for at most `allowed`. One still there then,
/// or opened again by the person meanwhile, counts as theirs.
fn wait_until_gone(running: impl Fn() -> bool, allowed: Duration) {
    let told = Instant::now();
    while running() && told.elapsed() < allowed {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The programs that can open a presentation file, best first.
pub fn programs_for(path: &Path) -> &'static [Program] {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        // The exporting ones first, the newer before the older, which can wait for an answer where both
        // are. The one that saves is asked when neither is there, until it has been tried.
        "pptx" | "ppt" | "pps" | "ppsx" | "potx" => {
            &[Program::ScriptExportsNewer, Program::ScriptExports, Program::ScriptSaves, Program::Headless]
        }
        // One that may hold macros: never by the app that could run them, but on Windows, where it
        // is told not to. The others know nothing of them, or leave them alone.
        "pptm" | "ppsm" if cfg!(windows) => &[Program::ScriptSaves, Program::Headless],
        "pptm" | "ppsm" => &[Program::ScriptExportsNewer, Program::ScriptExports, Program::Headless],
        // (A file saved by the newer app may also be more than the older one can open.)
        "key" => &[Program::ScriptExportsNewer, Program::ScriptExports],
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
/// trying the next when one fails. Returns the PDF and the program that made it. Whoever deletes
/// `folder` deletes the copy made for a scripted app with it.
pub fn to_pdf(path: &Path, folder: &Path) -> Result<(PathBuf, Program), String> {
    to_pdf_by(programs_for(path), path, folder)
}

/// A name for the copy a scripted app is given: no document of the person's own has it, so what
/// has it is ours to export and close.
struct Ours(String);

impl Ours {
    fn new() -> Ours {
        Ours(format!("SoftPresenter-{}", sp_model::Uuid::new_v4()))
    }

    /// The copy in `folder`, made the first time it is asked for.
    fn copy(&self, file: &Path, folder: &Path) -> Result<PathBuf, String> {
        let ending = file.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
        let copy = folder.join(format!("{}{ending}", self.0));
        if !copy.exists() {
            // Under another name until it is whole, so that one cut short is never taken for it.
            let writing = folder.join(format!("{}.part", self.0));
            let copied = copy_file_or_package(file, &writing)
                .and_then(|()| copy_download_mark(file, &writing))
                .and_then(|()| crate::whole_file::rename_into_place(&writing, &copy));
            if let Err(problem) = copied {
                let _ =
                    if writing.is_dir() { std::fs::remove_dir_all(&writing) } else { std::fs::remove_file(&writing) };
                return Err(problem.to_string());
            }
        }
        Ok(copy)
    }
}

/// Copies what is in a file, and nothing else of it. A copy the system makes takes on the file's lock
/// (from the Finder, or Windows' read-only mark), and could then not be deleted again.
fn copy_bytes(from: &Path, to: &Path) -> std::io::Result<()> {
    std::io::copy(&mut std::fs::File::open(from)?, &mut std::fs::File::create(to)?).map(|_| ())
}

/// The mark a system puts on what came from the internet.
#[cfg(target_os = "macos")]
const DOWNLOAD_MARK: &str = "com.apple.quarantine";

/// Puts the mark of a download on the copy when the file has one, so an app opening the copy is as
/// careful as with the file. Most have none; one that can't be put on is a failure.
#[cfg(target_os = "macos")]
fn copy_download_mark(from: &Path, to: &Path) -> std::io::Result<()> {
    let xattr = || {
        let mut command = Command::new("/usr/bin/xattr");
        command.stdin(Stdio::null());
        command
    };
    // It fails for a file with no such mark. (Both paths are absolute: neither is taken for an option.)
    let read = xattr().args(["-p", DOWNLOAD_MARK]).arg(from).output()?;
    let mark = String::from_utf8_lossy(&read.stdout).trim().to_owned();
    if !read.status.success() || mark.is_empty() {
        return Ok(());
    }
    let written = xattr().args(["-w", DOWNLOAD_MARK, &mark]).arg(to).output()?;
    if written.status.success() {
        return Ok(());
    }
    Err(std::io::Error::other(String::from_utf8_lossy(&written.stderr).trim().to_owned()))
}

/// The same on Windows, where the mark is a stream of its own beside what is in the file.
#[cfg(windows)]
fn copy_download_mark(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::read(download_mark_of(from)) {
        Ok(mark) => std::fs::write(download_mark_of(to), mark),
        Err(_) => Ok(()),
    }
}

#[cfg(windows)]
fn download_mark_of(path: &Path) -> PathBuf {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    PathBuf::from(stream)
}

/// Linux marks no downloads.
#[cfg(not(any(target_os = "macos", windows)))]
fn copy_download_mark(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Copies a file, or one that is a folder underneath (as a `.key` can be). Links in it are left out.
fn copy_file_or_package(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_dir() {
        return copy_bytes(from, to);
    }
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if !entry.file_type()?.is_symlink() {
            copy_file_or_package(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn to_pdf_by<D: Draws>(programs: &[D], path: &Path, folder: &Path) -> Result<(PathBuf, D), String> {
    // One file at a time: every deck is made on a thread of its own, and one that ends would
    // otherwise quit the app another is being drawn by.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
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
    let (mut not_copied, mut silent) = (None, None);
    let ours = Ours::new();
    for program in programs.iter().copied().filter(|p| p.is_installed()) {
        let given = if program.takes_a_copy() { ours.copy(&full, folder) } else { Ok(full.clone()) };
        let given = match given {
            Ok(given) => given,
            Err(problem) => {
                not_copied = Some(problem);
                continue;
            }
        };
        let was_running = program.is_running();
        let made = program.draw(&given, folder);
        // An app this started doesn't stay open, unless the person has begun to use it.
        if made.is_err() || !was_running {
            leave(program, &ours.0, !was_running, BEFORE_ASKING_AGAIN);
        }
        let problem = match made {
            Ok(pdf) if pdf.is_file() => return Ok((pdf, program)),
            Ok(_) => t("notices.convert.no_pdf", "it made no PDF").to_owned(),
            Err(problem) => problem,
        };
        crate::applog::event("slides", &format!("{program:?} drew no pictures of {name}: {problem}"));
        if problem == too_long() {
            silent = silent.or(program.to_open());
        }
        problems.push(problem);
    }
    if let (true, Some(problem)) = (problems.is_empty(), not_copied) {
        return Err(tf(
            "notices.convert.not_copied",
            "{name} could not be drawn as pictures: a copy to draw it from could not be made ({error}).",
            &[("name", &name), ("error", &problem)],
        ));
    }
    if problems.is_empty() {
        return Err(none_installed(path));
    }
    if let Some(app) = silent {
        return Err(tf(
            "notices.convert.no_answer",
            "{name} could not be drawn as pictures: {app} doesn't answer. It may be asking something: open {app}, answer it, and bring the file in again.",
            &[("name", &name), ("app", &app)],
        ));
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
/// document it made, and exporting it made the app quit with an error. Instead the document is
/// waited for by the name of our copy ([`Ours`]), and none but that one is exported or closed.
/// Quitting the app is [`tidying_script`]'s.
///
/// One that doesn't run is opened with the file before ([`ask_to_draw`]); in one that does, the script
/// opens it.
fn exporting_script(id: &'static str) -> String {
    const SCRIPT: &str = r#"on run argv
    set inFile to POSIX file (item 1 of argv)
    set outFile to POSIX file (item 2 of argv)
    set ourName to item 3 of argv
    tell application id "EXPORTER"
        if (item 4 of argv) is "open" then open inFile
        set ourId to missing value
        set unknowing to 0
        repeat 500 times
            if application id "EXPORTER" is not running then error "It went away. (-600)"
            set openNow to {}
            try
                set openNow to id of every document
                set unknowing to 0
            on error said number code
                if code is not -1728 and code is not -1708 then error said number code
                set unknowing to unknowing + 1
                if unknowing is 10 then error "It knows no documents."
            end try
            repeat with place from 1 to count of openNow
                set docId to item place of openNow
                try
                    if (name of document id docId) starts with ourName then set ourId to docId
                end try
            end repeat
            if ourId is not missing value then exit repeat
            delay 0.2
        end repeat
        if ourId is missing value then error "The file didn't open."
        set theDocument to document id ourId
        export theDocument to outFile as PDF
        close theDocument saving no
    end tell
end run"#;
    SCRIPT.replace("EXPORTER", id)
}

/// The script that leaves a scripted app as it was: our document closed if it is still open, and
/// the app quit if that is asked for and nothing is open in it. With something open it ends in an error,
/// which says that the app stays. `None` for the headless one.
#[cfg(any(target_os = "macos", test))]
fn tidying_script(program: Program) -> Option<String> {
    // Which document is ours is noted by its id, or by its name where it has none, and closed by
    // that: one the person opens or clicks meanwhile changes every document's place.
    const EXPORTERS: &str = r#"on run argv
    set ourName to item 1 of argv
    if application id "EXPORTER" is not running then return
    tell application id "EXPORTER"
        try
            set openNow to id of every document
        on error said number code
            if code is not -1728 and code is not -1708 then error said number code
            if (item 2 of argv) is not "quit" then error "It knows no documents."
            quit
            return
        end try
        repeat with place from 1 to count of openNow
            set docId to item place of openNow
            set theName to ""
            try
                set theName to name of document id docId
            end try
            if theName starts with ourName then close document id docId saving no
        end repeat
        if (count of documents) is not 0 then error "something is open in it"
        if (item 2 of argv) is "quit" and (count of documents) is 0 then quit
    end tell
end run"#;
    const SAVER: &str = r#"on run argv
    set ourName to item 1 of argv
    if application "Microsoft PowerPoint" is not running then return
    tell application "Microsoft PowerPoint"
        set ourNames to {}
        repeat with place from 1 to count of presentations
            try
                set theName to name of presentation place
                if theName starts with ourName then set end of ourNames to theName
            end try
        end repeat
        repeat with place from 1 to count of ourNames
            close presentation (item place of ourNames) saving no
        end repeat
        if (count of presentations) is not 0 then error "something is open in it"
        if (item 2 of argv) is "quit" and (count of presentations) is 0 then quit
    end tell
end run"#;
    match (program, program.exporter_id()) {
        (_, Some(id)) => Some(EXPORTERS.replace("EXPORTER", id)),
        (Program::ScriptSaves, None) => Some(SAVER.to_owned()),
        _ => None,
    }
}

/// The script the saving app gets. As in [`exporting_script`], only the presentation with our
/// copy's name is saved or closed: whichever is in front may be the person's own.
const SAVING_SCRIPT: &str = r#"on run argv
    set inFile to POSIX file (item 1 of argv)
    set outFile to (item 2 of argv)
    set ourName to item 3 of argv
    tell application "Microsoft PowerPoint"
        if (item 4 of argv) is "open" then open inFile
        set theName to ""
        repeat 500 times
            if application "Microsoft PowerPoint" is not running then error "It went away. (-600)"
            repeat with place from 1 to count of presentations
                try
                    set oneName to name of presentation place
                    if oneName starts with ourName then set theName to oneName
                end try
            end repeat
            if theName is not "" then exit repeat
            delay 0.2
        end repeat
        if theName is "" then error "The file didn't open."
        save presentation theName in outFile as save as PDF
        close presentation theName saving no
    end tell
end run"#;

/// [`tidying_script`] for Windows: it speaks only to the app that is running and never starts one.
/// A file looked at in Protected View counts as open too.
#[cfg(any(windows, test))]
const TIDYING_ON_WINDOWS: &str = r#"$ErrorActionPreference = 'Stop'
$app = [Runtime.InteropServices.Marshal]::GetActiveObject('PowerPoint.Application')
for ($at = $app.Presentations.Count; $at -ge 1; $at--) {
  $presentation = $app.Presentations.Item($at)
  if ($presentation.Name.StartsWith($env:SP_PPT_OURS)) { $presentation.Close() }
}
$open = $app.Presentations.Count + $app.ProtectedViewWindows.Count
if ($open -ne 0) { throw 'something is open in it' }
if ($env:SP_PPT_THEN -eq 'quit' -and $open -eq 0) { $app.Quit() }
"#;

/// The saving app on Windows, asked through its own automation from Windows PowerShell: the file
/// (our copy) opened read-only and without a window, its macros off, its hidden slides left out,
/// saved as a PDF in `folder`, closed. Quitting the app is [`TIDYING_ON_WINDOWS`]'s. The paths go to the script in environment variables, never its text.
#[cfg(windows)]
fn by_saving_on_windows(path: &Path, folder: &Path) -> Result<PathBuf, String> {
    const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
try {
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

fn osascript(script: &str, paths: &[&Path]) -> Command {
    let mut command = Command::new("/usr/bin/osascript");
    command.arg("-e").arg(script);
    for path in paths {
        command.arg(path);
    }
    command
}

fn too_long() -> &'static str {
    t("notices.convert.too_long", "it took too long")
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
                return Err(too_long().to_owned());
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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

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
        let exporters = [Program::ScriptExportsNewer, Program::ScriptExports];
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

    /// Two apps of one name again: what counts is a process, and whose it is.
    #[test]
    fn an_exporting_app_runs_when_there_is_a_process_of_it() {
        let id_of = |app: &Path| match app.to_str().unwrap() {
            "/Applications/Keynote.app" => Some("older".to_owned()),
            "/Applications/Keynote Another Name.app" | "/Users/a/Slides.app" => Some("newer".to_owned()),
            _ => None,
        };
        let runs = |processes: &str, id: &str| runs_among(processes, id, id_of);
        let others = "/sbin/launchd\n/Applications/Notes.app/Contents/MacOS/Notes\n(Keynote)\n";
        assert!(!runs(others, "older"), "none of it, though macOS may still list it");
        let older = format!("{others}/Applications/Keynote.app/Contents/MacOS/Keynote\n");
        assert!(runs(&older, "older") && !runs(&older, "newer"));
        let newer = format!("{others}/Applications/Keynote Another Name.app/Contents/MacOS/Keynote\n");
        assert!(runs(&newer, "newer") && !runs(&newer, "older"));
        assert!(runs("/Users/a/Slides.app/Contents/MacOS/Keynote", "newer"), "under another file name");
        let unknown = "/Volumes/Old/Keynote.app/Contents/MacOS/Keynote";
        assert!(runs(unknown, "older") && runs(unknown, "newer"), "one that can't be told is never quit");
    }

    #[test]
    fn an_app_that_wasnt_there_is_asked_once_more_and_no_other_failure_is() {
        assert!(wasnt_there("execution error: Keynote got an error: Application isn\u{2019}t running. (-600)"));
        assert!(wasnt_there("execution error: Connection is invalid. (-609)"));
        assert!(!wasnt_there("execution error: The file didn\u{2019}t open. (-2700)"));
        assert!(!wasnt_there("it took too long"));
        let of_open = |code| {
            format!(
                "_LSOpenURLsWithCompletionHandler() failed for the application /A.app with error {code} for the file /f."
            )
        };
        assert!(wasnt_there(&of_open(-600)) && wasnt_there(&of_open(-609)));
        assert!(!wasnt_there(&of_open(-6001)) && !wasnt_there(&of_open(-10810)));
    }

    /// One that came up knowing no documents is quit and started again, a few times, and only if it is ours.
    #[test]
    fn an_app_that_knows_no_documents_is_started_again() {
        let unknowing = || Err(format!("424:426: execution error: {KNOWS_NO_DOCUMENTS} (-2700)"));
        let gone = || Err("execution error: It went away. (-600)".to_owned());
        let run = |answers: &[Result<(), String>], ours: bool| {
            let (asks, quits) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let ask = || answers[asks.replace(asks.get() + 1).min(answers.len() - 1)].clone();
            let quit = || {
                quits.set(quits.get() + 1);
                ours
            };
            let done = asked(ask, quit).is_ok();
            (done, asks.get(), quits.get())
        };
        assert_eq!(run(&[Ok(())], true), (true, 1, 0));
        assert_eq!(run(&[unknowing(), unknowing(), Ok(())], true), (true, 3, 2));
        assert_eq!(run(&[unknowing(), gone(), Ok(())], true), (true, 3, 1));
        assert_eq!(run(&[unknowing()], true), (false, 1 + STARTED_AGAIN, STARTED_AGAIN), "not for ever");
        assert_eq!(run(&[unknowing(), Ok(())], false), (false, 1, 1), "the person's own is left as it is");
        assert_eq!(run(&[gone()], true), (false, 2, 0));
        for id in [Program::ScriptExports, Program::ScriptExportsNewer].map(|app| app.exporter_id().unwrap()) {
            assert!(exporting_script(id).contains(KNOWS_NO_DOCUMENTS), "the script says it in these words");
        }
    }

    /// One that quit after the file before is opened again until macOS lets it, and no longer than allowed.
    #[test]
    fn an_app_that_has_just_quit_is_opened_again_until_macos_lets_it() {
        let gone = || Err("failed for the application /A.app with error -600 for the file /f.".to_owned());
        let tries = std::cell::Cell::new(0);
        let count = || tries.replace(tries.get() + 1);
        let pause = Duration::from_millis(1);
        let long = Duration::from_secs(60);
        assert_eq!(opened(|| if count() < 3 { gone() } else { Ok(()) }, long, pause), Ok(()));
        assert_eq!(tries.replace(0), 4);
        assert_eq!(
            opened(|| if count() < 3 { Err("no such file".to_owned()) } else { Ok(()) }, long, pause).ok(),
            None
        );
        assert_eq!(tries.replace(0), 1, "another failure is one");
        assert!(
            opened(
                || {
                    count();
                    gone()
                },
                Duration::from_millis(20),
                pause
            )
            .is_err()
        );
        assert!(tries.get() > 1);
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
            assert!(named >= 2 && !script.contains("EXPORTER"));
            // Started by its path, with the file: a script can't bring back one that macOS has ended.
            assert!(!script.contains("launch") && script.contains("is \"open\" then open inFile"), "{script}");
        }
        let hostile = Path::new("/x/\" & (do shell script \"true\") & \".pptx");
        let command = osascript(&exporting_script("com.example"), &[hostile]);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.len(), 3, "-e, the script, the file");
        assert!(!args[1].to_string_lossy().contains("do shell script"));
        assert_eq!(args[2], hostile.as_os_str(), "the name is an argument, as it is");
    }

    /// An app that is none: it writes a PDF after a moment, and notes what is asked of it.
    #[derive(Clone, Copy, Debug)]
    struct StandIn<'a> {
        running: bool,
        works: bool,
        /// Whether it was started to draw, and not quit since.
        started: &'a AtomicBool,
        at_once: &'a AtomicUsize,
        most: &'a AtomicUsize,
        given: &'a Mutex<Vec<PathBuf>>,
        left: &'a Mutex<Vec<(String, bool)>>,
    }

    impl Draws for StandIn<'_> {
        fn is_installed(self) -> bool {
            true
        }
        fn is_running(self) -> bool {
            self.running || self.started.load(SeqCst)
        }
        fn takes_a_copy(self) -> bool {
            true
        }
        fn to_open(self) -> Option<String> {
            None
        }
        fn draw(self, file: &Path, folder: &Path) -> Result<PathBuf, String> {
            self.started.store(true, SeqCst);
            self.most.fetch_max(self.at_once.fetch_add(1, SeqCst) + 1, SeqCst);
            std::thread::sleep(Duration::from_millis(60));
            self.at_once.fetch_sub(1, SeqCst);
            self.given.lock().unwrap().push(file.to_owned());
            let pdf = folder.join("slides.pdf");
            std::fs::copy(file, &pdf).unwrap();
            if self.works { Ok(pdf) } else { Err("no".to_owned()) }
        }
        fn leave(self, ours: &str, quit: bool) -> Left {
            self.left.lock().unwrap().push((ours.to_owned(), quit));
            if !quit {
                return Left::Stays;
            }
            self.started.store(false, SeqCst);
            Left::Quits
        }
    }

    /// An app that takes its time, as the real ones do.
    #[derive(Clone, Copy, Debug)]
    struct SlowToGo<'a> {
        /// Until when it runs, once it was started.
        until: &'a Mutex<Option<Instant>>,
        /// Whether the person opened something in it while it drew.
        used: bool,
        /// How many times it still says that it can't quit yet, and goes away by itself then.
        refuses: &'a AtomicUsize,
        goes_by_itself: bool,
        /// Whether it was to quit, each time it was left.
        left: &'a Mutex<Vec<bool>>,
        /// Whether it was spoken to when it wasn't running, which starts it anew.
        woken: &'a AtomicBool,
    }

    impl SlowToGo<'_> {
        fn runs_for(self, time: Duration) {
            *self.until.lock().unwrap() = Some(Instant::now() + time);
        }
    }

    impl Draws for SlowToGo<'_> {
        fn is_installed(self) -> bool {
            true
        }
        fn is_running(self) -> bool {
            self.until.lock().unwrap().is_some_and(|until| Instant::now() < until)
        }
        fn takes_a_copy(self) -> bool {
            true
        }
        fn to_open(self) -> Option<String> {
            None
        }
        fn draw(self, file: &Path, folder: &Path) -> Result<PathBuf, String> {
            self.runs_for(Duration::from_secs(3600));
            let pdf = folder.join("slides.pdf");
            std::fs::copy(file, &pdf).unwrap();
            Ok(pdf)
        }
        fn leave(self, _ours: &str, quit: bool) -> Left {
            self.left.lock().unwrap().push(quit);
            if !self.is_running() {
                self.woken.store(true, SeqCst);
                self.runs_for(Duration::from_secs(3600));
            }
            if !quit || self.used {
                return Left::Stays;
            }
            if self.refuses.load(SeqCst) > 0 {
                self.refuses.fetch_sub(1, SeqCst);
                if self.goes_by_itself {
                    self.runs_for(Duration::ZERO);
                }
                return Left::NotYet;
            }
            self.runs_for(Duration::from_millis(400));
            Left::Quits
        }
    }

    /// The app was still closing after one file when the next asked whether it ran: it was taken for one
    /// the person had open, and stayed open after the last.
    #[test]
    fn an_app_started_for_several_files_is_gone_after_the_last() {
        let folder = crate::test_folder::folder();
        let file = folder.join("Talk.key");
        std::fs::write(&file, "a").unwrap();
        let (until, left) = (Mutex::new(None), Mutex::new(Vec::new()));
        let (refuses, woken) = (AtomicUsize::new(0), AtomicBool::new(false));
        let app = SlowToGo {
            until: &until,
            used: false,
            refuses: &refuses,
            goes_by_itself: false,
            left: &left,
            woken: &woken,
        };
        for _ in 0..3 {
            to_pdf_by(&[app], &file, &folder.join("work")).unwrap();
        }
        assert_eq!(*left.lock().unwrap(), [true; 3], "told to quit after each");
        assert!(!app.is_running());

        // The person opens something in it while it draws: it stays, nobody waits for it to go, and with
        // the next file it is one that was open.
        left.lock().unwrap().clear();
        let began = Instant::now();
        for _ in 0..2 {
            to_pdf_by(&[SlowToGo { used: true, ..app }], &file, &folder.join("work")).unwrap();
        }
        assert!(app.is_running() && began.elapsed() < TIME_TO_GO / 2);
        assert_eq!(*left.lock().unwrap(), [true], "asked once, while it was ours");
        assert!(!woken.load(SeqCst));
    }

    /// One started seconds ago can refuse to quit: it is asked again. One that went away by itself
    /// meanwhile isn't, which would start it anew, and leave it open.
    #[test]
    fn an_app_that_wont_quit_yet_is_asked_again_and_one_that_is_gone_is_left_alone() {
        let (until, left) = (Mutex::new(None), Mutex::new(Vec::new()));
        let (refuses, woken) = (AtomicUsize::new(2), AtomicBool::new(false));
        let app = SlowToGo {
            until: &until,
            used: false,
            refuses: &refuses,
            goes_by_itself: false,
            left: &left,
            woken: &woken,
        };
        let again = Duration::from_millis(5);
        app.runs_for(Duration::from_secs(3600));
        leave(app, "ours", true, again);
        assert_eq!((left.lock().unwrap().len(), app.is_running()), (3, false), "refused twice, then it went");

        left.lock().unwrap().clear();
        refuses.store(1, SeqCst);
        app.runs_for(Duration::from_secs(3600));
        leave(SlowToGo { goes_by_itself: true, ..app }, "ours", true, again);
        assert_eq!(left.lock().unwrap().len(), 1, "gone by itself");
        leave(app, "ours", true, again);
        assert_eq!(left.lock().unwrap().len(), 1, "it wasn't there");
        assert!(!woken.load(SeqCst) && !app.is_running());
    }

    /// One of two apps side by side: whether it is there, and whether it draws or waits for an answer.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct OfTwo(&'static str, bool, bool);

    impl Draws for OfTwo {
        fn is_installed(self) -> bool {
            self.1
        }
        fn is_running(self) -> bool {
            false
        }
        fn takes_a_copy(self) -> bool {
            true
        }
        fn to_open(self) -> Option<String> {
            Some(self.0.to_owned())
        }
        fn draw(self, file: &Path, folder: &Path) -> Result<PathBuf, String> {
            let pdf = folder.join("slides.pdf");
            std::fs::copy(file, &pdf).unwrap();
            if self.2 { Ok(pdf) } else { Err(too_long().to_owned()) }
        }
        fn leave(self, _ours: &str, _quit: bool) -> Left {
            Left::Quits
        }
    }

    /// An app that waits for an answer nobody sees said only that it took too long: the person is told
    /// which app to open. Another that is there is asked first.
    #[test]
    fn an_app_that_waits_for_an_answer_is_named_once_no_other_draws() {
        let folder = crate::test_folder::folder();
        let file = folder.join("Talk.key");
        std::fs::write(&file, "a").unwrap();
        let draw = |apps: [OfTwo; 2]| to_pdf_by(&apps, &file, &folder.join("work")).map(|(_, app)| app.0);
        let (newer, older) = (OfTwo("Newer", true, true), OfTwo("Older", true, true));
        assert_eq!(draw([newer, older]), Ok("Newer"));
        assert_eq!(draw([OfTwo("Newer", false, true), older]), Ok("Older"), "the only one installed");
        assert_eq!(draw([OfTwo("Newer", true, false), older]), Ok("Older"), "the first waits for an answer");
        let said = draw([OfTwo("Newer", false, true), OfTwo("Older", true, false)]).unwrap_err();
        assert!(said.contains("Older doesn't answer") && said.contains("open Older"), "{said}");
    }

    #[test]
    fn what_an_app_says_as_it_is_left_tells_whether_it_goes() {
        let said = |said: &str| Err(said.to_owned());
        assert_eq!(left_as(Ok(()), true), Left::Quits);
        assert_eq!(left_as(Ok(()), false), Left::Stays);
        assert_eq!(left_as(said("execution error: User canceled. (-128)"), true), Left::NotYet);
        assert_eq!(left_as(said("execution error: Application isn\u{2019}t running. (-600)"), true), Left::NotYet);
        assert_eq!(left_as(said("execution error: something is open in it (-2700)"), true), Left::Stays);
    }

    #[test]
    fn an_app_that_never_goes_is_not_waited_for_long() {
        let began = Instant::now();
        wait_until_gone(|| true, Duration::from_millis(250));
        assert!((250..5000).contains(&began.elapsed().as_millis()), "{:?}", began.elapsed());
    }

    /// Files brought in together are drawn one after another, each from a copy with a name of its
    /// own, and each gets its own PDF.
    #[test]
    fn files_brought_in_together_are_drawn_one_at_a_time_from_copies_of_their_own() {
        let folder = crate::test_folder::folder();
        let (at_once, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let started = AtomicBool::new(false);
        let (given, left) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        let app = StandIn {
            running: false,
            works: true,
            started: &started,
            at_once: &at_once,
            most: &most,
            given: &given,
            left: &left,
        };
        std::thread::scope(|threads| {
            for name in ["One", "Two", "Three"] {
                let folder = &folder;
                threads.spawn(move || {
                    let file = folder.join(format!("{name}.pptx"));
                    std::fs::write(&file, name).unwrap();
                    let (pdf, _) = to_pdf_by(&[app], &file, &folder.join(name)).unwrap();
                    assert_eq!(std::fs::read_to_string(pdf).unwrap(), name);
                    assert_eq!(std::fs::read_to_string(file).unwrap(), name, "the file itself is left alone");
                });
            }
        });
        assert_eq!(most.load(SeqCst), 1, "one at a time");
        let (given, left) = (given.into_inner().unwrap(), left.into_inner().unwrap());
        assert_eq!((given.len(), left.len()), (3, 3));
        for (file, (ours, quit)) in given.iter().zip(&left) {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            assert!(name.starts_with(ours.as_str()) && ours.len() > 40 && name.ends_with(".pptx"), "{name}");
            assert!(*quit, "it wasn't running before");
        }
        assert!(given[0] != given[1] && given[1] != given[2] && given[0] != given[2]);
    }

    /// An app that was open stays open; what it still has of ours after a failure is closed.
    #[test]
    fn an_app_that_was_open_is_never_asked_to_quit() {
        let folder = crate::test_folder::folder();
        let file = folder.join("Talk.pptx");
        std::fs::write(&file, "a").unwrap();
        let (at_once, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let started = AtomicBool::new(false);
        let (given, left) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        let app = StandIn {
            running: true,
            works: true,
            started: &started,
            at_once: &at_once,
            most: &most,
            given: &given,
            left: &left,
        };
        to_pdf_by(&[app], &file, &folder.join("work")).unwrap();
        assert!(left.lock().unwrap().is_empty(), "nothing to do: its script closed our document");
        assert!(to_pdf_by(&[StandIn { works: false, ..app }], &file, &folder.join("work")).is_err());
        let left = left.into_inner().unwrap();
        assert!(matches!(&left[..], [(_, false)]), "{left:?}");
    }

    /// Some of these files are a folder underneath.
    #[test]
    fn a_file_that_is_a_folder_underneath_is_copied_whole() {
        let folder = crate::test_folder::folder();
        let file = folder.join("Talk.key");
        std::fs::create_dir_all(file.join("Data")).unwrap();
        std::fs::write(file.join("Data/a"), "a").unwrap();
        copy_file_or_package(&file, &folder.join("Copy.key")).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join("Copy.key/Data/a")).unwrap(), "a");
    }

    /// A locked file's copy isn't locked, so it can be deleted again.
    #[test]
    fn the_copy_of_a_locked_file_can_be_deleted() {
        let folder = crate::test_folder::folder();
        let (file, work) = (folder.join("Talk.pptx"), folder.join("work"));
        std::fs::write(&file, "a").unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let lock = |on: bool| {
            let mut may = std::fs::metadata(&file).unwrap().permissions();
            may.set_readonly(on);
            std::fs::set_permissions(&file, may).unwrap();
        };
        lock(true);
        #[cfg(target_os = "macos")]
        let chflags = |how: &str| Command::new("/usr/bin/chflags").arg(how).arg(&file).status().unwrap();
        #[cfg(target_os = "macos")]
        chflags("uchg");
        let copy = Ours::new().copy(&file, &work);
        #[cfg(target_os = "macos")]
        chflags("nouchg");
        lock(false);
        let copy = copy.unwrap();
        assert!(!std::fs::metadata(&copy).unwrap().permissions().readonly());
        std::fs::remove_dir_all(&work).unwrap();
        assert!(!copy.exists());
    }

    /// A download stays one: its copy has the system's mark, and can still be deleted.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_copy_of_a_download_has_its_mark_and_can_be_deleted() {
        let folder = crate::test_folder::folder();
        let (marked, plain, work) = (folder.join("Marked.pptx"), folder.join("Plain.pptx"), folder.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        for file in [&marked, &plain] {
            std::fs::write(file, "a").unwrap();
        }
        #[cfg(target_os = "macos")]
        let (put, mark_of) = (
            || {
                let mut command = Command::new("/usr/bin/xattr");
                let put = command.args(["-w", DOWNLOAD_MARK, "0083;00000000;Safari;"]).arg(&marked).status();
                assert!(put.unwrap().success());
            },
            |file: &Path| {
                let read = Command::new("/usr/bin/xattr").args(["-p", DOWNLOAD_MARK]).arg(file).output().unwrap();
                read.status.success().then(|| String::from_utf8_lossy(&read.stdout).trim().to_owned())
            },
        );
        #[cfg(windows)]
        let (put, mark_of) = (
            || std::fs::write(download_mark_of(&marked), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap(),
            |file: &Path| std::fs::read_to_string(download_mark_of(file)).ok(),
        );
        put();
        let copy = Ours::new().copy(&marked, &work).unwrap();
        assert!(mark_of(&copy).is_some());
        assert_eq!(mark_of(&copy), mark_of(&marked));
        let copy = Ours::new().copy(&plain, &work).unwrap();
        assert_eq!(mark_of(&copy), None, "one with no mark comes without");
        std::fs::remove_dir_all(&work).unwrap();
        assert!(!work.exists());
    }

    /// A copy that broke off is no copy: the next app isn't given it, and nothing of it stays.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_broke_off_is_never_used() {
        use std::os::unix::fs::PermissionsExt;
        let folder = crate::test_folder::folder();
        let (file, work) = (folder.join("Talk.key"), folder.join("work"));
        std::fs::create_dir_all(&file).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        let shut = file.join("Index");
        std::fs::write(&shut, "a").unwrap();
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&shut).is_ok() {
            return; // Run by an administrator, whom nothing is shut to.
        }
        let ours = Ours::new();
        assert!(ours.copy(&file, &work).is_err());
        assert!(ours.copy(&file, &work).is_err(), "asked again by the next app");
        assert_eq!(std::fs::read_dir(&work).unwrap().count(), 0);
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(ours.copy(&file, &work).unwrap().join("Index").is_file());
    }

    /// What the scripts say: only the document with our copy's name is touched, and an app is quit
    /// in one place, where nothing is open in it any more.
    #[test]
    fn the_scripts_touch_only_our_document_and_quit_only_an_empty_app() {
        let exporters = [Program::ScriptExportsNewer, Program::ScriptExports];
        let drawing = exporters.map(|program| exporting_script(program.exporter_id().unwrap()));
        for script in drawing.iter().map(String::as_str).chain([SAVING_SCRIPT]) {
            assert!(script.contains("starts with ourName") && script.contains("error \"The file didn't open"));
            let closes: Vec<_> = script.lines().map(str::trim).filter(|line| line.starts_with("close ")).collect();
            assert!(matches!(closes[..], ["close theDocument saving no" | "close presentation theName saving no"]));
            for never in ["quit", "active presentation", "front document", "openBefore"] {
                assert!(!script.contains(never), "{never}: {script}");
            }
        }
        for program in [exporters[0], exporters[1], Program::ScriptSaves] {
            let script = tidying_script(program).unwrap();
            let quits: Vec<_> = script.lines().filter(|line| line.contains("then quit")).collect();
            assert!(matches!(quits[..], [line] if line.contains("s) is 0 then quit")), "{script}");
            // One that stays says so, or it would be waited for.
            assert!(script.contains("s) is not 0 then error"), "{script}");
            // By what stays the document's own, never by its place, which changes at any moment.
            let by = if program == Program::ScriptSaves {
                "close presentation (item place of ourNames) saving no"
            } else {
                "if theName starts with ourName then close document id docId saving no"
            };
            let closes: Vec<_> = script.lines().map(str::trim).filter(|line| line.contains("close ")).collect();
            assert_eq!(closes, [by], "{script}");
            assert!(!script.contains("EXPORTER"), "{script}");
        }
        assert_eq!(tidying_script(Program::Headless), None);
        assert_eq!(TIDYING_ON_WINDOWS.matches("Quit()").count(), 1);
        assert!(TIDYING_ON_WINDOWS.contains("if ($open -ne 0) { throw "));
        assert!(TIDYING_ON_WINDOWS.contains("-and $open -eq 0) { $app.Quit() }"));
        assert!(TIDYING_ON_WINDOWS.contains("StartsWith($env:SP_PPT_OURS)) { $presentation.Close() }"));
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
