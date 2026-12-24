//! What becomes of songs and themes changed, added or deleted outside the app while it runs, as
//! the look at the library's folders finds them (`outside::look`). Taken in on the window's
//! thread, which reads no file for it: each came read.
//!
//! - One changed takes the place of the app's version, as when it is opened (`App::freshen`).
//!   One on screen, open in an editor, or with changes not saved is left as it is, and Reload or
//!   Keep mine is asked. So is one whose file now holds another song: playlists know a song by
//!   its id.
//! - One added joins the library. A song file only renamed stays the song it was, also when the
//!   new name comes before the old one goes (a sync tool): one of a song already here waits
//!   [`COPY_AFTER`] before it is taken for a copy.
//! - One deleted stays in the library and in every playlist, and Keep mine writes it again: the
//!   file may be gone because a synced folder or a disk is. A few gone are asked about; more than
//!   [`GONE_ASKED`] are taken for a folder being away, and only the log says so.
//! - One that can't be read changes nothing: the log says why.
//!
//! None of it is said in the notices: it is there to see.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use sp_model::Uuid;

use crate::outside::look::{self, Change, What};
use crate::outside::{Stamp, Waiting};
use crate::{
    App, AppEvent, applog, bible_store, file_name, load, outside, song_ids, testing_aids, theme_store, whole_file,
};

/// Up to this many files gone at once are asked about, each; with more, none is.
const GONE_ASKED: usize = 3;

/// The most changes taken in at one turn of the window's loop, so a script that changes hundreds
/// of songs never holds it up.
const AT_ONCE: usize = 50;

/// How soon changes left for later (a song being renamed, the Theme editor open) are tried again.
const TRY_AGAIN: Duration = Duration::from_millis(500);

/// How long a new file of a song already here may be that song being renamed: only then, with the
/// old file still there, is it a copy and given an id of its own.
const COPY_AFTER: Duration = Duration::from_secs(10);

/// How many songs of one lot the log names.
const NAMED: usize = 5;

/// The changes found outside the app and not taken in yet.
#[derive(Default)]
pub struct OutsideChanges {
    found: Option<Receiver<Vec<Change>>>,
    waiting: VecDeque<Change>,
    /// The files found gone, and not back or written since, with how the app had last seen each.
    gone: HashMap<PathBuf, Option<Stamp>>,
    /// Those of them not looked into yet: the rest of the lot may hold one under another name.
    unasked: Vec<PathBuf>,
    /// New files of songs already here, by path, and since when: copies, or renamed ([`COPY_AFTER`]).
    copies: HashMap<PathBuf, (Change, Instant)>,
}

impl OutsideChanges {
    /// When the next of the files that may be copies is one.
    fn next_copy(&self) -> Option<Instant> {
        self.copies.values().map(|(_, since)| *since + COPY_AFTER).min()
    }
}

/// What became of a change.
enum Taken {
    /// It is in: what the log says of it.
    In(String),
    /// Nothing to do, or a question is asked.
    Settled,
    /// Not now: tried again in a moment.
    Later(Change),
}

/// Where each song and theme is, by its file, for one lot of changes.
struct Places {
    songs: HashMap<PathBuf, usize>,
    themes: HashMap<PathBuf, usize>,
}

impl App {
    /// Starts looking at the library's folders. Not in a run that only saves a picture.
    pub(crate) fn start_outside_look(&mut self) {
        // Testing aid: SOFTPRESENTER_LIBRARY_LOOK=<ms> has the library's folders looked at that
        // often instead of every two seconds, or never (`off`), for a test of what happens before
        // a change made outside the app is found.
        let asked = testing_aids::var("SOFTPRESENTER_LIBRARY_LOOK");
        if self.options.capture_home.is_some() || self.options.list_displays || asked.as_deref() == Some("off") {
            return;
        }
        let every = asked.and_then(|ms| ms.trim().parse().ok()).map_or(look::EVERY, Duration::from_millis);
        let Some(library) = bible_store::data_dir() else { return };
        let folders = vec![library.join("Songs"), library.join("Themes")];
        let waker = self.waker.clone();
        let started = self.stamps.followed_by(|known| {
            look::start(folders, known, every, move || {
                if let Some(waker) = &waker {
                    let _ = waker.send_event(AppEvent::OutsideFound);
                }
            })
        });
        match started {
            Ok(found) => self.outside.found = Some(found),
            Err(e) => applog::problem("outside", &format!("could not start looking for changes: {e}")),
        }
    }

    /// Takes in what the look at the library's folders found. Returns when to come back, with
    /// changes left.
    pub(crate) fn tick_outside(&mut self) -> Option<Instant> {
        self.words_done_when_asked();
        if let Some(found) = &self.outside.found {
            for change in found.try_iter().flatten() {
                // Changed, or gone, while it waited: what it held no longer counts.
                self.outside.copies.remove(&change.path);
                self.outside.waiting.push_back(change);
            }
        }
        self.running.as_ref()?;
        let next_copy = self.outside.next_copy();
        if self.outside.waiting.is_empty() && next_copy.is_none_or(|at| at > Instant::now()) {
            return next_copy;
        }
        // The songs of a free songbook being removed are looked through for changes there already
        // (`take_out_songbook`), against how each file was as that began.
        if !self.free_songbooks.removing.is_empty() {
            return Some(Instant::now() + TRY_AGAIN);
        }
        // The app's own saves first, so none is taken for a change.
        self.finish_saves();
        // The files gone first, all of them: one may be here under another name.
        let (gone, mut there): (VecDeque<Change>, VecDeque<Change>) =
            self.outside.waiting.drain(..).partition(|change| matches!(change.what, What::Gone));
        self.outside.waiting = there.split_off(there.len().min(AT_ONCE));
        let mut places = self.outside_places();
        // One gone that the app has written again since (Keep mine) can go again.
        let stamps = &self.stamps;
        self.outside.gone.retain(|path, then| outside::same(stamps.last_seen(path), *then));
        for change in gone {
            // (The file of a song deleted in the app went with it.)
            let known = places.songs.get(&change.path).is_some_and(|at| !self.song_removed(*at))
                || places.themes.contains_key(&change.path);
            if known
                && self.stamps.still_differs(&change)
                && self.outside.gone.insert(change.path.clone(), change.then).is_none()
            {
                self.outside.unasked.push(change.path);
            }
        }
        // Those that may be copies: waited long enough, or the old file of their song has just gone.
        let id_of = |path: &PathBuf| self.show.presentations().get(*places.songs.get(path)?).map(|song| song.id);
        let gone: HashSet<Uuid> = self.outside.gone.keys().filter_map(id_of).collect();
        let copies = self.outside.copies.iter();
        let mut ready: Vec<PathBuf> = copies
            .filter(|(_, (change, since))| {
                since.elapsed() >= COPY_AFTER || matches!(&change.what, What::Song(song) if gone.contains(&song.id))
            })
            .map(|(path, _)| path.clone())
            .collect();
        ready.sort();
        let room = AT_ONCE - there.len();
        let more = !self.outside.waiting.is_empty() || ready.len() > room;
        let ready = ready.into_iter().take(room).filter_map(|path| self.outside.copies.remove(&path));
        let ready: Vec<Change> = ready.map(|(change, _)| change).collect();
        let mut said = Vec::new();
        let there = there.into_iter().map(|change| (change, false));
        for (change, waited) in there.chain(ready.into_iter().map(|change| (change, true))) {
            match self.take_outside(change, &mut places, waited) {
                Taken::In(what) => said.push(what),
                Taken::Settled => {}
                Taken::Later(change) => self.outside.waiting.push_back(change),
            }
        }
        if !more {
            self.ask_about_gone(&places);
        }
        if !said.is_empty() {
            let left = said.len().saturating_sub(NAMED);
            said.truncate(NAMED);
            let more = if left > 0 { format!(", and {left} more") } else { String::new() };
            applog::event("outside", &format!("{}{more}: changed outside SoftPresenter", said.join(", ")));
            if let Some(running) = self.running.as_ref() {
                running.home_window.request_redraw();
            }
        }
        let next = if more { Duration::from_millis(15) } else { TRY_AGAIN };
        let next = (more || !self.outside.waiting.is_empty()).then(|| Instant::now() + next);
        next.into_iter().chain(self.outside.next_copy()).min()
    }

    /// Testing aid: SOFTPRESENTER_WORDS_DONE_WHEN=<file> presses Done in Edit Words once that
    /// file exists (nothing else in a test can), then deletes the file.
    fn words_done_when_asked(&mut self) {
        static WHEN: OnceLock<Option<PathBuf>> = OnceLock::new();
        let when = WHEN.get_or_init(|| testing_aids::var_os("SOFTPRESENTER_WORDS_DONE_WHEN").map(PathBuf::from));
        let Some(file) = when else { return };
        let open = self.running.as_ref().is_some_and(|running| running.home_state.reflow.is_some());
        if open && std::fs::remove_file(file).is_ok() {
            if let Some(running) = self.running.as_mut() {
                running.home_state.finish_words();
            }
            self.handle_reflow();
        }
    }

    /// Where the songs (those deleted in the app too: their files are none of the library's any
    /// more) and themes are, by their files.
    fn outside_places(&self) -> Places {
        let songs = self.sources.iter().enumerate();
        let songs = songs.filter_map(|(at, source)| Some((load::song_file_for(source.as_deref()?), at))).collect();
        let themes = self.themes.iter().enumerate();
        let themes = themes.filter_map(|(at, theme)| Some((theme_store::file_of(theme)?, at))).collect();
        Places { songs, themes }
    }

    /// `waited` says a file that may be a copy has waited long enough.
    fn take_outside(&mut self, change: Change, places: &mut Places, waited: bool) -> Taken {
        if !self.stamps.still_differs(&change) {
            // As the app has it again (a disk back, a file put back): nothing to ask of it.
            if outside::same(self.stamps.last_seen(&change.path), change.found) {
                self.settle_outside(&change.path, places);
            }
            return Taken::Settled;
        }
        self.outside.gone.remove(&change.path);
        self.stamps.found_other(&change.path, change.found);
        let song = places.songs.get(&change.path).copied();
        let theme = places.themes.get(&change.path).copied();
        if song.is_some_and(|at| self.song_removed(at)) {
            return Taken::Settled;
        }
        let Change { path, then, found, what } = change;
        match (what, song, theme) {
            (What::Song(read), Some(at), _) if self.leaves_song_for_later(at) => {
                Taken::Later(Change { path, then, found, what: What::Song(read) })
            }
            (What::Song(read), Some(at), _) => self.take_song_changed_outside(at, *read, &path, found),
            (What::Song(read), None, _) => self.take_song_file_added(*read, path, found, places, waited),
            // The Theme editor works on its own copy of the themes.
            (What::Theme(read), ..) if self.running.as_ref().is_some_and(|r| r.home_state.theme_edit.is_some()) => {
                Taken::Later(Change { path, then, found, what: What::Theme(read) })
            }
            (What::Theme(read), _, Some(at)) => self.take_theme_changed_outside(at, *read, &path, found),
            (What::Theme(read), _, None) => self.take_theme_file_added(*read, &path, found, places),
            (What::Unreadable(why), ..) => {
                applog::event("outside", &format!("{} can't be read, and is left as it is: {why}", file_name(&path)));
                Taken::Settled
            }
            (What::Gone | What::Back, ..) => Taken::Settled,
        }
    }

    fn song_removed(&self, at: usize) -> bool {
        self.running.as_ref().is_some_and(|running| running.home_state.removed_songs.contains(&at))
    }

    /// A question about a file that is as the app has it again goes, unless changes are held.
    fn settle_outside(&mut self, path: &Path, places: &Places) {
        self.outside.gone.remove(path);
        if let Some(at) = places.songs.get(path).filter(|at| !self.held_songs.contains(at)) {
            self.stop_waiting(Waiting::Song(*at));
        }
        if let Some(at) = places.themes.get(path).filter(|at| !self.held_themes.contains(at)) {
            self.stop_waiting(Waiting::Theme(*at));
        }
    }

    /// Whether the operator has hold of the song just now: its title or a group's name is being
    /// retyped, or the pointer is dragging something of it.
    fn leaves_song_for_later(&self, at: usize) -> bool {
        let Some(running) = self.running.as_ref() else { return false };
        let state = &running.home_state;
        self.show.selected() == at
            && (state.renaming_song.is_some()
                || state.renaming_group.is_some()
                || running.egui_ctx.input(|input| input.pointer.any_down()))
    }

    fn take_song_changed_outside(
        &mut self,
        at: usize,
        mut song: sp_model::Presentation,
        path: &Path,
        found: Option<Stamp>,
    ) -> Taken {
        let own = self.keep_as_the_churchs_own(at, &mut song);
        let left_out = self.hold_opened_song(at, path, &mut song);
        let Some(have) = self.show.presentations().get(at) else { return Taken::Settled };
        // Only its time changed, or it was given the change the app has too.
        if **have == song && !own {
            self.stamps.note_as(path, found);
            self.held_songs.retain(|held| *held != at);
            self.stop_waiting(Waiting::Song(at));
            return Taken::Settled;
        }
        if have.id != song.id || self.song_in_use(at, true) || self.holds_changes(at, path) {
            self.wait_on(Waiting::Song(at));
            return Taken::Settled;
        }
        self.stamps.note_as(path, found);
        let title = self.take_version(at, Arc::new(song), path.to_path_buf());
        self.tell_left_out(&title, &left_out);
        if own {
            self.unsaved.push(at);
            self.unsaved_since.get_or_insert_with(Instant::now);
        }
        Taken::In(format!("read {title} again"))
    }

    fn take_song_file_added(
        &mut self,
        song: sp_model::Presentation,
        path: PathBuf,
        found: Option<Stamp>,
        places: &mut Places,
        waited: bool,
    ) -> Taken {
        let mut here = places.songs.iter().filter(|(_, at)| {
            self.show.presentations().get(**at).is_some_and(|have| have.id == song.id) && !self.song_removed(**at)
        });
        // The look may not have told yet that the old file has gone: the disk is asked.
        let gone = |file: &Path| {
            let there = || self.stamps.is_writing(file) || outside::stamp(file).is_some();
            self.outside.gone.contains_key(file) || (!there() && file.parent().is_some_and(Path::is_dir))
        };
        let same = here.clone().next().is_some();
        // A song's own file under another name: the song stays, in its playlists too.
        let moved = here.find(|(file, _)| gone(file)).map(|(file, at)| (file.clone(), *at));
        // The old file may go in a moment. Until then nothing is written to the new one.
        if same && moved.is_none() && !waited {
            let then = self.stamps.last_seen(&path);
            let change = Change { path: path.clone(), then, found, what: What::Song(Box::new(song)) };
            self.outside.copies.insert(path, (change, Instant::now()));
            return Taken::Settled;
        }
        if let Some((old, at)) = moved {
            let old_writing = self.stamps.is_writing(&old);
            self.outside.gone.remove(&old);
            places.songs.remove(&old);
            places.songs.insert(path.clone(), at);
            self.sources[at] = Some(path.clone());
            // Its words are looked at as any changed file's are, against none seen there.
            self.stop_waiting(Waiting::Song(at));
            self.stamps.note_as(&old, None);
            // A change that couldn't be saved under the old name, or is on its way there, is only in
            // the app: held, as for any file changed outside, and never tried there again.
            if self.retries.done(&old).is_some() || old_writing {
                self.hold_song(at);
                return Taken::Settled;
            }
            return match self.take_song_changed_outside(at, song, &path, found) {
                Taken::Settled => Taken::In(format!("{} is the file of a song renamed", file_name(&path))),
                taken => taken,
            };
        }
        let title = song.title.clone();
        let at = self.add_song_file(path.clone(), song, found);
        places.songs.insert(path, at);
        Taken::In(format!("added {title}"))
    }

    /// Puts a song file new in the Songs folder in the library. A copy of a song already here gets
    /// an id of its own ([`song_ids::copys_id`]), written back to its file.
    pub(crate) fn add_song_file(
        &mut self,
        path: PathBuf,
        mut song: sp_model::Presentation,
        found: Option<Stamp>,
    ) -> usize {
        let copy = self.show.presentations().iter().any(|have| have.id == song.id);
        if copy {
            let id = song_ids::copys_id(song.id, &path);
            let taken = self.show.presentations().iter().any(|have| have.id == id);
            song.id = if taken { Uuid::new_v4() } else { id };
        }
        self.stamps.note_as(&path, found);
        let key = song_ids::key_for(Some(&path), song.id, &song.title);
        let index = self.show.add_presentation(Arc::new(song));
        self.sources.push(Some(path.clone()));
        if let Some(running) = self.running.as_mut() {
            running.home_state.song_keys.push(key);
            // One that couldn't be read at the start can be now.
            running.home_state.unreadable_songs.retain(|unreadable| unreadable.path != path);
        }
        if copy {
            self.write_song(index, path, false, None, false);
        }
        index
    }

    /// Whether a theme can't be swapped unasked: slides on screen, on the Announcements layer or
    /// open in the editor are drawn with it, an audience screen has it for its own while anything
    /// is on screen, or it has changes not saved.
    fn theme_in_use(&self, at: usize, path: &Path) -> bool {
        let Some(id) = self.themes.get(at).map(|theme| theme.id) else { return false };
        let editing =
            self.running.as_ref().and_then(|r| r.home_state.editing.as_ref()).map(|draft| draft.at.presentation);
        let announcing = self.announcing.as_ref().and_then(|on| on.song());
        let live = self.show.live().map(|live| live.presentation);
        let a_screens = || {
            self.running.as_ref().is_some_and(|running| {
                let mut screens = running.home_state.screens.iter();
                screens.any(|screen| screen.kind == crate::screens::Kind::Audience && screen.theme == Some(id))
            })
        };
        [live, announcing, editing].into_iter().flatten().any(|song| self.theme_of(song).id == id)
            || (!self.on_screen().is_empty() && a_screens())
            || self.themes_unsaved.contains(&at)
            || self.held_themes.contains(&at)
            || self.retries.waits(path)
    }

    fn take_theme_changed_outside(
        &mut self,
        at: usize,
        theme: sp_model::Theme,
        path: &Path,
        found: Option<Stamp>,
    ) -> Taken {
        if self.themes[at] == theme {
            self.stamps.note_as(path, found);
            self.held_themes.retain(|held| *held != at);
            self.stop_waiting(Waiting::Theme(at));
            return Taken::Settled;
        }
        if self.themes[at].id != theme.id || self.theme_in_use(at, path) {
            self.wait_on(Waiting::Theme(at));
            return Taken::Settled;
        }
        // One the start couldn't read (the built-in theme's own file) may be saved again.
        whole_file::read_since(path);
        Taken::In(format!("read the theme {} again", self.take_theme(at, theme, path, found)))
    }

    fn take_theme_file_added(
        &mut self,
        theme: sp_model::Theme,
        path: &Path,
        found: Option<Stamp>,
        places: &mut Places,
    ) -> Taken {
        // As at the start: of two files of one theme, the first read counts.
        if theme.id == theme_store::BLANK_THEME_ID || self.themes.iter().any(|have| have.id == theme.id) {
            applog::event("outside", &format!("{} holds a theme already here", file_name(path)));
            return Taken::Settled;
        }
        whole_file::read_since(path);
        self.stamps.note_as(path, found);
        let name = theme.name.clone();
        if let Some(file) = theme_store::file_of(&theme) {
            places.themes.insert(file, self.themes.len());
        }
        self.themes.push(theme);
        self.themes_changed();
        Taken::In(format!("added the theme {name}"))
    }

    /// Asks about songs and themes whose files have just gone, a few of them. More at once are a
    /// folder being away, and those of them asked about before that showed aren't any more.
    fn ask_about_gone(&mut self, places: &Places) {
        let mut gone = std::mem::take(&mut self.outside.unasked);
        gone.retain(|path| self.outside.gone.contains_key(path));
        if gone.is_empty() {
            return;
        }
        let waiting = |path: &PathBuf| {
            let song = places.songs.get(path).map(|at| Waiting::Song(*at));
            song.or_else(|| places.themes.get(path).map(|at| Waiting::Theme(*at)))
        };
        let all = self.outside.gone.len();
        if all > GONE_ASKED {
            applog::event("outside", &format!("{all} files of songs and themes are gone; everything stays as it was"));
            let asked: Vec<Waiting> = self.outside.gone.keys().filter_map(waiting).collect();
            for what in asked {
                let held = match what {
                    Waiting::Song(at) => self.held_songs.contains(&at),
                    Waiting::Theme(at) => self.held_themes.contains(&at),
                    _ => true,
                };
                if !held {
                    self.stop_waiting(what);
                }
            }
            return;
        }
        for path in &gone {
            applog::event("outside", &format!("{} is gone; its song or theme stays", file_name(path)));
            if let Some(what) = waiting(path) {
                self.wait_on(what);
            }
        }
    }
}
