//! Song bundles saved by ProPresenter 7 (`.proBundle`): song documents and the pictures and
//! videos their slides show, in one zip file. Most hold one song; some hold several side by
//! side, with `Media/` and `PDF/` folders beside them (seen in one written with bare file names,
//! as other tools write bundles, not as the program's own exports are). Each song is read
//! as a `.pro` document is (`sp_model::read_pro_document`), in the order of the bundle's
//! entries, which is the only order a bundle gives; their pictures and videos come into the
//! library's Media folder and the media bin, each once however many songs show it, and their
//! slides show them.
//!
//! Two layouts are known. A bundle the program exports keeps each picture and video under the
//! whole path it had on the computer it came from, with its leading slash, and the song names
//! it by its `file://` address there. A bundle written by other tools keeps them as bare file
//! names beside the song, which names them the same way. Both are read: a picture is found by
//! its whole path, by its path from a known folder, or by a file name only one entry has.
//!
//! A bundle is untrusted input, read the way a song pack is (`pack.rs`): no entry's name is ever
//! used as a path, only as a label to look things up by. Only the song documents (at most
//! [`Limits::songs`] of them) and the pictures and videos the songs show are taken out, each
//! within a size cap whatever the entry says, the songs within a cap together, the pictures
//! checked against the free disk space, into a folder of the app's own under a name the app
//! makes. An entry whose name climbs out of its folder (`..`), a link, or an encrypted entry is
//! left out and named, and so is everything else not taken (a PDF, a picture no song shows, a
//! song that can't be read). Nothing in a bundle is run.
//!
//! Archives exported by that program are reported to give the place of their ZIP64 end record
//! wrongly in the record that points to it; a strict zip reader refuses them. That one number
//! is put right as the file is read, before the zip reader sees it.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use sp_model::{Presentation, ProDocument, ProMedia, ProShows, ShowAction, SlideRect, Uuid};

use crate::i18n::{t, tf, tn};
use crate::pack::{self, shown};

/// A song bundle's file ending (written `.proBundle`; read in any case).
pub const ENDING: &str = "probundle";

pub fn is_bundle(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(ENDING))
}

/// How much a bundle may hold.
pub struct Limits {
    pub entries: usize,
    /// Songs taken from one bundle; any more are left out, and said.
    pub songs: usize,
    pub song: u64,
    /// All its songs' documents together; songs past this are left out, and said.
    pub all_songs: u64,
    pub picture: u64,
    pub video: u64,
    /// Room left free on the disk after the pictures and videos are taken out.
    pub keep_free: u64,
}

impl Limits {
    pub const NORMAL: Limits = Limits {
        entries: 20_000,
        songs: 500,
        song: sp_model::LARGEST_PRO_FILE as u64,
        all_songs: 256 * 1024 * 1024,
        picture: pack::LARGEST_PICTURE,
        video: 20 * 1024 * 1024 * 1024,
        keep_free: pack::KEEP_FREE,
    };
}

/// A picture or video taken out of a bundle.
#[derive(Debug)]
pub struct Staged {
    /// Where it was put, in the staging folder, under a name the app made.
    pub file: PathBuf,
    /// Its file name in the bundle, to show.
    pub name: String,
    pub video: bool,
    pub looping: bool,
    /// What tells it from another file (`load::Marks`), once a song without words shows it; empty
    /// for one that doesn't come in ([`comes_in`]).
    pub mark: String,
}

/// One of a bundle's songs, read, with the pictures and videos its slides show.
#[derive(Debug)]
pub struct Song {
    pub song: Presentation,
    /// Each slide that shows a picture or video: the slide's id and its place in the bundle's
    /// `files`.
    pub slides: Vec<(Uuid, usize)>,
    /// The pictures and videos it shows that the bundle doesn't hold, by file name.
    pub missing: Vec<String>,
    /// What tells it from another with files of the same lengths (`load::Settled`).
    pub apart: Option<u64>,
}

/// A bundle read and checked, its pictures and videos put in a folder of the app's own.
#[derive(Debug)]
pub struct Opened {
    /// Its songs, in the order of the bundle's entries.
    pub songs: Vec<Song>,
    /// The pictures and videos its songs show, each once.
    pub files: Vec<Staged>,
    /// What was left out of the bundle, by file name, and why.
    pub left_out: Vec<String>,
    /// The folder the pictures and videos were put in, removed once the songs are in.
    pub staging: PathBuf,
}

/// Why a bundle wasn't opened.
#[derive(Debug)]
pub struct Refused {
    /// The sentence for the operator.
    pub said: String,
    /// For the log alone: what the system said when the file couldn't be opened or read, or
    /// what the zip reader said of a file that is no zip file it reads. Never a word of a song.
    pub cause: Option<String>,
}

impl From<String> for Refused {
    fn from(said: String) -> Refused {
        Refused { said, cause: None }
    }
}

/// Reads a bundle into `staging` (a new folder of the app's).
/// `until`: stop part way, which refuses it.
pub fn open(path: &Path, staging: &Path, until: &dyn Fn() -> bool) -> Result<Opened, Refused> {
    open_with(path, staging, &Limits::NORMAL, until)
}

/// The first song in a bundle, words only, without taking anything else out.
pub fn read_words(path: &Path) -> Result<Presentation, String> {
    let name = file_name(path);
    let mut zip = archive(path).map_err(|why| why.refused(path, &name).said)?;
    let found = entries(&mut zip, path, &name, &Limits::NORMAL).map_err(|refused| refused.said)?;
    let (at, entry) = &found.songs[0];
    let bytes = read_song(&mut zip, *at, Limits::NORMAL.song).map_err(|why| song_problem(&name, &why))?;
    sp_model::read_pro_file(&bytes, &title_of(entry)).map_err(|why| song_problem(&name, &SongProblem::Document(why)))
}

/// A bundle's reading that was stopped: whoever asked for it has been told, so no one is shown this.
fn stopped() -> Refused {
    Refused::from("The import was stopped.".to_owned())
}

/// A file in a bundle that ends in an error once `until` says to stop.
struct Stoppable<'a, R> {
    from: R,
    until: &'a dyn Fn() -> bool,
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if (self.until)() { Err(std::io::Error::other("stopped")) } else { self.from.read(into) }
    }
}

pub fn open_with(path: &Path, staging: &Path, limits: &Limits, until: &dyn Fn() -> bool) -> Result<Opened, Refused> {
    let name = file_name(path);
    let mut zip = archive(path).map_err(|why| why.refused(path, &name))?;
    let Entries { songs, labels, mut left_out } = entries(&mut zip, path, &name, limits)?;
    // Each song read and its bytes let go before the next, within its cap and the cap on all of
    // them: its bytes and what its song holds. One that can't be read is left out and named,
    // unless it is the bundle's only song.
    let only = songs.len() == 1;
    let (mut documents, mut unread, mut read) = (Vec::new(), Vec::new(), 0u64);
    for (at, entry) in &songs {
        if until() {
            return Err(stopped());
        }
        let cap = limits.song.min(limits.all_songs.saturating_sub(read));
        let document = read_song(&mut zip, *at, cap)
            .map_err(
                |why| {
                    if cap < limits.song && why == SongProblem::TooLarge { SongProblem::TooManyWords } else { why }
                },
            )
            .and_then(|bytes| {
                read += bytes.len() as u64;
                let document = sp_model::read_pro_document(&bytes, &title_of(entry)).map_err(SongProblem::Document)?;
                // A small document can make many slides of the same words, each with its own copy.
                read += document.holds as u64;
                Ok(document)
            })
            .and_then(|mut document| {
                let boxes = behind_from_boxes(&mut document);
                crate::pro_media::mark_to_check(&mut document.song, &document.to_check);
                // A song of pictures in boxes alone would come in as empty slides.
                if document.media.is_empty() && !has_words(&document.song) {
                    return Err(SongProblem::Document(sp_model::Reason::OnlyPictures));
                }
                Ok((document, boxes))
            });
        match document {
            Ok(document) => documents.push(document),
            Err(why) if only => return Err(song_problem(&name, &why).into()),
            Err(why @ (SongProblem::TooLarge | SongProblem::TooManyWords)) => {
                unread.push(format!("{} ({})", shown(file_part(entry)), why.words()));
            }
            Err(why) => unread.push(tf(
                "notices.bundle.unread_entry",
                "{name} (could not be read: {error})",
                &[("name", &shown(file_part(entry))), ("error", &why.words())],
            )),
        }
    }
    if documents.is_empty() {
        let more = unread.len().saturating_sub(10);
        let named = unread[..unread.len() - more].join(", ");
        let said = if more > 0 {
            tf(
                "notices.bundle.none_read_more",
                "None of the songs in {name} could be read: {list} and {more} more.",
                &[("name", &name), ("list", &named), ("more", &crate::i18n::count(more as u64))],
            )
        } else {
            tf(
                "notices.bundle.none_read",
                "None of the songs in {name} could be read: {list}.",
                &[("name", &name), ("list", &named)],
            )
        };
        return Err(said.into());
    }
    left_out.extend(unread);
    std::fs::create_dir_all(staging).map_err(|e| {
        tf("notices.bundle.no_room", "Could not make room for the bundle: {error}", &[("error", &e.to_string())])
    })?;
    let room = pack::free_space(staging).map_or(u64::MAX, |free| free.saturating_sub(limits.keep_free));
    let mut opened = Opened { songs: Vec::new(), files: Vec::new(), left_out, staging: staging.to_path_buf() };
    // Each entry taken out once, however many slides (and songs) show it; and an entry that
    // couldn't be, named once.
    let mut taken: HashMap<usize, Option<usize>> = HashMap::new();
    let mut written: u64 = 0;
    for (document, boxes) in documents {
        if boxes > 0 {
            opened.left_out.push(tn(
                "notices.bundle.boxes",
                boxes as u64,
                "{title}: {n} picture, video or web page in a box (a bundle's songs don't bring those in yet)",
                "{title}: {n} pictures, videos or web pages in boxes (a bundle's songs don't bring those in yet)",
                &[("title", &document.song.title)],
            ));
        }
        let mut song = Song { song: document.song, slides: Vec::new(), missing: Vec::new(), apart: None };
        for (slide, media) in &document.media {
            if until() {
                return Err(stopped());
            }
            let Some(found) = find(&labels, media) else {
                let missing = shown(&shown_name(media));
                if !song.missing.contains(&missing) {
                    song.missing.push(missing);
                }
                continue;
            };
            let label = &labels[found];
            let place = match taken.get(&label.at) {
                Some(place) => *place,
                None => {
                    let place =
                        take_out(&mut zip, label, media, staging, limits, room, &mut written, &mut opened, until);
                    taken.insert(label.at, place);
                    place
                }
            };
            if let Some(place) = place {
                song.slides.push((*slide, place));
            }
        }
        opened.songs.push(song);
    }
    if until() {
        return Err(stopped());
    }
    // What no song shows is named too, so nothing in a bundle goes unsaid.
    for label in labels.iter().filter(|label| !taken.contains_key(&label.at)) {
        let file = file_part(&label.name);
        let why = if Path::new(file).extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            t("notices.bundle.pdf", "a PDF, which doesn't come in with a bundle's songs")
        } else if crate::media::is_media(Path::new(file)) {
            t("notices.bundle.unshown", "no song in the bundle shows it")
        } else {
            t("notices.bundle.not_media", "not a song, picture or video")
        };
        opened.left_out.push(format!("{} ({why})", shown(file)));
    }
    // A song without words is known by its pictures and videos.
    let mut marks = crate::load::Marks::default();
    for read in opened.songs.iter().filter(|read| !crate::load::has_words(&read.song)) {
        for (_, at) in &read.slides {
            if let Some(file) = opened.files.get_mut(*at).filter(|file| comes_in(&file.file)) {
                file.mark = marks.of(&file.file);
            }
        }
    }
    Ok(opened)
}

/// Whether a file taken out of a bundle comes in with its songs: a picture that opens here, and any
/// video (one that can't be played here comes in, marked).
pub(crate) fn comes_in(file: &Path) -> bool {
    crate::media::is_video(file) || crate::media::picture_opens_here(file)
}

/// A song's boxes of pictures, videos and web pages, as a bundle's song brings them: the picture
/// or video in the back-most box covering a slide that shows nothing behind it is what the slide
/// shows behind it (the slide looks the same); the other boxes don't come in with a bundle's
/// song. Says how many don't.
fn behind_from_boxes(document: &mut ProDocument) -> usize {
    let mut left = 0;
    let mut showing: std::collections::HashSet<Uuid> = document.media.iter().map(|(id, _)| *id).collect();
    // Each slide's boxes come from the back to the front.
    for (slide, placed) in std::mem::take(&mut document.boxes) {
        match placed.shows {
            ProShows::Media(media) if !showing.contains(&slide) && covers_the_slide(placed.frame) => {
                showing.insert(slide);
                document.media.push((slide, media));
            }
            _ => left += 1,
        }
    }
    // A slide's further pictures are among those boxes: they didn't come in, to be looked at.
    for (_, check) in &mut document.to_check {
        check.pictures = 0;
    }
    left
}

/// Whether a place covers the whole slide, give or take a hundredth of it.
fn covers_the_slide(frame: SlideRect) -> bool {
    let (width, height) = (sp_model::SLIDE_WIDTH, sp_model::SLIDE_HEIGHT);
    frame.x <= width * 0.01
        && frame.y <= height * 0.01
        && frame.x + frame.w >= width * 0.99
        && frame.y + frame.h >= height * 0.99
}

/// Whether any of a song's slides has words on it.
fn has_words(song: &Presentation) -> bool {
    song.slides().any(|(_, slide)| slide.objects.iter().any(|o| o.as_text().is_some_and(|t| !t.trim().is_empty())))
}

/// Why a song in a bundle wasn't read.
#[derive(Debug, PartialEq)]
enum SongProblem {
    /// Larger than a song is.
    TooLarge,
    /// Past the cap on all the bundle's songs together.
    TooManyWords,
    /// The zip couldn't give it: the zip reader's own words.
    Zip(String),
    /// What the song document's reader said.
    Document(sp_model::Reason),
}

impl SongProblem {
    /// As the window says it, in the language set.
    fn words(&self) -> String {
        match self {
            SongProblem::TooLarge => t("notices.bundle.too_large", "too large to be a song").to_owned(),
            SongProblem::TooManyWords => {
                t("notices.bundle.too_many_words", "the bundle's songs are too large together").to_owned()
            }
            SongProblem::Zip(said) => said.clone(),
            SongProblem::Document(reason) => crate::load::reason_words(reason),
        }
    }
}

/// What is said when a bundle's only song can't be read.
fn song_problem(name: &str, why: &SongProblem) -> String {
    if *why == SongProblem::TooLarge {
        tf("notices.bundle.song_too_large", "{name}: its song is too large to be a song.", &[("name", name)])
    } else {
        tf(
            "notices.import.unreadable",
            "{name} could not be read ({error}).",
            &[("name", name), ("error", &why.words())],
        )
    }
}

/// A song's title from its entry's name, for a document that names none.
fn title_of(entry: &str) -> String {
    let file = file_part(entry);
    shown(file.rsplit_once('.').map_or(file, |(stem, _)| stem))
}

/// Takes one picture or video out into the staging folder: at most its cap (and the room left
/// on the disk), whatever the entry says. Its place in `files`, or `None` (and why, in
/// `left_out`).
#[allow(clippy::too_many_arguments)]
fn take_out(
    zip: &mut Zip,
    label: &Label,
    media: &ProMedia,
    staging: &Path,
    limits: &Limits,
    room: u64,
    written: &mut u64,
    opened: &mut Opened,
    until: &dyn Fn() -> bool,
) -> Option<usize> {
    let file = file_part(&label.name).to_owned();
    let path = Path::new(&file);
    let refuse = |opened: &mut Opened, why: &str| opened.left_out.push(format!("{} ({why})", shown(&file)));
    if !crate::media::is_media(path) {
        refuse(opened, t("notices.bundle.not_shown_media", "not a picture or video SoftPresenter shows"));
        return None;
    }
    let video = crate::media::is_video(path);
    let left = room.saturating_sub(*written);
    if label.size > left {
        refuse(opened, t("notices.bundle.disk_full", "not enough room on this disk"));
        return None;
    }
    let cap = left.min(if video { limits.video } else { limits.picture });
    let ending = path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy().to_lowercase()));
    let into = staging.join(format!("{}{ending}", Uuid::new_v4()));
    let entry = match zip.by_index(label.at) {
        Ok(entry) => entry,
        Err(_) => {
            refuse(opened, t("notices.bundle.damaged", "damaged"));
            return None;
        }
    };
    match pack::put_file(&mut Stoppable { from: entry, until }, &into, cap) {
        Ok(size) => {
            *written += size;
            let name = shown(&file);
            let looping = video && media.looping;
            opened.files.push(Staged { file: into, name, video, looping, mark: String::new() });
            Some(opened.files.len() - 1)
        }
        Err(why) => {
            crate::applog::problem("import", &format!("{} left out of a song bundle: {}", shown(&file), why.log));
            refuse(opened, &why.said);
            None
        }
    }
}

/// What became of a bundle's pictures and videos brought into a library so far, by their place
/// in its `files`: the media bin item each became, or `None` for one that couldn't be brought.
pub type Placed = HashMap<usize, Option<Uuid>>;

/// Brings the pictures and videos one of a bundle's songs shows into the library's Media folder,
/// each under its own file name (made safe, and numbered when the name is taken; the media bin
/// names an item by its file), or finds the file with the same contents there already; and has
/// each of `slides` (the song's, see [`Song`]) in `song` (the bundle's song, or a copy of it)
/// show its one. Each file is brought once for the whole bundle, the first time a song shows
/// it: `placed` keeps what each became. `item_for` gives the media bin item for a file in the
/// library (adding one if the bin hasn't got it); a file just copied in that it gives none for
/// (one that can't be read as a picture or video) is taken out again. Says the files that
/// couldn't be brought, each once.
pub fn bring(
    song: &mut Presentation,
    slides: &[(Uuid, usize)],
    opened: &Opened,
    placed: &mut Placed,
    library: &Path,
    brought: &mut pack::Brought,
    mut item_for: impl FnMut(&Path, &Staged) -> Option<Uuid>,
) -> Vec<String> {
    let dir = library.join("Media");
    let mut failed = Vec::new();
    for (id, at) in slides {
        let item = match placed.get(at) {
            Some(item) => *item,
            None => {
                let item = opened.files.get(*at).and_then(|staged| {
                    let before = (brought.pictures, brought.videos);
                    let path = place(staged, &dir, brought);
                    let item = path.as_deref().and_then(|path| item_for(path, staged));
                    if item.is_none() {
                        let made = path.filter(|_| (brought.pictures, brought.videos) != before);
                        brought.take_back(&staged.file, &dir, made.as_deref());
                        (brought.pictures, brought.videos) = before;
                        failed.push(staged.name.clone());
                    }
                    item
                });
                placed.insert(*at, item);
                item
            }
        };
        let Some(item) = item else { continue };
        if let Some(slide) = song.groups.iter_mut().flat_map(|g| &mut g.slides).find(|s| s.id == *id) {
            slide.actions.retain(|action| !matches!(action, ShowAction::Media { .. }));
            slide.actions.push(ShowAction::Media { id: item });
        }
    }
    failed
}

/// Puts a picture or video taken out of a bundle in `dir` (see [`place_file`]), moving it there.
fn place(staged: &Staged, dir: &Path, brought: &mut pack::Brought) -> Option<PathBuf> {
    place_file(&staged.file, &staged.name, staged.video, dir, brought, Placing::Move)
}

/// How a file comes into the library's Media folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placing {
    /// Moved: a file the app took out of a bundle into a folder of its own.
    Move,
    /// Copied: a file of the person's own (one a song document shows), never moved or changed.
    /// The copy is written under a name of its own (`.<id>.copying`) and then renamed, so a quit
    /// part way never leaves a file cut short under its name; such a leftover is taken away when
    /// the next import starts ([`tidy_copying`]).
    Copy,
}

/// The most an import copies into the library in all: past it, a song document's files are shown
/// from where they are, and the disk isn't filled by one import.
pub(crate) const MOST_COPIED_AT_ONCE: u64 = 1024 * 1024 * 1024;

/// The ending of a copy being written into the Media folder (see [`Placing::Copy`]).
const COPYING: &str = ".copying";

/// Takes away the copies a quit or a crash left part written in `dir`: only names the app makes
/// for them (a dot, an id, `.copying`), last written before `start`, when this copy of the app
/// (the only one a data folder has) started: so none that is being written now.
pub(crate) fn tidy_copying(dir: &Path, start: std::time::SystemTime) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let left = name
            .strip_prefix('.')
            .and_then(|rest| rest.strip_suffix(COPYING))
            .is_some_and(|id| Uuid::parse_str(id).is_ok());
        let earlier = entry.metadata().and_then(|meta| meta.modified()).is_ok_and(|written| written < start);
        if left && earlier && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Puts a picture or video in `dir`, named `name` (its name where it came from): the file there
/// with the same contents if there is one, else under its own name made safe for every system,
/// numbered ("Sky 2.png") when that is taken. A file already there is never written over.
/// Returns where it is.
pub(crate) fn place_file(
    from: &Path,
    name: &str,
    video: bool,
    dir: &Path,
    brought: &mut pack::Brought,
    placing: Placing,
) -> Option<PathBuf> {
    if let Some(done) = brought.placed(from, dir) {
        return done;
    }
    crate::bringing::window_reads("an import's file put in the library");
    brought.over_the_total = false;
    let placed = place_file_now(from, name, video, dir, brought, placing);
    let placed = placed.unwrap_or(if brought.over_the_total { pack::Placed::OverTheTotal } else { pack::Placed::Not });
    brought.note(from, dir, placed)
}

/// The same for one on whose behalf it was looked for already ([`pack::Brought::placed`]).
pub(crate) fn place_file_now(
    from: &Path,
    name: &str,
    video: bool,
    dir: &Path,
    brought: &mut pack::Brought,
    placing: Placing,
) -> Option<pack::Placed> {
    use pack::Placed;
    // Only a plain file: never a link, which could lead to any file on the computer.
    if !std::fs::symlink_metadata(from).is_ok_and(|meta| meta.is_file()) {
        return None;
    }
    if let Some(ours) = brought.same_of_ours(from, dir) {
        return Some(ours);
    }
    if let Some(same) = pack::same_file_in(dir, from) {
        brought.already += 1;
        return Some(Placed::There(dir.join(same)));
    }
    std::fs::create_dir_all(dir).ok()?;
    // A copy is written first, in full, under a name of its own, then given its name below.
    let writing = match placing {
        Placing::Copy => Some(copy_aside(from, dir, brought)?),
        Placing::Move => None,
    };
    // The ending is the file's own (for a bundle's, the one checked when it was taken out), not
    // whatever the name says.
    let ending = from.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
    let made = under_a_free_name(name, &ending, dir, |to| match &writing {
        Some(writing) => std::fs::rename(writing, to),
        // Moved within the app's own folder; copied only when that can't be.
        None => std::fs::rename(from, to).or_else(|_| match copy_aside(from, dir, brought) {
            Some(copy) => std::fs::rename(&copy, to).inspect_err(|_| {
                let _ = std::fs::remove_file(&copy);
            }),
            None => Err(std::io::Error::other("not copied")),
        }),
    });
    let Some(made) = made else {
        if let Some(writing) = &writing {
            let _ = std::fs::remove_file(writing);
        }
        return None;
    };
    if video {
        brought.videos += 1;
    } else {
        brought.pictures += 1;
    }
    Some(Placed::Made(made))
}

/// Puts a file in `dir` under `name` with this ending, made safe for every system and numbered
/// ("Sky 2.png") when that is taken: `put` moves it there. A file already there is never written
/// over. `None` when it can't be put there; nothing is left of it then.
fn under_a_free_name(
    name: &str,
    ending: &str,
    dir: &Path,
    mut put: impl FnMut(&Path) -> std::io::Result<()>,
) -> Option<std::sync::Arc<crate::images::Made>> {
    let stem = Path::new(name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let stem = pack::safe_file_name(stem.trim_start_matches('.'));
    for n in 1..1000 {
        let name = if n == 1 { format!("{stem}.{ending}") } else { format!("{stem} {n}.{ending}") };
        let to = dir.join(name);
        // The name is taken first (an empty file, made only if there is none), then the file is
        // moved or copied over it, so that nothing already there is lost.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&to) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
        let made = crate::images::Made::new(to.clone());
        // (Its name is given up as `made` goes.)
        return put(&to).is_ok().then_some(made);
    }
    None
}

/// How large a file is and when it was last changed (milliseconds since 1970): another file at the same
/// path, on another stick of the same name, has others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileMark {
    pub size: u64,
    pub changed: u64,
}

impl FileMark {
    pub(crate) fn of(meta: &std::fs::Metadata) -> FileMark {
        let changed = meta.modified().ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        let changed = changed.and_then(|since| u64::try_from(since.as_millis()).ok());
        FileMark { size: meta.len(), changed: changed.unwrap_or(0) }
    }

    /// Whether this is the same file. (A stick formatted as FAT keeps the clock's time, so at the clock change
    /// all its files are whole hours older or newer.)
    pub(crate) fn same(self, other: FileMark) -> bool {
        self.size == other.size && self.changed.abs_diff(other.changed).is_multiple_of(60 * 60 * 1000)
    }
}

/// What a copy under way ([`copy_watched`]) is told, and whether its drive answers it.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    told: std::sync::Mutex<Told>,
    changed: std::sync::Condvar,
    /// Odd while the drive is asked for something, one more with each question and each answer.
    asked: AtomicU64,
    /// The file as it was found.
    seen: std::sync::OnceLock<FileMark>,
}

#[derive(Debug, Default)]
struct Told {
    hold: bool,
    stop: bool,
}

/// How often a copy that is held looks whether its file is still there.
const LOOKS_EVERY: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(30) };

impl Watch {
    fn lock(&self) -> std::sync::MutexGuard<'_, Told> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the copy at its next piece; what is written of it goes.
    pub(crate) fn stop(&self) {
        self.lock().stop = true;
        self.changed.notify_all();
    }

    /// Has the copy wait at its next piece, or go on.
    pub(crate) fn hold(&self, hold: bool) {
        self.lock().hold = hold;
        self.changed.notify_all();
    }

    /// Before each piece: waits while the copy is held, for as long as its file is there.
    fn pass(&self, from: &Path) -> Result<(), NotCopied> {
        loop {
            let held = |told: &mut Told| told.hold && !told.stop;
            let waited = self.changed.wait_timeout_while(self.lock(), LOOKS_EVERY, held);
            let (told, _) = waited.unwrap_or_else(PoisonError::into_inner);
            if told.stop {
                return Err(NotCopied::Stopped);
            }
            if !told.hold {
                return Ok(());
            }
            drop(told);
            let there = self.ask(|| std::fs::symlink_metadata(from)).ok();
            match (there.as_ref().map(FileMark::of), self.seen()) {
                (None, Some(_)) => return Err(NotCopied::Gone),
                (Some(now), Some(seen)) if !now.same(seen) => return Err(NotCopied::Another(now)),
                _ => {}
            }
        }
    }

    /// Asks the drive for something. A share that has gone may never answer.
    pub(crate) fn ask<T>(&self, ask: impl FnOnce() -> T) -> T {
        self.asked.fetch_add(1, Relaxed);
        let answer = ask();
        self.asked.fetch_add(1, Relaxed);
        answer
    }

    /// The question the drive hasn't answered yet, by its number.
    pub(crate) fn unanswered(&self) -> Option<u64> {
        Some(self.asked.load(Relaxed)).filter(|asked| asked % 2 == 1)
    }

    /// The file as the copy found it, once it has.
    pub(crate) fn seen(&self) -> Option<FileMark> {
        self.seen.get().copied()
    }
}

/// Why a watched copy isn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotCopied {
    /// The file isn't there (any more): its drive was taken out.
    Gone,
    /// The file isn't as it was at the last look, but like this: it is still being written, or is another's.
    Another(FileMark),
    /// The file changed while it was read.
    Changed,
    /// The disk would have less left than is `kept` free: what the file needs, and what is free.
    NoRoom { needed: u64, free: u64, kept: u64 },
    /// It is a link or no plain file, which is never followed.
    NoPlainFile,
    /// It was told to stop.
    Stopped,
    /// It couldn't be read or written, in words.
    Failed(String),
}

/// How much a watched copy reads at a time, and after how many pieces it looks at the disk's room.
const PIECE: usize = 1024 * 1024;
const ROOM_EVERY: u64 = 64;

/// Copies a person's own file into `dir`, for one that may be large and may go away meanwhile: `watch` holds
/// and stops it, and the disk always keeps `keep_free` bytes (`free` says what it has). A file there that
/// isn't as `known` is not begun with. The person's file is only read. Whatever goes wrong, nothing is left
/// of the copy. The copy keeps the file's time of change: by it the bin knows that it is the same picture, and
/// one that is up stays sharp.
pub(crate) fn copy_watched(
    from: &Path,
    dir: &Path,
    known: Option<FileMark>,
    watch: &Watch,
    keep_free: u64,
    free: &dyn Fn(&Path) -> Option<u64>,
) -> Result<std::sync::Arc<crate::images::Made>, NotCopied> {
    crate::bringing::window_reads("a file copied into the library");
    let look = || watch.ask(|| std::fs::symlink_metadata(from));
    let found = match look() {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => return Err(NotCopied::NoPlainFile),
        Err(_) => return Err(not_read(from, watch)),
    };
    let before = FileMark::of(&found);
    if known.is_some_and(|known| !known.same(before)) {
        return Err(NotCopied::Another(before));
    }
    let _ = watch.seen.set(before);
    watch.pass(from)?;
    std::fs::create_dir_all(dir).map_err(|e| NotCopied::Failed(crate::notices::write_problem(&e)))?;
    let (mut source, size) = watch.ask(|| open_plain(from)).ok_or_else(|| not_read(from, watch))?;
    if let Some(free) = free(dir).filter(|free| *free < size.saturating_add(keep_free)) {
        return Err(NotCopied::NoRoom { needed: size, free, kept: keep_free });
    }
    let short = || match free(dir).filter(|free| *free < keep_free) {
        Some(free) => Err(NotCopied::NoRoom { needed: size, free, kept: keep_free }),
        None => Ok(()),
    };
    let writing = write_watched(&mut source, size, from, dir, watch, &short)?;
    let give_up = |why: NotCopied| {
        let _ = std::fs::remove_file(&writing);
        why
    };
    crate::bringing::window_reads("a copy put in its place");
    // (Gone by now, it was read whole all the same.)
    if look().is_ok_and(|now| !FileMark::of(&now).same(before)) {
        return Err(give_up(NotCopied::Changed));
    }
    let ending = from.extension().map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
    let not_written = || t("notices.copies.not_written", "it could not be written to this computer's disk").to_owned();
    let made = under_a_free_name(&file_name(from), &ending, dir, |to| std::fs::rename(&writing, to))
        .ok_or_else(|| give_up(NotCopied::Failed(not_written())))?;
    // (Only now: with an old time under its first name, `tidy_copying` would take it for a leftover. A disk
    // that won't have it keeps the copy all the same.)
    if let Ok(changed) = found.modified() {
        let _ = std::fs::File::options().write(true).open(made.path()).and_then(|copy| copy.set_modified(changed));
    }
    Ok(made)
}

/// Why this file couldn't be read: it is gone, or it is there and can't be.
fn not_read(from: &Path, watch: &Watch) -> NotCopied {
    match watch.ask(|| std::fs::symlink_metadata(from)) {
        Err(e) if e.kind() != std::io::ErrorKind::PermissionDenied => NotCopied::Gone,
        _ => NotCopied::Failed(t("notices.copies.not_read", "the file could not be read").to_owned()),
    }
}

/// Writes all of `source`, `size` bytes read from the file `from`, under a name of its own in `dir`
/// (`.<id>.copying`), and gives that name once it is on the disk. `short` is the error when too little is
/// free. On any failure what was written goes.
fn write_watched(
    source: &mut dyn Read,
    size: u64,
    from: &Path,
    dir: &Path,
    watch: &Watch,
    short: &dyn Fn() -> Result<(), NotCopied>,
) -> Result<PathBuf, NotCopied> {
    let writing = dir.join(format!(".{}{COPYING}", Uuid::new_v4()));
    let not_written = |e: std::io::Error| match short() {
        Err(short) if e.kind() == std::io::ErrorKind::StorageFull => short,
        _ => NotCopied::Failed(crate::notices::write_problem(&e)),
    };
    let mut write = || -> Result<(), NotCopied> {
        let mut copy = std::fs::File::create_new(&writing).map_err(not_written)?;
        let mut piece = vec![0u8; PIECE];
        let (mut written, mut pieces) = (0u64, 0u64);
        loop {
            watch.pass(from)?;
            if pieces.is_multiple_of(ROOM_EVERY) {
                short()?;
            }
            pieces += 1;
            let read = match watch.ask(|| source.read(&mut piece)) {
                Ok(0) => break,
                Ok(read) => read,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(not_read(from, watch)),
            };
            copy.write_all(&piece[..read]).map_err(not_written)?;
            written += read as u64;
        }
        if written != size {
            return Err(NotCopied::Changed);
        }
        // On the disk before it takes its name, so that a power cut leaves no file cut short.
        copy.sync_all().map_err(not_written)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&writing);
    })?;
    Ok(writing)
}

/// Copies a plain file into `dir` under a name of its own (`.<id>.copying`), from the file as
/// opened once, never through a link, within what an import may still copy
/// (`brought.copy_left`, less what is copied). Where the copy is; `None` when it can't be made
/// (with `brought.over_the_total` set when the most was why).
fn copy_aside(from: &Path, dir: &Path, brought: &mut pack::Brought) -> Option<PathBuf> {
    let (mut source, size) = open_plain(from)?;
    if brought.copy_left.is_some_and(|left| size > left) {
        brought.over_the_total = true;
        return None;
    }
    let writing = dir.join(format!(".{}{COPYING}", Uuid::new_v4()));
    let copied = std::fs::File::create_new(&writing).and_then(|mut copy| std::io::copy(&mut source, &mut copy));
    if copied.is_err() {
        let _ = std::fs::remove_file(&writing);
        return None;
    }
    if let Some(left) = &mut brought.copy_left {
        *left = left.saturating_sub(size);
    }
    Some(writing)
}

/// A plain file, opened to be read, and its size: never one reached through a link. The file
/// opened is the one looked at (on Windows a link is opened as itself, and is no plain file;
/// elsewhere the file opened must be the one looked at), so a link put in its place between the
/// two is never read.
fn open_plain(path: &Path) -> Option<(std::fs::File, u64)> {
    let looked = std::fs::symlink_metadata(path).ok().filter(|meta| meta.is_file())?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT: a link is opened as itself, never followed.
        options.custom_flags(0x0020_0000);
    }
    let file = options.open(path).ok()?;
    let opened = file.metadata().ok().filter(|meta| meta.is_file() && meta.len() == looked.len())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (opened.dev(), opened.ino()) != (looked.dev(), looked.ino()) {
            return None;
        }
    }
    Some((file, opened.len()))
}

/// What a bundle's name says about it, for messages.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn not_a_bundle(name: &str) -> String {
    tf("notices.bundle.not_bundle", "{name} isn't a song bundle SoftPresenter can read.", &[("name", name)])
}

/// Why a bundle's file didn't open as a zip file. The two are said differently: a file that was
/// never read is not said to be of the wrong kind.
#[derive(Debug)]
enum NotOpened {
    /// The file couldn't be opened or read: the system's own error.
    Unreadable(std::io::Error),
    /// It was read, and is no zip file the reader takes: what the reader said.
    NotZip(String),
}

impl NotOpened {
    /// An error from opening, seeking or reading is the system's when it carries the system's
    /// number. One the readers make themselves (the file ended too soon) says the file is no
    /// zip file, and so does a folder with a bundle's name.
    fn of_io(error: std::io::Error) -> NotOpened {
        if error.raw_os_error().is_some() && error.kind() != std::io::ErrorKind::IsADirectory {
            NotOpened::Unreadable(error)
        } else {
            NotOpened::NotZip(error.to_string())
        }
    }

    fn of_zip(error: zip::result::ZipError) -> NotOpened {
        match error {
            zip::result::ZipError::Io(error) => NotOpened::of_io(error),
            other => NotOpened::NotZip(other.to_string()),
        }
    }

    /// What is said of it, and what the log adds.
    fn refused(self, path: &Path, name: &str) -> Refused {
        match self {
            NotOpened::Unreadable(error) => {
                Refused { said: crate::cant_open::sentence(path, &error), cause: Some(error.to_string()) }
            }
            NotOpened::NotZip(why) => Refused { said: not_a_bundle(name), cause: Some(why) },
        }
    }
}

/// An entry of a bundle that might be a picture or video: its place, its name (a label only)
/// and the size it says it has.
struct Label {
    at: usize,
    name: String,
    size: u64,
}

type Zip = zip::ZipArchive<Mended<std::io::BufReader<std::fs::File>>>;

/// What a look through a bundle's entries found: its song documents (their places and names,
/// in order, at most [`Limits::songs`]), the entries that may be pictures or videos, and what
/// was left out (and why).
struct Entries {
    songs: Vec<(usize, String)>,
    labels: Vec<Label>,
    left_out: Vec<String>,
}

/// Looks through a bundle's entries (see [`Entries`]).
fn entries(zip: &mut Zip, path: &Path, name: &str, limits: &Limits) -> Result<Entries, Refused> {
    if zip.len() > limits.entries {
        let said = tf(
            "notices.bundle.too_many_files",
            "{name} has too many files in it to be a song bundle.",
            &[("name", name)],
        );
        return Err(said.into());
    }
    let mut found = Entries { songs: Vec::new(), labels: Vec::new(), left_out: Vec::new() };
    let mut more_songs = 0;
    for at in 0..zip.len() {
        let entry = zip.by_index_raw(at).map_err(|why| NotOpened::of_zip(why).refused(path, name))?;
        // UTF-8 when it is, else the zip format's own code page: many tools write UTF-8 names
        // without saying so, and older ones the code page.
        let raw = sp_model::zip_entry_name(entry.name_raw());
        if entry.is_dir() || is_junk(&raw) {
            continue;
        }
        if entry.is_symlink() || entry.encrypted() || climbs(&raw) {
            found.left_out.push(tf(
                "notices.bundle.not_plain",
                "{name} (not a plain file in the bundle)",
                &[("name", &shown(file_part(&raw)))],
            ));
            continue;
        }
        if is_song(&raw) {
            if found.songs.len() < limits.songs {
                found.songs.push((at, raw));
            } else {
                more_songs += 1;
            }
            continue;
        }
        found.labels.push(Label { at, name: raw, size: entry.size() });
    }
    if found.songs.is_empty() {
        return Err(tf("notices.bundle.no_song", "{name} has no song in it.", &[("name", name)]).into());
    }
    if more_songs > 0 {
        let most = crate::i18n::count(limits.songs as u64);
        found.left_out.push(tn(
            "notices.bundle.more_songs",
            more_songs as u64,
            "{n} more song (a bundle brings in at most {most} songs)",
            "{n} more songs (a bundle brings in at most {most} songs)",
            &[("most", &most)],
        ));
    }
    Ok(found)
}

/// A song document's bytes: at most `cap`, whatever the entry says. The error says why not
/// (`TooLarge` when it is larger).
fn read_song(zip: &mut Zip, at: usize, cap: u64) -> Result<Vec<u8>, SongProblem> {
    let mut entry = zip.by_index(at).map_err(|e| SongProblem::Zip(e.to_string()))?;
    let mut bytes = Vec::new();
    entry.by_ref().take(cap.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| SongProblem::Zip(e.to_string()))?;
    if bytes.len() as u64 > cap {
        return Err(SongProblem::TooLarge);
    }
    Ok(bytes)
}

/// The last part of an entry's name, with either kind of slash.
fn file_part(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The song document: a `.pro` file, not hidden.
fn is_song(name: &str) -> bool {
    let file = file_part(name);
    !file.starts_with('.') && file.rsplit_once('.').is_some_and(|(_, ending)| ending.eq_ignore_ascii_case("pro"))
}

/// What the Mac's Finder adds when it makes a zip file (`__MACOSX/…`, `._name`, `.DS_Store`):
/// passed over without a word.
fn is_junk(name: &str) -> bool {
    let file = file_part(name);
    name.split(['/', '\\']).any(|part| part == "__MACOSX") || file.starts_with("._") || file == ".DS_Store"
}

/// A name that climbs out of its folder (`..`), or holds characters no file name has.
fn climbs(name: &str) -> bool {
    name.split(['/', '\\']).any(|part| part == "..") || name.chars().any(char::is_control)
}

/// A path to compare: either kind of slash, no leading slash or drive, in lower case.
fn normal(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches('/');
    let path = match path.split_once(':') {
        Some((drive, rest)) if drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic()) => {
            rest.trim_start_matches('/')
        }
        _ => path,
    };
    path.to_lowercase()
}

/// The names a song gives a picture or video, as paths to compare.
fn wanted(media: &ProMedia) -> Vec<String> {
    let mut names: Vec<String> = media
        .names
        .iter()
        .enumerate()
        .map(|(at, name)| if at == 0 { sp_model::address_path(name) } else { name.clone() })
        .map(|name| normal(&name))
        .filter(|name| !name.is_empty())
        .collect();
    names.dedup();
    names
}

/// The file name a picture or video is known by, for saying it is missing.
fn shown_name(media: &ProMedia) -> String {
    let names = media
        .names
        .iter()
        .enumerate()
        .map(|(at, name)| if at == 0 { sp_model::address_path(name) } else { name.clone() });
    names.map(|name| file_part(&name).to_owned()).find(|name| !name.is_empty()).unwrap_or_default()
}

/// The entry holding a picture or video the song shows: the one with its whole path, else the
/// one whose path ends with the path the song gives (from a known folder, say), else the only
/// one with its file name. `None` when none (or more than one) fits.
fn find(labels: &[Label], media: &ProMedia) -> Option<usize> {
    let names = wanted(media);
    let paths: Vec<String> = labels.iter().map(|label| normal(&label.name)).collect();
    let only = |fits: &dyn Fn(&str, &str) -> bool| {
        for name in &names {
            let mut found = paths.iter().enumerate().filter(|(_, path)| fits(path, name));
            if let (Some((at, _)), None) = (found.next(), found.next()) {
                return Some(at);
            }
        }
        None
    };
    only(&|path, name| path == name)
        .or_else(|| only(&|path, name| path.ends_with(&format!("/{name}"))))
        .or_else(|| only(&|path, name| file_part(path) == file_part(name)))
}

/// Opens a bundle as a zip file, with the place of its ZIP64 end record put right if the record
/// pointing to it has it wrong.
fn archive(path: &Path) -> Result<Zip, NotOpened> {
    let mut file = std::fs::File::open(path).map_err(NotOpened::of_io)?;
    let patch = mended_locator(&mut file).map_err(NotOpened::of_io)?;
    file.seek(SeekFrom::Start(0)).map_err(NotOpened::of_io)?;
    let reader = Mended { inner: std::io::BufReader::new(file), pos: 0, patch };
    zip::ZipArchive::new(reader).map_err(NotOpened::of_zip)
}

const END: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const END64: [u8; 4] = [0x50, 0x4b, 0x06, 0x06];
const LOCATOR: [u8; 4] = [0x50, 0x4b, 0x06, 0x07];

/// Where the record pointing to a ZIP64 end record says it is, and where it really is, when
/// those differ: the place of the eight bytes to put right, and what goes there. `None` for a
/// file that is fine, or isn't a ZIP64 zip file at all.
fn mended_locator(file: &mut (impl Read + Seek)) -> std::io::Result<Option<(u64, [u8; 8])>> {
    let length = file.seek(SeekFrom::End(0))?;
    if length < 22 + 20 + 56 {
        return Ok(None);
    }
    // The end record (22 bytes, and a comment of up to 65,535), the locator (20) and a ZIP64
    // end record (56 at least) are all in the last part of the file.
    let tail_length = length.min(22 + 65_535 + 20 + 56 + 1024);
    let base = length - tail_length;
    file.seek(SeekFrom::Start(base))?;
    let mut tail = vec![0u8; usize::try_from(tail_length).unwrap_or(0)];
    file.read_exact(&mut tail)?;
    let u16_at = |at: usize| u64::from(u16::from_le_bytes([tail[at], tail[at + 1]]));
    let u64_at = |at: usize| u64::from_le_bytes(tail[at..at + 8].try_into().unwrap_or([0; 8]));
    // The end record: the last one whose comment reaches exactly to the end of the file.
    let Some(end) = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&at| tail[at..at + 4] == END && at as u64 + 22 + u16_at(at + 20) == tail_length)
    else {
        return Ok(None);
    };
    let Some(locator) = end.checked_sub(20).filter(|&at| tail[at..at + 4] == LOCATOR) else {
        return Ok(None);
    };
    // A ZIP64 end record ends where its locator starts.
    let ends_at_locator = |at: usize| {
        at + 12 <= locator
            && tail[at..at + 4] == END64
            && (at as u64 + 12).checked_add(u64_at(at + 4)) == Some(locator as u64)
    };
    let stated = u64_at(locator + 8);
    if stated.checked_sub(base).and_then(|at| usize::try_from(at).ok()).is_some_and(ends_at_locator) {
        return Ok(None);
    }
    let found = (0..=locator.saturating_sub(56)).rev().find(|&at| ends_at_locator(at));
    Ok(found.map(|at| (base + locator as u64 + 8, (base + at as u64).to_le_bytes())))
}

/// A file read as it is, except for eight bytes put right (see [`mended_locator`]).
struct Mended<R> {
    inner: R,
    pos: u64,
    patch: Option<(u64, [u8; 8])>,
}

impl<R: Read> Read for Mended<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buf)?;
        if let Some((at, bytes)) = self.patch {
            for (n, byte) in bytes.iter().enumerate() {
                let place = at + n as u64;
                if let Some(into) =
                    place.checked_sub(self.pos).and_then(|i| usize::try_from(i).ok()).filter(|i| *i < read)
                {
                    buf[into] = *byte;
                }
            }
        }
        self.pos += read as u64;
        Ok(read)
    }
}

impl<R: Seek> Seek for Mended<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = self.inner.seek(to)?;
        Ok(self.pos)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use sp_model::pro_example::song_showing;

    use super::*;

    /// A fresh folder under the system temporary folder, removed when dropped.
    pub(crate) struct TempDir(pub(crate) PathBuf);

    impl TempDir {
        pub(crate) fn new(name: &str) -> TempDir {
            let dir = crate::test_folder::folder().join(format!("softpresenter-bundle-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A small picture made for the test: 2 by 2, in four colours.
    fn picture() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]).unwrap();
        writer.finish().unwrap();
        bytes
    }

    /// Writes a zip file of the entries given, by their names exactly as given.
    pub(crate) fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn names_in(path: &Path) -> Vec<String> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        (0..zip.len()).map(|at| String::from_utf8_lossy(zip.by_index(at).unwrap().name_raw()).into_owned()).collect()
    }

    fn files_in(dir: &Path) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(dir).map(|read| read.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        files.sort();
        files
    }

    /// Brings a bundle's first (or only) song's pictures and videos, as for a bundle of one.
    fn bring_first(
        song: &mut Presentation,
        opened: &Opened,
        library: &Path,
        brought: &mut pack::Brought,
        item_for: impl FnMut(&Path, &Staged) -> Option<Uuid>,
    ) -> Vec<String> {
        bring(song, &opened.songs[0].slides, opened, &mut Placed::new(), library, brought, item_for)
    }

    /// The media bin item each slide of a song shows.
    fn shows(song: &Presentation) -> Vec<Option<Uuid>> {
        let slides = song.groups.iter().flat_map(|g| &g.slides);
        slides
            .map(|slide| {
                slide.actions.iter().find_map(|a| match a {
                    ShowAction::Media { id } => Some(*id),
                    _ => None,
                })
            })
            .collect()
    }

    /// Writes a bundle of several songs, laid out as one seen was: the songs side by side,
    /// folders for pictures and PDFs, the pictures named by where they were on the computer
    /// they came from; with a picture two songs show, and entries that don't come in. Titles
    /// and words made up for the test.
    fn several_songs(bundle: &Path) {
        use sp_model::pro_example::titled_song_showing;
        let picture = picture();
        let anchor = titled_song_showing("Anchor Song", &[("file:///Users/Ann/Pictures/Sky.png", "", None)]);
        let lantern = titled_song_showing(
            "Evening Lantern",
            &[("file:///Users/Ann/Pictures/Sky.png", "", None), ("file:///Users/Ann/Movies/Waves.mov", "", Some(true))],
        );
        let dawn = titled_song_showing("Песня рассвета", &[]);
        let file = std::fs::File::create(bundle).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        let entries: [(&str, &[u8]); 10] = [
            ("Evening Lantern (modified).docx.pro", &lantern),
            ("Anchor Song.pro", &anchor),
            ("Media/Sky.png", &picture),
            ("Media/Waves.mov", b"not really a film, but its bytes come across"),
            ("Media/Unused.jpg", &picture),
            ("PDF/Chords.pdf", b"%PDF-1.4 made up"),
            ("Broken.pro", b"not a song document"),
            ("../../Escape.pro", &anchor),
            ("Notes.txt", b"words for the band"),
            ("Песня рассвета Modified.docx.pro", &dawn),
        ];
        for (at, (name, bytes)) in entries.iter().enumerate() {
            if at == 2 {
                zip.add_directory("Media/", options).unwrap();
                zip.add_directory("PDF/", options).unwrap();
            }
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn a_bundle_of_several_songs_brings_each_in_its_order_and_a_shared_picture_once() {
        let dir = TempDir::new("several");
        let bundle = dir.0.join("Service.proBundle");
        several_songs(&bundle);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        // Named by their entries' file names, in the bundle's order; an import's tidying then
        // takes the endings off.
        let titles: Vec<&str> = opened.songs.iter().map(|song| song.song.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Evening Lantern (modified).docx", "Anchor Song", "Песня рассвета Modified.docx"],
            "in the bundle's order"
        );
        let tidied: Vec<String> = opened
            .songs
            .iter()
            .map(|song| sp_model::tidy_song(&song.song, sp_model::TidyOptions::default()).song.title)
            .collect();
        assert_eq!(tidied, ["Evening Lantern (modified)", "Anchor Song", "Песня рассвета Modified"]);
        // The picture both songs show is taken out once.
        let names: Vec<&str> = opened.files.iter().map(|staged| staged.name.as_str()).collect();
        assert_eq!(names, ["Sky.png", "Waves.mov"]);
        let places = |at: usize| opened.songs[at].slides.iter().map(|(_, place)| *place).collect::<Vec<_>>();
        assert_eq!((places(0), places(1), places(2)), (vec![0, 1], vec![0], vec![]));
        assert!(opened.songs.iter().all(|song| song.missing.is_empty()));
        // Nothing left out goes unsaid.
        assert_eq!(opened.left_out.len(), 5, "{:?}", opened.left_out);
        assert_eq!(opened.left_out[0], "Escape.pro (not a plain file in the bundle)");
        assert!(opened.left_out[1].starts_with("Broken.pro (could not be read: "), "{:?}", opened.left_out);
        assert_eq!(
            opened.left_out[2..],
            [
                "Unused.jpg (no song in the bundle shows it)",
                "Chords.pdf (a PDF, which doesn't come in with a bundle's songs)",
                "Notes.txt (not a song, picture or video)"
            ]
        );
        // Brought into the library song by song: each file once, and both songs' slides show
        // the one item made for the picture they share.
        let library = dir.0.join("library");
        let (mut placed, mut brought, mut asked) = (Placed::new(), pack::Brought::default(), Vec::new());
        let mut songs: Vec<Presentation> = opened.songs.iter().map(|song| song.song.clone()).collect();
        for (song, read) in songs.iter_mut().zip(&opened.songs) {
            let failed = bring(song, &read.slides, &opened, &mut placed, &library, &mut brought, |path, staged| {
                asked.push(staged.name.clone());
                let item = Uuid::new_v4();
                assert!(path.starts_with(library.join("Media")));
                Some(item)
            });
            assert!(failed.is_empty());
        }
        assert_eq!(asked, ["Sky.png", "Waves.mov"]);
        assert_eq!((brought.pictures, brought.videos), (1, 1));
        assert_eq!(files_in(&library.join("Media")).len(), 2);
        let (lantern, anchor) = (shows(&songs[0]), shows(&songs[1]));
        assert_eq!(lantern[0], anchor[0], "the shared picture is one media bin item");
        assert!(lantern[1].is_some() && lantern[1] != lantern[0]);
        assert_eq!(shows(&songs[2]), vec![None]);
    }

    /// Small documents that each name one slide over and over would fill the memory together,
    /// each with less than one document may hold.
    #[test]
    fn a_bundles_songs_are_held_to_the_text_their_slides_have_not_to_their_files_alone() {
        use sp_model::pro_example::{cue, field, group};
        let dir = TempDir::new("repeated");
        let words = format!(r"{{\rtf1 {}}}", "a".repeat(1000));
        let song =
            [field(12, &group("g", "", &["a"; 200])), field(13, &cue("a", &[words.as_str()], "", true))].concat();
        let one = song.len() + sp_model::read_pro_document(&song, "x").unwrap().holds;
        let limit = one + one / 2;
        assert!(song.len() * 4 < limit, "the files alone are within it");
        let bundle = dir.0.join("Many.proBundle");
        let entries: Vec<(&str, &[u8])> =
            ["One.pro", "Two.pro", "Three.pro", "Four.pro"].iter().map(|name| (*name, song.as_slice())).collect();
        zip_of(&bundle, &entries);
        let together = Limits { all_songs: limit as u64, ..Limits::NORMAL };
        let opened = open_with(&bundle, &dir.0.join("s"), &together, &|| false).unwrap();
        assert_eq!(opened.songs.len(), 2);
        assert_eq!(opened.left_out.len(), 2, "{:?}", opened.left_out);
    }

    #[test]
    fn a_bundles_songs_are_capped_in_number_and_size_and_said_when_left_out() {
        use sp_model::pro_example::titled_song_showing;
        let dir = TempDir::new("caps");
        let songs: Vec<Vec<u8>> =
            ["One", "Two", "Three", "Four"].iter().map(|title| titled_song_showing(title, &[])).collect();
        let bundle = dir.0.join("Many.proBundle");
        let names = ["One.pro", "Two.pro", "Three.pro", "Four.pro"];
        let entries: Vec<(&str, &[u8])> =
            names.iter().zip(&songs).map(|(name, song)| (*name, song.as_slice())).collect();
        zip_of(&bundle, &entries);
        // More songs than a bundle brings: the first ones, and how many more were left out.
        let two = Limits { songs: 2, ..Limits::NORMAL };
        let opened = open_with(&bundle, &dir.0.join("s1"), &two, &|| false).unwrap();
        assert_eq!(opened.songs.len(), 2);
        assert_eq!(opened.left_out, ["2 more songs (a bundle brings in at most 2 songs)"]);
        // Past the cap on all the songs together, the rest are left out and named.
        let takes = |song: &[u8]| song.len() + sp_model::read_pro_document(song, "x").unwrap().holds;
        let room = (takes(&songs[0]) + takes(&songs[1])) as u64;
        let together = Limits { all_songs: room, ..Limits::NORMAL };
        let opened = open_with(&bundle, &dir.0.join("s2"), &together, &|| false).unwrap();
        let titles: Vec<&str> = opened.songs.iter().map(|song| song.song.title.as_str()).collect();
        assert_eq!(titles, ["One", "Two"]);
        assert_eq!(
            opened.left_out,
            [
                "Three.pro (the bundle's songs are too large together)",
                "Four.pro (the bundle's songs are too large together)"
            ]
        );
        // None that can be read: the bundle is refused, saying why for each.
        let broken = dir.0.join("Broken.proBundle");
        zip_of(&broken, &[("A.pro", b"not a song"), ("B.pro", b"nor this")]);
        let problem = open(&broken, &dir.0.join("s3"), &|| false).unwrap_err().said;
        assert!(problem.starts_with("None of the songs in Broken.proBundle could be read: A.pro (could not be read: "));
        // A bundle of one keeps saying what it said.
        let one = dir.0.join("One.proBundle");
        zip_of(&one, &[("A.pro", b"not a song")]);
        assert!(
            open(&one, &dir.0.join("s4"), &|| false).unwrap_err().said.starts_with("One.proBundle could not be read (")
        );
        let small = Limits { song: 10, ..Limits::NORMAL };
        zip_of(&one, &[("One.pro", &songs[0])]);
        assert_eq!(
            open_with(&one, &dir.0.join("s5"), &small, &|| false).unwrap_err().said,
            "One.proBundle: its song is too large to be a song."
        );
    }

    #[test]
    fn an_exported_bundle_with_whole_paths_brings_its_song_and_pictures() {
        let dir = TempDir::new("exported");
        let picture = picture();
        let song = song_showing(&[
            ("file:///Volumes/Church/Backgrounds/Sky%20Blue.png", "Backgrounds/Sky Blue.png", None),
            ("file:///Volumes/Church/Clips/Waves.mov", "Clips/Waves.mov", Some(true)),
            // A second slide with the same picture: it is taken out once.
            ("file:///Volumes/Church/Backgrounds/Sky%20Blue.png", "Backgrounds/Sky Blue.png", None),
        ]);
        let bundle = dir.0.join("Harbour Lights.proBundle");
        zip_of(
            &bundle,
            &[
                ("/Volumes/Church/Backgrounds/Sky Blue.png", &picture),
                ("/Volumes/Church/Clips/Waves.mov", b"not really a film, but its bytes come across"),
                ("Harbour Lights.pro", &song),
            ],
        );
        assert!(names_in(&bundle)[0].starts_with('/'), "the entry keeps its leading slash");
        let staging = dir.0.join(".opening-pack-1");
        let opened = open(&bundle, &staging, &|| false).unwrap();
        assert_eq!(opened.songs[0].song.title, "Harbour Lights");
        assert_eq!(opened.songs[0].song.slide_count(), 4);
        assert_eq!(opened.files.len(), 2, "{:?}", opened.files);
        assert_eq!(opened.songs[0].slides.len(), 3);
        assert!(opened.songs[0].missing.is_empty() && opened.left_out.is_empty(), "{opened:?}");
        let (sky, waves) = (&opened.files[0], &opened.files[1]);
        assert_eq!((sky.name.as_str(), sky.video), ("Sky Blue.png", false));
        assert_eq!((waves.name.as_str(), waves.video, waves.looping), ("Waves.mov", true, true));
        assert_eq!(std::fs::read(&sky.file).unwrap(), picture);
        // Taken out under names the app made, inside the staging folder.
        for staged in &opened.files {
            assert_eq!(staged.file.parent(), Some(staging.as_path()));
            assert!(Uuid::parse_str(staged.file.file_stem().unwrap().to_str().unwrap()).is_ok());
        }
    }

    #[test]
    fn a_bundle_with_bare_file_names_brings_them_into_the_library_and_the_slides_show_them() {
        let dir = TempDir::new("flat");
        let picture = picture();
        let song = song_showing(&[("Sky.png", "Sky.png", None), ("Sky.png", "Sky.png", None)]);
        let bundle = dir.0.join("Harbour Lights.probundle");
        zip_of(&bundle, &[("Sky.png", &picture), ("Harbour Lights.pro", &song)]);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        assert_eq!((opened.files.len(), opened.songs[0].slides.len()), (1, 2));
        let mut song = opened.songs[0].song.clone();
        // Brought into the library: the picture is moved into its Media folder under a new
        // name, and both slides show the one bin item made for it.
        let library = dir.0.join("library");
        let item = Uuid::new_v4();
        let mut asked = Vec::new();
        let mut brought = pack::Brought::default();
        let failed = bring_first(&mut song, &opened, &library, &mut brought, |path, staged| {
            asked.push((path.to_path_buf(), staged.name.clone()));
            Some(item)
        });
        assert!(failed.is_empty());
        assert_eq!(asked.len(), 1);
        let (placed, shown) = &asked[0];
        assert_eq!(shown, "Sky.png");
        assert_eq!(
            placed,
            &library.join("Media").join("Sky.png"),
            "named as in the bundle, so the bin shows that name"
        );
        assert_eq!(std::fs::read(placed).unwrap(), picture);
        assert!(files_in(&opened.staging).is_empty(), "nothing is left pointing into the staging folder");
        let showing: Vec<Option<Uuid>> = song.groups[0]
            .slides
            .iter()
            .map(|slide| {
                slide.actions.iter().find_map(|a| match a {
                    ShowAction::Media { id } => Some(*id),
                    _ => None,
                })
            })
            .collect();
        assert_eq!(showing, vec![Some(item), Some(item), None]);
        // The same bundle again finds the picture in the library already: nothing is added.
        let again = open(&bundle, &dir.0.join("staging-2"), &|| false).unwrap();
        let mut brought = pack::Brought::default();
        bring_first(&mut again.songs[0].song.clone(), &again, &library, &mut brought, |path, _| {
            assert_eq!(path, placed);
            Some(item)
        });
        assert_eq!((brought.pictures, brought.already), (0, 1));
        assert_eq!(files_in(&library.join("Media")).len(), 1);
        // Another picture by the same name is numbered; the first is not written over.
        let other_sky = dir.0.join("Other Sky.probundle");
        zip_of(
            &other_sky,
            &[("Sky.png", b"another picture's bytes"), ("Harbour Lights.pro", &song_showing(&[("Sky.png", "", None)]))],
        );
        let other = open(&other_sky, &dir.0.join("staging-4"), &|| false).unwrap();
        let mut named = Vec::new();
        bring_first(&mut other.songs[0].song.clone(), &other, &library, &mut pack::Brought::default(), |path, _| {
            named.push(path.to_path_buf());
            Some(item)
        });
        assert_eq!(named, vec![library.join("Media").join("Sky 2.png")]);
        assert_eq!(std::fs::read(library.join("Media").join("Sky.png")).unwrap(), picture);
        // A picture the bin can't read is not left behind in a library it was copied into, and
        // its slides show nothing.
        let other = open(&bundle, &dir.0.join("staging-3"), &|| false).unwrap();
        let fresh = dir.0.join("fresh library");
        let mut brought = pack::Brought::default();
        let mut song = other.songs[0].song.clone();
        let failed = bring_first(&mut song, &other, &fresh, &mut brought, |_, _| None);
        assert_eq!(failed, vec!["Sky.png"]);
        assert_eq!((brought.pictures, files_in(&fresh.join("Media")).len()), (0, 0));
        assert!(song.groups[0].slides.iter().all(|slide| slide.actions.is_empty()));
    }

    #[test]
    fn a_bundle_whose_pictures_are_missing_still_brings_its_words_and_names_what_is_missing() {
        let dir = TempDir::new("missing");
        let song = song_showing(&[
            ("file:///Volumes/Church/Backgrounds/Sky%20Blue.png", "Backgrounds/Sky Blue.png", None),
            ("Clip.mp4", "Clip.mp4", Some(false)),
        ]);
        let bundle = dir.0.join("Harbour Lights.proBundle");
        zip_of(&bundle, &[("Harbour Lights.pro", &song)]);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        assert_eq!(opened.songs[0].song.slide_count(), 3);
        assert!(opened.files.is_empty() && opened.songs[0].slides.is_empty());
        assert_eq!(opened.songs[0].missing, vec!["Sky Blue.png", "Clip.mp4"]);
        // Read for its words alone, it is the same song.
        assert_eq!(read_words(&bundle).unwrap().slide_count(), 3);
        // No song in it at all, or not a zip file: said plainly.
        let empty = dir.0.join("Empty.proBundle");
        zip_of(&empty, &[("Sky.png", &picture())]);
        assert!(open(&empty, &dir.0.join("s2"), &|| false).unwrap_err().said.contains("has no song in it"));
        let text = dir.0.join("Text.proBundle");
        std::fs::write(&text, b"just words").unwrap();
        assert!(open(&text, &dir.0.join("s3"), &|| false).unwrap_err().said.contains("isn't a song bundle"));
    }

    #[test]
    fn a_songs_pictures_marked_on_their_media_items_come_with_it() {
        use sp_model::pro_example::{PICTURE, VIDEO, cue, field, group, item, typed_media_action, video_playing};
        // Some documents mark a picture or video on its media item, not on the action showing
        // it: such a bundle's songs came in with their words and without the pictures behind
        // them.
        let dir = TempDir::new("typed");
        let showing = |id: &str, words: &str, item: Vec<u8>| {
            let mut slide = cue(id, &[words], "", true);
            slide.extend(field(10, &typed_media_action(&item)));
            slide
        };
        let song = [
            field(3, b"Harbour Lights"),
            field(12, &group("g", "Verse 1", &["a", "b"])),
            field(13, &showing("a", r"{\rtf1 Lamp one}", item("Sky.png", PICTURE, &[]))),
            field(13, &showing("b", r"{\rtf1 Lamp two}", item("Waves.mov", VIDEO, &video_playing(true)))),
        ]
        .concat();
        let bundle = dir.0.join("Harbour Lights.proBundle");
        zip_of(&bundle, &[("Sky.png", &picture()), ("Waves.mov", b"made-up bytes"), ("Harbour Lights.pro", &song)]);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        assert_eq!(opened.songs[0].slides.len(), 2, "each slide shows its own");
        let files: Vec<(&str, bool, bool)> =
            opened.files.iter().map(|file| (file.name.as_str(), file.video, file.looping)).collect();
        assert_eq!(files, [("Sky.png", false, false), ("Waves.mov", true, true)]);
        assert!(opened.left_out.is_empty(), "{:?}", opened.left_out);
        assert_eq!(opened.songs[0].song.groups[0].slides[0].text_for(&sp_model::Role::primary()), Some("Lamp one"));
    }

    #[test]
    fn a_picture_filling_a_slide_comes_behind_it_and_a_smaller_one_is_named() {
        use sp_model::pro_example::{PICTURE, filled_element, item, presentation_of, slide_of};
        let dir = TempDir::new("filled");
        let whole = |name: &str| filled_element(&item(name, PICTURE, &[]), Some([-10.0, -5.0, 1940.0, 1090.0]));
        let small = filled_element(&item("Badge.png", PICTURE, &[]), Some([100.0, 100.0, 300.0, 200.0]));
        let size = [1920.0, 1080.0];
        // A song of pictures alone: each filling its slide, one with a smaller one in front.
        let pictures = presentation_of(
            "Harvest Day",
            &[
                ("a", slide_of("a", &[small.clone(), whole("Sky.png")], size, &[])),
                ("b", slide_of("b", &[whole("Sea.png")], size, &[])),
            ],
        );
        // And one with only the smaller one: no song comes of it.
        let badge = presentation_of("Badge Only", &[("a", slide_of("a", &[small], size, &[]))]);
        let bundle = dir.0.join("Harvest Day.proBundle");
        let picture = picture();
        zip_of(
            &bundle,
            &[
                ("Sky.png", &picture),
                ("Sea.png", &picture),
                ("Badge.png", &picture),
                ("Harvest Day.pro", &pictures),
                ("Badge Only.pro", &badge),
            ],
        );
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        assert_eq!(opened.songs.len(), 1);
        assert_eq!(opened.songs[0].slides.len(), 2, "each slide shows the picture filling it, behind it");
        let names: Vec<&str> = opened.files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["Sky.png", "Sea.png"]);
        let said = opened.left_out.join("; ");
        assert!(said.contains("Harvest Day: 1 picture, video or web page in a box"), "{said}");
        assert!(said.contains("Badge Only.pro"), "the song of a small picture alone is named: {said}");
        assert!(said.contains("Badge.png (no song in the bundle shows it)"), "{said}");
    }

    #[test]
    fn a_bundles_slide_with_a_further_text_box_is_to_be_checked_and_its_second_picture_is_named() {
        use sp_model::pro_example::{PICTURE, cue_showing, field, group, item, text_box, typed_media_action};
        let dir = TempDir::new("further");
        let words = [text_box(r"{\rtf1 \fs80 Brilla}"), text_box(r"{\rtf1 \fs40 Sung by the choir}")].concat();
        // A second slide action adds its boxes to the slide's.
        let more = field(23, &field(2, &field(1, &words)));
        let shown = |name: &str| typed_media_action(&item(name, PICTURE, &[]));
        let slide = cue_showing("a", r"{\rtf1 \fs90 Shine on}", &[more, shown("Sky.png"), shown("Sea.png")]);
        let song = [field(3, b"Harbour"), field(12, &group("g", "", &["a"])), field(13, &slide)].concat();
        let bundle = dir.0.join("Harbour.proBundle");
        zip_of(&bundle, &[("Sky.png", &picture()), ("Sea.png", &picture()), ("Harbour.pro", &song)]);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        let slide = &opened.songs[0].song.groups[0].slides[0];
        assert_eq!(slide.objects.last().and_then(|o| o.as_text()), Some("Sung by the choir"));
        assert_eq!(slide.check.as_deref(), Some("1 more text box came in at its own place"));
        let said = opened.left_out.join("; ");
        assert!(said.contains("Harbour: 1 picture, video or web page in a box"), "{said}");
    }

    #[test]
    fn a_file_copied_into_the_library_is_left_as_it_was_and_a_link_is_never_copied() {
        let dir = TempDir::new("copy");
        let (from, media) = (dir.0.join("Sky.png"), dir.0.join("Media"));
        std::fs::write(&from, picture()).unwrap();
        // A copy a quit left part written is taken away as the next import starts.
        std::fs::create_dir_all(&media).unwrap();
        let leftover = media.join(format!(".{}.copying", Uuid::new_v4()));
        std::fs::write(&leftover, b"cut sh").unwrap();
        std::fs::write(media.join(".notes.copying"), b"not one of the app's").unwrap();
        let now = std::time::SystemTime::now();
        tidy_copying(&media, now - std::time::Duration::from_secs(60));
        assert!(leftover.is_file(), "one written since the start stays");
        tidy_copying(&media, now + std::time::Duration::from_secs(60));
        assert_eq!(files_in(&media), vec![media.join(".notes.copying")], "only the app's leftovers go");
        std::fs::remove_file(media.join(".notes.copying")).unwrap();
        let mut brought = pack::Brought::default();
        brought.copy_left = Some(10 * 1024 * 1024);
        let copy = place_file(&from, "Sky.png", false, &media, &mut brought, Placing::Copy).unwrap();
        assert_eq!(copy, media.join("Sky.png"));
        assert_eq!(std::fs::read(&copy).unwrap(), picture());
        assert_eq!(std::fs::read(&from).unwrap(), picture(), "the original is where it was, as it was");
        assert_eq!(files_in(&media), vec![media.join("Sky.png")], "and nothing part written is left");
        assert_eq!(brought.pictures, 1);
        assert_eq!(
            brought.copy_left,
            Some(10 * 1024 * 1024 - picture().len() as u64),
            "counted against the import's most"
        );
        // Again: the same contents are there, so nothing is copied.
        assert_eq!(place_file(&from, "Sky.png", false, &media, &mut brought, Placing::Copy), Some(copy));
        assert_eq!(brought.already, 1);
        #[cfg(unix)]
        {
            let key = dir.0.join("key");
            std::fs::write(&key, b"made up, and private").unwrap();
            let link = dir.0.join("Song.png");
            std::os::unix::fs::symlink(&key, &link).unwrap();
            assert_eq!(place_file(&link, "Song.png", false, &media, &mut brought, Placing::Copy), None);
            assert_eq!(files_in(&media).len(), 1, "nothing copied through a link");
        }
        // Past what an import may copy in all: not copied, and said to be why.
        let other = dir.0.join("Sea.png");
        std::fs::write(&other, b"another picture's bytes, longer than what is left").unwrap();
        let mut nearly_full = pack::Brought::default();
        nearly_full.copy_left = Some(8);
        assert_eq!(place_file(&other, "Sea.png", false, &media, &mut nearly_full, Placing::Copy), None);
        assert!(nearly_full.over_the_total);
        assert_eq!(files_in(&media).len(), 1, "nothing copied, nothing left part written");
    }

    /// A disk with this much free.
    fn free(bytes: u64) -> impl Fn(&Path) -> Option<u64> {
        move |_| Some(bytes)
    }

    #[test]
    fn a_watched_copy_is_whole_and_leaves_the_original() {
        let dir = TempDir::new("watched");
        let (from, media) = (dir.0.join("Sky.PNG"), dir.0.join("Media"));
        std::fs::write(&from, picture()).unwrap();
        let watch = Watch::default();
        let made = copy_watched(&from, &media, None, &watch, 100, &free(1_000_000)).unwrap();
        assert_eq!(made.path(), media.join("Sky.png"));
        assert!(made.keep());
        drop(made);
        assert_eq!(files_in(&media), vec![media.join("Sky.png")], "kept, and nothing part written beside it");
        assert_eq!(std::fs::read(media.join("Sky.png")).unwrap(), picture());
        assert_eq!(std::fs::read(&from).unwrap(), picture(), "the original is where it was, as it was");
        assert!(watch.seen().is_some() && watch.unanswered().is_none());
        // The same picture once more, for another item: a file of its own. One nothing came to show goes again.
        let twin = copy_watched(&from, &media, watch.seen(), &Watch::default(), 100, &free(1_000_000)).unwrap();
        assert_eq!(twin.path(), media.join("Sky 2.png"));
        drop(twin);
        assert_eq!(files_in(&media), vec![media.join("Sky.png")]);
        // One that isn't as it was when it was added: still being written, or another stick's.
        std::fs::write(&from, b"another picture").unwrap();
        let copied = copy_watched(&from, &media, watch.seen(), &Watch::default(), 100, &free(1_000_000));
        assert!(matches!(copied, Err(NotCopied::Another(now)) if now.size == 15), "{copied:?}");
        assert_eq!(files_in(&media), vec![media.join("Sky.png")]);
        // The clock change moves the times of a FAT stick's files by an hour.
        let (one, hour) = (FileMark { size: 7, changed: 8_000_000 }, 60 * 60 * 1000);
        assert!(one.same(FileMark { changed: one.changed - hour, ..one }));
        assert!(!one.same(FileMark { changed: one.changed + 2000, ..one }) && !one.same(FileMark { size: 8, ..one }));
    }

    /// The copy of a file from last year is as old as the file, so that the bin takes it for the same one.
    #[test]
    fn a_watched_copy_keeps_the_time_its_file_was_changed() {
        use crate::media_check::Stamp;
        let dir = TempDir::new("dated");
        let (from, media) = (dir.0.join("Sky.png"), dir.0.join("Media"));
        std::fs::write(&from, picture()).unwrap();
        let last_year = std::time::SystemTime::now() - Duration::from_secs(365 * 24 * 60 * 60);
        std::fs::File::options().write(true).open(&from).unwrap().set_modified(last_year).unwrap();
        let made = copy_watched(&from, &media, None, &Watch::default(), 100, &free(1_000_000)).unwrap();
        let (original, copy) = (Stamp::of(&from).unwrap(), Stamp::of(made.path()).unwrap());
        assert!(copy.same_file(original), "{copy:?} for {original:?}");
    }

    /// One that grows while it is held (still being written) has changed: it isn't taken for gone.
    #[test]
    fn a_held_copy_sees_that_its_file_grows() {
        let dir = TempDir::new("held-grows");
        let (from, media, watch) = (dir.0.join("Sky.png"), dir.0.join("Media"), Watch::default());
        std::fs::write(&from, picture()).unwrap();
        watch.hold(true);
        std::thread::scope(|scope| {
            let copy = scope.spawn(|| copy_watched(&from, &media, None, &watch, 100, &free(1_000_000)));
            while watch.seen().is_none() {
                std::thread::yield_now();
            }
            std::fs::write(&from, [picture(), picture()].concat()).unwrap();
            assert!(matches!(copy.join().unwrap(), Err(NotCopied::Another(_))));
        });
        assert!(!media.exists());
    }

    /// One held from the start (a video is on) writes nothing, and sees all the same that its drive goes.
    #[test]
    fn a_held_copy_sees_that_its_drive_is_taken_out() {
        let dir = TempDir::new("held-gone");
        let (from, media, watch) = (dir.0.join("Sky.png"), dir.0.join("Media"), Watch::default());
        std::fs::write(&from, picture()).unwrap();
        watch.hold(true);
        std::thread::scope(|scope| {
            let copy = scope.spawn(|| copy_watched(&from, &media, None, &watch, 100, &free(1_000_000)));
            while watch.seen().is_none() {
                std::thread::yield_now();
            }
            assert!(!media.exists());
            std::fs::remove_file(&from).unwrap();
            assert!(matches!(copy.join().unwrap(), Err(NotCopied::Gone)));
        });
        assert!(!media.exists());
    }

    #[test]
    fn a_watched_copy_keeps_room_on_the_disk_and_follows_no_link() {
        let dir = TempDir::new("room");
        let (from, media) = (dir.0.join("Sky.png"), dir.0.join("Media"));
        std::fs::write(&from, vec![7u8; 1000]).unwrap();
        let copy = |from: &Path, free: &dyn Fn(&Path) -> Option<u64>| {
            copy_watched(from, &media, None, &Watch::default(), 500, free).map(|_| ())
        };
        assert_eq!(copy(&from, &free(1499)), Err(NotCopied::NoRoom { needed: 1000, free: 1499, kept: 500 }));
        assert!(files_in(&media).is_empty());
        // Enough as it began, and something else has filled the disk since.
        let looks = std::cell::Cell::new(0);
        let filling = |_: &Path| {
            looks.set(looks.get() + 1);
            Some(if looks.get() == 1 { 1_000_000 } else { 499 })
        };
        assert_eq!(copy(&from, &filling), Err(NotCopied::NoRoom { needed: 1000, free: 499, kept: 500 }));
        assert!(files_in(&media).is_empty(), "nothing part written is left");
        assert_eq!(copy(&dir.0.join("Nowhere.png"), &free(1_000_000)), Err(NotCopied::Gone));
        assert_eq!(copy(&dir.0, &free(1_000_000)), Err(NotCopied::NoPlainFile));
        #[cfg(unix)]
        {
            let link = dir.0.join("Link.png");
            std::os::unix::fs::symlink(&from, &link).unwrap();
            assert_eq!(copy(&link, &free(1_000_000)), Err(NotCopied::NoPlainFile));
            assert!(files_in(&media).is_empty(), "nothing copied through a link");
        }
    }

    /// A copy held (a video plays) reads nothing more until it is let go, and is whole then; a held one
    /// told to stop stops.
    #[test]
    fn a_held_copy_reads_nothing_until_it_is_let_go() {
        /// Four pieces; has the copy held once two are read, and says so.
        struct Holds<'a>(&'a Watch, usize, std::sync::mpsc::Sender<()>);
        impl Read for Holds<'_> {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                assert!(!self.0.told.lock().unwrap().hold, "read while held");
                self.1 += 1;
                if self.1 > 4 {
                    return Ok(0);
                }
                into.fill(1);
                if self.1 == 2 {
                    self.0.hold(true);
                    self.2.send(()).unwrap();
                }
                Ok(into.len())
            }
        }
        let dir = TempDir::new("held");
        let (from, size) = (dir.0.join("Loop.mp4"), 4 * PIECE as u64);
        for stop in [false, true] {
            let (watch, (held, is_held)) = (Watch::default(), std::sync::mpsc::channel());
            let copied = std::thread::scope(|scope| {
                let (watch, from, dir) = (&watch, &from, dir.0.as_path());
                let copy =
                    scope.spawn(move || write_watched(&mut Holds(watch, 0, held), size, from, dir, watch, &|| Ok(())));
                is_held.recv().unwrap();
                assert_eq!(files_in(dir).len(), 1, "what is written stays while it is held");
                if stop {
                    watch.stop()
                } else {
                    watch.hold(false)
                }
                copy.join().unwrap()
            });
            if stop {
                assert_eq!(copied, Err(NotCopied::Stopped));
                assert!(files_in(&dir.0).is_empty());
            } else {
                let written = copied.unwrap();
                assert_eq!(std::fs::metadata(&written).unwrap().len(), size);
                std::fs::remove_file(written).unwrap();
            }
        }
    }

    #[test]
    fn a_watched_copy_cut_short_leaves_nothing() {
        /// Gives some of a file, then what a drive taken out gives.
        struct Pulled(usize);
        impl Read for Pulled {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                if self.0 == 0 {
                    return Err(std::io::Error::other("Device not configured"));
                }
                self.0 -= 1;
                into.fill(1);
                Ok(into.len())
            }
        }
        let dir = TempDir::new("pulled");
        let gone = dir.0.join("Gone.mp4");
        let watch = Watch::default();
        let size = 4 * PIECE as u64;
        let copied = write_watched(&mut Pulled(2), size, &gone, &dir.0, &watch, &|| Ok(()));
        assert_eq!(copied, Err(NotCopied::Gone));
        assert!(files_in(&dir.0).is_empty(), "{:?}", files_in(&dir.0));
        // Cut shorter than it said it was: it is being written, or was cut.
        let copied = write_watched(&mut &b"short"[..], 100, &gone, &dir.0, &Watch::default(), &|| Ok(()));
        assert_eq!(copied, Err(NotCopied::Changed));
        // Told to stop.
        watch.stop();
        let copied = write_watched(&mut Pulled(9), size, &gone, &dir.0, &watch, &|| Ok(()));
        assert_eq!(copied, Err(NotCopied::Stopped));
        assert!(files_in(&dir.0).is_empty(), "{:?}", files_in(&dir.0));
    }

    #[test]
    fn names_that_climb_out_and_entries_too_large_are_left_out_and_nothing_lands_outside() {
        let dir = TempDir::new("hostile");
        let inside = dir.0.join("inside");
        std::fs::create_dir_all(&inside).unwrap();
        let picture = picture();
        let song = song_showing(&[
            ("../../escaped.png", "../../escaped.png", None),
            ("/tmp/../../escaped2.png", "", None),
            ("Big.png", "Big.png", None),
            ("Fine.png", "Fine.png", None),
        ]);
        let bundle = dir.0.join("Harbour Lights.proBundle");
        let big = vec![7u8; 5000];
        zip_of(
            &bundle,
            &[
                ("../../escaped.png", &picture),
                ("/tmp/../../escaped2.png", &picture),
                ("__MACOSX/._Fine.png", b"finder's extra"),
                ("Big.png", &big),
                ("Fine.png", &picture),
                ("Harbour Lights.pro", &song),
            ],
        );
        let staging = inside.join("staging");
        let limits = Limits { picture: 1000, ..Limits::NORMAL };
        let opened = open_with(&bundle, &staging, &limits, &|| false).unwrap();
        assert_eq!(opened.files.len(), 1, "only the fine picture comes out: {opened:?}");
        assert_eq!(opened.files[0].name, "Fine.png");
        let left: Vec<&str> = opened.left_out.iter().map(String::as_str).collect();
        assert_eq!(
            left,
            [
                "escaped.png (not a plain file in the bundle)",
                "escaped2.png (not a plain file in the bundle)",
                "Big.png (too large)"
            ]
        );
        assert_eq!(opened.songs[0].missing, vec!["escaped.png", "escaped2.png"]);
        // On the disk: only the staging folder, holding only the fine picture.
        assert_eq!(files_in(&inside), vec![staging.clone()]);
        assert_eq!(files_in(&staging).len(), 1);
        assert_eq!(files_in(&dir.0).len(), 2, "the bundle and the folder: {:?}", files_in(&dir.0));
        assert!(!dir.0.parent().unwrap().join("escaped.png").exists());
        // A song itself larger than its cap is refused.
        let small = Limits { song: 10, ..Limits::NORMAL };
        assert!(open_with(&bundle, &dir.0.join("s2"), &small, &|| false).unwrap_err().said.contains("too large"));
        // So is a bundle of more entries than a bundle has.
        let few = Limits { entries: 3, ..Limits::NORMAL };
        assert!(open_with(&bundle, &dir.0.join("s3"), &few, &|| false).unwrap_err().said.contains("too many files"));
    }

    /// Stop is heard between a bundle's songs, between its files and in the middle of one.
    #[test]
    fn a_bundle_stopped_part_way_brings_nothing_and_leaves_no_file() {
        let dir = TempDir::new("stopped");
        let bundle = dir.0.join("Many.proBundle");
        let song = song_showing(&[("Sky.png", "Sky.png", None)]);
        zip_of(&bundle, &[("Sky.png", &picture()), ("One.pro", &song), ("Two.pro", &song)]);
        let mut whole = 0;
        for after in 0..50 {
            let asked = std::cell::Cell::new(0);
            let until = || asked.replace(asked.get() + 1) >= after;
            let staging = dir.0.join(format!("s{after}"));
            match open_with(&bundle, &staging, &Limits::NORMAL, &until) {
                Ok(opened) => {
                    assert_eq!((opened.songs.len(), opened.files.len()), (2, 1));
                    whole += 1;
                }
                // Asked twice for the songs and once before the file: from there it is in the file.
                Err(_) if after == 3 => assert!(files_in(&staging).is_empty(), "{:?}", files_in(&staging)),
                Err(_) => assert!(after < 49, "it is never asked so often"),
            }
        }
        assert!(whole > 0);
    }

    #[test]
    fn a_picture_is_found_by_its_path_from_a_known_folder_or_a_name_only_one_entry_has() {
        let labels = |names: &[&str]| -> Vec<Label> {
            names.iter().enumerate().map(|(at, name)| Label { at, name: (*name).to_owned(), size: 1 }).collect()
        };
        let media = |address: &str, local: &str| ProMedia {
            names: vec![address.to_owned(), local.to_owned(), String::new()],
            ..ProMedia::default()
        };
        let entries = labels(&["/Volumes/A/Media/Sky.png", "/Volumes/B/Other/Sky.png", "C:\\Shows\\Media\\Sea.JPG"]);
        // The whole path, whatever slashes and case.
        assert_eq!(find(&entries, &media("file:///Volumes/B/Other/Sky.png", "")), Some(1));
        assert_eq!(find(&entries, &media("file:///C:/Shows/Media/sea.jpg", "")), Some(2));
        // Moved: the path from a known folder still fits only one.
        assert_eq!(find(&entries, &media("file:///Users/Gone/Media/Sky.png", "A/Media/Sky.png")), Some(0));
        // Only a file name, which two entries have: neither is guessed at.
        assert_eq!(find(&entries, &media("Sky.png", "Sky.png")), None);
        assert_eq!(find(&entries, &media("Sea.jpg", "")), Some(2));
        assert_eq!(
            sp_model::address_path("file://localhost/Volumes/A/Two%20Words%E2%80%94Dash.png"),
            "/Volumes/A/Two Words\u{2014}Dash.png"
        );
        assert_eq!(sp_model::address_path("Sky%20.png"), "Sky%20.png", "a bare name is not an address");
    }

    /// What is said of a bundle that can't be opened, and what the log adds.
    fn refused(path: &Path, staging: &Path) -> (String, String) {
        let refused = open(path, staging, &|| false).unwrap_err();
        (refused.said, refused.cause.unwrap_or_default())
    }

    #[test]
    fn a_bundle_that_is_not_there_is_not_said_to_be_no_bundle() {
        let dir = TempDir::new("not-there");
        let missing = dir.0.join("Gone.proBundle");
        let (said, cause) = refused(&missing, &dir.0.join("s"));
        assert!(!said.contains("isn't a song bundle"), "{said}");
        assert!(said.contains("Gone.proBundle couldn't be opened"), "{said}");
        assert!(cause.contains("os error 2"), "the log has the system's reason: {cause}");
        let words = read_words(&missing).unwrap_err();
        assert!(!words.contains("isn't a song bundle") && words.contains("couldn't be opened"), "{words}");
        assert!(!dir.0.join("s").exists(), "nothing was made for it");
    }

    #[cfg(unix)]
    #[test]
    fn a_bundle_the_system_wont_open_is_not_said_to_be_no_bundle() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("closed");
        let closed = dir.0.join("Closed.proBundle");
        zip_of(&closed, &[("Harbour Lights.pro", &song_showing(&[]))]);
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root opens anything: nothing to see then.
        if std::fs::File::open(&closed).is_ok() {
            return;
        }
        let (said, cause) = refused(&closed, &dir.0.join("s"));
        assert!(!said.contains("isn't a song bundle"), "{said}");
        assert!(said.contains("Closed.proBundle couldn't be opened"), "{said}");
        assert!(cause.contains("os error 13"), "the log has the system's reason: {cause}");
        let words = read_words(&closed).unwrap_err();
        assert!(!words.contains("isn't a song bundle") && words.contains("couldn't be opened"), "{words}");
    }

    #[test]
    fn a_file_that_is_no_zip_file_is_still_said_to_be_no_bundle() {
        let dir = TempDir::new("garbage");
        // Bytes of no format, the same each run.
        let noise: Vec<u8> = (0..6000u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        for length in [0, 5, 200, 6000] {
            let garbage = dir.0.join(format!("Noise {length}.proBundle"));
            std::fs::write(&garbage, &noise[..length]).unwrap();
            let (said, _) = refused(&garbage, &dir.0.join("s"));
            assert!(said.contains(&format!("Noise {length}.proBundle isn't a song bundle")), "{said}");
            assert!(read_words(&garbage).unwrap_err().contains("isn't a song bundle"));
        }
        // A zip file cut short is one too.
        let whole = dir.0.join("Whole.proBundle");
        zip_of(&whole, &[("Harbour Lights.pro", &song_showing(&[]))]);
        let bytes = std::fs::read(&whole).unwrap();
        let cut = dir.0.join("Cut.proBundle");
        std::fs::write(&cut, &bytes[..bytes.len() - 30]).unwrap();
        assert!(refused(&cut, &dir.0.join("s")).0.contains("Cut.proBundle isn't a song bundle"));
    }

    /// A zip file written by hand in the shape of a bundle that was once refused: deflated
    /// songs, then empty `Media/` and `PDF/` folders; every entry says its name is UTF-8 (flag
    /// 0x0800) and that it was made on MS-DOS by version 2.0 (0x0014); no extra fields, no
    /// comment, no ZIP64.
    fn zip_with_utf8_flags_and_folders(songs: &[(&str, &[u8])]) -> Vec<u8> {
        let folders: [(&str, &[u8]); 2] = [("Media/", &[]), ("PDF/", &[])];
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, bytes) in songs.iter().chain(&folders) {
            let folder = name.ends_with('/');
            let mut crc = flate2::Crc::new();
            crc.update(bytes);
            let packed = if folder {
                Vec::new()
            } else {
                let mut deflate = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                deflate.write_all(bytes).unwrap();
                deflate.finish().unwrap()
            };
            let offset = out.len() as u32;
            let common = |out: &mut Vec<u8>| {
                out.extend(20u16.to_le_bytes()); // version needed
                out.extend(0x0800u16.to_le_bytes()); // flags: the name is UTF-8
                out.extend(if folder { 0u16 } else { 8u16 }.to_le_bytes()); // stored, or deflated
                out.extend([0u8; 4]); // time and date
                out.extend(crc.sum().to_le_bytes());
                out.extend((packed.len() as u32).to_le_bytes());
                out.extend((bytes.len() as u32).to_le_bytes());
                out.extend((name.len() as u16).to_le_bytes());
                out.extend(0u16.to_le_bytes()); // no extra field
            };
            out.extend([0x50, 0x4b, 0x03, 0x04]);
            common(&mut out);
            out.extend(name.as_bytes());
            out.extend(&packed);
            central.extend([0x50, 0x4b, 0x01, 0x02]);
            central.extend(0x0014u16.to_le_bytes()); // made by: MS-DOS, version 2.0
            common(&mut central);
            central.extend([0u8; 6]); // comment length, disk, internal attributes
            central.extend(if folder { 0x10u32 } else { 0 }.to_le_bytes()); // MS-DOS attributes
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let (central_at, count) = (out.len() as u32, (songs.len() + folders.len()) as u16);
        out.extend(&central);
        out.extend(END);
        out.extend([0u8; 4]); // this disk, the disk with the directory
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(central_at.to_le_bytes());
        out.extend(0u16.to_le_bytes()); // no comment
        out
    }

    #[test]
    fn a_bundle_with_utf8_flags_ms_dos_headers_and_empty_folders_brings_every_song() {
        let dir = TempDir::new("flags");
        let song = song_showing(&[]);
        let names = ["Harbour Lights", "Пример песни", "Quiet River", "Lantern Road"];
        let files: Vec<String> = names.iter().map(|name| format!("{name}.pro")).collect();
        let entries: Vec<(&str, &[u8])> = files.iter().map(|file| (file.as_str(), song.as_slice())).collect();
        let bundle = dir.0.join("Sunday.proBundle");
        std::fs::write(&bundle, zip_with_utf8_flags_and_folders(&entries)).unwrap();
        // The shape is what it is meant to be: a plain zip reader sees six entries.
        assert_eq!(names_in(&bundle).len(), names.len() + 2);
        let opened = open(&bundle, &dir.0.join("staging"), &|| false).unwrap();
        let titles: Vec<&str> = opened.songs.iter().map(|song| song.song.title.as_str()).collect();
        assert_eq!(titles, names);
        assert!(opened.left_out.is_empty(), "{:?}", opened.left_out);
        assert_eq!(read_words(&bundle).unwrap().title, "Harbour Lights");
    }

    /// A zip file with a ZIP64 end, written by hand: stored entries, the central directory,
    /// the ZIP64 end record, the locator (saying the end record is `shift` bytes from where it
    /// is) and the end record.
    fn zip64_of(entries: &[(&str, &[u8])], shift: i64) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, bytes) in entries {
            let mut crc = flate2::Crc::new();
            crc.update(bytes);
            let (crc, size, offset) = (crc.sum(), bytes.len() as u32, out.len() as u32);
            let common = |out: &mut Vec<u8>| {
                out.extend(20u16.to_le_bytes()); // version needed
                out.extend(0u16.to_le_bytes()); // flags
                out.extend(0u16.to_le_bytes()); // stored
                out.extend([0u8; 4]); // time and date
                out.extend(crc.to_le_bytes());
                out.extend(size.to_le_bytes());
                out.extend(size.to_le_bytes());
                out.extend((name.len() as u16).to_le_bytes());
                out.extend(0u16.to_le_bytes()); // no extra field
            };
            out.extend([0x50, 0x4b, 0x03, 0x04]);
            common(&mut out);
            out.extend(name.as_bytes());
            out.extend(*bytes);
            central.extend([0x50, 0x4b, 0x01, 0x02]);
            central.extend(45u16.to_le_bytes()); // made by
            common(&mut central);
            central.extend([0u8; 8]); // comment length, disk, internal and external attributes
            central.extend([0u8; 2]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let (central_at, count) = (out.len() as u64, entries.len() as u64);
        out.extend(&central);
        let end64_at = out.len() as u64;
        out.extend(END64);
        out.extend(44u64.to_le_bytes());
        out.extend(45u16.to_le_bytes());
        out.extend(45u16.to_le_bytes());
        out.extend([0u8; 8]); // this disk, the disk with the directory
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend((central.len() as u64).to_le_bytes());
        out.extend(central_at.to_le_bytes());
        out.extend(LOCATOR);
        out.extend(0u32.to_le_bytes());
        out.extend(end64_at.wrapping_add_signed(shift).to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(END);
        out.extend([0u8; 4]);
        out.extend([0xff; 4]); // entries: see the ZIP64 end
        out.extend([0xff; 8]); // directory size and place: see the ZIP64 end
        out.extend(0u16.to_le_bytes());
        out
    }

    #[test]
    fn a_zip64_end_record_put_in_the_wrong_place_is_found_either_way() {
        let dir = TempDir::new("zip64");
        let picture = picture();
        let song = song_showing(&[("Sky.png", "Sky.png", None)]);
        let entries: [(&str, &[u8]); 2] = [("Sky.png", &picture), ("Harbour Lights.pro", &song)];
        let read_all = |bytes: &[u8]| -> Result<Vec<Vec<u8>>, String> {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
            (0..zip.len())
                .map(|at| {
                    let mut out = Vec::new();
                    zip.by_index(at).map_err(|e| e.to_string())?.read_to_end(&mut out).map_err(|e| e.to_string())?;
                    Ok(out)
                })
                .collect()
        };
        // Written right, the zip reader reads it, and nothing needs putting right.
        let right = zip64_of(&entries, 0);
        assert_eq!(read_all(&right).unwrap(), vec![picture.clone(), song.clone()]);
        assert_eq!(mended_locator(&mut std::io::Cursor::new(&right)).unwrap(), None);
        for shift in [98, -98] {
            let wrong = zip64_of(&entries, shift);
            assert_ne!(
                read_all(&wrong).ok(),
                Some(vec![picture.clone(), song.clone()]),
                "a plain zip reader can't read it {shift} out"
            );
            let bundle = dir.0.join(format!("Shifted {shift}.proBundle"));
            std::fs::write(&bundle, &wrong).unwrap();
            let opened = open(&bundle, &dir.0.join(format!("staging {shift}")), &|| false).unwrap();
            assert_eq!(opened.songs[0].song.title, "Harbour Lights");
            assert_eq!(std::fs::read(&opened.files[0].file).unwrap(), picture);
        }
    }
}
