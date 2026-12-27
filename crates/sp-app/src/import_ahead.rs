//! Song files, songbooks and song bundles being imported are read on a thread of their own
//! (`bringing`), and so are the pictures and videos their slides show put in the library: a
//! folder of songs, a songbook of thousands or a gigabyte of videos holds up neither Next nor
//! Clear. The window's thread then takes the songs in, a few at a time (`coming_in`), with no file
//! looked at any more. A song pack's files are put in the library the same way (`pack_keep`).
//!
//! What a thread puts there is kept once a song shows it; what no song came to show goes again
//! ([`crate::pack::Brought`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use sp_model::{
    Announced, Arrangement, Group, Object, ObjectKind, Presentation, ShowAction, Slide, SongTextMode, TextSpan, Uuid,
};

use crate::coming_in::ComingIn;
use crate::load::{self, Files, Lookup};
use crate::pack::{self, Brought};
use crate::{Imported, SongRead, SongsTo, bundle, i18n, pro_media, service};

/// The largest picture or video a song document shows that is copied into the library as its
/// song comes in. A larger one (a long video) is shown from where it is, and the notice says so.
const MOST_COPIED: u64 = 300 * 1024 * 1024;

/// What is to be read, and what the library has, to tell which songs are new.
pub(crate) struct Asked {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) mode: SongTextMode,
    pub(crate) data: Option<PathBuf>,
    pub(crate) songs: Vec<(usize, Arc<Presentation>)>,
    pub(crate) ids: HashSet<Uuid>,
    /// The files of its media bin.
    pub(crate) bin: load::Bin,
    /// The library's copies of files that song documents showed earlier in this run.
    pub(crate) copies: HashMap<PathBuf, PathBuf>,
    /// What came of the import so far.
    pub(crate) done: Imported,
}

/// What was read, for the window's thread to take in.
pub(crate) struct Read {
    pub(crate) songs: Vec<SongRead>,
    /// What couldn't be read is noted in it.
    pub(crate) done: Imported,
    pub(crate) files: usize,
    pub(crate) began: Instant,
    /// The pictures and videos put in the library.
    pub(crate) brought: Brought,
    /// The library's songs by the import's key; `None` when the reading went wrong.
    pub(crate) have: Option<HashMap<(String, String), usize>>,
}

/// Puts in the library what songs read for an import will show.
pub(crate) struct Ahead {
    /// The library's Media folder.
    media: Option<PathBuf>,
    /// The room left on the disk for copies.
    room: u64,
    copies: HashMap<PathBuf, PathBuf>,
    brought: Brought,
}

impl Ahead {
    pub(crate) fn new(data: Option<&Path>, copies: HashMap<PathBuf, PathBuf>) -> Ahead {
        let media = data.map(|data| data.join("Media"));
        let free = media.as_deref().and_then(pack::free_space);
        let mut brought = Brought::ahead();
        brought.copy_left = Some(bundle::MOST_COPIED_AT_ONCE);
        Ahead { media, room: free.map_or(u64::MAX, |free| free.saturating_sub(pack::KEEP_FREE)), copies, brought }
    }

    /// The pictures and videos a song document shows: each copied there as a bundle's files are
    /// put there (`bundle::place_file`), never moved or changed, within [`MOST_COPIED`], what an
    /// import copies in all and the room left on the disk; or the file there already with the
    /// same contents, or the copy made of it earlier in this run.
    pub(crate) fn document(&mut self, shown: &pro_media::Shown) {
        let Some(dir) = self.media.clone() else { return };
        let files = shown.behind.iter().map(|(_, found)| found).chain(shown.boxes.iter().map(|(_, found)| found));
        for found in files.filter(|found| found.there) {
            if self.brought.placed(&found.path, &dir).is_some() {
                continue;
            }
            // Never a link.
            let size = std::fs::symlink_metadata(&found.path).ok().filter(|meta| meta.is_file()).map(|meta| meta.len());
            let made = self.copies.get(&found.path).filter(|copy| {
                let there = std::fs::metadata(copy).ok().map(|meta| meta.len());
                there.is_some() && there == size
            });
            match (made, size) {
                (Some(copy), _) => {
                    self.brought.note(&found.path, &dir, pack::Placed::There(copy.clone()));
                }
                (None, Some(size)) if size <= MOST_COPIED && size <= self.room => {
                    let before = self.brought.copy_left;
                    let (from, copy) = (&found.path, bundle::Placing::Copy);
                    bundle::place_file(from, &found.name, found.video, &dir, &mut self.brought, copy);
                    if self.brought.copy_left != before {
                        self.room = self.room.saturating_sub(size);
                    }
                }
                _ => {
                    self.brought.note(&found.path, &dir, pack::Placed::Not);
                }
            }
        }
    }

    /// The pictures and videos of a bundle's songs, moved out of its own folder, which then goes.
    /// (Those of some of them only, once `until` says to stop.)
    fn bundle(&mut self, opened: &bundle::Opened, data: &Path, until: &dyn Fn() -> bool) {
        let mut placed = bundle::Placed::new();
        for read in opened.songs.iter().take_while(|_| !until()) {
            // The songs themselves are taken in on the window's thread: this is a copy.
            let mut song = read.song.clone();
            let brought = &mut self.brought;
            bundle::bring(&mut song, &read.slides, opened, &mut placed, data, brought, |path, _| {
                bundle::comes_in(path).then(Uuid::new_v4)
            });
        }
        let _ = std::fs::remove_dir_all(&opened.staging);
    }

    /// What has been put so far, for the songs read so far.
    pub(crate) fn hand_over(&mut self) -> Brought {
        self.brought.hand_over()
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// What files are called, in words for the operator: the first few of a folder's thousands.
pub(crate) fn names_of(paths: &[PathBuf]) -> Vec<String> {
    const NAMED: usize = 3;
    let mut names: Vec<String> = paths.iter().take(NAMED).map(|path| name_of(path)).collect();
    if paths.len() > NAMED {
        names.push("\u{2026}".to_owned());
    }
    names
}

/// The most that the songs of one import may hold in memory, all its files together, in bytes as
/// [`held`] counts them: a quarter of the computer's memory, between these two. Each file has a
/// limit of its own, which a folder of many comes nowhere near. Ten thousand songs in two
/// languages have room on a computer of 4 GB (the tests hold it to that).
const MOST_HELD: u64 = 1024 * 1024 * 1024;
const LEAST_HELD: u64 = 256 * 1024 * 1024;

fn most_held(memory: Option<u64>) -> usize {
    let most = memory.map_or(MOST_HELD, |memory| (memory / 4).clamp(LEAST_HELD, MOST_HELD));
    usize::try_from(most).unwrap_or(usize::MAX)
}

/// The room for what one import's files hold, all of them read before the last song is in the
/// library. A file there is no more room for is left out and named; a smaller one after it still
/// comes in.
pub(crate) struct Room {
    most: usize,
    held: usize,
    /// What was left out, as its file is called.
    out: Vec<String>,
    /// What came in only in part: its name, how many of its songs didn't, and whether it had all
    /// the room to itself.
    partly: Vec<(String, usize, bool)>,
}

impl Room {
    /// As much as this computer has for one import.
    pub(crate) fn here() -> Room {
        Room::of(most_held(crate::picture_reading::memory_in_all()))
    }

    /// For the playlists of every library a search finds, held until they are brought in or another
    /// search starts: this much at most, and less on a computer with little memory.
    pub(crate) fn for_lists(most: usize) -> Room {
        Room::of(most.min(most_held(crate::picture_reading::memory_in_all()) / 16))
    }

    pub(crate) fn of(most: usize) -> Room {
        Room { most, held: 0, out: Vec::new(), partly: Vec::new() }
    }

    /// Whether there is room for a file that holds this much; it is taken then.
    pub(crate) fn takes(&mut self, size: usize) -> bool {
        let fits = size <= self.most.saturating_sub(self.held);
        if fits {
            self.held += size;
        }
        fits
    }

    pub(crate) fn held(&self) -> usize {
        self.held
    }

    /// Whether a file that holds this much fits in the place of one that `had` this much; it has it
    /// then.
    pub(crate) fn swaps(&mut self, had: usize, size: usize) -> bool {
        let others = self.held.saturating_sub(had);
        let fits = size <= self.most.saturating_sub(others);
        if fits {
            self.held = others + size;
        }
        fits
    }

    /// Gives back what was taken since this much was held.
    pub(crate) fn back_to(&mut self, held: usize) {
        self.held = held;
    }

    pub(crate) fn is_full(&self) -> bool {
        self.held >= self.most
    }

    pub(crate) fn leave_out(&mut self, name: String) {
        self.out.push(name);
    }

    pub(crate) fn read_partly(&mut self, name: String, missing: usize, alone: bool) {
        self.partly.push((name, missing, alone));
    }

    /// What is said of each source read only in part and each file left out, once all have been
    /// read: one file is to be imported by itself, many in smaller folders.
    pub(crate) fn said(&self) -> Vec<String> {
        let partly = self.partly.iter().map(|(name, missing, alone)| only_partly_read(name, *missing, *alone));
        partly.chain(self.out.iter().map(|name| too_large_together(name, self.out.len()))).collect()
    }
}

/// What a file read for an import holds in memory, in bytes: its songs' lists, all the room they
/// have, their words, and the files their slides show. Not to the byte: a few small things an
/// object rarely has aren't counted.
pub(crate) fn held(read: &load::ImportedFile) -> usize {
    let files = read.shown.iter().flat_map(|shown| [&shown.behind, &shown.boxes]);
    let files = files.map(|list| {
        let names =
            list.iter().map(|(_, found)| found.path.as_os_str().len() + found.name.capacity() + found.mark.capacity());
        list.capacity() * size_of::<(Uuid, pro_media::Found)>() + names.sum::<usize>()
    });
    // (Each names the song by all its words.)
    let keys = read.other_keys.iter().map(|(title, words)| title.capacity() + words.capacity());
    let written = read.as_written.as_deref().map_or(0, held_by_song);
    held_by_song(&read.song) + written + files.sum::<usize>() + keys.sum::<usize>()
}

fn held_by_song(song: &Presentation) -> usize {
    let of = &song.copyright;
    let said = [&song.title, &of.artist, &of.author, &of.publisher, &of.year, &of.ccli_song];
    let groups = song.groups.iter().map(|group| {
        let slides = group.slides.iter().map(held_by_slide).sum::<usize>();
        group.name.capacity() + group.slides.capacity() * size_of::<Slide>() + slides
    });
    let orders = song
        .arrangements
        .iter()
        .map(|order| size_of::<Arrangement>() + order.name.capacity() + order.groups.capacity() * size_of::<Uuid>());
    size_of::<Presentation>()
        + said.into_iter().map(String::capacity).sum::<usize>()
        + song.groups.capacity() * size_of::<Group>()
        + groups.sum::<usize>()
        + orders.sum::<usize>()
}

/// What a slide holds besides itself.
fn held_by_slide(slide: &Slide) -> usize {
    let object = |object: &Object| {
        let own = match &object.kind {
            ObjectKind::Text { text, spans, .. } => text.capacity() + spans.capacity() * size_of::<TextSpan>(),
            ObjectKind::Image { file, file_name, .. } => {
                file.capacity() + file_name.as_ref().map_or(0, String::capacity)
            }
            ObjectKind::Web { url } => url.capacity(),
            _ => 0,
        };
        object.name.capacity() + own
    };
    let key = |action: &ShowAction| match action {
        ShowAction::Song { key } | ShowAction::Announce { what: Announced::Song { key } } => key.capacity(),
        _ => 0,
    };
    let said = [&slide.label, &slide.notes, &slide.check].into_iter().flatten().map(String::capacity);
    slide.objects.capacity() * size_of::<Object>()
        + slide.objects.iter().map(object).sum::<usize>()
        + slide.actions.capacity() * size_of::<ShowAction>()
        + slide.actions.iter().map(key).sum::<usize>()
        + slide.macros.capacity() * size_of::<Uuid>()
        + said.sum::<usize>()
}

fn held_by(read: &SongRead) -> usize {
    match read {
        SongRead::Song { song, .. } => song.as_ref().map_or(0, held_by_song),
        SongRead::Document { read, .. } => held(read),
        SongRead::Bundle { opened, .. } => opened.songs.iter().map(|read| held_by_song(&read.song)).sum(),
    }
}

/// What is said of a songbook or library there wasn't room for all of. One that shared the room
/// with others may fit by itself.
fn only_partly_read(name: &str, missing: usize, alone: bool) -> String {
    let name = [("name", name)];
    if alone {
        i18n::tn(
            "notices.import.partly_read",
            missing as u64,
            "{name} was only partly read: {n} song was left out, as this import is too large.",
            "{name} was only partly read: {n} songs were left out, as this import is too large.",
            &name,
        )
    } else {
        i18n::tn(
            "notices.import.partly_read_together",
            missing as u64,
            "{name} was only partly read: {n} song was left out, as this import is too large. Import it by itself.",
            "{name} was only partly read: {n} songs were left out, as this import is too large. Import it by itself.",
            &name,
        )
    }
}

/// What is said of a file there was no more room for, one of `many`.
pub(crate) fn too_large_together(name: &str, many: usize) -> String {
    let name = [("name", name)];
    if many > 1 {
        i18n::tf(
            "notices.import.too_large_for_one",
            "{name} was not imported: these files are too large together. Import them in smaller folders.",
            &name,
        )
    } else {
        i18n::tf(
            "notices.import.too_large_together",
            "{name} was not imported: these files are too large together. Import it by itself.",
            &name,
        )
    }
}

/// Lets go of what was read of a file that doesn't come in, and of the folders its bundles were
/// opened in.
fn let_go(read: impl Iterator<Item = SongRead>) {
    for read in read {
        if let SongRead::Bundle { opened, .. } = read {
            let _ = std::fs::remove_dir_all(&opened.staging);
        }
    }
}

/// Leaves out the songs read since the `first` that are too large to come into the library
/// (`whole_file::may_come_in`), each said by its file's name, or by its title where its file holds more.
fn leave_out_too_large(
    songs: &mut Vec<SongRead>,
    first: usize,
    done: &mut Imported,
    may_come_in: &dyn Fn(&Presentation, bool) -> bool,
) {
    let mut refuse = |name: &str, path: &Path| {
        let said = crate::whole_file::too_large_to_come_in(name);
        done.refuse(&said, path);
        done.problems.push(said);
    };
    let alone = songs.len() - first == 1;
    let mut rest = songs.split_off(first);
    let left_out = rest.extract_if(.., |read| match read {
        SongRead::Document { read, path, .. } => {
            let own = load::is_song_file(path);
            let fits =
                may_come_in(&read.song, own) && read.as_written.as_deref().is_none_or(|song| may_come_in(song, own));
            if !fits {
                refuse(&name_of(path), path);
            }
            !fits
        }
        SongRead::Song { song: Ok(song), path, .. } => {
            let fits = may_come_in(song, false);
            if !fits {
                refuse(&if alone { name_of(path) } else { song.title.clone() }, path);
            }
            !fits
        }
        SongRead::Bundle { opened, path, .. } => {
            let had = opened.songs.len();
            opened.songs.retain(|read| {
                let fits = may_come_in(&read.song, false);
                if !fits {
                    refuse(&if had == 1 { name_of(path) } else { read.song.title.clone() }, path);
                }
                fits
            });
            had > 0 && opened.songs.is_empty()
        }
        SongRead::Song { song: Err(_), .. } => false,
    });
    let_go(left_out);
    songs.append(&mut rest);
}

/// Reads the files, one after another, until `stop`. One that makes a reader panic is told of
/// like any other that can't be read, and the others come in; so do those besides one there is no
/// more room for ([`Room`]).
pub(crate) fn read(asked: Asked, stop: &AtomicBool) -> Read {
    read_within(asked, &|| stop.load(Relaxed), Room::here())
}

fn read_within(asked: Asked, until: &dyn Fn() -> bool, mut room: Room) -> Read {
    let began = Instant::now();
    let Asked { paths, mode, data, songs: library, ids, bin, copies, mut done } = asked;
    let files = load::files_to_import(&paths);
    let mut ahead = Ahead::new(data.as_deref(), copies);
    let mut lookup = Lookup::new(library, bin);
    let mut songs = Vec::new();
    // How many are taken for the library's by the names of their files alone.
    let mut by_name = 0;
    for (path, folder) in &files {
        if until() {
            break;
        }
        let first = songs.len();
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::file_import::pretend_import_panic(&name_of(path));
            read_file(path, folder.as_ref(), mode, data.as_deref(), until, &mut songs, &mut done);
            leave_out_too_large(&mut songs, first, &mut done, &crate::whole_file::may_come_in);
            // (One file alone is held to its own limits: it can't be imported in parts.)
            let size = songs[first..].iter().map(held_by).sum();
            if files.len() > 1 && !room.takes(size) {
                let_go(songs.drain(first..));
                room.leave_out(name_of(path));
                done.refused += 1;
                return;
            }
            for read in &mut songs[first..] {
                match read {
                    SongRead::Document { read, path, .. } => {
                        if read.shown.is_none() && load::has_words(&read.song) {
                            continue;
                        }
                        let settled = lookup.settle_read(read, path, until);
                        by_name += usize::from(settled.by_name);
                        let Some(shown) = &read.shown else { continue };
                        // What a song shows that the library has already isn't copied.
                        if settled.at.is_some()
                            || ids.contains(&read.song.id)
                            || read.other_keys.iter().any(|key| lookup.keys.contains_key(key))
                        {
                            continue;
                        }
                        ahead.document(shown);
                    }
                    SongRead::Bundle { opened, path, .. } => {
                        // (Before its files are moved into the library.)
                        for at in 0..opened.songs.len() {
                            let read = &opened.songs[at];
                            let song = load::as_imported(read.song.clone(), path);
                            let settled = lookup.settle(&song, &Files::Bundle(read, &opened.files), until);
                            by_name += usize::from(settled.by_name);
                            opened.songs[at].apart = settled.apart;
                        }
                        if let Some(data) = &data {
                            ahead.bundle(opened, data, until);
                        }
                    }
                    // (The library's of its title are looked at, for the window's thread to find.)
                    SongRead::Song { song: Ok(song), path, .. } if !load::has_words(song) => {
                        lookup.settle(&load::as_imported(song.clone(), path), &Files::Untold, until);
                    }
                    SongRead::Song { .. } => {}
                }
            }
        }));
        if read.is_err() {
            // What it gave before that isn't counted, and is said not to come in.
            let_go(songs.drain(first..));
            let said = crate::file_import::went_wrong(&name_of(path));
            done.refuse(&said, path);
            done.problems.push(said);
        }
    }
    if by_name > 0 {
        done.notes.push(crate::find_songs::by_name_words(by_name));
    }
    // First, as the notice says only the first problem.
    crate::find_songs::tell_first(&mut done.problems, room.said());
    Read { songs, done, files: files.len(), began, brought: ahead.hand_over(), have: Some(lookup.keys) }
}

/// A folder a bundle is opened in, taken away again if that came to nothing (a panic too).
struct Staging(Option<PathBuf>);

impl Staging {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Some(folder) = &self.0 {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Reads one file: each file is one song, but a songbook (SoftProjector's) is many, each going
/// into a library named after its songbook, and so may a bundle be.
fn read_file(
    path: &Path,
    folder: Option<&String>,
    mode: SongTextMode,
    data: Option<&Path>,
    until: &dyn Fn() -> bool,
    songs: &mut Vec<SongRead>,
    done: &mut Imported,
) {
    crate::bringing::window_reads("a song file read to import");
    let (from, library) = (path.to_owned(), folder.cloned());
    if load::is_songbook(path) {
        let mut take = |mut song: Presentation, book: Option<String>| {
            song.shrink_to_fit();
            songs.push(SongRead::Song {
                song: Ok(song),
                path: from.clone(),
                library: book.or_else(|| library.clone()),
            });
        };
        let read = load::read_songbook_file_each(path, until, &mut take);
        match read {
            // What the operator should know of it is said with the problems.
            Ok(cautions) => songs.extend(cautions.into_iter().map(|caution| SongRead::Song {
                song: Err(caution.said),
                path: from.clone(),
                library: None,
            })),
            Err(refused) => {
                done.refuse(&refused.said, path);
                songs.push(SongRead::Song { song: Err(refused.said), path: from, library: None });
            }
        }
        return;
    }
    if bundle::is_bundle(path) {
        let Some(data) = data else {
            let problem = i18n::t("notices.no_library_folder", "Could not find the library folder.");
            done.problems.push(problem.to_owned());
            return;
        };
        // Beside the song packs being opened, so a folder left by a crash is tidied with theirs.
        let folder = data.join(format!(".opening-pack-{}", Uuid::new_v4()));
        let staging = Staging(Some(folder.clone()));
        match bundle::open(path, &folder, until) {
            Ok(mut opened) => {
                opened.songs.iter_mut().for_each(|read| read.song.shrink_to_fit());
                staging.keep();
                songs.push(SongRead::Bundle { opened, path: from, library });
            }
            // Stopped part way: nothing is wrong with it.
            Err(_) if until() => {}
            Err(refused) => {
                done.refuse_because(&refused.said, path, refused.cause.as_deref());
                done.problems.push(refused.said);
            }
        }
        return;
    }
    let song = if load::is_song_file(path) {
        load::read_song_file(path)
            .map(load::ImportedFile::words)
            .map_err(|reason| load::NotImported::from(format!("{}: {reason}", name_of(path))))
    } else {
        load::import_document_with(path, mode)
    };
    songs.push(match song {
        Ok(mut read) => {
            read.shrink_to_fit();
            SongRead::Document { read: Box::new(read), path: from, library }
        }
        Err(refused) => {
            done.refuse(&refused.said, path);
            done.empty += usize::from(refused.empty);
            SongRead::Song { song: Err(refused.said), path: from, library }
        }
    });
}

/// Puts in the library everything a song pack brings that this computer hasn't got (`items` of
/// the media bin and `themes` it has), for all its songs: which of them come in is settled after.
/// `how` says which of its themes come in beside this computer's.
/// (Part of it only, once `stop` says so.)
pub(crate) fn pack_files(
    opened: &pack::Opened,
    how: &crate::pack_look::How,
    items: &HashSet<Uuid>,
    themes: &HashSet<Uuid>,
    data: &Path,
    stop: &AtomicBool,
) -> Brought {
    let mut brought = Brought::ahead();
    let item = |id: &Uuid, brought: &mut Brought| {
        let entry = opened.media_items.iter().find(|entry| entry.id == *id).filter(|_| !items.contains(id));
        if let Some(path) = entry.and_then(|entry| pack::bring_media_item(entry, opened, data, brought))
            && !crate::media::is_video(&path)
        {
            brought.picture_opens(&path);
        }
    };
    let list = |id: &Uuid, brought: &mut Brought| {
        let entry = opened.media_playlists.iter().find(|entry| entry.id == *id);
        entry.into_iter().flat_map(|entry| &entry.items).for_each(|id| item(id, brought));
    };
    for song in opened.songs.iter().take_while(|_| !stop.load(Relaxed)) {
        let mut song = song.clone();
        pack::bring_song_files(&mut song, opened, data, &mut brought);
        for action in song.slides().flat_map(|(_, slide)| &slide.actions) {
            match action {
                ShowAction::Media { id } | ShowAction::Announce { what: Announced::Media { id } } => {
                    item(id, &mut brought);
                }
                ShowAction::Announce { what: Announced::MediaPlaylist { id } } => list(id, &mut brought),
                _ => {}
            }
        }
        let here = |id: Uuid| themes.contains(&how.theme(id).0);
        let theme = song.theme.filter(|id| *id != crate::theme_store::BLANK_THEME_ID && !here(*id));
        if let Some(theme) = theme.and_then(|id| opened.themes.get(&id)) {
            pack::bring_theme_files(&mut theme.clone(), opened, data, &mut brought);
        }
    }
    let listed = opened.playlist.iter().flat_map(|playlist| &playlist.items);
    for listed in listed.take_while(|_| !stop.load(Relaxed)) {
        match listed {
            service::Item::Media { id, .. } => item(id, &mut brought),
            service::Item::MediaPlaylist { id, .. } => list(id, &mut brought),
            _ => {}
        }
    }
    brought.settle();
    brought
}

impl crate::App {
    /// Imports songs from files and folders: they are read on a thread of their own, after what
    /// `done` says of the import so far, and come into the library a little at a time
    /// (`coming_in`). `then` has what came of it, on the window's thread, with the songs in. Gives
    /// the work's number. The songs go where new ones went as it was asked for (`stood`), whatever
    /// is shown then.
    pub(crate) fn read_songs(
        &mut self,
        paths: Vec<PathBuf>,
        to: SongsTo,
        done: Imported,
        stood: crate::coming_in::Asked,
        then: impl FnOnce(&mut crate::App, u64, Imported) + 'static,
    ) -> u64 {
        let names = names_of(&paths);
        let mode = to.text_mode;
        let mut coming = ComingIn::new(self, names.clone(), to, stood, then);
        let asked = Asked {
            mode,
            data: crate::bible_store::data_dir(),
            songs: self.import_compares_with(),
            ids: self.import_ids(),
            bin: self.import_bin(),
            copies: self.document_copies.clone(),
            done,
            paths,
        };
        self.bringing.start_songs(
            names,
            move |stop| read(asked, stop),
            move |app, job, read| {
                // (Each file's own trouble is told with it: this is no thread to read them on.)
                let read = read.unwrap_or_else(|problem| Read {
                    songs: Vec::new(),
                    done: Imported { problems: vec![problem], ..Imported::default() },
                    files: 0,
                    began: Instant::now(),
                    brought: Brought::default(),
                    have: None,
                });
                coming.read(job, read);
                app.come_in(coming);
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use sp_model::pro_example::{cue, field, group, titled_song_showing};

    use super::*;
    use crate::find_songs::tests::Tree;

    fn asked(path: &Path) -> Asked {
        Asked {
            paths: vec![path.to_owned()],
            mode: SongTextMode::AsWritten,
            data: None,
            songs: Vec::new(),
            ids: HashSet::new(),
            bin: load::Bin::new(),
            copies: HashMap::new(),
            done: Imported::default(),
        }
    }

    fn size(path: &Path) -> usize {
        let mut read = load::import_document_with(path, SongTextMode::AsWritten).unwrap();
        read.shrink_to_fit();
        held(&read)
    }

    fn titles(read: &Read) -> Vec<&str> {
        read.songs
            .iter()
            .filter_map(|song| match song {
                SongRead::Document { read, .. } => Some(read.song.title.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Song documents that keep these names inside, in files called A.pro, B.pro and so on: a document
    /// is named by its file, so they come in as A, B and so on.
    fn folder(name: &str, titles: &[&str]) -> (Tree, Vec<PathBuf>) {
        let tree = Tree::new(name);
        let files = titles
            .iter()
            .zip('A'..)
            .map(|(title, letter)| tree.write(&format!("Hymns/{letter}.pro"), &titled_song_showing(title, &[])));
        let files = files.collect();
        (tree, files)
    }

    #[test]
    fn a_folders_files_have_one_room_together_and_those_past_it_are_named() {
        let (tree, files) = folder("room-many", &["One", "Two", "Three", "Four", "Five"]);
        let most = files[..3].iter().map(|file| size(file)).sum();
        let read = read_within(asked(&tree.0.join("Hymns")), &|| false, Room::of(most));
        assert_eq!((titles(&read), read.files), (vec!["A", "B", "C"], 5));
        let said = ["D.pro", "E.pro"].map(|name| {
            format!("{name} was not imported: these files are too large together. Import them in smaller folders.")
        });
        assert_eq!((read.done.problems.as_slice(), read.done.refused), (said.as_slice(), 2));
        // As the app imports them, all come in.
        assert_eq!(titles(&super::read(asked(&tree.0.join("Hymns")), &AtomicBool::new(false))).len(), 5);
    }

    #[test]
    fn a_file_too_large_among_others_is_named_and_the_others_come_in() {
        let (tree, files) = folder("room-one", &["One", "Two", "Three"]);
        let slide = cue("a", &[r"{\rtf1 \fs20 A line written for this test}"], "", true);
        let large = [field(12, &group("g", "", &["a"; 200])), field(13, &slide)].concat();
        std::fs::write(&files[1], large).unwrap();
        let most = size(&files[0]) + size(&files[2]);
        assert!(size(&files[1]) > most);
        let read = read_within(asked(&tree.0.join("Hymns")), &|| false, Room::of(most));
        assert_eq!(titles(&read), ["A", "C"]);
        assert_eq!(read.done.problems, [too_large_together("B.pro", 1)]);
        // By itself it comes in, as the words say.
        let read = read_within(asked(&files[1]), &|| false, Room::of(most));
        assert_eq!((titles(&read).len(), read.done.problems.len()), (1, 0));
    }

    /// What wouldn't open again once saved doesn't come into the library: it is left out and said, by its
    /// file's name, or by its title where its file holds other songs that come in.
    #[test]
    fn a_song_too_large_to_open_again_is_left_out_and_said() {
        let song = |title: &str| {
            let song = sp_model::parse_song_text(title, "Words\n");
            SongRead::Song { song: Ok(song), path: PathBuf::from("Hymns.sps"), library: None }
        };
        let document = |title: &str| {
            let read = load::ImportedFile::words(sp_model::parse_song_text(title, "Words\n"));
            SongRead::Document { read: Box::new(read), path: PathBuf::from(format!("{title}.pro")), library: None }
        };
        let said = |mut songs: Vec<SongRead>, first: usize| {
            let mut done = Imported::default();
            leave_out_too_large(&mut songs, first, &mut done, &|song, own| own || !song.title.starts_with("Large"));
            assert_eq!(done.refused, done.problems.len());
            (songs.len(), done.problems)
        };
        let too_large = |name: &str| vec![crate::whole_file::too_large_to_come_in(name)];
        assert_eq!(said(vec![document("Harbour")], 0), (1, vec![]));
        assert_eq!(said(vec![document("Harbour"), document("Large")], 1), (1, too_large("Large.pro")));
        let own = SongRead::Document {
            read: Box::new(load::ImportedFile::words(sp_model::parse_song_text("Large", "Words\n"))),
            path: PathBuf::from(format!("Large 2026-12-27.{}", load::SONG_EXTENSION)),
            library: None,
        };
        assert_eq!(said(vec![own], 0), (1, vec![]), "one of the app's own has more room");
        assert_eq!(said(vec![song("One"), song("Large Two"), song("Three")], 0), (2, too_large("Large Two")));
        assert_eq!(said(vec![song("Large")], 0), (0, too_large("Hymns.sps")));
        // (Read before this file: looked at with their own.)
        assert_eq!(said(vec![document("Large"), document("Harbour")], 1), (2, vec![]));
    }

    /// What a quit or a Reload kept in "Not saved" opens again up to the size a library's song may have, more
    /// than what other programs made may.
    #[test]
    fn a_large_copy_from_not_saved_comes_in_again() {
        let tree = Tree::new("large-not-saved");
        std::fs::create_dir_all(tree.0.join("Not saved")).unwrap();
        for mebibytes in [20, 40] {
            let mut song = sp_model::parse_song_text("Tables", "Words\n");
            song.groups[0].slides[0].objects[0].set_text(&"Amen. ".repeat((mebibytes << 20) / 6));
            let copy = tree.0.join(format!("Not saved/Tables {mebibytes}.{}", load::SONG_EXTENSION));
            std::fs::write(&copy, sp_model::to_json(&song)).unwrap();
            let read = read_within(asked(&copy), &|| false, Room::here());
            assert_eq!(read.done.problems, Vec::<String>::new(), "{mebibytes} MiB");
            assert_eq!(titles(&read), ["Tables"], "{mebibytes} MiB");
            assert_eq!(crate::whole_file::may_come_in(&song, false), mebibytes == 20);
        }
    }

    #[test]
    fn stopped_in_the_middle_no_more_of_a_folder_is_read() {
        let (tree, _) = folder("room-stop", &["One", "Two", "Three", "Four"]);
        let times = Cell::new(0);
        let until = || times.replace(times.get() + 1) >= 2;
        let read = read_within(asked(&tree.0.join("Hymns")), &until, Room::here());
        assert_eq!((titles(&read), read.done.problems.len()), (vec!["A", "B"], 0));
    }

    /// A picture that doesn't open here stays out, so a bundle's song without words comes in without
    /// it, and is known as it came in when the bundle is imported again.
    #[test]
    fn a_bundle_whose_picture_doesnt_open_is_here_when_it_comes_again() {
        use sp_model::pro_example::{PICTURE, item, presentation_of, slide_of, typed_media_action};
        let tree = Tree::new("bundle-again");
        let data = tree.0.join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let shows = [typed_media_action(&item("Slide1.png", PICTURE, &[]))];
        let welcome = presentation_of("Welcome", &[("a", slide_of("a", &[], [1920.0, 1080.0], &shows))]);
        let bundle = tree.0.join("Sunday.proBundle");
        let entries: [(&str, &[u8]); 2] = [("Welcome.pro", &welcome), ("Slide1.png", b"no picture that opens")];
        crate::bundle::tests::zip_of(&bundle, &entries);
        // (`have`: the library's song as the first import left it, showing nothing.)
        let read = |songs: Vec<(usize, Arc<Presentation>)>| {
            let asked = Asked { data: Some(data.clone()), songs, ..asked(&bundle) };
            let mut read = read_within(asked, &|| false, Room::here());
            let Some(SongRead::Bundle { opened, .. }) = read.songs.pop() else { panic!("a bundle") };
            let song = &opened.songs[0];
            assert_eq!((song.slides.len(), opened.files[0].mark.as_str()), (1, ""));
            let came = load::as_imported(song.song.clone(), &bundle);
            let key = load::import_key(&came, &Files::Bundle(song, &opened.files));
            (came, read.have.unwrap().get(&key).copied())
        };
        let (song, here) = read(Vec::new());
        assert_eq!(here, None);
        assert_eq!(read(vec![(3, Arc::new(song))]).1, Some(3));
    }

    /// Two of one title whose files are as long are two to the window's thread as well, which looks at
    /// no file: what was read of them says so.
    #[test]
    fn two_alike_in_length_have_two_keys_on_the_windows_thread() {
        use sp_model::pro_example::{PICTURE, VIDEO, item, presentation_of, slide_of, typed_media_action};
        let tree = Tree::new("two-keys");
        let welcome = |shown: &str, kind: u64| {
            let shows = [typed_media_action(&item(shown, kind, &[]))];
            presentation_of("Welcome", &[("a", slide_of("a", &[], [1920.0, 1080.0], &shows))])
        };
        let documents = [("Hall", b"10 June"), ("Garden", b"10 July")].map(|(folder, picture)| {
            tree.write(&format!("{folder}/Slide1.png"), picture);
            tree.write(&format!("{folder}/Welcome.pro"), &welcome("Slide1.png", PICTURE))
        });
        let read = read_within(Asked { paths: documents.to_vec(), ..asked(&tree.0) }, &|| false, Room::here());
        let keys: Vec<_> = read
            .songs
            .iter()
            .map(|song| {
                let SongRead::Document { read, path, .. } = song else { panic!("a document") };
                load::import_key(&load::as_imported(read.song.clone(), path), &read.files())
            })
            .collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
        // The same out of a bundle. (A video needn't open to come in.)
        let (data, bundle) = (tree.0.join("Data"), tree.0.join("Sunday.proBundle"));
        std::fs::create_dir_all(&data).unwrap();
        let (june, july) = (welcome("June.mp4", VIDEO), welcome("July.mp4", VIDEO));
        let entries: [(&str, &[u8]); 4] = [
            ("June/Welcome.pro", &june),
            ("July/Welcome.pro", &july),
            ("June.mp4", b"10 June"),
            ("July.mp4", b"10 July"),
        ];
        crate::bundle::tests::zip_of(&bundle, &entries);
        let read = read_within(Asked { data: Some(data), ..asked(&bundle) }, &|| false, Room::here());
        let [SongRead::Bundle { opened, .. }] = read.songs.as_slice() else { panic!("a bundle") };
        let keys: Vec<_> = opened
            .songs
            .iter()
            .map(|song| {
                let came = load::as_imported(song.song.clone(), &bundle);
                load::import_key(&came, &Files::Bundle(song, &opened.files))
            })
            .collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
    }

    /// Imported by its file, a presentation whose pictures are gone names the library's to the
    /// window's thread, which looks at no file.
    #[test]
    fn a_document_found_by_the_names_of_its_files_says_which_song_of_the_library_it_is() {
        use sp_model::pro_example::{PICTURE, item, presentation_of, slide_of, typed_media_action};
        let tree = Tree::new("document-again");
        let shows = [typed_media_action(&item("Slide1.png", PICTURE, &[]))];
        let welcome = presentation_of("Welcome", &[("a", slide_of("a", &[], [1920.0, 1080.0], &shows))]);
        let file = tree.write("Hall/Welcome.pro", &welcome);
        let song = load::import_document_with(&file, SongTextMode::AsWritten).unwrap().song;
        let mut song = load::as_imported(song, &file);
        let id = Uuid::new_v4();
        song.groups[0].slides[0].actions = vec![ShowAction::Media { id }];
        let copy = tree.write("Media/Slide1 2.png", b"the hall");
        let bin = load::Bin::from([(id, ("Slide1 2.png".to_owned(), copy))]);
        let read =
            read_within(Asked { songs: vec![(3, Arc::new(song))], bin, ..asked(&file) }, &|| false, Room::here());
        // The notice says how it is known.
        let [note] = read.done.notes.as_slice() else { panic!("one note: {:?}", read.done.notes) };
        assert!(note.starts_with("1 presentation is taken for one you have, by the names of its pictures"), "{note}");
        let have = read.have.unwrap();
        let [SongRead::Document { read, .. }] = read.songs.as_slice() else { panic!("a document") };
        let found: Vec<_> = read.other_keys.iter().filter_map(|key| have.get(key)).collect();
        assert_eq!(found, [&3]);
    }

    /// A song of this many slides of one box each, as a lyric file holds it.
    fn plain_song(slides: usize) -> String {
        (0..slides).map(|at| format!("Line {at} of a song made up for this test\nand the line after it\n\n")).collect()
    }

    /// What is counted against what the lists and the words take, worked out from the song itself.
    #[test]
    fn what_a_song_is_counted_as_is_what_it_holds() {
        let mut song = sp_model::parse_song_text("Harbour", &plain_song(1000));
        song.shrink_to_fit();
        assert_eq!(song.slide_count(), 1000);
        assert!(song.slides().all(|(_, slide)| slide.objects.capacity() == slide.objects.len()));
        let words: usize =
            song.slides().flat_map(|(_, slide)| &slide.objects).filter_map(Object::as_text).map(str::len).sum();
        let least = 1000 * (size_of::<Slide>() + size_of::<Object>()) + words;
        let counted = held_by_song(&song);
        assert!((least..least * 6 / 5).contains(&counted), "{counted} for {least}");
        // An arrangement counts by all it names, and a title, a group's name and an action's song by its length.
        let order =
            Arrangement { id: Uuid::new_v4(), name: String::new(), groups: vec![song.groups[0].id; 1000], auto: false };
        song.arrangements = vec![order];
        assert!(held_by_song(&song) >= counted + 1000 * size_of::<Uuid>());
        let before = held_by_song(&song);
        let long = || "a".repeat(5000);
        (song.title, song.groups[0].name) = (long(), long());
        song.groups[0].slides[0].actions = vec![ShowAction::Song { key: long() }];
        assert!(held_by_song(&song) >= before + 14_900 + size_of::<ShowAction>());
    }

    /// Songs of twenty slides in two languages, each kept in both its layouts: ten thousand of them
    /// come in whole on a computer of 4 GB, though Linux says it has a little less.
    #[test]
    fn an_ordinary_library_in_two_languages_has_room() {
        let tree = Tree::new("room-library");
        let slide =
            |at: usize| format!("Rain in the valley {at}\nДождь в долине {at}\nLight on the river\nСвет над рекой\n\n");
        let words: String = (1..=20).map(slide).collect();
        let song = tree.write("Rain.txt", words.as_bytes());
        let mut read = load::import_document_with(&song, SongTextMode::PairLanguages).unwrap();
        read.shrink_to_fit();
        assert!(read.as_written.is_some() && read.song.slide_count() >= 20);
        let each = held(&read);
        assert!(each * 10_000 <= most_held(Some(3_800_000_000)), "{each} bytes a song");
    }

    #[test]
    fn the_room_goes_by_the_computers_memory() {
        const GB: u64 = 1024 * 1024 * 1024;
        let room = |memory| most_held(memory) as u64;
        assert_eq!([Some(GB / 2), Some(2 * GB), Some(64 * GB), None].map(room), [GB / 4, GB / 2, GB, GB]);
    }

    /// A songbook and a bundle are counted by all their songs, and one left out leaves no folder.
    #[test]
    fn a_songbook_and_a_bundle_are_counted_by_all_their_songs() {
        let tree = Tree::new("room-books");
        let data = tree.0.join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let slide = cue("a", &[r"{\rtf1 \fs20 A line written for this test}"], "", true);
        let long = [field(12, &group("g", "", &["a"; 200])), field(13, &slide)].concat();
        let entries: [(&str, &[u8]); 2] = [("One.pro", &long), ("Two.pro", &long)];
        tree.write("Hymns/C.sps", sp_model::songbook_examples::SONGBOOK);
        crate::bundle::tests::zip_of(&tree.0.join("Hymns/B.proBundle"), &entries);
        let last = tree.write("Hymns/D.pro", &titled_song_showing("Four", &[]));
        let asked = || Asked { data: Some(data.clone()), ..asked(&tree.0.join("Hymns")) };
        let all = read_within(asked(), &|| false, Room::here());
        let sizes = |name: &str| -> usize {
            let of = |read: &&SongRead| match read {
                SongRead::Song { path, .. } | SongRead::Document { path, .. } | SongRead::Bundle { path, .. } => {
                    path.ends_with(name)
                }
            };
            all.songs.iter().filter(of).map(held_by).sum()
        };
        let (bundle, book) = (sizes("B.proBundle"), sizes("C.sps"));
        assert!(bundle > 400 * (size_of::<Slide>() + size_of::<Object>()), "{bundle}");
        assert!(book > size(&last), "{book}");
        // Room for the last alone: the two before it are named, and it comes in.
        let read = read_within(asked(), &|| false, Room::of(bundle.min(book) - 1));
        assert_eq!(titles(&read), ["D"]);
        assert_eq!(read.done.problems, ["B.proBundle", "C.sps"].map(|name| too_large_together(name, 2)));
        let left: Vec<PathBuf> =
            std::fs::read_dir(&data).unwrap().filter_map(|entry| Some(entry.ok()?.path())).collect();
        assert!(left.iter().all(|path| !name_of(path).starts_with(".opening-pack-")), "{left:?}");
    }

    /// The notice says only the first problem: a bundle that can't be read, before it by name,
    /// doesn't hide what there was no room for.
    #[test]
    fn what_there_was_no_room_for_is_told_before_a_bundle_that_cant_be_read() {
        let (tree, files) = folder("room-first", &["One", "Two"]);
        tree.write("Hymns/A Broken.proBundle", b"not a bundle");
        let data = tree.0.join("Data");
        std::fs::create_dir_all(&data).unwrap();
        let asked = Asked { data: Some(data), ..asked(&tree.0.join("Hymns")) };
        let read = read_within(asked, &|| false, Room::of(size(&files[0])));
        assert_eq!(titles(&read), ["A"]);
        let [first, second] = read.done.problems.as_slice() else { panic!("{:?}", read.done.problems) };
        assert_eq!(*first, too_large_together("B.pro", 1));
        assert!(second.contains("A Broken.proBundle"), "{second}");
    }
}
