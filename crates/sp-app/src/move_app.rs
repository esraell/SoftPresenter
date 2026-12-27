//! Moving SoftPresenter into the Applications folder, on a Mac.
//!
//! SoftPresenter for Mac comes as a disk image, to drag onto the Applications shortcut in it, and
//! as the zip its updater uses. Started from anywhere else (the disk image itself, the Downloads
//! folder, the read-only folder macOS runs a downloaded app from until it is moved (App
//! Translocation), a USB drive), it offers, over the window as it starts: Move to Applications,
//! Not Now, or Don't Ask Again (remembered in the data folder). A copy left elsewhere can't be
//! replaced by an update, and macOS runs it from a new read-only folder each time.
//!
//! Where SoftPresenter counts as installed is the rule the sp command uses
//! (`cli_install::installed_place`): inside `/Applications` or `~/Applications`.
//!
//! Move, on a thread of its own:
//! - copies the app into `/Applications` if this account may write there, otherwise into
//!   `~/Applications`, so an account that isn't an administrator never needs a password and its
//!   updates stay password-free ([`destination`]); a SoftPresenter already in one of them is
//!   replaced, and goes to the Trash, unless it is running: it is never ended, and the offer asks
//!   for it to be quit first;
//! - copies with `ditto` to a hidden name beside it, then renames it into place;
//! - takes macOS's downloaded-from-the-internet mark off the copy: macOS checked the app when this
//!   copy opened, and a copy that kept the mark would be run from a read-only folder again (on
//!   macOS 11 it didn't open at all).
//!
//! Then this copy quits as Quit does, and once its program has ended the moved one is started
//! ([`start_moved`]). The moved copy finishes the move as it starts ([`finish_at_start`]): it
//! ejects the disk image this one came from and moves a Downloads original to the Trash, never
//! deleting anything. macOS's LaunchServices keeps a folder of an app it ran translocated open on
//! the disk image after that app has quit, so a plain eject fails; when that is all that holds the
//! image, it is ejected by force (it is read-only: nothing on it can be lost).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, Rect, Sense, pos2, vec2};

use crate::i18n::{t, tf};
use crate::kit::{self, Key};
use crate::quick_help::Hint;
use crate::studio::{TEXT, TEXT_DIM, fixed_semibold, paint_spaced, spaced};

/// The app's own name, in either Applications folder.
const BUNDLE: &str = "SoftPresenter.app";
/// The program in it.
const PROGRAM: &str = "Contents/MacOS/softpresenter";
/// The file in the data folder that remembers Don't Ask Again.
const NEVER_FILE: &str = "move-to-applications.txt";
const NEVER: &str = "never";
/// The file in the data folder the moved copy finishes the move from: what to eject and what to
/// move to the Trash.
const MOVED_FILE: &str = "moved-to-applications.txt";

/// What the copy's signature must say before macOS's mark of a download comes off it: Apple's
/// Developer ID, issued to SoftPresenter's team (Y6KYLALRVK), on the app SoftPresenter, and
/// notarized by Apple (`codesign -R`), the requirement the updater holds a new version to. A copy
/// signed any other way (ad hoc, another team, a changed file) keeps its mark and isn't moved.
pub const SIGNED_BY_US: &str = "identifier \"com.softpresenter.app\" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"Y6KYLALRVK\" and notarized";

/// Where the copy offering runs from, as the offer says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A disk image, mounted at this folder.
    DiskImage(PathBuf),
    /// The person's Downloads folder.
    Downloads,
    /// Anywhere else: this folder.
    Elsewhere(PathBuf),
}

/// Where Move puts the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    /// The Applications folder it goes into.
    pub folder: PathBuf,
    /// The Mac's Applications folder (for everyone), not the account's own.
    pub system: bool,
    /// A SoftPresenter already there is replaced.
    pub replaces: bool,
    /// A SoftPresenter in the Mac's Applications folder that this account can't change, left as
    /// it is.
    pub left_behind: bool,
}

/// What each Applications folder holds, as [`destination`] needs it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Looked {
    /// This account may write in the Mac's Applications folder (an administrator).
    pub system_writable: bool,
    pub system_has_copy: bool,
    pub user_has_copy: bool,
}

/// The two Applications folders: the Mac's and the account's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    pub system: PathBuf,
    pub user: PathBuf,
}

/// Where Move puts the app: where a SoftPresenter already is, so there is one copy; otherwise the
/// Mac's Applications folder if this account may write there, else its own. A copy in the Mac's
/// folder that this account can't replace is left as it is.
pub fn destination(folders: &Folders, looked: Looked) -> Destination {
    let system = |replaces| Destination { folder: folders.system.clone(), system: true, replaces, left_behind: false };
    let user = |replaces| Destination {
        folder: folders.user.clone(),
        system: false,
        replaces,
        left_behind: looked.system_has_copy && !looked.system_writable,
    };
    if looked.system_has_copy && looked.system_writable {
        system(true)
    } else if looked.user_has_copy {
        user(true)
    } else if looked.system_writable {
        system(false)
    } else {
        user(false)
    }
}

/// What a person answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Move,
    NotNow,
    Never,
}

/// How the offer stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Asking,
    /// Being copied, on its own thread.
    Moving,
    /// The SoftPresenter it would replace is open (its program at this path).
    Open,
    /// It couldn't be moved, and why.
    Failed(String),
    /// Moved: this copy quits and the moved one starts.
    Moved,
}

/// What a move did: the app in its new place, and what the moved copy is to tidy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub app: PathBuf,
    pub eject: Option<PathBuf>,
    pub trash: Option<PathBuf>,
}

/// The offer, shown over the window until it is answered.
pub struct Offer {
    /// The app as this program runs it (a translocated one's read-only folder).
    pub bundle: PathBuf,
    /// Where the app really is.
    pub original: PathBuf,
    pub from: Origin,
    pub to: Destination,
    pub state: State,
    /// The move's outcome, from its thread.
    outcome: Arc<Mutex<Option<Result<PathBuf, Problem>>>>,
    /// Handed to `main.rs` once, as the app quits.
    moved: Option<Moved>,
    /// Testing aid: the answer a test gives without a pointer, and when it was first drawn.
    pub answer_by_itself: Option<Answer>,
    first_drawn: Option<f64>,
}

impl Offer {
    pub fn new(bundle: PathBuf, original: PathBuf, from: Origin, to: Destination) -> Offer {
        Offer {
            bundle,
            original,
            from,
            to,
            state: State::Asking,
            outcome: Arc::default(),
            moved: None,
            answer_by_itself: None,
            first_drawn: None,
        }
    }
}

/// The app a program is part of: the `.app` three folders up (`X.app/Contents/MacOS/x`).
fn bundle_of(program: &Path) -> Option<PathBuf> {
    program.ancestors().nth(3).filter(|path| path.extension().is_some_and(|ext| ext == "app")).map(Path::to_path_buf)
}

/// The app this program runs in, on a Mac: what starting it again opens.
pub(crate) fn running_app() -> Option<PathBuf> {
    static APP: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    APP.get_or_init(|| std::env::current_exe().ok().filter(|_| cfg!(target_os = "macos")).and_then(|at| bundle_of(&at)))
        .clone()
}

/// For an app macOS runs translocated (`…/AppTranslocation/<id>/d/X.app`), the folder its
/// original is mounted at (`…/AppTranslocation/<id>`).
fn translocation_mount(bundle: &str) -> Option<&str> {
    const MARK: &str = "/AppTranslocation/";
    let at = bundle.find(MARK)? + MARK.len();
    let id = bundle[at..].find('/')?;
    bundle[at + id..].starts_with("/d/").then(|| &bundle[..at + id])
}

/// What is mounted at `point`, from the mount table (`/sbin/mount`: `WHAT on POINT (kind, …)`).
/// For a translocated app it is the original app.
fn mount_source(table: &str, point: &str) -> Option<String> {
    let marker = format!(" on {point} (");
    table.lines().find_map(|line| line.find(&marker).map(|at| line[..at].to_owned()))
}

/// The folders disk images are mounted at, from `hdiutil info`: each image's volumes end its
/// lines, `/dev/diskNsM<tab>…<tab>/Volumes/Name`.
fn image_volumes(info: &str) -> Vec<String> {
    info.lines()
        .filter(|line| line.starts_with("/dev/disk"))
        .filter_map(|line| line.rsplit('\t').next())
        .map(str::trim)
        .filter(|point| point.starts_with('/'))
        .map(str::to_owned)
        .collect()
}

/// Whether `path` is inside `folder` (paths as text).
fn under(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches('/');
    !folder.is_empty() && path.starts_with(&format!("{folder}/"))
}

/// Where an app is, as the offer says it: on a disk image (`volumes`, the innermost that holds
/// it), in Downloads, or elsewhere.
fn from_of(original: &Path, home: &str, volumes: &[String]) -> Origin {
    let text = original.to_string_lossy();
    if let Some(volume) = volumes.iter().filter(|volume| under(&text, volume)).max_by_key(|volume| volume.len()) {
        return Origin::DiskImage(PathBuf::from(volume));
    }
    if !home.is_empty() && under(&text, &format!("{home}/Downloads")) {
        return Origin::Downloads;
    }
    Origin::Elsewhere(original.parent().map_or_else(|| original.to_path_buf(), Path::to_path_buf))
}

/// Whether the offer is made, given where this program is (`program`, links resolved) and what
/// [`at_start`] found: never in a test copy unless a test asks for it, never from a place the app
/// is installed in (`installed`), never from a folder Cargo builds in, never for a program that
/// isn't in an app, and never after Don't Ask Again.
fn offered(program: &Path, test_copy: bool, asked_by_test: bool, installed: bool, never: bool) -> bool {
    if (test_copy && !asked_by_test) || installed || never {
        return false;
    }
    bundle_of(program).is_some() && !crate::cli_install::built_by_cargo(&program.to_string_lossy())
}

/// Whether Don't Ask Again was chosen, as the data folder remembers it.
fn never_remembered() -> bool {
    crate::bible_store::data_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join(NEVER_FILE)).ok())
        .is_some_and(|text| text.trim() == NEVER)
}

fn remember_never() {
    if let Some(dir) = crate::bible_store::data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = crate::whole_file::replace_note(&dir.join(NEVER_FILE), format!("{NEVER}\n").as_bytes()) {
            crate::applog::problem("applications", &format!("couldn't remember Don't Ask Again: {e}"));
        }
    }
}

/// The two Applications folders. Testing aid: `SOFTPRESENTER_APPLICATIONS=<folder>[|<folder>]`
/// stands in for the Mac's Applications folder and, after `|`, the account's own (else
/// `~/Applications`), in a test copy only, so a test never writes in the real ones.
fn folders(home: &str) -> (Folders, bool) {
    let user = PathBuf::from(home).join("Applications");
    // Testing aid: stand-ins for the two Applications folders, in a test copy only.
    match crate::testing_aids::var("SOFTPRESENTER_APPLICATIONS") {
        Some(set) => {
            let mut parts = set.split('|').map(str::trim).filter(|part| !part.is_empty());
            let system = parts.next().map_or_else(|| PathBuf::from("/Applications"), PathBuf::from);
            let user = parts.next().map_or(user, PathBuf::from);
            (Folders { system, user }, true)
        }
        None => (Folders { system: PathBuf::from("/Applications"), user }, false),
    }
}

/// Whether this account may make files in a folder: tried with a folder made and taken away.
fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".softpresenter-can-write-{}", std::process::id()));
    let made = std::fs::create_dir(&probe).is_ok();
    let _ = std::fs::remove_dir(&probe);
    made
}

/// Runs a program and gives what it printed, or nothing if it didn't run or failed.
fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let done = std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).into_owned())
}

/// At start: the offer, if this copy runs from anywhere but an Applications folder (see
/// [`offered`]). Testing aid: `SOFTPRESENTER_MOVE_OFFER=ask` makes it in a test copy as in a
/// person's, and `move`, `later` or `never` also answers it so a moment after it is first drawn.
pub fn at_start(quiet: bool) -> Option<Offer> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    // Testing aid: the offer made in a test copy, and answered by itself.
    let aid = crate::testing_aids::var("SOFTPRESENTER_MOVE_OFFER");
    let program = crate::cli_install::this_program()?;
    let home = std::env::var("HOME").unwrap_or_default();
    let (folders, stand_ins) = folders(&home);
    let text = program.to_string_lossy();
    let installed = crate::cli_install::installed_place(&text, &home, "", true, false)
        || (stand_ins && [&folders.system, &folders.user].iter().any(|folder| under(&text, &folder.to_string_lossy())));
    let never = never_remembered();
    if !offered(&program, crate::cli_install::test_copy(quiet), aid.is_some(), installed, never) {
        if never && !installed {
            crate::applog::event("applications", "not offering to move to Applications: Don't Ask Again was chosen");
        }
        return None;
    }
    let bundle = bundle_of(&program)?;
    // A translocated app's original, from the mount table.
    let original = translocation_mount(&bundle.to_string_lossy())
        .and_then(|point| mount_source(&output_of("/sbin/mount", &[])?, point))
        .map_or_else(|| bundle.clone(), PathBuf::from);
    // A disk image mounts under /Volumes; only then is hdiutil asked which images are mounted.
    let volumes = if original.starts_with("/Volumes") {
        output_of("/usr/bin/hdiutil", &["info"]).map(|info| image_volumes(&info)).unwrap_or_default()
    } else {
        Vec::new()
    };
    let from = from_of(&original, &home, &volumes);
    let looked = Looked {
        system_writable: writable(&folders.system),
        system_has_copy: folders.system.join(BUNDLE).exists(),
        user_has_copy: folders.user.join(BUNDLE).exists(),
    };
    let to = destination(&folders, looked);
    crate::applog::event(
        "applications",
        &format!(
            "offering to move to Applications: running from {} ({:?}{}), would move to {}{}",
            crate::cli_install::shown(&original),
            from,
            if original == bundle { String::new() } else { format!(", macOS runs it from {}", bundle.display()) },
            crate::cli_install::shown(&to.folder),
            if to.replaces { ", replacing the copy there" } else { "" }
        ),
    );
    let mut offer = Offer::new(bundle, original, from, to);
    offer.answer_by_itself = match aid.as_deref() {
        Some("move") => Some(Answer::Move),
        Some("later") => Some(Answer::NotNow),
        Some("never") => Some(Answer::Never),
        _ => None,
    };
    Some(offer)
}

/// Whether a SoftPresenter's program at this path is running, for any account (`ps`).
fn running_at(app: &Path) -> bool {
    let program = app.join(PROGRAM);
    let resolved = std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone());
    output_of("/bin/ps", &["-axww", "-o", "comm="]).is_some_and(|list| {
        list.lines().map(str::trim).any(|line| Path::new(line) == program || Path::new(line) == resolved)
    })
}

/// A program run for the move, its failure said with what it printed.
fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let done = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if done.status.success() {
        Ok(())
    } else {
        let said = String::from_utf8_lossy(&done.stderr);
        Err(format!("{program}: {}", said.trim()))
    }
}

/// Why a move didn't happen.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Problem {
    /// The SoftPresenter it would replace is open.
    Open,
    /// Anything else, said.
    Why(String),
}

impl From<String> for Problem {
    fn from(why: String) -> Problem {
        Problem::Why(why)
    }
}

/// The move itself (on its own thread): the app copied beside its place under a hidden name,
/// checked to be whole and signed as `signed` says (still marked as a download), unmarked, the one
/// there handed to `trash`, the copy renamed into place. Where it is now.
fn carry_out(
    from: &Path,
    folder: &Path,
    signed: &str,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Result<PathBuf, Problem> {
    std::fs::create_dir_all(folder).map_err(|e| {
        tf(
            "install.failed.folder",
            "the folder {folder} couldn\u{2019}t be made ({why})",
            &[("folder", &crate::cli_install::shown(folder)), ("why", &e.to_string())],
        )
    })?;
    let app = folder.join(BUNDLE);
    // A SoftPresenter there that is open is never replaced (asked again just before it goes).
    if app.exists() && running_at(&app) {
        return Err(Problem::Open);
    }
    let copy = folder.join(format!(".{BUNDLE}.moving-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    let result = (|| -> Result<(), Problem> {
        run("/usr/bin/ditto", &[from.as_os_str(), copy.as_os_str()])
            .map_err(|why| tf("install.failed.copy", "the copy couldn\u{2019}t be made ({why})", &[("why", &why)]))?;
        // The copy itself is checked, before its mark comes off: whole, and ours.
        let requirement = format!("-R={signed}");
        run(
            "/usr/bin/codesign",
            &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), requirement.as_ref(), copy.as_os_str()],
        )
        .map_err(|why| tf("install.failed.check", "the copy didn\u{2019}t check out ({why})", &[("why", &why)]))?;
        // The mark is taken off every file; xattr says so of each file that had none.
        let _ = run("/usr/bin/xattr", &["-dr".as_ref(), "com.apple.quarantine".as_ref(), copy.as_os_str()]);
        let marked = output_of(
            "/usr/bin/find",
            &[&copy.to_string_lossy(), "-xattrname", "com.apple.quarantine", "-print", "-quit"],
        );
        if marked.is_none_or(|found| !found.trim().is_empty()) {
            return Err(t("install.failed.mark", "the copy kept the mark of a download").to_owned().into());
        }
        if app.exists() {
            if running_at(&app) {
                return Err(Problem::Open);
            }
            trash(&app).map_err(|why| {
                tf(
                    "install.failed.trash",
                    "the SoftPresenter already there couldn\u{2019}t go to the Trash ({why})",
                    &[("why", &why)],
                )
            })?;
        }
        std::fs::rename(&copy, &app).map_err(|e| {
            tf("install.failed.rename", "the copy couldn\u{2019}t be put in place ({why})", &[("why", &e.to_string())])
                .into()
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&copy);
    }
    result.map(|()| app)
}

/// Starts the move on its own thread; the window is drawn again when it is done.
fn begin(offer: &mut Offer, ctx: &egui::Context) {
    offer.state = State::Moving;
    let (from, folder, outcome, wake) =
        (offer.bundle.clone(), offer.to.folder.clone(), offer.outcome.clone(), crate::repaints::waker(ctx));
    let started = std::thread::Builder::new().name("move to applications".to_owned()).spawn(move || {
        let done = carry_out(&from, &folder, SIGNED_BY_US, crate::sweep::to_trash);
        if let Ok(mut slot) = outcome.lock() {
            *slot = Some(done);
        }
        wake.wake();
    });
    if let Err(e) = started {
        offer.state = State::Failed(e.to_string());
    }
}

/// Takes in the move's outcome once its thread has one.
fn settle(offer: &mut Offer) {
    let Some(done) = offer.outcome.lock().ok().and_then(|mut slot| slot.take()) else { return };
    match done {
        Ok(app) => {
            crate::applog::event("applications", &format!("moved to {}", crate::cli_install::shown(&app)));
            offer.moved = Some(Moved {
                app,
                eject: match &offer.from {
                    Origin::DiskImage(volume) => Some(volume.clone()),
                    _ => None,
                },
                trash: (offer.from == Origin::Downloads).then(|| offer.original.clone()),
            });
            offer.state = State::Moved;
        }
        Err(Problem::Open) => {
            crate::applog::event("applications", "the SoftPresenter to replace is open: asked to quit it first");
            offer.state = State::Open;
        }
        Err(Problem::Why(why)) => {
            crate::applog::problem("applications", &format!("couldn't move to Applications: {why}"));
            offer.state = State::Failed(why);
        }
    }
}

/// The move done, once: this copy quits, and [`start_moved`] starts the moved one after.
pub fn take_moved(offer: &mut Option<Offer>) -> Option<Moved> {
    offer.as_mut().and_then(|offer| offer.moved.take())
}

/// The words of the offer, as the window shows them, in order: where it runs from and where
/// Move puts it, then what else happens.
pub fn words(offer: &Offer) -> Vec<String> {
    let mut lines = Vec::new();
    let place = match &offer.from {
        Origin::DiskImage(_) => t("install.from.image", "SoftPresenter is running from its disk image.").to_owned(),
        Origin::Downloads => {
            t("install.from.downloads", "SoftPresenter is running from your Downloads folder.").to_owned()
        }
        Origin::Elsewhere(folder) => tf(
            "install.from.elsewhere",
            "SoftPresenter is running from {folder}.",
            &[("folder", &crate::cli_install::shown(folder))],
        ),
    };
    let to = if offer.to.system {
        t(
            "install.to.system",
            "Move it to the Applications folder, where it opens like your other apps and updates can replace it.",
        )
        .to_owned()
    } else {
        tf(
            "install.to.user",
            "Move it to your own Applications folder ({folder}), where it opens like your other apps and updates can replace it: this account can\u{2019}t add apps to the Mac\u{2019}s Applications folder.",
            &[("folder", &crate::cli_install::shown(&offer.to.folder))],
        )
    };
    lines.push(format!("{place} {to}"));
    let mut then = Vec::new();
    if offer.to.replaces {
        then.push(t("install.replaces", "The SoftPresenter already there goes to the Trash."));
    }
    if offer.to.left_behind {
        then.push(t(
            "install.left_behind",
            "The SoftPresenter in the Mac\u{2019}s Applications folder stays as it is: this account can\u{2019}t change it.",
        ));
    }
    then.push(t("install.reopens", "SoftPresenter closes and opens again from there."));
    match offer.from {
        Origin::DiskImage(_) => then.push(t("install.ejects", "The disk image is ejected.")),
        Origin::Downloads => then.push(t("install.trashes", "The copy in Downloads goes to the Trash.")),
        Origin::Elsewhere(_) => {}
    }
    lines.push(then.join(" "));
    match &offer.state {
        State::Asking => {}
        State::Moving => lines.push(t("install.moving", "Moving SoftPresenter\u{2026}").to_owned()),
        State::Open => lines.push(
            t(
                "install.open",
                "The SoftPresenter already there is open, perhaps for another account. Quit it there, then choose Try Again. It is never closed for you.",
            )
            .to_owned(),
        ),
        State::Failed(why) => {
            lines.push(tf("install.failed", "SoftPresenter couldn\u{2019}t be moved: {why}.", &[("why", why)]))
        }
        State::Moved => lines.push(t("install.opening", "Opening SoftPresenter from the Applications folder\u{2026}").to_owned()),
    }
    lines
}

/// How wide the window is, edge to edge, and the room inside its frame, where the keys need no more.
const WIDE: f32 = 540.0;
const INSIDE: f32 = WIDE - 36.0;
const FOOT_TALL: f32 = 32.0;
const BETWEEN: f32 = 10.0;

/// The offer's window, over the operator's window (and the first-start setup) until answered.
/// The pointer does nothing outside it. Escape answers Not Now.
pub fn sheet(ui: &mut egui::Ui, offer: &mut Option<Offer>) {
    let Some(shown) = offer.as_mut() else { return };
    settle(shown);
    let now = ui.input(|input| input.time);
    let first = *shown.first_drawn.get_or_insert(now);
    let mut answer: Option<Answer> = None;
    kit::sheet(ui.ctx(), egui::Id::unique("move to applications"), vec2(0.0, -30.0), |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let inside = INSIDE.max(foot_wide(&foot_widths(ui, &shown.state)));
        ui.set_width(inside);
        let (row, _) = ui.allocate_exact_size(vec2(inside, 30.0), Sense::hover());
        kit::sheet_title(ui, row.left_center(), t("install.title", "Move to Applications?"));
        ui.add_space(8.0);
        for line in words(shown) {
            ui.add(egui::Label::new(egui::RichText::new(line).size(13.0).color(TEXT_DIM)).wrap());
            ui.add_space(10.0);
        }
        ui.add_space(6.0);
        answer = footer(ui, &shown.state, inside);
    });
    if matches!(shown.state, State::Moving | State::Moved) {
        answer = None;
    } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
        answer = Some(Answer::NotNow);
    }
    // Testing aid: a test's answer, given once, a second after the window first showed.
    if answer.is_none() && shown.state == State::Asking && now - first >= 1.0 {
        answer = shown.answer_by_itself.take();
    }
    if shown.state == State::Asking && shown.answer_by_itself.is_some() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    match answer {
        Some(Answer::Move) => {
            crate::applog::event("applications", "Move to Applications chosen");
            begin(shown, ui.ctx());
        }
        Some(Answer::NotNow) => {
            crate::applog::event("applications", "Not Now chosen: asked again next time");
            *offer = None;
        }
        Some(Answer::Never) => {
            crate::applog::event("applications", "Don't Ask Again chosen");
            remember_never();
            *offer = None;
        }
        None => {}
    }
}

/// The words of Move, or of Try Again after a refusal.
fn move_words(state: &State) -> &'static str {
    if matches!(state, State::Open | State::Failed(_)) {
        t("install.try_again", "Try Again")
    } else {
        t("install.move", "Move to Applications")
    }
}

/// How wide the keys are: Don't Ask Again, Not Now, and Move or Try Again.
fn foot_widths(ui: &egui::Ui, state: &State) -> [f32; 3] {
    [
        footer_key_width(ui, &[t("install.never", "Don\u{2019}t Ask Again")]),
        footer_key_width(ui, &[t("install.not_now", "Not Now")]).max(96.0),
        footer_key_width(ui, &[move_words(state)]).max(120.0),
    ]
}

/// The least room the keys need side by side, Don't Ask Again standing a little apart.
fn foot_wide(widths: &[f32; 3]) -> f32 {
    widths.iter().sum::<f32>() + 3.0 * BETWEEN
}

/// Where the keys are in their row: Don't Ask Again on the left, the other two on the right.
fn foot_places(row: Rect, widths: &[f32; 3]) -> [Rect; 3] {
    let key = |left: f32, wide: f32| Rect::from_min_size(pos2(left, row.min.y), vec2(wide, FOOT_TALL));
    let go = key(row.max.x - widths[2], widths[2]);
    [key(row.min.x, widths[0]), key(go.min.x - BETWEEN - widths[1], widths[1]), go]
}

/// The keys: Don't Ask Again on the left; Not Now and Move (Try Again after a refusal) on the
/// right, Move the one in colour. None while it moves.
fn footer(ui: &mut egui::Ui, state: &State, inside: f32) -> Option<Answer> {
    let (row, _) = ui.allocate_exact_size(vec2(inside, FOOT_TALL), Sense::hover());
    if matches!(state, State::Moving | State::Moved) {
        return None;
    }
    let move_hint = if matches!(state, State::Open | State::Failed(_)) {
        t("install.try_again.hint", "Try moving SoftPresenter to the Applications folder again.")
    } else {
        t("install.move.hint", "Copy SoftPresenter into the Applications folder and open it from there.")
    };
    let [never, not_now, go] = foot_places(row, &foot_widths(ui, state));
    let mut answer = None;
    if footer_key(ui, go, move_words(state), true).hint(move_hint).clicked() {
        answer = Some(Answer::Move);
    }
    if footer_key(ui, not_now, t("install.not_now", "Not Now"), false)
        .hint(t("install.not_now.hint", "Go on from here; SoftPresenter asks again when it next opens."))
        .clicked()
    {
        answer = Some(Answer::NotNow);
    }
    if footer_key(ui, never, t("install.never", "Don\u{2019}t Ask Again"), false)
        .hint(t("install.never.hint", "Go on from here, and don\u{2019}t offer to move SoftPresenter again."))
        .clicked()
    {
        answer = Some(Answer::Never);
    }
    answer
}

/// How wide a [`footer_key`] is that may say any of `wordings`.
pub(crate) fn footer_key_width(ui: &egui::Ui, wordings: &[&str]) -> f32 {
    let width = |words: &&str| spaced(ui, &words.to_uppercase(), fixed_semibold(11.0), TEXT, 0.88).size().x + 32.0;
    wordings.iter().map(width).fold(0.0, f32::max)
}

/// A key in the window's foot, as the New Presentation window's: the primary one in colour.
pub(crate) fn footer_key(ui: &egui::Ui, rect: Rect, label: &str, primary: bool) -> egui::Response {
    let id = ui.scope_id().with(("move footer", label));
    let mut look = Key::small();
    let mut ink = TEXT;
    if primary {
        look = Key {
            hover: kit::mixed(Color32::WHITE, kit::HOT, 0.12),
            top_light: 0.22,
            ..look.coloured(kit::HOT, kit::mixed(kit::HOT, Color32::BLACK, 0.45))
        };
        ink = Color32::WHITE;
    }
    let (response, face) = kit::key(ui, rect, id, &look);
    paint_spaced(ui, face.center(), Align2::CENTER_CENTER, &label.to_uppercase(), fixed_semibold(11.0), ink, 0.88);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response
}

/// For a test copy, what `open` is given so the moved copy is one too: a new copy (never one
/// already open), with this one's `SOFTPRESENTER_` settings (its data folder, socket, quiet).
fn test_copy_open_args(quiet: bool) -> Vec<String> {
    if !crate::cli_install::test_copy(quiet) {
        return Vec::new();
    }
    let mut args = vec!["-n".to_owned()];
    for (name, value) in std::env::vars_os() {
        let (Some(name), Some(value)) = (name.to_str(), value.to_str()) else { continue };
        if name.starts_with("SOFTPRESENTER_") {
            args.push("--env".to_owned());
            args.push(format!("{name}={value}"));
        }
    }
    args
}

/// Waits for the program whose number it is given to end (a minute at the most), then opens the
/// moved app as the Finder does, so macOS runs it from its new place. Everything comes as an
/// argument: the program's number, the app, then what else `open` is given.
///
/// macOS 11 keeps what it knew of the app that was at that path: opened at once after the move,
/// `open` fails with "kLSNoExecutableErr: The executable is missing" (seen on the 2014 Mac mini,
/// macOS 11.6). So the app is registered again with LaunchServices first, `open` is tried three
/// times, and as a last resort the program is started directly rather than not at all.
const WAITER: &str = r#"pid="$1"; app="$2"; shift 2
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 600 ]; do sleep 0.1; n=$((n + 1)); done
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
for try in 1 2 3; do
    [ -x "$lsregister" ] && "$lsregister" -f "$app"
    /usr/bin/open "$@" "$app" && exit 0
    sleep 1
done
exec "$app/Contents/MacOS/softpresenter"
"#;

/// As the app ends, after a move: leaves the moved copy what to tidy, and starts it once this
/// program has ended (it holds the data folder until then, which would turn the moved copy away).
pub fn start_moved(moved: &Moved, quiet: bool) {
    if let Some(dir) = crate::bible_store::data_dir() {
        let mut lines = String::new();
        if let Some(volume) = &moved.eject {
            lines.push_str(&format!("eject\t{}\n", volume.display()));
        }
        if let Some(original) = &moved.trash {
            lines.push_str(&format!("trash\t{}\n", original.display()));
        }
        if !lines.is_empty()
            && let Err(e) = crate::whole_file::replace_note(&dir.join(MOVED_FILE), lines.as_bytes())
        {
            crate::applog::problem("applications", &format!("couldn't note what the moved copy tidies: {e}"));
        }
    }
    let mut command = std::process::Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(WAITER)
        .arg("softpresenter-move")
        .arg(std::process::id().to_string())
        .arg(&moved.app)
        .args(test_copy_open_args(quiet))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    match command.spawn() {
        Ok(_) => crate::applog::event(
            "applications",
            &format!("the copy in {} starts once this one has ended", crate::cli_install::shown(&moved.app)),
        ),
        Err(e) => crate::applog::problem("applications", &format!("couldn't start the moved copy: {e}")),
    }
}

/// What the moved copy was left to tidy, from [`MOVED_FILE`]'s lines.
fn tidy_list(text: &str) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut eject = None;
    let mut trash = None;
    for line in text.lines() {
        match line.split_once('\t') {
            Some(("eject", path)) if !path.is_empty() => eject = Some(PathBuf::from(path)),
            Some(("trash", path)) if !path.is_empty() => trash = Some(PathBuf::from(path)),
            _ => {}
        }
    }
    (eject, trash)
}

/// Whether the original may go to the Trash: a SoftPresenter app in the Downloads folder, and not
/// this program's own.
fn may_trash(original: &Path, home: &str, program: &Path) -> bool {
    let text = original.to_string_lossy();
    !home.is_empty()
        && under(&text, &format!("{home}/Downloads"))
        && original.extension().is_some_and(|ext| ext == "app")
        && !program.starts_with(original)
        && std::fs::read_to_string(original.join("Contents/Info.plist"))
            .is_ok_and(|plist| plist.contains("<string>com.softpresenter.app</string>"))
}

/// Whether everything that keeps a volume busy is macOS's LaunchServices (`lsd`), from `lsof -F
/// c`'s lines (`p<number>`, `c<name>`): it keeps a folder of an app it ran translocated open
/// after that app has quit.
fn only_launch_services(lsof: &str) -> bool {
    let mut names = lsof.lines().filter_map(|line| line.strip_prefix('c')).peekable();
    names.peek().is_some() && names.all(|name| name == "lsd")
}

/// Ejects the disk image at `volume`: plainly, and when only LaunchServices holds it, by force.
fn eject(volume: &Path) -> Result<(), String> {
    let point = volume.to_string_lossy().into_owned();
    let mounted = output_of("/usr/bin/hdiutil", &["info"]).is_some_and(|info| image_volumes(&info).contains(&point));
    if !mounted {
        return Ok(());
    }
    for _ in 0..3 {
        if run("/usr/bin/hdiutil", &["detach".as_ref(), volume.as_os_str()]).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let holders = std::process::Command::new("/usr/sbin/lsof")
        .args(["-F", "c", "--"])
        .arg(volume)
        .output()
        .map(|done| String::from_utf8_lossy(&done.stdout).into_owned())
        .unwrap_or_default();
    if only_launch_services(&holders) {
        crate::applog::event("applications", "only macOS's LaunchServices holds the disk image: ejected by force");
        run("/usr/bin/hdiutil", &["detach".as_ref(), "-force".as_ref(), volume.as_os_str()])
    } else {
        Err(format!(
            "it is in use: {}",
            holders.lines().filter_map(|line| line.strip_prefix('c')).collect::<Vec<_>>().join(", ")
        ))
    }
}

/// As a copy starts in an Applications folder after a move: ejects the disk image the copy before
/// came from and moves a Downloads original to the Trash, on a thread of its own, then `told`
/// what to tell the operator. Nothing in a copy that isn't in an Applications folder.
pub fn finish_at_start(told: impl FnOnce(String) + Send + 'static) {
    let Some(file) = crate::bible_store::data_dir().map(|dir| dir.join(MOVED_FILE)) else { return };
    let Ok(text) = std::fs::read_to_string(&file) else { return };
    // Taken away first, so a copy that stops part way never tries again.
    let _ = std::fs::remove_file(&file);
    let Some(program) = crate::cli_install::this_program() else { return };
    let home = std::env::var("HOME").unwrap_or_default();
    let (folders, _) = folders(&home);
    let in_place = crate::cli_install::installed_place(&program.to_string_lossy(), &home, "", true, false)
        || [&folders.system, &folders.user].iter().any(|folder| program.starts_with(folder));
    if !in_place {
        crate::applog::event("applications", "a move's tidying left undone: this copy isn't in an Applications folder");
        return;
    }
    let (volume, original) = tidy_list(&text);
    let work = move || {
        let mut said = vec![t("install.done", "SoftPresenter now opens from the Applications folder.").to_owned()];
        if let Some(volume) = volume.filter(|volume| !program.starts_with(volume)) {
            match eject(&volume) {
                Ok(()) => {
                    crate::applog::event("applications", &format!("ejected {}", volume.display()));
                    said.push(t("install.done.ejected", "The disk image was ejected.").to_owned());
                }
                Err(why) => {
                    crate::applog::problem("applications", &format!("couldn't eject {}: {why}", volume.display()));
                    said.push(
                        t(
                            "install.done.not_ejected",
                            "The disk image couldn\u{2019}t be ejected: eject it in the Finder.",
                        )
                        .to_owned(),
                    );
                }
            }
        }
        if let Some(original) = original {
            let outcome = if may_trash(&original, &home, &program) {
                crate::sweep::to_trash(&original)
            } else {
                Err("not a SoftPresenter in Downloads".to_owned())
            };
            match outcome {
                Ok(()) => {
                    crate::applog::event(
                        "applications",
                        &format!("moved {} to the Trash", crate::cli_install::shown(&original)),
                    );
                    said.push(t("install.done.trashed", "The copy in Downloads went to the Trash.").to_owned());
                }
                Err(why) => {
                    crate::applog::problem(
                        "applications",
                        &format!("couldn't move {} to the Trash: {why}", crate::cli_install::shown(&original)),
                    );
                    said.push(
                        t(
                            "install.done.not_trashed",
                            "The copy in Downloads couldn\u{2019}t go to the Trash: drag it there yourself.",
                        )
                        .to_owned(),
                    );
                }
            }
        }
        told(said.join(" "));
    };
    if let Err(e) = std::thread::Builder::new().name("finish the move".to_owned()).spawn(work) {
        crate::applog::problem("applications", &format!("couldn't finish the move: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> Folders {
        Folders { system: PathBuf::from("/Applications"), user: PathBuf::from("/Users/a/Applications") }
    }

    #[test]
    fn the_offer_is_made_only_outside_an_applications_folder_and_never_in_a_test_copy_unless_asked() {
        let program = |path: &str| PathBuf::from(path);
        let image = program("/Volumes/SoftPresenter/SoftPresenter.app/Contents/MacOS/softpresenter");
        assert!(offered(&image, false, false, false, false), "from the disk image");
        let moved_aside =
            program("/private/var/folders/x/T/AppTranslocation/DA25/d/SoftPresenter.app/Contents/MacOS/softpresenter");
        assert!(offered(&moved_aside, false, false, false, false), "translocated");
        assert!(!offered(&image, false, false, true, false), "installed");
        assert!(!offered(&image, true, false, false, false), "a test copy");
        assert!(offered(&image, true, true, false, false), "a test copy that asks for it");
        assert!(!offered(&image, false, false, false, true), "after Don't Ask Again");
        let built =
            program("/Users/a/src/presentercraft/target/release/SoftPresenter.app/Contents/MacOS/softpresenter");
        assert!(!offered(&built, false, false, false, false), "a build folder");
        assert!(!offered(&program("/usr/local/bin/softpresenter"), false, false, false, false), "not in an app");
        // Where it counts as installed is the sp command's rule.
        let installed = |path: &str| crate::cli_install::installed_place(path, "/Users/a", "", true, false);
        assert!(installed("/Applications/SoftPresenter.app/Contents/MacOS/softpresenter"));
        assert!(installed("/Users/a/Applications/SoftPresenter.app/Contents/MacOS/softpresenter"));
        assert!(!installed(&image.to_string_lossy()));
        assert!(!installed(&moved_aside.to_string_lossy()));
        assert!(!installed("/Users/a/Downloads/SoftPresenter.app/Contents/MacOS/softpresenter"));
    }

    /// The three keys stand apart in every language: in German and Russian, Don't Ask Again and
    /// Not Now ran into each other.
    #[test]
    fn the_keys_of_the_offer_never_touch_in_any_language() {
        use crate::i18n::{Language, with_language};
        let row = |wide: f32| Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, FOOT_TALL));
        for language in [Language::English, Language::Spanish, Language::Russian, Language::Ukrainian, Language::German]
        {
            with_language(language, || {
                for state in [State::Asking, State::Open] {
                    let ctx = egui::Context::default();
                    crate::ndi_download::testing::drawn(&ctx, Vec::new(), &mut |ui| {
                        let widths = foot_widths(ui, &state);
                        let inside = INSIDE.max(foot_wide(&widths));
                        let [never, not_now, go] = foot_places(row(inside), &widths);
                        assert!(never.min.x >= 0.0 && go.max.x <= inside + 0.5, "{language:?}: {never:?} {go:?}");
                        assert!(not_now.min.x - never.max.x >= BETWEEN - 0.5, "{language:?}: {never:?} {not_now:?}");
                        assert!(go.min.x - not_now.max.x >= BETWEEN - 0.5, "{language:?}: {not_now:?} {go:?}");
                        // With its frame, inside the least window (950 points).
                        assert!(inside + 36.0 <= 900.0, "{language:?}: {inside}");
                    });
                }
            });
        }
    }

    #[test]
    fn a_translocated_app_is_traced_to_its_original_through_the_mount_table() {
        // As macOS 11.6 ran an app from a disk image and from Downloads (16 December 2026).
        let bundle =
            "/private/var/folders/cm/5p_1/T/AppTranslocation/705302EC-6AE4-4E12-929D-2CB2901A4538/d/SoftPresenter.app";
        let point = "/private/var/folders/cm/5p_1/T/AppTranslocation/705302EC-6AE4-4E12-929D-2CB2901A4538";
        assert_eq!(translocation_mount(bundle), Some(point));
        assert_eq!(translocation_mount("/Applications/SoftPresenter.app"), None);
        assert_eq!(translocation_mount("/x/AppTranslocation/ID"), None);
        let table = format!(
            "/dev/disk1s5s1 on / (apfs, sealed, local, read-only, journaled)\n\
             /dev/disk2s1 on /Volumes/SoftPresenter 1 (hfs, local, nodev, nosuid, read-only, noowners, quarantine, mounted by a)\n\
             /Volumes/SoftPresenter 1/SoftPresenter.app on {point} (nullfs, local, nodev, nosuid, read-only, noowners, quarantine, nobrowse, mounted by a)\n\
             /Users/a/Downloads/SoftPresenter.app on {point}0 (nullfs, local, nodev, nosuid, read-only, nobrowse, mounted by a)\n"
        );
        assert_eq!(mount_source(&table, point).as_deref(), Some("/Volumes/SoftPresenter 1/SoftPresenter.app"));
        assert_eq!(mount_source(&table, &format!("{point}0")).as_deref(), Some("/Users/a/Downloads/SoftPresenter.app"));
        assert_eq!(mount_source(&table, "/nowhere"), None);
    }

    #[test]
    fn where_it_runs_from_is_told_apart() {
        // `hdiutil info`, as macOS 11.6 printed it.
        let info = "framework       : 609.140.2\ndriver          : 655.120.1\n================================================\n\
                    image-path      : /Users/a/Downloads/SoftPresenter.dmg\nimage-alias     : /Users/a/Downloads/SoftPresenter.dmg\n\
                    /dev/disk2\tGUID_partition_scheme\t\n/dev/disk2s1\t48465300-0000-11AA-AA11-00306543ECAC\t/Volumes/SoftPresenter 1\n";
        let volumes = image_volumes(info);
        assert_eq!(volumes, ["/Volumes/SoftPresenter 1"]);
        let from = |path: &str| from_of(Path::new(path), "/Users/a", &volumes);
        assert_eq!(
            from("/Volumes/SoftPresenter 1/SoftPresenter.app"),
            Origin::DiskImage(PathBuf::from("/Volumes/SoftPresenter 1"))
        );
        assert_eq!(from("/Users/a/Downloads/SoftPresenter.app"), Origin::Downloads);
        assert_eq!(from("/Users/a/Downloads/SoftPresenter-mac-dev/SoftPresenter.app"), Origin::Downloads);
        // A USB drive isn't a disk image: it is never ejected.
        assert_eq!(from("/Volumes/USB/SoftPresenter.app"), Origin::Elsewhere(PathBuf::from("/Volumes/USB")));
        assert_eq!(from("/Users/a/Desktop/SoftPresenter.app"), Origin::Elsewhere(PathBuf::from("/Users/a/Desktop")));
    }

    #[test]
    fn move_goes_where_a_copy_is_else_where_this_account_may_write() {
        let looked = |system_writable, system_has_copy, user_has_copy| Looked {
            system_writable,
            system_has_copy,
            user_has_copy,
        };
        let to = |looked| destination(&folders(), looked);
        // An administrator, nothing there yet: the Mac's folder.
        let admin = to(looked(true, false, false));
        assert!(admin.system && !admin.replaces && !admin.left_behind);
        assert_eq!(admin.folder, PathBuf::from("/Applications"));
        // Not an administrator: the account's own folder, with no password.
        let standard = to(looked(false, false, false));
        assert!(!standard.system && !standard.replaces && !standard.left_behind);
        assert_eq!(standard.folder, PathBuf::from("/Users/a/Applications"));
        // A copy there already is replaced, so there is one.
        assert!(to(looked(true, true, false)).replaces);
        assert!(to(looked(true, true, true)).system, "the Mac's copy wins when both are there");
        let own = to(looked(true, false, true));
        assert!(!own.system && own.replaces, "an administrator's own copy is replaced where it is");
        // The Mac's copy can't be changed by this account: it stays, and is said to.
        let beside = to(looked(false, true, false));
        assert!(!beside.system && !beside.replaces && beside.left_behind);
        assert!(to(looked(false, true, true)).replaces);
    }

    #[test]
    fn the_moved_copy_tidies_only_a_softpresenter_in_downloads_and_only_a_disk_image() {
        assert_eq!(
            tidy_list("eject\t/Volumes/SoftPresenter\ntrash\t/Users/a/Downloads/SoftPresenter.app\nother\tx\n"),
            (
                Some(PathBuf::from("/Volumes/SoftPresenter")),
                Some(PathBuf::from("/Users/a/Downloads/SoftPresenter.app"))
            )
        );
        assert_eq!(tidy_list("eject\t\n"), (None, None));
        // What `lsof -F c` printed for a disk image macOS 11.6 still held after its app quit.
        assert!(only_launch_services("p431\nclsd\nf5\nn/Volumes/SoftPresenter/SoftPresenter.app\n"));
        assert!(!only_launch_services("p431\nclsd\np77\ncPreview\n"));
        assert!(!only_launch_services(""));
        // Paths as a Mac writes them; the rest is about a Mac's folders.
        if !cfg!(unix) {
            return;
        }
        let dir = crate::test_folder::folder().join(format!("sp-move-test-{}", std::process::id()));
        let home = dir.to_string_lossy().into_owned();
        let app = dir.join("Downloads/SoftPresenter.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        let program = Path::new("/Applications/SoftPresenter.app/Contents/MacOS/softpresenter");
        assert!(!may_trash(&app, &home, program), "no Info.plist: not known to be SoftPresenter");
        std::fs::write(
            app.join("Contents/Info.plist"),
            "<key>CFBundleIdentifier</key>\n<string>com.softpresenter.app</string>",
        )
        .unwrap();
        assert!(may_trash(&app, &home, program));
        assert!(!may_trash(&app, &home, &app.join("Contents/MacOS/softpresenter")), "never this program's own");
        assert!(!may_trash(&app, "/Users/someone-else", program), "only in this account's Downloads");
        let elsewhere = dir.join("Desktop/SoftPresenter.app");
        std::fs::create_dir_all(elsewhere.join("Contents")).unwrap();
        std::fs::copy(app.join("Contents/Info.plist"), elsewhere.join("Contents/Info.plist")).unwrap();
        assert!(!may_trash(&elsewhere, &home, program), "not in Downloads");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_words_say_where_from_where_to_and_what_else_happens() {
        crate::i18n::with_language(crate::i18n::Language::English, the_words_in_english);
    }

    fn the_words_in_english() {
        let offer = |from: Origin, to: Destination| {
            Offer::new(PathBuf::from("/x/SoftPresenter.app"), PathBuf::from("/x/SoftPresenter.app"), from, to)
        };
        let system =
            Destination { folder: PathBuf::from("/Applications"), system: true, replaces: true, left_behind: false };
        let said = words(&offer(Origin::DiskImage(PathBuf::from("/Volumes/SoftPresenter")), system.clone())).join("\n");
        assert!(said.contains("its disk image") && said.contains("already there goes to the Trash"), "{said}");
        assert!(said.contains("disk image is ejected"), "{said}");
        let user = Destination {
            folder: PathBuf::from("/Users/a/Applications"),
            system: false,
            replaces: false,
            left_behind: true,
        };
        let said = words(&offer(Origin::Downloads, user)).join("\n");
        assert!(said.contains("Downloads folder") && said.contains("your own Applications folder"), "{said}");
        assert!(said.contains("stays as it is") && said.contains("goes to the Trash"), "{said}");
        let mut open = offer(Origin::Elsewhere(PathBuf::from("/Volumes/USB")), system);
        open.state = State::Open;
        let said = words(&open).join("\n");
        assert!(said.contains("/Volumes/USB") && said.contains("never closed for you"), "{said}");
        assert!(!said.contains("ejected") && !said.contains("Downloads"), "{said}");
    }

    /// codesign reads the requirement as written (a syntax error would refuse every copy alike)
    /// and holds Apple's own apps, which aren't ours, to it.
    #[test]
    fn the_copy_must_be_signed_by_softpresenters_team() {
        assert!(
            SIGNED_BY_US.contains(r#"leaf[subject.OU] = "Y6KYLALRVK""#) && SIGNED_BY_US.ends_with(" and notarized")
        );
        let calculator = Path::new("/System/Applications/Calculator.app");
        if !cfg!(target_os = "macos") || !calculator.is_dir() {
            return;
        }
        let check = |requirement: &str| {
            let requirement = format!("-R={requirement}");
            run("/usr/bin/codesign", &["--verify".as_ref(), requirement.as_ref(), calculator.as_os_str()])
        };
        let why = check(SIGNED_BY_US).unwrap_err();
        assert!(!why.contains("syntax") && !why.contains("unexpected"), "{why}");
        assert!(check("anchor apple").is_ok(), "codesign itself works");
    }

    #[test]
    fn a_move_copies_unmarks_and_replaces_the_copy_there() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let dir = crate::test_folder::folder().join(format!("sp-move-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A small app, signed ad hoc so codesign can check the copy, marked as downloaded.
        let source = dir.join("Downloads/SoftPresenter.app");
        std::fs::create_dir_all(source.join("Contents/MacOS")).unwrap();
        std::fs::write(
            source.join("Contents/Info.plist"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>com.softpresenter.app</string>\
             <key>CFBundleExecutable</key><string>softpresenter</string></dict></plist>\n",
        )
        .unwrap();
        std::fs::copy("/bin/echo", source.join(PROGRAM)).unwrap();
        run("/usr/bin/codesign", &["--force".as_ref(), "--sign".as_ref(), "-".as_ref(), source.as_os_str()]).unwrap();
        run(
            "/usr/bin/xattr",
            &[
                "-w".as_ref(),
                "com.apple.quarantine".as_ref(),
                "0083;00000000;Safari;".as_ref(),
                source.join(PROGRAM).as_os_str(),
            ],
        )
        .unwrap();
        let folder = dir.join("Applications");
        // The Trash, for the test: a folder of its own.
        let bin = dir.join("Trash");
        std::fs::create_dir_all(&bin).unwrap();
        let trashed = std::sync::atomic::AtomicUsize::new(0);
        let trash = |path: &Path| {
            let n = trashed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::fs::rename(path, bin.join(n.to_string())).map_err(|e| e.to_string())
        };
        // A copy signed ad hoc isn't ours: it keeps its mark, and nothing is put in place.
        let refused = carry_out(&source, &folder, SIGNED_BY_US, trash);
        assert!(matches!(&refused, Err(Problem::Why(_))), "{refused:?}");
        assert!(std::fs::read_dir(&folder).unwrap().next().is_none(), "nothing left in the folder");
        assert_eq!(trashed.load(std::sync::atomic::Ordering::Relaxed), 0);
        // The test's own app passes a requirement it meets (its identifier, signed ad hoc).
        let ours = "identifier \"com.softpresenter.app\"";
        let app = carry_out(&source, &folder, ours, trash).unwrap();
        assert_eq!(app, folder.join(BUNDLE));
        assert!(app.join(PROGRAM).exists() && source.exists(), "copied, the original left for the moved copy");
        let marked = output_of("/usr/bin/find", &[&app.to_string_lossy(), "-xattrname", "com.apple.quarantine"]);
        assert_eq!(marked.as_deref().map(str::trim), Some(""), "the mark is taken off");
        // Again over it: the one there is replaced, and no hidden copy is left beside it.
        let app = carry_out(&source, &folder, ours, trash).unwrap();
        assert!(app.join(PROGRAM).exists());
        assert_eq!(trashed.load(std::sync::atomic::Ordering::Relaxed), 1, "the one there went to the Trash");
        let names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [BUNDLE]);
        // One that doesn't check out is never put in place, and the one there stays.
        std::fs::write(source.join(PROGRAM), b"changed after signing").unwrap();
        assert!(matches!(carry_out(&source, &folder, ours, trash), Err(Problem::Why(_))));
        assert_eq!(trashed.load(std::sync::atomic::Ordering::Relaxed), 1, "the one there wasn't touched");
        assert!(app.join(PROGRAM).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
