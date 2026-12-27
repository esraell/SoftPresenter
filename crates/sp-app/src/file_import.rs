//! The file chooser and file drops share an import batch. Decks and bundles are prepared off
//! the window thread, then the batch is applied in file order and recorded as one undo step.
//! Each batch is applied as soon as everything in it is ready, whatever earlier batches are
//! still waiting for (slides from a presentation file can take minutes to make): a batch finds
//! its place (the playlist, and the item it goes after) as it is applied, and Undo takes batches
//! back in the order they were applied.
//! A song pack is the exception: it comes in as it always has (`App::open_pack`), its songs
//! into the library and its playlist as a new playlist, asking first about songs the library
//! has already; nothing of it goes into the list in front.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_engine::Command;
use sp_model::{Presentation, Uuid};

use crate::as_pictures::CameAsSlides;
use crate::coming_in::Stand;
use crate::file_drop::{self, DropTarget, Kind};
use crate::free_songbooks_cli::Stay;
use crate::home::{self, HomeState};
use crate::i18n::t;
use crate::import_report::{Stayed, Stays, Whole, WholeSong};
use crate::service::Item;
use crate::{App, AppEvent, Imported, PlaylistSpot, SongsTo, bundle, deck, dialogs, import_ahead, load, media};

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
    pub(crate) fn listed(state: &HomeState) -> Self {
        if let Some(spot) = home::playlist_listed(state) {
            Self::playlist(state, spot)
        } else {
            state.library_shown.map_or(Self::AllSongs, Self::Library)
        }
    }

    pub(crate) fn playlist(state: &HomeState, spot: PlaylistSpot) -> Self {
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

    /// The playlist's name, if it is one that has been renamed or deleted since.
    fn playlist_gone(&self, state: &HomeState) -> Option<String> {
        match self {
            Self::Playlist { spot, .. } if spot.found_in(&state.services).is_none() => Some(spot.name.clone()),
            _ => None,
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

/// How an import's slides are made, where whoever asked for it said more than where they go.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct How {
    /// As slides or as pictures, for a presentation file that can be either.
    deck_as: Option<deck::ImportAs>,
    /// The title, when one presentation is made; several are each named after their file.
    name: Option<String>,
    theme: Option<Uuid>,
    /// Pictures go in the order their names number them, not the order they were given in.
    pictures_by_name: bool,
    /// The slides these are the pictures of ([`crate::as_pictures`]).
    pictures_of: Option<CameAsSlides>,
}

impl How {
    /// Of the files chosen from New Presentation, with what it asked of them.
    fn new_files(asked: &home::NewFiles) -> How {
        How {
            deck_as: asked.deck_as,
            name: asked.name.clone(),
            theme: asked.theme,
            pictures_by_name: true,
            pictures_of: None,
        }
    }

    /// Of the file slides came in from, once more, as pictures.
    pub(crate) fn pictures_of(slides: CameAsSlides, title: String, theme: Option<Uuid>) -> How {
        How {
            deck_as: Some(deck::ImportAs::Pictures),
            name: Some(title),
            theme,
            pictures_by_name: false,
            pictures_of: Some(slides),
        }
    }

    /// What each presentation of an import is made from, in the files' order: all its `pictures`
    /// together, where the first of them is. `None` for a file no slides are made from, and for the
    /// pictures after the first.
    fn source(&self, route: &Route, path: &Path, pictures: &mut Vec<PathBuf>) -> Option<deck::Source> {
        match route {
            Route::Picture if !pictures.is_empty() => {
                let files = std::mem::take(pictures);
                Some(if self.pictures_by_name { deck::chosen_pictures(files) } else { deck::ordered_pictures(files) })
            }
            Route::Presentation => {
                Some(deck::Source::Presentation { path: path.to_owned(), mode: presentation_mode(path, self.deck_as) })
            }
            Route::Slides => Some(deck::Source::File(path.to_owned())),
            _ => None,
        }
    }
}

pub(crate) enum Entry {
    /// Song files, songbooks and bundles, still to be read.
    Songs(Vec<PathBuf>),
    /// Those, in the library now.
    In(Box<Imported>),
    /// Songs being read or slides being made, by their key here, and what they are made from.
    Pending {
        key: PathBuf,
        name: String,
    },
    Deck(Box<Result<deck::Finished, String>>),
    Video(PathBuf),
    Bible(PathBuf),
    /// A file of no kind the import knows: the media bin says why it can't take it.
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

/// Testing aid: SOFTPRESENTER_IMPORT_PANIC=NAME makes the thread making slides from, or opening,
/// a file of that name (or comparing a song pack of that name again, or copying the songs it is to
/// replace; "NAME again": copying those changed since they were copied) panic before it starts, as a
/// fault nobody has found yet would. Without the switch (and in any copy that isn't a test copy) there
/// is nothing to do.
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
    /// Where the operator was in the window as it was asked for: one who has gone elsewhere since
    /// isn't brought to what came in.
    stood: Option<Stand>,
    how: How,
    entries: Vec<Entry>,
}

impl Batch {
    pub(crate) fn pending(&mut self, key: &Path) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| matches!(entry, Entry::Pending { key: have, .. } if have.as_path() == key))
    }

    fn ready(&self) -> bool {
        self.entries.iter().all(|entry| !matches!(entry, Entry::Pending { .. }))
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
        self.import_files_as(paths, destination, How::default());
    }

    /// Imports the files chosen from New Presentation, as its card says, into the playlist it listed.
    pub(crate) fn import_new_files(&mut self, paths: Vec<PathBuf>, asked: home::NewFiles) {
        let Some(running) = self.running.as_ref() else { return };
        let how = How::new_files(&asked);
        let to = match asked.playlist {
            Some(spot) => Destination::playlist(&running.home_state, spot),
            None => running.home_state.library_shown.map_or(Destination::AllSongs, Destination::Library),
        };
        self.import_files_as(paths, to, how);
    }

    pub(crate) fn import_files_as(&mut self, paths: Vec<PathBuf>, destination: Destination, how: How) {
        let Some(running) = self.running.as_ref() else { return };
        if paths.is_empty() {
            return;
        }
        // A song pack's songs go into the library named, as they always have: the one aimed at,
        // else the one shown (none for All Presentations).
        let pack_library = match &destination {
            Destination::Library(id) => Some(*id),
            Destination::AllSongs => None,
            Destination::Playlist { .. } => running.home_state.library_shown,
        };
        let batch = Batch { destination, stood: self.stand(), how, entries: Vec::new() };
        // What each is, is found out on a thread: a folder can have thousands of files, and a
        // drive that has gone holds up whoever looks at it.
        let names = import_ahead::names_of(&paths);
        let look = move |_: &std::sync::atomic::AtomicBool| expand_song_folders(paths);
        self.bringing.start_songs(names, look, move |app, _, files| match files {
            Ok(files) => app.import_found(files, batch, pack_library),
            Err(problem) => app.say_file_import(Err(problem)),
        });
    }

    /// Starts importing the files found, each with its kind.
    fn import_found(&mut self, files: Vec<(PathBuf, Kind)>, mut batch: Batch, pack_library: Option<Uuid>) {
        if self.running.is_none() {
            return;
        }
        let files: Vec<_> = files.into_iter().map(|(path, kind)| (Route::of(&path, kind), path)).collect();
        let mut pictures: Vec<_> =
            files.iter().filter(|(route, _)| *route == Route::Picture).map(|(_, path)| path.clone()).collect();
        // The presentations a program on this computer draws, which takes a while.
        let (mut drawing, mut drawn_as, mut decks) = (Vec::new(), Vec::new(), 0_usize);
        for (route, path) in files {
            let entry = match route {
                Route::Bible => Entry::Bible(path),
                Route::Video => Entry::Video(path),
                Route::Picture | Route::Presentation | Route::Slides => {
                    let Some(source) = batch.how.source(&route, &path, &mut pictures) else { continue };
                    let drawn = matches!(source, deck::Source::Presentation { mode: deck::ImportAs::Pictures, .. })
                        .then(|| crate::as_pictures::pictures_title(&source.name()));
                    decks += 1;
                    let entry = self.prepare_import_deck(source, batch.how.theme);
                    if let (Some(title), Entry::Pending { key, .. }) = (drawn, &entry) {
                        drawing.push(title);
                        drawn_as.push(key.clone());
                    }
                    entry
                }
                // Its own playlist, and what comes of songs here already (`open_pack`).
                Route::Pack => {
                    let said = self.open_pack(path, crate::pack_look::Asked::Window, Vec::new(), pack_library).said();
                    self.say_file_import(said);
                    continue;
                }
                Route::Other => Entry::Other(path),
                // Read together, on a thread of their own, once all of them are known.
                Route::Songs | Route::Bundle => {
                    if let Some(Entry::Songs(songs)) = batch.entries.last_mut() {
                        songs.push(path);
                        continue;
                    }
                    Entry::Songs(vec![path])
                }
            };
            batch.entries.push(entry);
        }
        for entry in &mut batch.entries {
            if let Entry::Songs(paths) = entry {
                *entry = self.prepare_import_songs(std::mem::take(paths));
            }
        }
        // A name typed is one presentation's.
        batch.how.name = batch.how.name.take().filter(|_| decks == 1);
        self.say_making_slides(&deck::listed(&drawing), drawn_as);
        self.file_imports.push(batch);
        self.finish_file_imports();
    }

    /// Drawn with `theme`, or with the main one as anything imported is.
    fn prepare_import_deck(&mut self, source: deck::Source, theme: Option<Uuid>) -> Entry {
        let key = PathBuf::from(Uuid::new_v4().to_string());
        let waker = self.waker.clone();
        let name = source.name();
        crate::applog::event("slides", &format!("making slides from {name}"));
        if self.decks.start_as(key.clone(), source, theme, move || {
            if let Some(waker) = &waker {
                let _ = waker.send_event(AppEvent::DeckDone);
            }
        }) {
            Entry::Pending { key, name }
        } else {
            Entry::Deck(Box::new(Err(format!("Could not start making slides from {name}."))))
        }
    }

    fn prepare_import_songs(&mut self, paths: Vec<PathBuf>) -> Entry {
        let key = PathBuf::from(Uuid::new_v4().to_string());
        let answer = key.clone();
        // Membership and selection are applied once, after all formats have contributed.
        let to = SongsTo { library: Some(None), quiet: true, ..SongsTo::default() };
        let (asked, name) = (self.as_asked(), import_ahead::names_of(&paths).join(", "));
        self.read_songs(paths, to, Imported::default(), asked, move |app, _, done| {
            if let Some(entry) = app.file_imports.iter_mut().find_map(|batch| batch.pending(&answer)) {
                *entry = Entry::In(Box::new(done));
            }
            app.finish_file_imports();
        });
        Entry::Pending { key, name }
    }

    pub(crate) fn finish_file_imports(&mut self) {
        for batch in take_ready(&mut self.file_imports) {
            self.apply_file_import(batch);
        }
    }

    /// The app quits: the files of these imports that nothing was begun with aren't brought in any
    /// more. Gives their names, for the next start to say.
    pub(crate) fn leave_files_not_begun(&mut self) -> Vec<String> {
        self.leave_out_of_imports(|entry| match entry {
            Entry::Bible(path) | Entry::Other(path) => Some(crate::file_name(path)),
            _ => None,
        })
    }

    /// The app quits: what has come of the imports that wait for slides being made goes where it was
    /// asked for. Gives what the others are made from, for the next start to say.
    pub(crate) fn stop_file_imports(&mut self) -> Vec<String> {
        self.decks.stop_reading();
        let lost = self.leave_out_of_imports(|entry| match entry {
            Entry::Pending { name, .. } => Some(name.clone()),
            _ => None,
        });
        self.finish_file_imports();
        lost
    }

    /// Takes out of the imports under way what `named` gives a name for, and gives the names.
    fn leave_out_of_imports(&mut self, named: impl Fn(&Entry) -> Option<String>) -> Vec<String> {
        let mut out = Vec::new();
        for batch in &mut self.file_imports {
            batch.entries.retain(|entry| {
                let name = named(entry);
                let stays = name.is_none();
                out.extend(name);
                stays
            });
        }
        out
    }

    fn apply_file_import(&mut self, batch: Batch) {
        let _stall = crate::stall::inside(crate::stall::Doing::Importing);
        let Some(running) = self.running.as_ref() else { return };
        let playlist_gone = batch.destination.playlist_gone(&running.home_state);
        let destination = batch.destination.still_there(&running.home_state);
        let how = batch.how;
        // Pictures asked for beside their slides aren't opened over what is being shown.
        let showing = how.pictures_of.is_some() && (self.show.live().is_some() || self.announcing.is_some());
        let moved = showing || batch.stood != self.stand();
        self.keep_removed();
        let slides_there = how.pictures_of.as_ref().is_some_and(|slides| self.place_of_song(slides.song).is_some());
        // The songs that weren't in the library before.
        let mut new = HashSet::new();
        let mut landed = Vec::new();
        let mut commands = Vec::new();
        // The notice that says its songs are in.
        let mut notice = None;
        let video = |entry: &Entry| if let Entry::Video(path) = entry { Some(path.clone()) } else { None };
        let videos: Vec<PathBuf> = batch.entries.iter().filter_map(video).collect();
        let originals = self.originals_among(&videos);
        for entry in batch.entries {
            match entry {
                Entry::In(done) => {
                    notice = done.notice.or(notice);
                    new.extend(done.came);
                    landed.extend(done.landed.into_iter().map(Landed::Song));
                }
                Entry::Deck(made) => match *made {
                    Ok(mut made) => {
                        if let Some(name) = &how.name {
                            made.presentation.title.clone_from(name);
                        }
                        let title = made.presentation.title.clone();
                        let count = made.presentation.slide_count() as u64;
                        let song = made.presentation.id;
                        let at = self.store_song(made.presentation).0;
                        landed.push(Landed::Made(at));
                        new.insert(at);
                        let said = match made.said {
                            said if how.pictures_of.is_some() => {
                                crate::as_pictures::done_words(&title, count as usize, said, slides_there)
                            }
                            Some(said) => said,
                            None => crate::i18n::tn(
                                "notices.deck.made",
                                count,
                                "Made {n} slide from {name}.",
                                "Made {n} slides from {name}.",
                                &[("name", &title)],
                            ),
                        };
                        match made.to_check {
                            Some(file) => self.say_came_as_slides(said, CameAsSlides { file, song }),
                            None => self.say_file_import(Ok(said)),
                        }
                    }
                    // No pictures came of it: the key is there again, to try once more.
                    Err(problem) => match how.pictures_of.clone() {
                        Some(slides) => self.offer_pictures(crate::notices::Kind::Trouble, problem, slides),
                        None => self.say_file_import(Err(problem)),
                    },
                },
                Entry::Video(path) => {
                    if self.add_media_file_to(&path, None, &originals).is_ok()
                        && let Some(media) = self.item_of_file(&path, &originals)
                    {
                        if matches!(destination, Destination::Playlist { .. }) {
                            landed.push(Landed::PlaylistItem(Item::Media { id: media.id, name: media.name.clone() }));
                        } else {
                            let name = Path::new(&media.name)
                                .file_stem()
                                .map_or_else(|| media.name.clone(), |stem| stem.to_string_lossy().into_owned());
                            let slide = home::linked_media_slide(media);
                            landed.push(Landed::Made(self.store_song(deck::presentation(name, vec![slide])).0));
                            new.extend(landed.last().and_then(Landed::presentation));
                        }
                    }
                }
                Entry::Bible(path) => self.install_bible(&path),
                Entry::Other(path) => self.add_dropped_file(&path),
                Entry::Pending { .. } | Entry::Songs(_) => unreachable!("only finished import batches are applied"),
            }
        }

        // Each once; and not one deleted since it came in, while the others were still being made.
        let mut seen: HashSet<usize> = self.removed_songs().iter().copied().collect();
        landed.retain(|item| item.presentation().is_none_or(|at| seen.insert(at)));
        if landed.is_empty() {
            return;
        }
        if let (Some(name), Some(running)) = (playlist_gone, self.running.as_mut()) {
            running.home_state.notices.warning(crate::i18n::tf(
                "notices.import.playlist_gone",
                "There is no playlist {name} any more: what was imported is in the library only.",
                &[("name", &name)],
            ));
        }
        let songs_came: Vec<WholeSong> = landed
            .iter()
            .filter_map(Landed::presentation)
            .filter(|at| new.contains(at))
            .filter_map(|at| {
                // (As it came, if somebody changed it while the others were still being made.)
                let was = self.history.first_was(at).or_else(|| self.show.presentations().get(at).cloned())?;
                Some(WholeSong { at, was, print: String::new() })
            })
            .collect();
        // Songs that wait for a yes to go into the playlist can't be taken back under the question.
        let some_wait = matches!(destination, Destination::Playlist { .. })
            && landed.iter().filter(|item| matches!(item, Landed::Song(_))).count() > file_drop::ASK_OVER;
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
                let (added, first) =
                    home::keeping_open(state, moved, |state| place_playlist_import(state, &spot, items));
                if let Some(first) = first.filter(|_| !moved) {
                    studio_open_import(&self.show, state, &mut commands, first);
                }
                added.map(Added::Playlist)
            }
            Destination::Library(id) => {
                let mut songs = landed.iter().filter_map(Landed::presentation).peekable();
                let first = songs.peek().copied();
                let mut added = Vec::new();
                if let Some(library) = state.libraries.iter_mut().find(|library| library.id == id) {
                    let mut has: HashSet<String> = library.songs.iter().cloned().collect();
                    let keys = songs.map(|at| state.song_keys[at].clone());
                    added.extend(keys.filter(|key| has.insert(key.clone())));
                    library.songs.extend_from_slice(&added);
                }
                state.libraries_changed |= !added.is_empty();
                if !moved
                    && !state.playlist_open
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
                if !moved
                    && !state.playlist_open
                    && state.library_shown.is_none()
                    && let Some(&first) = songs.peek()
                {
                    pick_library_import(&self.show, state, first);
                    commands.push(Command::Select(first));
                }
                let new: Vec<_> = songs.filter(|at| new.contains(at)).collect();
                (!new.is_empty()).then_some(Added::AllSongs(new))
            }
        };
        running.home_window.request_redraw();
        if let Some(added) = added {
            self.history.remember_removed(crate::removed::Removed::Import(Box::new(added)));
            if let (Some(notice), Some(step), false) = (notice, self.history.last_step(), some_wait) {
                self.with_state(|state| state.notices.can_undo(notice, step, songs_came));
            }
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
    if !crate::song_search::finds(&state.filter, &show.presentations()[at]) {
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
    // Put at the end of a playlist that isn't in front any more: after the item dropped on.
    let count = state.services.list[playlist].items.len() - before;
    let start = match spot.after.filter(|after| !front && after + 1 < before) {
        Some(after) if count > 0 => {
            let places: Vec<usize> = (before..before + count).collect();
            state.services.move_block_to(playlist, &places, after + 1);
            after + 1
        }
        _ => start,
    };
    let list = &state.services.list[playlist];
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
    /// The whole of an import from Find songs on this computer, with its libraries; or of one by hand,
    /// taken back from its notice. Undone only as far as nobody touched it since
    /// (`App::take_back_import`).
    Whole(Whole),
}

impl Added {
    /// What can come off the playlist or out of the library again but for these songs, which stay where
    /// they are: they are on the screens, or stay in the library. `None` for nothing.
    pub(crate) fn but_for(&self, up: &[String]) -> Option<Added> {
        match self {
            Added::Playlist(items) => {
                let stays = |item: &Item| matches!(item, Item::Song { key, .. } if up.contains(key));
                let mut items = items.clone();
                items.items.retain(|(_, item)| !stays(item));
                (!items.items.is_empty()).then_some(Added::Playlist(items))
            }
            Added::Library { id, songs } => {
                let songs: Vec<String> = songs.iter().filter(|key| !up.contains(key)).cloned().collect();
                (!songs.is_empty()).then_some(Added::Library { id: *id, songs })
            }
            Added::AllSongs(_) | Added::Whole(_) => None,
        }
    }

    /// Whether it put the song with this key into a playlist or a library.
    pub(crate) fn put(&self, song: &str) -> bool {
        match self {
            Added::Playlist(items) => {
                items.items.iter().any(|(_, item)| matches!(item, Item::Song { key, .. } if key == song))
            }
            Added::Library { songs, .. } => songs.iter().any(|key| key == song),
            Added::AllSongs(_) | Added::Whole(_) => false,
        }
    }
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
                self.redo_all_songs_import(&songs, redo, None)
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
    /// back those that went. A file changed outside the app meanwhile stays, and so does one that
    /// can't be deleted: its song comes back ([`App::import_songs_stay`]). `whole`: the import, where
    /// it is one with a report.
    pub(crate) fn redo_all_songs_import(&mut self, songs: &[usize], redo: bool, whole: Option<&Whole>) -> bool {
        // Undone, its songs come off the screens first, as songs deleted do.
        if !redo {
            self.take_off_screens(songs);
        }
        let Some(running) = self.running.as_mut() else { return false };
        let state = &mut running.home_state;
        // What Undo took away: a Redo writes only these again. A song Undo was refused for kept
        // its file, which a write expecting none would find changed and hold the song for.
        let all: HashSet<usize> = songs.iter().copied().collect();
        let taken: HashSet<usize> = state.removed_songs.iter().copied().filter(|at| all.contains(at)).collect();
        let (mut opens, mut files) = (None, Vec::new());
        if redo {
            state.removed_songs.retain(|at| !all.contains(at));
        } else {
            let taking =
                |_: &sp_engine::Show, state: &mut crate::home::HomeState| state.removed_songs.extend_from_slice(songs);
            opens = self.show.beside_songs(|show| state.take_songs_away(show, songs, taking));
        }
        let prints: HashMap<usize, String> =
            whole.iter().flat_map(|whole| &whole.songs).map(|song| (song.at, song.print.clone())).collect();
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
                save.import = true;
                let seq = self.writer.write(save);
                self.stamps.writing(&file, seq);
            } else {
                files.push(TakenFile { at, file, song, print: prints.get(&at).cloned().unwrap_or_default() });
            }
        }
        if !redo {
            self.unsaved.retain(|at| !all.contains(at));
        }
        if !files.is_empty() {
            let (stays, waker, whole) = (self.free_songbooks.stays(), self.waker.clone(), whole.cloned().map(Box::new));
            let paths = files.iter().map(|taken| taken.file.clone()).collect();
            self.stamps.delete(&self.writer, paths, move |_| {
                let songs = delete_files(files);
                if !songs.is_empty() {
                    let _ = stays.send(Stay::Import { songs, whole });
                    if let Some(waker) = waker {
                        let _ = waker.send_event(crate::AppEvent::SongbookDone);
                    }
                }
                Ok(())
            });
        }
        if let Some(opens) = opens {
            self.apply(vec![opens]);
        }
        true
    }

    /// Songs of an import taken back whose files stayed after all, each with why it couldn't be
    /// deleted (`None`: it had changed outside the app), come back into the list and into their
    /// libraries, and the import's report says so. A notice names the one, or counts them; the log
    /// only counts.
    pub(crate) fn import_songs_stay(&mut self, mut songs: Vec<(usize, Option<String>)>, whole: Option<Box<Whole>>) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        // One a Redo has put back meanwhile is there already.
        let gone: HashSet<usize> = state.removed_songs.iter().copied().collect();
        songs.retain(|(at, _)| gone.contains(at));
        if songs.is_empty() {
            return;
        }
        let places: Vec<usize> = songs.iter().map(|(at, _)| *at).collect();
        songs_back(state, &places, whole.as_deref());
        let stayed: Vec<Stayed> = songs
            .iter()
            .filter_map(|(at, why)| {
                let song = self.show.presentations().get(*at)?;
                let why = why.clone().map_or(Stays::Changed, Stays::File);
                Some(Stayed { id: song.id, title: song.title.clone(), why })
            })
            .collect();
        let logged = format!("{} songs of an import taken back stay: files changed or not deletable", songs.len());
        if let Some(said) = stay_words(&stayed) {
            state.notices.trouble_logged_as(said, &logged);
        }
        running.home_window.request_redraw();
        if let Some(whole) = whole {
            self.note_in_report(whole.report, move |report| report.stayed_after_all(&stayed));
        }
        // One changed is read again; the app has the others as they are.
        for (at, _) in songs.into_iter().filter(|(_, why)| why.is_none()) {
            self.read_song_that_stays(at);
        }
    }
}

/// Puts songs just taken out back into the list, and, those of an import with a report, into the
/// libraries it had put them in.
fn songs_back(state: &mut HomeState, songs: &[usize], whole: Option<&Whole>) {
    let back: HashSet<usize> = songs.iter().copied().collect();
    state.removed_songs.retain(|at| !back.contains(at));
    if let Some(whole) = whole {
        whole.only(songs, state).put_in_libraries(state);
    }
}

/// A song of an import being taken back, whose file goes.
struct TakenFile {
    at: usize,
    file: PathBuf,
    song: Arc<Presentation>,
    /// The print the import wrote its file with (`import_report::print_of`), where the file was found
    /// to have it still; else empty.
    print: String,
}

/// Deletes the files of songs taken back, each only while it holds the song as the app has it, or is
/// byte for byte what the import wrote. Gives those that stay, each with why it couldn't be deleted
/// (`None`: it has changed). A file already gone is no trouble.
fn delete_files(files: Vec<TakenFile>) -> Vec<(usize, Option<String>)> {
    let deleted = |taken: &TakenFile| -> std::io::Result<bool> {
        let bytes = std::fs::read(&taken.file)?;
        let as_it_was = bytes == sp_model::to_library_json(&taken.song).as_bytes()
            || (!taken.print.is_empty() && crate::import_report::print_of(&bytes) == taken.print);
        if as_it_was {
            std::fs::remove_file(&taken.file)?;
        }
        Ok(as_it_was)
    };
    files
        .into_iter()
        .filter_map(|taken| match deleted(&taken) {
            Ok(true) => None,
            Ok(false) => Some((taken.at, None)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => Some((taken.at, Some(error.to_string()))),
        })
        .collect()
}

/// What the notice says of songs that stay after all: the one by its title and why, several by how
/// many. `None` for none.
fn stay_words(stayed: &[Stayed]) -> Option<String> {
    match stayed {
        [] => None,
        [one] => Some(crate::import_report::stays_words(one)),
        many => Some(crate::i18n::tn(
            "notices.undo.import_stay",
            many.len() as u64,
            "{n} song of the import stays in your library: its file was changed, or couldn\u{2019}t be deleted.",
            "{n} songs of the import stay in your library: their files were changed, or couldn\u{2019}t be deleted.",
            &[],
        )),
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

    /// Undo of an import deletes only what is as the import wrote it, and gives back every song whose
    /// file stays, whether it changed or couldn't be deleted.
    #[test]
    fn a_file_that_changed_or_cant_be_deleted_gives_its_song_back() {
        let dir = crate::test_folder::folder().join(format!("sp-import-undo-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = Arc::new(sp_model::parse_song_text("Harbour", "[Verse 1]\nOne\n"));
        let older = b"as an older version of the app wrote it";
        let print = crate::import_report::print_of(older);
        let taken = |at: usize, print: &str| TakenFile {
            at,
            file: dir.join(format!("{at}.spsong")),
            song: song.clone(),
            print: print.to_owned(),
        };
        let files = vec![taken(0, ""), taken(1, ""), taken(2, ""), taken(3, ""), taken(4, &print), taken(5, &print)];
        std::fs::write(&files[0].file, sp_model::to_library_json(&song)).unwrap();
        std::fs::write(&files[1].file, b"changed").unwrap();
        // The third's file is gone already; a folder stands in the fourth's place, which can't be read
        // or deleted as a file.
        std::fs::create_dir(&files[3].file).unwrap();
        std::fs::write(&files[4].file, older).unwrap();
        std::fs::write(&files[5].file, b"changed").unwrap();
        let paths: Vec<PathBuf> = files.iter().map(|taken| taken.file.clone()).collect();
        let stay = delete_files(files);
        assert_eq!(stay.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [1, 3, 5]);
        assert!(stay[0].1.is_none() && stay[1].1.is_some() && stay[2].1.is_none(), "{stay:?}");
        let there: Vec<bool> = paths.iter().map(|file| file.exists()).collect();
        assert_eq!(there, [false, true, false, true, false, true]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The song is in the list and in the library the import made, which had gone with it.
    #[test]
    fn a_song_that_stays_after_all_is_in_its_library_again() {
        let library = Uuid::new_v4();
        let keys = ["one", "two"].map(str::to_owned).to_vec();
        let mut state = HomeState { song_keys: keys.clone(), removed_songs: vec![0, 1], ..HomeState::default() };
        let songs = ["Harbour", "Lantern"].map(|title| Arc::new(sp_model::parse_song_text(title, "One\n")));
        let whole = Whole {
            report: Uuid::new_v4(),
            songs: (0..2)
                .map(|at| crate::import_report::WholeSong { at, was: songs[at].clone(), print: String::new() })
                .collect(),
            libraries: vec![crate::import_report::IntoLibrary {
                id: library,
                name: "Youth".to_owned(),
                made: true,
                songs: keys,
                gone: Vec::new(),
            }],
            lists: Vec::new(),
            replaced: Vec::new(),
            by_hand: None,
            all: None,
        };
        state.libraries.clear();
        songs_back(&mut state, &[1], Some(&whole));
        assert_eq!(state.removed_songs, [0]);
        assert_eq!(state.libraries.len(), 1);
        assert_eq!((state.libraries[0].id, state.libraries[0].songs.as_slice()), (library, &["two".to_owned()][..]));
    }

    /// What an import by hand put into a playlist or a library comes off again but for what is on the
    /// screens, and is put back in the same places.
    #[test]
    fn what_is_on_the_screens_keeps_its_place_as_an_import_is_taken_back() {
        let mut state = HomeState::default();
        state.services.list[0].name = "Sunday".to_owned();
        for title in ["Before", "one", "two", "three"] {
            state.services.list[0].items.push(Item::song(title, title));
        }
        let items: Vec<(usize, Item)> =
            state.services.list[0].items.iter().cloned().enumerate().filter(|(at, _)| *at > 0).collect();
        let added = Added::Playlist(crate::removed::RemovedItems {
            playlist: 0,
            name: "Sunday".to_owned(),
            items,
            live_item: None,
            chosen: None,
        });
        let up = ["two".to_owned()];
        let Some(Added::Playlist(off)) = added.but_for(&up) else { panic!("two of them come off") };
        assert!(crate::removed::redo_items(&mut state, &off, false));
        assert_eq!(titles(&state), ["Before", "two"]);
        assert!(crate::removed::redo_items(&mut state, &off, true));
        assert_eq!(titles(&state), ["Before", "one", "two", "three"]);
        assert!(added.put("two") && !added.put("Before"));
        let id = Uuid::new_v4();
        let library = |songs: &[&str]| Added::Library { id, songs: songs.iter().map(|&key| key.to_owned()).collect() };
        assert_eq!(library(&["one", "two"]).but_for(&up), Some(library(&["one"])));
        assert_eq!(library(&["two"]).but_for(&up), None);
        assert_eq!(Added::AllSongs(vec![1]).but_for(&[]), None, "the library's own songs are judged one by one");
    }

    /// The notice names one song and counts several; the title is never in what the log gets.
    #[test]
    fn a_song_that_stays_is_named_and_several_are_counted() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let stayed = |title: &str, why| Stayed { id: Uuid::new_v4(), title: title.to_owned(), why };
            let one = stayed("Harbour", Stays::File("in use".to_owned()));
            assert_eq!(stay_words(&[]), None);
            let said = stay_words(std::slice::from_ref(&one)).unwrap();
            assert_eq!(said, "Harbour stays in your library: its file can\u{2019}t be deleted (in use).");
            let said = stay_words(&[one, stayed("Lantern", Stays::Changed)]).unwrap();
            assert!(said.starts_with("2 songs") && !said.contains("Harbour"), "{said}");
        });
    }

    #[test]
    fn the_import_window_lets_videos_be_chosen() {
        let endings = import_endings();
        for video in media::VIDEOS {
            assert!(endings.contains(&video), "{video} can't be chosen: {endings:?}");
        }
        for other in ["pptx", "key", "pdf", "png", "txt", "pro", "xml", "qsp", "sqlite"] {
            assert!(endings.contains(&other), "{other} can't be chosen: {endings:?}");
        }
    }

    #[test]
    fn a_batch_ready_is_applied_whatever_an_earlier_one_waits_for() {
        let batch = |entries: Vec<Entry>| Batch {
            destination: Destination::AllSongs,
            stood: None,
            how: How::default(),
            entries,
        };
        let songs = |name: &str| Entry::Songs(vec![PathBuf::from(name)]);
        let waiting = |key: &str| Entry::Pending { key: PathBuf::from(key), name: String::new() };
        let names = |batches: &[Batch]| -> Vec<String> {
            batches
                .iter()
                .map(|batch| match &batch.entries[..] {
                    [Entry::Songs(paths), ..] => paths[0].display().to_string(),
                    [Entry::Pending { key, .. }, ..] => format!("waiting {}", key.display()),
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
        *batches[1].pending(Path::new("bundle")).unwrap() = Entry::Songs(vec![PathBuf::from("read")]);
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
        // A file of no known kind is never taken for a song.
        assert_eq!(Route::of(path("Genesis.bk"), Kind::Other), Route::Other);
    }

    /// Files chosen together from New Presentation, of every kind: each presentation file and PDF is
    /// a presentation of its own, the pictures are one together, in the order their names number
    /// them, and a file that can be either comes in as the card pressed says.
    #[test]
    fn files_chosen_together_become_what_the_card_pressed_says() {
        use crate::deck::{ImportAs, Source};
        let sources = |how: &How, names: &[&str]| -> Vec<Source> {
            let files: Vec<_> = names
                .iter()
                .map(|name| PathBuf::from("/x/Harvest").join(name))
                .map(|path| (Route::of(&path, file_drop::kind_of(&path)), path))
                .collect();
            let of_pictures = |(route, path): &(Route, PathBuf)| (*route == Route::Picture).then(|| path.clone());
            let mut pictures = files.iter().filter_map(of_pictures).collect();
            files.iter().filter_map(|(route, path)| how.source(route, path, &mut pictures)).collect()
        };
        let presentation =
            |name: &str, mode| Source::Presentation { path: PathBuf::from("/x/Harvest").join(name), mode };
        let as_pictures = How::new_files(&home::NewFiles { deck_as: Some(ImportAs::Pictures), ..Default::default() });
        let mixed = ["Slide10.png", "Sermon.pptx", "Slide2.heic", "Talk.key", "Notes.pdf"];
        let together = ["Slide2.heic", "Slide10.png"].map(|name| PathBuf::from("/x/Harvest").join(name)).to_vec();
        let made = sources(&as_pictures, &mixed);
        let expected = [
            Source::Pictures { title: "Harvest".to_owned(), files: together },
            presentation("Sermon.pptx", ImportAs::Pictures),
            presentation("Talk.key", ImportAs::Pictures),
            Source::File(PathBuf::from("/x/Harvest/Notes.pdf")),
        ];
        assert_eq!(made, expected);
        // The card for slides to edit reads what can be read; anything else still comes in.
        let to_edit = How::new_files(&home::NewFiles::default());
        let expected = [presentation("Sermon.pptx", ImportAs::Slides), presentation("Talk.key", ImportAs::Pictures)];
        assert_eq!(sources(&to_edit, &["Sermon.pptx", "Talk.key"]), expected);
        // Import and drops make slides to edit too, and keep the order the files came in.
        let made = sources(&How::default(), &mixed);
        assert_eq!(made[1], presentation("Sermon.pptx", ImportAs::Slides));
        assert!(matches!(&made[0], Source::Pictures { files, .. } if files[0].ends_with("Slide10.png")));
    }

    #[test]
    fn an_openlyrics_file_is_a_song_by_what_it_holds_and_other_xml_is_looked_into() {
        let dir = crate::test_folder::folder().join(format!("sp-import-xml-{}", std::process::id()));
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
