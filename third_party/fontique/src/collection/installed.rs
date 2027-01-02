// SoftPresenter: added.

//! The names of the faces in folders of font files, kept in a small file between starts.
//!
//! Reading them takes some hundreds of files opened and a few reads in each: some 50 ms where they are
//! at hand, but many seconds on a hard disk just switched on. So what was read is kept, and used again
//! for each file whose size and time of change are still the same: Windows says those with the folder's
//! list, without opening the file. What isn't kept yet is read for as long as the caller waits. If not every
//! file is at least begun by then, no names are learnt this time (and never later, so that no words change
//! their looks while they are shown), and [`keep_face_names`] reads the rest in peace for the next start.
//!
//! All of it is done on threads of its own, which the caller doesn't wait for past its time: a file may be
//! a link to a computer that is switched off, and opening it then takes as long as the system likes.

use super::faces::{Face, names};
use super::{FontInfo, NameId, SourceKind, String, Vec};
use crate::charmap::CharmapIndex;
use crate::font::{face_count, info_data, table_data};
use crate::{FontStyle, FontWeight, FontWidth, SourceId, SourceInfo};
use core::sync::atomic::{AtomicUsize, Ordering};
use hashbrown::{HashMap, HashSet};
use read_fonts::{FontData, FontRead as _, FontRef, tables::name::Name};
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// A font file as the folder lists it: read again when either changes.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Listed {
    path: PathBuf,
    size: u64,
    /// In nanoseconds since 1970.
    changed: u128,
}

/// The faces of each file looked at: none for one that is no font.
type Known = HashMap<Listed, Vec<Face>>;

/// What came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Learnt {
    /// Whether every file was looked at, so that the names are known.
    pub all: bool,
    /// How many files were opened for it, or begun to be.
    pub opened: usize,
}

/// How far a caller goes for the names of font files not kept yet.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    /// It waits until then; for ever if there is none.
    pub until: Option<Instant>,
    /// At most this many files are opened.
    pub files: usize,
}

impl Limit {
    /// Every file, however long it takes.
    pub const NONE: Self = Self { until: None, files: usize::MAX };

    /// The next thing told, unless the time is over or nobody is left to tell.
    fn wait<T>(self, told: &Receiver<T>) -> Option<T> {
        let Some(until) = self.until else { return told.recv().ok() };
        told.recv_timeout(until.checked_duration_since(Instant::now())?).ok()
    }
}

/// Does some work on a thread nobody waits for. (If it can't be started, what it was to tell never comes.)
fn aside(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("font names".into()).spawn(work);
}

/// What is kept in the file of these folders' font files, and the files that aren't in it.
fn kept_of(folders: &[PathBuf], keep: Option<&Path>) -> (Known, Vec<Listed>) {
    let listed = list(folders);
    let mut known = keep.and_then(|keep| kept(&fs::read_to_string(keep).ok()?)).unwrap_or_default();
    known.retain(|file, _| listed.contains(file));
    let new = listed.into_iter().filter(|file| !known.contains_key(file)).collect();
    (known, new)
}

/// The faces of all font files in these folders. Those not in the file `keep` yet are read, by some
/// threads, within `limit`; none come of it unless all are at least begun. One that can't be read now, or
/// hasn't come back when the time is over, is passed over this time and not kept, so the next start tries
/// it again.
pub(super) fn faces_in(folders: &[PathBuf], keep: Option<&Path>, limit: Limit) -> (Vec<Face>, Learnt) {
    let nothing = (Vec::new(), Learnt { all: folders.is_empty(), opened: 0 });
    if folders.is_empty() {
        return nothing;
    }
    let (tell, told) = channel();
    let (of, kept_in) = (folders.to_vec(), keep.map(Path::to_path_buf));
    aside(move || {
        if let Some(keep) = &kept_in {
            clear_half_written(keep);
        }
        let _ = tell.send(kept_of(&of, kept_in.as_deref()));
    });
    let Some((mut known, new)) = limit.wait(&told) else { return nothing };
    let new: Arc<[Listed]> = new.into();
    let most = new.len().min(limit.files);
    // Each thread takes the next file nobody has, so one that is stuck holds no other file.
    let next = Arc::new(AtomicUsize::new(0));
    let threads = std::thread::available_parallelism().map_or(1, usize::from).clamp(2, 8);
    let (tell, told) = channel();
    for _ in 0..threads.min(most) {
        let (new, next, tell) = (new.clone(), next.clone(), tell.clone());
        aside(move || {
            while let Some(file) = new[..most].get(next.fetch_add(1, Ordering::Relaxed)) {
                let _ = tell.send((file.clone(), in_file(&file.path)));
            }
        });
    }
    drop(tell);
    let mut read: Vec<(Listed, Option<Vec<Face>>)> = core::iter::from_fn(|| limit.wait(&told)).collect();
    // From here on none is begun.
    let opened = next.swap(most, Ordering::Relaxed).min(most);
    read.extend(told.try_iter());
    let all_back = read.len() == opened;
    let before = known.len();
    known.extend(read.into_iter().filter_map(|(file, faces)| Some((file, faces?))));
    if let Some(keep) = keep
        && known.len() > before
    {
        save(keep, &known);
    }
    let all_begun = opened == new.len();
    let mut faces: Vec<(PathBuf, Face)> = Vec::new();
    if all_begun {
        // In the same order each time the program starts: by family, then file.
        for (file, its) in known {
            faces.extend(its.into_iter().map(|face| (file.path.clone(), face)));
        }
        faces.sort_by(|(a, x), (b, y)| (&x.family, a, x.font.index()).cmp(&(&y.family, b, y.font.index())));
    }
    (faces.into_iter().map(|(_, face)| face).collect(), Learnt { all: all_begun && all_back, opened })
}

/// Reads the font files in these folders that aren't in the file `keep` yet, one after another, for the
/// next start; asks `go_on` before each, and once it says no, reads and writes nothing more. What is read
/// is put in the file every so often, so that a program soon ended gets further each time.
pub fn keep_face_names(folders: &[PathBuf], keep: &Path, go_on: &dyn Fn() -> bool) {
    const TOGETHER: usize = 50;
    let (mut known, new) = kept_of(folders, Some(keep));
    for files in new.chunks(TOGETHER) {
        for file in files {
            if !go_on() {
                return;
            }
            if let Some(faces) = in_file(&file.path) {
                known.insert(file.clone(), faces);
            }
        }
        save(keep, &known);
    }
}

/// The folders fonts are installed in on Windows, for every user and for this one.
#[cfg(windows)]
pub fn font_folders() -> Vec<PathBuf> {
    let places = [("WINDIR", "Fonts"), ("LOCALAPPDATA", "Microsoft\\Windows\\Fonts")];
    places.iter().filter_map(|(of, fonts)| Some(Path::new(&std::env::var_os(of)?).join(fonts))).collect()
}

fn list(folders: &[PathBuf]) -> HashSet<Listed> {
    let entries = folders.iter().filter_map(|folder| fs::read_dir(folder).ok()).flatten().flatten();
    entries
        .filter_map(|entry| {
            // (On Windows this comes with the list: the file isn't opened.)
            let about = entry.metadata().ok().filter(|about| !about.is_dir())?;
            let changed = about.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
            Some(Listed { path: entry.path(), size: about.len(), changed })
        })
        .collect()
}

/// A font file, whether reading it has failed, and how many bytes more are read of it: then it is as if it
/// ended. (A damaged file may have any number of faces share one large table.)
struct Reading {
    file: fs::File,
    failed: bool,
    left: u64,
}

impl Reading {
    fn note<T>(&mut self, came: io::Result<T>) -> io::Result<T> {
        self.failed |= came.as_ref().is_err_and(|error| error.kind() != io::ErrorKind::Interrupted);
        came
    }
}

impl io::Read for Reading {
    fn read(&mut self, part: &mut [u8]) -> io::Result<usize> {
        let most = usize::try_from(self.left).map_or(part.len(), |left| left.min(part.len()));
        let came = self.file.read(&mut part[..most]);
        self.left -= came.as_ref().map_or(0, |read| *read as u64);
        self.note(came)
    }
}

impl io::Seek for Reading {
    fn seek(&mut self, to: io::SeekFrom) -> io::Result<u64> {
        let came = io::Seek::seek(&mut self.file, to);
        self.note(came)
    }
}

/// The faces of one font file that have one weight each: none if it is something else, and `None` if it
/// couldn't be opened or read now (another program has it, the disk fails): that says nothing about it.
/// Only the few tables needed are read. (Mapping each file as `scan.rs` does took ten times as long on
/// a PC, and so did having DirectWrite make every face.)
fn in_file(path: &Path) -> Option<Vec<Face>> {
    /// Read of any file, besides twice its size.
    const ALWAYS: u64 = 64 * 1024 * 1024;
    let file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut file = Reading { file, failed: false, left: size.saturating_mul(2).saturating_add(ALWAYS) };
    let faces = faces_of(&mut file, size, path);
    (!file.failed).then_some(faces)
}

fn faces_of(file: &mut Reading, size: u64, path: &Path) -> Vec<Face> {
    let mut head = [0; 12];
    if file.read_exact(&mut head).is_err() {
        return Vec::new();
    }
    let source = SourceInfo::new(SourceId::new(), SourceKind::Path(path.into()));
    let face = |index| {
        let table = table_data(file, index, b"name")?;
        let ids = [NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME, NameId::FULL_NAME];
        let [families, old_families, full_names] = names(&Name::read(FontData::new(&table)).ok()?, ids);
        let family = families.first().or(old_families.first())?.clone();
        let data = info_data(file, index)?;
        let font = FontInfo::from_font_ref(&FontRef::from_index(&data, index).ok()?, source.clone(), index)?;
        Some(Face { family, old_families, full_names, font })
    };
    // (A damaged face is passed over: the ones after it may be whole.)
    (0..face_count(&head, size)).filter_map(face).filter(|face| face.font.axes().is_empty()).collect()
}

/// The first line of the file: another one, and all is read again. (1 kept no face after a damaged one.)
const KIND: &str = "SoftPresenter font names 2";
/// Between the names of one kind.
const AND: char = '\u{1f}';

/// The end of a file half written, after the number of the program writing it.
const HALF: &str = ".new";

/// Writes what is known, whole or not at all: beside its place first, in a file of this program's own (two
/// may be running), then moved there.
fn save(keep: &Path, known: &Known) {
    let new = keep.with_extension(alloc::format!("{}{HALF}", std::process::id()));
    let made = keep.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(&new, written(known)));
    if made.and_then(|()| fs::rename(&new, keep)).is_err() {
        let _ = fs::remove_file(&new);
    }
}

/// Clears away what programs ended while they wrote in [`save`] left beside `keep`. Writing takes a moment,
/// so a file changed in the last hour may be another running program's and stays; nor would that program
/// lose more than this once of keeping.
fn clear_half_written(keep: &Path) {
    const OLD: Duration = Duration::from_secs(60 * 60);
    let Some((folder, stem)) = keep.parent().zip(keep.file_stem().and_then(|stem| stem.to_str())) else { return };
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let number = name.to_str().and_then(|name| name.strip_prefix(stem)?.strip_prefix('.')?.strip_suffix(HALF));
        let ours = number.is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
        // (Said of the entry itself: a link is no file.)
        let old = |about: fs::Metadata| {
            about.is_file() && about.modified().is_ok_and(|changed| changed.elapsed().is_ok_and(|since| since > OLD))
        };
        if ours && entry.metadata().is_ok_and(old) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn written(known: &Known) -> String {
    use core::fmt::Write as _;
    let mut text = String::new();
    for (file, faces) in known {
        // (One whose name can't be written as text is read each time.)
        let Some(path) = file.path.to_str().filter(|path| !path.contains(char::is_control)) else { continue };
        let _ = writeln!(text, "file\t{}\t{}\t{path}", file.size, file.changed);
        for Face { family, old_families, full_names, font } in faces {
            let (style, angle) = match font.style() {
                FontStyle::Normal => ("upright", None),
                FontStyle::Italic => ("italic", None),
                FontStyle::Oblique(angle) => ("oblique", angle),
            };
            let angle = angle.map_or(String::new(), |angle| alloc::format!("{angle}"));
            let (weight, width) = (font.weight().value(), font.width().ratio());
            let (letters, symbol, roman) = font.charmap_index().parts();
            let _ = write!(text, "face\t{}\t{weight}\t{width}\t{style}\t{angle}\t{letters}\t{symbol}\t{roman}", font.index());
            for names in [core::slice::from_ref(family), old_families, full_names] {
                let clean: Vec<&str> =
                    names.iter().map(String::as_str).filter(|name| !name.contains(char::is_control)).collect();
                let _ = write!(text, "\t{}", clean.join("\u{1f}"));
            }
            text.push('\n');
        }
    }
    alloc::format!("{KIND}\n{:016x}\n{text}", sum(&text))
}

/// What a kept file says; `None` if it is damaged or of another kind.
fn kept(text: &str) -> Option<Known> {
    let (said, text) = text.strip_prefix(KIND)?.strip_prefix('\n')?.split_once('\n')?;
    if u64::from_str_radix(said, 16).ok()? != sum(text) {
        return None;
    }
    let mut known = Known::default();
    let mut file: Option<(Listed, SourceInfo)> = None;
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["file", size, changed, path] => {
                let listed = Listed { path: path.into(), size: size.parse().ok()?, changed: changed.parse().ok()? };
                known.insert(listed.clone(), Vec::new());
                file = Some((listed, SourceInfo::new(SourceId::new(), SourceKind::Path(Path::new(path).into()))));
            }
            ["face", index, weight, width, style, angle, letters, symbol, roman, family, old, full] => {
                let (listed, source) = file.as_ref()?;
                let style = match *style {
                    "upright" => FontStyle::Normal,
                    "italic" => FontStyle::Italic,
                    "oblique" if angle.is_empty() => FontStyle::Oblique(None),
                    "oblique" => FontStyle::Oblique(Some(angle.parse().ok()?)),
                    _ => return None,
                };
                let letters =
                    CharmapIndex::from_parts(letters.parse().ok()?, symbol.parse().ok()?, roman.parse().ok()?);
                let (weight, width) = (FontWeight::new(weight.parse().ok()?), FontWidth::from_ratio(width.parse().ok()?));
                let font = FontInfo::of_one_weight(source.clone(), index.parse().ok()?, (width, style, weight), letters);
                let names = |names: &str| names.split(AND).filter(|name| !name.is_empty()).map(String::from).collect();
                known.get_mut(listed)?.push(Face {
                    family: (*family).into(),
                    old_families: names(old),
                    full_names: names(full),
                    font,
                });
            }
            _ => return None,
        }
    }
    Some(known)
}

/// Tells a damaged file from a whole one (FNV-1a).
fn sum(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |sum, byte| (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}
