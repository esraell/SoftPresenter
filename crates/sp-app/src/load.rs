//! Loading songs from files: SoftPresenter's own, and songs imported from text, lyric, ChordPro,
//! rich-text, Word and OpenLyrics files.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::i18n::{t, tf};
use sp_model::bounded_zip::{ZipLimits, ZipRefusal};
use sp_model::{
    LARGEST_PRO_FILE, Presentation, Reason, SongTextMode, decode_text, from_json, import_song_text, rtf_to_text,
};

mod reasons;
mod song_key;
pub use reasons::{Why, said_words, words as reason_words};
#[cfg_attr(not(test), expect(dead_code, reason = "the import's list of readers takes it up next"))]
pub mod json_project;
#[cfg_attr(not(test), expect(dead_code, reason = "the import's list of readers takes it up next"))]
pub mod json_show;
pub mod library;
mod library_folder;
pub mod marked_library;
#[cfg_attr(not(test), expect(dead_code, reason = "the import's list of readers takes it up next"))]
pub mod marked_song;
pub mod openlyrics;
pub mod pro_library;
pub mod section_library;
#[cfg_attr(not(test), expect(dead_code, reason = "the import's list of readers takes it up next"))]
pub mod service_database;
pub mod song_pair;
pub mod verse_library;
pub(crate) use library_folder::add as add_left;
pub use song_key::{Bin, Files, import_key};
pub(crate) use song_key::{Lookup, Marks, has_words};

/// The song shown when the program is started without any files.
pub const SAMPLE_SONG: &str = include_str!("../../../samples/sample-song.txt");

/// A song and the file it came from, so edits can be saved back.
pub struct Loaded {
    pub song: Presentation,
    pub path: PathBuf,
    /// How its file was as it was read (`outside::stamp_of`), for a song of the library
    /// (`song_pack::SongFiles::songs`), so the start doesn't ask the system about each file again. `None`
    /// from [`load_songs`], whose song may be saved to another file than the one read.
    pub stamp: Option<crate::outside::Stamp>,
    /// Startup repaired references in the title or slide text, so the song needs saving.
    pub repaired_lyrics: bool,
}

/// A song file of the library that couldn't be read at start. It stays listed ("can't be
/// read"), with why, and is never dropped or written over: its id is kept from its file's name
/// (the library names each file by its song's id) or what of its text can be read, so an
/// import of the same song never makes a second copy, and libraries and playlists that name it
/// keep naming it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreadable {
    pub path: PathBuf,
    /// Its title as far as its text says one, else its file's name.
    pub title: String,
    /// Its song's id, when its file's name or its text gives one.
    pub id: Option<sp_model::Uuid>,
    /// Why it couldn't be read, in the language set.
    pub reason: String,
}

impl Unreadable {
    /// What can be found of a song file that couldn't be read: its title and id from what of
    /// its text is JSON (a song from a newer version, say), else from its file's name.
    pub fn of(path: &Path, reason: String) -> Unreadable {
        let text = crate::whole_file::read_text_most(path, crate::whole_file::largest_song()).ok();
        let json: Option<serde_json::Value> = text.and_then(|text| serde_json::from_str(&text).ok());
        let said = |key: &str| json.as_ref().and_then(|json| json.get(key)?.as_str().map(str::trim).map(str::to_owned));
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let id = sp_model::Uuid::parse_str(&stem)
            .ok()
            .or_else(|| said("id").and_then(|id| sp_model::Uuid::parse_str(&id).ok()));
        let title = said("title").filter(|title| !title.is_empty()).unwrap_or(stem);
        Unreadable { path: path.to_owned(), title, id, reason }
    }

    /// The key libraries and playlists know it by (its id), when it has one.
    pub fn key(&self) -> Option<String> {
        self.id.map(|id| id.to_string())
    }

    /// What the window says of it: its title, and why it can't be read.
    pub fn why(&self) -> String {
        tf(
            "notices.songs.unreadable_why",
            "{title} can't be read: {reason}",
            &[("title", &crate::i18n::quoted(&self.title)), ("reason", &self.reason)],
        )
    }
}

/// The notice that song files of the library can't be read: how many, and each with why (the
/// first few). Nothing when all could be read.
pub fn unreadable_told(unreadable: &[Unreadable]) -> Option<String> {
    const NAMED: usize = 5;
    if unreadable.is_empty() {
        return None;
    }
    let mut list: Vec<String> = unreadable.iter().take(NAMED).map(Unreadable::why).collect();
    if unreadable.len() > NAMED {
        list.push("\u{2026}".to_owned());
    }
    Some(crate::i18n::tn(
        "notices.songs.unreadable",
        unreadable.len() as u64,
        "{n} presentation can't be read and stays in the library, marked as can't be read: {list}",
        "{n} presentations can't be read and stay in the library, marked as can't be read: {list}",
        &[("list", &list.join("; "))],
    ))
}

/// A library of fewer files than twice this is read on the calling thread alone; a larger one by
/// a thread for each this many files, up to [`library_readers`]' limit. A song file takes some
/// 0.2 ms to read on a slow PC (9,894 in 1,967 ms), so each thread has at least some 13 ms of
/// work there, far more than starting it costs.
const FILES_PER_READER: usize = 64;

/// How many threads read a library of `files` song files at start: one, the calling thread, for
/// a small one, else a thread for each [`FILES_PER_READER`] files, as many as the computer has
/// processors for, from 2 to 8 (as a deck's pages are drawn).
fn library_readers(files: usize) -> usize {
    let most = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(2, 8);
    (files / FILES_PER_READER).clamp(1, most)
}

/// Reads the library's own song files, every one of `files` through `read`: the songs, and each
/// file that couldn't be read, with why (never left out unsaid). A large library's files are read
/// and taken apart by several threads at once ([`library_readers`]); what comes back is what
/// reading them one after another gives, in the same order, with the same words. The threads only
/// read the files and take them apart; every word (why a file can't be read) is made here, on the
/// calling thread, in the files' order, in the language set for this thread.
pub(crate) fn read_files<F: Sync, T: Send>(
    files: &[F],
    path: impl Fn(&F) -> &PathBuf,
    read: impl Fn(&F) -> Result<T, NotRead> + Sync,
) -> (Vec<T>, Vec<Unreadable>) {
    read_by(files, library_readers(files.len()), path, read)
}

/// [`read_files`] by `readers` threads.
fn read_by<F: Sync, T: Send>(
    files: &[F],
    readers: usize,
    path: impl Fn(&F) -> &PathBuf,
    read: impl Fn(&F) -> Result<T, NotRead> + Sync,
) -> (Vec<T>, Vec<Unreadable>) {
    let mut songs = Vec::new();
    let mut unreadable = Vec::new();
    for (file, read) in files.iter().zip(in_order(files, readers, read)) {
        match read {
            Ok(song) => songs.push(song),
            Err(reason) => unreadable.push(Unreadable::of(path(file), reason.words())),
        }
    }
    (songs, unreadable)
}

/// `each` of every item, in the items' order, by as many threads as read a library of that size.
pub(crate) fn by_readers<I: Sync, R: Send>(items: &[I], each: impl Fn(&I) -> R + Sync) -> Vec<R> {
    in_order(items, library_readers(items.len()), each)
}

/// `each` of every item, in the items' order, by up to `threads` threads at once. The items are
/// cut into that many runs, one after another; the calling thread takes the first run itself,
/// so with one thread nothing is started and the items are taken one after another, here. A
/// thread that can't be started leaves its run to the calling thread. A panic in any run is the
/// caller's, with its own words, once every thread has stopped: nothing is given back of a part.
fn in_order<I: Sync, R: Send>(items: &[I], threads: usize, each: impl Fn(&I) -> R + Sync) -> Vec<R> {
    let each = &each;
    let take = move |run: &[I]| run.iter().map(each).collect::<Vec<R>>();
    let mut runs = items.chunks(items.len().div_ceil(threads.max(1)).max(1));
    let first = runs.next().unwrap_or_default();
    std::thread::scope(|scope| {
        let others: Vec<_> = runs
            .map(|run| {
                std::thread::Builder::new()
                    .name("library reader".to_owned())
                    .spawn_scoped(scope, move || take(run))
                    .map_err(|_| run)
            })
            .collect();
        let mut all = take(first);
        for other in others {
            match other {
                Ok(thread) => match thread.join() {
                    Ok(taken) => all.extend(taken),
                    Err(panic) => std::panic::resume_unwind(panic),
                },
                Err(run) => all.extend(take(run)),
            }
        }
        all
    })
}

/// The extension of SoftPresenter's own song file.
pub const SONG_EXTENSION: &str = "sppres";
/// The extension songs were saved with before the project was renamed; they still open, and
/// are saved again under the same name.
pub const OLD_SONG_EXTENSION: &str = "pcpres";

/// Endings of text files read as songs: plain text, lyric files and ChordPro.
pub const TEXT_ENDINGS: [&str; 6] = ["txt", "text", "cho", "chordpro", "chopro", "crd"];
/// Endings of documents read as songs through macOS's own text converter. Not web pages: the
/// converter may fetch what a page links to from the internet.
pub const DOCUMENT_ENDINGS: [&str; 3] = ["doc", "docx", "odt"];
/// Rich text, read by SoftPresenter itself.
pub const RICH_TEXT_ENDING: &str = "rtf";
/// The documents ProPresenter 7 saves songs in.
pub const PRO_ENDING: &str = "pro";
/// The bundles it exports a song in, with the pictures and videos the song shows (see
/// `bundle.rs`).
pub const BUNDLE_ENDING: &str = crate::bundle::ENDING;
/// SoftProjector's songbooks: its own database, or a songbook exported from it. Both are
/// SQLite files holding many songs.
pub const SONGBOOK_ENDINGS: [&str; 2] = ["sps", "sqlite"];
/// A song library kept as a pair of files ([`song_pair`]). Other programs' databases end so too,
/// so it is only among a file window's endings: which file it is goes by its whole name.
pub const SONG_PAIR_ENDING: &str = "db";
/// Quelea's song packs: a zip with a file for each song ([`section_library`]).
pub const SONG_PACK_ENDING: &str = "qsp";
/// Songbooks are passed around zipped; a zip is one when it holds a songbook.
pub const SONGBOOK_ZIP_ENDING: &str = "zip";
/// A song file is a few kilobytes; anything far bigger is not one, and isn't read into memory.
const LARGEST_SONG_FILE: u64 = 4 * 1024 * 1024;
/// One of SoftPresenter's own from outside the library may be larger, as its text is laid out to be read.
/// (The library's own: `whole_file::LARGEST_SONG`.)
const LARGEST_OWN_FROM_OUTSIDE: u64 = 4 * LARGEST_SONG_FILE;

/// Whether an import takes this file of a library's folder by itself, so that the library's reader
/// leaves it to that. One only in the cloud (`cloud`) isn't opened: its name says it.
fn is_taken_by_itself(path: &Path, cloud: bool) -> bool {
    is_importable_by_ending(path)
        || is_song_file(path)
        || (!cloud && std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) && is_importable(path))
}

/// True for a file SoftPresenter can import as a song (besides its own song files). An OpenLyrics
/// file is told by what it holds, not by its `.xml` ending alone (see [`openlyrics::is_openlyrics`]).
pub fn is_importable(path: &Path) -> bool {
    is_importable_by_ending(path) || is_songbook_zip(path) || openlyrics::is_openlyrics(path)
}

fn is_importable_by_ending(path: &Path) -> bool {
    TEXT_ENDINGS
        .iter()
        .chain(&DOCUMENT_ENDINGS)
        .chain(&[RICH_TEXT_ENDING, PRO_ENDING, BUNDLE_ENDING])
        .chain(&SONGBOOK_ENDINGS)
        .any(|ending| has_extension(path, ending))
        || song_pair::is_one(path)
        || section_library::is_named(path)
}

/// True for a name with an ending songs come in: only what a `.zip` or an `.xml` holds says
/// whether it does ([`is_importable`]).
pub fn has_song_ending(path: &Path) -> bool {
    is_importable_by_ending(path)
        || is_song_file(path)
        || has_extension(path, SONGBOOK_ZIP_ENDING)
        || has_extension(path, openlyrics::ENDING)
}

/// True for a file of many songs: a SoftProjector database or songbook, a zip holding some, one of
/// the two files of a song library kept as a pair ([`song_pair`]), a song pack, or a folder that is
/// one library and is read as a whole ([`library::is_whole`]).
pub fn is_songbook(path: &Path) -> bool {
    is_songbook_file(path)
        || is_songbook_zip(path)
        || song_pair::is_one(path)
        || section_library::is_named(path)
        || library::is_whole(path)
}

/// True for a name with a songbook's own ending.
fn is_songbook_file(path: &Path) -> bool {
    SONGBOOK_ENDINGS.iter().any(|ending| has_extension(path, ending))
}

/// True for a zip that lists a songbook among its files. Only files ending `.zip` are opened,
/// and only their list of names is read.
fn is_songbook_zip(path: &Path) -> bool {
    has_extension(path, SONGBOOK_ZIP_ENDING) && songbooks_in_zip(path).is_some_and(|(_, books)| !books.is_empty())
}

/// How much is read of a zip that may hold songbooks: the largest songbooks there are unpack to
/// four megabytes, and a church's whole database to a few dozen.
const SONGBOOK_ZIP: ZipLimits =
    ZipLimits { file: 256 * 1024 * 1024, entry: 256 * 1024 * 1024, unpacked: 256 * 1024 * 1024, entries: 2000 };

/// A name inside a zip, as it was written: UTF-8 when its bytes are that, else the zip's own
/// old encoding (code page 437), in which every byte is a letter or sign.
fn zip_entry_name(raw: &[u8]) -> String {
    /// The upper half of code page 437.
    const UPPER: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
    match std::str::from_utf8(raw) {
        Ok(name) => name.to_owned(),
        Err(_) => raw
            .iter()
            .map(|byte| match byte.checked_sub(0x80) {
                Some(upper) => UPPER.chars().nth(usize::from(upper)).unwrap_or(char::REPLACEMENT_CHARACTER),
                None => char::from(*byte),
            })
            .collect(),
    }
}

/// True for a name inside a zip that is a songbook's: a file with a songbook's ending, not a
/// hidden one, and not one of the shadow files a Mac adds to a zip.
fn is_songbook_entry(name: &str) -> bool {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    !file.starts_with('.') && !name.starts_with("__MACOSX/") && is_songbook_file(Path::new(file))
}

/// A zip open for reading.
type ZipFile = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

/// The songbooks a zip holds: each one's place in the zip and its name. `None` when the file
/// isn't a zip SoftPresenter looks into (too large, too many entries, damaged, or entries
/// sharing their bytes), an empty list when it holds no songbook. Only the zip's list of names
/// is read.
fn songbooks_in_zip(path: &Path) -> Option<(ZipFile, Vec<(usize, String)>)> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > SONGBOOK_ZIP.file {
        return None;
    }
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    if zip.len() > SONGBOOK_ZIP.entries || zip.has_overlapping_files().unwrap_or(true) {
        return None;
    }
    let books = (0..zip.len())
        .filter_map(|at| {
            let entry = zip.by_index_raw(at).ok()?;
            let name = zip_entry_name(entry.name_raw());
            (!entry.is_dir() && is_songbook_entry(&name)).then_some((at, name))
        })
        .collect();
    Some((zip, books))
}

/// The songs of every songbook in a zip (the songbooks SoftProjector offers for download come
/// zipped), handed to `each`. The zip is read with limits and nothing is unpacked to disk; a
/// songbook in it that can't be read is said, and the others still come in.
fn import_zipped_songbooks(
    path: &Path,
    name: &str,
    until: &dyn Fn() -> bool,
    each: EachSong,
) -> Result<Vec<Caution>, Refused> {
    let not_songbook = || Refused {
        said: tf(
            "notices.import.zip_no_songbook",
            "{name} has no SoftProjector songbook in it that SoftPresenter can read.",
            &[("name", name)],
        ),
        why: Why::NoSongbookInZip,
    };
    let (mut zip, books) = songbooks_in_zip(path).filter(|(_, books)| !books.is_empty()).ok_or_else(not_songbook)?;
    let (mut came, mut cautions) = (0, Vec::new());
    // The reason the first songbook in it that couldn't be read gave.
    let mut first_why = None;
    let mut room = SONGBOOK_ZIP.unpacked;
    for (at, entry) in books {
        if until() {
            break;
        }
        let file = entry.rsplit(['/', '\\']).next().unwrap_or(&entry);
        let inside = tf("notices.import.inside_zip", "{file} in {name}", &[("file", file), ("name", name)]);
        let read = match sp_model::bounded_zip::read_entry(&mut zip, at, room.min(SONGBOOK_ZIP.entry)) {
            Ok(bytes) => {
                room -= bytes.len() as u64;
                songbook_songs(std::io::Cursor::new(bytes), &inside, until, &mut *each, &mut cautions)
            }
            Err(ZipRefusal::UnpacksTooMuch) => Err(Refused {
                said: tf(
                    "notices.import.zip_too_much",
                    "{name} unpacks to more than any songbook, so it wasn't read.",
                    &[("name", &inside)],
                ),
                why: Why::ZipTooMuch,
            }),
            Err(_) => Err(Refused {
                said: tf(
                    "notices.import.unreadable",
                    "{name} could not be read ({error}).",
                    &[("name", &inside), ("error", &Why::ZipDamaged.words())],
                ),
                why: Why::ZipDamaged,
            }),
        };
        match read {
            Ok(given) => came += given,
            Err(refused) => {
                first_why.get_or_insert(refused.why);
                cautions.push(Caution { short: refused.said.clone(), said: refused.said, whole_file: false });
            }
        }
    }
    // Nothing came in: what went wrong is the answer.
    if let (0, Some(why)) = (came, first_why) {
        let said: Vec<String> = cautions.into_iter().map(|caution| caution.said).collect();
        return Err(Refused { said: said.join(" "), why });
    }
    Ok(cautions)
}

/// What the operator should know of a file of many songs that gave songs: the sentence an import
/// says, which names the file, and a short one for a row that names it already (Settings ›
/// Song files' Find, under the row).
#[derive(Clone, Debug, PartialEq)]
pub struct Caution {
    pub said: String,
    pub short: String,
    /// It is about the whole file, not one songbook in it (copied while SoftProjector had it
    /// open): a row for each of the file's songbooks says it once, on the first.
    pub whole_file: bool,
}

/// Where each song made of a file of many songs goes, with the name of its songbook.
type EachSong<'a> = &'a mut dyn FnMut(Presentation, Option<String>);

/// Why a file of many songs gave none: the sentence an import says of it, which names the
/// file, and the reason alone, for a place that names the file already (Settings › Song files'
/// "Couldn't be read: {why}"), kept as what it is until it is said.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub said: String,
    pub why: Why,
}

/// What a file of many songs gave: each song with the name of its songbook, and anything the
/// operator should know about what came in.
pub struct Songbook {
    pub songs: Vec<(Presentation, Option<String>)>,
    pub cautions: Vec<String>,
}

/// Every song in a SoftProjector database or exported songbook, each with the name of its
/// songbook. The two keep songs differently: the database has a `Songbooks` table and each
/// song names its songbook; an exported songbook has one `SongBook` row (its title) and its
/// songs. Both are SQLite files, which SoftPresenter reads itself (`sp_model::sqlite_read`), the
/// same way on every system, and never writes.
pub fn import_songbook(path: &Path) -> Result<Songbook, String> {
    read_songbook_file(path).map_err(|refused| refused.said)
}

/// The same, with the reason alone when it gives no songs (see [`Refused`]).
pub fn read_songbook_file(path: &Path) -> Result<Songbook, Refused> {
    let mut songs = Vec::new();
    let cautions = read_songbook_file_each(path, &|| false, &mut |song, book| songs.push((song, book)))?;
    Ok(Songbook { songs, cautions: cautions.into_iter().map(|caution| caution.said).collect() })
}

/// The same, each song handed to `each` as it is made, so the songs are never all held at once
/// (Settings › Song files' Find counts them so); what the operator should know of it, after.
/// Once `until` says to stop, it gives only part of the file.
pub fn read_songbook_file_each(path: &Path, until: &dyn Fn() -> bool, each: EachSong) -> Result<Vec<Caution>, Refused> {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if has_extension(path, SONGBOOK_ZIP_ENDING) {
        return import_zipped_songbooks(path, &name, until, each);
    }
    let readers = library::by_hand(path);
    if !readers.is_empty() {
        return song_pair::import_all(path, &readers, until, each);
    }
    let file = std::fs::File::open(path).map_err(|e| Refused {
        said: tf(
            "notices.import.not_found",
            "{name} could not be found ({error}).",
            &[("name", &name), ("error", &e.to_string())],
        ),
        why: Why::System(e.to_string()),
    })?;
    let mut cautions = Vec::new();
    songbook_songs(file, &name, until, each, &mut cautions)?;
    cautions.extend(unsaved_changes(path, &name));
    Ok(cautions)
}

/// The songs of one songbook, as presentations, handed to `each` one by one; how many.
/// `name` is the file's, for what is said of it, and anything the operator should know of it
/// goes into `cautions`. Each song is made into a presentation only while `until` says to go on.
fn songbook_songs<R: std::io::Read + std::io::Seek>(
    source: R,
    name: &str,
    until: &dyn Fn() -> bool,
    each: EachSong,
    cautions: &mut Vec<Caution>,
) -> Result<usize, Refused> {
    use sp_model::SongbookProblem;
    let read = sp_model::read_songbook_whole(source).map_err(|problem| match problem {
        SongbookProblem::NotSongbook => Refused {
            said: tf(
                "notices.import.not_songbook",
                "{name} isn't a SoftProjector songbook SoftPresenter can read.",
                &[("name", name)],
            ),
            why: Why::NotSongbook,
        },
        SongbookProblem::NoSongs => Refused {
            said: tf("notices.import.no_songs", "{name} has no songs in it.", &[("name", name)]),
            why: Why::NoSongs,
        },
        SongbookProblem::Unreadable(reason) => {
            let why = Why::Reader(reason);
            Refused {
                said: tf(
                    "notices.import.unreadable",
                    "{name} could not be read ({error}).",
                    &[("name", name), ("error", &why.words())],
                ),
                why,
            }
        }
    })?;
    // A text songbook that ends part way through a song was cut short as it was copied or
    // downloaded: that song is left out, and those after it are missing.
    if read.cut_short {
        cautions.push(Caution {
            said: tf(
                "notices.import.songbook_cut_short",
                "{name} ends part way through a song, as a file cut short while it was copied or downloaded does: that song was left out, and any after it are missing.",
                &[("name", name)],
            ),
            short: t(
                "settings.find.caution.cut_short",
                "Cut short when it was copied or downloaded: its last songs are missing",
            )
            .to_owned(),
            whole_file: false,
        });
    }
    let mut given = 0;
    for song in read.songs {
        if until() {
            break;
        }
        let mut made = sp_model::from_softprojector(song.number, &song.title, &song.words, &song.music, &song.text);
        made.name_chorus_after(&crate::home::chorus_after_name());
        if made.slide_count() > 0 {
            each(made, song.book);
            given += 1;
        }
    }
    Ok(given)
}

/// A database copied while the program that keeps it had it open may have changes waiting in
/// a file beside it ([`song_pair::has_changes_waiting`]). Only the database itself is read, so the
/// operator is told its latest changes may be missing.
fn unsaved_changes(path: &Path, name: &str) -> Option<Caution> {
    song_pair::has_changes_waiting(path).then(|| Caution {
        said: tf(
            "notices.import.songbook_unsaved",
            "{name} was still open in SoftProjector when it was copied, so its latest changes may be missing. Close SoftProjector and import it again to be sure.",
            &[("name", name)],
        ),
        short: t(
            "settings.find.caution.unsaved",
            "Copied while it was open in SoftProjector: its latest changes may be missing",
        )
        .to_owned(),
        whole_file: true,
    })
}

/// The files to import for the paths given, each with the library it goes into. A file goes
/// into no particular library; a folder's songs go into a library named after it, and the songs
/// in each folder inside it into a library named after that one (so a folder of libraries
/// comes across as those libraries). A folder that is a library as a whole, or one in it, is one
/// of the files, and so is what lies beside the library in it: its reader reads it
/// ([`library::whole_kinds`]). Hidden files and folders are passed
/// over; files are taken in name order.
pub fn files_to_import(paths: &[PathBuf]) -> Vec<(PathBuf, Option<String>)> {
    crate::bringing::window_reads("a folder looked through for songs");
    let name_of = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let hidden = |path: &Path| name_of(path).is_some_and(|n| n.starts_with('.'));
    let listed = |folder: &Path| {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)
            .map(|read| read.filter_map(Result::ok).map(|entry| entry.path()).filter(|p| !hidden(p)).collect())
            .unwrap_or_default();
        entries.sort();
        entries
    };
    let wanted = |path: &Path| path.is_file() && (is_importable(path) || is_song_file(path));
    // ("Data" and "Songs" say nothing of whose they are: the folder they are in does.)
    let whose = |folder: &Path| {
        let above = || folder.parent().and_then(name_of);
        let name = name_of(folder);
        name.filter(|name| !crate::find_songs::says_nothing(name)).or_else(above).or_else(|| name_of(folder))
    };
    // What is in a folder, but for what its libraries have: they are one of the files. With the name of
    // the library that it goes into.
    let mut claimed = library::Claimed::default();
    let mut files: Vec<(PathBuf, Option<String>)> = Vec::new();
    let mut inside_of = |folder: &Path, files: &mut Vec<(PathBuf, Option<String>)>| {
        let real = library::real(folder);
        let kinds = library::whole_kinds(&real);
        let name = if kinds.is_empty() { name_of(folder) } else { whose(folder) };
        let kinds = claimed.new_kinds(&real, kinds);
        claimed.add(&real, &kinds);
        let mut inside = listed(&real);
        inside.retain(|entry| !claimed.has(entry));
        if !kinds.is_empty() {
            files.push((real, name.clone()));
        }
        (inside, name)
    };
    for path in paths {
        if !path.is_dir() {
            files.push((path.clone(), None));
            continue;
        }
        let (entries, name) = inside_of(path, &mut files);
        files.extend(entries.iter().filter(|p| wanted(p)).map(|p| (p.clone(), name.clone())));
        for folder in entries.iter().filter(|p| p.is_dir()) {
            let (inside, name) = inside_of(folder, &mut files);
            files.extend(inside.into_iter().filter(|p| wanted(p)).map(|p| (p, name.clone())));
        }
    }
    song_pair::once_each(&mut files);
    files
}

/// A bundle's ending as file dialogs are given it: as the program writes it, and in lower case,
/// for a system whose dialogs tell the two apart.
pub const PRO_BUNDLE_ENDINGS: [&str; 2] = ["proBundle", BUNDLE_ENDING];

/// Song chooser extensions: songs saved by SoftPresenter, song documents, ChordPro and
/// lyric files, OpenLyrics song files, and songbooks.
pub fn song_file_endings() -> Vec<&'static str> {
    let mut endings = vec![SONG_EXTENSION, OLD_SONG_EXTENSION, PRO_ENDING];
    endings.extend(TEXT_ENDINGS.iter().filter(|ending| !matches!(**ending, "txt" | "text")));
    endings.extend(SONGBOOK_ENDINGS);
    endings.push(SONG_PACK_ENDING);
    endings.push(SONGBOOK_ZIP_ENDING);
    endings.push(openlyrics::ENDING);
    endings
}

/// Archive extensions: song bundles and song packs, songs with the pictures and
/// videos they show.
pub fn bundle_endings() -> Vec<&'static str> {
    let mut endings = PRO_BUNDLE_ENDINGS.to_vec();
    endings.push(crate::pack::ENDING);
    endings
}

/// Word and text document extensions: plain text, rich text, and Word and OpenDocument files.
pub fn words_endings() -> Vec<&'static str> {
    let mut endings = vec!["txt", "text", RICH_TEXT_ENDING];
    endings.extend(DOCUMENT_ENDINGS);
    endings
}

/// A file window's filter: the kind of file, and its endings ("Song files (.pro, .cho)"). An
/// ending that differs only in its capitals is named once.
pub fn filter_name(kind: &str, endings: &[&str]) -> String {
    let mut named: Vec<&str> = Vec::new();
    for ending in endings {
        if !named.iter().any(|have| have.eq_ignore_ascii_case(ending)) {
            named.push(ending);
        }
    }
    let listed: Vec<String> = named.iter().map(|ending| format!(".{ending}")).collect();
    format!("{kind} ({})", listed.join(", "))
}

/// Reads a song from a file to import: text in any common encoding, a lyric file, ChordPro,
/// rich text, an OpenLyrics song file (see [`openlyrics`]), a song document or bundle saved by
/// ProPresenter 7 (a bundle's words only: the import brings its pictures and videos, see
/// `bundle.rs`; a song document with its boxes but not what its slides show behind them: see
/// [`import_document_with`]), or (on macOS) a Word or OpenDocument file. Keeps the text as
/// written for callers that only open or reload a file.
pub fn import_file(path: &Path) -> Result<Presentation, String> {
    import_document_with(path, SongTextMode::AsWritten).map(|read| read.song).map_err(|refused| refused.said)
}

/// A file read for an import: its song, and, for a song document, what its slides show that
/// comes in with the song (see `pro_media.rs`).
#[derive(Debug)]
pub struct ImportedFile {
    pub song: Presentation,
    pub shown: Option<crate::pro_media::Shown>,
    /// The original layout, from the same read, when the importer paired the lyrics.
    pub as_written: Option<Box<Presentation>>,
    /// The other readings of this file that may already be in the library.
    pub other_keys: Vec<(String, String)>,
    /// The names of its parts that have no words, which aren't in the song
    /// (`sp_model::carried::CarriedSong::wordless`).
    pub wordless: Vec<String>,
    /// The library it goes into, where the one it comes from says so for each song.
    pub library: Option<String>,
    /// Its key in the library it comes from, by which that one's playlists name it.
    pub key: Option<String>,
    /// The hash an import of songs found knows it by (`find_songs::key_hash`), once it has looked it up.
    pub hash: u64,
}

impl ImportedFile {
    pub fn words(song: Presentation) -> Self {
        Self {
            song,
            shown: None,
            as_written: None,
            other_keys: Vec::new(),
            wordless: Vec::new(),
            library: None,
            key: None,
            hash: 0,
        }
    }

    /// The files its slides show, for its key ([`import_key`]).
    pub fn files(&self) -> Files<'_> {
        self.shown.as_ref().map_or(Files::Untold, Files::Document)
    }

    /// Gives back the memory its songs' lists have and don't use ([`Presentation::shrink_to_fit`]).
    pub fn shrink_to_fit(&mut self) {
        self.song.shrink_to_fit();
        if let Some(written) = &mut self.as_written {
            written.shrink_to_fit();
        }
    }
}

/// The layout offered by the import notice, tied to the version that was actually saved.
#[derive(Clone, Debug)]
pub struct WrittenVersion {
    pub imported: Arc<Presentation>,
    song: Arc<Presentation>,
}

#[derive(Debug)]
pub enum WrittenBlocked {
    Changed,
    OnScreen(WrittenVersion),
}

impl WrittenVersion {
    pub fn new(imported: Arc<Presentation>, mut song: Presentation) -> Self {
        song.id = imported.id;
        song.title.clone_from(&imported.title);
        Self { imported, song: Arc::new(song) }
    }

    /// The place of the song imported, for this version to be put there: not over a song changed or
    /// deleted since, nor one on screen.
    pub fn place(
        self,
        show: &sp_engine::Show,
        removed: &[usize],
    ) -> Result<(usize, Arc<Presentation>), WrittenBlocked> {
        let index = show
            .presentations()
            .iter()
            .position(|song| Arc::ptr_eq(song, &self.imported))
            .ok_or(WrittenBlocked::Changed)?;
        if removed.contains(&index) {
            return Err(WrittenBlocked::Changed);
        }
        if show.live().is_some_and(|at| at.presentation == index) {
            return Err(WrittenBlocked::OnScreen(self));
        }
        Ok((index, self.song))
    }
}

/// Why a file wasn't imported: the sentence for the operator, and whether the file is simply
/// empty (nothing in it comes across), which the log counts apart.
#[derive(Debug)]
pub struct NotImported {
    pub said: String,
    pub empty: bool,
}

impl From<String> for NotImported {
    fn from(said: String) -> NotImported {
        NotImported { said, empty: false }
    }
}

/// Reads a file to import as [`import_file`] does; a song document comes with the pictures,
/// videos and web pages its slides show, as the program that made it shows them, each file
/// looked for on this computer (`pro_media.rs`), and one with no words is a presentation of
/// those. A document that is empty says so.
pub fn import_document_with(path: &Path, mode: SongTextMode) -> Result<ImportedFile, NotImported> {
    if has_extension(path, PRO_ENDING) && !crate::bundle::is_bundle(path) && !is_songbook(path) {
        return import_pro(path);
    }
    import_other(path, mode).map_err(NotImported::from)
}

/// A file's name as a notice says it, or "The file" when it has none.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| t("notices.import.the_file", "The file").to_owned(), |n| n.to_string_lossy().into_owned())
}

/// "{name} could not be read ({error})."
fn unreadable(name: &str, error: &str) -> String {
    tf("notices.import.unreadable", "{name} could not be read ({error}).", &[("name", name), ("error", error)])
}

/// "{name} is too large to be a song."
fn too_large(name: &str) -> String {
    tf("notices.import.too_large", "{name} is too large to be a song.", &[("name", name)])
}

/// The bytes of a file a song comes in, `most` at the most; why not, as a sentence.
fn read_to_import(path: &Path, name: &str, most: u64) -> Result<Vec<u8>, String> {
    crate::whole_file::read_most(path, most).map_err(|e| match e.kind() {
        std::io::ErrorKind::FileTooLarge => too_large(name),
        _ => unreadable(name, &e.to_string()),
    })
}

/// The words in a file named to `sp`, called `shown` in the reply when it can't be read (in English, as
/// every reply is).
pub(crate) fn words_for_a_command(file: &str, shown: &str) -> Result<String, String> {
    words_within(file, shown, LARGEST_SONG_FILE)
}

fn words_within(file: &str, shown: &str, most: u64) -> Result<String, String> {
    match crate::whole_file::read_most(Path::new(file), most) {
        Ok(bytes) => Ok(decode_text(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => Err(format!("{shown} is too large to be a song.")),
        Err(e) => Err(format!("Could not read {shown}: {e}")),
    }
}

/// The title a file's name gives its song when the file says none: its name without the ending,
/// with underscores as spaces when it has no spaces of its own, else "Untitled".
fn title_from_name(path: &Path) -> String {
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    if stem.trim().is_empty() {
        t("left.untitled", "Untitled").to_owned()
    } else if stem.contains('_') && !stem.contains(char::is_whitespace) {
        stem.replace('_', " ")
    } else {
        stem
    }
}

/// A song document (`.pro`): its song, its words as ever, with the pictures, videos and web
/// pages its slides show (a document with no words is a presentation of those).
fn import_pro(path: &Path) -> Result<ImportedFile, NotImported> {
    let name = file_name(path);
    let unreadable = |error: &str| unreadable(&name, error);
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let bytes = read_to_import(path, &name, LARGEST_PRO_FILE as u64)?;
    let empty = |said: String| NotImported { said, empty: true };
    let document = sp_model::read_pro_document(&bytes, &stem).map_err(|reason| match reason {
        Reason::NoSlides => empty(tf("notices.import.empty_no_slides", "{name} is empty: it has no slides.", &[("name", &name)])),
        Reason::NoWordsOrPictures => empty(tf(
            "notices.import.empty_slides",
            "{name} is empty: its slides have nothing on them.",
            &[("name", &name)],
        )),
        Reason::OnlyLeftOut => empty(tf(
            "notices.import.only_left_out",
            "{name} has nothing to bring in: its slides show only a live camera, a timer or a web page, which don't come across.",
            &[("name", &name)],
        )),
        other => unreadable(&reason_words(&other)).into(),
    })?;
    // Its words as ever, with what its slides show besides.
    let (song, shown) = crate::pro_media::presentation(document, path);
    // That its words follow our theme is so of nearly every song, and nothing to bring or say.
    let anything = !shown.behind.is_empty() || !shown.boxes.is_empty() || !shown.left_out.only_looks();
    Ok(ImportedFile { shown: anything.then_some(shown), ..ImportedFile::words(song) })
}

/// Any other file to import (see [`import_file`]).
fn import_other(path: &Path, mode: SongTextMode) -> Result<ImportedFile, String> {
    let name = file_name(path);
    let unreadable = |error: &str| unreadable(&name, error);
    let size = std::fs::metadata(path).map_err(|e| unreadable(&e.to_string()))?.len();
    if is_songbook(path) {
        return Err(tf(
            "notices.import.many_songs",
            "{name} holds many songs: import it with the Import files button (File › Import… on a Mac) or by dropping it on the window.",
            &[("name", &name)],
        ));
    }
    // An OpenLyrics song file, told by its root element: any other XML asked for as a song says
    // it can't be read, as a damaged one does.
    if has_extension(path, openlyrics::ENDING) {
        return openlyrics::import(path, mode);
    }
    // Only the kinds of file songs come in: a sound, a picture or anything else is not read as
    // words.
    if !is_importable(path) && !is_song_file(path) {
        if crate::audio::is_audio(path) {
            return Err(tf(
                "notices.import.sound",
                "{name} is a sound: sounds go in the Audio tab.",
                &[("name", &name)],
            ));
        }
        return Err(tf(
            "notices.import.not_song_kind",
            "{name} isn't a kind of file songs come in. Songs come from text, lyric and ChordPro files, OpenLyrics files (.xml), rich text, Word and OpenDocument files, .pro and .proBundle files, .sps and .sqlite songbooks (zipped or not), .qsp song packs and SoftPresenter songs; PDFs, presentation files (.pptx, .ppsx, .key, .odp, .ppt, .pps) and folders of pictures come in as slides.",
            &[("name", &name)],
        ));
    }
    if crate::bundle::is_bundle(path) {
        return crate::bundle::read_words(path).map(ImportedFile::words);
    }
    if size > LARGEST_SONG_FILE {
        return Err(too_large(&name));
    }
    // The file's name is the song's title.
    let title = title_from_name(path);
    let read = || read_to_import(path, &name, LARGEST_SONG_FILE);
    let text = if has_extension(path, RICH_TEXT_ENDING) {
        rtf_to_text(&read()?)
    } else if DOCUMENT_ENDINGS.iter().any(|ending| has_extension(path, ending)) {
        document_text(path).map_err(|reason| unreadable(&reason))?
    } else {
        decode_text(&read()?)
    };
    if !looks_like_text(&text) {
        return Err(tf(
            "notices.import.not_text",
            "{name} doesn't read as text (is it the right file?).",
            &[("name", &name)],
        ));
    }
    let read = |mode| {
        let (mut song, paired) = import_song_text(&title, &text, mode);
        song.name_chorus_after(&crate::home::chorus_after_name());
        (song, paired)
    };
    let (song, paired) = read(mode);
    if song.slide_count() == 0 {
        return Err(tf("notices.import.no_words", "{name} has no words in it.", &[("name", &name)]));
    }
    let as_written = paired.then(|| Box::new(read(SongTextMode::AsWritten).0));
    let mut other_keys = Vec::new();
    if let Some(written) = &as_written {
        other_keys.push(import_key(&as_imported((**written).clone(), path), &Files::Untold));
    } else if mode == SongTextMode::AsWritten {
        let (paired_song, paired) = read(SongTextMode::PairLanguages);
        if paired {
            other_keys.push(import_key(&as_imported(paired_song, path), &Files::Untold));
        }
    }
    // A reading an older version may have given the file, titled by its name as those did.
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let legacy = import_song_text(&stem, &text, SongTextMode::Legacy).0;
    other_keys.push(import_key(&as_imported(legacy, path), &Files::Untold));
    Ok(ImportedFile { as_written, other_keys, ..ImportedFile::words(song) })
}

/// Whether decoded words look like text and not a binary file read as letters: almost no
/// control characters besides line breaks and tabs.
pub fn looks_like_text(text: &str) -> bool {
    let total = text.chars().count().max(1);
    let control = text.chars().filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')).count();
    control * 100 <= total
}

/// The words of a Word or OpenDocument file, from macOS's own converter
/// (textutil), which ships with every Mac. It gets ten seconds.
#[cfg(target_os = "macos")]
fn document_text(path: &Path) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    // A full path, so a file name starting with "-" can't be taken for an option.
    let full = path.canonicalize().map_err(|e| e.to_string())?;
    crate::bringing::window_reads("a document's words read by another program");
    let mut child = Command::new("/usr/bin/textutil")
        .args(["-convert", "txt", "-encoding", "UTF-8", "-stdout"])
        .arg(&full)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Read while it runs, so a long document can't fill the pipe and stall it.
    let mut stdout = child.stdout.take().ok_or(t("notices.import.no_output", "no output"))?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.by_ref().take(LARGEST_SONG_FILE * 4).read_to_end(&mut bytes);
        bytes
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() > Duration::from_secs(10) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(t("notices.import.too_long", "it took too long to read").to_owned());
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    let bytes = reader.join().map_err(|_| t("notices.import.converter_failed", "the converter failed").to_owned())?;
    if !status.success() {
        return Err(t("notices.import.not_document", "macOS could not read it as a document").to_owned());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn document_text(_path: &Path) -> Result<String, String> {
    Err(t(
        "notices.import.word_mac_only",
        "Word files can be imported on macOS for now; save the song as a .txt or .rtf file",
    )
    .to_owned())
}

/// Reads one of SoftPresenter's own song files, from outside the library.
pub fn read_song_file(path: &Path) -> Result<Presentation, String> {
    read_song_of(path, LARGEST_OWN_FROM_OUTSIDE, false).map(|loaded| loaded.song).map_err(|why| why.words())
}

/// Reads a song file of the library.
pub fn read_library_song(path: &Path) -> Result<Presentation, String> {
    read_song(path, false).map(|loaded| loaded.song).map_err(|why| why.words())
}

/// Why [`read_song_on_a_thread`] couldn't: whether the system didn't give the file, the reason, and
/// the file's stamp where it was read but is no song.
type NotReadOnAThread = (bool, String, Option<crate::outside::Stamp>);

/// Reads a song file on a thread, for the look at the library's folders (`outside::look`). With
/// why it couldn't be read: whether the system didn't give the file, and the reason, for the log.
///
/// With it comes the file's stamp from before the read, holding what was read.
pub fn read_song_on_a_thread(path: &Path) -> Result<(Presentation, Option<crate::outside::Stamp>), NotReadOnAThread> {
    let ((text, stamp), ()) =
        read_library_text(path, |_| ()).map_err(|why| (matches!(why, NotRead::System(_)), why.words(), None))?;
    let stamp = stamp.map(|stamp| stamp.holding(text.as_bytes()));
    match song_of(path, &text, stamp, false) {
        Ok(loaded) => Ok((loaded.song, stamp)),
        Err(why) => Err((false, why.words(), stamp)),
    }
}

/// Why a song file couldn't be read, kept as what it is until it is said: a thread of the
/// library's readers says nothing, and the calling thread says it in its language.
pub(crate) enum NotRead {
    /// The system's own words.
    System(String),
    TooLarge,
    Reader(Reason),
}

impl NotRead {
    /// In the language set, as [`read_song_file`] says it.
    fn words(&self) -> String {
        match self {
            NotRead::System(said) => said.clone(),
            NotRead::TooLarge => t("notices.import.too_large_file", "too large to be a song file").to_owned(),
            NotRead::Reader(reason) => reason_words(reason),
        }
    }
}

/// [`read_library_song`], with why it couldn't be read not said yet, and the file's stamp from
/// what the system said of it before it was read (`outside::stamp_of`).
fn read_song(path: &Path, repair_lyrics: bool) -> Result<Loaded, NotRead> {
    read_song_of(path, crate::whole_file::largest_song(), repair_lyrics)
}

fn read_song_of(path: &Path, most: u64, repair_lyrics: bool) -> Result<Loaded, NotRead> {
    let (text, stamp) = read_text(path, most, |_| ())?.0;
    song_of(path, &text, stamp, repair_lyrics)
}

/// The text of a song file of the library ([`read_text`]).
pub(crate) fn read_library_text<L>(
    path: &Path,
    look: impl FnOnce(&std::fs::File) -> L,
) -> Result<((String, Option<crate::outside::Stamp>), L), NotRead> {
    read_text(path, crate::whole_file::largest_song(), look)
}

/// A song file's text and its stamp from before it was read, and what `look` says of the open
/// file before it is read. One larger than `most` isn't read. The file is opened once: on Windows
/// each opening of a file is what costs a large library its start.
fn read_text<L>(
    path: &Path,
    most: u64,
    look: impl FnOnce(&std::fs::File) -> L,
) -> Result<((String, Option<crate::outside::Stamp>), L), NotRead> {
    let system = |e: std::io::Error| NotRead::System(e.to_string());
    #[cfg(test)]
    opened::count(path);
    let mut file = std::fs::File::open(path).map_err(system)?;
    let meta = file.metadata().map_err(system)?;
    if meta.len() > most {
        return Err(NotRead::TooLarge);
    }
    let looked = look(&file);
    let mut text = String::with_capacity(meta.len() as usize);
    // (It may grow while it is read.)
    let mut within = std::io::Read::take(&mut file, most + 1);
    std::io::Read::read_to_string(&mut within, &mut text).map_err(system)?;
    if text.len() as u64 > most {
        return Err(NotRead::TooLarge);
    }
    let stamp = crate::outside::stamp_of(&meta).map(|stamp| stamp.just_read(text.as_bytes()));
    Ok(((text, stamp), looked))
}

/// How many times [`read_text`] has opened files of each folder, on whichever thread.
#[cfg(test)]
pub(crate) mod opened {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{LazyLock, Mutex, PoisonError};

    static OPENED: LazyLock<Mutex<HashMap<PathBuf, usize>>> = LazyLock::new(Mutex::default);

    pub fn count(path: &Path) {
        let folder = path.parent().unwrap_or(path).to_path_buf();
        *OPENED.lock().unwrap_or_else(PoisonError::into_inner).entry(folder).or_default() += 1;
    }

    /// Since it was last asked.
    pub fn take(folder: &Path) -> usize {
        OPENED.lock().unwrap_or_else(PoisonError::into_inner).remove(folder).unwrap_or_default()
    }
}

/// The song a file's text holds.
pub(crate) fn song_of(
    path: &Path,
    text: &str,
    stamp: Option<crate::outside::Stamp>,
    repair_lyrics: bool,
) -> Result<Loaded, NotRead> {
    let (song, repaired_lyrics) =
        if repair_lyrics { sp_model::from_library_json(text) } else { from_json(text).map(|song| (song, false)) }
            .map_err(NotRead::Reader)?;
    Ok(Loaded { song, path: path.to_owned(), stamp, repaired_lyrics })
}

/// True for a SoftPresenter song file, of either extension.
pub fn is_song_file(path: &Path) -> bool {
    has_extension(path, SONG_EXTENSION) || has_extension(path, OLD_SONG_EXTENSION)
}

/// True for a song document (`.pro`): what a library of them, one folder of a libraries folder,
/// holds (the setup's Look for a Song Library, and Settings › Song files' Find).
pub fn is_song_document(path: &Path) -> bool {
    has_extension(path, PRO_ENDING)
}

/// True for a file of words in a kind only songs are kept in: ChordPro and lyric files, not
/// plain text (which may be anything).
pub fn is_lyrics_file(path: &Path) -> bool {
    TEXT_ENDINGS.iter().filter(|ending| !matches!(**ending, "txt" | "text")).any(|ending| has_extension(path, ending))
}

/// True for plain text (`.txt`), which is a song only when its words read as one (see
/// [`reads_as_song`]).
pub fn is_plain_text(path: &Path) -> bool {
    has_extension(path, "txt") || has_extension(path, "text")
}

/// Whether text reads as a song as the importer understands one, not just any words: a line of
/// its own names a part ("Verse 1", "Припев"…), as SoftPresenter's own song text and ChordPro
/// do.
pub fn reads_as_song(text: &str) -> bool {
    text.lines().map(str::trim).any(|line| {
        sp_model::section_name(line).is_some()
            || (line.len() > 2 && line.starts_with('[') && line.ends_with(']') && !line[1..].contains('['))
            || line.starts_with("{start_of_")
            || line.starts_with("{title:")
            || line.starts_with("{t:")
    })
}

/// A song read from a file to import, as the import takes it in: a song from another program's
/// file comes in tidied (its title and words put right, as `sp library tidy` puts the
/// library's), so the same file imported again is found in the library. SoftPresenter's own
/// songs come as saved, and so does a song kept in step with an outside source (its
/// fingerprint would change).
pub fn as_imported(song: Presentation, path: &Path) -> Presentation {
    if is_song_file(path) || song.catalog.is_some() {
        return song;
    }
    sp_model::tidy_song(&song, sp_model::TidyOptions::default()).song
}

/// The SoftPresenter song file that belongs with a path: the path itself for a song file;
/// for a text file, the song file beside it with the same name (one saved before the rename
/// if that is what is there). A text file keeps its words only; anything more (where objects
/// sit, how they look) lives in this file beside it.
pub fn song_file_for(path: &Path) -> PathBuf {
    if is_song_file(path) {
        return path.to_path_buf();
    }
    let old = path.with_extension(OLD_SONG_EXTENSION);
    if old.is_file() && !path.with_extension(SONG_EXTENSION).is_file() {
        return old;
    }
    path.with_extension(SONG_EXTENSION)
}

/// Says that a song's file couldn't be written, and why. Songs are saved by the library's
/// writer (`writer`), into the file [`song_file_for`] names, so a text file a song was read
/// from is left untouched.
pub fn not_saved(file: &Path, error: &std::io::Error) -> String {
    tf(
        "notices.song.not_saved",
        "{file}: could not be saved ({error}).",
        &[("file", &file.display().to_string()), ("error", &crate::notices::write_problem(error))],
    )
}

/// Loads every path given: a file is one song, a folder is every song directly inside it in
/// name order. A song is a text file or a SoftPresenter song file; where both exist with the
/// same name, the SoftPresenter file is the one read, because it holds the later edits. Returns the songs in order and one plain message for each path that
/// could not be used.
pub fn load_songs(paths: &[PathBuf]) -> (Vec<Loaded>, Vec<String>) {
    let mut songs = Vec::new();
    let mut problems = Vec::new();
    for path in paths {
        if path.is_dir() {
            match text_files_in(path) {
                Ok(files) if files.is_empty() => problems.push(tf(
                    "notices.import.empty_folder",
                    "{folder}: no songs in this folder",
                    &[("folder", &path.display().to_string())],
                )),
                Ok(files) => files.iter().for_each(|f| load_one(f, &mut songs, &mut problems)),
                Err(reason) => problems.push(format!("{}: {reason}", path.display())),
            }
        } else {
            load_one(path, &mut songs, &mut problems);
        }
    }
    (songs, problems)
}

fn has_extension(path: &Path, wanted: &str) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(wanted))
}

fn text_files_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.is_file() && (is_importable(p) || is_song_file(p)))
        .collect();
    // Of song.txt and song.sppres (or song.pcpres), keep only the SoftPresenter file.
    let ours: Vec<PathBuf> = files.iter().filter(|p| is_song_file(p)).cloned().collect();
    files.retain(|p| is_song_file(p) || !ours.contains(&song_file_for(p)));
    files.sort();
    Ok(files)
}

fn load_one(path: &Path, songs: &mut Vec<Loaded>, problems: &mut Vec<String>) {
    // A text file that has been edited has a SoftPresenter file beside it; read that.
    let edited = song_file_for(path);
    let path = if !is_song_file(path) && edited.is_file() { edited.as_path() } else { path };
    // Another program's file is tidied as an import tidies it.
    let read = if is_song_file(path) {
        read_song(path, false).map(|loaded| (loaded.song, loaded.stamp)).map_err(|why| why.words())
    } else {
        import_file(path).map(|song| (sp_model::tidy_song(&song, sp_model::TidyOptions::default()).song, None))
    };
    let (song, stamp) = match read {
        Ok(read) => read,
        Err(reason) => return problems.push(format!("{}: {reason}", path.display())),
    };
    if !is_song_file(path) && song.slide_count() == 0 {
        return problems.push(tf(
            "notices.import.no_slides",
            "{file}: no slides found",
            &[("file", &path.display().to_string())],
        ));
    }
    songs.push(Loaded { song, path: path.to_owned(), stamp, repaired_lyrics: false });
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn a_file_too_large_to_be_a_song_is_not_read() {
        let dir = crate::whole_file::tests::TestDir::new("song-too-large");
        let path = dir.0.join("Harbour.txt");
        std::fs::write(&path, "12345").unwrap();
        assert_eq!(super::read_to_import(&path, "Harbour.txt", 5).unwrap(), b"12345");
        let refused = super::read_to_import(&path, "Harbour.txt", 4).unwrap_err();
        assert_eq!(refused, "Harbour.txt is too large to be a song.");
        let file = path.to_str().unwrap();
        assert_eq!(super::words_within(file, "Harbour.txt", 5).unwrap(), "12345");
        assert_eq!(super::words_within(file, "Harbour.txt", 4).unwrap_err(), refused);
    }

    /// A library song file that can't be read is never left out: it comes back with its title
    /// and id (from its text when that is JSON, as a newer version's is, else from its file's
    /// name) and why, and the readable ones are read as before.
    /// The library's own song files, each opened, by as many threads as a library that big gets.
    pub fn load_library(paths: &[PathBuf]) -> (Vec<Loaded>, Vec<Unreadable>) {
        load_library_by(paths, library_readers(paths.len()))
    }

    fn load_library_by(paths: &[PathBuf], readers: usize) -> (Vec<Loaded>, Vec<Unreadable>) {
        read_by(paths, readers, |path| path, |path| read_song(path, true))
    }

    #[test]
    fn a_library_song_that_cant_be_read_is_kept_with_its_title_id_and_why() {
        use super::*;
        let folder = crate::test_folder::folder().join(format!("softpresenter-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let good = sp_model::parse_song_text("Morning Light", "Morning light on the hill\n");
        let good_path = folder.join(format!("{}.{SONG_EXTENSION}", good.id));
        std::fs::write(&good_path, sp_model::to_json(&good)).unwrap();
        // From a newer version: its title and id can still be read.
        let newer_id = sp_model::Uuid::new_v4();
        let newer = serde_json::json!({
            "format": "softpresenter-presentation",
            "version": 999,
            "id": newer_id.to_string(),
            "title": "Evening Hymn",
        });
        let newer_path = folder.join(format!("{newer_id}.{SONG_EXTENSION}"));
        std::fs::write(&newer_path, newer.to_string()).unwrap();
        // Cut short (a power cut while it was written): only its file's name says what it is.
        let cut_id = sp_model::Uuid::new_v4();
        let cut_path = folder.join(format!("{cut_id}.{SONG_EXTENSION}"));
        std::fs::write(&cut_path, "{\"format\": \"softpresenter-pres").unwrap();
        // Empty.
        let empty_path = folder.join(format!("Empty.{SONG_EXTENSION}"));
        std::fs::write(&empty_path, "").unwrap();
        let paths = vec![good_path.clone(), newer_path.clone(), cut_path.clone(), empty_path.clone()];
        let (songs, unreadable) = crate::i18n::with_language(crate::i18n::Language::English, || load_library(&paths));
        assert_eq!(songs.iter().map(|loaded| loaded.song.title.as_str()).collect::<Vec<_>>(), ["Morning Light"]);
        let kept: Vec<(&Path, &str, Option<sp_model::Uuid>)> =
            unreadable.iter().map(|u| (u.path.as_path(), u.title.as_str(), u.id)).collect();
        assert_eq!(
            kept,
            [
                (newer_path.as_path(), "Evening Hymn", Some(newer_id)),
                (cut_path.as_path(), cut_id.to_string().as_str(), Some(cut_id)),
                (empty_path.as_path(), "Empty", None),
            ]
        );
        assert!(unreadable.iter().all(|u| !u.reason.is_empty()), "each says why: {unreadable:?}");
        assert_eq!(unreadable[0].key(), Some(newer_id.to_string()));
        let told = crate::i18n::with_language(crate::i18n::Language::English, || unreadable_told(&unreadable[..1]));
        let told = told.expect("a notice");
        assert!(
            told.starts_with("1 presentation can't be read and stays in the library, marked as can't be read: \u{201c}Evening Hymn\u{201d} can't be read: "),
            "{told}"
        );
        assert_eq!(unreadable_told(&[]), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_sound_or_a_binary_file_is_not_imported_as_a_song() {
        let folder = crate::test_folder::folder().join(format!("softpresenter-binary-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sound = folder.join("Welcome.m4a");
        std::fs::write(&sound, [0u8, 0, 0, 0x20, b'f', b't', b'y', b'p', 0, 1, 2, 3, 4, 5]).unwrap();
        assert!(import_file(&sound).unwrap_err().contains("is a sound"));
        let other = folder.join("Welcome.bin");
        std::fs::write(&other, [0u8, 1, 2, 3]).unwrap();
        assert!(import_file(&other).unwrap_err().contains("isn't a kind of file songs come in"));
        let disguised = folder.join("Welcome.txt");
        let bytes: Vec<u8> = (0..400u32).map(|n| (n % 32) as u8).collect();
        std::fs::write(&disguised, bytes).unwrap();
        assert!(import_file(&disguised).unwrap_err().contains("doesn't read as text"));
        assert!(looks_like_text("Amazing grace\nHow sweet the sound\n"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    use sp_model::{Role, parse_song_text, to_json};

    use super::*;

    fn import_document(path: &Path) -> Result<ImportedFile, NotImported> {
        import_document_with(path, SongTextMode::PairLanguages)
    }

    /// A fresh folder under the system temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = crate::test_folder::folder().join(format!("softpresenter-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_ndi_pulpit_file_loads_without_slides() {
        let dir = TempDir::new("empty-presentation-file");
        let path = dir.write(
            "dd0cda94-fa34-4def-afbb-d02f75691323.sppres",
            br#"{
      "format": "softpresenter-presentation",
      "version": 1,
      "id": "dd0cda94-fa34-4def-afbb-d02f75691323",
      "title": "NDI Pulpit",
      "groups": []
    }"#,
        );
        let (songs, unreadable) = load_library(std::slice::from_ref(&path));
        assert!(unreadable.is_empty());
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].song.title, "NDI Pulpit");
        assert_eq!(songs[0].song.id.to_string(), "dd0cda94-fa34-4def-afbb-d02f75691323");
        assert_eq!(songs[0].song.slide_count(), 0);
        assert!(songs[0].song.groups.is_empty());
        let (opened, problems) = load_songs(&[path]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].song, songs[0].song);
    }

    #[test]
    fn an_empty_presentation_round_trips_through_the_library() {
        let dir = TempDir::new("empty-presentation-round-trip");
        let mut song = parse_song_text("Empty", "Some words");
        song.groups.clear();
        let path = dir.write(&format!("{}.{SONG_EXTENSION}", song.id), sp_model::to_library_json(&song).as_bytes());
        let (songs, unreadable) = load_library(&[path]);
        assert!(unreadable.is_empty());
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].song, song);
    }

    const TWO_LANGUAGES: &str = "Verse 1\nRain in the valley\nДождь в долине\n\nThe wind has turned\nВетер переменился\n\nA star comes out\nПоявилась звезда";

    #[test]
    fn underscore_titles_come_from_text_file_names() {
        let dir = TempDir::new("underscore-titles");
        for (name, title) in [
            ("Light_on_the_hills_modified.txt", "Light on the hills modified"),
            ("Light_on the hills.txt", "Light_on the hills"),
            ("Light.txt", "Light"),
        ] {
            let path = dir.write(name, b"Verse 1\nSome made-up words");
            assert_eq!(import_document(&path).unwrap().song.title, title);
        }
    }

    #[test]
    fn rich_text_and_plain_text_pair_the_same_lyrics() {
        use std::fmt::Write as _;

        let dir = TempDir::new("paired-rtf");
        let mut rtf = String::from(r"{\rtf1\ansi\uc1 ");
        for ch in TWO_LANGUAGES.chars() {
            match ch {
                '\n' => rtf.push_str(r"\par "),
                ch if ch.is_ascii() => rtf.push(ch),
                ch => write!(rtf, r"\u{}?", u32::from(ch)).unwrap(),
            }
        }
        rtf.push('}');
        let txt = import_document(&dir.write("Rain.txt", TWO_LANGUAGES.as_bytes())).unwrap();
        let rich = import_document(&dir.write("Rain.rtf", rtf.as_bytes())).unwrap();
        assert!(txt.as_written.is_some() && rich.as_written.is_some());
        assert_eq!(sp_model::to_song_text(&txt.song), sp_model::to_song_text(&rich.song));
    }

    #[test]
    fn import_as_written_replaces_the_same_library_and_playlist_song() {
        let dir = TempDir::new("as-written-action");
        let path = dir.write("Rain.txt", TWO_LANGUAGES.as_bytes());
        let read = import_document(&path).unwrap();
        let paired = Arc::new(as_imported(read.song, &path));
        let written = as_imported(*read.as_written.unwrap(), &path);
        let expected_words = sp_model::to_song_text(&written);
        let id = paired.id;
        let key = id.to_string();
        let mut show = sp_engine::Show::new(vec![paired.clone()]);
        let mut state = crate::home::HomeState::default();
        state.song_keys.push(key.clone());
        let mut library = crate::libraries::Library::new("Songs".to_owned());
        library.songs.push(key.clone());
        state.libraries.push(library);
        let playlists = &mut state.services;
        let item = crate::service::Item::song(&key, &paired.title);
        playlists.add(crate::service::Item::Header { name: "Songs".to_owned() });
        assert!(playlists.put_in(0, Some(0), vec![item.clone()]).is_some());
        let places = playlists.front().uids();
        let notices = &mut state.notices;
        let versions = [WrittenVersion::new(paired, written)];
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let report = Some(sp_model::Uuid::nil());
            notices.imported(
                crate::notices::Kind::Info,
                "Imported Rain.".to_owned(),
                &versions,
                report,
                Vec::new(),
                None,
            );
        });
        let notice = notices.entries().next().unwrap();
        assert!(notice.text.contains("Imported in two languages: Rain"));
        let keys: Vec<_> = notice.actions.iter().map(|action| action.label.as_str()).collect();
        assert_eq!(keys, ["See Songs", "Undo", "Import as written"]);
        let notice_id = notice.id;
        let (crate::outside::Waiting::AsWritten(batch), true) =
            notices.answer(notice_id, crate::notices::AS_WRITTEN).unwrap()
        else {
            panic!("the notice offers the as-written layout");
        };
        std::fs::remove_file(&path).unwrap();
        let versions = notices.take_written_versions(batch);
        assert_eq!(versions.len(), 1);
        let (at, written) = versions.into_iter().next().unwrap().place(&show, &[]).unwrap();
        assert_eq!(at, 0);
        show.put_presentation(at, written);
        assert!(notices.answer(notice_id, crate::notices::AS_WRITTEN).is_none());
        assert!(notices.answer(notice_id, crate::notices::SEE_SONGS).is_some(), "its songs can still be seen");
        let [song] = show.presentations() else { panic!("exactly one song") };
        assert_eq!(song.id, id);
        assert_eq!(song.title, "Rain");
        assert_eq!(sp_model::to_song_text(song), expected_words);
        let finder = crate::studio::SongFinder::new(&show, &state);
        let library = &state.libraries[0];
        let playlists = &state.services;
        assert_eq!(library.songs, [song.id.to_string()]);
        let library_at = finder.find(&library.songs[0]).expect("the library still resolves the song");
        assert_eq!(sp_model::to_song_text(&show.presentations()[library_at]), expected_words);
        assert_eq!(playlists.front().items[1], item);
        let crate::service::Item::Song { key, .. } = &playlists.front().items[1] else { panic!("song in playlist") };
        let playlist_at = finder.find(key).expect("the playlist still resolves the song");
        assert_eq!(sp_model::to_song_text(&show.presentations()[playlist_at]), expected_words);
        assert_eq!(playlists.front().uids(), places);
    }

    #[test]
    fn song_import_as_written_flag_keeps_the_original_layout() {
        let dir = TempDir::new("as-written-flag");
        let path = dir.write("Rain.txt", TWO_LANGUAGES.as_bytes());
        let (paths, mode) =
            crate::control::song_import_paths(&["--as-written".to_owned(), path.to_string_lossy().into_owned()]);
        assert_eq!(paths, [path]);
        let read = import_document_with(&paths[0], mode).unwrap();
        assert!(read.as_written.is_none());
        assert_eq!(read.song.slide_count(), 3);
        assert_eq!(
            read.song.slide(0).unwrap().1.text_for(&Role::primary()),
            Some("Rain in the valley\nДождь в долине")
        );
        assert_eq!(read.song.slide(0).unwrap().1.text_for(&Role::translation()), None);
    }

    #[test]
    fn a_song_document_of_pictures_comes_in_and_an_empty_one_says_it_is_empty() {
        use crate::i18n::{Language, with_language};
        use sp_model::pro_example::*;
        let dir = TempDir::new("pro-pictures");
        let slide = |id: &str, elements: &[Vec<u8>]| slide_of(id, elements, [1920.0, 1080.0], &[]);
        // A presentation of a picture filling each slide: it comes in, its picture found beside it.
        dir.write("Hills 1.png", b"made up");
        let fill = filled_element(&item("Hills 1.png", PICTURE, &[]), None);
        let talk = dir.write(
            "Talk.pro",
            &presentation_of(
                "Inside name",
                &[("a", slide("a", std::slice::from_ref(&fill))), ("b", slide("b", &[fill]))],
            ),
        );
        let read = import_document(&talk).unwrap();
        assert_eq!(read.song.title, "Talk", "named by its file, as a song is");
        assert_eq!(read.song.slide_count(), 2);
        let shown = read.shown.expect("what it shows comes with it");
        assert_eq!(shown.boxes.len(), 2);
        assert!(shown.boxes.iter().all(|(_, found)| found.there && found.path.ends_with("Hills 1.png")));
        assert_eq!(import_file(&talk).unwrap().slide_count(), 2, "read alone, the same presentation");
        // A song with words and nothing else comes as ever.
        let song = dir.write("Lantern Song.pro", &sp_model::pro_example::document());
        assert!(import_document(&song).unwrap().shown.is_none());
        // Words over a picture filling the slide, a smaller picture in front of it, and a video
        // behind the next slide: the words as ever, the pictures under them, from the back.
        dir.write("Sea.png", b"made up");
        dir.write("Gull.png", b"made up");
        dir.write("Tide.mp4", b"made up");
        let words = field(1, &[field(2, b"Box"), field(13, &field(5, br"{\rtf1 Light upon the water}"))].concat());
        let whole = filled_element(&item("Sea.png", PICTURE, &[]), Some([0.0, 0.0, 1920.0, 1080.0]));
        let small = filled_element(&item("Gull.png", PICTURE, &[]), Some([1500.0, 60.0, 360.0, 240.0]));
        let behind = typed_media_action(&item("Tide.mp4", VIDEO, &video_playing(true)));
        let second = field(1, &[field(2, b"Box"), field(13, &field(5, br"{\rtf1 And the tide comes in}"))].concat());
        let harbour = presentation_of(
            "Harbour Song",
            &[
                ("a", slide_of("a", &[words, small, whole], [1920.0, 1080.0], &[])),
                ("b", slide_of("b", &[second], [1920.0, 1080.0], &[behind])),
            ],
        );
        let read = import_document(&dir.write("Harbour Song.pro", &harbour)).unwrap();
        let slides: Vec<&sp_model::Slide> = read.song.slides().map(|(_, slide)| slide).collect();
        assert_eq!(slides[0].text_for(&Role::primary()), Some("Light upon the water"));
        assert_eq!(slides[1].text_for(&Role::primary()), Some("And the tide comes in"));
        let kinds: Vec<String> = slides[0]
            .objects
            .iter()
            .map(|object| match &object.kind {
                sp_model::ObjectKind::Image { file_name, .. } => file_name.clone().unwrap_or_default(),
                _ => object.as_text().unwrap_or_default().to_owned(),
            })
            .collect();
        assert_eq!(kinds, ["Sea.png", "Gull.png", "Light upon the water"], "the pictures under the words");
        assert_eq!(slides[0].objects[1].frame, Some(sp_model::SlideRect { x: 1500.0, y: 60.0, w: 360.0, h: 240.0 }));
        let shown = read.shown.expect("what it shows comes with it");
        assert_eq!(shown.boxes.len(), 2);
        assert_eq!(shown.behind.len(), 1);
        assert_eq!(shown.behind[0].0, slides[1].id);
        assert!(shown.behind[0].1.there && shown.behind[0].1.video && shown.behind[0].1.looping);
        assert_eq!(import_file(&dir.0.join("Harbour Song.pro")).unwrap().title, "Harbour Song");
        // Empty ones say so, and are counted as empty.
        let said = |name: &str, bytes: &[u8]| {
            let refused = with_language(Language::English, || import_document(&dir.write(name, bytes)).unwrap_err());
            assert!(refused.empty, "{name}");
            refused.said
        };
        assert_eq!(said("Spare.pro", &field(3, b"Name only")), "Spare.pro is empty: it has no slides.");
        let blank = presentation_of("Untitled", &[("a", slide("a", &[empty_element(), empty_element()]))]);
        assert_eq!(said("Blank.pro", &blank), "Blank.pro is empty: its slides have nothing on them.");
        let camera = presentation_of("Live", &[("a", slide("a", &[filled_element(&item("", CAMERA, &[]), None)]))]);
        assert_eq!(
            said("Camera.pro", &camera),
            "Camera.pro has nothing to bring in: its slides show only a live camera, a timer or a web page, which don't come across."
        );
        let spanish = with_language(Language::Spanish, || import_file(&dir.0.join("Spare.pro")).unwrap_err());
        assert_eq!(spanish, "Spare.pro está vacío: no tiene diapositivas.");
        // A damaged one is still said to be damaged, not empty.
        let damaged = import_document(&dir.write("Roto.pro", &[0x0B])).unwrap_err();
        assert!(!damaged.empty);
    }

    #[test]
    fn a_song_bundle_is_imported_wherever_a_song_document_is() {
        for name in ["Song.proBundle", "Song.probundle", "Song.PROBUNDLE", "Song.pro"] {
            assert!(is_importable(Path::new(name)), "{name}");
        }
        let (bundles, files) = (bundle_endings(), song_file_endings());
        assert!(bundles.contains(&"proBundle") && bundles.contains(&"probundle") && files.contains(&"pro"));
        // In a folder chosen or dropped, a bundle is one of its songs.
        let dir = TempDir::new("bundles");
        dir.write("Harbour Lights.proBundle", b"PK");
        dir.write("Notes.md", b"not a song");
        let files = files_to_import(std::slice::from_ref(&dir.0));
        assert_eq!(files.len(), 1);
        assert!(files[0].0.ends_with("Harbour Lights.proBundle"));
    }

    #[test]
    fn a_songbook_and_a_database_come_in_on_every_system() {
        use sp_model::songbook_examples::{DATABASE, SONGBOOK};
        let dir = TempDir::new("songbooks");
        // An exported songbook: its songs under its title, numbers before their titles.
        let book = import_songbook(&dir.write("Zkouška.sps", SONGBOOK)).unwrap();
        assert!(book.cautions.is_empty());
        assert_eq!(book.songs.len(), 7);
        assert!(book.songs.iter().all(|(_, book)| book.as_deref() == Some("Zpěvník pro zkoušku")));
        let titles: Vec<&str> = book.songs.iter().map(|(song, _)| song.title.as_str()).collect();
        assert_eq!(titles[..4], ["Без номера", "1. První píseň", "2. Druhá píseň", "3. Третья"]);
        let second = &book.songs[2].0;
        assert_eq!(second.copyright.author, "Jana / Petr");
        assert_eq!(second.groups[0].slides[0].text_for(&Role::primary()), Some("Žluťoučký kůň běží polem"));
        assert_eq!(second.groups[1].name, "Refrén");
        // A whole database: each song under its own songbook; the two without words stay out.
        let all = import_songbook(&dir.write("spData.sqlite", DATABASE)).unwrap();
        assert_eq!(all.songs.len(), 224);
        let mut books: Vec<Option<&str>> = all.songs.iter().map(|(_, book)| book.as_deref()).collect();
        books.dedup();
        assert_eq!(books, [None, Some("Evening Hymns"), Some("Вечерние песни"), Some("Ранкові пісні")]);
        assert!(
            all.songs.iter().any(|(song, book)| song.title == "7. Ранок" && book.as_deref() == Some("Ранкові пісні"))
        );
        // Changes still waiting in a file beside it are not read, and that is said.
        dir.write("spData.sqlite-wal", b"changes not yet in the database");
        let all = import_songbook(&dir.0.join("spData.sqlite")).unwrap();
        assert_eq!(all.songs.len(), 224);
        assert!(all.cautions[0].contains("latest changes may be missing"), "{:?}", all.cautions);
        // It is said as well when the songbook is chosen by a link to it.
        #[cfg(unix)]
        {
            let link = dir.0.join("Link.sqlite");
            std::os::unix::fs::symlink(dir.0.join("spData.sqlite"), &link).unwrap();
            let cautions = import_songbook(&link).unwrap().cautions;
            assert!(cautions[0].contains("latest changes may be missing"), "{cautions:?}");
        }
        // What isn't a songbook says so, in a sentence.
        let problem = |path: &Path| import_songbook(path).err().unwrap();
        assert!(problem(&dir.write("Notes.sps", b"just some words")).contains("isn't a SoftProjector songbook"));
        assert!(
            problem(&dir.write("Cut.sps", &SONGBOOK[..5 * 1024]))
                .contains("Cut.sps could not be read (the file is cut short")
        );
        assert!(problem(&dir.0.join("Gone.sps")).contains("Gone.sps could not be found"));
    }

    #[test]
    fn a_damaged_songbook_or_document_is_refused_in_the_language_set_and_logged_in_english() {
        use crate::i18n::{Language, english_of, with_language};
        use sp_model::songbook_examples::SONGBOOK;
        let dir = TempDir::new("damaged-es");
        // File › Import says the refusal of a file alone as the import gives it.
        let book = dir.write("Roto.sps", &SONGBOOK[..5 * 1024]);
        let said = with_language(Language::Spanish, || import_songbook(&book).err().unwrap());
        assert_eq!(
            said,
            "No se pudo leer Roto.sps (el archivo está incompleto o dañado (una fila es más larga que el archivo))."
        );
        let english = "Roto.sps could not be read (the file is cut short or damaged (a row is longer than the file)).";
        assert_eq!(english_of(&said), english, "the log's words");
        assert_eq!(
            crate::applog::file_kind::noted(&said, Some("5 KB, SQLite")),
            "Roto.sps could not be read (the file is cut short or damaged (a row is longer than the file)) (5 KB, SQLite)"
        );
        // The reason alone, for Settings › Song files, is kept as what it is.
        let refused = read_songbook_file(&book).err().unwrap();
        assert_eq!(refused.why, Why::Reader(sp_model::Reason::RowLongerThanFile));
        assert_eq!(refused.why.english(), "the file is cut short or damaged (a row is longer than the file)");
        // A song document that isn't one.
        let document = dir.write("Roto.pro", &[0x0B]);
        let said = with_language(Language::Spanish, || import_file(&document).err().unwrap());
        assert_eq!(said, "No se pudo leer Roto.pro (el archivo está dañado o no es un documento de canción).");
        assert_eq!(english_of(&said), "Roto.pro could not be read (the file is damaged or isn't a song document).");
        // A song file a newer SoftPresenter made.
        let newer = format!(r#"{{"format":"softpresenter-presentation","version":{}}}"#, sp_model::FORMAT_VERSION + 1);
        let song = dir.write("Nueva.sppres", newer.as_bytes());
        let said = with_language(Language::Russian, || read_song_file(&song).err().unwrap());
        assert_eq!(
            said,
            format!(
                "файл песни сделан более новой версией SoftPresenter (формат {}; эта версия читает до {})",
                sp_model::FORMAT_VERSION + 1,
                sp_model::FORMAT_VERSION
            )
        );
    }

    #[test]
    fn a_zip_of_songbooks_comes_in_as_its_songbooks() {
        use std::io::Write;

        use sp_model::songbook_examples::{DATABASE, SONGBOOK};
        let dir = TempDir::new("songbook-zips");
        let zip_of = |name: &str, entries: &[(&str, &[u8])]| {
            let path = dir.0.join(name);
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (name, bytes) in entries {
                zip.start_file(*name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
            zip.finish().unwrap();
            path
        };
        // Two songbooks, one in a folder, beside files that aren't: a Mac's shadow file, a
        // hidden one, a note, and a file with a songbook's ending that isn't one.
        let path = zip_of(
            "Пісні.zip",
            &[
                ("Zkouška.sps", SONGBOOK),
                ("__MACOSX/._Zkouška.sps", b"shadow"),
                (".hidden.sps", b"hidden"),
                ("Read me.txt", b"A note"),
                ("Старі/spData.sqlite", DATABASE),
                ("Broken.sps", b"not a songbook at all"),
            ],
        );
        assert!(is_songbook(&path) && is_importable(&path));
        assert_eq!(crate::file_drop::kind_of(&path), crate::file_drop::Kind::Song);
        let all = import_songbook(&path).unwrap();
        assert_eq!(all.songs.len(), 7 + 224);
        assert_eq!(all.songs[1].0.title, "1. První píseň");
        assert_eq!(all.songs[1].1.as_deref(), Some("Zpěvník pro zkoušku"));
        assert!(
            all.songs.iter().any(|(song, book)| song.title == "7. Ранок" && book.as_deref() == Some("Ранкові пісні"))
        );
        assert_eq!(all.cautions, ["Broken.sps in Пісні.zip isn't a SoftProjector songbook SoftPresenter can read."]);
        // A zip of other things isn't taken for songs, and asked for anyway says why.
        let other = zip_of("Photos.zip", &[("Sky.png", b"a picture"), ("Notes.txt", b"words")]);
        assert!(!is_songbook(&other) && !is_importable(&other));
        assert!(import_songbook(&other).err().unwrap().contains("Photos.zip has no SoftProjector songbook in it"));
        let not_zip = dir.write("Not.zip", b"not a zip");
        assert!(!is_songbook(&not_zip));
        assert!(import_songbook(&not_zip).err().unwrap().contains("has no SoftProjector songbook"));
        // A zip whose only songbook can't be read gives that as the problem.
        let bad = zip_of("Bad.zip", &[("Cut.sps", &SONGBOOK[..5 * 1024])]);
        assert!(is_songbook(&bad));
        let problem = import_songbook(&bad).err().unwrap();
        assert!(problem.starts_with("Cut.sps in Bad.zip could not be read (the file is cut short"), "{problem}");
        // A zip inside a zip is not opened.
        let inner = std::fs::read(&path).unwrap();
        let nested = zip_of("Nested.zip", &[("Inner.sps", &inner)]);
        assert!(import_songbook(&nested).err().unwrap().contains("the zip is damaged"));
        // One songbook imports as itself when asked for as one song: it holds many.
        assert!(import_file(&path).unwrap_err().contains("holds many songs"));
    }

    #[test]
    fn a_songbook_kept_as_text_comes_in_zipped_or_not() {
        use std::io::Write;
        // The layout the songbooks offered for download are in; words written for this test.
        let text = "##3\n##Пісні для перевірки\n##Написано для тестів\n\
            2#$#Друга#$#0#$#D#$#Олена#$#Іван#$#Куплет 1 @%Сонце встає@%над полем@$Приспів@%Радій, радій@$Куплет 2@%Вечір настав\n\
            1#$#Перша#$##$##$##$##$#Куплет 1@%Ранок над полем\n";
        let dir = TempDir::new("text-songbooks");
        let check = |book: Songbook| {
            assert!(book.cautions.is_empty(), "{:?}", book.cautions);
            let titles: Vec<&str> = book.songs.iter().map(|(song, _)| song.title.as_str()).collect();
            assert_eq!(titles, ["1. Перша", "2. Друга"]);
            assert!(book.songs.iter().all(|(_, book)| book.as_deref() == Some("Пісні для перевірки")));
            let second = &book.songs[1].0;
            assert_eq!(second.copyright.author, "Олена / Іван");
            assert_eq!(
                second.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
                ["Куплет 1", "Приспів", "Куплет 2"]
            );
            assert_eq!(second.groups[0].slides[0].text_for(&Role::primary()), Some("Сонце встає\nнад полем"));
            assert_eq!(second.arrangements[0].groups.len(), 4, "the chorus after each verse");
        };
        check(import_songbook(&dir.write("Пісні.sps", text.as_bytes())).unwrap());
        let zipped = dir.0.join("pisni.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zipped).unwrap());
        zip.start_file("Пісні.sps", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        zip.finish().unwrap();
        // A zip of a songbook is songs, not a Bible and not anything else.
        assert_eq!(crate::file_drop::kind_of(&zipped), crate::file_drop::Kind::Song);
        check(import_songbook(&zipped).unwrap());
        // A songbook saved as XML says it isn't read.
        let xml = dir.write("New.sps", b"<?xml version=\"1.0\"?><spSongBook version=\"2.0\"></spSongBook>");
        assert!(
            import_songbook(&xml).err().unwrap().contains("New.sps could not be read (it is a songbook saved as XML")
        );
    }

    #[test]
    fn a_name_inside_a_zip_reads_as_it_was_written() {
        assert_eq!(zip_entry_name("Пісні/Збірка.sps".as_bytes()), "Пісні/Збірка.sps");
        // Not UTF-8: the zip's own old encoding, in which every byte is something.
        assert_eq!(zip_entry_name(b"Ges\x84nge f\x81r K\x94nig.sps"), "Gesänge für König.sps");
        assert_eq!(zip_entry_name(&[0x80, 0xff, b'.', b's', b'p', b's']), "Ç\u{a0}.sps");
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(zip_entry_name(&all).chars().count(), 256);
        assert!(is_songbook_entry("folder/Book.SPS") && is_songbook_entry("folder\\spData.sqlite"));
        assert!(
            !is_songbook_entry("__MACOSX/Book.sps")
                && !is_songbook_entry("a/.Book.sps")
                && !is_songbook_entry("Book.txt")
        );
    }

    #[test]
    fn import_songs_kinds_of_file_take_every_ending_a_song_comes_in_once() {
        let mut every = vec![
            SONG_EXTENSION,
            OLD_SONG_EXTENSION,
            RICH_TEXT_ENDING,
            PRO_ENDING,
            crate::pack::ENDING,
            openlyrics::ENDING,
        ];
        every.extend(TEXT_ENDINGS);
        every.extend(DOCUMENT_ENDINGS);
        every.extend(PRO_BUNDLE_ENDINGS);
        every.extend(SONGBOOK_ENDINGS);
        every.push(SONG_PACK_ENDING);
        every.push(SONGBOOK_ZIP_ENDING);
        let kinds = [song_file_endings(), bundle_endings(), words_endings()];
        for ending in &every {
            let found = kinds.iter().filter(|kind| kind.contains(ending)).count();
            assert_eq!(found, 1, "{ending} is in one kind of file");
        }
        assert_eq!(kinds.iter().map(Vec::len).sum::<usize>(), every.len(), "and nothing else");
        // Words from Text… is text, rich text and Word; a song bundle's ending is named once.
        assert_eq!(words_endings(), ["txt", "text", "rtf", "doc", "docx", "odt"]);
        assert_eq!(filter_name("Song bundles", &bundle_endings()), "Song bundles (.proBundle, .sppack)");
    }

    #[test]
    fn loads_a_file_with_title_from_name() {
        let dir = TempDir::new("file");
        let path = dir.write("Morning Song.txt", "[V]\nA\n--\nБ\n".as_bytes());
        let (songs, problems) = load_songs(&[path]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(songs[0].song.title, "Morning Song");
        assert_eq!(songs[0].song.slide_count(), 1);
    }

    #[test]
    fn loads_a_folder_sorted_and_only_txt() {
        let dir = TempDir::new("folder");
        dir.write("b.txt", b"B\n");
        dir.write("a.TXT", b"A\n");
        dir.write("notes.md", b"not a song\n");
        let (songs, problems) = load_songs(std::slice::from_ref(&dir.0));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(songs.iter().map(|s| s.song.title.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[test]
    fn missing_file_is_reported_and_skipped() {
        let dir = TempDir::new("missing");
        let good = dir.write("good.txt", b"A\n");
        let (songs, problems) = load_songs(&[dir.0.join("nope.txt"), good]);
        assert_eq!(songs.len(), 1);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("nope.txt"));
    }

    #[test]
    fn text_in_an_older_windows_encoding_is_read() {
        let dir = TempDir::new("cp1251");
        // "Свет над рекой" saved as Windows-1251, as older Russian files are.
        let path = dir.write(
            "old.txt",
            &[0xD1, 0xE2, 0xE5, 0xF2, b' ', 0xED, 0xE0, 0xE4, b' ', 0xF0, 0xE5, 0xEA, 0xEE, 0xE9, b'\n'],
        );
        let (songs, problems) = load_songs(&[path]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(songs[0].song.slide(0).unwrap().1.text_for(&Role::primary()), Some("Свет над рекой"));
    }

    #[test]
    fn text_imports_decode_lyric_references() {
        let dir = TempDir::new("lyric-references");
        let plain = dir.write("Plain.txt", b"[Verse 1]\nyou&#39;re &amp;#39;\n");
        let chords = dir.write("Chords.cho", b"{title: Tom &amp; Jerry}\n[G]you&#39;re &amp;#39;\n");
        let xml = dir.write(
            "Lyrics.xml",
            br#"<song xmlns="http://openlyrics.info/namespace/2009/song">
                <lyrics><verse name="v1"><lines>you&amp;#39;re &amp;amp;#39;</lines></verse></lyrics>
                </song>"#,
        );
        for (path, title) in [(plain, "Plain"), (chords, "Tom & Jerry"), (xml, "Lyrics")] {
            let song = import_file(&path).unwrap();
            assert_eq!(song.title, title);
            assert_eq!(song.slide(0).unwrap().1.text_for(&Role::primary()), Some("you're &#39;"));
        }
    }

    #[test]
    fn file_without_slides_is_reported() {
        let dir = TempDir::new("empty");
        let path = dir.write("empty.txt", b"\n\n[Verse]\n\n");
        let (songs, problems) = load_songs(&[path]);
        assert!(songs.is_empty());
        assert!(problems[0].contains("has no words in it"), "{problems:?}");
    }

    #[test]
    fn empty_folder_is_reported() {
        let dir = TempDir::new("emptyfolder");
        let (songs, problems) = load_songs(std::slice::from_ref(&dir.0));
        assert!(songs.is_empty());
        assert!(problems[0].contains("no songs in this folder"));
    }

    #[test]
    fn byte_order_mark_is_not_part_of_the_text() {
        let dir = TempDir::new("bom");
        let path = dir.write("bom.txt", "\u{feff}[Verse]\nA\n".as_bytes());
        let (songs, _) = load_songs(&[path]);
        assert_eq!(songs[0].song.groups[0].name, "Verse");
    }

    #[test]
    fn saving_writes_our_file_beside_the_text_file_and_leaves_the_text_alone() {
        let dir = TempDir::new("save");
        let path = dir.write("song.txt", "[Verse]\nOld\n".as_bytes());
        let (mut songs, _) = load_songs(std::slice::from_ref(&path));
        let mut edited = songs.remove(0).song.with_slide_text(0, "New words", "Новые слова").unwrap();
        edited.groups[0].slides[0].objects[0].frame =
            Some(sp_model::SlideRect { x: 10.0, y: 20.0, w: 300.0, h: 200.0 });
        let written = song_file_for(&path);
        assert_eq!(written, dir.0.join("song.sppres"));
        let writer = crate::writer::Writer::start(|| {});
        let song = edited.clone();
        let guard = crate::writer::Guard::Unchanged(None);
        writer.write(crate::writer::Save::new(written.clone(), crate::writer::Kind::Song, guard, move || {
            to_json(&song).into_bytes()
        }));
        writer.drain();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[Verse]\nOld\n", "the text file must not change");

        // Opening the text file again gives the edited song, moved object and all.
        let (again, problems) = load_songs(std::slice::from_ref(&path));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(again[0].song, edited);
        assert_eq!(again[0].path, written);

        let mut left: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, vec!["song.sppres", "song.txt"], "no temporary file should remain");
    }

    #[test]
    fn a_folder_reads_our_file_in_place_of_a_text_file_with_the_same_name() {
        let dir = TempDir::new("prefer");
        let a = dir.write("a.txt", b"From text\n");
        dir.write("b.txt", b"Only text\n");
        let edited = parse_song_text("a", "From our file\n");
        std::fs::write(song_file_for(&a), to_json(&edited)).unwrap();
        let (songs, problems) = load_songs(std::slice::from_ref(&dir.0));
        assert!(problems.is_empty(), "{problems:?}");
        let words: Vec<_> =
            songs.iter().map(|s| s.song.slide(0).unwrap().1.objects[0].as_text().unwrap().to_owned()).collect();
        assert_eq!(words, vec!["From our file", "Only text"]);
    }

    #[test]
    fn a_damaged_or_newer_song_file_is_reported_and_skipped() {
        let dir = TempDir::new("damaged");
        let bad = dir.write("bad.pcpres", b"{ not json");
        let newer = dir.write("newer.pcpres", br#"{"format":"softpresenter-presentation","version":99}"#);
        let (songs, problems) = load_songs(&[bad, newer]);
        assert!(songs.is_empty());
        assert!(problems[0].contains("not a SoftPresenter song file"), "{problems:?}");
        assert!(problems[1].contains("newer SoftPresenter"), "{problems:?}");
    }

    #[test]
    fn saving_into_a_missing_folder_is_reported() {
        let dir = TempDir::new("nosave");
        let file = song_file_for(&dir.0.join("gone").join("song.txt"));
        let writer = crate::writer::Writer::start(|| {});
        let guard = crate::writer::Guard::Any;
        writer.write(crate::writer::Save::new(file.clone(), crate::writer::Kind::Song, guard, || b"{}".to_vec()));
        writer.drain();
        let said = writer.finished().into_iter().find_map(|done| match done {
            crate::writer::Done::Failed { path, kind, error, .. } => Some(kind.problem(&path, &error)),
            _ => None,
        });
        let said = said.expect("the save failed");
        assert!(said.contains("could not be saved") && said.contains("song.sppres"), "{said}");
        assert!(!dir.0.join("gone").exists(), "no folder is made for a song outside the app's own");
    }

    #[test]
    fn sample_song_parses_with_both_languages() {
        let song = parse_song_text("Sample song", SAMPLE_SONG);
        assert!(song.slide_count() >= 6);
        assert!(song.slides().any(|(_, s)| s.text_for(&Role::translation()).is_some()));
        assert!(song.slides().any(|(_, s)| s.objects.len() == 1));
    }

    /// A song written for the tests, the size of a usual one: three parts of two slides, in two
    /// languages.
    fn test_song(n: usize) -> Presentation {
        let words = format!(
            "[Verse 1]\nMorning comes to field {n}\nThe lane runs down to the river\n--\nУтро приходит в поле {n}\nДорога бежит к реке\n\n\
             The gate is open wide\nThe swallows know the way\n--\nВорота открыты\nЛасточки знают путь\n\n\
             [Chorus]\nSing out, test song {n}\nOver the hills and home\n--\nПой, тестовая песня {n}\nЧерез холмы домой\n\n\
             Sing out, the day is long\nThe road will bring us home\n--\nПой, день долог\nДорога приведёт домой\n\n\
             [Verse 2]\nEvening falls on field {n}\nThe lamps are lit along the river\n--\nВечер на поле {n}\nФонари горят у реки\n\n\
             The gate is closing now\nThe swallows rest till day\n--\nВорота закрываются\nЛасточки спят до утра"
        );
        parse_song_text(&format!("Test Song {n:05}"), &words)
    }

    /// A presentation saved all day is there at the next start, one larger than earlier versions opened
    /// (16 MiB) too; and what no start would open is never written: the last good file stays whole.
    #[test]
    fn what_is_saved_opens_at_the_next_start_and_what_would_not_is_not_saved() {
        use crate::writer::{Done, Guard, Kind, Save, Writer};
        let dir = TempDir::new("large-songs");
        let mut song = parse_song_text("Tables", "Words\n");
        song.groups[0].slides[0].objects[0].set_text(&"Amen. ".repeat(3_000_000));
        let file = dir.0.join(format!("{}.{SONG_EXTENSION}", song.id));
        let writer = Writer::start(|| {});
        let save = |guard, content: Box<dyn FnOnce() -> Vec<u8> + Send>| {
            writer.write(Save::new(file.clone(), Kind::Song, guard, content));
            writer.drain();
            writer.finished().pop().expect("it ended")
        };
        let saved = song.clone();
        let done = save(Guard::Any, Box::new(move || sp_model::to_library_json(&saved).into_bytes()));
        let Done::Written { stamp, .. } = done else { panic!("written: {done:?}") };
        let size = std::fs::metadata(&file).unwrap().len();
        assert!(size > 16 * 1024 * 1024 && size < crate::whole_file::LARGEST_SONG, "{size}");
        let start = || crate::song_pack::SongFiles::at(&dir.0, None).songs();
        let read = start();
        assert_eq!(read.unreadable, []);
        assert!(read.songs.iter().map(|read| &read.song).eq([&song]), "it is there, whole");

        let too_large = || vec![b' '; crate::whole_file::LARGEST_SONG as usize + 1];
        let done = save(Guard::Unchanged(stamp), Box::new(too_large));
        assert!(matches!(&done, Done::TooLarge { path, .. } if *path == file), "{done:?}");
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1, "nothing half-written");
        assert!(start().songs.iter().map(|read| &read.song).eq([&song]), "the last good file is whole");
        // The next save, of a smaller one, goes over it as ever.
        assert!(matches!(save(Guard::Unchanged(stamp), Box::new(|| b"{}".to_vec())), Done::Written { .. }));
    }

    /// What is read from outside the library has its own, smaller limit.
    #[test]
    fn a_song_file_from_outside_is_not_read_past_its_own_limit() {
        let dir = TempDir::new("large-from-outside");
        let file = dir.0.join(format!("Large.{SONG_EXTENSION}"));
        std::fs::File::create(&file).unwrap().set_len(LARGEST_OWN_FROM_OUTSIDE + 1).unwrap();
        assert_eq!(read_song_file(&file).unwrap_err(), "too large to be a song file");
        // (The library's reader takes it, to find that it is no song.)
        assert!(!read_library_song(&file).unwrap_err().contains("too large"));
    }

    /// A library made for the tests, in the order its files are read: `good` songs, and spread
    /// among them from the first file to the last every kind of file that can't be read, a file
    /// whose name isn't text where the system allows one, a second copy of a song under another
    /// name, and a file listed twice.
    fn a_library_with_every_kind_of_file(dir: &TempDir, good: usize) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = (0..good)
            .map(|n| {
                let song = test_song(n);
                dir.write(&format!("{}.{SONG_EXTENSION}", song.id), to_json(&song).as_bytes())
            })
            .collect();
        let mut broken = Vec::new();
        let id = sp_model::Uuid::new_v4();
        broken.push(dir.write(&format!("{id}.{SONG_EXTENSION}"), b"{\"format\": \"softpresenter-pres"));
        broken.push(dir.write(&format!("Empty.{SONG_EXTENSION}"), b""));
        let newer = format!(
            r#"{{"format":"softpresenter-presentation","version":999,"id":"{}","title":"Evening Hymn"}}"#,
            sp_model::Uuid::new_v4()
        );
        broken.push(dir.write(&format!("Newer.{SONG_EXTENSION}"), newer.as_bytes()));
        broken.push(dir.write(&format!("Other.{SONG_EXTENSION}"), br#"{"format":"a-shopping-list","version":1}"#));
        broken.push(dir.write(&format!("No version.{SONG_EXTENSION}"), br#"{"format":"softpresenter-presentation"}"#));
        let damaged = br#"{"format":"softpresenter-presentation","version":1,"title":5}"#;
        broken.push(dir.write(&format!("Damaged.{SONG_EXTENSION}"), damaged));
        let mut empty = parse_song_text("No Slides", "Words\n");
        empty.groups.clear();
        paths.push(dir.write(&format!("No Slides.{SONG_EXTENSION}"), to_json(&empty).as_bytes()));
        let mut missing_groups: serde_json::Value = serde_json::from_str(&to_json(&empty)).unwrap();
        assert!(missing_groups.as_object_mut().unwrap().remove("groups").is_some());
        missing_groups["title"] = serde_json::json!("Missing groups");
        broken.push(dir.write(&format!("Missing groups.{SONG_EXTENSION}"), missing_groups.to_string().as_bytes()));
        let large = dir.0.join(format!("Large.{SONG_EXTENSION}"));
        std::fs::File::create(&large).unwrap().set_len(crate::whole_file::LARGEST_SONG + 1).unwrap();
        broken.push(large);
        let folder = dir.0.join(format!("Folder.{SONG_EXTENSION}"));
        std::fs::create_dir_all(&folder).unwrap();
        broken.push(folder);
        broken.push(dir.0.join(format!("Gone.{SONG_EXTENSION}")));
        broken.push(dir.write(&format!("Не текст ☼.{SONG_EXTENSION}"), &[0xff, 0xfe, 0x00, 0x7b, 0x80]));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            use std::os::unix::fs::PermissionsExt;
            let locked = test_song(good + 1);
            let path = dir.write(&format!("{}.{SONG_EXTENSION}", locked.id), to_json(&locked).as_bytes());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
            broken.push(path);
            // Not text: Linux keeps such a name, a Mac refuses to make one.
            let odd = dir.0.join(std::ffi::OsStr::from_bytes(b"Caf\xe9 \xff.sppres"));
            if std::fs::write(&odd, b"{\"format\": \"softpresenter-pres").is_ok() {
                broken.push(odd);
            }
        }
        let first = paths[0].clone();
        let copy = dir.0.join(format!("Copy of the first.{SONG_EXTENSION}"));
        std::fs::copy(&first, &copy).unwrap();
        broken.push(copy);
        broken.push(paths[good / 2].clone());
        let gap = good / broken.len();
        for (n, path) in broken.into_iter().enumerate().rev() {
            paths.insert(n * gap, path);
        }
        let last = dir.write(&format!("Last.{SONG_EXTENSION}"), b"[]");
        paths.push(last);
        paths
    }

    /// The library read by several threads at once is, to the byte, the library read by one:
    /// the same songs from the same files in the same order, and each file that can't be read
    /// with the same title, id and reason, in the language of the thread that asked.
    #[test]
    fn the_library_read_by_several_threads_is_the_one_read_by_one() {
        use crate::i18n::{Language, with_language};
        let dir = TempDir::new("library-by-threads");
        let paths = a_library_with_every_kind_of_file(&dir, 500);
        let read = |readers: usize| {
            let (songs, unreadable) = with_language(Language::Russian, || load_library_by(&paths, readers));
            let songs: Vec<(PathBuf, String)> =
                songs.iter().map(|loaded| (loaded.path.clone(), to_json(&loaded.song))).collect();
            (songs, unreadable)
        };
        let (songs, unreadable) = read(1);
        assert!(songs.len() >= 503, "the songs, the empty one, the copy and the one listed twice: {}", songs.len());
        assert!(unreadable.len() >= 12, "each kind that can't be read: {unreadable:?}");
        assert_eq!(songs.len() + unreadable.len(), paths.len(), "every file is told of");
        let reason_of = |title: &str| unreadable.iter().find(|u| u.title == title).map(|u| u.reason.as_str());
        assert_eq!(reason_of("No Slides"), None);
        let empty_path = dir.0.join(format!("No Slides.{SONG_EXTENSION}"));
        let (_, empty) = songs.iter().find(|(path, _)| *path == empty_path).unwrap();
        let empty = from_json(empty).unwrap();
        assert_eq!(empty.title, "No Slides");
        assert_eq!(empty.slide_count(), 0);
        assert_eq!(reason_of("Large"), Some("слишком большой для файла песни"));
        assert_eq!(reason_of("Evening Hymn").map(|reason| reason.contains("SoftPresenter")), Some(true));
        for readers in [2, 3, 7, 8, 13, paths.len(), paths.len() + 5] {
            let (by_several, unreadable_by_several) = read(readers);
            assert!(
                by_several == songs,
                "{readers} threads: {} songs, not {}, the first different at {:?}",
                by_several.len(),
                songs.len(),
                by_several.iter().zip(&songs).position(|(a, b)| a != b)
            );
            assert_eq!(unreadable_by_several, unreadable, "{readers} threads");
        }
        assert_eq!(load_library(&paths).0.len(), songs.len(), "by as many as a library that big gets");
    }

    /// The stamps the start takes from the library's reads (`Loaded::stamp`) are the ones it
    /// took before by asking the system about each song file again once all were read: for every
    /// kind of file, read by one thread or by several; and a file that couldn't be read (broken,
    /// empty, too large, a folder, gone, locked) is noted by neither, as the start never noted
    /// one. Nothing touches the files between the reads and the second look.
    #[test]
    fn the_stamps_taken_with_the_reads_are_the_ones_a_second_look_takes() {
        use crate::outside::{Stamps, same, stamp};
        let dir = TempDir::new("library-stamps");
        let paths = a_library_with_every_kind_of_file(&dir, 200);
        for readers in [1, 4] {
            let (songs, unreadable) = load_library_by(&paths, readers);
            assert!(songs.len() >= 202 && unreadable.len() >= 12, "{} songs, {unreadable:?}", songs.len());
            // As the start notes them now, and as it noted them before.
            let (mut taken, mut looked) = (Stamps::default(), Stamps::default());
            for loaded in &songs {
                let again = stamp(&song_file_for(&loaded.path));
                assert!(again.is_some(), "{} has a stamp", loaded.path.display());
                assert!(same(loaded.stamp, again), "{}, {readers} readers", loaded.path.display());
                taken.note_as(&loaded.path, loaded.stamp);
                looked.note(&song_file_for(&loaded.path));
            }
            assert_eq!(taken, looked, "{readers} readers");
            for file in &unreadable {
                assert_eq!(taken.check(&file.path), looked.check(&file.path), "{}", file.path.display());
                assert!(!songs.iter().any(|loaded| loaded.path == file.path), "{}", file.path.display());
            }
        }
    }

    /// Whatever the number of threads, everything comes back in its order; with one, all of it is
    /// taken on the calling thread and no thread is started.
    #[test]
    fn items_come_back_in_their_order_however_many_threads_take_them() {
        let here = std::thread::current().id();
        for count in [0, 1, 2, 7, 64, 65, 129, 1000] {
            let items: Vec<usize> = (0..count).collect();
            for threads in [0, 1, 2, 3, 8, 13, count + 1] {
                let taken = in_order(&items, threads, |&n| (n, std::thread::current().id()));
                let order: Vec<usize> = taken.iter().map(|(n, _)| *n).collect();
                assert_eq!(order, items, "{count} items by {threads} threads");
                let elsewhere = taken.iter().filter(|(_, thread)| *thread != here).count();
                if threads <= 1 || count <= 1 {
                    assert_eq!(elsewhere, 0, "{count} items by {threads} threads: all taken here");
                } else {
                    assert!(elsewhere > 0, "{count} items by {threads} threads: some taken by the others");
                }
            }
        }
    }

    /// A panic while a file is read, on the calling thread or another, is the caller's, with its
    /// own words: the start stops as it did when the files were read one after another, and never
    /// goes on with part of the library.
    #[test]
    fn a_panic_in_any_run_is_the_callers_and_nothing_is_given_back() {
        let items: Vec<usize> = (0..100).collect();
        for threads in [1, 4] {
            for at in [0, 99] {
                let caught = std::panic::catch_unwind(|| {
                    in_order(&items, threads, |&n| if n == at { panic!("item {n} could not be taken") } else { n })
                });
                let panic = caught.expect_err("the panic reaches the caller");
                assert_eq!(
                    panic.downcast_ref::<String>().map(String::as_str),
                    Some(format!("item {at} could not be taken").as_str()),
                    "{threads} threads, at {at}"
                );
            }
        }
    }

    #[test]
    fn a_small_library_is_read_on_the_calling_thread() {
        for files in [0, 1, FILES_PER_READER, FILES_PER_READER * 2 - 1] {
            assert_eq!(library_readers(files), 1, "{files} files");
        }
        assert_eq!(library_readers(FILES_PER_READER * 2), 2);
        assert!((2..=8).contains(&library_readers(10_000)), "{}", library_readers(10_000));
    }

    /// How long 10,000 song files take to read, by one thread and by as many as a library that
    /// big gets, and a few small libraries by one and by two. Run by hand, in a release build:
    /// `cargo test --release -p sp-app --bins load::tests::reading_ten_thousand -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, run by hand"]
    fn reading_ten_thousand_songs_by_one_thread_and_by_several() {
        use std::time::{Duration, Instant};
        const SONGS: usize = 10_000;
        let dir = TempDir::new("ten-thousand-songs");
        let paths: Vec<PathBuf> = (0..SONGS)
            .map(|n| {
                let song = test_song(n);
                dir.write(&format!("{}.{SONG_EXTENSION}", song.id), to_json(&song).as_bytes())
            })
            .collect();
        let bytes: u64 = paths.iter().map(|path| std::fs::metadata(path).map_or(0, |meta| meta.len())).sum();
        let time = |paths: &[PathBuf], readers: usize| {
            let began = Instant::now();
            let (songs, unreadable) = load_library_by(paths, readers);
            let took = began.elapsed();
            assert_eq!((songs.len(), unreadable.len()), (paths.len(), 0));
            took
        };
        let ms =
            |all: &[Duration]| all.iter().map(|took| format!("{:.1}", took.as_secs_f64() * 1000.0)).collect::<Vec<_>>();
        let readers = library_readers(SONGS);
        let _warm = time(&paths, readers);
        let (mut by_one, mut by_several) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            by_one.push(time(&paths, 1));
            by_several.push(time(&paths, readers));
        }
        println!(
            "{SONGS} song files of {} bytes on average; {} processors; {readers} readers.\n  by one thread (ms): {:?}\n  by {readers} threads (ms): {:?}",
            bytes / SONGS as u64,
            std::thread::available_parallelism().map_or(0, |n| n.get()),
            ms(&by_one),
            ms(&by_several),
        );
        for small in [32, 64, 128, 256] {
            let paths = &paths[..small];
            let (mut by_one, mut by_two) = (Vec::new(), Vec::new());
            for _ in 0..20 {
                by_one.push(time(paths, 1));
                by_two.push(time(paths, 2));
            }
            by_one.sort();
            by_two.sort();
            println!(
                "  {small} files, the middle of 20 runs (ms): by one {:?}, by two {:?}",
                ms(&by_one[10..11]),
                ms(&by_two[10..11])
            );
        }
    }
}
