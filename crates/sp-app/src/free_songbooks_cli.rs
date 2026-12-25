//! The app's side of the free songbooks shared by churches (the list, the download and the
//! windows are `free_songbooks`): `sp songbooks` and `sp songbook install|remove`, the Free
//! Songbooks window's and the setup's asks, and bringing a songbook's songs into the library.
//!
//! A download, its check and reading the file run on a thread of their own; the songs then come
//! into the library as every import's do (`coming_in`), and begin to only while nothing is on
//! screen (the songs wait until then, and the window says so). Nothing about the window changes
//! when they come: no song is chosen, nothing open is closed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use sp_model::Presentation;

use crate::catalog::Progress;
use crate::coming_in::ComingIn;
use crate::control::Reply;
use crate::free_songbooks::{self, Ask, Offered};
use crate::home::HomeState;
use crate::i18n::{t, tf, tn};
use crate::outside::{self, Stamp};
use crate::put_away::{Went, put_away};
use crate::put_song::{Change, Kind};
use crate::removed::Gone;
use crate::writer::Guard;

/// How often songs waiting for the screens to clear are looked at again.
const HOLD_RETRY: Duration = Duration::from_secs(2);

/// What a songbook's thread finished: the songs read and marked, or why not.
struct Done {
    book: &'static Offered,
    job: Option<u64>,
    result: Result<Vec<Presentation>, String>,
}

/// A songbook's songs looked through on a thread of their own, for Remove to take out.
struct Looked {
    book: &'static Offered,
    job: Option<u64>,
    songs: Vec<LookedSong>,
    /// How long that took.
    took: Duration,
}

/// A song looked through for Remove: how it was then, and what was found.
struct LookedSong {
    /// Its place among the app's songs.
    at: usize,
    was: Arc<Presentation>,
    /// Its file, if it has one, with its stamp as the app had last seen it.
    file: Option<(PathBuf, Option<Stamp>)>,
    /// A playlist or another library named it: it stays, unless that changes.
    used: bool,
    /// Nobody had changed it in the app.
    untouched: bool,
    /// Its file's stamp as found.
    found: Option<Stamp>,
    /// The song as the church's own, made ready where it looked like staying.
    own: Option<Arc<Presentation>>,
}

impl LookedSong {
    /// Looks the song through: reads the disk, and takes a while for thousands.
    fn look(&mut self) {
        self.untouched = free_songbooks::untouched(&self.was);
        let then = self.file.as_ref().and_then(|(_, then)| *then);
        self.found = self.file.as_ref().and_then(|(file, _)| outside::stamp(file));
        if self.used || !self.untouched || !outside::same(self.found, then) {
            self.own = Some(own_song(&self.was));
        }
    }
}

/// A songbook's song as the church's own: the same song, no longer marked as the songbook's.
fn own_song(song: &Presentation) -> Arc<Presentation> {
    let mut own = song.clone();
    own.catalog = None;
    Arc::new(own)
}

/// A songbook on its way here.
struct Download {
    book: &'static Offered,
    progress: Arc<Progress>,
    /// The `sp` job that waits for it.
    job: Option<u64>,
}

/// The free songbooks' downloads and removals in the app.
pub struct Installs {
    tx: Sender<Done>,
    rx: Receiver<Done>,
    /// Downloads under way.
    busy: Vec<Download>,
    /// Songbooks downloaded and read, whose songs wait for nothing to be on screen.
    held: Vec<Done>,
    /// Those whose songs are coming in now.
    coming: Vec<&'static str>,
    looked_tx: Sender<Looked>,
    looked_rx: Receiver<Looked>,
    /// Songbooks being removed, their songs still being looked through.
    pub(crate) removing: Vec<&'static str>,
    /// Files of songs taken out that weren't moved to the Trash: they had changed meanwhile.
    stayed_tx: Sender<Stay>,
    stayed_rx: Receiver<Stay>,
}

impl Default for Installs {
    fn default() -> Installs {
        let (tx, rx) = channel();
        let (looked_tx, looked_rx) = channel();
        let (stayed_tx, stayed_rx) = channel();
        Installs {
            tx,
            rx,
            busy: Vec::new(),
            held: Vec::new(),
            coming: Vec::new(),
            looked_tx,
            looked_rx,
            removing: Vec::new(),
            stayed_tx,
            stayed_rx,
        }
    }
}

/// Songs just taken out of the library whose files stayed.
pub(crate) enum Stay {
    /// A songbook's, by their files, which had changed meanwhile.
    Files(Vec<PathBuf>),
    /// An import's, by their places: each file had changed (`None`) or couldn't be deleted (why).
    /// `whole`: the import, where it was one with a report.
    Import { songs: Vec<(usize, Option<String>)>, whole: Option<Box<crate::import_report::Whole>> },
    /// A songbook's again, by their files, which couldn't be moved.
    Unmoved(Vec<PathBuf>),
    /// None: a songbook's songs (its name, and how many) are out, kept in the library
    /// (`put_away.rs`), as the Trash wouldn't take them.
    SongbookAside { name: &'static str, songs: usize },
    /// Those deleted one by one, whose files the Trash wouldn't take.
    Deleted(Vec<crate::deleted_songs::Untrashed>),
}

impl std::fmt::Debug for Installs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Installs(busy {}, held {}, removing {})", self.busy.len(), self.held.len(), self.removing.len())
    }
}

impl Installs {
    /// Where the thread that takes files away says which stayed, for their songs to come back.
    pub(crate) fn stays(&self) -> Sender<Stay> {
        self.stayed_tx.clone()
    }

    /// Downloading, downloaded and waiting for the screens, or coming in.
    fn under_way(&self, id: &str) -> bool {
        self.busy.iter().any(|busy| busy.book.id == id)
            || self.held.iter().any(|done| done.book.id == id)
            || self.coming.contains(&id)
    }
}

fn now() -> i64 {
    crate::when::unix_now()
}

/// What `sp` and the window say of a songbook installed already.
fn already_installed(book: &Offered, songs: usize) -> String {
    tf(
        "freesongbooks.already",
        "{name} is installed already ({songs}). To install it again, remove it first: Remove in the Free Songbooks window, or sp songbook remove {id} --yes.",
        &[("name", book.name), ("songs", &free_songbooks::songs_words(songs)), ("id", book.id)],
    )
}

/// A songbook's songs, by what Remove does with each.
#[derive(Debug, Default)]
struct Going {
    /// Taken out of the library.
    taken: Vec<usize>,
    /// The files of those that go to the Trash, each if it is still as the app has it.
    moving: Vec<(PathBuf, Guard)>,
    /// Staying, as the church's own.
    kept: Vec<usize>,
}

impl crate::App {
    /// The songs in the library that came from a free songbook: their places and songs, leaving
    /// out songs deleted and the app's own presentations.
    fn songbook_songs(&self) -> Vec<(usize, &Arc<Presentation>)> {
        let removed: HashSet<usize> =
            self.running.iter().flat_map(|r| r.home_state.removed_songs.iter().copied()).collect();
        self.show
            .presentations()
            .iter()
            .enumerate()
            .filter(|(at, song)| {
                !self.app_made(*at) && !removed.contains(at) && free_songbooks::songbook_of(song).is_some()
            })
            .collect()
    }

    /// The songbooks installed, with the songs in each one's library (or, with its library gone,
    /// the songs from it still in the library).
    pub(crate) fn songbooks_installed(&self) -> BTreeMap<&'static str, usize> {
        let mut marked: BTreeMap<&'static str, usize> = BTreeMap::new();
        for (_, song) in self.songbook_songs() {
            if let Some(book) = free_songbooks::songbook_of(song) {
                *marked.entry(book.id).or_default() += 1;
            }
        }
        let libraries = self.running.as_ref().map(|r| r.home_state.libraries.as_slice()).unwrap_or_default();
        for (id, songs) in &mut marked {
            let name = free_songbooks::by_id(id).map_or("", |book| book.name);
            if let Some(library) = libraries.iter().find(|library| library.name == name) {
                *songs = (*songs).max(library.songs.len());
            }
        }
        marked
    }

    /// Whether a quit (or a crash) cut this songbook short as its songs came in: a part of them is in
    /// the library, and Install brings the rest.
    fn songbook_part_in(&self, id: &str) -> bool {
        self.running.as_ref().is_some_and(|r| r.home_state.songbooks_part_in.iter().any(|have| have == id))
    }

    /// Notes that a songbook's songs are coming in, or that they are all in (or gone).
    fn note_songbook_part_in(&mut self, id: &str, part: bool) {
        self.with_state(|state| {
            state.songbooks_part_in.retain(|have| have != id);
            state.songbooks_part_in.extend(part.then(|| id.to_owned()));
        });
    }

    /// The app quits: a songbook still being downloaded, or whose songs wait for the screens, doesn't
    /// come in. Gives what the next start says of it.
    pub(crate) fn stop_songbooks(&mut self) -> Vec<String> {
        let installs = &mut self.free_songbooks;
        let held = std::mem::take(&mut installs.held).into_iter().map(|done| (done.book, done.job));
        let coming: Vec<_> =
            std::mem::take(&mut installs.busy).into_iter().map(|busy| (busy.book, busy.job)).chain(held).collect();
        for (book, job) in &coming {
            let said = format!("{} wasn\u{2019}t installed: SoftPresenter is quitting.", book.name);
            self.finish_job(*job, Err(said));
        }
        coming.into_iter().map(|(book, _)| book.name.to_owned()).collect()
    }

    /// Starts downloading a songbook on a thread of its own: fetched, checked against the size
    /// and checksum this version expects, and read into songs there. Its songs come into the
    /// library when it is done (see [`App::tick_free_songbooks`]). Refused for one installed
    /// already, or on its way. One a quit cut short goes on: the songs here aren't added twice.
    pub(crate) fn install_free_songbook(&mut self, book: &'static Offered, job: Option<u64>) -> Result<(), String> {
        if let Some(songs) = self.songbooks_installed().get(book.id).filter(|_| !self.songbook_part_in(book.id)) {
            return Err(already_installed(book, *songs));
        }
        if self.free_songbooks.under_way(book.id) {
            return Err(tf("freesongbooks.busy", "{name} is being downloaded already.", &[("name", book.name)]));
        }
        let folder = crate::bible_store::data_dir()
            .ok_or_else(|| t("notices.no_library_folder", "Could not find the library folder.").to_owned())?;
        let progress = Progress::new();
        let (tx, waker, watched, base) =
            (self.free_songbooks.tx.clone(), self.waker.clone(), progress.clone(), free_songbooks::base());
        let spawned = std::thread::Builder::new().name("songbook download".to_owned()).spawn(move || {
            // Testing aid: SOFTPRESENTER_SONGBOOK_FILE=<file> takes every free songbook from that
            // file, instead of downloading it and checking what came.
            let bytes = match crate::testing_aids::var_os("SOFTPRESENTER_SONGBOOK_FILE") {
                Some(file) => std::fs::read(file).map_err(|e| e.to_string()),
                None => free_songbooks::download(&base, book, Some(&watched)),
            };
            let result = bytes.and_then(|bytes| free_songbooks::read(book, &bytes, &folder, now()));
            let _ = tx.send(Done { book, job, result });
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::SongbookDone);
            }
        });
        if spawned.is_err() {
            return Err(t("freesongbooks.not_started", "Could not start the download.").to_owned());
        }
        self.free_songbooks.busy.push(Download { book, progress, job });
        crate::applog::event("songbooks", &format!("downloading {} ({})", book.id, book.name));
        Ok(())
    }

    /// The songs the writer didn't delete after all are in the list again, and in their libraries;
    /// whether there were any. A quit asks too, once the writer is done: the libraries are saved
    /// again then.
    pub(crate) fn take_in_stays(&mut self) -> bool {
        let mut any = false;
        while let Ok(stay) = self.free_songbooks.stayed_rx.try_recv() {
            any = true;
            match stay {
                Stay::Files(files) => files.iter().for_each(|file| self.bring_back_song(file)),
                Stay::Import { songs, whole } => self.import_songs_stay(songs, whole),
                Stay::Unmoved(files) => self.songbook_songs_stay(&files),
                Stay::SongbookAside { name, songs } => {
                    let said = tf(
                        "freesongbooks.aside",
                        "The songs of {name} couldn\u{2019}t go to the Trash, so their files are in the library\u{2019}s \u{201c}Removed\u{201d} folder.",
                        &[("name", name)],
                    );
                    let logged = format!("{songs} songs of a songbook are kept in the library, not in the Trash");
                    self.say_kept(Some(said), &logged);
                }
                Stay::Deleted(left) => self.deleted_songs_left(left),
            }
        }
        if any && let Some(running) = self.running.as_ref() {
            running.home_window.request_redraw();
        }
        any
    }

    /// Takes in the downloads that have ended: a failure is said at once; a songbook read waits
    /// until nothing is on screen, and its songs then come into the library. Called from the idle
    /// loop and when a download's thread wakes the app; returns when it next wants to be called.
    pub(crate) fn tick_free_songbooks(&mut self) -> Option<Instant> {
        // The libraries and playlists are saved as a quit begins, and not again: a songbook's songs
        // neither go nor come after that, or the next start would list songs that are gone, or have
        // them in no library. One being removed stays, to be removed another time.
        let quitting = self.quitting.is_some();
        while let Ok(looked) = self.free_songbooks.looked_rx.try_recv() {
            if quitting {
                self.free_songbooks.removing.retain(|id| *id != looked.book.id);
                crate::applog::event("songbooks", &format!("{} stays: SoftPresenter is quitting", looked.book.id));
                let said = format!("{} wasn\u{2019}t removed: SoftPresenter is quitting.", looked.book.name);
                self.finish_job(looked.job, Err(said));
                continue;
            }
            self.take_out_songbook(looked);
        }
        self.take_in_stays();
        while let Ok(done) = self.free_songbooks.rx.try_recv() {
            // (One that comes after the quit began has been told of: `stop_songbooks`.)
            if quitting {
                continue;
            }
            self.free_songbooks.busy.retain(|busy| busy.book.id != done.book.id);
            match &done.result {
                Ok(_) => self.free_songbooks.held.push(done),
                Err(problem) => {
                    let said = tf(
                        "freesongbooks.failed",
                        "{name} wasn\u{2019}t installed: {problem}",
                        &[("name", done.book.name), ("problem", problem)],
                    );
                    crate::applog::problem("songbooks", &said);
                    self.finish_job(done.job, Err(said.clone()));
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.free_songbooks.problem = Some(said.clone());
                        running.home_state.notices.trouble(said);
                        running.home_window.request_redraw();
                    }
                }
            }
        }
        if self.free_songbooks.held.is_empty() {
            return None;
        }
        if self.show.anything_live() || self.running.is_none() {
            return Some(Instant::now() + HOLD_RETRY);
        }
        for done in std::mem::take(&mut self.free_songbooks.held) {
            self.take_in_songbook(done);
        }
        None
    }

    /// Brings a songbook's songs into the library as File › Import brings a songbook's
    /// (`coming_in`): each into the Songs folder and into a library named after the songbook
    /// (made if there isn't one); one the library has already, word for word under the same
    /// title, isn't added again, and goes into that library too. The window is left as it is.
    fn take_in_songbook(&mut self, done: Done) {
        let Done { book, job, result } = done;
        let Ok(songs) = result else { return };
        let started = Instant::now();
        let path = PathBuf::from(format!("{}.sps", book.id));
        // Its songs here already (a quit cut it short), by their places in the songbook: one corrected
        // since is still that song.
        let marked = self.songbook_songs();
        // (The first, should two say they are the same one: a copy comes after its original.)
        let marked = marked.iter().rev().filter_map(|(at, song)| Some((song.catalog.as_ref()?.key.as_str(), *at)));
        let here: HashMap<&str, usize> = marked.collect();
        let here: Vec<(Presentation, usize)> = songs
            .iter()
            .filter_map(|song| Some((song, *here.get(song.catalog.as_ref()?.key.as_str())?)))
            .map(|(song, at)| (crate::load::as_imported(song.clone(), &path), at))
            .collect();
        let read: Vec<crate::SongRead> = songs
            .into_iter()
            .map(|song| crate::SongRead::Song {
                song: Ok(song),
                path: path.clone(),
                library: Some(book.name.to_owned()),
            })
            .collect();
        let to = crate::SongsTo { quiet: true, ..crate::SongsTo::default() };
        self.free_songbooks.coming.push(book.id);
        self.note_songbook_part_in(book.id, true);
        let names = vec![book.name.to_owned()];
        let mut coming = ComingIn::new(self, names, to, self.as_asked(), move |app, _, mut imported| {
            app.free_songbooks.coming.retain(|id| *id != book.id);
            if let Some(cut_short) = imported.cut_short.take() {
                app.finish_job(job, Err(cut_short));
                return;
            }
            app.note_songbook_part_in(book.id, false);
            app.songbook_is_in(book, job, started, &imported);
        });
        coming.songs(read);
        here.iter().for_each(|(song, at)| coming.is_here(song, *at));
        self.come_in(coming);
    }

    /// Says that a songbook's songs are in the library.
    fn songbook_is_in(&mut self, book: &Offered, job: Option<u64>, started: Instant, imported: &crate::Imported) {
        let new = imported.titles.len();
        let landed = imported.landed.len();
        crate::applog::event(
            "songbooks",
            &format!(
                "installed {}: {new} songs new, {} in the library already, in {} ms",
                book.id,
                landed.saturating_sub(new),
                started.elapsed().as_millis()
            ),
        );
        let songs = free_songbooks::songs_words(landed);
        let said = if landed > new {
            tn(
                "freesongbooks.installed_some_here",
                (landed - new) as u64,
                "Installed {name}: {songs}, in the library {name}; {n} of them was in your library already.",
                "Installed {name}: {songs}, in the library {name}; {n} of them were in your library already.",
                &[("name", book.name), ("songs", &songs)],
            )
        } else {
            tf(
                "freesongbooks.installed",
                "Installed {name}: {songs}, in the library {name}.",
                &[("name", book.name), ("songs", &songs)],
            )
        };
        self.finish_job(job, Ok(said.clone()));
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.info(said);
            running.home_window.request_redraw();
        }
    }

    /// Takes a free songbook back out of the library: its songs nobody changed and nothing else
    /// uses go to the Trash (all together, in a folder named after the songbook), and its
    /// library goes once empty; the songs the church changed, and those a playlist or another
    /// library names, stay as the church's own (no longer marked as the songbook's), so it can be
    /// installed again. A song that goes comes off the screens first, as a deleted one does.
    ///
    /// A song counts as changed when it was changed in the app, when words typed for it wait in
    /// Edit Words, or when its file was changed outside the app (a question about that stays with
    /// it). A file changed there up to the moment it would go to the Trash stays too, and its song
    /// comes back into the list ([`App::bring_back_song`]).
    ///
    /// Telling which songs nobody changed takes a while for the thousands a songbook has, so it is
    /// done on a thread of its own, and the songs go, and come off the screens, when it is done
    /// ([`App::take_out_songbook`]): slides that go on by themselves and videos don't wait for it.
    /// How it went is `job`'s result, or, for the window, a notice.
    pub(crate) fn remove_free_songbook(&mut self, book: &'static Offered, job: Option<u64>) -> Result<(), String> {
        if self.free_songbooks.under_way(book.id) {
            return Err(tf(
                "freesongbooks.remove_busy",
                "{name} is being downloaded; wait for that to end.",
                &[("name", book.name)],
            ));
        }
        if self.free_songbooks.removing.contains(&book.id) {
            return Err(tf("freesongbooks.removing", "{name} is being removed already.", &[("name", book.name)]));
        }
        let Some(running) = self.running.as_ref() else {
            return Err("The window isn't open yet.".to_owned());
        };
        let used = songs_used(book, &running.home_state);
        let keys = &running.home_state.song_keys;
        let mut songs: Vec<LookedSong> = self
            .songbook_songs()
            .into_iter()
            .filter(|(_, song)| free_songbooks::songbook_of(song) == Some(book))
            .map(|(at, song)| LookedSong {
                at,
                was: song.clone(),
                file: self.song_file(at).map(|file| {
                    let then = self.stamps.last_seen(&file);
                    (file, then)
                }),
                used: keys.get(at).is_some_and(|key| used.contains(key)),
                untouched: false,
                found: None,
                own: None,
            })
            .collect();
        if songs.is_empty() {
            return Err(tf("freesongbooks.not_installed", "{name} isn\u{2019}t installed.", &[("name", book.name)]));
        }
        let count = songs.len();
        // Testing aid: SOFTPRESENTER_SONGBOOK_LOOK_UNTIL=<file> makes looking through them last
        // until that file is there (five minutes at most), to try what is done meanwhile.
        let until = crate::testing_aids::var("SOFTPRESENTER_SONGBOOK_LOOK_UNTIL").map(PathBuf::from);
        let look = move || {
            let started = Instant::now();
            songs.iter_mut().for_each(LookedSong::look);
            if let Some(until) = until {
                crate::applog::event("songbooks", &format!("looked through them; waiting for {}", until.display()));
                while !until.exists() && started.elapsed() < Duration::from_secs(300) {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            Looked { book, job, songs, took: started.elapsed() }
        };
        let (tx, waker) = (self.free_songbooks.looked_tx.clone(), self.waker.clone());
        let spawned = std::thread::Builder::new().name("songbook to remove".to_owned()).spawn(move || {
            let _ = tx.send(look());
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::SongbookDone);
            }
        });
        if spawned.is_err() {
            return Err(t("freesongbooks.remove_not_started", "Could not start removing the songbook.").to_owned());
        }
        self.free_songbooks.removing.push(book.id);
        crate::applog::event("songbooks", &format!("looking through {count} songs of {} to remove it", book.id));
        Ok(())
    }

    /// Takes out of the library the songs of a songbook being removed, once they have been looked
    /// through, and off the screens. What has changed since (a song edited, words typed for it, or
    /// put in a playlist, or on screen) counts as it is now.
    fn take_out_songbook(&mut self, looked: Looked) {
        let Looked { book, job, songs, took } = looked;
        self.free_songbooks.removing.retain(|id| *id != book.id);
        self.note_songbook_part_in(book.id, false);
        let started = Instant::now();
        let looked: HashMap<usize, LookedSong> = songs.into_iter().map(|song| (song.at, song)).collect();
        // Those whose file was changed outside the app, and those with a question about that, or
        // changes held for one.
        let mut outside: HashSet<usize> = HashSet::new();
        let mut songs: Vec<(usize, bool)> = Vec::new();
        for (at, song) in self.songbook_songs() {
            if free_songbooks::songbook_of(song) != Some(book) {
                continue;
            }
            // One that isn't the song looked at any more is looked at here: a few at most.
            let as_it_was = looked.get(&at).filter(|looked| Arc::ptr_eq(&looked.was, song));
            let (untouched, changed) = match as_it_was {
                Some(looked) => {
                    let file = looked.file.as_ref();
                    let changed = file.is_some_and(|(file, then)| self.stamps.found_changed(file, *then, looked.found));
                    (looked.untouched, changed)
                }
                None => {
                    let file = self.song_file(at);
                    let changed = file.is_some_and(|file| self.stamps.check(&file) == outside::Now::Changed);
                    (free_songbooks::untouched(song), changed)
                }
            };
            let changed = changed || self.asked_or_held(at);
            if changed {
                outside.insert(at);
            }
            songs.push((at, untouched && !changed));
        }
        let Some(running) = self.running.as_ref() else { return };
        let Going { taken, moving, kept } = self.songbook_songs_going(book, &running.home_state, &songs);
        // The songs' files go into a folder of their own (a move on the same disk), and that
        // folder to the Trash: on the library writer's thread, after any save of them still on
        // its way (a songbook just installed may not be written yet), so the window never waits
        // for the disk.
        let library = crate::bible_store::data_dir();
        let staging = library
            .as_ref()
            .map(|dir| dir.join(format!("{}{}", crate::sweep::REMOVING_SONGBOOK, sp_model::Uuid::new_v4())));
        let folder = staging.as_ref().map(|staging| {
            staging.join(tf("freesongbooks.trash_folder", "{name} (removed songbook)", &[("name", &trash_name(book))]))
        });
        self.take_off_screens(&taken);
        let going: HashSet<usize> = taken.iter().copied().collect();
        self.unsaved.retain(|have| !going.contains(have));
        // Nor does Undo put back an item of one of them, taken out of a playlist before.
        self.keep_removed();
        if let Some(running) = self.running.as_ref() {
            let songs = crate::removed::GoneSongs::new(&self.show, &running.home_state, &taken);
            // Their items stay in the playlists.
            let mut places = songs.places_in(&running.home_state.services);
            places.iter_mut().for_each(|list| list.at.clear());
            self.history.forget_gone(&songs, &places);
        }
        self.keep_as_own(&kept, looked, &outside);
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let taking = |_: &sp_engine::Show, state: &mut HomeState| {
            let keys: HashSet<String> = taken.iter().filter_map(|at| state.song_keys.get(*at).cloned()).collect();
            state.removed_songs.extend(taken.iter().copied());
            for library in &mut state.libraries {
                let before = library.songs.len();
                library.songs.retain(|key| !keys.contains(key));
                state.libraries_changed |= library.songs.len() != before;
            }
            // Its library goes once nothing is left in it.
            if let Some(at) =
                state.libraries.iter().position(|library| library.name == book.name && library.songs.is_empty())
            {
                let id = state.libraries.remove(at).id;
                if state.library_shown == Some(id) {
                    state.library_shown = None;
                }
                state.libraries_changed = true;
            }
        };
        let opens = self.show.beside_songs(|show| state.take_songs_away(show, &taken, taking));
        running.home_window.request_redraw();
        if let Some(opens) = opens {
            self.apply(vec![opens]);
        }
        if let (Some(library), Some(staging), Some(folder)) = (library, staging, folder) {
            let (id, name) = (book.id, book.name);
            let (tx, waker) = (self.free_songbooks.stayed_tx.clone(), self.waker.clone());
            let files = moving.iter().map(|(path, _)| path.clone()).collect();
            self.stamps.delete(&self.writer, files, move |left| {
                let tell = move |stay: Stay| {
                    let _ = tx.send(stay);
                    if let Some(waker) = &waker {
                        let _ = waker.send_event(crate::AppEvent::SongbookDone);
                    }
                };
                if let Err(e) = std::fs::create_dir_all(&folder) {
                    crate::applog::problem("songbooks", &format!("songs of {id} stay: no folder for them: {e}"));
                    let files = moving.into_iter().map(|(path, _)| path);
                    tell(Stay::Unmoved(files.filter(|path| !crate::put_away::is_gone(path)).collect()));
                    return Ok(());
                }
                // One changed outside the app since it was looked at stays, and its song comes back.
                let (moving, changed): (Vec<_>, Vec<_>) =
                    moving.into_iter().partition(|(path, guard)| !path.exists() || left.unchanged(path, guard));
                if !changed.is_empty() {
                    tell(Stay::Files(changed.into_iter().map(|(path, _)| path).collect()));
                }
                let going = moving.len();
                let stayed: Vec<PathBuf> = moving
                    .into_iter()
                    .map(|(path, _)| path)
                    .filter(|path| {
                        let Some(name) = path.file_name() else { return false };
                        !crate::put_away::is_gone(path) && std::fs::rename(path, folder.join(name)).is_err()
                    })
                    .collect();
                let moved = going - stayed.len();
                if !stayed.is_empty() {
                    crate::applog::problem(
                        "songbooks",
                        &format!("{} removed songs of {id} could not be moved: they stay", stayed.len()),
                    );
                    tell(Stay::Unmoved(stayed));
                }
                // The Trash can take a while: on a thread of its own, so what waits behind is
                // written meanwhile.
                let spawned = std::thread::Builder::new().name("songbook to the Trash".to_owned()).spawn(move || {
                    let mut trash = crate::trash::to_trash;
                    match put_away(&folder, crate::put_away::Kind::Songbook, None, &library, &mut trash) {
                        Ok(Went::ToTrash | Went::Gone) => {}
                        Ok(Went::Aside(why)) => {
                            let said = format!("songs of {id} are kept in the library, not in the Trash: {why}");
                            crate::applog::problem("songbooks", &said);
                            if moved > 0 {
                                tell(Stay::SongbookAside { name, songs: moved });
                            }
                        }
                        // Out of the Songs folder, they are no songs of the library: the tidy tries again.
                        Err(stays) => {
                            let said = format!("could not put away removed songs of {id}: {}", stays.why);
                            crate::applog::problem("songbooks", &said);
                            return;
                        }
                    }
                    let _ = std::fs::remove_dir(&staging);
                });
                if let Err(problem) = spawned {
                    crate::applog::problem(
                        "songbooks",
                        &format!("could not start moving songs to the Trash: {problem}"),
                    );
                }
                Ok(())
            });
        }
        crate::applog::event(
            "songbooks",
            &format!(
                "removed {}: {} songs gone, {} kept, in {} ms (looked through in {} ms on a thread of their own)",
                book.id,
                taken.len(),
                kept.len(),
                started.elapsed().as_millis(),
                took.as_millis()
            ),
        );
        let gone_words = free_songbooks::songs_words(taken.len());
        let said = if kept.is_empty() {
            tf(
                "freesongbooks.removed",
                "Removed {name}: {songs} taken out of your library.",
                &[("name", book.name), ("songs", &gone_words)],
            )
        } else {
            tf(
                "freesongbooks.removed_some_kept",
                "Removed {name}: {songs} taken out of your library; {kept} stay in it as yours (you changed them, or a playlist or another library uses them).",
                &[("name", book.name), ("songs", &gone_words), ("kept", &crate::i18n::count(kept.len() as u64))],
            )
        };
        // Asked for in the window, it is said there.
        if job.is_none()
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.notices.info(said.clone());
        }
        self.finish_job(job, Ok(said));
    }

    /// Which of `songs`, a songbook's (each with whether nobody has changed it), Remove takes out
    /// of the library, with the files that go to the Trash, and which stay as the church's own.
    fn songbook_songs_going(&self, book: &Offered, state: &HomeState, songs: &[(usize, bool)]) -> Going {
        let songs: Vec<free_songbooks::InLibrary> = songs
            .iter()
            .map(|(at, untouched)| free_songbooks::InLibrary {
                at: *at,
                key: state.song_keys.get(*at).cloned().unwrap_or_default(),
                untouched: *untouched,
            })
            .collect();
        let (gone, kept) = free_songbooks::removal(&songs, &songs_used(book, state), |at| state.update_waits(at));
        let own = crate::bible_store::data_dir().map(|dir| dir.join("Songs"));
        let mut going = Going { kept, ..Going::default() };
        for at in gone {
            match self.sources.get(at) {
                Some(Some(path)) if own.as_ref().is_some_and(|own| path.starts_with(own)) => {
                    going.moving.push((path.clone(), self.stamps.guard(path)));
                    going.taken.push(at);
                }
                // A song with a file of its own outside the Songs folder stays, as the church's own.
                Some(Some(path)) if path.exists() => going.kept.push(at),
                // No file of its own: nothing to move.
                _ => going.taken.push(at),
            }
        }
        going
    }

    /// Keeps songs of a songbook being removed (`kept`) as the church's own, no longer marked as
    /// the songbook's: not a step to undo. `looked` are the songs looked through, with those
    /// already made ready. Their files are written by the library's writer, which finds out on its
    /// own thread whether one was changed outside the app since: a songbook has thousands, and
    /// they may all stay. One known to have been (`outside`) isn't written: its file is read again
    /// when it is opened, or at Reload, as ever, and the settings note that it is the church's.
    fn keep_as_own(&mut self, kept: &[usize], mut looked: HashMap<usize, LookedSong>, outside: &HashSet<usize>) {
        let songs_folder = crate::bible_store::data_dir().map(|dir| dir.join("Songs"));
        let mut written: HashSet<usize> = HashSet::new();
        for &at in kept {
            let Some(song) = self.show.presentations().get(at) else { continue };
            let own = looked
                .remove(&at)
                .filter(|looked| Arc::ptr_eq(&looked.was, song))
                .and_then(|looked| looked.own)
                .unwrap_or_else(|| own_song(song));
            // Only its mark changes, so nothing on the screens or in the pictures of its slides does.
            self.put_own_song(&Change::new(at, own, Kind::Unseen));
            if outside.contains(&at) {
                self.note_own_song(at);
                continue;
            }
            match self.song_file(at) {
                Some(file) => {
                    let in_songs_folder = songs_folder.as_deref().is_some_and(|folder| file.parent() == Some(folder));
                    self.write_song(at, file, in_songs_folder, None, false);
                    written.insert(at);
                }
                // It is given a file as it is saved.
                None => {
                    if !self.unsaved.contains(&at) {
                        self.unsaved.push(at);
                    }
                    self.unsaved_since.get_or_insert_with(Instant::now);
                }
            }
        }
        self.unsaved.retain(|at| !written.contains(at));
    }

    /// Notes in the settings that a song is the church's own (it isn't marked as a songbook's),
    /// though its file, changed outside the app and not written over, may still say otherwise.
    pub(crate) fn note_own_song(&mut self, at: usize) {
        let Some(song) = self.show.presentations().get(at).filter(|song| song.catalog.is_none()) else { return };
        if let Some(running) = self.running.as_mut()
            && !running.home_state.own_songs.contains(&song.id)
        {
            running.home_state.own_songs.push(song.id);
        }
    }

    /// At start: takes a songbook's mark off the songs noted as the church's own (`noted`), their
    /// files' words and all else as read, and saves them so. One no longer marked needs no note.
    pub(crate) fn settle_own_songs(&mut self, noted: &mut Vec<sp_model::Uuid>) {
        if noted.is_empty() {
            return;
        }
        for at in 0..self.show.presentations().len() {
            let song = &self.show.presentations()[at];
            let Some(place) = noted.iter().position(|id| *id == song.id) else { continue };
            if free_songbooks::songbook_of(song).is_some() {
                let own = own_song(song);
                self.put_own_song(&Change::new(at, own, Kind::Unseen));
                self.unsaved.push(at);
                self.unsaved_since.get_or_insert_with(Instant::now);
            } else {
                noted.remove(place);
            }
        }
    }

    /// Brings a song just taken out with its songbook back into the list, as the church's own: its
    /// file, which stayed (it had changed outside the app meanwhile, or couldn't be moved), is read again.
    fn bring_back_song(&mut self, file: &Path) {
        let Some(running) = self.running.as_mut() else { return };
        let removed = &mut running.home_state.removed_songs;
        let source = |at: usize| self.sources.get(at).and_then(Option::as_deref);
        let Some(place) = removed.iter().position(|at| source(*at) == Some(file)) else { return };
        let at = removed.swap_remove(place);
        let Some(song) = self.show.presentations().get(at) else { return };
        if song.catalog.is_some() {
            let own = own_song(song);
            self.put_own_song(&Change::new(at, own, Kind::Unseen));
            self.note_own_song(at);
        }
        self.read_song_that_stays(at);
    }

    /// Songs just taken out with their songbook whose files couldn't be moved are in the list again, as the
    /// church's own, and that is said: left out of it, they would be back at the next start.
    fn songbook_songs_stay(&mut self, files: &[PathBuf]) {
        let title = |file: &PathBuf| {
            let at = self.sources.iter().position(|source| source.as_ref() == Some(file))?;
            self.show.presentations().get(at).map(|song| song.title.clone())
        };
        let titles: Vec<String> = files.iter().filter_map(title).collect();
        files.iter().for_each(|file| self.bring_back_song(file));
        self.say_songs_stay(&titles);
    }

    /// Reads a song back in the list again, its file having changed outside the app while the song
    /// was being taken out.
    pub(crate) fn read_song_that_stays(&mut self, at: usize) {
        match self.reload_song(at, false) {
            Ok(_) => crate::applog::event(
                "songbooks",
                "a song stays: its file changed outside SoftPresenter while it was being taken out, or can't be moved",
            ),
            Err(problem) => {
                self.wait_on(outside::Waiting::Song(at));
                if let Some(running) = self.running.as_mut() {
                    // Its title is for the person, not for the log.
                    let logged = "a song that stays, its file changed, couldn\u{2019}t be read again";
                    running.home_state.notices.trouble_logged_as(problem, logged);
                }
            }
        }
    }

    /// The file a song is saved in, if it has one.
    pub(crate) fn song_file(&self, at: usize) -> Option<PathBuf> {
        self.sources.get(at)?.as_deref().map(crate::load::song_file_for)
    }

    /// Whether a question about a song's file, changed outside the app, waits for an answer, or
    /// changes to the song are held for one.
    pub(crate) fn asked_or_held(&self, at: usize) -> bool {
        self.held_songs.contains(&at)
            || self
                .running
                .as_ref()
                .is_some_and(|running| running.home_state.notices.asks_about(outside::Waiting::Song(at)))
    }

    /// The songs of a songbook that are on a slide or the Announcements layer now, and would go if
    /// it were removed, as far as is known without looking at their files (asked at each drawing
    /// while the question is open).
    fn songbook_songs_up(&self, book: &Offered) -> Vec<usize> {
        let Some(running) = self.running.as_ref() else { return Vec::new() };
        let up = [
            self.show.live().map(|live| live.presentation),
            self.announcing.as_ref().and_then(|announcing| announcing.song()),
        ];
        // Only these are looked at: a songbook has thousands.
        let songs: Vec<(usize, bool)> = self
            .songbook_songs()
            .into_iter()
            .filter(|(at, song)| up.contains(&Some(*at)) && free_songbooks::songbook_of(song) == Some(book))
            .map(|(at, song)| (at, free_songbooks::untouched(song) && !self.asked_or_held(at)))
            .collect();
        if songs.is_empty() {
            return Vec::new();
        }
        self.songbook_songs_going(book, &running.home_state, &songs).taken
    }

    /// What the question asked before a songbook is removed says of the screens: that a song of
    /// it which goes is on them, and comes off. `None` when none is up, or the one up stays.
    pub(crate) fn songbook_off_the_screens(&self, book: &Offered) -> Option<String> {
        let state = &self.running.as_ref()?.home_state;
        crate::removed::some_off_the_screens(&self.show, state, &self.songbook_songs_up(book))
    }

    /// Carries out what the Free Songbooks window and the setup asked, and tells them how the
    /// songbooks stand. Called after each drawing of the window.
    pub(crate) fn handle_free_songbooks(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let asks = std::mem::take(&mut running.home_state.free_songbooks.asks);
        let showing = running.home_state.free_songbooks.open || running.home_state.setup.is_some();
        for ask in asks {
            let (said, failed) = match ask {
                Ask::Install(id) => {
                    let Some(book) = free_songbooks::by_id(id) else { continue };
                    match self.install_free_songbook(book, None) {
                        Ok(()) => (
                            tf(
                                "freesongbooks.downloading_notice",
                                "Downloading {name} in the background; its songs come into your library when it is done.",
                                &[("name", book.name)],
                            ),
                            false,
                        ),
                        Err(problem) => (problem, true),
                    }
                }
                Ask::Remove(id) => {
                    let Some(book) = free_songbooks::by_id(id) else { continue };
                    // Said once its songs are out (`take_out_songbook`).
                    match self.remove_free_songbook(book, None) {
                        Ok(()) => continue,
                        Err(problem) => (problem, true),
                    }
                }
            };
            if let Some(running) = self.running.as_mut() {
                let state = &mut running.home_state;
                if failed {
                    state.free_songbooks.problem = Some(said.clone());
                    state.notices.trouble(said);
                } else {
                    state.notices.info(said);
                }
            }
        }
        let installed = showing.then(|| {
            let mut installed = self.songbooks_installed();
            installed.retain(|id, _| !self.songbook_part_in(id));
            installed
        });
        let removing = self.running.as_ref().and_then(|running| running.home_state.free_songbooks.removing);
        let comes_off = removing.and_then(free_songbooks::by_id).and_then(|book| self.songbook_off_the_screens(book));
        let busy = self.free_songbooks.busy.iter().map(|busy| (busy.book.id, busy.progress.per_cent())).collect();
        let installs = &self.free_songbooks;
        let held = installs.held.iter().map(|done| done.book.id).chain(installs.coming.iter().copied()).collect();
        let Some(running) = self.running.as_mut() else { return };
        let view = &mut running.home_state.free_songbooks;
        if view.comes_off != comes_off {
            view.comes_off = comes_off;
            running.home_window.request_redraw();
        }
        let known = &mut view.known;
        known.busy = busy;
        known.held = held;
        if let Some(installed) = installed {
            known.installed = installed;
        }
    }

    /// `songbooks`: the free songbooks shared by churches, each with whether it is installed.
    pub(crate) fn ctl_songbooks(&self) -> Result<Reply, String> {
        let installed = self.songbooks_installed();
        let mut text = String::from("Free songbooks shared by churches:");
        let mut rows = Vec::new();
        for book in free_songbooks::OFFERED {
            let busy = self.free_songbooks.busy.iter().find(|busy| busy.book.id == book.id);
            let held = self.free_songbooks.held.iter().any(|done| done.book.id == book.id);
            let coming = self.free_songbooks.coming.contains(&book.id);
            let part = self.songbook_part_in(book.id);
            let state = if let Some(busy) = busy {
                busy.progress.per_cent().map_or_else(|| "downloading".to_owned(), |per| format!("downloading {per}%"))
            } else if held {
                "downloaded; its songs come in once nothing is on screen".to_owned()
            } else if coming {
                "downloaded; its songs are coming in".to_owned()
            } else if let Some(songs) = installed.get(book.id).filter(|_| part) {
                format!("only {songs} of its songs came in; install it again for the rest")
            } else if let Some(songs) = installed.get(book.id) {
                format!("installed ({songs} songs in its library)")
            } else {
                "not installed".to_owned()
            };
            text.push_str(&format!(
                "\n  {:<17} {:<10} {}  {} songs, {}  {state}",
                book.id,
                free_songbooks::language_english(book.language),
                book.name,
                book.songs,
                size_said(book.bytes)
            ));
            rows.push(serde_json::json!({
                "id": book.id, "name": book.name, "language": book.language, "songs": book.songs,
                "bytes": book.bytes, "sha256": book.sha256, "installed": !coming && !part && installed.contains_key(book.id),
                "library_songs": installed.get(book.id), "downloading": busy.is_some(), "waiting": held || coming,
                "per_cent": busy.and_then(|busy| busy.progress.per_cent()),
            }));
        }
        text.push_str("\nsp songbook install NAME installs one; sp songbook remove NAME --yes takes it out again.");
        text.push_str("\nThe songs belong to their writers; a church's licence (such as CCLI) covers showing them in its services.");
        Ok(Reply::with(text, serde_json::json!({ "songbooks": rows })))
    }

    /// `songbook install NAME` | `songbook remove NAME --yes`.
    pub(crate) fn ctl_songbook(&mut self, args: &[String]) -> Result<Reply, String> {
        let word = args.get(1).map(|w| w.to_lowercase()).unwrap_or_default();
        let yes = args.iter().any(|w| w == "--yes");
        let typed: Vec<&str> = args.iter().skip(2).filter(|w| *w != "--yes").map(String::as_str).collect();
        let usage = "songbook install NAME | songbook remove NAME --yes   (sp songbooks lists them)";
        let find = || {
            let typed = typed.join(" ");
            if typed.trim().is_empty() {
                return Err(usage.to_owned());
            }
            free_songbooks::find(&typed).ok_or_else(|| {
                format!("No free songbook is called \u{201c}{}\u{201d}. sp songbooks lists them.", typed.trim())
            })
        };
        match word.as_str() {
            "install" => {
                self.only_at_the_computer(crate::remote::policy::AtComputer::DownloadSongs)?;
                let book = find()?;
                let job = self.start_job();
                if let Err(problem) = self.install_free_songbook(book, Some(job)) {
                    // Nothing started: the job is forgotten.
                    self.jobs.retain(|(have, _)| *have != job);
                    self.last_job = None;
                    return Err(problem);
                }
                Ok(Reply::done(format!(
                    "Downloading {} ({}) in the background; its {} songs come into the library {} when it is done, once nothing is on screen.",
                    book.name,
                    size_said(book.bytes),
                    book.songs,
                    book.name
                )))
            }
            "remove" => {
                self.only_at_the_computer(crate::remote::policy::AtComputer::RemoveSongs)?;
                let book = find()?;
                let songs = self.songbooks_installed().get(book.id).copied();
                let Some(songs) = songs else { return Err(format!("{} isn't installed.", book.name)) };
                if !yes {
                    return Err(remove_refusal(book, songs, self.songbook_off_the_screens(book).as_deref()));
                }
                let job = self.start_job();
                if let Err(problem) = self.remove_free_songbook(book, Some(job)) {
                    // Nothing started: the job is forgotten.
                    self.jobs.retain(|(have, _)| *have != job);
                    self.last_job = None;
                    return Err(problem);
                }
                // `sp` waits for it, and says what became of its songs.
                Ok(Reply::with(format!("Removing {}\u{2026}", book.name), serde_json::json!({ "wait": true })))
            }
            _ => Err(usage.to_owned()),
        }
    }
}

/// The keys of the songs something else names: a playlist, or a library other than the songbook's
/// own.
fn songs_used(book: &Offered, state: &HomeState) -> HashSet<String> {
    let mut used: HashSet<String> = HashSet::new();
    for list in &state.services.list {
        for item in &list.items {
            if let crate::service::Item::Song { key, .. } = item {
                used.insert(key.clone());
            }
        }
    }
    for library in state.libraries.iter().filter(|library| library.name != book.name) {
        used.extend(library.songs.iter().cloned());
    }
    used
}

/// What `sp songbook remove` says without `--yes`, with what it says of the screens (as the
/// window's question does; put into English with the rest of a reply, `i18n::english_of`).
fn remove_refusal(book: &Offered, songs: usize, on_screen: Option<&str>) -> String {
    let on_screen = on_screen.map_or_else(String::new, |on_screen| format!(" {on_screen}"));
    format!(
        "That takes {}'s songs ({songs} in its library) out of your library, to the Trash, except songs you have changed and songs a playlist or another library uses.{on_screen} Add --yes to do it.",
        book.name
    )
}

/// A download's size as `sp` says it: "22 KB", "4.7 MB".
fn size_said(bytes: u64) -> String {
    if bytes < 1_000_000 {
        format!("{} KB", bytes.div_ceil(1000))
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    }
}

/// A songbook's name as a folder in the Trash: its letters, digits, spaces and hyphens, nothing a
/// file system keeps for itself.
fn trash_name(book: &Offered) -> String {
    book.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sp` answers in English whatever the window speaks: the sentence about the screens too.
    #[test]
    fn the_refusal_to_remove_a_songbook_is_all_in_english_to_sp() {
        use crate::i18n::{Language, english_of, with_language};
        let book = free_songbooks::by_id("laudate").expect("the songbook");
        let said = || {
            let on_screen = [
                t("dialogs.delete_songs.live", "One of them is on the screens now; it comes off."),
                t("dialogs.delete_songs.announced", "One of them is playing on the Announcements layer; that stops."),
            ];
            remove_refusal(book, 280, Some(&on_screen.join(" ")))
        };
        let english = with_language(Language::English, said);
        for language in Language::ALL {
            assert_eq!(english_of(&with_language(language, said)), english, "{language:?}");
        }
    }

    /// A song as it came, whose file is as the app left it, is made ready to stay for nothing: a
    /// songbook just installed has the sum of what the app wrote in each file's stamp, and the
    /// disk's own stamp never has one. One whose file was changed is made ready.
    #[test]
    fn only_a_songbooks_song_that_may_stay_is_copied() {
        let dir = crate::test_folder::folder().join(format!("sp-songbook-looked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("one.sppres");
        std::fs::write(&path, "as written").unwrap();
        let written = outside::stamp(&path).map(|stamp| stamp.holding(b"as written"));
        let book = free_songbooks::by_id("laudate").expect("the songbook");
        let song = sp_model::import_song_text("One", "Shore", sp_model::SongTextMode::AsWritten).0;
        let song = Arc::new(free_songbooks::mark(book, vec![(song, None)], 0).remove(0));
        let look = |then| {
            let mut looked = LookedSong {
                at: 0,
                was: song.clone(),
                file: Some((path.clone(), then)),
                used: false,
                untouched: false,
                found: None,
                own: None,
            };
            looked.look();
            assert!(looked.untouched && looked.found.is_some());
            looked.own.is_some()
        };
        assert!(!look(written), "its file is as the app wrote it");
        std::fs::write(&path, "changed by another program").unwrap();
        assert!(look(written), "its file was changed");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
