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

use sp_model::{Announced, Object, ObjectKind, Presentation, ShowAction, Slide, SongTextMode, TextSpan, Uuid};

use crate::coming_in::ComingIn;
use crate::load::{self, import_key};
use crate::pack::{self, Brought};
use crate::{Imported, SongRead, SongsTo, already_here, bundle, i18n, pro_media, service};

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
    fn bundle(&mut self, opened: &bundle::Opened, data: &Path) {
        let mut placed = bundle::Placed::new();
        for read in &opened.songs {
            // The songs themselves are taken in on the window's thread: this is a copy.
            let mut song = read.song.clone();
            // As for a song pack's: a video that can't be played here comes in, marked.
            let opens = |path: &Path| crate::media::is_video(path) || crate::media::picture_opens_here(path);
            let brought = &mut self.brought;
            bundle::bring(&mut song, &read.slides, opened, &mut placed, data, brought, |path, _| {
                opens(path).then(Uuid::new_v4)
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
/// [`held`] counts them. Each file has a limit of its own, which a folder of many comes nowhere
/// near. Meant to be well past any church's whole library: by estimate, ten thousand songs of
/// twenty slides hold a few hundred megabytes.
const MOST_HELD: usize = 1024 * 1024 * 1024;

/// The room for what one import's files hold, all of them read before the last song is in the
/// library. A file there is no more room for is left out and named; a smaller one after it still
/// comes in.
pub(crate) struct Room {
    most: usize,
    held: usize,
}

impl Default for Room {
    fn default() -> Room {
        Room::of(MOST_HELD)
    }
}

impl Room {
    pub(crate) fn of(most: usize) -> Room {
        Room { most, held: 0 }
    }

    /// Whether there is room for a file that holds this much; it is taken then.
    pub(crate) fn takes(&mut self, size: usize) -> bool {
        let fits = size <= self.most.saturating_sub(self.held);
        if fits {
            self.held += size;
        }
        fits
    }

    /// What is held already, whether there was room for it or not.
    pub(crate) fn fill(&mut self, size: usize) {
        self.held = self.held.saturating_add(size);
    }
}

/// What a file read for an import holds in memory, in bytes: its slides, what is on them and the
/// files they show. Not to the byte: what it is asked for is far larger than what it leaves out.
pub(crate) fn held(read: &load::ImportedFile) -> usize {
    let shown = read.shown.iter().flat_map(|shown| shown.behind.iter().chain(&shown.boxes));
    let shown = shown.map(|(_, found)| size_of_val(found) + found.path.as_os_str().len() + found.name.len());
    held_by_song(&read.song) + read.as_written.as_deref().map_or(0, held_by_song) + shown.sum::<usize>()
}

fn held_by_song(song: &Presentation) -> usize {
    let object = |object: &Object| {
        let own = match &object.kind {
            ObjectKind::Text { text, spans, .. } => text.len() + spans.len() * size_of::<TextSpan>(),
            ObjectKind::Image { file, .. } => file.len(),
            ObjectKind::Web { url } => url.len(),
            _ => 0,
        };
        size_of::<Object>() + object.name.len() + own
    };
    let slide = |slide: &Slide| {
        let said = [&slide.label, &slide.notes].into_iter().flatten().map(String::len).sum::<usize>();
        size_of::<Slide>() + said + slide.objects.iter().map(object).sum::<usize>()
    };
    song.slides().map(|(_, of)| slide(of)).sum()
}

fn held_by(read: &SongRead) -> usize {
    match read {
        SongRead::Song { song, .. } => song.as_ref().map_or(0, held_by_song),
        SongRead::Document { read, .. } => held(read),
        SongRead::Bundle { opened, .. } => opened.songs.iter().map(|read| held_by_song(&read.song)).sum(),
    }
}

/// What is said of a file there was no more room for.
pub(crate) fn too_large_together(name: &str) -> String {
    i18n::tf(
        "notices.import.too_large_together",
        "{name} was not imported: these files are too large together. Import it by itself.",
        &[("name", name)],
    )
}

/// Reads the files, one after another, until `stop`. One that makes a reader panic is told of
/// like any other that can't be read, and the others come in; so do those besides one there is no
/// more room for ([`Room`]).
pub(crate) fn read(asked: Asked, stop: &AtomicBool) -> Read {
    read_within(asked, &|| stop.load(Relaxed), Room::default())
}

fn read_within(asked: Asked, until: &dyn Fn() -> bool, mut room: Room) -> Read {
    let began = Instant::now();
    let Asked { paths, mode, data, songs: library, ids, copies, mut done } = asked;
    let files = load::files_to_import(&paths);
    let mut ahead = Ahead::new(data.as_deref(), copies);
    let have: HashMap<(String, String), usize> = library.iter().map(|(at, song)| (import_key(song), *at)).collect();
    let mut songs = Vec::new();
    for (path, folder) in &files {
        if until() {
            break;
        }
        let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::file_import::pretend_import_panic(&name_of(path));
            let first = songs.len();
            read_file(path, folder.as_ref(), mode, data.as_deref(), until, &mut songs, &mut done);
            // (One file alone is held to its own limits: it can't be imported in parts.)
            let size = songs[first..].iter().map(held_by).sum();
            if files.len() > 1 && !room.takes(size) {
                for read in songs.drain(first..) {
                    if let SongRead::Bundle { opened, .. } = read {
                        let _ = std::fs::remove_dir_all(&opened.staging);
                    }
                }
                let said = too_large_together(&name_of(path));
                done.refuse(&said, path);
                done.problems.push(said);
                return;
            }
            for read in &songs[first..] {
                match read {
                    SongRead::Document { read, path, .. } => {
                        let Some(shown) = &read.shown else { continue };
                        // What a song shows that the library has already isn't copied.
                        let song = load::as_imported(read.song.clone(), path);
                        if ids.contains(&song.id) || already_here(&song, &read.other_keys, &have, &ids, &[]).is_some() {
                            continue;
                        }
                        ahead.document(shown);
                    }
                    SongRead::Bundle { opened, .. } => {
                        if let Some(data) = &data {
                            ahead.bundle(opened, data);
                        }
                    }
                    SongRead::Song { .. } => {}
                }
            }
        }));
        if read.is_err() {
            let said = crate::file_import::went_wrong(&name_of(path));
            done.refuse(&said, path);
            done.problems.push(said);
        }
    }
    Read { songs, done, files: files.len(), began, brought: ahead.hand_over(), have: Some(have) }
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
        let mut take = |song: Presentation, book: Option<String>| {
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
        match bundle::open(path, &folder) {
            Ok(opened) => {
                staging.keep();
                songs.push(SongRead::Bundle { opened, path: from, library });
            }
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
        Ok(read) => SongRead::Document { read: Box::new(read), path: from, library },
        Err(refused) => {
            done.refuse(&refused.said, path);
            done.empty += usize::from(refused.empty);
            SongRead::Song { song: Err(refused.said), path: from, library }
        }
    });
}

/// Puts in the library everything a song pack brings that this computer hasn't got (`items` of
/// the media bin and `themes` it has), for all its songs: which of them come in is settled after.
/// (Part of it only, once `stop` says so.)
pub(crate) fn pack_files(
    opened: &pack::Opened,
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
    for song in opened.songs.iter().take_while(|_| !stop.load(Relaxed)) {
        let mut song = song.clone();
        pack::bring_song_files(&mut song, opened, data, &mut brought);
        for action in song.slides().flat_map(|(_, slide)| &slide.actions) {
            if let ShowAction::Media { id } | ShowAction::Announce { what: Announced::Media { id } } = action {
                item(id, &mut brought);
            }
        }
        let theme = song.theme.filter(|id| *id != crate::theme_store::BLANK_THEME_ID && !themes.contains(id));
        if let Some(theme) = theme.and_then(|id| opened.themes.get(&id)) {
            pack::bring_theme_files(&mut theme.clone(), opened, data, &mut brought);
        }
    }
    let listed = opened.playlist.iter().flat_map(|playlist| &playlist.items);
    for listed in listed.take_while(|_| !stop.load(Relaxed)) {
        match listed {
            service::Item::Media { id, .. } => item(id, &mut brought),
            service::Item::MediaPlaylist { id, .. } => {
                let entry = opened.media_playlists.iter().find(|entry| entry.id == *id);
                entry.into_iter().flat_map(|entry| &entry.items).for_each(|id| item(id, &mut brought));
            }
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
            copies: HashMap::new(),
            done: Imported::default(),
        }
    }

    fn size(path: &Path) -> usize {
        held(&load::import_document_with(path, SongTextMode::AsWritten).unwrap())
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

    /// Song documents of these titles, in files called A.pro, B.pro and so on.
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
        assert_eq!((titles(&read), read.files), (vec!["One", "Two", "Three"], 5));
        let said = ["D.pro", "E.pro"]
            .map(|name| format!("{name} was not imported: these files are too large together. Import it by itself."));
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
        assert_eq!(titles(&read), ["One", "Three"]);
        assert_eq!(read.done.problems, [too_large_together("B.pro")]);
        // By itself it comes in, as the words say.
        let read = read_within(asked(&files[1]), &|| false, Room::of(most));
        assert_eq!((titles(&read).len(), read.done.problems.len()), (1, 0));
    }

    #[test]
    fn stopped_in_the_middle_no_more_of_a_folder_is_read() {
        let (tree, _) = folder("room-stop", &["One", "Two", "Three", "Four"]);
        let times = Cell::new(0);
        let until = || times.replace(times.get() + 1) >= 2;
        let read = read_within(asked(&tree.0.join("Hymns")), &until, Room::default());
        assert_eq!((titles(&read), read.done.problems.len()), (vec!["One", "Two"], 0));
    }
}
