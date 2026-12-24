//! The file chooser and file drops share an import batch. Decks and bundles are prepared off
//! the window thread, then the batch is applied in file order and recorded as one undo step.
//! Each batch is applied as soon as everything in it is ready, whatever earlier batches are
//! still waiting for (slides from a presentation file can take minutes to make): a batch finds
//! its place (the playlist, and the item it goes after) as it is applied, and Undo takes batches
//! back in the order they were applied.
//! A song pack is the exception: it comes in as it always has (`App::open_pack`), its songs
//! into the library and its playlist as a new playlist, asking first about songs the library
//! has already; nothing of it goes into the list in front.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use sp_engine::Command;
use sp_model::Uuid;

use crate::file_drop::{self, DropTarget, Kind};
use crate::home::{self, HomeState};
use crate::i18n::t;
use crate::service::Item;
use crate::{App, AppEvent, Imported, PackJob, PlaylistSpot, SongRead, SongsTo, bundle, deck, dialogs, load, media};

#[derive(Clone, Default)]
pub(crate) enum Destination {
    #[default]
    AllSongs,
    Library(Uuid),
    Playlist {
        spot: PlaylistSpot,
        after: Option<Uuid>,
    },
}

impl Destination {
    fn listed(state: &HomeState) -> Self {
        if let Some(spot) = home::playlist_listed(state) {
            Self::playlist(state, spot)
        } else {
            state.library_shown.map_or(Self::AllSongs, Self::Library)
        }
    }

    fn playlist(state: &HomeState, spot: PlaylistSpot) -> Self {
        let after = spot.after.and_then(|at| state.services.list.get(spot.index)?.uids().get(at).copied());
        Self::Playlist { spot, after }
    }

    fn still_there(self, state: &HomeState) -> Self {
        match &self {
            Self::Library(id) if !state.libraries.iter().any(|library| library.id == *id) => Self::AllSongs,
            Self::Playlist { spot, .. } if spot.found_in(&state.services).is_none() => Self::AllSongs,
            _ => self,
        }
    }

    pub(crate) fn dropped(state: &HomeState, target: Option<&DropTarget>) -> Self {
        match target {
            Some(DropTarget::Library(id)) => id.map_or(Self::AllSongs, Self::Library),
            Some(DropTarget::Playlist { index, .. }) if *index != state.services.front_at() || !state.playlist_open => {
                state.services.list.get(*index).map_or_else(
                    || Self::listed(state),
                    |playlist| {
                        Self::playlist(
                            state,
                            PlaylistSpot { index: *index, name: playlist.name.clone(), after: None, drop: None },
                        )
                    },
                )
            }
            _ => Self::listed(state),
        }
    }
}

/// Formats the app can read directly come in as editable slides. Legacy formats use the
/// installed presentation app, when there is one, through the existing picture importer.
pub(crate) fn presentation_mode(path: &Path, asked: Option<deck::ImportAs>) -> deck::ImportAs {
    if deck::reads_as_slides(path) { asked.unwrap_or(deck::ImportAs::Slides) } else { deck::ImportAs::Pictures }
}

/// A song bundle opened on a thread of its own, and its file.
pub(crate) struct OpenedBundle {
    opened: bundle::Opened,
    path: PathBuf,
}

pub(crate) enum Entry {
    Songs(Vec<PathBuf>),
    Pending(PathBuf),
    Deck(Box<Result<deck::Finished, String>>),
    Bundle(Box<Result<OpenedBundle, String>>),
    Video(PathBuf),
    Bible(PathBuf),
    /// A file of no kind the import knows by its ending, looked into as a drop's is
    /// (`App::add_dropped_file`): a Bible, whatever its ending, is installed.
    Other(PathBuf),
}

/// How one file of an import comes in, by what it is ([`file_drop::kind_of`]).
#[derive(Debug, PartialEq)]
enum Route {
    Bible,
    Video,
    Picture,
    Presentation,
    Slides,
    Pack,
    Bundle,
    Songs,
    Other,
}

impl Route {
    fn of(path: &Path, kind: Kind) -> Route {
        match kind {
            Kind::Bible => Route::Bible,
            Kind::Media if media::is_video(path) => Route::Video,
            Kind::Media => Route::Picture,
            Kind::Slides if deck::is_presentation_file(path) => Route::Presentation,
            Kind::Slides => Route::Slides,
            Kind::Pack => Route::Pack,
            Kind::Song if bundle::is_bundle(path) => Route::Bundle,
            Kind::Song => Route::Songs,
            // Never a file: a passage carried in the window is no import.
            Kind::Other | Kind::Passage => Route::Other,
        }
    }
}

/// Hands a bundle opened for an import over to the window once; a thread that ends without
/// handing it over (a fault in the opening panics part way) hands over that failure, naming the
/// file, as it goes, so the import waiting for it isn't held until the app is quit.
struct BundleHandOver {
    tx: std::sync::mpsc::Sender<PackJob>,
    key: PathBuf,
    waker: Option<crate::host::LoopWaker>,
    /// Where the bundle is opened; it goes when the bundle came to nothing.
    staging: PathBuf,
    name: String,
    handed: bool,
}

impl BundleHandOver {
    fn send(&mut self, result: Result<OpenedBundle, String>) {
        self.handed = true;
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&self.staging);
        }
        let _ = self.tx.send(PackJob::Import { key: self.key.clone(), result: Box::new(result) });
        if let Some(waker) = &self.waker {
            let _ = waker.send_event(AppEvent::PackDone);
        }
    }
}

impl Drop for BundleHandOver {
    fn drop(&mut self) {
        if !self.handed {
            let failed = went_wrong(&self.name);
            self.send(Err(failed));
        }
    }
}

/// Testing aid: SOFTPRESENTER_IMPORT_PANIC=NAME makes the thread making slides from, or opening,
/// a file of that name panic before it starts, as a fault nobody has found yet would. Without the
/// switch (and in any copy that isn't a test copy) there is nothing to do.
pub(crate) fn pretend_import_panic(name: &str) {
    if crate::testing_aids::var("SOFTPRESENTER_IMPORT_PANIC").is_some_and(|panics| panics == name) {
        panic!("Testing aid: reading {name} to import panics here, as SOFTPRESENTER_IMPORT_PANIC asks");
    }
}

/// What a notice says when reading a file to import went wrong inside the app (a fault that
/// panicked): the file, and that nothing came of it.
pub(crate) fn went_wrong(name: &str) -> String {
    crate::i18n::tf(
        "notices.import.went_wrong",
        "Something went wrong while reading {name}, so it was not imported.",
        &[("name", name)],
    )
}

pub(crate) struct Batch {
    destination: Destination,
    entries: Vec<Entry>,
}

impl Batch {
    pub(crate) fn pending(&mut self, key: &Path) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| matches!(entry, Entry::Pending(path) if path.as_path() == key))
    }

    fn ready(&self) -> bool {
        self.entries.iter().all(|entry| !matches!(entry, Entry::Pending(_)))
    }
}

/// The endings the Import window lets be chosen: song files, words, bundles, presentation files,
/// PDFs, pictures and videos.
fn import_endings() -> Vec<&'static str> {
    let mut endings = load::song_file_endings();
    endings.push(load::SONG_PAIR_ENDING);
    endings.extend(load::words_endings());
    endings.extend(load::bundle_endings());
    endings.extend(deck::DECK_ENDINGS);
    endings.push(deck::PDF_ENDING);
    endings.extend(media::PICTURE_ENDINGS);
    endings
}

/// The batches with everything in them ready, taken out in the order they were started; the
/// others keep waiting.
fn take_ready(batches: &mut Vec<Batch>) -> Vec<Batch> {
    let (ready, waiting) = std::mem::take(batches).into_iter().partition(Batch::ready);
    *batches = waiting;
    ready
}

enum Landed {
    /// A song from a song file, a songbook or a bundle: into a playlist, more than
    /// [`file_drop::ASK_OVER`] of one import wait for the operator's word, as a drop's do.
    Song(usize),
    /// A presentation made from a PDF, a presentation file, pictures or a video.
    Made(usize),
    /// A media bin item, for a playlist.
    PlaylistItem(Item),
}

impl Landed {
    fn presentation(&self) -> Option<usize> {
        match self {
            Self::Song(at) | Self::Made(at) => Some(*at),
            Self::PlaylistItem(_) => None,
        }
    }
}

impl App {
    pub(crate) fn choose_files_to_import(&mut self) {
        let Some(running) = self.running.as_ref() else { return };
        let to = Destination::listed(&running.home_state);
        if let Some(files) = crate::testing_aids::var_os("SOFTPRESENTER_IMPORT_FILES") {
            self.import_files(std::env::split_paths(&files).collect(), to);
            return;
        }
        let endings = import_endings();
        let title = t("left.import", "Import files");
        let window = dialogs::Files::new(dialogs::Choose::Files, title).filter(title, &endings);
        self.ask(dialogs::For::ImportFiles(to), dialogs::Window::Files(window));
    }

    pub(crate) fn import_files(&mut self, paths: Vec<PathBuf>, destination: Destination) {
        let Some(running) = self.running.as_ref() else { return };
        if paths.is_empty() {
            return;
        }
        let ctx = running.egui_ctx.clone();
        // A song pack's songs go into the library named, as they always have: the one aimed at,
        // else the one shown (none for All Presentations).
        let pack_library = match &destination {
            Destination::Library(id) => Some(*id),
            Destination::AllSongs => None,
            Destination::Playlist { .. } => running.home_state.library_shown,
        };
        let mut batch = Batch { destination, entries: Vec::new() };
        let files: Vec<_> =
            expand_song_folders(paths).into_iter().map(|(path, kind)| (Route::of(&path, kind), path)).collect();
        let mut pictures: Vec<_> =
            files.iter().filter(|(route, _)| *route == Route::Picture).map(|(_, path)| path.clone()).collect();
        for (route, path) in files {
            let entry = match route {
                Route::Bible => Entry::Bible(path),
                Route::Video => Entry::Video(path),
                Route::Picture if !pictures.is_empty() => {
                    self.prepare_import_deck(deck::ordered_pictures(std::mem::take(&mut pictures)), &ctx)
                }
                Route::Picture => continue,
                Route::Presentation => {
                    let mode = presentation_mode(&path, None);
                    if mode == deck::ImportAs::Pictures && crate::convert::program_for(&path).is_none() {
                        Entry::Deck(Box::new(Err(crate::convert::none_installed(&path))))
                    } else {
                        self.prepare_import_deck(deck::Source::Presentation { path, mode }, &ctx)
                    }
                }
                Route::Slides => self.prepare_import_deck(deck::Source::File(path), &ctx),
                // Its own playlist, and the question about songs here already (`open_pack`).
                Route::Pack => {
                    let said = self.open_pack(path, None, pack_library, false);
                    self.say_file_import(said);
                    continue;
                }
                Route::Bundle => self.prepare_import_bundle(path),
                Route::Other => Entry::Other(path),
                Route::Songs => {
                    if let Some(Entry::Songs(songs)) = batch.entries.last_mut() {
                        songs.push(path);
                        continue;
                    }
                    Entry::Songs(vec![path])
                }
            };
            batch.entries.push(entry);
        }
        self.file_imports.push(batch);
        self.finish_file_imports();
    }

    fn prepare_import_deck(&mut self, source: deck::Source, ctx: &egui::Context) -> Entry {
        let key = PathBuf::from(Uuid::new_v4().to_string());
        let (waker, ctx) = (self.waker.clone(), ctx.clone());
        let name = source.name();
        crate::applog::event("slides", &format!("making slides from {name}"));
        // Drawn with the main theme, as anything imported is.
        if self.decks.start_as(key.clone(), source, None, move || {
            if let Some(waker) = &waker {
                let _ = waker.send_event(AppEvent::DeckDone);
            } else {
                ctx.request_repaint();
            }
        }) {
            Entry::Pending(key)
        } else {
            Entry::Deck(Box::new(Err(format!("Could not start making slides from {name}."))))
        }
    }

    fn prepare_import_bundle(&self, path: PathBuf) -> Entry {
        let Some(dir) = crate::bible_store::data_dir() else {
            return Entry::Bundle(Box::new(Err(
                t("notices.no_library_folder", "Could not find the library folder.").to_owned()
            )));
        };
        let key = PathBuf::from(Uuid::new_v4().to_string());
        let (tx, waker, answer) = (self.pack_tx.clone(), self.waker.clone(), key.clone());
        let started = std::thread::Builder::new().name("opening song bundle".to_owned()).spawn(move || {
            let staging = dir.join(format!(".opening-pack-{}", Uuid::new_v4()));
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let mut hand_over = BundleHandOver { tx, key: answer, waker, staging, name, handed: false };
            pretend_import_panic(&hand_over.name);
            let result = bundle::open(&path, &hand_over.staging)
                .map(|opened| OpenedBundle { opened, path })
                .map_err(|refused| refused.said);
            hand_over.send(result);
        });
        match started {
            Ok(_) => Entry::Pending(key),
            Err(error) => Entry::Bundle(Box::new(Err(error.to_string()))),
        }
    }

    pub(crate) fn finish_file_imports(&mut self) {
        for batch in take_ready(&mut self.file_imports) {
            self.apply_file_import(batch);
        }
    }

    fn apply_file_import(&mut self, batch: Batch) {
        let _stall = crate::stall::inside(crate::stall::Doing::Importing);
        let Some(running) = self.running.as_ref() else { return };
        let destination = batch.destination.still_there(&running.home_state);
        self.keep_removed();
        self.start_copying();
        let before = self.show.presentations().len();
        // Membership and selection are applied once, after all formats have contributed.
        let to = SongsTo { library: Some(None), quiet: true, ..SongsTo::default() };
        let mut landed = Vec::new();
        let mut commands = Vec::new();
        for entry in batch.entries {
            match entry {
                Entry::Songs(paths) => {
                    let done = self.import_song_documents(&paths, &to, Instant::now(), Imported::default());
                    landed.extend(done.landed.into_iter().map(Landed::Song));
                }
                Entry::Deck(made) => match *made {
                    Ok(made) => {
                        let title = made.presentation.title.clone();
                        let count = made.presentation.slide_count() as u64;
                        landed.push(Landed::Made(self.store_song(made.presentation).0));
                        let said = made.said.unwrap_or_else(|| {
                            crate::i18n::tn(
                                "notices.deck.made",
                                count,
                                "Made {n} slide from {name}.",
                                "Made {n} slides from {name}.",
                                &[("name", &title)],
                            )
                        });
                        self.say_file_import(Ok(said));
                    }
                    Err(problem) => self.say_file_import(Err(problem)),
                },
                Entry::Bundle(bundle) => match *bundle {
                    Ok(OpenedBundle { opened, path }) => {
                        let mut done = Imported::default();
                        self.take_songs(vec![SongRead::Bundle { opened, path, library: None }], &to, &mut done);
                        self.say_imported(&done);
                        landed.extend(done.landed.into_iter().map(Landed::Song));
                    }
                    Err(problem) => self.say_file_import(Err(problem)),
                },
                Entry::Video(path) => {
                    if self.add_media_file_to(&path, None).is_ok()
                        && let Some(media) = self.show.media().iter().find(|item| item.path == path)
                    {
                        if matches!(destination, Destination::Playlist { .. }) {
                            landed.push(Landed::PlaylistItem(Item::Media { id: media.id, name: media.name.clone() }));
                        } else {
                            let name = Path::new(&media.name)
                                .file_stem()
                                .map_or_else(|| media.name.clone(), |stem| stem.to_string_lossy().into_owned());
                            let slide = home::linked_media_slide(media);
                            landed.push(Landed::Made(self.store_song(deck::presentation(name, vec![slide])).0));
                        }
                    }
                }
                Entry::Bible(path) => self.install_bible(&path),
                Entry::Other(path) => self.add_dropped_file(&path),
                Entry::Pending(_) => unreachable!("only finished import batches are applied"),
            }
        }

        let mut seen = HashSet::new();
        landed.retain(|item| item.presentation().is_none_or(|at| seen.insert(at)));
        if landed.is_empty() {
            return;
        }
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let added = match destination {
            Destination::Playlist { mut spot, after } => {
                if let Some(at) = spot.found_in(&state.services) {
                    spot.index = at;
                    spot.after = after.and_then(|uid| state.services.list[at].place_of_uid(uid));
                }
                let items = landed
                    .into_iter()
                    .map(|item| {
                        let song = matches!(item, Landed::Song(_));
                        let item = match item {
                            Landed::Song(at) | Landed::Made(at) => {
                                Item::song(state.song_keys[at].clone(), self.show.presentations()[at].title.clone())
                            }
                            Landed::PlaylistItem(item) => item,
                        };
                        (item, song)
                    })
                    .collect();
                let (added, first) = place_playlist_import(state, &spot, items);
                if let Some(first) = first {
                    studio_open_import(&self.show, state, &mut commands, first);
                }
                added.map(Added::Playlist)
            }
            Destination::Library(id) => {
                let mut songs = landed.iter().filter_map(Landed::presentation).peekable();
                let first = songs.peek().copied();
                let mut added = Vec::new();
                if let Some(library) = state.libraries.iter_mut().find(|library| library.id == id) {
                    for at in songs {
                        let key = &state.song_keys[at];
                        if !library.has(key) {
                            library.songs.push(key.clone());
                            added.push(key.clone());
                        }
                    }
                }
                state.libraries_changed |= !added.is_empty();
                if !state.playlist_open
                    && state.library_shown == Some(id)
                    && let Some(first) = first
                {
                    pick_library_import(&self.show, state, first);
                    commands.push(Command::Select(first));
                }
                (!added.is_empty()).then_some(Added::Library { id, songs: added })
            }
            Destination::AllSongs => {
                let mut songs = landed.iter().filter_map(Landed::presentation).peekable();
                if !state.playlist_open
                    && state.library_shown.is_none()
                    && let Some(&first) = songs.peek()
                {
                    pick_library_import(&self.show, state, first);
                    commands.push(Command::Select(first));
                }
                let new: Vec<_> = songs.filter(|at| *at >= before).collect();
                (!new.is_empty()).then_some(Added::AllSongs(new))
            }
        };
        running.home_window.request_redraw();
        if let Some(added) = added {
            self.history.remember_removed(crate::removed::Removed::Import(Box::new(added)));
        }
        if !commands.is_empty() {
            self.apply(commands);
        }
    }

    fn say_file_import(&mut self, said: Result<String, String>) {
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.outcome(said);
            running.home_window.request_redraw();
        }
    }
}

fn expand_song_folders(paths: Vec<PathBuf>) -> Vec<(PathBuf, Kind)> {
    let mut files = Vec::new();
    for path in paths {
        let kind = file_drop::kind_of(&path);
        if kind == Kind::Song && path.is_dir() {
            files.extend(load::files_to_import(&[path]).into_iter().map(|(file, _)| {
                let kind = file_drop::kind_of(&file);
                (file, kind)
            }));
        } else {
            files.push((path, kind));
        }
    }
    files
}

fn studio_open_import(show: &sp_engine::Show, state: &mut HomeState, commands: &mut Vec<Command>, at: usize) {
    if !home::TitleFilter::new(&state.filter).matches(state.services.front().items[at].title()) {
        state.filter.clear();
    }
    state.editing = None;
    state.playlist_scroll_to = Some(at);
    state.item_picks.places = vec![at];
    state.item_picks.anchor = Some(at);
    state.item_picks.made_in(&state.services);
    crate::studio::carry_out_item_ask(show, state, commands, crate::studio::ItemAsk::Open(at));
}

fn pick_library_import(show: &sp_engine::Show, state: &mut HomeState, at: usize) {
    if !home::TitleFilter::new(&state.filter).matches(&show.presentations()[at].title) {
        state.filter.clear();
    }
    if !state.list_kind.lists(crate::kept::is_song(&show.presentations()[at])) {
        state.list_kind = crate::kept::ListKind::All;
    }
    state.editing = None;
    state.bible_open = false;
    state.picked_songs = vec![at];
    state.song_anchor = Some(at);
    state.picking = home::Picking::Songs;
    state.song_scroll_to = Some(at);
}

/// Puts an import's items (each with whether it is a song read from a file) into the playlist
/// `spot` names, in their order, as songs dropped on it go in ([`crate::put_in_playlist`]).
/// More songs than [`file_drop::ASK_OVER`] wait for the operator's word, as a drop's do
/// ([`crate::put_dropped_in_playlist`]): the notices ask "Add 31 songs to the playlist
/// Sunday?", and they are in the library meanwhile; the rest (slides made, pictures and videos)
/// go in at once. Returns what went in now, for Undo, and the place of the first of it, to open,
/// when the playlist is the one listed.
fn place_playlist_import(
    state: &mut HomeState,
    spot: &PlaylistSpot,
    items: Vec<(Item, bool)>,
) -> (Option<crate::removed::RemovedItems>, Option<usize>) {
    let Some(playlist) = spot.found_in(&state.services) else { return (None, None) };
    let front = playlist == state.services.front_at();
    let songs = items.iter().filter(|(_, song)| *song).count();
    let (now, held): (Vec<_>, Vec<_>) =
        if songs > file_drop::ASK_OVER { items.into_iter().partition(|(_, song)| !song) } else { (items, Vec::new()) };
    let before = state.services.list[playlist].items.len();
    // Where `Services::put_in` puts them.
    let start = spot.after.filter(|_| front).map_or(before, |after| (after + 1).min(before));
    crate::put_in_playlist(state, spot, now.into_iter().map(|(item, _)| item).collect());
    let list = &state.services.list[playlist];
    let count = list.items.len() - before;
    let added = (count > 0).then(|| crate::removed::RemovedItems {
        playlist,
        name: list.name.clone(),
        items: list.items[start..start + count]
            .iter()
            .cloned()
            .enumerate()
            .map(|(at, item)| (start + at, item))
            .collect(),
        live_item: None,
        chosen: None,
    });
    if !held.is_empty() {
        // After what went in now, if any did, so Add keeps the import's order where it can.
        let after = if count > 0 { Some(start + count - 1) } else { spot.after };
        let drop = state.dropped_songs.start();
        crate::put_dropped_in_playlist(
            state,
            &PlaylistSpot { after, ..spot.clone() },
            held.into_iter().map(|(item, _)| item).collect(),
            drop,
        );
    }
    let first = (front && state.playlist_open && count > 0).then_some(start);
    (added, first)
}

/// The batch's change to its destination. Songs in a playlist or named library stay available
/// in All Songs when their membership is undone, as with the app's other list edits.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Added {
    Playlist(crate::removed::RemovedItems),
    Library {
        id: Uuid,
        songs: Vec<String>,
    },
    AllSongs(Vec<usize>),
    /// The whole of an import from Find songs on this computer, with its libraries. Undone only as
    /// far as nobody touched it since (`App::take_back_import`).
    Whole(crate::import_report::Whole),
}

impl App {
    pub(crate) fn redo_file_import(&mut self, added: &Added, redo: bool) -> bool {
        match added {
            Added::Playlist(items) => self
                .running
                .as_mut()
                .is_some_and(|running| crate::removed::redo_items(&mut running.home_state, items, redo)),
            Added::Library { id, songs } => {
                let Some(running) = self.running.as_mut() else { return false };
                let state = &mut running.home_state;
                let Some(library) = state.libraries.iter_mut().find(|library| library.id == *id) else { return false };
                if redo {
                    for key in songs {
                        if !library.has(key) {
                            library.songs.push(key.clone());
                        }
                    }
                } else {
                    let keys: HashSet<_> = songs.iter().collect();
                    library.songs.retain(|key| !keys.contains(key));
                }
                state.libraries_changed = true;
                true
            }
            Added::AllSongs(songs) => {
                let staying = self.import_songs_staying(added, redo);
                let songs: Vec<usize> = songs.iter().copied().filter(|at| !staying.contains(at)).collect();
                self.redo_all_songs_import(&songs, redo)
            }
            // Taken back and put back in `undo_removed`, which says why where it can't be.
            Added::Whole(_) => false,
        }
    }

    /// Why Undo can't take back an import into All Songs, if it can't: the import's files go,
    /// and a song in one now is in a playlist or library that would then list a song not there.
    /// The playlist's or library's own imports only take their songs out of it, so are never
    /// refused here; nor is a Redo. The step is taken all the same (`App::undo_removed`): a Redo
    /// then puts back nothing, and Undo after it tries again.
    pub(crate) fn import_undo_refused(&self, added: &Added, redo: bool) -> Option<String> {
        let Added::AllSongs(songs) = added else { return None };
        let state = &self.running.as_ref()?.home_state;
        if redo {
            return None;
        }
        songs.iter().find_map(|&at| {
            let key = state.song_keys.get(at)?;
            let title = self.show.presentations().get(at).map_or("", |song| song.title.as_str());
            let lists = |item: &Item| matches!(item, Item::Song { key: have, .. } if have == key);
            if let Some(playlist) = state.services.list.iter().find(|playlist| playlist.items.iter().any(lists)) {
                return Some(crate::i18n::tf(
                    "notices.undo.import_in_playlist",
                    "{title} is in the playlist {playlist} now, so the import can't be undone.",
                    &[("title", title), ("playlist", &playlist.name)],
                ));
            }
            let library = state.libraries.iter().find(|library| library.has(key))?;
            Some(crate::i18n::tf(
                "notices.undo.import_in_library",
                "{title} is in the library {library} now, so the import can't be undone.",
                &[("title", title), ("library", &library.name)],
            ))
        })
    }

    /// The songs of an import into All Songs that Undo leaves where they are, in the library and on
    /// the screens: words typed for them wait in Edit Words, and would go with them. None for a
    /// Redo, which finds them there and writes only those Undo took away.
    pub(crate) fn import_songs_staying(&self, added: &Added, redo: bool) -> Vec<usize> {
        let (Added::AllSongs(songs), Some(running), false) = (added, self.running.as_ref(), redo) else {
            return Vec::new();
        };
        let state = &running.home_state;
        songs.iter().copied().filter(|at| !state.removed_songs.contains(at) && state.words_wait(*at)).collect()
    }

    /// Takes these songs an import brought out of the library, their files too, or (`redo`) puts
    /// back those that went. A file changed outside the app meanwhile stays, and its song comes back
    /// into the list (`App::bring_back_song`).
    pub(crate) fn redo_all_songs_import(&mut self, songs: &[usize], redo: bool) -> bool {
        // Undone, its songs come off the screens first, as songs deleted do.
        if !redo {
            self.take_off_screens(songs);
        }
        let Some(running) = self.running.as_mut() else { return false };
        let state = &mut running.home_state;
        // What Undo took away: a Redo writes only these again. A song Undo was refused for kept
        // its file, which a write expecting none would find changed and hold the song for.
        let taken: Vec<usize> = songs.iter().copied().filter(|at| state.removed_songs.contains(at)).collect();
        let mut opens = None;
        if redo {
            state.removed_songs.retain(|at| !songs.contains(at));
        } else {
            opens = state.take_songs_away(&mut self.show, songs, |_, state| {
                state.removed_songs.extend_from_slice(songs);
            });
        }
        for &at in songs {
            let (Some(Some(file)), Some(song)) =
                (self.sources.get(at).cloned(), self.show.presentations().get(at).cloned())
            else {
                continue;
            };
            if redo {
                if !taken.contains(&at) {
                    continue;
                }
                let mut save = crate::writer::Save::new(
                    file.clone(),
                    crate::writer::Kind::Song,
                    crate::writer::Guard::Unchanged(None),
                    move || sp_model::to_library_json(&song).into_bytes(),
                );
                save.make_folder = true;
                let seq = self.writer.write(save);
                self.stamps.writing(&file, seq);
            } else {
                self.unsaved.retain(|index| *index != at);
                let (stays, waker) = (self.free_songbooks.stays(), self.waker.clone());
                self.writer.then(vec![file.clone()], move || match std::fs::read(&file) {
                    Ok(bytes) if bytes == sp_model::to_library_json(&song).as_bytes() => std::fs::remove_file(&file)
                        .map_err(|error| format!("Could not undo the import of {}: {error}", song.title)),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    _ => {
                        let _ = stays.send(vec![file]);
                        if let Some(waker) = waker {
                            let _ = waker.send_event(crate::AppEvent::SongbookDone);
                        }
                        Err(format!("Could not undo the import of {} because its file changed.", song.title))
                    }
                });
            }
        }
        if let Some(opens) = opens {
            self.apply(vec![opens]);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outside::Waiting;

    fn songs(from: usize, count: usize) -> Vec<(Item, bool)> {
        (from..from + count).map(|n| (Item::song(format!("song-{n}"), format!("Song {n}")), true)).collect()
    }

    fn titles(state: &HomeState) -> Vec<String> {
        state.services.list[0].items.iter().map(|item| item.title().to_owned()).collect()
    }

    fn asked(state: &HomeState) -> Vec<(u64, String)> {
        state
            .notices
            .entries()
            .filter_map(|notice| match notice.about {
                Some(Waiting::Drop(drop)) => Some((drop, notice.text.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_import_window_lets_videos_be_chosen() {
        let endings = import_endings();
        for video in media::VIDEOS {
            assert!(endings.contains(&video), "{video} can't be chosen: {endings:?}");
        }
        for other in ["pptx", "key", "pdf", "png", "txt", "pro", "xml"] {
            assert!(endings.contains(&other), "{other} can't be chosen: {endings:?}");
        }
    }

    #[test]
    fn a_batch_ready_is_applied_whatever_an_earlier_one_waits_for() {
        let batch = |entries: Vec<Entry>| Batch { destination: Destination::AllSongs, entries };
        let songs = |name: &str| Entry::Songs(vec![PathBuf::from(name)]);
        let waiting = |key: &str| Entry::Pending(PathBuf::from(key));
        let names = |batches: &[Batch]| -> Vec<String> {
            batches
                .iter()
                .map(|batch| match &batch.entries[..] {
                    [Entry::Songs(paths), ..] => paths[0].display().to_string(),
                    [Entry::Pending(key), ..] => format!("waiting {}", key.display()),
                    _ => String::new(),
                })
                .collect()
        };
        // A presentation file being made into slides first, then a song, a bundle being opened,
        // and another song.
        let mut batches = vec![
            batch(vec![waiting("slides"), songs("beside the slides")]),
            batch(vec![songs("first")]),
            batch(vec![waiting("bundle")]),
            batch(vec![songs("second")]),
        ];
        assert_eq!(names(&take_ready(&mut batches)), ["first", "second"]);
        assert_eq!(names(&batches), ["waiting slides", "waiting bundle"]);
        assert!(take_ready(&mut batches).is_empty(), "nothing more is ready");
        // The bundle opened: its batch comes in, the slides' still waits.
        *batches[1].pending(Path::new("bundle")).unwrap() = Entry::Bundle(Box::new(Err("not a bundle".to_owned())));
        assert_eq!(take_ready(&mut batches).len(), 1);
        assert_eq!(names(&batches), ["waiting slides"]);
        // The slides came to nothing: the song beside them comes in all the same.
        *batches[0].pending(Path::new("slides")).unwrap() = Entry::Deck(Box::new(Err("failed".to_owned())));
        assert_eq!(take_ready(&mut batches).len(), 1);
        assert!(batches.is_empty());
    }

    #[test]
    fn each_file_is_routed_by_what_it_is_and_a_pack_keeps_its_own_way() {
        let path = Path::new;
        assert_eq!(Route::of(path("Sunday.sppack"), Kind::Pack), Route::Pack);
        assert_eq!(Route::of(path("Harbour.proBundle"), Kind::Song), Route::Bundle);
        assert_eq!(Route::of(path("Psalm.txt"), Kind::Song), Route::Songs);
        assert_eq!(Route::of(path("Sermon.pptx"), Kind::Slides), Route::Presentation);
        assert_eq!(Route::of(path("Sermon.pdf"), Kind::Slides), Route::Slides);
        assert_eq!(Route::of(path("Sky.png"), Kind::Media), Route::Picture);
        assert_eq!(Route::of(path("Waves.mov"), Kind::Media), Route::Video);
        assert_eq!(Route::of(path("Bible.spb"), Kind::Bible), Route::Bible);
        // A file of no kind known by its ending is looked into as a drop's is (a Bible, whatever
        // its ending), never taken for a song.
        assert_eq!(Route::of(path("Genesis.bk"), Kind::Other), Route::Other);
    }

    #[test]
    fn an_openlyrics_file_is_a_song_by_what_it_holds_and_other_xml_is_looked_into() {
        let dir = std::env::temp_dir().join(format!("sp-import-xml-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Grace.xml");
        std::fs::write(
            &song,
            "<song xmlns=\"http://openlyrics.info/namespace/2009/song\" version=\"0.9\"><properties><titles>\
             <title>Amazing Grace</title></titles></properties><lyrics><verse name=\"v1\"><lines>Amazing grace\
             </lines></verse></lyrics></song>",
        )
        .unwrap();
        let feed = dir.join("Feed.xml");
        std::fs::write(&feed, "<rss version=\"2.0\"><channel><title>News</title></channel></rss>").unwrap();
        // Read as songs, as any song file is: into the playlist or library you're in.
        assert_eq!(Route::of(&song, file_drop::kind_of(&song)), Route::Songs);
        // Any other XML is no song: looked into as a file of no known kind (a Bible, if it is one).
        assert_eq!(Route::of(&feed, file_drop::kind_of(&feed)), Route::Other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn thirty_songs_go_into_the_playlist_at_once_and_more_wait_for_add_as_a_drops_do() {
        let spot = |state: &HomeState| PlaylistSpot {
            index: 0,
            name: state.services.list[0].name.clone(),
            after: None,
            drop: None,
        };
        // Thirty: in at once, in their order, nothing asked; Undo has all of them.
        let mut state = HomeState::default();
        let service = spot(&state);
        let (added, _) = place_playlist_import(&mut state, &service, songs(0, 30));
        assert_eq!(state.services.list[0].items.len(), 30);
        assert_eq!(added.map(|added| added.items.len()), Some(30));
        assert!(asked(&state).is_empty());

        // Thirty-one songs and a presentation made from a PDF: the presentation goes in, the
        // songs wait, and the notices ask about them; Undo has what went in.
        let mut state = HomeState::default();
        let mut items = vec![(Item::song("sermon".to_owned(), "Sermon".to_owned()), false)];
        items.extend(songs(0, 31));
        let service = spot(&state);
        let (added, _) = place_playlist_import(&mut state, &service, items);
        assert_eq!(titles(&state), ["Sermon"]);
        assert_eq!(added.map(|added| added.items.len()), Some(1));
        let questions = asked(&state);
        assert_eq!(
            questions.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(),
            ["Add 31 songs to the playlist Service?"]
        );
        // Add: they go in after what went in already, in their order.
        crate::answer_dropped(&mut state, questions[0].0, true);
        let now = titles(&state);
        assert_eq!(now.len(), 32);
        assert_eq!((now[0].as_str(), now[1].as_str(), now[31].as_str()), ("Sermon", "Song 0", "Song 30"));

        // Thirty-one songs alone: nothing goes in until Add, so there is nothing to undo.
        let mut state = HomeState::default();
        let service = spot(&state);
        let (added, first) = place_playlist_import(&mut state, &service, songs(0, 31));
        assert!(state.services.list[0].items.is_empty());
        assert_eq!((added, first), (None, None));
        assert_eq!(asked(&state).len(), 1);
    }
}
