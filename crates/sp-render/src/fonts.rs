//! The fonts slide text is laid out and drawn in, and where their data comes from.
//!
//! The computer's fonts are looked for once, by the first thread that needs them (never the
//! thread that draws the screens): their names and the files each family is in, kept in one
//! collection that every [`Fonts`] starts from. A font file's data is had the first time text is
//! laid out in that font, and kept for every thread, so each file is opened once and only the
//! fonts slides use are opened at all.
//!
//! A font file is never mapped where another program could change it. A mapped file that
//! another program cuts short or writes over while the app runs (a font manager, a system
//! update, installing a font) kills the app with a bus error the next time a letter is shaped
//! or drawn from it, and nothing can catch that. So a font file's data is had in the first of
//! these ways that can be done:
//!
//! - On a Mac, a file on the system volume the computer started from is mapped where it is:
//!   that volume is a read-only snapshot, which nothing can write to while the system runs.
//!   The large fonts the shaper falls back on are there (the emoji font is 188 MB).
//! - A file of [`COPY_FROM`] or more anywhere else is copied, on a Mac or Linux, into a folder
//!   only this user may enter (see [`copies_folder_on`]); the copy is opened, its name removed,
//!   and the copy mapped. On a Mac's own disk the copy is a clone, made at once and taking no
//!   room until the original changes; whatever then happens to the original leaves the copy as
//!   it was.
//! - Anything else (most fonts, all of them on Windows, or when a copy can't be made) is read
//!   whole into memory the app owns.
//!
//! A map costs memory only for the parts of a font that are used, and the system can let those
//! go again; a font read whole costs its whole size until the app quits. The font library was
//! changed for this: `third_party/fontique/PROVENANCE.md`.
//!
//! The thread that draws the screens never opens a font file and never looks for the fonts
//! (see [`draw_kept_only`](crate::draw_kept_only)). A font it doesn't have yet is had by a
//! loader thread of its own, and the screens are told to draw again once it is there.
//! Meanwhile they draw the words in the fonts they do have; with none that suits, the words
//! are left out until the font is there. Measured on a Mac with the files in the disk cache,
//! the first slide with an emoji is drawn in about 1 ms with the emoji font mapped (about 20 ms
//! when it was read whole); ordinary font files (up to 4 MB) are read in 1 to 6 ms, and a
//! private copy of a 20 MB font takes about 1.5 ms as a clone and 12 to 25 ms copied whole from
//! another disk.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use parley::fontique::{
    Blob, COPY_SUFFIX, Collection, CollectionOptions, FontInfo, FontInfoOverride, Limit, SourceCache, SourceId,
    SourceInfo, SourceKind, SourceLoader, face_count, map_unchanging,
};
use parley::{FontContext, LayoutContext};
use sp_model::DEFAULT_FONT_FAMILY;

use crate::scene::bent::Bent;

/// SoftPresenter Sans, the default typeface for slides, built into the program so that every
/// computer has it: Regular, Bold, Italic and Bold Italic. It is Libertinus Sans under another
/// name, licensed under the SIL Open Font License 1.1 (`fonts/OFL.txt`).
const BUNDLED: [&[u8]; 4] = [
    include_bytes!("../fonts/SoftPresenterSans-Regular.ttf"),
    include_bytes!("../fonts/SoftPresenterSans-Bold.ttf"),
    include_bytes!("../fonts/SoftPresenterSans-Italic.ttf"),
    include_bytes!("../fonts/SoftPresenterSans-BoldItalic.ttf"),
];

/// SoftPresenter Sans Regular's file, for the operator's window to write the marks for the end
/// of a song in (its own font may lack some of them, and a system's fall-back draws another).
pub fn bundled_regular() -> &'static [u8] {
    BUNDLED[0]
}

/// Adds the bundled fonts to a collection. Their data is the program's own, so nothing is read
/// from a file and nothing can change under it.
fn add_bundled(collection: &mut Collection) {
    for data in BUNDLED {
        collection.register_fonts(Blob::new(Arc::new(data)), None);
    }
}

/// The typefaces most PowerPoint files name, for the words and for the titles. They come with
/// Microsoft's programs, so many computers haven't got them.
const CALIBRIS: [&str; 2] = ["Calibri", "Calibri Light"];

/// Carlito, whose letters are as wide as Calibri's: Regular, Bold, Italic and Bold Italic, built into
/// the program as their project released them, licensed under the SIL Open Font License 1.1
/// (`fonts/Carlito-OFL.txt`).
static CARLITO: [&[u8]; 4] = [
    include_bytes!("../fonts/Carlito-Regular.ttf"),
    include_bytes!("../fonts/Carlito-Bold.ttf"),
    include_bytes!("../fonts/Carlito-Italic.ttf"),
    include_bytes!("../fonts/Carlito-BoldItalic.ttf"),
];

/// Where a collection has no Calibri, has Carlito answer to that name, so that words set in Calibri
/// break into the same lines; and the same for Calibri Light, which comes out heavier, and its bold in
/// Carlito's. (Where the computer has Calibri's light face, the collection finds it by that name, though
/// Windows and the Mac count it among Calibri's weights.) All text is laid out by families looked up in a
/// collection, so this is the one place that decides it. Nothing answers to "Carlito" by this, and
/// [`Fonts::family_names`] goes on leaving out what the computer hasn't got.
fn stand_in_for_calibri(collection: &mut Collection) {
    // (The same four for both names: a letter drawn for one is there for the other.)
    let files = CARLITO.map(|data| Blob::new(Arc::new(data)));
    for name in CALIBRIS {
        if collection.family_id(name).is_some() {
            continue;
        }
        for file in &files {
            let named = FontInfoOverride { family_name: Some(name), ..FontInfoOverride::default() };
            collection.register_fonts(file.clone(), Some(named));
        }
    }
}

/// Whether a font is one of [`CARLITO`]'s files, and none of the computer's.
fn is_stand_in(font: &FontInfo) -> bool {
    matches!(font.source().kind(), SourceKind::Memory(data) if CARLITO.iter().any(|ours| std::ptr::eq(*ours, data.as_ref())))
}

/// Those of the font families `used` that this computer hasn't got. `listed` is
/// [`Fonts::family_names`]; a face of a family, such as Calibri Light, isn't in that list, and is
/// known by its own name. `None` where that can't be said: while the list is empty, the fonts not being
/// found yet, and where one isn't in it while those names aren't all known (the first start on a slow
/// disk), as it might be one of them. Opens no file and waits for nothing, so the window may ask as it
/// draws.
pub fn missing_fonts(used: &[String], listed: &[String]) -> Option<Vec<String>> {
    missing_from(FOUND.get(), used, listed)
}

fn missing_from(found: Option<&Collection>, used: &[String], listed: &[String]) -> Option<Vec<String>> {
    if listed.is_empty() {
        return None;
    }
    let mut missing = sp_model::missing_fonts(used, listed);
    if let Some(here) = found {
        if !missing.is_empty() && !here.face_names_known() {
            return None;
        }
        missing.retain(|name| !here.has_face_named(name));
    }
    Some(missing)
}

/// Font lookup and text-layout scratch space. Make one per thread that draws and keep it.
pub struct Fonts {
    pub(crate) font_cx: FontContext,
    pub(crate) layout_cx: LayoutContext<crate::scene::Ink>,
    /// The sizes text was last fitted to its boxes at, newest last: fitting tries size after
    /// size, laying the text out each time, and a slide behind a playing video is drawn again
    /// for every picture of it.
    fitted: Vec<Fitted>,
    /// The bent words drawn lately, newest last ([`crate::scene::bent`]): bending takes every letter's
    /// outline apart.
    bent: Vec<KeptBent>,
    /// While set, sizes fitted are not remembered: the trials of a search (the room made for
    /// the end of a song's mark) would push out the sizes the slides are really drawn at.
    pub(crate) trying: bool,
    /// How the words of the last slides drawn lately make room for the end of a song's mark,
    /// newest last, so a slide drawn again and again (behind a playing video) is worked out
    /// once.
    mark_rooms: Vec<MarkRoom>,
    /// How high the small letters of the fonts asked about are ([`crate::small_letter`]).
    letters: Vec<(LetterOf, Option<f32>)>,
    /// Whether this has the computer's fonts: one made on the screens' thread before they were
    /// found has none, until they are.
    found: bool,
    /// [`READ_SO_FAR`] when this last caught up with the font files read.
    seen: u64,
    /// This thread's [`REFUSED`] count when this last forgot what it was refused.
    refused: u64,
}

/// What the height of a font's small letters goes by: its family, weight, whether it is italic,
/// and whether only capitals are drawn.
type LetterOf = (String, u16, bool, bool);

fn letter_of(style: &sp_model::BoxStyle) -> LetterOf {
    (style.font_family.clone(), style.weight, style.italic, style.caps == sp_model::Caps::AllCaps)
}

/// A size text was fitted to a box at: the same text, style and box always fit the same way.
struct Fitted {
    text: String,
    spans: Vec<sp_model::TextSpan>,
    own: Vec<sp_model::ParagraphStyle>,
    style: sp_model::BoxStyle,
    box_size: (f32, f32),
    size: f32,
}

/// Words bent before: the same words, look, box and lines always come out the same. `None` where they
/// were found not to bend.
struct KeptBent {
    text: String,
    spans: Vec<sp_model::TextSpan>,
    own: Vec<sp_model::ParagraphStyle>,
    style: sp_model::BoxStyle,
    room: (f32, f32),
    along: sp_model::Outline,
    bent: Option<Arc<Bent>>,
}

/// One box of a slide's song words, as far as where its words lie depends on it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WordsBox<'a> {
    /// The place of its object on the slide.
    pub at: usize,
    /// Whether it holds the main language's words (and not the translation's): a mark goes
    /// under each language's words, so two slides alike but for that may have their marks in
    /// other places.
    pub main: bool,
    pub text: &'a str,
    pub spans: &'a [sp_model::TextSpan],
    /// The looks of its lines ([`sp_model::paragraphs`]).
    pub own: &'a [sp_model::ParagraphStyle],
    pub style: sp_model::BoxStyle,
    pub rect: sp_model::SlideRect,
    pub paragraphs: Option<&'a [f32]>,
}

/// A [`WordsBox`] kept.
struct KeptBox {
    at: usize,
    main: bool,
    text: String,
    spans: Vec<sp_model::TextSpan>,
    own: Vec<sp_model::ParagraphStyle>,
    style: sp_model::BoxStyle,
    rect: sp_model::SlideRect,
    paragraphs: Option<Vec<f32>>,
}

impl KeptBox {
    fn is(&self, other: &WordsBox) -> bool {
        self.at == other.at
            && self.main == other.main
            && self.rect == other.rect
            && self.paragraphs.as_deref() == other.paragraphs
            && self.text == other.text
            && self.spans == other.spans
            && self.own == other.own
            && self.style == other.style
    }
}

/// How the end of a song's mark goes on a slide: for these boxes of words, a mark of this look
/// that may reach this far down, its plan (`crate::scene::MarkPlan`: one mark or one under
/// each language's words, the boxes taken shorter and by how much, and how far down each mark
/// may reach). Everything the plan comes to follows from these: where one language's words are
/// drawn, which the floor of the mark over them is worked out from, is found from their box, its
/// look and place, and their own mark's look and floor. The same always comes to the same, on a
/// screen of any size (words are laid out in the slide's own units), until the fonts change.
struct MarkRoom {
    boxes: Vec<KeptBox>,
    floor: f32,
    /// The mark's look as far as where it goes depends on it: all of it but its colour.
    look: sp_model::EndLook,
    plan: crate::scene::MarkPlan,
}

/// A mark's look as far as where it goes depends on it: its colour moves nothing.
fn placing(look: &sp_model::EndLook) -> sp_model::EndLook {
    sp_model::EndLook { colour: None, ..*look }
}

/// How many slides' rooms for the mark are remembered: the last slides of the songs lately on
/// screen, in each theme a screen draws them with.
const MOST_MARK_ROOMS: usize = 16;

/// How many boxes of bent words are remembered.
const MOST_BENT: usize = 32;

/// How many fitted sizes are remembered (a few screens' worth of boxes, several slides each).
const MOST_FITTED: usize = 64;

/// What a thread that never reads a font file itself has called once something it was refused
/// is there, so that it draws again.
pub(crate) type Loaded = Arc<dyn Fn() + Send + Sync>;

/// The computer's fonts: their names, and the files each family is in. Looked for once; every
/// [`Fonts`] starts from a copy, which shares what was found.
static FOUND: OnceLock<Collection> = OnceLock::new();
/// Every font file read so far, for every thread.
static FILES: OnceLock<Mutex<Files>> = OnceLock::new();
/// Goes up each time a font file has been read, or the fonts have been found, so that each
/// [`Fonts`] catches up.
static READ_SO_FAR: AtomicU64 = AtomicU64::new(0);
/// Work for the loader thread.
static JOBS: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

#[derive(Default)]
struct Files {
    /// Each file's data; `None` for one that can't be read or isn't a font (as if missing).
    read: HashMap<PathBuf, Option<Blob<u8>>>,
    /// Files the loader thread has been asked for and hasn't read yet.
    reading: HashSet<PathBuf>,
}

/// What the loader thread is asked to do, and whom to tell when it has.
enum Job {
    Find(Loaded),
    Read(PathBuf, Loaded),
}

thread_local! {
    /// On a thread that never reads a font file itself (the screens'), what to call once a font
    /// it was refused is there.
    static ELSEWHERE: RefCell<Option<Loaded>> = const { RefCell::new(None) };
    /// Whether a font file has been asked for during the layout under way. Only the first one
    /// refused is: the shaper goes on to fonts further down its list (fallbacks for other
    /// alphabets, then any font at all), and those are read only if they turn out to be needed
    /// once the first is there.
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// How many times this thread has been refused a font file.
    static REFUSED: Cell<u64> = const { Cell::new(0) };
    /// Whether this thread has asked the loader thread to look for the fonts.
    static ASKED_TO_FIND: Cell<bool> = const { Cell::new(false) };
}

/// Says this thread never reads a font file itself; `loaded` is called once a font it was
/// refused is there. See [`draw_kept_only`](crate::draw_kept_only).
pub(crate) fn read_fonts_elsewhere(loaded: Loaded) {
    ELSEWHERE.with_borrow_mut(|elsewhere| *elsewhere = Some(loaded));
}

/// What to call once something is there, if this thread never reads a font file itself.
fn elsewhere() -> Option<Loaded> {
    ELSEWHERE.with_borrow(Clone::clone)
}

/// Where the names of the faces are kept between starts; see [`keep_font_names_in`].
static NAMES_KEPT: OnceLock<(PathBuf, fn() -> bool)> = OnceLock::new();
/// How long a start waits for names not kept yet. Enough where the files are at hand; a hard disk just
/// switched on would need many seconds, and the operator's window waits for the fonts.
const NAMES_WAITED_FOR: Duration = Duration::from_millis(150);

/// Has the names of the installed fonts' faces ("Calibri Light", of Calibri) kept in this file on
/// Windows, so that a start doesn't open every font file for them. The app says so once, before the
/// fonts are looked for, and says when it has begun to quit. Without it (tests, tools) they are all read
/// each time, however long it takes.
pub fn keep_font_names_in(file: PathBuf, quitting: fn() -> bool) {
    let _ = NAMES_KEPT.set((file, quitting));
}

/// Reads the names a start didn't wait for, for the next one: a while after it, as a service may be on,
/// one file at a time with a rest before each, and none once the app quits, which doesn't wait for this.
#[cfg(windows)]
fn read_font_names_later(file: &'static Path, quitting: fn() -> bool) {
    let read = move || {
        std::thread::sleep(Duration::from_secs(30));
        parley::fontique::keep_face_names(&parley::fontique::font_folders(), file, &|| {
            std::thread::sleep(Duration::from_millis(50));
            !quitting()
        });
    };
    // (Without the thread, the next start goes on from what this one read.)
    let _ = std::thread::Builder::new().name("font names".into()).spawn(read);
}

#[cfg(not(windows))]
fn read_font_names_later(_: &'static Path, _: fn() -> bool) {}

/// The computer's fonts, looked for now if no thread has yet. Not on the screens' thread.
fn found() -> &'static Collection {
    FOUND.get_or_init(|| {
        let mut collection = Collection::new(CollectionOptions { shared: false, system_fonts: true });
        add_bundled(&mut collection);
        // (Before the copies are handed out: looking a name up then opens no file, on any thread.)
        match NAMES_KEPT.get() {
            Some((file, quitting)) => {
                let until = Instant::now() + NAMES_WAITED_FOR;
                collection.learn_face_names(Some(file), Limit { until: Some(until), ..Limit::NONE });
                if !collection.face_names_known() {
                    read_font_names_later(file, *quitting);
                }
            }
            None => _ = collection.learn_face_names(None, Limit::NONE),
        }
        stand_in_for_calibri(&mut collection);
        READ_SO_FAR.fetch_add(1, Ordering::AcqRel);
        collection
    })
}

/// A font file's data, mapped where nothing can change it, or read into memory of its own.
/// `None` if it can't be had, or what is there isn't a font (cut short or written over before it
/// was first opened): the font is then drawn as a missing one is.
fn read_font_file(path: &Path) -> Option<Blob<u8>> {
    let big = std::fs::metadata(path).is_ok_and(|meta| meta.len() >= copy_from());
    let mapped = map_unchanging(path, if big { copies_folder() } else { None });
    #[cfg(test)]
    tests::note_how(path, mapped.as_ref().map(|(_, from)| *from));
    let blob = match mapped {
        Some((blob, _)) => blob,
        None => Blob::new(Arc::new(std::fs::read(path).ok()?)),
    };
    // What is checked is what is handed out: the map, or the bytes read. (One whole face of a collection is
    // enough: a damaged one has no name, so none leads to it.)
    let source = SourceInfo::new(SourceId::new(), SourceKind::Memory(blob.clone()));
    let mut faces = 0..face_count(blob.as_ref(), blob.as_ref().len() as u64);
    faces.any(|face| FontInfo::from_source(source.clone(), face).is_some()).then_some(blob)
}

/// Font files at least this big that aren't on a Mac's system volume are mapped from a private
/// copy rather than read whole. Most fonts are smaller and are read: a song in three families
/// and a Bible template come to about 7 MB, and copying them would only add a file to write for
/// each. Large ones (fonts for Chinese or Japanese, emoji) are what reading made costly.
pub(crate) const COPY_FROM: u64 = 4 * 1024 * 1024;

fn copy_from() -> u64 {
    // In a test's own process smaller files may be copied, so that copies are tested on fonts
    // every computer has.
    #[cfg(test)]
    if let Some(bytes) = std::env::var("SP_TEST_COPY_FROM").ok().and_then(|bytes| bytes.parse().ok()) {
        return bytes;
    }
    COPY_FROM
}

/// Whether the app has said private copies of font files may be made in its caches folder.
static COPIES_IN_CACHES: AtomicBool = AtomicBool::new(false);

/// Lets large font files be mapped from private copies made in the app's caches folder (see
/// [`copies_folder_on`]). The app says so once, as it starts. Without it (tests, tools), the
/// only copies made are in a folder `SOFTPRESENTER_FONT_COPIES` names, and other large fonts
/// not on a Mac's system volume are read whole.
pub fn copy_large_fonts_into_caches() {
    COPIES_IN_CACHES.store(true, Ordering::Release);
}

/// The folder private copies of font files are made in, made and kept to this user the first
/// time a copy is wanted, with any copies left behind cleared; `None` where there is none or it
/// can't be kept private (fonts are then read whole).
fn copies_folder() -> Option<&'static Path> {
    static COPIES: OnceLock<Option<PathBuf>> = OnceLock::new();
    COPIES
        .get_or_init(|| {
            let in_caches = COPIES_IN_CACHES.load(Ordering::Acquire);
            let var = |name: &str| {
                // Tests and tools make copies only where they say, never in the user's folders.
                if !in_caches && name != "SOFTPRESENTER_FONT_COPIES" {
                    return None;
                }
                std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
            };
            let folder = copies_folder_on(std::env::consts::OS, var)?;
            keep_private(&folder).ok()?;
            clear_left_copies(&folder);
            Some(folder)
        })
        .as_deref()
}

/// Where private copies of font files are made on a system (`macos`, `windows`, or another),
/// given the environment's variables; never in the library in Documents, which may be synced.
/// On a Mac, `font copies` in the user's Library/Caches/SoftPresenter, beside the control
/// socket's folder; on Linux, in the user's caches folder (`$XDG_CACHE_HOME`, or `.cache` in
/// the home folder); for a test copy with a data folder of its own (`SOFTPRESENTER_DATA`), in
/// that folder. None on Windows, where font files are read whole. A copy has a name there only
/// for a moment, so the folder is empty almost all the time.
fn copies_folder_on(system: &str, var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    // Testing aid: SOFTPRESENTER_FONT_COPIES=<folder> has the private copies of font files made
    // in that folder.
    if let Some(folder) = var("SOFTPRESENTER_FONT_COPIES") {
        return Some(folder);
    }
    if system == "windows" {
        return None;
    }
    if let Some(data) = var("SOFTPRESENTER_DATA") {
        return Some(data.join("font copies"));
    }
    if system == "macos" {
        return Some(var("HOME")?.join("Library/Caches/SoftPresenter/font copies"));
    }
    // A caches folder given relative to wherever the app was started from is not used.
    let caches = var("XDG_CACHE_HOME")
        .filter(|caches| caches.has_root())
        .or_else(|| var("HOME").map(|home| home.join(".cache")))?;
    Some(caches.join("SoftPresenter").join("font copies"))
}

/// Makes the folder if it isn't there, and lets only this user in, as the control socket's
/// folder is kept.
#[cfg(unix)]
fn keep_private(folder: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    // A real folder, not a link to somewhere else; and setting its permissions fails unless
    // this user owns it.
    if !std::fs::symlink_metadata(folder)?.is_dir() {
        return Err(std::io::Error::other("not a folder"));
    }
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn keep_private(_folder: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("no private copies of font files on this system"))
}

/// Removes copies left in the folder by a run of the app that ended in the moment between making
/// one and removing its name; only plain files named as copies are touched. One that another
/// copy of the app running now is about to open goes too, and that copy reads the font whole
/// instead.
fn clear_left_copies(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let plain = std::fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.is_file());
        if plain && entry.file_name().to_string_lossy().ends_with(COPY_SUFFIX) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The data of a font file, for the shaper and the renderer: kept from the first time it was
/// read, or read now. On a thread that never reads (the screens'), one not read yet is asked of
/// the loader thread and refused for now.
fn font_file(path: &Path) -> Option<Blob<u8>> {
    {
        let mut files = files();
        if let Some(read) = files.read.get(path) {
            return read.clone();
        }
        if let Some(loaded) = elsewhere() {
            REFUSED.set(REFUSED.get() + 1);
            if !ASKED.replace(true)
                && files.reading.insert(path.to_owned())
                && !send(Job::Read(path.to_owned(), loaded))
            {
                files.reading.remove(path);
            }
            return None;
        }
    }
    // Read without holding the lock, so a screen's thread isn't kept waiting.
    let read = read_font_file(path);
    // Another thread may have read it meanwhile: its copy is kept, so all draw from one.
    let kept = files().read.entry(path.to_owned()).or_insert(read).clone();
    READ_SO_FAR.fetch_add(1, Ordering::AcqRel);
    kept
}

/// The font files read so far. A thread that panicked while it held them left them whole (each
/// change is a single insert or remove), so they are used as they are.
fn files() -> std::sync::MutexGuard<'static, Files> {
    crate::pictures::timed_lock(FILES.get_or_init(Mutex::default)).unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Hands the loader thread a job, starting it the first time. False if it couldn't be.
fn send(job: Job) -> bool {
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        let started = std::thread::Builder::new().name("fonts".to_owned()).spawn(move || {
            for job in rx {
                match job {
                    Job::Find(loaded) => {
                        found();
                        loaded();
                    }
                    Job::Read(path, loaded) => {
                        let read = read_font_file(&path);
                        let mut files = files();
                        files.reading.remove(&path);
                        files.read.entry(path).or_insert(read);
                        drop(files);
                        READ_SO_FAR.fetch_add(1, Ordering::AcqRel);
                        loaded();
                    }
                }
            }
        });
        if let Err(e) = started {
            eprintln!("could not start the font loader: {e}");
        }
        Mutex::new(tx)
    });
    jobs.lock().is_ok_and(|tx| tx.send(job).is_ok())
}

/// A collection of SoftPresenter Sans alone. (What stands in for Calibri isn't in it: the screens draw
/// with this until the computer's fonts are found, and Calibri may be among those.)
fn bundled_only() -> Collection {
    let mut collection = Collection::new(CollectionOptions { shared: false, system_fonts: false });
    add_bundled(&mut collection);
    collection
}

impl Fonts {
    /// Uses the fonts installed on this computer. The first one made looks for them, which
    /// takes a moment; on the screens' thread the loader thread does that instead.
    pub fn new() -> Fonts {
        let collection = if elsewhere().is_some() { FOUND.get().cloned() } else { Some(found().clone()) };
        let found = collection.is_some();
        let collection = collection.unwrap_or_else(bundled_only);
        Fonts::with(collection, found)
    }

    /// Only the fonts built into the program, none of the computer's: text in SoftPresenter Sans is
    /// laid out and drawn the same on every computer. For pictures that are compared with stored ones.
    pub fn bundled_only() -> Fonts {
        let mut collection = bundled_only();
        stand_in_for_calibri(&mut collection);
        Fonts::with(collection, true)
    }

    fn with(collection: Collection, found: bool) -> Fonts {
        let mut source_cache = SourceCache::default();
        let loader: Arc<SourceLoader> = Arc::new(font_file);
        source_cache.set_loader(Some(loader));
        Fonts {
            font_cx: FontContext { collection, source_cache },
            layout_cx: LayoutContext::new(),
            fitted: Vec::new(),
            bent: Vec::new(),
            trying: false,
            mark_rooms: Vec::new(),
            letters: Vec::new(),
            found,
            seen: READ_SO_FAR.load(Ordering::Acquire),
            refused: REFUSED.get(),
        }
    }

    /// Before text is laid out: takes up the computer's fonts once they are found, and once a
    /// font file this thread was refused is there, forgets the refusal and the sizes text was
    /// fitted at without it.
    fn catch_up(&mut self) {
        if !self.found {
            if let Some(collection) = FOUND.get() {
                self.font_cx.collection = collection.clone();
                self.found = true;
                self.fitted.clear();
                self.bent.clear();
                self.mark_rooms.clear();
                self.letters.clear();
            } else if let Some(loaded) = elsewhere()
                && !ASKED_TO_FIND.replace(true)
                && !send(Job::Find(loaded))
            {
                ASKED_TO_FIND.set(false);
            }
        }
        let now = READ_SO_FAR.load(Ordering::Acquire);
        if now != self.seen {
            self.seen = now;
            let refused = REFUSED.get();
            if refused != self.refused {
                self.refused = refused;
                self.fitted.clear();
                self.bent.clear();
                self.mark_rooms.clear();
                self.letters.clear();
                // Forgets only the files remembered as failed, so they are asked for again.
                self.font_cx.source_cache.prune(u64::MAX, true);
            }
        }
    }

    /// Called as a layout starts: catches up, and lets this layout ask for a font file.
    pub(crate) fn starting_layout(&mut self) {
        self.catch_up();
        ASKED.set(false);
    }

    /// The size this text was fitted to a box of this size at before, in this style.
    pub(crate) fn fitted_size(
        &mut self,
        (text, spans, own): crate::scene::Wording,
        style: &sp_model::BoxStyle,
        box_size: (f32, f32),
    ) -> Option<f32> {
        self.catch_up();
        let at = self.fitted.iter().rposition(|f| {
            f.box_size == box_size && f.text == text && f.spans == spans && f.own == own && f.style == *style
        })?;
        // Used again: moved to the end, so the ones not used for longest are let go first.
        let found = self.fitted.remove(at);
        let size = found.size;
        self.fitted.push(found);
        Some(size)
    }

    /// Remembers the size text was fitted to a box at.
    pub(crate) fn remember_fit(
        &mut self,
        (text, spans, own): crate::scene::Wording,
        style: &sp_model::BoxStyle,
        box_size: (f32, f32),
        size: f32,
    ) {
        if self.trying {
            return;
        }
        if self.fitted.len() >= MOST_FITTED {
            self.fitted.remove(0);
        }
        self.fitted.push(Fitted {
            text: text.to_owned(),
            spans: spans.to_vec(),
            own: own.to_vec(),
            style: style.clone(),
            box_size,
            size,
        });
    }

    /// Words bent before, in this look, by these lines in a box of this size.
    pub(crate) fn bent_before(
        &mut self,
        (text, spans, own): crate::scene::Wording,
        style: &sp_model::BoxStyle,
        room: (f32, f32),
        along: &sp_model::Outline,
    ) -> Option<Option<Arc<Bent>>> {
        self.catch_up();
        let at = self.bent.iter().rposition(|kept| {
            kept.room == room
                && kept.text == text
                && kept.spans == spans
                && kept.own == own
                && kept.along == *along
                && kept.style == *style
        })?;
        let found = self.bent.remove(at);
        let bent = found.bent.clone();
        self.bent.push(found);
        Some(bent)
    }

    /// Remembers them.
    pub(crate) fn remember_bent(
        &mut self,
        (text, spans, own): crate::scene::Wording,
        style: &sp_model::BoxStyle,
        room: (f32, f32),
        along: &sp_model::Outline,
        bent: Option<Arc<Bent>>,
    ) {
        if self.bent.len() >= MOST_BENT {
            self.bent.remove(0);
        }
        self.bent.push(KeptBent {
            text: text.to_owned(),
            spans: spans.to_vec(),
            own: own.to_vec(),
            style: style.clone(),
            room,
            along: along.clone(),
            bent,
        });
    }

    /// How high the small letters of this style's font were found to be before.
    pub(crate) fn letter_height(&mut self, style: &sp_model::BoxStyle) -> Option<Option<f32>> {
        self.catch_up();
        let of = letter_of(style);
        self.letters.iter().find(|(known, _)| *known == of).map(|(_, height)| *height)
    }

    /// Remembers it.
    pub(crate) fn remember_letter(&mut self, style: &sp_model::BoxStyle, height: Option<f32>) {
        self.letters.push((letter_of(style), height));
    }
}

impl Fonts {
    /// How the marks were found to go with these boxes of words before ([`MarkRoom`]): `None`
    /// when they never were.
    pub(crate) fn mark_room(
        &mut self,
        boxes: &[WordsBox],
        floor: f32,
        look: &sp_model::EndLook,
    ) -> Option<crate::scene::MarkPlan> {
        self.catch_up();
        let look = placing(look);
        let at = self.mark_rooms.iter().rposition(|room| {
            room.floor == floor
                && room.look == look
                && room.boxes.len() == boxes.len()
                && room.boxes.iter().zip(boxes).all(|(kept, now)| kept.is(now))
        })?;
        // Used again: moved to the end, so the ones not used for longest are let go first.
        let found = self.mark_rooms.remove(at);
        let plan = found.plan.clone();
        self.mark_rooms.push(found);
        Some(plan)
    }

    /// How many slides' rooms for the mark are remembered now.
    #[cfg(test)]
    pub(crate) fn mark_rooms_kept(&self) -> usize {
        self.mark_rooms.len()
    }

    /// Remembers how the marks go with these boxes of words.
    pub(crate) fn remember_mark_room(
        &mut self,
        boxes: &[WordsBox],
        floor: f32,
        look: &sp_model::EndLook,
        plan: crate::scene::MarkPlan,
    ) {
        if self.mark_rooms.len() >= MOST_MARK_ROOMS {
            self.mark_rooms.remove(0);
        }
        let boxes = boxes
            .iter()
            .map(|b| KeptBox {
                at: b.at,
                main: b.main,
                text: b.text.to_owned(),
                spans: b.spans.to_vec(),
                own: b.own.to_vec(),
                style: b.style.clone(),
                rect: b.rect,
                paragraphs: b.paragraphs.map(<[f32]>::to_vec),
            })
            .collect();
        self.mark_rooms.push(MarkRoom { boxes, floor, look: placing(look), plan });
    }

    /// The names of the font families installed on this computer, sorted, with the default
    /// typeface first. Calibri and Calibri Light are there only where the computer has them, not where
    /// another stands in for them.
    pub fn family_names(&mut self) -> Vec<String> {
        let collection = &mut self.font_cx.collection;
        let stood_in = CALIBRIS.map(|name| {
            let family = collection.family_by_name(name);
            family.is_some_and(|family| family.fonts().iter().any(is_stand_in)).then_some(name)
        });
        // A name beginning with a dot is one of the system's own private faces (a Mac lists
        // ".Aqua Kana", ".Apple Color Emoji UI"…), not for choosing.
        let mut names: Vec<String> = collection
            .family_names()
            .filter(|name| !name.starts_with('.') && !stood_in.contains(&Some(*name)))
            .map(str::to_owned)
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        if let Some(at) = names.iter().position(|name| name == DEFAULT_FONT_FAMILY) {
            let default = names.remove(at);
            names.insert(0, default);
        }
        names
    }
}

impl Default for Fonts {
    fn default() -> Fonts {
        Fonts::new()
    }
}

#[cfg(test)]
impl Fonts {
    /// Only the fonts in these files and folders, and none of the computer's own, read as the
    /// computer's are.
    pub(crate) fn only_from(paths: &[&Path]) -> Fonts {
        let mut collection = Collection::new(CollectionOptions { shared: false, system_fonts: false });
        collection.load_fonts_from_paths(paths);
        collection.learn_face_names(None, Limit::NONE);
        Fonts::with(collection, true)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use parley::PositionedLayoutItem;
    use parley::fontique::{FallbackKey, MappedFrom, Script, info_data};
    use sp_model::{BoxStyle, Object, Role, Slide, Theme};

    use super::*;
    use crate::scene::{build_scene, lay_out};

    /// How each font file was had in this process: mapped (from where), or read whole (`None`).
    static HOW: Mutex<Option<HashMap<PathBuf, Option<MappedFrom>>>> = Mutex::new(None);

    /// Notes how a font file was had, for the tests to look at.
    pub(super) fn note_how(path: &Path, how: Option<MappedFrom>) {
        if let Ok(mut all) = HOW.lock() {
            all.get_or_insert_with(HashMap::new).insert(path.to_owned(), how);
        }
    }

    /// How a font file was had: `None` if it never was, `Some(None)` if it was read whole.
    fn how(path: &Path) -> Option<Option<MappedFrom>> {
        HOW.lock().ok()?.as_ref()?.get(path).copied()
    }

    /// A font file that counts how much of it is read.
    struct Counted<F>(F, u64);

    impl<F: std::io::Read> std::io::Read for Counted<F> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let read = self.0.read(into)?;
            self.1 += read as u64;
            Ok(read)
        }
    }

    impl<F: std::io::Seek> std::io::Seek for Counted<F> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(to)
        }
    }

    /// What Fontique keeps of a face, from this data.
    fn face_from(data: Vec<u8>, index: u32) -> Option<String> {
        let source = SourceInfo::new(SourceId::new(), SourceKind::Memory(Blob::new(Arc::new(data))));
        let info = FontInfo::from_source(source, index)?;
        assert_eq!(info.index(), index);
        Some(format!(
            "{:?} {:?} {:?} {:?} {:?}",
            info.width(),
            info.style(),
            info.weight(),
            info.axes(),
            info.charmap_index()
        ))
    }

    /// Looking a family up reads of each face only the tables it needs, and finds the same as in
    /// the whole file. A family of Chinese letters was read whole for each face, 20 MB a time,
    /// while the window waited to lay out one slide.
    #[test]
    fn looking_up_a_face_reads_little_of_its_file_and_finds_the_same() {
        for data in BUNDLED {
            let mut file = Counted(std::io::Cursor::new(data), 0);
            let part = info_data(&mut file, 0).expect("a font");
            assert_eq!(part.len(), data.len());
            assert!(file.1 * 4 < data.len() as u64, "read {} of {}", file.1, data.len());
            assert_eq!(face_from(part, 0).expect("a face"), face_from(data.to_vec(), 0).expect("a face"));
        }
        // The computer's own fonts, collections and all.
        let mut only = Fonts::new();
        let mut files: Vec<PathBuf> = Vec::new();
        for name in only.family_names() {
            let Some(family) = only.font_cx.collection.family_by_name(&name) else { continue };
            files.extend(family.fonts().iter().filter_map(|font| match font.source().kind() {
                SourceKind::Path(path) => Some(path.to_path_buf()),
                SourceKind::Memory(_) => None,
            }));
        }
        files.sort();
        files.dedup();
        let (mut faces, mut read, mut whole) = (0, 0, 0);
        for path in files {
            let Ok(data) = std::fs::read(&path) else { continue };
            for index in 0..64 {
                let expected = face_from(data.clone(), index);
                let mut file = Counted(std::io::Cursor::new(&data), 0);
                let found = info_data(&mut file, index).and_then(|part| face_from(part, index));
                assert_eq!(found, expected, "face {index} of {}", path.display());
                if expected.is_none() || !data.starts_with(b"ttcf") {
                    break;
                }
                (faces, read, whole) = (faces + 1, read + file.1, whole + data.len() as u64);
            }
        }
        println!("{faces} faces in collections: {read} bytes read, where whole files are {whole}");
    }

    /// A file that is no font, or is cut short anywhere, is looked up without a panic, and
    /// gives nothing that isn't in it.
    #[test]
    fn looking_up_a_face_in_a_damaged_file_is_safe() {
        assert!(info_data(&mut std::io::Cursor::new(b"not a font at all"), 0).is_none());
        assert!(info_data(&mut std::io::Cursor::new(b""), 0).is_none());
        let font = BUNDLED[0];
        for len in (0..600).chain((600..font.len()).step_by(4999)) {
            let part = info_data(&mut std::io::Cursor::new(&font[..len]), 0);
            assert_eq!(part.and_then(|part| face_from(part, 0)), face_from(font[..len].to_vec(), 0), "{len}");
        }
        // Records of tables that say they are anywhere at all.
        for at in 12..12 + 16 * 8 {
            let mut data = font.to_vec();
            data[at] = 0xff;
            let part = info_data(&mut std::io::Cursor::new(&data), 0);
            assert_eq!(part.and_then(|part| face_from(part, 0)), face_from(data, 0), "{at}");
        }
        // A collection with fewer faces than asked for.
        let mut few = b"ttcf\0\x01\0\0\0\0\0\x01\0\0\0\x10".to_vec();
        few.extend([0xff; 8]);
        for index in [0, 1, 2, u32::MAX] {
            assert_eq!(info_data(&mut std::io::Cursor::new(&few), index).and_then(|part| face_from(part, index)), None);
        }
    }

    /// SoftPresenter Sans is in every collection, with all four of its faces, and comes first in
    /// the list of families, whatever fonts the computer has.
    #[test]
    fn the_bundled_typeface_is_always_there() {
        let mut only = Fonts::bundled_only();
        assert_eq!(only.family_names(), [DEFAULT_FONT_FAMILY]);
        let family = only.font_cx.collection.family_by_name(DEFAULT_FONT_FAMILY).expect("the family");
        assert_eq!(family.fonts().len(), 4);
        // Before the computer's fonts are found, as on the screens' thread at the start.
        let mut first = Fonts::with(bundled_only(), false);
        assert_eq!(first.family_names()[0], DEFAULT_FONT_FAMILY);
        // Letters are laid out in it, not drawn as missing ones.
        let letters = glyphs(&mut only, DEFAULT_FONT_FAMILY, "Свет ґ ї Light");
        assert!(letters.iter().all(|glyph| glyph.0 != 0));
    }

    /// Each of the seven marks for the end of a song is in SoftPresenter Sans itself, in all four
    /// of its faces, so a theme set in it draws the same mark on every computer: none is left to
    /// whatever font a system falls back to (the small square once was: Libertinus Sans has only
    /// the large one, so the family's build adds it).
    #[test]
    fn the_bundled_typeface_has_every_mark_for_the_end_of_a_song() {
        let mut only = Fonts::bundled_only();
        for (weight, italic) in [(400, false), (700, false), (400, true), (700, true)] {
            let mut style = Theme::builtin().templates[0].boxes[0].clone();
            style.font_family = DEFAULT_FONT_FAMILY.to_owned();
            (style.weight, style.italic) = (weight, italic);
            let mut widths = Vec::new();
            for mark in sp_model::EndMark::ALL {
                let layout = lay_out(&mut only, &mark.text(), &[], &style, 60.0, 10_000.0);
                let mut ids = Vec::new();
                for line in layout.lines() {
                    for item in line.items() {
                        if let PositionedLayoutItem::GlyphRun(run) = item {
                            ids.extend(run.positioned_glyphs().map(|glyph| glyph.id));
                        }
                    }
                }
                assert_eq!(ids.len(), 11, "{mark:?}: three marks and eight spaces, on one line");
                assert!(ids.iter().all(|id| *id != 0), "{mark:?} at {weight}, italic {italic}: {ids:?}");
                assert!(ids[0] == ids[5] && ids[5] == ids[10] && ids[0] != ids[1], "{mark:?}: {ids:?}");
                widths.push((mark, ids[0], layout.width()));
            }
            // Seven marks of their own: the small square is not the large one, nor the dot the
            // bullet, and each small one is narrower than its large one.
            let mut own: Vec<u32> = widths.iter().map(|(_, id, _)| *id).collect();
            own.sort_unstable();
            own.dedup();
            assert_eq!(own.len(), 7, "{widths:?}");
            let wide = |mark: sp_model::EndMark| widths.iter().find(|(have, _, _)| *have == mark).expect("laid out").2;
            assert!(wide(sp_model::EndMark::SmallSquare) < wide(sp_model::EndMark::Square), "{widths:?}");
            assert!(wide(sp_model::EndMark::Bullet) < wide(sp_model::EndMark::Dot), "{widths:?}");
        }
    }

    /// A letter as it is laid out: the file it is from, the letter there and its place.
    type Letter = (u64, u32, f32, f32);

    /// Words laid out in a look, line by line, with the file each letter is from.
    fn lines_of(fonts: &mut Fonts, text: &str, spans: &[sp_model::TextSpan], style: &BoxStyle) -> Vec<Vec<Letter>> {
        let layout = lay_out(fonts, text, spans, style, 60.0, 900.0);
        let line = |line: parley::Line<'_, _>| {
            let runs = line.items().filter_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => Some(run),
                PositionedLayoutItem::InlineBox(_) => None,
            });
            runs.flat_map(|run| {
                let file = run.run().font().data.id();
                run.positioned_glyphs().map(|glyph| (file, glyph.id, glyph.x, glyph.y)).collect::<Vec<_>>()
            })
            .collect()
        };
        layout.lines().map(line).collect()
    }

    fn in_family(family: &str, weight: u16, italic: bool) -> BoxStyle {
        let plain = Theme::builtin().templates[0].boxes[0].clone();
        BoxStyle { font_family: family.to_owned(), weight, italic, ..plain }
    }

    /// The files of a family, as letters laid out in it name them.
    fn files_of(fonts: &mut Fonts, family: &str) -> Vec<u64> {
        let family = fonts.font_cx.collection.family_by_name(family).expect("the family");
        let file = |font: &FontInfo| match font.source().kind() {
            SourceKind::Memory(data) => data.id(),
            SourceKind::Path(path) => panic!("a file of the computer's: {}", path.display()),
        };
        family.fonts().iter().map(file).collect()
    }

    const WORDS: &str = "Свет во тьме светит, і темрява його не здолала. ¿Quién? Größe, grace and truth.";

    /// Words in Calibri or Calibri Light, on a computer without them, are in the letters as wide as
    /// Calibri's, in each of the four faces (a bold Calibri Light in the bold), whether the whole box is set in it or a few words, and however it is written.
    #[test]
    fn words_in_a_calibri_the_computer_lacks_are_as_wide_as_in_calibri() {
        let mut fonts = Fonts::bundled_only();
        // How wide the space, a, W, Zhe and 0 are in each face, of 2048.
        let widths = [
            (400, false, [463, 981, 1822, 1411, 1038]),
            (700, false, [463, 1011, 1856, 1509, 1038]),
            (400, true, [463, 1053, 1823, 1610, 1038]),
            (700, true, [463, 1081, 1857, 1695, 1038]),
        ];
        let faces = |family| widths.map(|(weight, italic, widths)| (family, weight, italic, widths));
        let mut files = Vec::new();
        for (family, weight, italic, widths) in CALIBRIS.into_iter().flat_map(faces) {
            for (letter, wide) in [' ', 'a', 'W', 'ж', '0'].into_iter().zip(widths) {
                let style = in_family(family, weight, italic);
                let layout = lay_out(&mut fonts, &format!("{letter}|"), &[], &style, 2048.0, 100_000.0);
                let bar = lay_out(&mut fonts, "|", &[], &style, 2048.0, 100_000.0);
                assert_eq!(
                    (layout.full_width() - bar.full_width()).round(),
                    wide as f32,
                    "{letter:?} {family} {weight} {italic}"
                );
            }
            let lines = lines_of(&mut fonts, WORDS, &[], &in_family(family, weight, italic));
            assert!(lines.len() > 1 && lines.iter().flatten().all(|letter| letter.1 != 0), "every letter is there");
            let mut from: Vec<u64> = lines.iter().flatten().map(|letter| letter.0).collect();
            from.dedup();
            assert_eq!(from.len(), 1, "all from one file");
            files.extend(from);
            assert_eq!(lines_of(&mut fonts, WORDS, &[], &in_family(&family.to_uppercase(), weight, italic)), lines);
        }
        let light = files.split_off(4);
        assert_eq!(light, files, "the same files, not a second set of them");
        files.sort_unstable();
        files.dedup();
        assert_eq!(files.len(), 4, "a file for each face");
        // A few words of a box.
        let some = sp_model::SpanStyle { font_family: Some("Calibri".to_owned()), ..sp_model::SpanStyle::default() };
        let span = sp_model::TextSpan { start: 5, end: 7, style: some };
        let lines = lines_of(&mut fonts, WORDS, &[span], &in_family(DEFAULT_FONT_FAMILY, 400, false));
        let from: Vec<bool> = lines.iter().flatten().map(|letter| files.contains(&letter.0)).collect();
        assert_eq!(from.iter().filter(|own| **own).count(), 2, "{from:?}");
        assert!(from[5] && from[6]);
    }

    /// The person still sees that Calibri isn't on the computer, and never the name of what stands in.
    #[test]
    fn a_stood_in_calibri_is_not_listed_as_installed() {
        let mut fonts = Fonts::bundled_only();
        for name in CALIBRIS {
            assert!(fonts.font_cx.collection.family_id(name).is_some(), "{name} is stood in for");
        }
        assert!(fonts.font_cx.collection.family_id("Carlito").is_none());
        assert_eq!(fonts.family_names(), [DEFAULT_FONT_FAMILY]);
        let used = CALIBRIS.map(str::to_owned);
        assert_eq!(sp_model::missing_fonts(&used, &fonts.family_names()), used);
        // Nor on this computer, unless it has them itself.
        let mut own = Collection::new(CollectionOptions { shared: false, system_fonts: true });
        let mut now = Fonts::with(found().clone(), true);
        for name in ["Calibri", "Calibri Light", "Carlito"] {
            let listed = now.family_names().iter().any(|listed| listed.eq_ignore_ascii_case(name));
            assert_eq!(listed, own.family_id(name).is_some(), "{name}");
        }
    }

    /// A Calibri or a Calibri Light that is on the computer is left as it is, and listed; where only
    /// one of them is there, the other is stood in for.
    #[test]
    fn a_calibri_the_computer_has_is_the_one_used() {
        for (has, lacks) in [("Calibri", "Calibri Light"), ("Calibri Light", "Calibri")] {
            let own = FontInfoOverride { family_name: Some(has), ..FontInfoOverride::default() };
            let mut collection = bundled_only();
            collection.register_fonts(Blob::new(Arc::new(BUNDLED[0])), Some(own));
            let mut before = Fonts::with(collection.clone(), true);
            stand_in_for_calibri(&mut collection);
            let mut after = Fonts::with(collection, true);
            let file = files_of(&mut before, has);
            assert_eq!((file.len(), files_of(&mut after, has)), (1, file));
            for (weight, italic) in [(400, false), (700, true)] {
                let style = in_family(has, weight, italic);
                let lines = lines_of(&mut after, WORDS, &[], &style);
                assert_eq!(lines, lines_of(&mut before, WORDS, &[], &style));
            }
            assert_eq!(files_of(&mut after, lacks).len(), 4, "{lacks} is stood in for");
            assert_eq!(after.family_names(), [DEFAULT_FONT_FAMILY, has]);
        }
    }

    /// Words in every typeface but the two come out as they did: in our own, in others the computer
    /// hasn't got (Calibri's sisters too), and in one it has, with letters that typeface lacks.
    #[test]
    fn what_stands_in_for_calibri_changes_no_other_words() {
        let mut before = Collection::new(CollectionOptions { shared: false, system_fonts: true });
        add_bundled(&mut before);
        let mut after = before.clone();
        stand_in_for_calibri(&mut after);
        let (mut before, mut after) = (Fonts::with(before, true), Fonts::with(after, true));
        let mut families: Vec<String> = [DEFAULT_FONT_FAMILY, "Candara Light", "Carlito", "Aptos", "No Such Face"]
            .into_iter()
            .chain(["Arial", "DejaVu Sans"])
            .map(str::to_owned)
            .collect();
        families.push(before.family_names().pop().expect("a family"));
        let words = format!("{WORDS} ✝ 光 אור 😀");
        for family in families {
            for (weight, italic) in [(400, false), (700, true)] {
                let style = in_family(&family, weight, italic);
                let (was, is) = [&mut before, &mut after].map(|fonts| lines_of(fonts, &words, &[], &style)).into();
                // (Each collection gives the bundled files the same numbers; those of the computer's are
                // read once for all.)
                assert_eq!(is, was, "{family} {weight} {italic}");
            }
        }
    }

    const ENGLISH: u16 = 0x409;

    /// A font file with these names (which, in what language, what) and this weight.
    fn renamed(font: &[u8], names: &[(u16, u16, &str)], weight: u16) -> Vec<u8> {
        let mut font = font.to_vec();
        let count = names.len() as u16;
        let mut table: Vec<u8> = [0, count, 6 + count * 12].into_iter().flat_map(u16::to_be_bytes).collect();
        let mut texts = Vec::new();
        for (id, language, text) in names {
            let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            let record = [3, 1, *language, *id, text.len() as u16, texts.len() as u16];
            table.extend(record.into_iter().flat_map(u16::to_be_bytes));
            texts.extend(text);
        }
        table.extend(texts);
        let record = |font: &[u8], tag: &[u8]| {
            let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
            (0..tables).map(|table| 12 + table * 16).find(|at| &font[*at..at + 4] == tag).expect("the table")
        };
        let (names_at, os2) = (record(&font, b"name"), record(&font, b"OS/2"));
        let place = [font.len() as u32, table.len() as u32].map(u32::to_be_bytes).concat();
        font[names_at + 8..names_at + 16].copy_from_slice(&place);
        let os2 = u32::from_be_bytes(font[os2 + 8..os2 + 12].try_into().expect("four")) as usize;
        font[os2 + 4..os2 + 6].copy_from_slice(&weight.to_be_bytes());
        font.extend(table);
        font
    }

    /// The names a face of `family` has: its old family, its full name, its family.
    fn face_names<'a>(old: &'a str, full: &'a str, family: &'a str) -> [(u16, u16, &'a str); 4] {
        [(1, ENGLISH, old), (4, ENGLISH, full), (6, ENGLISH, full), (16, ENGLISH, family)]
    }

    /// The weight and slant of each font a name leads to.
    fn faces_of(fonts: &mut Fonts, name: &str) -> Option<Vec<(f32, bool)>> {
        let family = fonts.font_cx.collection.family_by_name(name)?;
        let mut faces: Vec<_> = family
            .fonts()
            .iter()
            .map(|font| (font.weight().value(), font.style() != parley::FontStyle::Normal))
            .collect();
        faces.sort_by(|a, b| a.partial_cmp(b).expect("weights"));
        Some(faces)
    }

    /// Windows and the Mac keep Calibri's light face among Calibri's: words in "Calibri Light" are in
    /// that face, not in what stands in for it, nor in another of Calibri's. It has no bold: bold words
    /// are in Calibri's own.
    #[test]
    fn a_calibri_light_filed_under_calibri_is_the_one_used() {
        let mut collection = bundled_only();
        let faces = [
            (CARLITO[0], "Calibri", "Calibri", 400),
            (CARLITO[1], "Calibri", "Calibri Bold", 700),
            (CARLITO[0], "Calibri Light", "Calibri Light", 300),
            (CARLITO[2], "Calibri Light", "Calibri Light Italic", 300),
        ];
        let mut files = Vec::new();
        for (font, old, full, weight) in faces {
            let data = Blob::new(Arc::new(renamed(font, &face_names(old, full, "Calibri"), weight)));
            files.push(data.id());
            let named = FontInfoOverride { family_name: Some("Calibri"), ..FontInfoOverride::default() };
            collection.register_fonts(data, Some(named));
        }
        collection.learn_face_names(None, Limit::NONE);
        stand_in_for_calibri(&mut collection);
        let mut fonts = Fonts::with(collection, true);
        let mut file =
            |family, weight, italic| lines_of(&mut fonts, WORDS, &[], &in_family(family, weight, italic))[0][0].0;
        assert_eq!(file("Calibri Light", 400, false), files[2]);
        assert_eq!(file("CALIBRI LIGHT", 300, false), files[2]);
        assert_eq!(file("Calibri Light", 700, false), files[1]);
        assert_eq!(file("Calibri Light", 400, true), files[3]);
        assert_eq!((file("Calibri", 400, false), file("Calibri", 700, false)), (files[0], files[1]));
        assert_eq!(fonts.family_names(), [DEFAULT_FONT_FAMILY, "Calibri"], "a face is not a family");
    }

    /// Any face is found by its own names, in each language, where no family has them, and nothing else
    /// is. The names are read once: files changed or gone afterwards change nothing, on the screens'
    /// thread or any other, so a look-up opens none.
    #[test]
    fn a_face_is_found_by_its_own_names_and_no_file_is_opened_for_it() {
        let folder = crate::test_folder::folder();
        let chinese = [(1, 0x804, "\u{7b49}\u{7ebf} Light")];
        let light = [&face_names("Heavy Face Light", "Heavy Face Light", "Heavy Face")[..], &chinese].concat();
        let faces = [
            ("a", CARLITO[0], &face_names("Heavy Face", "Heavy Face", "Heavy Face")[..], 400),
            ("b", CARLITO[1], &face_names("Heavy Face", "Heavy Face Bold", "Heavy Face"), 700),
            ("c", CARLITO[3], &face_names("Heavy Face", "Heavy Face Bold Italic", "Heavy Face"), 700),
            ("d", CARLITO[1], &face_names("Black Face Heavy", "Black Face Heavy", "Heavy Face"), 900),
            ("e", CARLITO[0], &light, 300),
            ("g", CARLITO[2], &face_names("Heavy Face Light Italic", "Heavy Face Light Italic", "Heavy Face"), 300),
            // Its old family is another family's name, and goes on leading there.
            ("f", CARLITO[0], &face_names("Heavy Face", "Other Face Thin", "Other Face"), 100),
        ];
        for (file, font, names, weight) in faces {
            std::fs::write(folder.join(file).with_extension("ttf"), renamed(font, names, weight)).expect("written");
        }
        let mut fonts = Fonts::only_from(&[&folder]);
        let collection = fonts.font_cx.collection.clone();
        let listed = fonts.family_names();
        // Whatever opened a file now would find a face of another name in it, or none.
        for file in ["a", "b", "c"] {
            let late = renamed(CARLITO[0], &face_names("Heavy Face Late", "Heavy Face Late", "Heavy Face"), 400);
            std::fs::write(folder.join(file).with_extension("ttf"), late).expect("written");
        }
        for file in ["d", "e", "f", "g"] {
            std::fs::remove_file(folder.join(file).with_extension("ttf")).expect("gone");
        }
        let all = vec![(300.0, false), (300.0, true), (400.0, false), (700.0, false), (700.0, true), (900.0, false)];
        let light = vec![(300.0, false), (300.0, true), (700.0, false), (700.0, true), (900.0, false)];
        let look = |fonts: &mut Fonts| {
            assert_eq!(faces_of(fonts, "Heavy Face"), Some(all.clone()));
            assert_eq!(faces_of(fonts, "black face heavy"), Some(vec![(700.0, true), (900.0, false)]));
            assert_eq!(faces_of(fonts, "Heavy Face Light"), Some(light.clone()), "with its italic");
            assert_eq!(faces_of(fonts, "\u{7b49}\u{7ebf} Light"), Some(light.clone()));
            assert_eq!(
                faces_of(fonts, "Heavy Face Bold"),
                Some(vec![(700.0, false), (700.0, true), (900.0, false)]),
                "with its italic"
            );
            assert_eq!(faces_of(fonts, "Heavy Face Bold Italic"), Some(vec![(700.0, true)]));
            assert_eq!(faces_of(fonts, "Other Face Thin"), Some(vec![(100.0, false)]));
            for name in ["Heavy Face Late", "Heavy Face Thin", "Heavy", "Light", "Heavy Faces Light", " ", ""] {
                assert_eq!(faces_of(fonts, name), None, "{name:?}");
            }
        };
        look(&mut fonts);
        assert_eq!(fonts.family_names(), listed, "a face is not a family");
        let screens = std::thread::scope(|scope| {
            let screens = scope.spawn(|| {
                read_fonts_elsewhere(Arc::new(|| ()));
                look(&mut Fonts::with(collection, true));
            });
            screens.join()
        });
        assert!(screens.is_ok(), "otherwise on the screens' thread");
    }

    /// What was read of the font files is kept between starts: then none is opened but those that are new
    /// or changed, and what a kept face says is what its file says. A damaged file is made again.
    #[test]
    fn the_names_of_the_faces_are_kept_and_only_new_font_files_are_opened() {
        let base = crate::test_folder::folder();
        let (folder, keep) = (base.join("fonts"), base.join("own").join("font-names.cache"));
        let folders = [folder.clone()];
        std::fs::create_dir_all(&folder).expect("a folder");
        let write = |file: &str, font, names: &[(u16, u16, &str)], weight| {
            std::fs::write(folder.join(file), renamed(font, names, weight)).expect("written");
        };
        write("a.ttf", CARLITO[0], &face_names("Heavy Face", "Heavy Face", "Heavy Face"), 400);
        write("b.ttf", CARLITO[0], &face_names("Heavy Face Light", "Heavy Face Light", "Heavy Face"), 300);
        write("c.ttf", CARLITO[2], &face_names("Heavy Face Light", "Heavy Face Light Italic", "Heavy Face"), 300);
        std::fs::write(folder.join("desktop.ini"), "[no font]").expect("written");
        // Reading so slow that the start's time is over after this many files.
        let learn = |files: usize| {
            let mut collection = bundled_only();
            let learnt = collection.learn_face_names_in(&folders, Some(&keep), Limit { files, ..Limit::NONE });
            assert_eq!(collection.face_names_known(), learnt.all);
            // While some names aren't known, it can't be said that one is missing.
            let (used, listed) = (["Heavy Face Light", "No Such Face"].map(str::to_owned), ["Heavy Face".to_owned()]);
            let missing = learnt.all.then(|| vec!["No Such Face".to_owned()]);
            assert_eq!(missing_from(Some(&collection), &used, &listed), missing);
            assert_eq!(missing_from(Some(&collection), &listed, &listed), Some(Vec::new()), "each is in the list");
            let lines = |fonts: &mut Fonts, italic| {
                lines_of(fonts, WORDS, &[], &in_family("Heavy Face Light", 400, italic))
                    .into_iter()
                    .map(|line| line.into_iter().map(|(_, glyph, x, y)| (glyph, x, y)).collect::<Vec<_>>())
                    .collect::<Vec<_>>()
            };
            let mut fonts = Fonts::with(collection, true);
            let drawn = [false, true].map(|italic| lines(&mut fonts, italic));
            ((learnt.all, learnt.opened), faces_of(&mut fonts, "Heavy Face Light"), drawn)
        };
        let light = Some(vec![(300.0, false), (300.0, true)]);
        // Starts too slow for it leave all as it was, and each gets further.
        let (none, unknown, substitute) = learn(0);
        assert_eq!((none, unknown), ((false, 0), None));
        for _ in 0..2 {
            assert_eq!(learn(1), ((false, 1), None, substitute.clone()));
        }
        let (first, faces, drawn) = learn(9);
        assert_eq!((first, &faces), ((true, 2), &light));
        assert_ne!(drawn, substitute);
        let again = learn(0);
        assert_eq!(again, ((true, 0), light.clone(), drawn.clone()), "no file is opened, and all is the same");
        // Damaged: cut short, changed, of another kind.
        let whole = std::fs::read_to_string(&keep).expect("kept");
        for damaged in [&whole[..whole.len() / 2], &whole.replace("300", "900"), "", "something else\n"] {
            std::fs::write(&keep, damaged).expect("written");
            assert_eq!(learn(9), ((true, 4), light.clone(), drawn.clone()));
        }
        // The rest read later: nothing once the app quits, and otherwise all, for the next start.
        std::fs::remove_file(&keep).expect("gone");
        parley::fontique::keep_face_names(&folders, &keep, &|| false);
        assert!(!keep.exists());
        parley::fontique::keep_face_names(&folders, &keep, &|| true);
        assert_eq!(learn(0), ((true, 0), light.clone(), drawn.clone()));
        // Nothing half written is left beside it.
        assert_eq!(std::fs::read_dir(base.join("own")).expect("the folder").count(), 1);
        // One taken away, one new, one changed.
        std::fs::remove_file(folder.join("c.ttf")).expect("gone");
        write("d.ttf", CARLITO[1], &face_names("Heavy Face Black", "Heavy Face Black", "Heavy Face"), 900);
        write("b.ttf", CARLITO[0], &face_names("Heavy Face Light", "Heavy Face Light too", "Heavy Face"), 310);
        let changed = learn(9);
        let after = learn(0);
        assert_eq!((changed.0, changed.1), ((true, 2), Some(vec![(310.0, false), (900.0, false)])));
        assert_eq!((after.0, after.1), ((true, 0), Some(vec![(310.0, false), (900.0, false)])));
    }

    /// Bold and italic words in a face named by itself are in its family's bold and italic: nothing here
    /// draws a face heavier or slanted. Regular words stay in the face named. The same where the names
    /// come from the file they are kept in.
    #[test]
    fn bold_and_italic_words_in_a_face_named_by_itself_are_in_its_familys() {
        let base = crate::test_folder::folder();
        let (folders, keep) = ([base.join("fonts")], base.join("font-names.cache"));
        std::fs::create_dir_all(&folders[0]).expect("a folder");
        // The file's name says what is in it: its family, weight and slant.
        let write = |family: &str, old: &str, weight: u16, italic: bool| {
            let slant = if italic { " Italic" } else { "" };
            let full = format!("{family} no. {weight}{slant}");
            let font = CARLITO[if italic { 2 } else { 0 }];
            let file = folders[0].join(format!("{family} {weight}{slant}.ttf"));
            std::fs::write(file, renamed(font, &face_names(old, &full, family), weight)).expect("written");
        };
        for (weight, old) in
            [(300, "Grand Light"), (400, "Grand"), (600, "Grand Semibold"), (700, "Grand"), (900, "Grand Black")]
        {
            write("Grand", old, weight, false);
            // (As Arial Black, the blackest has no italic.)
            if weight != 900 {
                write("Grand", old, weight, true);
            }
        }
        // A family with no bold at all, and one with a light face and a bold but no light italic.
        write("Plain", "Plain Light", 300, false);
        write("Plain", "Plain", 400, false);
        write("Small", "Small Light", 300, false);
        for (weight, italic) in [(400, false), (400, true), (700, false), (700, true)] {
            write("Small", "Small", weight, italic);
        }
        let files: Vec<(String, Vec<u8>)> = std::fs::read_dir(&folders[0])
            .expect("the folder")
            .flatten()
            .map(|file| (file.path().file_stem().expect("a name").to_string_lossy().into_owned(), file.path()))
            .map(|(name, path)| (name, std::fs::read(path).expect("read")))
            .collect();
        for opened in [files.len(), 0] {
            let mut collection = bundled_only();
            let learnt = collection.learn_face_names_in(&folders, Some(&keep), Limit::NONE);
            assert_eq!((learnt.all, learnt.opened), (true, opened));
            let mut fonts = Fonts::with(collection, true);
            // The file that regular, bold, italic and bold italic words are drawn with.
            let mut drawn = |name: &str| {
                [(400, false), (700, false), (400, true), (700, true)].map(|(weight, italic)| {
                    let layout = lay_out(&mut fonts, WORDS, &[], &in_family(name, weight, italic), 60.0, 900.0);
                    let run = layout.lines().flat_map(|line| line.runs().collect::<Vec<_>>()).next().expect("a run");
                    let data = run.font().data.as_ref();
                    let file = files.iter().find(|(_, whole)| whole == data).map(|(file, _)| file.as_str());
                    file.unwrap_or("another").to_owned()
                })
            };
            let grand = |faces: [&str; 4]| faces.map(|face| format!("Grand {face}"));
            assert_eq!(drawn("Grand Light"), grand(["300", "700", "300 Italic", "700 Italic"]));
            assert_eq!(drawn("Grand no. 300"), grand(["300", "700", "300 Italic", "700 Italic"]), "its full name");
            assert_eq!(drawn("Grand Semibold"), grand(["600", "700", "600 Italic", "700 Italic"]));
            assert_eq!(drawn("Grand Black"), grand(["900", "900", "700 Italic", "700 Italic"]));
            assert_eq!(drawn("Grand no. 300 Italic"), grand(["300 Italic", "700 Italic", "300 Italic", "700 Italic"]));
            assert_eq!(drawn("Plain Light"), ["Plain 300"; 4], "there is no other");
            assert_eq!(drawn("Small Light"), ["Small 300", "Small 700", "Small 400 Italic", "Small 700 Italic"]);
        }
    }

    /// Does something while nobody can open a file, as when another program holds it.
    #[cfg(any(unix, windows))]
    fn while_held<T>(file: &Path, work: impl FnOnce() -> T) -> T {
        #[cfg(windows)]
        let _held = {
            use std::os::windows::fs::OpenOptionsExt as _;
            std::fs::OpenOptions::new().read(true).share_mode(0).open(file).expect("held")
        };
        #[cfg(unix)]
        let open_to = |mode| {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).expect("set");
        };
        #[cfg(unix)]
        open_to(0o000);
        let came = work();
        #[cfg(unix)]
        open_to(0o644);
        came
    }

    /// A font file another program holds, or that can't be read just now, takes no names from the others,
    /// and isn't kept as one without faces: the next start reads it.
    #[test]
    #[cfg(any(unix, windows))]
    fn a_font_file_that_cannot_be_read_now_is_tried_again_at_the_next_start() {
        let base = crate::test_folder::folder();
        let (folders, keep) = ([base.join("fonts")], base.join("font-names.cache"));
        std::fs::create_dir_all(&folders[0]).expect("a folder");
        let files =
            [("a.ttf", "Heavy Face Light", 300), ("b.ttf", "Heavy Face Black", 900)].map(|(file, name, weight)| {
                let file = folders[0].join(file);
                std::fs::write(&file, renamed(CARLITO[0], &face_names(name, name, "Heavy Face"), weight))
                    .expect("written");
                file
            });
        let learn = || {
            let mut collection = bundled_only();
            let learnt = collection.learn_face_names_in(&folders, Some(&keep), Limit::NONE);
            let known = ["Heavy Face Light", "Heavy Face Black"].map(|name| collection.has_face_named(name));
            ((learnt.all, learnt.opened), known)
        };
        let (first, still) = while_held(&files[1], || (learn(), learn()));
        let (then, after) = (learn(), learn());
        // The same where the rest is read later.
        std::fs::remove_file(&keep).expect("gone");
        while_held(&files[1], || parley::fontique::keep_face_names(&folders, &keep, &|| true));
        let later = learn();
        assert_eq!(first, ((true, 2), [true, false]));
        assert_eq!(still, ((true, 1), [true, false]), "only the one held is tried again");
        assert_eq!((then, after), (((true, 1), [true, true]), ((true, 0), [true, true])));
        assert_eq!(later, ((true, 1), [true, true]));
    }

    /// A collection (.ttc) of these fonts, one face each.
    fn collection_of(fonts: &[Vec<u8>]) -> Vec<u8> {
        let mut file = [&b"ttcf"[..], &[0, 1, 0, 0], &(fonts.len() as u32).to_be_bytes()].concat();
        let list = file.len();
        file.resize(list + fonts.len() * 4, 0);
        for (at, font) in fonts.iter().enumerate() {
            file.resize(file.len().next_multiple_of(4), 0);
            let start = file.len() as u32;
            file[list + at * 4..][..4].copy_from_slice(&start.to_be_bytes());
            let mut font = font.clone();
            // Where each table is, is said from the start of the whole file.
            for table in 0..usize::from(u16::from_be_bytes([font[4], font[5]])) {
                let place = &mut font[12 + table * 16 + 8..][..4];
                let moved = start + u32::from_be_bytes((&*place).try_into().expect("four"));
                place.copy_from_slice(&moved.to_be_bytes());
            }
            file.extend(font);
        }
        file
    }

    /// Damaged faces in a collection take nothing from the whole ones after them: those are found by
    /// their names and drawn with. So they are where an earlier version kept fewer of them.
    #[test]
    fn a_damaged_face_in_a_collection_hides_none_of_the_others() {
        let base = crate::test_folder::folder();
        let faces = [("Lost Face", 400), ("Heavy Face Light", 300), ("Lost Face Too", 400), ("Heavy Face Black", 900)]
            .map(|(name, weight)| renamed(CARLITO[0], &face_names(name, name, "Heavy Face"), weight));
        let far = u32::MAX - 64;
        for damage in ["its place", "its list of tables", "its names"] {
            let mut file = collection_of(&faces);
            for lost in [0, 2] {
                let in_list = 12 + lost * 4;
                let face = u32::from_be_bytes(file[in_list..][..4].try_into().expect("four")) as usize;
                match damage {
                    "its place" => file[in_list..][..4].copy_from_slice(&far.to_be_bytes()),
                    "its list of tables" => file[face..][..12].fill(0),
                    _ => {
                        let tables = usize::from(u16::from_be_bytes([file[face + 4], file[face + 5]]));
                        let mut records = (0..tables).map(|table| face + 12 + table * 16);
                        let names = records.find(|at| &file[*at..][..4] == b"name").expect("the table");
                        file[names + 8..][..4].copy_from_slice(&far.to_be_bytes());
                    }
                }
            }
            let (folders, keep) = ([base.join(damage)], base.join(damage).with_extension("cache"));
            std::fs::create_dir_all(&folders[0]).expect("a folder");
            std::fs::write(folders[0].join("all.ttc"), &file).expect("written");
            let learn = || {
                let mut collection = bundled_only();
                let learnt = collection.learn_face_names_in(&folders, Some(&keep), Limit::NONE);
                let names = ["Lost Face", "Heavy Face Light", "Lost Face Too", "Heavy Face Black"];
                let known = names.map(|name| collection.has_face_named(name));
                (((learnt.all, learnt.opened), known), collection)
            };
            let found = [false, true, false, true];
            let (first, collection) = learn();
            assert_eq!(first, ((true, 1), found), "{damage}");
            assert_eq!(learn().0, ((true, 0), found), "{damage}: kept");
            let mut fonts = Fonts::with(collection, true);
            for (name, index) in [("Heavy Face Light", 1), ("Heavy Face Black", 3)] {
                let layout = lay_out(&mut fonts, WORDS, &[], &in_family(name, 400, false), 60.0, 900.0);
                let run = layout.lines().flat_map(|line| line.runs().collect::<Vec<_>>()).next().expect("a run");
                let font = run.font();
                assert!(font.data.as_ref() == file && font.index == index, "{damage}: {name} is not drawn with");
            }
            // What the version before kept is not taken for all there is.
            let now = std::fs::read_to_string(&keep).expect("kept");
            let (_, rest) = now.split_once('\n').expect("a first line");
            std::fs::write(&keep, format!("SoftPresenter font names 1\n{rest}")).expect("written");
            assert_eq!(learn().0, ((true, 1), found), "{damage}: read again");
        }
    }

    /// A collection that lists a million faces more than it has, each with a long list of tables, costs no more
    /// than its size allows, and the faces it does have are found. One that says it has more than its list
    /// has room for is no collection to the reader of fonts, and is as soon done.
    #[test]
    fn a_collection_with_a_made_up_number_of_faces_is_soon_done() {
        let folder = crate::test_folder::folder();
        let faces = [("Heavy Face Light", 300), ("Heavy Face Black", 900)]
            .map(|(name, weight)| renamed(CARLITO[0], &face_names(name, name, "Heavy Face"), weight));
        // The list goes on for a million faces more, all of them at the end of the file.
        const MORE: usize = 1_000_000;
        let mut file = collection_of(&faces);
        let moved = (MORE * 4) as u32;
        for face in 0..2 {
            let place = u32::from_be_bytes(file[12 + face * 4..][..4].try_into().expect("four")) as usize;
            for table in 0..usize::from(u16::from_be_bytes([file[place + 4], file[place + 5]])) {
                let at = place + 12 + table * 16 + 8;
                let there = u32::from_be_bytes(file[at..][..4].try_into().expect("four")) + moved;
                file[at..][..4].copy_from_slice(&there.to_be_bytes());
            }
            file[12 + face * 4..][..4].copy_from_slice(&(place as u32 + moved).to_be_bytes());
        }
        let end = (file.len() + MORE * 4) as u32;
        file.splice(20..20, std::iter::repeat_n(end.to_be_bytes(), MORE).flatten());
        file.extend([0, 1, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0]);
        file.resize(file.len() + 0xffff * 16, 0);
        for (said, found) in [(MORE as u32 + 2, true), (u32::MAX, false)] {
            file[8..12].copy_from_slice(&said.to_be_bytes());
            std::fs::write(folder.join("all.ttc"), &file).expect("written");
            let (folder, (tell, told)) = (folder.clone(), channel());
            std::thread::spawn(move || {
                let mut collection = bundled_only();
                let learnt = collection.learn_face_names_in(&[folder], None, Limit::NONE);
                let known = ["Heavy Face Light", "Heavy Face Black"].map(|name| collection.has_face_named(name));
                let _ = tell.send(((learnt.all, learnt.opened), known));
            });
            let came = told.recv_timeout(std::time::Duration::from_secs(60));
            assert_eq!(came, Ok(((true, 1), [found; 2])), "{said} faces");
        }
    }

    /// A start killed as it wrote the kept names left its half-written file behind. A later start clears it
    /// away, but not one another copy of the app may be writing now, and nothing else.
    #[test]
    fn a_half_written_file_of_an_earlier_start_is_cleared_away_and_nothing_else() {
        let base = crate::test_folder::folder();
        let (folders, own) = ([base.join("fonts")], base.join("own"));
        let keep = own.join("font-names.cache");
        for folder in [&folders[0], &own, &own.join("font-names.77.new")] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        let font = renamed(CARLITO[0], &face_names("Heavy Face Light", "Heavy Face Light", "Heavy Face"), 300);
        std::fs::write(folders[0].join("a.ttf"), font).expect("written");
        let now = std::time::SystemTime::now();
        let hours = |hours: u64| std::time::Duration::from_secs(hours * 3600);
        let write = |name: &str, changed| {
            let file = std::fs::File::create(own.join(name)).expect("made");
            file.set_modified(changed).expect("set");
        };
        let old = now - hours(48);
        let left = ["font-names.4294967295.new", "font-names.12.new"];
        let others = [
            "font-names.new",
            "font-names..new",
            "font-names.12x.new",
            "font-names.+12.new",
            "font-names.12.new.txt",
            "font-names.12.part",
            "my font-names.12.new",
            "songs-at-start.12.new",
            "songs-at-start.cache",
        ];
        for name in left.iter().chain(&others) {
            write(name, old);
        }
        // Just written, and by a clock that was ahead.
        write("font-names.13.new", now);
        write("font-names.14.new", now + hours(48));
        let learnt = bundled_only().learn_face_names_in(&folders, Some(&keep), Limit::NONE);
        assert!(learnt.all);
        let mut there: Vec<String> = std::fs::read_dir(&own)
            .expect("the folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        there.sort();
        let kept = ["font-names.cache", "font-names.13.new", "font-names.14.new", "font-names.77.new"];
        let mut expected: Vec<&str> = others.into_iter().chain(kept).collect();
        expected.sort_unstable();
        assert_eq!(there, expected);
    }

    /// A font file whose opening never comes back, such as a link to a computer that is switched off, holds a
    /// start no longer than the start waits for names. The faces of all other files are known, those after
    /// it too. (A pipe nobody writes to stands for it.)
    #[test]
    #[cfg(unix)]
    fn a_font_file_that_never_answers_does_not_hold_the_start() {
        use std::time::{Duration, Instant};
        let base = crate::test_folder::folder();
        let (folder, keep) = (base.join("fonts"), base.join("font-names.cache"));
        std::fs::create_dir_all(&folder).expect("a folder");
        let names: Vec<String> = (0..24).map(|at| format!("Heavy Face no. {at}")).collect();
        for (at, name) in names.iter().enumerate() {
            let font = renamed(CARLITO[0], &face_names(name, name, "Heavy Face"), 300);
            std::fs::write(folder.join(format!("{at}.ttf")), font).expect("written");
        }
        let pipe = folder.join("far.ttf");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo").success());
        let (tell, told) = channel();
        std::thread::spawn(move || {
            // The first start, and one with all other files kept.
            for _ in 0..2 {
                let mut collection = bundled_only();
                let until = Instant::now() + Duration::from_secs(3);
                let limit = Limit { until: Some(until), ..Limit::NONE };
                let learnt = collection.learn_face_names_in(std::slice::from_ref(&folder), Some(&keep), limit);
                let found = names.iter().filter(|name| collection.has_face_named(name)).count();
                let _ = tell.send((learnt.opened, found, collection.face_names_known()));
            }
        });
        let came = [(); 2].map(|()| told.recv_timeout(Duration::from_secs(20)));
        // Now it answers, so that no thread is left waiting.
        drop(std::fs::OpenOptions::new().read(true).write(true).open(&pipe).expect("open"));
        // (That all are known can't be said: the one that doesn't answer may have any.)
        assert_eq!(came, [Ok((25, 24, false)), Ok((1, 24, false))]);
    }

    /// The same with a face every such computer has, as the system files it.
    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn a_light_face_of_the_systems_is_found_and_not_called_missing() {
        let name = if cfg!(windows) { "Segoe UI Light" } else { "Helvetica Neue Light" };
        let mut fonts = Fonts::new();
        let faces = faces_of(&mut fonts, name).expect("the face");
        // The light one, and its family's bold for bold words.
        assert!(faces.contains(&(300.0, false)) && faces.contains(&(700.0, false)), "{faces:?}");
        assert!(faces.iter().all(|(weight, _)| *weight == 300.0 || *weight >= 600.0), "{faces:?}");
        let (used, listed) = ([name, "No Such Face"].map(str::to_owned), fonts.family_names());
        assert_eq!(missing_fonts(&used, &listed), Some(vec!["No Such Face".to_owned()]));
        assert_eq!(missing_fonts(&used, &[]), None, "nothing can be said before the fonts are found");
        assert!(!listed.iter().any(|family| family == name));
    }

    /// How much of the time it takes to find the fonts goes to the names of their faces. Prints; run by
    /// hand.
    #[test]
    #[ignore = "a measurement, run by hand with --nocapture"]
    fn how_long_the_names_of_the_faces_take() {
        let keep = crate::test_folder::folder().join("font-names.cache");
        for kept in [false, false, true, true, true, true] {
            let started = std::time::Instant::now();
            let mut collection = Collection::new(CollectionOptions { shared: false, system_fonts: true });
            let found = started.elapsed();
            let learnt = collection.learn_face_names(kept.then_some(&*keep), Limit::NONE);
            let all = started.elapsed();
            let ids: Vec<_> = collection.family_ids().collect();
            let faces: usize =
                ids.iter().filter_map(|id| collection.family(*id)).map(|family| family.fonts().len()).sum();
            let size = std::fs::metadata(&keep).map_or(0, |about| about.len());
            println!(
                "{} families, {faces} faces: found in {found:?}, their names in {:?}, {} files opened, kept: {kept}, {size} bytes",
                ids.len(),
                all - found,
                learnt.opened
            );
        }
    }

    /// Fonts this computer has, with pair kerning, to copy and spoil. Empty on a computer with
    /// none of them.
    fn fonts_to_copy() -> Vec<PathBuf> {
        [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Times New Roman.ttf",
            "C:\\Windows\\Fonts\\arial.ttf",
            "C:\\Windows\\Fonts\\times.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSerif.ttf",
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .collect()
    }

    /// A folder of its own for a test, beside the test program, with a copy of `font` in it.
    fn copy_into(name: &str, font: &Path) -> PathBuf {
        let program = std::env::current_exe().expect("this test program");
        let folder = program.parent().expect("its folder").join(format!("font-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder for the copy");
        std::fs::copy(font, folder.join(font.file_name().expect("a name"))).expect("a copy");
        folder
    }

    /// The one font file in a folder.
    fn the_file_in(folder: &Path) -> PathBuf {
        std::fs::read_dir(folder).expect("the folder").flatten().next().expect("the copy").path()
    }

    /// The family of the fonts in a folder (only the folder is looked at; nothing is read).
    fn family_in(folder: &Path) -> String {
        Fonts::only_from(&[folder]).family_names().into_iter().next().expect("a family in the copy")
    }

    /// Whether a file has been read for the shaper, or is being read.
    fn read_or_reading(path: &Path) -> bool {
        let files = files();
        files.read.get(path).is_some_and(Option::is_some) || files.reading.contains(path)
    }

    /// Every glyph of a text laid out in a family, with its place.
    fn glyphs(fonts: &mut Fonts, family: &str, text: &str) -> Vec<(u32, f32, f32)> {
        let mut style = Theme::builtin().templates[0].boxes[0].clone();
        style.font_family = family.to_owned();
        let layout = lay_out(fonts, text, &[], &style, 60.0, 10_000.0);
        let mut found = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    found.extend(run.positioned_glyphs().map(|glyph| (glyph.id, glyph.x, glyph.y)));
                }
            }
        }
        found
    }

    /// A slide of a text in a family as the GPU would be handed it: the scene, with every
    /// letter's outline read from the font, which the renderer does as it draws.
    fn drawn(fonts: &mut Fonts, family: &str, text: &str) -> Vec<u8> {
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            for style in &mut template.boxes {
                style.font_family = family.to_owned();
            }
        }
        let slide = Slide::new(vec![Object::text(Role::primary(), text)]);
        let built = build_scene(fonts, Some(&slide), &theme, 640, 360);
        let mut packed = Vec::new();
        let _ = vello::low_level::vello_encoding::Resolver::new().resolve(built.scene.encoding(), &mut packed);
        packed
    }

    /// What is laid out and drawn before the file changes.
    const BEFORE: &str = "mm";
    /// Letters not laid out before the file changes, in pairs a font kerns.
    const AFTER: &str = "AVATAR Type WAVE To. LTV 0123456789 fjord";

    /// Changes a font file in place, as another program might.
    fn spoil(file: &Path, how: &str) {
        match how {
            "cut" => {
                let open = std::fs::OpenOptions::new().write(true).open(file).expect("the copy opens");
                open.set_len(4096).expect("the copy is cut short");
            }
            "zeroed" => std::fs::write(file, vec![0u8; 20_000]).expect("the copy is written over"),
            "replaced" => {
                let other = std::env::var_os("SP_TEST_FONT_OTHER").expect("another font");
                let bytes = std::fs::read(other).expect("the other font");
                std::fs::write(file, bytes).expect("the copy is written over with another font");
            }
            "gone" => std::fs::remove_file(file).expect("the copy is taken away"),
            other => panic!("no such change: {other}"),
        }
    }

    /// After the font in `file` was first had: checks it was had the way this run is about (from
    /// a private copy, which left no name behind, or read whole), and says which.
    fn check_how_it_was_had(file: &Path, copied: bool) -> &'static str {
        let had = how(file).expect("the font file was had");
        if !copied {
            assert_eq!(had, None, "a font file anybody may change was mapped");
            return "read whole";
        }
        let copies = std::env::var_os("SOFTPRESENTER_FONT_COPIES").map(PathBuf::from).expect("a folder for copies");
        // (Never made where there are no copies.)
        let left: Vec<_> = std::fs::read_dir(&copies).map(|found| found.flatten().collect()).unwrap_or_default();
        assert!(left.is_empty(), "a copy was left with a name: {left:?}");
        match had {
            Some(from) => {
                assert_eq!(from, MappedFrom::PrivateCopy);
                "mapped from a private copy"
            }
            // Only on a Mac is a copy certain (Windows makes none, and a Linux disk may be
            // one copies aren't kept on); there the test would have tested nothing.
            None if cfg!(target_os = "macos") => panic!("the font was read whole, not mapped from a private copy"),
            None => "read whole (NOTHING LEARNT about private copies here)",
        }
    }

    /// Run by the test below in a process of its own, because where this goes wrong the
    /// process is killed, and that must not be the one running the tests.
    #[test]
    fn font_file_changes_helper() {
        let Some(folder) = std::env::var_os("SP_TEST_FONT_FOLDER").map(PathBuf::from) else { return };
        let how = std::env::var("SP_TEST_FONT_CHANGE").unwrap_or_default();
        let (how, copied) = match how.strip_prefix("copy-") {
            Some(how) => (how.to_owned(), true),
            None => (how, false),
        };
        let spoilt = folder.join("spoilt");
        let file = the_file_in(&spoilt);
        let family = family_in(&spoilt);
        if let Some(how) = how.strip_prefix("before-first-use-") {
            // Spoilt after the fonts were looked for, before anything was laid out in it:
            // drawn as a family the computer doesn't have is.
            let mut fonts = Fonts::new();
            fonts.font_cx.collection.load_fonts_from_paths([&spoilt]);
            spoil(&file, how);
            let missing = "A Family Nobody Has";
            let laid_out = glyphs(&mut fonts, &family, AFTER);
            let had = check_how_it_was_had(&file, copied);
            assert_eq!(laid_out, glyphs(&mut fonts, missing, AFTER));
            assert!(drawn(&mut fonts, &family, AFTER) == drawn(&mut fonts, missing, AFTER));
            let letters = laid_out.iter().filter(|glyph| glyph.0 != 0).count();
            println!(
                "helper: drawn as a missing font ({letters} letters, {had}) after the file was {how} before its first use"
            );
            return;
        }
        let mut fonts = Fonts::only_from(&[&spoilt]);
        assert!(!glyphs(&mut fonts, &family, BEFORE).is_empty());
        let _ = drawn(&mut fonts, &family, BEFORE);
        let had = check_how_it_was_had(&file, copied);
        spoil(&file, &how);
        let after = glyphs(&mut fonts, &family, AFTER);
        let after_drawn = drawn(&mut fonts, &family, AFTER);
        let mut whole = Fonts::only_from(&[&folder.join("whole")]);
        assert!(after.len() >= AFTER.chars().filter(|c| !c.is_whitespace()).count());
        assert!(after.iter().all(|glyph| glyph.0 != 0), "a letter was laid out as the no-such-letter box");
        assert_eq!(after, glyphs(&mut whole, &family, AFTER), "laid out differently once the file changed");
        assert!(after_drawn == drawn(&mut whole, &family, AFTER), "drawn differently once the file changed");
        println!("helper: the same ({had}) after the file was {how}");
    }

    /// A font file that another program cuts short, writes over or takes away while text is
    /// drawn in it changes nothing: the text is laid out and drawn as it would have been,
    /// whether the font was read whole or is mapped from a private copy (the `copy-` ways, where
    /// even an ordinary font is copied). One spoilt before its first use is drawn as a missing
    /// font is. (With the published font library, which maps the font file itself, cutting the
    /// file short or writing over it kills the helper process with a bus error.)
    #[test]
    fn text_is_laid_out_and_drawn_the_same_after_its_font_file_changes() {
        let fonts = fonts_to_copy();
        let Some(font) = fonts.first() else {
            eprintln!("NOTHING LEARNT: no font to copy on this computer");
            return;
        };
        let other = fonts.get(1).unwrap_or(font);
        let program = std::env::current_exe().expect("this test program");
        let ways = ["cut", "zeroed", "replaced", "gone", "before-first-use-cut", "before-first-use-zeroed"];
        let copied = ways.map(|how| format!("copy-{how}"));
        for how in ways.iter().copied().chain(copied.iter().map(String::as_str)) {
            let folder = program.parent().expect("its folder").join(format!("font-test-{}-{how}", std::process::id()));
            for part in ["spoilt", "whole"] {
                std::fs::create_dir_all(folder.join(part)).expect("a folder for the copies");
                std::fs::copy(font, folder.join(part).join(font.file_name().expect("a name"))).expect("a copy");
            }
            let mut helper = std::process::Command::new(&program);
            helper
                .args(["fonts::tests::font_file_changes_helper", "--exact", "--nocapture", "--test-threads=1"])
                .env("SP_TEST_FONT_FOLDER", &folder)
                .env("SP_TEST_FONT_CHANGE", how)
                .env("SP_TEST_FONT_OTHER", other)
                .env_remove("SOFTPRESENTER_FONT_COPIES")
                .env_remove("SP_TEST_COPY_FROM");
            if how.starts_with("copy-") {
                helper.env("SOFTPRESENTER_FONT_COPIES", folder.join("copies")).env("SP_TEST_COPY_FROM", "0");
            }
            let ran = helper.output().expect("the helper ran");
            let _ = std::fs::remove_dir_all(&folder);
            let said = format!("{}\n{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
            assert!(
                ran.status.success() && said.contains("helper: "),
                "after the font file was {how}, the helper ended with {:?}:\n{said}",
                ran.status
            );
        }
    }

    /// Only a font file nothing else can change is mapped: on a Mac, one on the system volume,
    /// where it is; a file anybody may write to only from a private copy, which keeps no name.
    /// (No system file is written to here.)
    #[test]
    fn only_a_font_file_nothing_else_can_change_is_mapped() {
        let Some(font) = fonts_to_copy().into_iter().next() else { return };
        let folder = copy_into("mapped", &font);
        let file = the_file_in(&folder);
        let copies = folder.join("copies");
        std::fs::create_dir(&copies).expect("a folder for copies");
        let in_place = map_unchanging(&file, None);
        let copied = map_unchanging(&file, Some(&copies));
        let left = std::fs::read_dir(&copies).expect("the folder for copies").count();
        let whole = std::fs::read(&file).expect("the font");
        // A Mac's copy takes on a lock put on the file (in the Finder, or with chflags), and
        // could then never lose its name: a locked file is not copied at all.
        let chflags = |how: &str| std::process::Command::new("/usr/bin/chflags").arg(how).arg(&file).status();
        let locked = cfg!(target_os = "macos").then(|| {
            chflags("uchg").expect("locked");
            let mapped = map_unchanging(&file, Some(&copies)).is_some();
            chflags("nouchg").expect("unlocked");
            (mapped, std::fs::read_dir(&copies).expect("the folder for copies").count())
        });
        let _ = std::fs::remove_dir_all(&folder);
        assert!(in_place.is_none(), "a font file anybody may change was mapped where it is");
        assert_eq!(left, 0, "a copy was left with a name");
        match copied {
            Some((blob, from)) => {
                assert_eq!(from, MappedFrom::PrivateCopy);
                assert!(blob.data() == whole.as_slice(), "the copy's data is not the font's");
            }
            None if cfg!(target_os = "macos") => panic!("no private copy was mapped"),
            None => eprintln!("NOTHING LEARNT: no private copy is mapped on this computer"),
        }
        assert_eq!(locked.unwrap_or_default(), (false, 0), "a locked font file was copied, or its copy left");
        if cfg!(target_os = "macos") {
            for system in ["/System/Library/Fonts/Supplemental/Arial.ttf", "/System/Library/Fonts/Helvetica.ttc"] {
                let system = Path::new(system);
                if !system.is_file() {
                    continue;
                }
                let mapped = map_unchanging(system, None).map(|(_, from)| from);
                if root_is_a_sealed_snapshot() {
                    assert_eq!(mapped, Some(MappedFrom::SystemVolume), "{system:?}");
                } else {
                    eprintln!("NOTHING LEARNT: this Mac's system volume isn't a sealed snapshot ({mapped:?})");
                }
            }
        }
    }

    /// Whether `mount` says the system volume this Mac started from is sealed and read-only, as
    /// it is on macOS 11 and later unless its protection was turned off.
    fn root_is_a_sealed_snapshot() -> bool {
        let Ok(said) = std::process::Command::new("/sbin/mount").output() else { return false };
        String::from_utf8_lossy(&said.stdout)
            .lines()
            .any(|line| line.contains(" on / (") && line.contains("sealed") && line.contains("read-only"))
    }

    #[test]
    fn copies_of_font_files_are_made_in_the_caches_never_in_documents() {
        let vars = |set: &[(&str, &str)]| {
            let set: Vec<(String, PathBuf)> =
                set.iter().map(|(var, value)| ((*var).to_owned(), PathBuf::from(value))).collect();
            move |name: &str| set.iter().find(|(var, _)| var == name).map(|(_, value)| value.clone())
        };
        let home = ("HOME", "/home/someone");
        let data = ("SOFTPRESENTER_DATA", "/tests/data");
        let aid = ("SOFTPRESENTER_FONT_COPIES", "/tests/copies");
        let ends = |found: Option<PathBuf>, parts: &[&str]| {
            let found = found.expect("a folder");
            let tail: Vec<String> = found
                .components()
                .rev()
                .take(parts.len())
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let tail: Vec<&str> = tail.iter().rev().map(String::as_str).collect();
            assert_eq!(tail, parts, "{found:?}");
        };
        ends(copies_folder_on("macos", vars(&[home])), &["Library", "Caches", "SoftPresenter", "font copies"]);
        ends(copies_folder_on("linux", vars(&[home])), &["someone", ".cache", "SoftPresenter", "font copies"]);
        ends(
            copies_folder_on("linux", vars(&[home, ("XDG_CACHE_HOME", "/elsewhere/caches")])),
            &["elsewhere", "caches", "SoftPresenter", "font copies"],
        );
        // A caches folder named relative to nowhere in particular is not used.
        ends(
            copies_folder_on("linux", vars(&[home, ("XDG_CACHE_HOME", "caches")])),
            &["someone", ".cache", "SoftPresenter", "font copies"],
        );
        // A test copy keeps them in its own data folder; the testing aid wins over everything.
        ends(copies_folder_on("macos", vars(&[home, data])), &["data", "font copies"]);
        ends(copies_folder_on("macos", vars(&[home, data, aid])), &["tests", "copies"]);
        // None on Windows, where font files are read whole, and none without a home.
        assert_eq!(copies_folder_on("windows", vars(&[home, data])), None);
        assert_eq!(copies_folder_on("macos", vars(&[])), None);
    }

    /// The folder is made for this user alone, and copies left in it by a run that ended in
    /// the moment one had a name are cleared, but nothing else.
    #[cfg(unix)]
    #[test]
    fn the_folder_for_copies_is_private_and_left_copies_are_cleared() {
        use std::os::unix::fs::PermissionsExt;
        let program = std::env::current_exe().expect("this test program");
        let base = program.parent().expect("its folder").join(format!("font-test-{}-private", std::process::id()));
        let folder = base.join("caches").join("font copies");
        keep_private(&folder).expect("made");
        let mode = |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).expect("opened up");
        keep_private(&folder).expect("kept");
        assert_eq!(mode(&folder), 0o700);
        let left = folder.join(format!("1-2-3-Font.ttf{COPY_SUFFIX}"));
        std::fs::write(&left, b"left").expect("a left copy");
        std::fs::write(folder.join("notes.txt"), b"keep").expect("another file");
        std::fs::create_dir(folder.join(format!("folder{COPY_SUFFIX}"))).expect("a folder");
        std::os::unix::fs::symlink(folder.join("notes.txt"), folder.join(format!("link{COPY_SUFFIX}")))
            .expect("a link");
        clear_left_copies(&folder);
        let mut there: Vec<String> = std::fs::read_dir(&folder)
            .expect("the folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        there.sort();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(there, [format!("folder{COPY_SUFFIX}"), format!("link{COPY_SUFFIX}"), "notes.txt".to_owned()]);
    }

    /// On the screens' thread a font not read yet is refused, never read there: the loader
    /// thread reads it, says so, and the slide is then drawn as anywhere else, fitted at the
    /// size its own font needs rather than the one it came to without it.
    #[test]
    fn the_screens_thread_never_reads_a_font_file_and_draws_again_once_it_is_read() {
        let Some(font) = fonts_to_copy().into_iter().next() else { return };
        let folder = copy_into("screens", &font);
        let family = family_in(&folder);
        // Nine lines: shrunk to fit the box.
        let text = ["A line of plain words"; 9].join("\n");
        let screens = {
            let (folder, family, text) = (folder.clone(), family.clone(), text.clone());
            std::thread::spawn(move || {
                let (tx, rx) = channel();
                let tx = Mutex::new(tx);
                read_fonts_elsewhere(Arc::new(move || {
                    let _ = tx.lock().map(|tx| tx.send(()));
                }));
                let mut fonts = Fonts::only_from(&[&folder]);
                let first = drawn(&mut fonts, &family, &text);
                let fitted_then = fonts.fitted.len();
                rx.recv_timeout(Duration::from_secs(10)).expect("the loader said the font was read");
                fonts.catch_up();
                let forgotten = fonts.fitted.is_empty();
                (first, fitted_then, forgotten, drawn(&mut fonts, &family, &text))
            })
        };
        let (first, fitted_then, forgotten, second) = screens.join().expect("the screens' thread");
        let expected = drawn(&mut Fonts::only_from(&[&folder]), &family, &text);
        let _ = std::fs::remove_dir_all(&folder);
        assert!(first != expected, "the screens drew the font before anything read it");
        assert!(fitted_then > 0 && forgotten, "the size fitted without the font was kept");
        assert!(second == expected, "drawn differently on the screens once the font was there");
    }

    /// Run by the test below in a process of its own, where nothing has looked for the fonts.
    #[test]
    fn screens_first_helper() {
        let Some(family) = std::env::var_os("SP_TEST_SCREENS_FIRST") else { return };
        let family = family.to_string_lossy().into_owned();
        let text = "Words on the screens";
        let screens = {
            let family = family.clone();
            std::thread::spawn(move || {
                let (tx, rx) = channel();
                let tx = Mutex::new(tx);
                read_fonts_elsewhere(Arc::new(move || {
                    let _ = tx.lock().map(|tx| tx.send(()));
                }));
                let mut fonts = Fonts::new();
                let there_at_first =
                    FOUND.get().is_some() || fonts.found || fonts.family_names() != [DEFAULT_FONT_FAMILY];
                let empty_at_first = glyphs(&mut fonts, &family, text).is_empty() && !fonts.found;
                // Each time the loader says something is there, again: first the fonts are
                // found, then the family's file is read.
                let mut laid_out = Vec::new();
                for _ in 0..5 {
                    if rx.recv_timeout(Duration::from_secs(10)).is_err() {
                        break;
                    }
                    laid_out = glyphs(&mut fonts, &family, text);
                    if !laid_out.is_empty() {
                        break;
                    }
                }
                (there_at_first, empty_at_first, laid_out)
            })
        };
        let (there_at_first, empty_at_first, laid_out) = screens.join().expect("the screens' thread");
        assert!(!there_at_first, "the fonts were there before anything looked for them");
        assert!(empty_at_first, "the screens' thread looked for the fonts itself");
        assert!(!laid_out.is_empty(), "never laid out once the fonts were found");
        assert_eq!(laid_out, glyphs(&mut Fonts::new(), &family, text), "laid out differently on the screens");
        println!("helper: the fonts were found and read for the screens' thread");
    }

    /// The screens' thread never looks for the computer's fonts itself, even when it is the
    /// first to want them: the loader thread looks, then reads the font, and the screens draw
    /// again each time.
    #[test]
    fn the_screens_thread_never_looks_for_the_fonts_itself() {
        let Some(font) = fonts_to_copy().into_iter().next() else { return };
        let folder = copy_into("screens-first", &font);
        let family = family_in(&folder);
        let _ = std::fs::remove_dir_all(&folder);
        let program = std::env::current_exe().expect("this test program");
        let ran = std::process::Command::new(&program)
            .args(["fonts::tests::screens_first_helper", "--exact", "--nocapture", "--test-threads=1"])
            .env("SP_TEST_SCREENS_FIRST", &family)
            .output()
            .expect("the helper ran");
        let said = format!("{}\n{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(ran.status.success() && said.contains("helper: "), "the helper ended with {:?}:\n{said}", ran.status);
    }

    /// A font not read yet asks only for itself: the fonts the shaper falls back on meanwhile
    /// are refused too but not read, unless they turn out to be needed once it is there.
    #[test]
    fn a_font_not_read_yet_asks_for_itself_only_not_every_fallback_too() {
        let fonts = fonts_to_copy();
        let [first, second, ..] = fonts.as_slice() else {
            eprintln!("NOTHING LEARNT: no two fonts to copy on this computer");
            return;
        };
        let (first, second) = (copy_into("cascade-first", first), copy_into("cascade-second", second));
        let (first_family, second_family) = (family_in(&first), family_in(&second));
        let (first_file, second_file) = (the_file_in(&first), the_file_in(&second));
        let (asked_first, asked_second, refused, laid_out) = {
            let (first, second) = (first.clone(), second.clone());
            std::thread::spawn(move || {
                let (tx, rx) = channel();
                let tx = Mutex::new(tx);
                read_fonts_elsewhere(Arc::new(move || {
                    let _ = tx.lock().map(|tx| tx.send(()));
                }));
                let mut fonts = Fonts::only_from(&[&first, &second]);
                let collection = &mut fonts.font_cx.collection;
                let fallback = collection.family_id(&second_family).expect("the second family");
                collection.set_fallbacks(FallbackKey::new(Script::from_bytes(*b"Latn"), None), [fallback].into_iter());
                let before = REFUSED.get();
                assert!(glyphs(&mut fonts, &first_family, "Words").is_empty(), "drawn before it was read");
                let refused = REFUSED.get() - before;
                rx.recv_timeout(Duration::from_secs(10)).expect("the loader said the font was read");
                let laid_out = !glyphs(&mut fonts, &first_family, "Words").is_empty();
                (read_or_reading(&the_file_in(&first)), read_or_reading(&the_file_in(&second)), refused, laid_out)
            })
            .join()
            .expect("the screens' thread")
        };
        let _ = (std::fs::remove_dir_all(&first), std::fs::remove_dir_all(&second));
        assert!(refused >= 2, "the fallback wasn't even asked for, so this tested nothing ({refused})");
        assert!(asked_first && laid_out, "the font itself was never read ({first_file:?})");
        assert!(!asked_second, "the fallback was read though it wasn't needed ({second_file:?})");
    }

    /// Run by the measurement below, in a process of its own so that no font is read yet.
    #[test]
    fn first_drawing_helper() {
        let Some(text) = std::env::var_os("SP_TEST_FIRST_DRAWING") else { return };
        let text = text.to_string_lossy().into_owned();
        let screens = std::env::var_os("SP_TEST_FIRST_DRAWING_SCREENS").is_some();
        let family = "Helvetica Neue";
        // The fonts are found, and the family's own font read, before the clock starts.
        let _ = drawn(&mut Fonts::new(), family, "Words");
        let took = if screens {
            std::thread::spawn(move || {
                let (tx, rx) = channel();
                let tx = Mutex::new(tx);
                read_fonts_elsewhere(Arc::new(move || {
                    let _ = tx.lock().map(|tx| tx.send(()));
                }));
                let mut fonts = Fonts::new();
                let _ = drawn(&mut fonts, family, "Words");
                let start = std::time::Instant::now();
                let _ = drawn(&mut fonts, family, &text);
                let mut last = start.elapsed();
                // Each font the shaper goes on to is asked for in turn, and drawn again once
                // it is there.
                while rx.recv_timeout(Duration::from_millis(500)).is_ok() {
                    let _ = drawn(&mut fonts, family, &text);
                    last = start.elapsed();
                }
                last
            })
            .join()
            .expect("the screens' thread")
        } else {
            let start = std::time::Instant::now();
            let _ = drawn(&mut Fonts::new(), family, &text);
            start.elapsed()
        };
        let (mut read, mut mapped) = (0, 0);
        for (path, blob) in &files().read {
            let size = blob.as_ref().map_or(0, |blob| blob.len() as u64);
            if how(path).flatten().is_some() { mapped += size } else { read += size }
        }
        let (took, read, mapped) = (took.as_secs_f64() * 1000.0, read as f64 / 1e6, mapped as f64 / 1e6);
        println!("helper: {took:.2} ms; fonts read whole {read:.1} MB, mapped {mapped:.1} MB");
    }

    /// How long the first drawing of a slide with a letter the theme's font lacks takes, on the
    /// operator's thread and (through the loader thread) on the screens'. Prints; run by hand.
    #[test]
    #[ignore = "a measurement, run by hand with --nocapture"]
    fn how_long_the_first_drawing_of_a_letter_from_a_fallback_takes() {
        let program = std::env::current_exe().expect("this test program");
        for (what, text) in
            [("plain", "A line of plain words"), ("emoji", "Joy \u{1F600}"), ("cross", "\u{271D} Cross")]
        {
            for screens in [false, true] {
                let mut times = Vec::new();
                for _ in 0..5 {
                    let mut helper = std::process::Command::new(&program);
                    helper
                        .args(["fonts::tests::first_drawing_helper", "--exact", "--nocapture", "--test-threads=1"])
                        .env("SP_TEST_FIRST_DRAWING", text);
                    if screens {
                        helper.env("SP_TEST_FIRST_DRAWING_SCREENS", "1");
                    }
                    let ran = helper.output().expect("the helper ran");
                    let said = String::from_utf8_lossy(&ran.stdout).into_owned();
                    let line = said.lines().find_map(|line| line.split_once("helper: ")).map(|(_, rest)| rest);
                    times.push(line.unwrap_or("failed").to_owned());
                }
                let place = if screens { "screens'" } else { "operator's" };
                println!("{what} on the {place} thread: {}", times.join(" | "));
            }
        }
    }
}
