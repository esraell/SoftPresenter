//! Slides made from a presentation file read directly (a `.pptx`, see [`crate::pptx`]), or from
//! pictures: the pages of a PDF, a presentation file turned into a PDF by the program that made
//! it (see [`crate::convert`]), or a folder of pictures exported from one. Each page or picture
//! becomes a slide showing it across the whole slide, in a new presentation named after the
//! file or folder. Drawing a deck's pages takes a few seconds, so it is done on a thread of its
//! own: the operator's window and keys go on working meanwhile, even mid-service.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};

use crate::i18n::{t, tf, tn};
use serde::{Deserialize, Serialize};
use sp_model::{Group, Object, Presentation, Uuid};

/// A PDF, whose pages become slides.
pub const PDF_ENDING: &str = "pdf";
/// Files presentation programs save, turned into a PDF by a program on this Mac first.
pub const DECK_ENDINGS: [&str; 9] = ["pptx", "ppt", "pps", "ppsx", "pptm", "ppsm", "potx", "key", "odp"];
/// Those read directly into slides, which hold a presentation the same way: a show, one with
/// macros in it (which are never opened) and a template too.
const READ_ENDINGS: [&str; 5] = ["pptx", "ppsx", "pptm", "ppsm", "potx"];
/// The most slides, pages or pictures a deck makes slides of. What came in of one with more is
/// said ([`first_came_in`]).
const MOST_SLIDES: usize = 300;
/// The largest PDF read.
const LARGEST_PDF: u64 = 512 * 1024 * 1024;
/// The size each page is drawn at, at most: a full 1080p screen.
const PAGE_SIZE: (u32, u32) = (1920, 1080);

fn has_ending(path: &Path, endings: &[&str]) -> bool {
    path.extension().is_some_and(|ext| endings.iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// True for a PDF.
pub fn is_pdf(path: &Path) -> bool {
    has_ending(path, &[PDF_ENDING])
}

/// True for a file a presentation program saved ([`DECK_ENDINGS`]).
pub fn is_presentation_file(path: &Path) -> bool {
    has_ending(path, &DECK_ENDINGS)
}

/// The pictures directly inside a folder, in the order people number them (Slide2 before
/// Slide10), or `None` when there are none or the folder holds songs, which go in as songs.
pub fn pictures_in(folder: &Path) -> Option<Vec<PathBuf>> {
    crate::bringing::window_reads("a folder looked through for pictures");
    let mut pictures = Vec::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if hidden || !path.is_file() {
            continue;
        }
        if crate::load::is_importable(&path) || crate::load::is_song_file(&path) {
            return None;
        }
        if has_ending(&path, &crate::media::PICTURES) {
            pictures.push(path);
        }
    }
    pictures.sort_by(|a, b| natural_order(&a.to_string_lossy(), &b.to_string_lossy()));
    (!pictures.is_empty()).then_some(pictures)
}

/// A file or folder of an import, and whether slides are made of it (else songs are read from it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) path: PathBuf,
    pub(crate) slides: bool,
}

/// Which of an import's files slides are made of, when their names tell: `None` when one may be a
/// folder, which [`look_at`] looks into.
pub(crate) fn told_by_names(paths: &[PathBuf]) -> Option<Vec<Found>> {
    let told = |path: &PathBuf| {
        let slides = is_presentation_file(path) || is_pdf(path);
        (!crate::file_drop::may_be_a_folder(path)).then(|| Found { path: path.clone(), slides })
    };
    paths.iter().map(told).collect()
}

/// Which of an import's files and folders slides are made of: a folder of pictures too. It looks
/// through the folders: on a thread.
pub(crate) fn look_at(paths: Vec<PathBuf>) -> Vec<Found> {
    let look = |path: PathBuf| {
        let folder = crate::file_drop::may_be_a_folder(&path);
        let slides = is_presentation_file(&path) || is_pdf(&path) || (folder && pictures_in(&path).is_some());
        Found { path, slides }
    };
    paths.into_iter().map(look).collect()
}

/// Compares names the way people number things: runs of digits by their value, so "Slide2"
/// comes before "Slide10"; letters without regard to case.
pub fn natural_order(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        chars.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (number(&mut a), number(&mut b));
                let by_value = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if by_value != std::cmp::Ordering::Equal {
                    return by_value;
                }
            }
            (Some(x), Some(y)) => {
                let by_letter = x.to_lowercase().cmp(y.to_lowercase());
                if by_letter != std::cmp::Ordering::Equal {
                    return by_letter;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// A slide showing one picture across the whole slide.
fn picture_slide(file: String, name: String, width: u32, height: u32) -> sp_model::Slide {
    crate::images::whole_slide(Object::image(file, name, width, height))
}

/// A presentation of slides, named.
pub(crate) fn presentation(title: String, slides: Vec<sp_model::Slide>) -> Presentation {
    Presentation {
        id: Uuid::new_v4(),
        title,
        groups: vec![Group { id: Uuid::new_v4(), name: String::new(), color: sp_model::group_color(""), slides }],
        copyright: sp_model::Copyright::default(),
        theme: None,
        arrangements: Vec::new(),
        arrangement: None,
        loops: false,
        transition: None,
        catalog: None,
    }
}

/// How a presentation file comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportAs {
    /// Slides that can be edited, read from the file directly ([`READ_ENDINGS`] only).
    Slides,
    /// Pictures of the slides, drawn by a program on this Mac that opens the file: the exact look.
    Pictures,
}

impl ImportAs {
    pub fn from_name(name: &str) -> Option<ImportAs> {
        match name.trim().to_lowercase().as_str() {
            "slides" => Some(ImportAs::Slides),
            "pictures" => Some(ImportAs::Pictures),
            _ => None,
        }
    }
}

/// The kind of presentation file this is, grouped by format: `pptx`
/// (all of [`READ_ENDINGS`]), `ppt` (and `.pps`), `odp` or `key`.
pub fn kind_of(path: &Path) -> &'static str {
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        read if READ_ENDINGS.contains(&read) => "pptx",
        "ppt" | "pps" => "ppt",
        "odp" => "odp",
        _ => "key",
    }
}

/// True when this file can be read directly into slides ([`READ_ENDINGS`]). The others come
/// in as pictures only.
pub fn reads_as_slides(path: &Path) -> bool {
    kind_of(path) == "pptx"
}

/// What a deck is made from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A PDF, or a folder of pictures.
    File(PathBuf),
    /// Pictures chosen together, as slides in this order, under this title.
    Pictures { title: String, files: Vec<PathBuf> },
    /// A presentation file, brought in as slides or as pictures.
    Presentation { path: PathBuf, mode: ImportAs },
}

impl Source {
    /// What the deck is known by while it is being made.
    pub(crate) fn key(&self) -> PathBuf {
        match self {
            Source::File(path) | Source::Presentation { path, .. } => path.clone(),
            Source::Pictures { files, .. } => files.first().cloned().unwrap_or_default(),
        }
    }

    /// The name of the file or folder, for messages.
    pub fn name(&self) -> String {
        match self {
            Source::File(path) | Source::Presentation { path, .. } => {
                path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            }
            Source::Pictures { title, .. } => title.clone(),
        }
    }
}

/// Pictures chosen together, as one deck: in the order people number them, named after their
/// folder.
pub fn chosen_pictures(mut files: Vec<PathBuf>) -> Source {
    files.sort_by(|a, b| natural_order(&a.to_string_lossy(), &b.to_string_lossy()));
    ordered_pictures(files)
}

/// Pictures chosen together, keeping the order supplied by the chooser or drop.
pub fn ordered_pictures(files: Vec<PathBuf>) -> Source {
    let title = files
        .first()
        .and_then(|f| f.parent())
        .and_then(Path::file_name)
        .map_or_else(|| "Slides".to_owned(), |n| n.to_string_lossy().into_owned());
    Source::Pictures { title, files }
}

/// A deck laid out: its presentation, what to say about it, and the work still to do.
pub struct Laid {
    pub presentation: Presentation,
    /// What to tell the person when it is not the usual "Made N slides from X" (a presentation
    /// read as slides names the ones to check, and one with too many says how many came in).
    pub said: Option<String>,
    /// As [`Finished::to_check`].
    to_check: Option<PathBuf>,
    pending: Pending,
}

/// A deck made.
pub struct Finished {
    pub presentation: Presentation,
    pub said: Option<String>,
    /// The presentation file it was read from as slides, when some of them are to be checked and an
    /// app here can draw it: the notice then offers it as pictures too ([`crate::as_pictures`]).
    pub to_check: Option<PathBuf>,
    /// The slides whose pictures are yet to be drawn, with the number of the page each is (what
    /// their strips say until it is: "Page 3…").
    pub waiting: Vec<(Uuid, usize)>,
}

/// The pictures of a laid out deck that are yet to be made, each for a slide.
#[derive(Serialize, Deserialize)]
enum Pending {
    Nothing,
    Pdf { path: PathBuf, files: Vec<(Uuid, String)>, then_delete: Option<PathBuf> },
    Copies { files: Vec<(PathBuf, Uuid, String)> },
}

/// One slide's picture coming into being after its deck was laid out, or the end of that.
#[derive(Clone, Debug, PartialEq)]
pub enum Fill {
    /// This slide's picture is in its file now.
    Page { slide: Uuid, file: String },
    /// Every picture has been tried; these slides' pictures could not be made.
    Done { key: PathBuf, name: String, unfilled: Vec<Uuid> },
}

/// Lays out the presentation for a deck, on the calling thread, quickly: its slides are there
/// and each picture's file has its name, but a PDF's pages or a folder's pictures are made
/// afterwards by [`fill`]. A presentation file read directly is whole at once; that reading ends,
/// with nothing made, once `stop` is set.
pub fn lay_out(source: &Source, stop: &AtomicBool) -> Result<Laid, String> {
    let (title, pictures) = match source {
        Source::Pictures { title, files } => (title.clone(), files.clone()),
        Source::File(path) if path.is_dir() => {
            let title = path.file_name().map_or_else(|| "Slides".to_owned(), |n| n.to_string_lossy().into_owned());
            let pictures = pictures_in(path).ok_or_else(|| {
                tf("notices.deck.no_pictures", "{title} has no pictures in it.", &[("title", &title)])
            })?;
            (title, pictures)
        }
        Source::Presentation { path, mode: ImportAs::Slides } => return lay_out_pptx(path, stop),
        Source::Presentation { path, mode: ImportAs::Pictures } => return lay_out_by_program(path),
        Source::File(path) => {
            let title = path.file_stem().map_or_else(|| "Slides".to_owned(), |s| s.to_string_lossy().into_owned());
            return lay_out_pdf(path, title, None);
        }
    };
    let mut slides = Vec::new();
    let mut files = Vec::new();
    for picture in pictures.iter().take(MOST_SLIDES) {
        let (width, height) = crate::images::measure(picture)?;
        let ending =
            picture.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
        let file = format!("{}{ending}", Uuid::new_v4());
        let name = picture.file_stem().map_or_else(|| "Picture".to_owned(), |stem| stem.to_string_lossy().into_owned());
        let mut slide = picture_slide(file.clone(), name, width, height);
        if let sp_model::ObjectKind::Image { file_name, .. } = &mut slide.objects[0].kind {
            *file_name = crate::images::source_file_name(picture);
        }
        files.push((picture.clone(), slide.id, file));
        slides.push(slide);
    }
    let said = first_came_in(&title, Of::Pictures, slides.len(), pictures.len());
    Ok(Laid { presentation: presentation(title, slides), said, to_check: None, pending: Pending::Copies { files } })
}

/// Makes the pictures a laid out deck waits for, as many at once as the computer has cores,
/// and says as each is done, and at the end which could not be made.
pub fn fill(laid_pending: LaidPending, key: PathBuf, name: &str, each: &(dyn Fn(Fill) + Sync)) {
    let folder = crate::images::folder().filter(|folder| std::fs::create_dir_all(folder).is_ok());
    let unfilled = match (laid_pending.0, folder) {
        (Pending::Nothing, _) => Vec::new(),
        (Pending::Pdf { path, files, then_delete }, folder) => {
            let unfilled = match folder {
                Some(folder) => fill_pdf(&path, &files, &folder, each),
                None => files.iter().map(|(slide, _)| *slide).collect(),
            };
            if let Some(work) = then_delete {
                let _ = std::fs::remove_dir_all(work);
            }
            unfilled
        }
        (Pending::Copies { files }, folder) => match folder {
            Some(folder) => fill_copies(&files, &folder, each),
            None => files.iter().map(|(_, slide, _)| *slide).collect(),
        },
    };
    each(Fill::Done { key, name: name.to_owned(), unfilled });
}

/// What [`lay_out`] leaves for [`fill`].
pub struct LaidPending(Pending);

impl Laid {
    /// Splits the work still to do from the presentation and its note.
    pub fn split(self) -> (Finished, LaidPending) {
        let waiting = match &self.pending {
            Pending::Pdf { files, .. } => files.iter().enumerate().map(|(at, (slide, _))| (*slide, at + 1)).collect(),
            _ => Vec::new(),
        };
        let Laid { presentation, said, to_check, pending } = self;
        (Finished { presentation, said, to_check, waiting }, LaidPending(pending))
    }
}

/// A deck's pictures still to be made, written down before the deck is handed to the app, so
/// before it can be saved: if a quit comes before they are drawn (the slides then saved with
/// pictures that aren't there yet), the next start finishes them.
#[derive(Serialize, Deserialize)]
struct Job {
    key: PathBuf,
    name: String,
    pending: Pending,
}

/// Where the jobs are kept.
fn jobs_folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("Pictures to draw"))
}

/// Where presentation files are made into PDFs, each in a folder of its own.
fn converting_folder() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("Converting"))
}

/// What the names of this run's folders in there start with, before an id each.
static THIS_RUN: LazyLock<String> = LazyLock::new(|| format!("{}_", Uuid::new_v4()));

/// Deletes the folders in `converting` that an earlier run left when it was cut short, except
/// those a job in `jobs` still draws from. `this_run`: what this run's own start with. When a job
/// can't be read or understood, nothing is deleted. A link is never followed, and nothing else is touched.
fn clear_converting(converting: &Path, jobs: &Path, this_run: &str) {
    if !std::fs::symlink_metadata(converting).is_ok_and(|at| at.is_dir()) {
        return;
    }
    let Ok(needed) = still_drawn_from(jobs) else { return };
    for entry in std::fs::read_dir(converting).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().filter(|name| !name.starts_with(this_run));
        let ours = ours.is_some_and(|name| name.split('_').all(|id| Uuid::parse_str(id).is_ok()));
        // (An entry's own kind: a link to a folder is a link.)
        if ours && !needed.contains(&name) && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The names of the folders the jobs in `folder` still draw from.
fn still_drawn_from(folder: &Path) -> std::io::Result<HashSet<OsString>> {
    let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let mut needed = HashSet::new();
    let jobs = match std::fs::read_dir(folder) {
        Err(e) if gone(&e) => return Ok(needed),
        jobs => jobs?,
    };
    for job in jobs {
        let job = job?.path();
        if job.extension().is_none_or(|ending| ending != "json") {
            continue;
        }
        let written = match std::fs::read(&job) {
            // Finished meanwhile.
            Err(e) if gone(&e) => continue,
            written => written?,
        };
        // One not understood may need any of them.
        let job: Job = serde_json::from_slice(&written)?;
        if let Pending::Pdf { path, then_delete, .. } = job.pending {
            let folders = [then_delete.as_deref(), path.parent()];
            needed.extend(folders.into_iter().flatten().filter_map(Path::file_name).map(ToOwned::to_owned));
        }
    }
    Ok(needed)
}

/// Writes a job down in `folder` (all at once, so a half-written one is never read), and says
/// where. Nothing is written for a deck with no pictures to make.
fn write_job(folder: &Path, key: &Path, name: &str, pending: &Pending) -> Option<PathBuf> {
    if matches!(pending, Pending::Nothing) {
        return None;
    }
    std::fs::create_dir_all(folder).ok()?;
    let job = serde_json::json!({ "key": key, "name": name, "pending": pending });
    let (path, writing) =
        (folder.join(format!("{}.json", Uuid::new_v4())), folder.join(format!("{}.tmp", Uuid::new_v4())));
    std::fs::write(&writing, serde_json::to_vec(&job).ok()?).ok()?;
    std::fs::rename(&writing, &path).ok().map(|()| path)
}

/// Takes a job off the list once its pictures have been tried.
fn forget_job(path: Option<PathBuf>) {
    if let Some(path) = path {
        let _ = std::fs::remove_file(path);
    }
}

impl Job {
    /// The slides whose picture isn't in `images` yet, with the number of each (from 1).
    fn missing(&self, images: &Path) -> Vec<(Uuid, usize)> {
        let gone = |file: &str| !images.join(file).is_file();
        match &self.pending {
            Pending::Nothing => Vec::new(),
            Pending::Pdf { files, .. } => {
                files.iter().enumerate().filter(|(_, (_, file))| gone(file)).map(|(at, (s, _))| (*s, at + 1)).collect()
            }
            Pending::Copies { files } => files
                .iter()
                .enumerate()
                .filter(|(_, (_, _, file))| gone(file))
                .map(|(at, (_, s, _))| (*s, at + 1))
                .collect(),
        }
    }

    /// Whether what the pictures are made from is still there.
    fn source_is_there(&self) -> bool {
        match &self.pending {
            Pending::Nothing => false,
            Pending::Pdf { path, .. } => path.is_file(),
            Pending::Copies { files } => files.iter().any(|(from, _, _)| from.is_file()),
        }
    }

    /// Gives up on a job that can't be finished: the work folder it made goes.
    fn give_up(self) {
        if let Pending::Pdf { then_delete: Some(work), .. } = self.pending {
            let _ = std::fs::remove_dir_all(work);
        }
    }
}

/// The jobs an earlier run left in `folder`, each with its file, oldest first by name. A damaged
/// file is deleted; one that is whole but not understood is a newer version's, and waits for it.
fn left_jobs(folder: &Path) -> Vec<(PathBuf, Job)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|file| {
            let written = std::fs::read(&file).ok()?;
            match serde_json::from_slice::<Job>(&written) {
                Ok(job) => Some((file, job)),
                Err(_) => {
                    if serde_json::from_slice::<serde_json::Value>(&written).is_err() {
                        let _ = std::fs::remove_file(&file);
                    }
                    None
                }
            }
        })
        .collect()
}

/// How many threads draw at once.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 8)
}

/// Draws a PDF's pages into `folder`, one file each (a page whose file is there already, from an
/// earlier run, is left as it is), and returns the slides whose page could not be.
fn fill_pdf(path: &Path, files: &[(Uuid, String)], folder: &Path, each: &(dyn Fn(Fill) + Sync)) -> Vec<Uuid> {
    let made = Mutex::new(vec![false; files.len()]);
    let drawn = sp_video::pdf_draw(path, PAGE_SIZE.0, PAGE_SIZE.1, MOST_SLIDES, threads(), |number, frame| {
        let Some((slide, file)) = files.get(number - 1) else { return true };
        let there = folder.join(file).is_file();
        if there || save_png(&folder.join(file), &frame).is_ok() {
            if let Ok(mut made) = made.lock() {
                made[number - 1] = true;
            }
            each(Fill::Page { slide: *slide, file: file.clone() });
        }
        slow_down();
        true
    });
    let _ = drawn;
    let made = made.into_inner().unwrap_or_default();
    files.iter().zip(made).filter(|(_, made)| !made).map(|((slide, _), _)| *slide).collect()
}

/// Testing aid: SOFTPRESENTER_SLOW_PAGES=<milliseconds> makes each page take that long longer to
/// draw, so a quit part way through a deck can be tried by hand with a short PDF.
fn slow_down() {
    static SLOW: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let wait = SLOW.get_or_init(|| {
        crate::testing_aids::var("SOFTPRESENTER_SLOW_PAGES").and_then(|ms| ms.parse().ok()).unwrap_or(0)
    });
    if *wait > 0 {
        std::thread::sleep(std::time::Duration::from_millis(*wait));
    }
}

fn fill_copies(files: &[(PathBuf, Uuid, String)], folder: &Path, each: &(dyn Fn(Fill) + Sync)) -> Vec<Uuid> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads().min(files.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Relaxed);
                    let Some((from, slide, file)) = files.get(at) else { return };
                    let there = folder.join(file).is_file();
                    match if there { Ok(()) } else { crate::images::copy_into(from, folder, file) } {
                        Ok(()) => each(Fill::Page { slide: *slide, file: file.clone() }),
                        Err(_) => {
                            if let Ok(mut failed) = failed.lock() {
                                failed.push(*slide);
                            }
                        }
                    }
                    slow_down();
                }
            });
        }
    });
    failed.into_inner().unwrap_or_default()
}

/// Makes the presentation for a deck whole, on the calling thread (every picture is made before
/// it returns). Each page or picture is saved in the Images folder, so the deck keeps working
/// when the file is moved or deleted.
pub fn make(source: &Source) -> Result<Finished, String> {
    let (finished, pending) = lay_out(source, &AtomicBool::new(false))?.split();
    fill(pending, source.key(), &source.name(), &|_| {});
    Ok(finished)
}

/// A `.pptx` read directly into slides.
fn lay_out_pptx(path: &Path, stop: &AtomicBool) -> Result<Laid, String> {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let title = path.file_stem().map_or_else(|| "Slides".to_owned(), |s| s.to_string_lossy().into_owned());
    let unreadable = |e: std::io::Error| {
        tf(
            "notices.import.unreadable",
            "{name} could not be read ({error}).",
            &[("name", &name), ("error", &e.to_string())],
        )
    };
    let bytes = crate::whole_file::read_most(path, crate::pptx::LARGEST_FILE).map_err(|e| match e.kind() {
        std::io::ErrorKind::FileTooLarge => tf(
            "notices.pptx.too_large",
            "{name} is larger than any presentation, so it wasn't read.",
            &[("name", &name)],
        ),
        _ => unreadable(e),
    })?;
    let folder = crate::images::folder()
        .ok_or(t("notices.images.no_place", "Could not find where to keep pictures on this computer."))?;
    std::fs::create_dir_all(&folder).map_err(|e| {
        tf("notices.images.no_folder", "Could not make the Images folder: {error}", &[("error", &e.to_string())])
    })?;
    let read = read_pptx(&bytes, &name, &folder, &|| stop.load(Relaxed))?;
    let laid = laid_as_slides(path, title, read, crate::convert::draws);
    // (The pictures written for it go with the library's tidy, as nothing shows them. Videos are too large
    // to lie about so long.)
    if !crate::whole_file::may_come_in(&laid.presentation, false) {
        for object in laid.presentation.groups.iter().flat_map(|group| &group.slides).flat_map(|slide| &slide.objects) {
            if let sp_model::ObjectKind::Image { file, .. } = &object.kind
                && crate::media::is_video(Path::new(file))
            {
                let _ = std::fs::remove_file(folder.join(file));
            }
        }
        return Err(crate::whole_file::too_large_to_come_in(&name));
    }
    Ok(laid)
}

/// The deck laid out from what was read of the file at `path`. Not all of it having come in, it
/// can come in as pictures too, where an app here `draws` it; elsewhere what is said tells how to
/// have it as it looked.
fn laid_as_slides(path: &Path, title: String, read: crate::pptx::Read, draws: fn(&Path) -> bool) -> Laid {
    let mut slides = read.slides;
    mark_to_check(&mut slides, &read.check);
    let cut = first_came_in(&title, Of::Slides, slides.len(), read.all);
    let mut said = came_in_note(&title, slides.len(), cut, &read.check);
    let to_check = (!read.check.is_empty() && draws(path)).then(|| path.to_owned());
    if !read.check.is_empty() && to_check.is_none() {
        said = format!("{said} {}", crate::convert::looks_same_words(crate::convert::DRAWS_PDFS));
    }
    Laid { presentation: presentation(title, slides), said: Some(said), to_check, pending: Pending::Nothing }
}

/// Does some work that ends early once the flag it is given is set, and sets that as soon as `stop` says
/// so: a video that gives no picture can hold its check for half a minute. `None` when the work broke off.
fn heeding<T: Send>(stop: &dyn Fn() -> bool, work: impl FnOnce(&AtomicBool) -> T + Send) -> Option<T> {
    const ASKED_EVERY: std::time::Duration = std::time::Duration::from_millis(10);
    let stopped = AtomicBool::new(stop());
    std::thread::scope(|scope| {
        let working = scope.spawn(|| work(&stopped));
        while !working.is_finished() {
            if stop() {
                stopped.store(true, Relaxed);
            }
            std::thread::sleep(ASKED_EVERY);
        }
        working.join().ok()
    })
}

/// Reads a `.pptx` into slides, its pictures, and the videos this computer plays, kept in `folder`:
/// all of them, or none when it doesn't come in.
pub(crate) fn read_pptx(
    bytes: &[u8],
    name: &str,
    folder: &Path,
    stop: &dyn Fn() -> bool,
) -> Result<crate::pptx::Read, String> {
    let mut kept = Vec::new();
    let mut save = |bytes: &[u8], ending: &str, crop: Option<[f32; 4]>| {
        let (file, _, _) = keep_picture(folder, bytes, ending, crop)?;
        let path = folder.join(&file);
        let size = std::fs::metadata(&path).map_or(0, |about| about.len());
        kept.push(path);
        Ok((file, size))
    };
    let plays = |path: &Path| {
        let Some(found) = heeding(stop, |stop| sp_video::check::check(path, stop)) else { return false };
        found.picture.is_ok() && found.sound != sp_video::check::Sound::CantDecode
    };
    let videos = crate::pptx::Videos::new(bytes, folder, &plays, stop);
    crate::pptx::read_with_videos(bytes, name, MOST_SLIDES, &mut save, &videos, stop).inspect_err(|_| {
        videos.delete();
        for picture in &kept {
            let _ = std::fs::remove_file(picture);
        }
    })
}

/// Gives each slide named its reasons to be looked at, kept with it until it is marked as checked.
pub fn mark_to_check(slides: &mut [sp_model::Slide], check: &[(usize, Vec<String>)]) {
    for (number, reasons) in check {
        if let Some(slide) = number.checked_sub(1).and_then(|at| slides.get_mut(at)) {
            slide.check = Some(reasons.join("; "));
        }
    }
}

/// Slides by their numbers in a sentence, the first few of many: "2 and 5".
pub fn slides_named(numbers: &[usize]) -> String {
    listed(&numbers.iter().map(usize::to_string).collect::<Vec<_>>())
}

/// Names or numbers in a sentence, the first few of many: "one, two and three".
pub fn listed(all: &[String]) -> String {
    const NAMED: usize = 8;
    match all {
        [] => String::new(),
        [one] => one.clone(),
        _ if all.len() > NAMED => {
            let (named, more) = all.split_at(NAMED);
            let more = more.len().to_string();
            tf("notices.deck.which_more", "{list} and {more} more", &[("list", &named.join(", ")), ("more", &more)])
        }
        [list @ .., last] => {
            tf("notices.deck.which_and", "{list} and {last}", &[("list", &list.join(", ")), ("last", last)])
        }
    }
}

/// What the notice says when a presentation came in as slides: how many, and which of them to
/// check, with why: "“Sermon” came in as 24 slides. Check slides 3 and 7: a chart came in as
/// its picture; a table came in as its picture." Reasons are named once
/// however many slides have them; the slide's own tag says which it has.
/// `cut` is said in place of how many came in, when not all of them did ([`first_came_in`]).
pub fn came_in_note(title: &str, count: usize, cut: Option<String>, check: &[(usize, Vec<String>)]) -> String {
    let mut said = cut.unwrap_or_else(|| {
        tn(
            "notices.deck.came_in",
            count as u64,
            "{title} came in as {n} slide.",
            "{title} came in as {n} slides.",
            &[("title", &crate::i18n::quoted(title))],
        )
    });
    if check.is_empty() {
        return said;
    }
    let which = slides_named(&check.iter().map(|(number, _)| *number).collect::<Vec<_>>());
    let mut reasons: Vec<&str> = Vec::new();
    for reason in check.iter().flat_map(|(_, why)| why.iter()) {
        if !reasons.contains(&reason.as_str()) {
            reasons.push(reason);
        }
    }
    let reasons = reasons.join("; ");
    said.push(' ');
    said.push_str(&tn(
        "notices.deck.check",
        check.len() as u64,
        "Check slide {which}: {reasons}.",
        "Check slides {which}: {reasons}.",
        &[("which", &which), ("reasons", &reasons)],
    ));
    said
}

/// What the slides of a deck are in the file they come from, as its person knows it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Slides,
    Pages,
    Pictures,
}

/// What to say of a deck with more than [`MOST_SLIDES`]: how many came in, of how many, and how
/// the rest can. `None` when all of them did.
fn first_came_in(title: &str, of: Of, came: usize, all: usize) -> Option<String> {
    if came >= all {
        return None;
    }
    let (title, n, all) = (crate::i18n::quoted(title), crate::i18n::count(came as u64), crate::i18n::count(all as u64));
    let with = [("n", n.as_str()), ("all", all.as_str()), ("title", title.as_str())];
    Some(match of {
        Of::Slides => tf(
            "notices.deck.first_slides",
            "The first {n} of {all} slides of {title} came in. Split the file into smaller ones to bring in the rest.",
            &with,
        ),
        Of::Pages => tf(
            "notices.deck.first_pages",
            "The first {n} of {all} pages of {title} came in. Split the file into smaller ones to bring in the rest.",
            &with,
        ),
        Of::Pictures => tf(
            "notices.deck.first_pictures",
            "The first {n} of {all} pictures of {title} came in. Import the rest by themselves.",
            &with,
        ),
    })
}

/// The most pixels a picture taken from a presentation may have.
pub(crate) const MOST_PIXELS: u64 = 64 * 1024 * 1024;

/// The most dots a picture has along a side once the room it leaves clear in its box is part of it.
const MOST_ALONG: f64 = 4096.0;

/// And the fewest, so that the room of a picture a few dots wide is as wide as the file says.
const LEAST_ALONG: f64 = 64.0;

/// A picture with the room it leaves in its box: the size of all of it, and where the picture lies.
#[derive(Debug, PartialEq)]
pub(crate) struct WithRoom {
    all: [u32; 2],
    at: [u32; 2],
    size: [u32; 2],
}

impl WithRoom {
    pub(crate) fn dots(&self) -> usize {
        self.all[0] as usize * self.all[1] as usize
    }
}

/// The part of a picture this large that its `crop` leaves: from where, and how much of it.
pub(crate) fn part_of(width: u32, height: u32, crop: [f32; 4]) -> [u32; 4] {
    let [left, top, right, bottom] = crop.map(|side| side.max(0.0));
    let (x, y) = ((left * width as f32) as u32, (top * height as f32) as u32);
    let (x, y) = (x.min(width.saturating_sub(1)), y.min(height.saturating_sub(1)));
    let w = (((1.0 - left - right) * width as f32) as u32).max(1).min(width - x);
    let h = (((1.0 - top - bottom) * height as f32) as u32).max(1).min(height - y);
    [x, y, w, h]
}

/// How a picture this large lies in the clear room its `crop` leaves (the sides below 0). `None` when it
/// leaves none. (It is stretched over its box later, so a side is made shorter or longer by itself.)
pub(crate) fn with_room(width: u32, height: u32, crop: [f32; 4]) -> Option<WithRoom> {
    if crop.iter().all(|side| *side >= 0.0) {
        return None;
    }
    let [_, _, w, h] = part_of(width, height, crop);
    let along = |dots: u32, shown: u32, before: f32, after: f32| {
        let [first, last] = [before, after].map(|side| f64::from(-side).max(0.0) * f64::from(dots));
        let shown = f64::from(shown);
        let all = first + shown + last;
        let times = if all < LEAST_ALONG { (LEAST_ALONG / all).ceil() } else { (MOST_ALONG / all).min(1.0) };
        let [first, shown, last] = [first, shown, last].map(|part| (part * times).round() as u32);
        let shown = shown.max(1);
        [first + shown + last, first, shown]
    };
    let (x, y) = (along(width, w, crop[0], crop[2]), along(height, h, crop[1], crop[3]));
    Some(WithRoom { all: [x[0], y[0]], at: [x[1], y[1]], size: [x[2], y[2]] })
}

/// A `part` of a picture laid in clear room. Made smaller, each dot is the mean of those it stands for.
fn laid_in_room(picture: &image::RgbaImage, part: [u32; 4], room: &WithRoom) -> image::RgbaImage {
    // (Which of the picture's dots one of ours stands for, along a side.)
    let stands_for = |at: u32, from: u32, dots: u32, ours: u32| {
        let edge = |at: u32| (u64::from(at) * u64::from(dots) / u64::from(ours)) as u32;
        from + edge(at)..from + edge(at + 1).max(edge(at) + 1)
    };
    let mut all = image::RgbaImage::new(room.all[0], room.all[1]);
    let mut above = None;
    for down in 0..room.size[1] {
        let rows = stands_for(down, part[1], part[3], room.size[1]);
        // (One that stands for the same as the one before it is that one again, so none is summed twice.)
        if above.replace(rows.clone()) == Some(rows.clone()) {
            for x in room.at[0]..room.at[0] + room.size[0] {
                let dot = *all.get_pixel(x, room.at[1] + down - 1);
                all.put_pixel(x, room.at[1] + down, dot);
            }
            continue;
        }
        let mut beside = None;
        for across in 0..room.size[0] {
            let columns = stands_for(across, part[0], part[2], room.size[0]);
            let again = beside.replace(columns.clone()) == Some(columns.clone());
            let dot = if again {
                *all.get_pixel(room.at[0] + across - 1, room.at[1] + down)
            } else if rows.len() == 1 && columns.len() == 1 {
                *picture.get_pixel(columns.start, rows.start)
            } else {
                let (mut colour, mut solid) = ([0_u64; 3], 0_u64);
                for (x, y) in rows.clone().flat_map(|y| columns.clone().map(move |x| (x, y))) {
                    let [red, green, blue, alpha] = picture.get_pixel(x, y).0.map(u64::from);
                    for (sum, own) in colour.iter_mut().zip([red, green, blue]) {
                        *sum += own * alpha;
                    }
                    solid += alpha;
                }
                let [red, green, blue] = colour.map(|sum| (sum / solid.max(1)) as u8);
                image::Rgba([red, green, blue, (solid / (rows.len() * columns.len()) as u64) as u8])
            };
            all.put_pixel(room.at[0] + across, room.at[1] + down, dot);
        }
    }
    all
}

/// Keeps a picture from a presentation file in the Images folder, optionally cropped to the
/// part the slide shows, with the room it leaves clear beside it (a side below 0), and says its
/// name and size. A picture with too many pixels, or in a form the app doesn't read, is refused.
fn keep_picture(
    folder: &Path,
    bytes: &[u8],
    ending: &str,
    crop: Option<[f32; 4]>,
) -> Result<(String, u32, u32), String> {
    let ending = match ending {
        "jpeg" => "jpg",
        "png" | "jpg" | "gif" | "bmp" | "webp" => ending,
        _ => return Err("not a picture format the app reads".to_owned()),
    };
    use crate::picture_reading::{Bounds, Refused, pixels, stored_size};
    let bounds = Bounds { pixels: MOST_PIXELS, ..Bounds::default() };
    let why = |refused| {
        match refused {
            Refused::TooLarge { .. } => "too many pixels",
            Refused::NoMemory { .. } => "too little memory free on this computer",
            _ => "it can't be read",
        }
        .to_owned()
    };
    let (width, height) = stored_size(std::io::Cursor::new(bytes), &bounds).map_err(why)?;
    let id = Uuid::new_v4();
    let Some(crop) = crop else {
        let file = format!("{id}.{ending}");
        std::fs::write(folder.join(&file), bytes).map_err(|e| e.to_string())?;
        return Ok((file, width, height));
    };
    let picture = pixels(std::io::Cursor::new(bytes), 0, crate::pptx::way_of(Some(crop)), &bounds).map_err(why)?;
    // (One turned as its camera held it has its sides the other way round.)
    let (width, height) = (picture.width(), picture.height());
    let part = part_of(width, height, crop);
    let cropped = match with_room(width, height, crop) {
        Some(room) => laid_in_room(&picture.into_rgba8(), part, &room).into(),
        None => picture.crop_imm(part[0], part[1], part[2], part[3]),
    };
    let file = format!("{id}.png");
    cropped.save(folder.join(&file)).map_err(|e| e.to_string())?;
    Ok((file, cropped.width(), cropped.height()))
}

/// A presentation file's slides as pictures, through a PDF made by the program that opens it
/// (without showing it). The PDF is deleted once its pages are drawn; the slides' pictures stay
/// in the Images folder.
fn lay_out_by_program(path: &Path) -> Result<Laid, String> {
    let title = path.file_stem().map_or_else(|| "Slides".to_owned(), |s| s.to_string_lossy().into_owned());
    if let Some(files) = crate::convert::pretend_drawn().and_then(|folder| pictures_in(&folder)) {
        return lay_out(&Source::Pictures { title, files }, &AtomicBool::new(false));
    }
    let work = converting_folder()
        .ok_or(t("notices.deck.no_work_place", "Could not find where to work on this computer."))?
        .join(format!("{}{}", *THIS_RUN, Uuid::new_v4()));
    match crate::convert::to_pdf(path, &work) {
        Ok((pdf, _)) => lay_out_pdf(&pdf, title, Some(work.clone())).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&work);
        }),
        Err(problem) => {
            let _ = std::fs::remove_dir_all(&work);
            Err(problem)
        }
    }
}

/// A PDF's pages as slides, in a presentation with this title; their pictures are drawn by
/// [`fill`]. `then_delete` is a folder removed once they are.
fn lay_out_pdf(path: &Path, title: String, then_delete: Option<PathBuf>) -> Result<Laid, String> {
    if !crate::convert::DRAWS_PDFS {
        return Err(tf(
            "notices.convert.no_pdf_here",
            "{name} can\u{2019}t come in: this computer can\u{2019}t make slides of a PDF. Save its pages as pictures where it was made and import those.",
            &[("name", &crate::i18n::quoted(&title))],
        ));
    }
    let size = std::fs::metadata(path)
        .map_err(|e| {
            tf(
                "notices.import.unreadable",
                "{name} could not be read ({error}).",
                &[("name", &title), ("error", &e.to_string())],
            )
        })
        .map(|m| m.len())?;
    if size > LARGEST_PDF {
        return Err(tf("notices.deck.pdf_too_large", "{title} is too large to make slides of.", &[("title", &title)]));
    }
    let (sizes, all) = sp_video::pdf_sizes(path, PAGE_SIZE.0, PAGE_SIZE.1, MOST_SLIDES)?;
    let mut slides = Vec::new();
    let mut files = Vec::new();
    for (at, (width, height)) in sizes.iter().enumerate() {
        let file = format!("{}.png", Uuid::new_v4());
        let slide = picture_slide(file.clone(), format!("{title} {}", at + 1), *width, *height);
        files.push((slide.id, file));
        slides.push(slide);
    }
    // A PDF made from a presentation file on the way (`then_delete`) has that file's slides.
    let of = if then_delete.is_some() { Of::Slides } else { Of::Pages };
    let said = first_came_in(&title, of, slides.len(), all);
    Ok(Laid {
        presentation: presentation(title, slides),
        said,
        to_check: None,
        pending: Pending::Pdf { path: path.to_owned(), files, then_delete },
    })
}

/// Saves a drawn page as a PNG, without its alpha (a page is opaque), compressed quickly.
fn save_png(path: &Path, frame: &sp_video::Frame) -> Result<(), String> {
    use image::ImageEncoder;
    let rgb: Vec<u8> = frame.rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
    // Written under another name and then renamed, so a quit part way never leaves a picture
    // that is there but cut short.
    let writing = path.with_extension("tmp");
    let file = std::fs::File::create(&writing).map_err(|e| e.to_string())?;
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        std::io::BufWriter::new(file),
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    );
    encoder
        .write_image(&rgb, frame.width, frame.height, image::ExtendedColorType::Rgb8)
        .and_then(|()| std::fs::rename(&writing, path).map_err(image::ImageError::IoError))
        .map_err(|e| e.to_string())
}

/// What one deck being made came to.
pub type Made = (PathBuf, Result<Finished, String>);

/// Hands a deck being made over to the window once, as it is laid out or comes to nothing; a
/// thread that ends without handing it over (a fault in the making panics part way) hands over
/// that failure, naming the file, as it goes. An import waits for every deck in it, so a deck
/// never handed over would hold that import, and say nothing, until the app was quit.
struct HandOver {
    tx: Sender<Made>,
    path: PathBuf,
    name: String,
    wake: Arc<dyn Fn() + Send + Sync>,
    handed: bool,
}

impl HandOver {
    fn send(&mut self, made: Result<Finished, String>) {
        self.handed = true;
        let _ = self.tx.send((self.path.clone(), made));
        (self.wake)();
    }
}

impl Drop for HandOver {
    fn drop(&mut self) {
        if !self.handed {
            let failed = crate::file_import::went_wrong(&self.name);
            self.send(Err(failed));
        }
    }
}

/// Decks being made on threads of their own: each is laid out and handed over at once, and its
/// pictures then fill in, a slide at a time, as they are drawn.
pub struct Decks {
    tx: Sender<Made>,
    rx: Receiver<Made>,
    fills_tx: Sender<Fill>,
    fills_rx: Receiver<Fill>,
    busy: Vec<PathBuf>,
    /// Those of them not laid out yet.
    laying_out: Vec<PathBuf>,
    /// Tells the presentation files being read to stop ([`Decks::stop_reading`]).
    stop: Arc<AtomicBool>,
}

impl Default for Decks {
    fn default() -> Self {
        let (tx, rx) = channel();
        let (fills_tx, fills_rx) = channel();
        Decks { tx, rx, fills_tx, fills_rx, busy: Vec::new(), laying_out: Vec::new(), stop: Arc::default() }
    }
}

impl Decks {
    /// True while a deck for `path` is already being laid out or drawn.
    pub fn is_busy(&self, path: &Path) -> bool {
        self.busy.iter().any(|busy| busy.as_path() == path)
    }

    /// True until a deck for `path` is laid out, or came to nothing ([`Decks::finished`] gave it).
    pub fn is_laying_out(&self, path: &Path) -> bool {
        self.laying_out.iter().any(|laying| laying.as_path() == path)
    }

    /// Starts making a deck, drawn with `theme` (`None`: the main theme); `wake` is called when
    /// it is laid out and as each of its pictures is made, to redraw the window. A deck already
    /// being made isn't started twice.
    pub fn start(&mut self, source: Source, theme: Option<Uuid>, wake: impl Fn() + Send + Sync + 'static) {
        let path = source.key();
        self.start_as(path, source, theme, wake);
    }

    /// Starts a deck under its import batch's key, even if another import chose the same source.
    pub fn start_as(
        &mut self,
        path: PathBuf,
        source: Source,
        theme: Option<Uuid>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> bool {
        if self.busy.contains(&path) {
            return false;
        }
        self.busy.push(path.clone());
        let (tx, fills, stop) = (self.tx.clone(), Mutex::new(self.fills_tx.clone()), Arc::clone(&self.stop));
        let work = {
            let path = path.clone();
            move || {
                let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
                let mut hand_over =
                    HandOver { tx, path: path.clone(), name: source.name(), wake: wake.clone(), handed: false };
                crate::file_import::pretend_import_panic(&source.name());
                match lay_out(&source, &stop) {
                    Ok(laid) => {
                        let (mut finished, pending) = laid.split();
                        finished.presentation.theme = theme;
                        // Written down before the deck is handed over, so before it can be saved.
                        let job =
                            jobs_folder().and_then(|folder| write_job(&folder, &path, &source.name(), &pending.0));
                        hand_over.send(Ok(finished));
                        fill(pending, path.clone(), &source.name(), &|made| {
                            if let Ok(fills) = fills.lock() {
                                let _ = fills.send(made);
                            }
                            wake();
                        });
                        forget_job(job);
                    }
                    Err(problem) => hand_over.send(Err(problem)),
                }
            }
        };
        let started = std::thread::Builder::new().name("making slides".to_owned()).spawn(work).is_ok();
        if started {
            self.laying_out.push(path);
        } else {
            self.busy.retain(|busy| *busy != path);
        }
        started
    }

    /// The app quits: the presentation files still being read end there, and nothing comes of them.
    /// (Pictures still being drawn for a deck that is there already go on; see [`Decks::resume`].)
    pub fn stop_reading(&mut self) {
        std::mem::take(&mut self.stop).store(true, Relaxed);
    }

    /// Takes up the decks an earlier run left with pictures still to be drawn (it was quit before
    /// they were): each is finished on a thread of its own, drawing only the pictures that
    /// aren't there. Returns the slides now waiting for a page, with its number.
    pub fn resume(&mut self, wake: impl Fn() + Send + Sync + 'static) -> Vec<(Uuid, usize)> {
        let (Some(jobs), Some(images)) = (jobs_folder(), crate::images::folder()) else { return Vec::new() };
        let wake = Arc::new(wake);
        let mut waiting = Vec::new();
        for (file, job) in left_jobs(&jobs) {
            let missing = job.missing(&images);
            if missing.is_empty() || !job.source_is_there() || self.busy.contains(&job.key) {
                // Nothing left to draw, or nothing to draw it from.
                forget_job(Some(file));
                job.give_up();
                continue;
            }
            if matches!(job.pending, Pending::Pdf { .. }) {
                waiting.extend(missing);
            }
            self.busy.push(job.key.clone());
            let (fills, wake) = (Mutex::new(self.fills_tx.clone()), wake.clone());
            let work = move || {
                let Job { key, name, pending } = job;
                fill(LaidPending(pending), key, &name, &|made| {
                    if let Ok(fills) = fills.lock() {
                        let _ = fills.send(made);
                    }
                    wake();
                });
                forget_job(Some(file));
            };
            let _ = std::thread::Builder::new().name("making slides".to_owned()).spawn(work);
        }
        if let Some(converting) = converting_folder() {
            let clear = move || clear_converting(&converting, &jobs, &THIS_RUN);
            let _ = std::thread::Builder::new().name("clearing up".to_owned()).spawn(clear);
        }
        waiting
    }

    /// The decks laid out since the last look.
    pub fn finished(&mut self) -> Vec<Made> {
        let done: Vec<Made> = self.rx.try_iter().collect();
        for (path, made) in &done {
            self.laying_out.retain(|laying| laying != path);
            // A deck that came to nothing is over; one laid out is still filling in, and is
            // over when its fill says so.
            if made.is_err() {
                self.busy.retain(|busy| busy != path);
            }
        }
        done
    }

    /// The pictures made since the last look, and the decks that are now complete.
    pub fn filled(&mut self) -> Vec<Fill> {
        let fills: Vec<Fill> = self.fills_rx.try_iter().collect();
        for fill in &fills {
            if let Fill::Done { key, .. } = fill {
                self.busy.retain(|busy| busy != key);
            }
        }
        fills
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::ObjectKind;

    /// Stop is heard in the middle of work that only looks at a flag.
    #[test]
    fn work_that_heeds_a_flag_is_stopped_while_it_goes_on() {
        let asked = std::cell::Cell::new(0);
        let stop = || asked.replace(asked.get() + 1) >= 3;
        let ended = heeding(&stop, |stopped| {
            let began = std::time::Instant::now();
            while !stopped.load(Relaxed) && began.elapsed().as_secs() < 10 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            stopped.load(Relaxed)
        });
        assert_eq!(ended, Some(true));
        assert_eq!(heeding(&|| false, |_| 7), Some(7));
    }

    /// A deck is being laid out until it is handed over, also when nothing came of it.
    #[test]
    fn a_deck_is_being_laid_out_until_it_is_taken() {
        let (mut decks, gone) = (Decks::default(), PathBuf::from("/nowhere/Gone.pptx"));
        let source = Source::Presentation { path: gone, mode: ImportAs::Slides };
        let keys = ["one", "two"].map(PathBuf::from);
        assert!(!decks.is_laying_out(&keys[0]));
        for key in &keys {
            assert!(decks.start_as(key.clone(), source.clone(), None, || {}));
            assert!(decks.is_laying_out(key));
        }
        let mut came = Vec::new();
        while came.len() < 2 {
            let taken = decks.finished();
            for (key, made) in &taken {
                assert!(made.is_err() && !decks.is_laying_out(key), "{}", key.display());
            }
            came.extend(taken);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!keys.iter().any(|key| decks.is_laying_out(key)));
    }

    /// Slides to check bring their file along, for the notice's key; slides that all came in whole
    /// don't, nor does anything that is pictures already.
    #[test]
    fn only_slides_to_check_offer_their_file_as_pictures() {
        let file = Path::new("/x/Sermon.pptx");
        let read = |check| crate::pptx::Read {
            slides: vec![picture_slide("a.png".to_owned(), "a".to_owned(), 16, 9)],
            all: 1,
            check,
        };
        let laid_where = |check, draws| laid_as_slides(file, "Sermon".to_owned(), read(check), draws).split().0;
        let laid = |check| laid_where(check, |_: &Path| true);
        // With no app to draw it there is no key: what is said says how to have it as it looked.
        let nothing_draws = laid_where(vec![(1, vec!["a chart couldn't come in".to_owned()])], |_: &Path| false);
        assert_eq!(nothing_draws.to_check, None);
        let how = crate::convert::looks_same_words(crate::convert::DRAWS_PDFS);
        assert!(nothing_draws.said.is_some_and(|said| said.ends_with(how)));
        assert!(laid(Vec::new()).said.is_some_and(|said| !said.contains(how)));
        let finished = laid(vec![(1, vec!["a chart couldn't come in".to_owned()])]);
        assert_eq!(finished.to_check.as_deref(), Some(file));
        assert!(finished.presentation.slides().all(|(_, slide)| slide.check.is_some()));
        assert_eq!(laid(Vec::new()).to_check, None);
    }

    #[test]
    fn names_are_put_in_the_order_people_number_them() {
        let mut names = vec!["Slide10.png", "slide2.png", "Slide1.png", "Slide02b.png", "Intro.png"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["Intro.png", "Slide1.png", "slide2.png", "Slide02b.png", "Slide10.png"]);
    }

    #[test]
    fn presentation_files_and_pdfs_are_told_apart() {
        assert!(is_presentation_file(Path::new("Sermon.PPTX")) && is_presentation_file(Path::new("Talk.key")));
        assert!(!is_presentation_file(Path::new("Sermon.pdf")) && is_pdf(Path::new("Sermon.PDF")));
    }

    #[test]
    fn a_folder_of_pictures_is_a_deck_but_one_with_songs_is_not() {
        let folder = crate::test_folder::folder().join(format!("softpresenter-deck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["Slide10.png", "Slide2.png", ".hidden.png", "notes.md"] {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        let found = pictures_in(&folder).unwrap();
        let names: Vec<_> = found.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Slide2.png", "Slide10.png"]);
        std::fs::write(folder.join("song.txt"), b"words").unwrap();
        assert!(pictures_in(&folder).is_none(), "a folder with songs in it goes in as songs");
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn temp(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("softpresenter-deck-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn png(width: u32, height: u32, depth: png::BitDepth, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        encoder.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    fn rgb_png(width: u32, height: u32) -> Vec<u8> {
        png(width, height, png::BitDepth::Eight, png::ColorType::Rgb, &vec![120; (width * height * 3) as usize])
    }

    /// A PDF with a page of each size (in points), each with a rectangle on it.
    #[cfg(target_os = "macos")]
    fn pdf_of(sizes: &[(u32, u32)]) -> Vec<u8> {
        let mut objects: Vec<Vec<u8>> = vec![Vec::new()];
        let mut kids = Vec::new();
        for (at, (w, h)) in sizes.iter().enumerate() {
            let drawing = format!("0.2 0.4 0.8 rg 10 10 {} {} re f", w / 2, h / 2);
            objects.push(format!("<< /Length {} >>\nstream\n{drawing}\nendstream", drawing.len()).into_bytes());
            let content = objects.len();
            objects.push(
                format!("<< /Type /Page /Parent 1 0 R /MediaBox [0 0 {w} {h}] /Contents {content} 0 R >>").into_bytes(),
            );
            kids.push(format!("{} 0 R", objects.len()));
            let _ = at;
        }
        objects[0] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), sizes.len()).into_bytes();
        objects.push(b"<< /Type /Catalog /Pages 1 0 R >>".to_vec());
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (n, body) in objects.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n", n + 1).bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for place in at {
            out.extend(format!("{place:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root {} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1,
                objects.len()
            )
            .bytes(),
        );
        out
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_pdf_is_laid_out_at_once_and_every_page_is_drawn_in_its_place() {
        let folder = temp("pdf");
        // Twelve pages, alternately wide, tall and square, so a page in the wrong place shows.
        let sizes: Vec<(u32, u32)> = (0..12).map(|n| [(960, 540), (540, 960), (600, 600)][n % 3]).collect();
        let pdf = folder.join("Twelve.pdf");
        std::fs::write(&pdf, pdf_of(&sizes)).unwrap();
        let laid = lay_out_pdf(&pdf, "Twelve".to_owned(), None).unwrap();
        let slides: Vec<_> = laid.presentation.slides().map(|(_, slide)| slide.clone()).collect();
        assert_eq!(slides.len(), 12, "the whole deck is there before any page is drawn");
        assert!(!folder.join("Images").exists());
        let Pending::Pdf { path, files, .. } = &laid.pending else { panic!("a PDF waits for its pages") };
        let images = folder.join("Images");
        std::fs::create_dir_all(&images).unwrap();
        let told = Mutex::new(Vec::new());
        let unfilled = fill_pdf(path, files, &images, &|fill| told.lock().unwrap().push(fill));
        assert!(unfilled.is_empty());
        let told = told.into_inner().unwrap();
        assert_eq!(told.len(), 12);
        for (at, slide) in slides.iter().enumerate() {
            let ObjectKind::Image { file, .. } = &slide.objects[0].kind else { panic!("a picture slide") };
            let (w, h) = image::image_dimensions(images.join(file)).unwrap();
            // Fitted into 1920 x 1080 as the page's own shape says.
            let scale = (1920.0 / f64::from(sizes[at].0)).min(1080.0 / f64::from(sizes[at].1));
            assert_eq!(
                (w, h),
                ((f64::from(sizes[at].0) * scale).round() as u32, (f64::from(sizes[at].1) * scale).round() as u32),
                "page {} is in slide {}",
                at + 1,
                at + 1
            );
            assert!(told.contains(&Fill::Page { slide: slide.id, file: file.clone() }));
            assert_eq!(slide.objects[0].name, format!("Twelve {}", at + 1));
        }
        assert!(w_and_h_match(&laid.presentation, &images));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The size each slide's picture says it has is the picture's.
    #[cfg(target_os = "macos")]
    fn w_and_h_match(deck: &Presentation, images: &Path) -> bool {
        deck.slides().all(|(_, slide)| {
            let ObjectKind::Image { file, .. } = &slide.objects[0].kind else { return false };
            image::image_dimensions(images.join(file)).is_ok()
        })
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn pictures_still_to_be_drawn_when_the_app_is_quit_are_drawn_at_the_next_start() {
        let folder = temp("quit");
        let (jobs, images) = (folder.join("Pictures to draw"), folder.join("Images"));
        std::fs::create_dir_all(&images).unwrap();
        let sizes: Vec<(u32, u32)> = vec![(960, 540); 6];
        let pdf = folder.join("Six.pdf");
        std::fs::write(&pdf, pdf_of(&sizes)).unwrap();
        let (finished, pending) = lay_out_pdf(&pdf, "Six".to_owned(), None).unwrap().split();
        let numbers: Vec<usize> = finished.waiting.iter().map(|(_, n)| *n).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6], "every slide waits for its page");
        // Written down before the deck is handed to the app, which may save it a second later.
        assert!(write_job(&jobs, &pdf, "Six", &Pending::Nothing).is_none(), "nothing to draw, nothing kept");
        let job = write_job(&jobs, &pdf, "Six", &pending.0).expect("the job is kept");
        // The app is quit with three pages drawn.
        let Pending::Pdf { files, .. } = &pending.0 else { panic!("a PDF") };
        assert!(fill_pdf(&pdf, &files[..3], &images, &|_| {}).is_empty());
        let drawn_first: Vec<Vec<u8>> =
            files[..3].iter().map(|(_, file)| std::fs::read(images.join(file)).unwrap()).collect();
        let slides: Vec<_> = finished.presentation.slides().map(|(_, slide)| slide.clone()).collect();
        // The next start finds the job, sees which pictures are missing, and draws those.
        let mut found = left_jobs(&jobs);
        assert_eq!(found.len(), 1);
        let (file, left) = found.remove(0);
        assert_eq!(file, job);
        let missing: Vec<usize> = left.missing(&images).iter().map(|(_, n)| *n).collect();
        assert_eq!(missing, [4, 5, 6]);
        assert!(left.source_is_there());
        let Pending::Pdf { path, files, .. } = &left.pending else { panic!("a PDF") };
        assert!(fill_pdf(path, files, &images, &|_| {}).is_empty());
        for (at, slide) in slides.iter().enumerate() {
            let ObjectKind::Image { file, .. } = &slide.objects[0].kind else { panic!("a picture slide") };
            image::image_dimensions(images.join(file)).expect("a whole picture is there");
            if at < 3 {
                assert_eq!(std::fs::read(images.join(file)).unwrap(), drawn_first[at], "drawn pictures are kept");
            }
        }
        assert!(left.missing(&images).is_empty());
        let leftovers: Vec<_> = std::fs::read_dir(&images)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
            .collect();
        assert!(leftovers.is_empty(), "a picture is renamed into place only when whole");
        forget_job(Some(job));
        assert!(left_jobs(&jobs).is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_job_that_cant_be_finished_or_read_is_dropped() {
        let folder = temp("jobs");
        let jobs = folder.join("jobs");
        std::fs::create_dir_all(&jobs).unwrap();
        // One cut short in writing, and one whose PDF has been taken away.
        std::fs::write(jobs.join("0.json"), b"{\"key\":").unwrap();
        let slide = Uuid::new_v4();
        let pending = Pending::Pdf {
            path: folder.join("Gone.pdf"),
            files: vec![(slide, "a.png".to_owned())],
            then_delete: Some(folder.join("work")),
        };
        std::fs::create_dir_all(folder.join("work")).unwrap();
        let kept = write_job(&jobs, Path::new("Gone.pdf"), "Gone", &pending).unwrap();
        let found = left_jobs(&jobs);
        assert_eq!(found.len(), 1, "the torn one is dropped");
        assert!(!jobs.join("0.json").exists());
        let (file, job) = found.into_iter().next().unwrap();
        assert_eq!(file, kept);
        assert_eq!(job.missing(&folder), [(slide, 1)]);
        assert!(!job.source_is_there(), "nothing to draw it from");
        job.give_up();
        assert!(!folder.join("work").exists(), "the work folder goes with it");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// What a run that was cut short left is cleared at the next start, but never what a job still
    /// draws from, what this run is making, or anything that isn't such a folder.
    #[test]
    fn folders_left_by_a_run_that_was_cut_short_are_cleared_but_for_those_still_drawn_from() {
        let folder = temp("converting");
        let (converting, jobs) = (folder.join("Converting"), folder.join("jobs"));
        let this_run = format!("{}_", Uuid::new_v4());
        let id = || Uuid::new_v4().to_string();
        let [left, left_since, needed, own, other] =
            [id(), format!("{}_{}", id(), id()), id(), format!("{this_run}{}", id()), "Kept by hand".to_owned()]
                .map(|name| converting.join(name));
        for one in [&left, &left_since, &needed, &own, &other] {
            std::fs::create_dir_all(one).unwrap();
            std::fs::write(one.join("slides.pdf"), b"%PDF").unwrap();
        }
        #[cfg(unix)]
        let (link, elsewhere) = {
            let (link, elsewhere) = (converting.join(id()), folder.join("Elsewhere"));
            std::fs::create_dir_all(&elsewhere).unwrap();
            std::fs::write(elsewhere.join("a"), b"a").unwrap();
            std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
            std::os::unix::fs::symlink(&elsewhere, left.join("inside")).unwrap();
            (link, elsewhere)
        };
        let pending = Pending::Pdf {
            path: needed.join("slides.pdf"),
            files: vec![(Uuid::new_v4(), "a.png".to_owned())],
            then_delete: Some(needed.clone()),
        };
        write_job(&jobs, Path::new("Sermon.key"), "Sermon", &pending).unwrap();
        // A job that can't be read may need any of them.
        std::fs::create_dir(jobs.join("unread.json")).unwrap();
        clear_converting(&converting, &jobs, &this_run);
        assert!(left.is_dir() && needed.is_dir());
        std::fs::remove_dir(jobs.join("unread.json")).unwrap();
        clear_converting(&converting, &jobs, &this_run);
        assert!(!left.exists() && !left_since.exists());
        for one in [&needed, &own, &other] {
            assert!(one.join("slides.pdf").is_file(), "{one:?}");
        }
        #[cfg(unix)]
        assert!(link.join("a").is_file() && elsewhere.join("a").is_file(), "no link is followed");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A newer version's job may need any folder: it waits for that version, and so do the folders.
    /// A damaged one goes.
    #[test]
    fn a_newer_versions_job_and_what_it_may_draw_from_are_left_alone() {
        let folder = temp("newer");
        let (converting, jobs) = (folder.join("Converting"), folder.join("jobs"));
        let work = converting.join(Uuid::new_v4().to_string());
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&jobs).unwrap();
        let newer = jobs.join("newer.json");
        std::fs::write(&newer, br#"{"key":"a","name":"a","pending":{"Film":{"from":"b"}}}"#).unwrap();
        std::fs::write(jobs.join("damaged.json"), b"{\"key\":").unwrap();
        assert!(left_jobs(&jobs).is_empty());
        assert!(newer.is_file() && !jobs.join("damaged.json").exists());
        clear_converting(&converting, &jobs, "this run");
        assert!(work.is_dir());
        std::fs::remove_file(&newer).unwrap();
        clear_converting(&converting, &jobs, "this run");
        assert!(!work.exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_copied_picture_is_whole_when_it_is_there() {
        let folder = temp("copy");
        let from = folder.join("one.png");
        std::fs::write(&from, rgb_png(12, 8)).unwrap();
        crate::images::copy_into(&from, &folder, "two.png").unwrap();
        assert_eq!(std::fs::read(&from).unwrap(), std::fs::read(folder.join("two.png")).unwrap());
        assert!(!folder.join("two.png.tmp").exists());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_folder_of_pictures_is_laid_out_at_once_and_copied_in_parallel_in_order() {
        let folder = temp("pictures");
        let from = folder.join("Slides");
        std::fs::create_dir_all(&from).unwrap();
        for n in 1..=12_u32 {
            std::fs::write(from.join(format!("Slide{n}.png")), rgb_png(10 + n, 6)).unwrap();
        }
        let laid = lay_out(&Source::File(from), &AtomicBool::new(false)).unwrap();
        let slides: Vec<_> = laid.presentation.slides().map(|(_, slide)| slide.clone()).collect();
        assert_eq!(slides.len(), 12);
        let Pending::Copies { files } = &laid.pending else { panic!("pictures wait to be copied") };
        let to = folder.join("Images");
        std::fs::create_dir_all(&to).unwrap();
        assert!(fill_copies(files, &to, &|_| {}).is_empty());
        for (at, slide) in slides.iter().enumerate() {
            let ObjectKind::Image { file, .. } = &slide.objects[0].kind else { panic!("a picture slide") };
            let (w, _) = image::image_dimensions(to.join(file)).unwrap();
            assert_eq!(w, 11 + at as u32, "Slide{} is the slide {}", at + 1, at + 1);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_picture_keeps_the_room_beside_it_however_long_or_thin_it_is() {
        // As much of all of it as the file says, and never many dots.
        let is = |width, height, crop: [f32; 4], across: [f64; 2], down: [f64; 2]| {
            let room = with_room(width, height, crop).unwrap();
            assert!(room.dots() <= 17 << 20, "{width} x {height}: {room:?}");
            for (side, want) in [across, down].into_iter().enumerate() {
                assert!(room.at[side] + room.size[side] <= room.all[side], "{room:?}");
                let shares = [room.at[side], room.size[side]].map(|dots| f64::from(dots) / f64::from(room.all[side]));
                let near = |(a, b): (&f64, &f64)| (a - b).abs() < 0.02;
                assert!(shares.iter().zip(&want).all(near), "{width} x {height}: {shares:?}, not {want:?}");
            }
        };
        is(1_000, 800, [-0.5, 0.0, -0.5, 0.0], [0.25, 0.5], [0.0, 1.0]);
        is(1, 256, [-0.5, 0.0, -0.5, 0.0], [0.25, 0.5], [0.0, 1.0]);
        is(1, 1, [-0.125, 0.0, -0.125, -1.0], [0.1, 0.8], [0.0, 0.5]);
        is(67_108_864, 1, [-100.0, 0.0, 0.0, 0.0], [0.99, 0.01], [0.0, 1.0]);
        is(8_192, 8_192, [-100.0; 4], [0.4975, 0.005], [0.4975, 0.005]);
        assert_eq!(with_room(1_000, 800, [0.2, 0.0, 0.0, 0.0]), None);
        // Neither larger nor smaller when it needn't be, however the cut falls between the dots.
        let room = with_room(1_000, 800, [0.3333, 0.0, -0.5, 0.0]).unwrap();
        assert_eq!(room.size, [part_of(1_000, 800, [0.3333, 0.0, -0.5, 0.0])[2], 800]);

        // Made smaller, a dot is the mean of those it stands for, and a clear one lends no colour.
        let mut stripes = image::RgbaImage::from_pixel(8_192, 1, image::Rgba([200, 100, 0, 255]));
        for x in (1..8_192).step_by(2) {
            stripes.put_pixel(x, 0, image::Rgba([0, 0, 255, 0]));
        }
        let room = with_room(8_192, 1, [-1.0, 0.0, 0.0, 0.0]).unwrap();
        let laid = laid_in_room(&stripes, part_of(8_192, 1, [-1.0, 0.0, 0.0, 0.0]), &room);
        assert_eq!((laid.dimensions(), room.at, room.size), ((4_096, 64), [2_048, 0], [2_048, 64]));
        let tall = laid_in_room(
            &image::imageops::rotate90(&stripes),
            [0, 0, 1, 8_192],
            &WithRoom { all: [64, 4_096], at: [0, 2_048], size: [64, 2_048] },
        );
        assert_eq!((tall.get_pixel(63, 2_047).0, tall.get_pixel(63, 4_095).0), ([0; 4], [200, 100, 0, 127]));
        assert_eq!((laid.get_pixel(2_047, 0).0, laid.get_pixel(4_095, 63).0), ([0; 4], [200, 100, 0, 127]));
    }

    #[test]
    fn a_picture_from_a_presentation_is_cropped_and_a_huge_or_odd_one_is_refused() {
        let folder = temp("keep");
        let whole = rgb_png(4, 4);
        let (file, w, h) = keep_picture(&folder, &whole, "png", None).unwrap();
        assert_eq!((w, h), (4, 4));
        assert_eq!(std::fs::read(folder.join(&file)).unwrap(), whole, "kept as it came");
        let (file, w, h) = keep_picture(&folder, &whole, "png", Some([0.5, 0.0, 0.0, 0.25])).unwrap();
        assert_eq!((w, h), (2, 3));
        assert_eq!(image::image_dimensions(folder.join(&file)).unwrap(), (2, 3));
        // With the room it leaves in its box, clear, beside what is left of it (and large enough for it).
        let (file, w, h) = keep_picture(&folder, &whole, "png", Some([-0.5, 0.25, 0.0, -0.25])).unwrap();
        assert_eq!((w, h), (66, 64));
        let (kept, all) = (image::open(folder.join(&file)).unwrap().into_rgba8(), image::load_from_memory(&whole));
        let all = all.unwrap().into_rgba8();
        for (x, y, dot) in kept.enumerate_pixels() {
            let want = if x >= 22 && y < 48 { *all.get_pixel((x - 22) / 11, 1 + y / 16) } else { image::Rgba([0; 4]) };
            assert_eq!(*dot, want, "{x}, {y}");
        }
        // A picture that says it has more pixels than the limit is refused before it is decoded.
        let huge = png(10_000, 10_000, png::BitDepth::One, png::ColorType::Grayscale, &vec![0; 1250 * 10_000]);
        assert!(huge.len() < 100_000, "{} bytes", huge.len());
        assert!(keep_picture(&folder, &huge, "png", None).unwrap_err().contains("too many pixels"));
        assert!(keep_picture(&folder, &whole, "emf", None).is_err());
        assert!(keep_picture(&folder, b"not a picture", "png", None).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn presentation_formats_and_which_can_be_read_as_slides() {
        assert_eq!(ImportAs::from_name("Slides"), Some(ImportAs::Slides));
        assert_eq!(ImportAs::from_name("pictures"), Some(ImportAs::Pictures));
        assert_eq!(ImportAs::from_name("photos"), None);
        for read in ["a.PPTX", "a.ppsx", "a.pptm", "a.PPSM", "a.potx"] {
            assert!(reads_as_slides(Path::new(read)) && is_presentation_file(Path::new(read)), "{read}");
        }
        assert!(
            !reads_as_slides(Path::new("a.key"))
                && !reads_as_slides(Path::new("a.odp"))
                && !reads_as_slides(Path::new("a.ppt"))
        );
        assert_eq!(
            (kind_of(Path::new("a.ppsx")), kind_of(Path::new("a.pps")), kind_of(Path::new("a.key"))),
            ("pptx", "ppt", "key")
        );
    }

    #[test]
    fn the_slides_to_check_are_named_in_a_sentence() {
        let none = came_in_note("Sermon", 24, None, &[]);
        assert_eq!(none, "\u{201c}Sermon\u{201d} came in as 24 slides.");
        let one = came_in_note("Talk", 1, None, &[(1, vec!["a chart came in as its picture".to_owned()])]);
        assert_eq!(one, "\u{201c}Talk\u{201d} came in as 1 slide. Check slide 1: a chart came in as its picture.");
        let chart = "a chart came in as its picture".to_owned();
        let mixed = vec!["a table came in as its picture".to_owned()];
        let said = came_in_note("Sermon", 24, None, &[(3, vec![chart.clone()]), (7, mixed.clone())]);
        assert_eq!(
            said,
            "\u{201c}Sermon\u{201d} came in as 24 slides. Check slides 3 and 7: a chart came in as its picture; \
             a table came in as its picture."
        );
        let many: Vec<(usize, Vec<String>)> = (1..=10).map(|n| (n, vec![chart.clone()])).collect();
        let said = came_in_note("Deck", 12, None, &many);
        assert!(
            said.contains("Check slides 1, 2, 3, 4, 5, 6, 7, 8 and 2 more: a chart came in as its picture."),
            "{said}"
        );
    }

    #[test]
    fn a_folder_of_301_pictures_says_that_300_came_in_and_one_of_300_says_nothing() {
        let folder = temp("many-pictures");
        for n in 1..=300_u32 {
            std::fs::write(folder.join(format!("P{n}.png")), rgb_png(2, 1)).unwrap();
        }
        let laid = |source: &Source| lay_out(source, &AtomicBool::new(false)).unwrap();
        let all = laid(&Source::File(folder.clone()));
        assert_eq!((all.presentation.slide_count(), all.said), (300, None));
        std::fs::write(folder.join("P301.png"), rgb_png(2, 1)).unwrap();
        let title = folder.file_name().unwrap().to_string_lossy().into_owned();
        let said =
            format!("The first 300 of 301 pictures of \u{201c}{title}\u{201d} came in. Import the rest by themselves.");
        let cut = laid(&Source::File(folder.clone()));
        assert_eq!((cut.presentation.slide_count(), cut.said), (300, Some(said.clone())));
        // Pictures chosen together say the same.
        let chosen = laid(&chosen_pictures(pictures_in(&folder).unwrap()));
        assert_eq!((chosen.presentation.slide_count(), chosen.said), (300, Some(said)));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_pdf_of_301_pages_says_that_300_came_in_and_one_of_300_says_nothing() {
        let folder = temp("many-pages");
        let pdf = folder.join("Year.pdf");
        std::fs::write(&pdf, pdf_of(&[(96, 54); 300])).unwrap();
        let all = lay_out_pdf(&pdf, "Year".to_owned(), None).unwrap();
        assert_eq!((all.presentation.slide_count(), all.said), (300, None));
        std::fs::write(&pdf, pdf_of(&[(96, 54); 301])).unwrap();
        let cut = lay_out_pdf(&pdf, "Year".to_owned(), None).unwrap();
        assert_eq!(cut.presentation.slide_count(), 300);
        assert_eq!(
            cut.said.as_deref(),
            Some(
                "The first 300 of 301 pages of \u{201c}Year\u{201d} came in. Split the file into smaller ones to bring \
                 in the rest."
            )
        );
        // The PDF a presentation file was turned into on the way: its slides.
        let work = folder.join("work");
        let slides = lay_out_pdf(&pdf, "Year".to_owned(), Some(work)).unwrap();
        assert!(slides.said.unwrap().starts_with("The first 300 of 301 slides of "));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_presentation_with_too_many_slides_says_so_and_still_names_those_to_check() {
        assert_eq!(first_came_in("Year", Of::Slides, 300, 300), None);
        let cut = first_came_in("Year", Of::Slides, 300, 412);
        let first = "The first 300 of 412 slides of \u{201c}Year\u{201d} came in. Split the file into smaller ones to \
                     bring in the rest.";
        assert_eq!(came_in_note("Year", 300, cut.clone(), &[]), first);
        let check = [(3, vec!["a chart came in as its picture".to_owned()])];
        let said = came_in_note("Year", 300, cut, &check);
        assert_eq!(said, format!("{first} Check slide 3: a chart came in as its picture."));
    }

    /// Testing aid: `SP_TEST_PDF=<file>` and `SOFTPRESENTER_DATA=<empty folder>`.
    #[test]
    #[ignore = "measures how long a PDF takes to become slides; needs SP_TEST_PDF"]
    fn time_a_pdf() {
        let Some(pdf) = std::env::var_os("SP_TEST_PDF") else { return };
        let started = std::time::Instant::now();
        let made = make(&Source::File(PathBuf::from(pdf))).unwrap();
        eprintln!("{} slides in {} ms", made.presentation.slide_count(), started.elapsed().as_millis());
    }
}
