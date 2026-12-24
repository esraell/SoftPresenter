//! A song library EasyWorship keeps in two databases side by side, `Songs.db` and `SongWords.db`
//! (6 and later: `sp_model::read_song_database` reads them) or `Songs.DB` and `Songs.MB` (2009 and
//! older: `sp_model::read_older_song_database`): telling the pair from any other
//! file, and reading it without a trace. Both files are opened for reading only and read whole
//! into memory at once, so nothing of theirs is changed or locked, and no file is left beside
//! them. While the program has them open with changes not yet in them (a `-wal` or `-journal`
//! file beside one), or they change while they are read, nothing is read: half of a library is
//! never brought in as if it were all.

use std::io::Read;
use std::path::{Path, PathBuf};

use super::library::ReadEach;
use super::{Caution, EachSong, Refused, Why};
use crate::i18n::{count, t, tf, tn};
use sp_model::NoWords;
use sp_model::carried::{Carried, CarriedSong, Said};

/// The two files' names, in any case.
const SONGS: &str = "songs.db";
const WORDS: &str = "songwords.db";
/// What the same program's older versions keep beside their `Songs.DB`, a database of another
/// kind.
const OLDER_WORDS: &str = "songs.mb";

/// The largest of the two files that is read: some twenty times the largest libraries there are
/// (5,000 songs come to about 20 MB).
const LARGEST: u64 = 256 * 1024 * 1024;
/// How often the files are read again when they changed while they were read.
const TRIES: usize = 3;

fn is_named(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|have| have.eq_ignore_ascii_case(name))
}

/// The file of that name (in any case) beside `path`.
fn beside(path: &Path, name: &str) -> Option<PathBuf> {
    let exact = path.with_file_name(match name {
        SONGS => "Songs.db",
        WORDS => "SongWords.db",
        _ => "Songs.MB",
    });
    if exact.is_file() {
        return Some(exact);
    }
    // A disk that tells capitals apart has them as they were copied.
    let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|entry| is_named(entry, name) && entry.is_file())
}

/// True for either of the two files, by its name: what an import is given is told by
/// [`read_each`] what is wrong with it, if anything.
pub fn is_one(path: &Path) -> bool {
    is_named(path, SONGS) || is_named(path, WORDS)
}

/// True for a `Songs.db` with its other file beside it, of this kind or the older one: what a
/// search of the computer lists. Any other `Songs.db` may be any program's.
pub fn is_library(path: &Path) -> bool {
    is_named(path, SONGS) && words_file(path).is_some()
}

/// The other file of a `Songs.db`, when it is there.
pub fn words_file(songs: &Path) -> Option<PathBuf> {
    beside(songs, WORDS).or_else(|| beside(songs, OLDER_WORDS))
}

/// Takes each `SongWords.db` whose `Songs.db` is among the files too out of them: the two are one
/// library.
pub fn once_each(files: &mut Vec<(PathBuf, Option<String>)>) {
    let folders: std::collections::HashSet<PathBuf> =
        files.iter().filter(|(file, _)| is_named(file, SONGS)).filter_map(|(file, _)| folder_of(file)).collect();
    files.retain(|(file, _)| !is_named(file, WORDS) || !folder_of(file).is_some_and(|at| folders.contains(&at)));
}

fn folder_of(file: &Path) -> Option<PathBuf> {
    file.parent().map(Path::to_owned)
}

/// Every song of the library `path` is a file of, handed to `each` as it is made, with those
/// that can't come and why. `until` is asked while the files are read too, a piece at a time.
/// After them, how many songs don't say which alphabet they are in, if any.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let refused = |why: Why| {
        let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let said = match &why {
            Why::OpenElsewhere => tf(
                "notices.import.open_elsewhere",
                "{name} is open in EasyWorship, or was when it was copied. Close EasyWorship first, then try again.",
                &[("name", &name)],
            ),
            why => tf(
                "notices.import.unreadable",
                "{name} could not be read ({error}).",
                &[("name", &name), ("error", &why.words())],
            ),
        };
        Refused { said, why }
    };
    let songs = if is_named(path, WORDS) { beside(path, SONGS) } else { Some(path.to_owned()) };
    let Some(songs) = songs else { return Err(refused(Why::OtherFileMissing)) };
    let Some(words) = words_file(&songs) else { return Err(refused(Why::OtherFileMissing)) };
    let older = is_named(&words, OLDER_WORDS);
    let Some((songs, words)) = read_both(&songs, &words, until, &|| {}).map_err(refused)? else { return Ok(()) };
    let mut song = |song: CarriedSong| each(Carried::Song(Box::new(song)));
    let read = if older {
        sp_model::read_older_song_database(&songs, &words, until, &mut song)
    } else {
        sp_model::read_song_database(&songs, &words, until, &mut song).map(|()| None)
    };
    if let Some(said) = read.map_err(|reason| refused(Why::Reader(reason)))? {
        each(Carried::Said(said));
    }
    Ok(())
}

/// What a file looks like from outside, to tell whether it changed.
pub(super) type Look = (u64, Option<std::time::SystemTime>);

pub(super) fn look(path: &Path) -> Result<Look, Why> {
    let meta = std::fs::metadata(path).map_err(|e| Why::System(e.to_string()))?;
    Ok((meta.len(), meta.modified().ok()))
}

/// The bytes of the two files, the songs' first.
type Both = (Vec<u8>, Vec<u8>);

/// Both files as they are at one moment, or nothing once `until` says to stop. `between`: called
/// when both are read (tests change them there).
fn read_both(songs: &Path, words: &Path, until: &dyn Fn() -> bool, between: &dyn Fn()) -> Result<Option<Both>, Why> {
    let waiting = || has_changes_waiting(songs) || has_changes_waiting(words);
    let read = read_at_one_moment(&[songs, words], &waiting, until, between)?;
    Ok(read.and_then(|files| <[Vec<u8>; 2]>::try_from(files).ok()).map(|[songs, words]| (songs, words)))
}

/// These files, each whole, as they are at one moment, or nothing once `until` says to stop;
/// [`Why::OpenElsewhere`] when they keep changing, or `waiting` says that changes aren't in them
/// yet. `between`: called when all are read (tests change them there).
pub(super) fn read_at_one_moment(
    files: &[&Path],
    waiting: &dyn Fn() -> bool,
    until: &dyn Fn() -> bool,
    between: &dyn Fn(),
) -> Result<Option<Vec<Vec<u8>>>, Why> {
    let looks = || files.iter().map(|file| look(file)).collect::<Result<Vec<Look>, Why>>();
    for _ in 0..TRIES {
        if waiting() {
            return Err(Why::OpenElsewhere);
        }
        let before = looks()?;
        let read = files.iter().map(|file| read_whole(file, until)).collect::<Result<Vec<_>, Why>>()?;
        if until() {
            return Ok(None);
        }
        between();
        if before == looks()? && !waiting() {
            return Ok(Some(read));
        }
    }
    Err(Why::OpenElsewhere)
}

/// The file's bytes, read a piece at a time (from a slow place a whole one takes minutes); only
/// some of them once `until` says to stop.
fn read_whole(path: &Path, until: &dyn Fn() -> bool) -> Result<Vec<u8>, Why> {
    const PIECE: u64 = 1024 * 1024;
    let system = |e: std::io::Error| Why::System(e.to_string());
    let mut file = std::fs::File::open(path).map_err(system)?;
    let mut bytes = Vec::new();
    while !until() && file.by_ref().take(PIECE).read_to_end(&mut bytes).map_err(system)? > 0 {
        if bytes.len() as u64 > LARGEST {
            return Err(Why::Reader(sp_model::Reason::TooMuch));
        }
    }
    Ok(bytes)
}

/// Whether an SQLite database has changes that aren't in it yet: a write-ahead log with anything in
/// it, or a journal of a change under way (one kept from a change that ended starts with nothing). A
/// journal that can't be read may be one.
/// A database given as a link has them beside the file it leads to, or, where the system opens it by
/// the link's own name (Windows), beside the link: both places are looked in.
pub(crate) fn has_changes_waiting(database: &Path) -> bool {
    let real = std::fs::canonicalize(database).ok().filter(|real| real != database);
    std::iter::once(database.to_owned()).chain(real).any(|database| has_changes_beside(&database))
}

fn has_changes_beside(database: &Path) -> bool {
    const JOURNAL: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];
    // (Only a file is opened: a pipe of that name would never end.)
    let other = |ending: &str| {
        let mut name = database.as_os_str().to_owned();
        name.push(ending);
        Some(PathBuf::from(name))
            .filter(|name| std::fs::metadata(name).is_ok_and(|meta| meta.is_file() && meta.len() > 0))
    };
    if other("-wal").is_some() {
        return true;
    }
    let Some(journal) = other("-journal") else { return false };
    let mut head = Vec::new();
    let read = std::fs::File::open(journal).and_then(|file| file.take(8).read_to_end(&mut head));
    read.is_err() || head == JOURNAL
}

/// Why a song has no words to bring, as the end of a sentence or on its own.
pub fn no_words(why: NoWords) -> &'static str {
    match why {
        NoWords::Missing => t("notices.import.no_words.missing", "it has no words there"),
        NoWords::Empty => t("notices.import.no_words.empty", "its words are empty"),
        NoWords::TooLong => t("notices.import.no_words.too_long", "it is too long to be a song"),
        NoWords::Letters => t("notices.import.no_words.letters", "some of its letters can\u{2019}t be read"),
        NoWords::Damaged => t("notices.import.no_words.damaged", "its words are damaged in the file"),
        NoWords::InCloud => t(
            "notices.import.no_words.in_cloud",
            "it is only in the cloud: have the cloud drive keep its folder on this computer, then look again",
        ),
        NoWords::Unlisted => {
            t("notices.import.no_words.unlisted", "words left there of a song that is no longer in the list")
        }
    }
}

/// What an import of files says when a library doesn't say which alphabet its songs are in.
/// Without a line of one, as what it says goes into the log too (Find's row shows one,
/// `load::said_words`).
fn letters_unsure(path: &Path, songs: usize) -> String {
    let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    tn(
        "notices.import.letters_unsure",
        songs as u64,
        "{name} doesn\u{2019}t say which alphabet {n} of its songs is written in: check that it came in right.",
        "{name} doesn\u{2019}t say which alphabet {n} of its songs are written in: check that they came in right.",
        &[("name", &name)],
    )
}

/// The title a song left out is named by.
pub fn title_words(title: &str) -> String {
    if title.is_empty() { t("notices.import.no_title", "A song without a title").to_owned() } else { title.to_owned() }
}

/// What is said of songs that came in without a part that has a name and no words: each song's
/// title and those names, the first few by name. `None` when there are none.
pub fn wordless_words(songs: &[(String, Vec<String>)]) -> Option<String> {
    const NAMED: usize = 3;
    let mut named: Vec<String> = songs
        .iter()
        .take(NAMED)
        .map(|(title, parts)| format!("{} ({})", title_words(title), parts.join(", ")))
        .collect();
    if songs.len() > NAMED {
        named.push(tf("notices.import.and_more", "and {n} more", &[("n", &count((songs.len() - NAMED) as u64))]));
    }
    (!songs.is_empty()).then(|| {
        tn(
            "notices.import.wordless",
            songs.len() as u64,
            "{n} song has a part with a name and no words, which was left out: {list}.",
            "{n} songs have parts with a name and no words, which were left out: {list}.",
            &[("list", &named.join("; "))],
        )
    })
}

/// [`import`], with each of these readers in turn: two programs may keep their libraries in one
/// folder. One that is refused is said beside what the others give; when none gives a song, that is
/// the answer.
pub(super) fn import_all(
    path: &Path,
    readers: &[ReadEach],
    until: &dyn Fn() -> bool,
    each: EachSong,
) -> Result<Vec<Caution>, Refused> {
    let (mut cautions, mut refused, mut read) = (Vec::new(), Vec::<Refused>::new(), false);
    for read_each in readers {
        match import(path, *read_each, until, &mut *each) {
            Ok(said) => {
                read = true;
                cautions.extend(said);
            }
            Err(why) => refused.push(why),
        }
    }
    if !read && !refused.is_empty() {
        let said: Vec<&str> = refused.iter().map(|refused| refused.said.as_str()).collect();
        return Err(Refused { said: said.join(" "), why: refused[0].why.clone() });
    }
    let said = refused.into_iter().filter(|refused| refused.why != Why::NoSongs).map(|refused| refused.said);
    cautions.extend(said.map(|said| Caution { short: said.clone(), said, whole_file: false }));
    Ok(cautions)
}

/// The songs of the library `read_each` reads for an import of files, and what is said of those left
/// out, the first few by name (Find songs on this computer lists every one), and of what else is
/// there and doesn't come.
fn import(path: &Path, read_each: ReadEach, until: &dyn Fn() -> bool, each: EachSong) -> Result<Vec<Caution>, Refused> {
    const NAMED: usize = 5;
    let (mut lists, mut behind) = (0_usize, Vec::new());
    let (mut came, mut left, mut wordless) = (0_usize, Vec::new(), Vec::new());
    let mut unsure = None;
    read_each(path, until, &mut |carried| match carried {
        Carried::Song(stored) => {
            stored.left.into_iter().for_each(|kind| super::add_left(&mut behind, kind));
            match stored.song {
                Ok(song) => {
                    came += 1;
                    if !stored.wordless.is_empty() {
                        wordless.push((song.title.clone(), stored.wordless));
                    }
                    each(song, stored.library);
                }
                Err(why) => left.push((stored.title, why)),
            }
        }
        Carried::Said(Said::UnsureLetters { songs, .. }) => unsure = Some(letters_unsure(path, songs)),
        Carried::Playlist(_) => lists += 1,
        Carried::Left(kind) => super::add_left(&mut behind, kind),
        // None of the readers asked here hands over any of these.
        Carried::Said(_) | Carried::Media(_) | Carried::Look(_) => {}
    })?;
    let caution = |said: String| Caution { short: said.clone(), said, whole_file: false };
    let lists = (lists > 0).then(|| {
        tn(
            "notices.import.lists_by_find",
            lists as u64,
            "{name} has {n} playlist too: Settings \u{203a} Song files \u{203a} Find brings it in.",
            "{name} has {n} playlists too: Settings \u{203a} Song files \u{203a} Find brings them in.",
            &[("name", &super::file_name(path))],
        )
    });
    let behind = crate::import_report::also_there(behind.iter().map(|left| (left.kind.name(), left.count)))
        .map(|said| format!("{}: {said}", super::file_name(path)));
    let said = unsure.into_iter().chain(wordless_words(&wordless)).chain(lists).chain(behind);
    let mut cautions: Vec<Caution> = said.map(caution).collect();
    if left.is_empty() {
        if came == 0 && !until() {
            let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let said = tf("notices.import.no_songs", "{name} has no songs in it.", &[("name", &name)]);
            return Err(Refused { said, why: Why::NoSongs });
        }
        return Ok(cautions);
    }
    let mut named: Vec<String> =
        left.iter().take(NAMED).map(|(title, why)| format!("{} ({})", title_words(title), no_words(*why))).collect();
    if left.len() > NAMED {
        named.push(tf(
            "notices.import.left_more",
            "and {n} more, all listed by Settings \u{203a} Song files \u{203a} Find",
            &[("n", &count((left.len() - NAMED) as u64))],
        ));
    }
    let said = tn(
        "notices.import.left_out",
        left.len() as u64,
        "{n} song was left out: {list}.",
        "{n} songs were left out: {list}.",
        &[("list", &named.join("; "))],
    );
    cautions.insert(0, caution(said));
    Ok(cautions)
}

#[cfg(test)]
mod tests;
