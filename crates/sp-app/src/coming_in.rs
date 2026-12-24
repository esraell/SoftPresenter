//! Songs coming into the library a little at a time.
//!
//! What was read on a thread (`import_ahead`, a song pack, a free songbook, Settings › Song files'
//! Find) is
//! taken into the library on the window's thread, which carries out Next and Clear too: thousands
//! of songs in one go would hold those up. So every import takes its songs in by
//! [`App::take_slice`], a few milliseconds' worth a pass, with the loop going round in between.
//!
//! Between two passes the operator goes on: songs are made, changed and deleted, and other lists
//! opened. [`Known`] keeps up with the songs. What an import does once, it does when the last song
//! is in ([`App::tick_coming_in`]): the songs go into the playlist they were dropped on, the first
//! is opened, but only if the operator is still where the import was asked for ([`Stand`]), and it
//! is said what came in. A quit ends it between two songs; those in the library are whole.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use sp_model::Uuid;

use crate::import_ahead::Read;
use crate::load::{Files, import_key};
use crate::pack::Brought;
use crate::pack_keep::Waiting;
use crate::{App, Bring, Bringing, By, Imported, IntoLibrary, SongRead, SongsTo, bundle, read_import_layout};

/// How long each pass of taking songs in may take, before the window and everything else have
/// theirs.
const SLICE: Duration = Duration::from_millis(8);

/// How soon the next pass comes.
const NEXT: Duration = Duration::from_millis(4);

/// How often the libraries are written while songs come into them.
const LIBRARIES_SAVED_EVERY: Duration = Duration::from_secs(1);

/// The library's songs as an import knows them, to tell which songs are new.
pub(crate) struct Known {
    /// Where each is, by the import's key.
    pub(crate) have: HashMap<(String, String), usize>,
    /// Every id given out.
    pub(crate) ids: HashSet<Uuid>,
    /// The songs looked at so far; those added since are looked at before the next comes in.
    upto: usize,
    /// The songs deleted, as of the last look.
    removed: Vec<usize>,
}

/// How songs come in, pass by pass ([`App::take_slice`]).
#[derive(Default)]
pub(crate) struct Pace {
    /// The libraries have songs that aren't written yet, and when they last were.
    pub(crate) unsaved: bool,
    saved: Option<Instant>,
    /// When the next pass may come.
    due: Option<Instant>,
    /// The passes so far, how long they took together and the longest.
    passes: u32,
    all: Duration,
    longest: Duration,
}

impl Pace {
    /// When the next pass comes, if that isn't yet: the loop goes round for every command, key and
    /// picture too, and none of them brings it sooner.
    pub(crate) fn not_yet(&self) -> Option<Instant> {
        self.due.filter(|due| Instant::now() < *due)
    }

    /// A pass that began then is over.
    fn passed(&mut self, began: Instant) {
        let took = began.elapsed();
        (self.passes, self.all, self.longest) = (self.passes + 1, self.all + took, self.longest.max(took));
        self.due = Some(Instant::now() + slow_songs().unwrap_or(NEXT));
    }

    /// How long it took, for the log.
    pub(crate) fn said(&self) -> String {
        let (all, passes, longest) = (self.all.as_millis(), self.passes, self.longest.as_millis());
        format!("{all} ms on the window's thread, in {passes} passes, the longest {longest} ms")
    }
}

/// What comes into the library: one after another, in the order they were read.
pub(crate) enum Coming {
    Songs(Box<ComingIn>),
    /// A song pack (`pack_in`).
    Pack(Box<Waiting>),
}

impl Coming {
    fn not_yet(&self) -> Option<Instant> {
        match self {
            Coming::Songs(coming) => coming.pace.not_yet(),
            Coming::Pack(waiting) => waiting.going.not_yet(),
        }
    }
}

/// Where the operator is in the window: an import leaves one who has gone elsewhere since alone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stand {
    song: usize,
    list: Option<String>,
    item: Option<usize>,
    library: Option<Uuid>,
    bible: bool,
    editing: Option<sp_engine::SlideRef>,
}

/// How things stood as an import was asked for: who asked, the library `--library` named and the
/// one shown, where the operator was, and whether something was unfinished in the window.
#[derive(Clone)]
pub(crate) struct Asked {
    by: By,
    library: Option<Option<Uuid>>,
    shown: Option<Uuid>,
    stood: Option<Stand>,
    busy: bool,
}

/// A song bundle coming in: its songs one after another, sharing its pictures and videos.
struct Bundle {
    opened: bundle::Opened,
    path: PathBuf,
    library: Option<String>,
    next: usize,
    placed: bundle::Placed,
    failed: Vec<String>,
}

/// What an import does once its songs are in; with the number of the work that read them.
type Then = Box<dyn FnOnce(&mut App, u64, Imported)>;

/// An import whose songs have been read, coming into the library.
pub(crate) struct ComingIn {
    /// The number of the work that read them (`bringing`).
    job: u64,
    /// What they come from, as it is called: the next start names it if a quit cuts it short.
    names: Vec<String>,
    songs: VecDeque<SongRead>,
    bundle: Option<Bundle>,
    brought: Brought,
    done: Imported,
    /// How many files were read, when that began and how long it took; `None` for songs whose
    /// import says itself what came in.
    files: Option<(usize, Instant, Duration)>,
    known: Known,
    to: SongsTo,
    into: IntoLibrary,
    asked: Asked,
    pace: Pace,
    then: Option<Then>,
}

impl ComingIn {
    /// An import, its songs still to be read.
    pub(crate) fn new(
        app: &App,
        names: Vec<String>,
        to: SongsTo,
        asked: Asked,
        then: impl FnOnce(&mut App, u64, Imported) + 'static,
    ) -> ComingIn {
        ComingIn {
            job: 0,
            names,
            songs: VecDeque::new(),
            bundle: None,
            brought: Brought::default(),
            done: Imported::default(),
            files: None,
            known: Known::now(app),
            into: IntoLibrary { chosen: to.library.or(asked.library), shown: asked.shown, only_new: false },
            to,
            asked,
            pace: Pace::default(),
            then: Some(Box::new(then)),
        }
    }

    /// The songs as read by the work of this number.
    pub(crate) fn read(&mut self, job: u64, read: Read) {
        let Read { songs, done, files, began, brought, have } = read;
        (self.job, self.songs, self.done, self.brought) = (job, songs.into(), done, brought);
        self.files = Some((files, began, began.elapsed()));
        self.known.found(have);
    }

    /// Songs that needed no file read.
    pub(crate) fn songs(&mut self, songs: Vec<SongRead>) {
        self.songs = songs.into();
        self.known.found(None);
    }

    /// The library has this song already, though its words or title are no longer those it is known
    /// by: one like `song` that comes is that one.
    pub(crate) fn is_here(&mut self, song: &sp_model::Presentation, at: usize) {
        self.known.have.insert(import_key(song, &Files::Untold), at);
    }

    /// Whether every song is in, and only the end is left to do.
    fn is_in(&self) -> bool {
        self.songs.is_empty() && self.bundle.is_none()
    }

    /// The app quits: the songs still to come don't. Gives what the next start says of it, if any
    /// were left.
    fn cut_short(&mut self) -> Option<String> {
        if self.is_in() {
            return None;
        }
        let (came, left) = (self.done.titles.len(), self.left());
        self.songs.clear();
        self.bundle = None;
        self.done.cut_short = Some(format!("SoftPresenter is quitting: {came} songs came in, and {left} more didn't."));
        Some(part_in(&self.names.join(", "), came, came + left))
    }

    fn left(&self) -> usize {
        let of = |read: &SongRead| match read {
            SongRead::Bundle { opened, .. } => opened.songs.len(),
            _ => 1,
        };
        let bundle = self.bundle.as_ref().map_or(0, |bundle| bundle.opened.songs.len() - bundle.next);
        self.songs.iter().map(of).sum::<usize>() + bundle
    }
}

impl Known {
    /// The library as it is now, its songs still to be looked at: on a thread, whose answer goes
    /// to [`Known::found`].
    pub(crate) fn now(app: &App) -> Known {
        Known {
            have: HashMap::new(),
            ids: app.import_ids(),
            upto: app.show.presentations().len(),
            removed: app.removed_songs().to_vec(),
        }
    }

    /// The song that came in now is known already.
    pub(crate) fn come(&mut self, app: &App) {
        self.upto = app.show.presentations().len();
    }

    /// The songs there were at [`Known::now`], by their keys; `None` has them looked at here, a
    /// few each pass.
    pub(crate) fn found(&mut self, have: Option<HashMap<(String, String), usize>>) {
        match have {
            Some(have) => self.have = have,
            None => self.upto = 0,
        }
    }
}

impl App {
    pub(crate) fn removed_songs(&self) -> &[usize] {
        self.running.as_ref().map_or(&[], |running| running.home_state.removed_songs.as_slice())
    }

    /// Where the operator is in the window.
    pub(crate) fn stand(&self) -> Option<Stand> {
        let state = &self.running.as_ref()?.home_state;
        Some(Stand {
            song: self.show.selected(),
            list: state.playlist_open.then(|| state.services.front().name.clone()),
            item: state.services.chosen.filter(|_| state.playlist_open),
            library: state.library_shown,
            bible: state.bible_open,
            editing: state.editing.as_ref().map(|draft| draft.at),
        })
    }

    /// How things stand as an import is asked for.
    pub(crate) fn as_asked(&self) -> Asked {
        let state = self.running.as_ref().map(|running| &running.home_state);
        Asked {
            by: self.history.by.clone(),
            library: self.import_library_override,
            shown: state.and_then(|state| state.library_shown),
            stood: self.stand(),
            busy: state.is_some_and(|state| state.unfinished()),
        }
    }

    /// The key of a song of the library on the window's thread, which looks at no file: one without
    /// words is known when it came in since the start.
    fn key_now(&self, song: &sp_model::Presentation) -> (String, String) {
        let came = self.came_without_words.get(&song.id).cloned();
        came.unwrap_or_else(|| import_key(song, &Files::Untold))
    }

    /// Looks at the songs added, deleted and brought back since the last look. False when there
    /// was no time to look at all of them.
    pub(crate) fn keep_up(&self, known: &mut Known, until: Instant) -> bool {
        let songs = self.show.presentations();
        let removed = self.removed_songs();
        if known.removed != removed {
            let gone: HashSet<usize> = removed.iter().copied().collect();
            known.have.retain(|_, at| !gone.contains(at));
            for at in std::mem::replace(&mut known.removed, removed.to_vec()) {
                if at < known.upto && !gone.contains(&at) {
                    known.have.entry(self.key_now(&songs[at])).or_insert(at);
                }
            }
        }
        while known.upto < songs.len() {
            if Instant::now() >= until {
                return false;
            }
            let at = known.upto;
            known.upto += 1;
            known.ids.insert(songs[at].id);
            if self.is_listed(at) {
                known.have.entry(self.key_now(&songs[at])).or_insert(at);
            }
        }
        true
    }

    /// One pass of an import: `next` takes one song in, given when the pass is to end, and says
    /// whether there is another. The one way songs come into the library, for every import. False
    /// once none is left.
    pub(crate) fn take_slice(&mut self, pace: &mut Pace, mut next: impl FnMut(&mut App, Instant) -> bool) -> bool {
        let began = Instant::now();
        let until = began + SLICE;
        let (mut waiting, mut changed) = (false, false);
        self.with_state(|state| waiting = std::mem::take(&mut state.libraries_changed));
        let one = slow_songs().is_some();
        self.importing = true;
        let mut more = next(self, until);
        while more && !one && Instant::now() < until {
            more = next(self, until);
        }
        self.importing = false;
        // The libraries are written whole: not at each pass, but now and then, and at the end.
        self.with_state(|state| changed = state.libraries_changed);
        pace.unsaved |= changed;
        let due = pace.saved.get_or_insert(began).elapsed() >= LIBRARIES_SAVED_EVERY;
        let save = pace.unsaved && (!more || due);
        if save {
            (pace.unsaved, pace.saved) = (false, Some(Instant::now()));
        }
        self.with_state(|state| state.libraries_changed = waiting || save);
        pace.passed(began);
        more
    }

    /// Songs read start coming in, after those of the imports before.
    pub(crate) fn come_in(&mut self, coming: ComingIn) {
        self.coming_in.push_back(Coming::Songs(Box::new(coming)));
    }

    /// A pass of the import coming in, if one is; or, when all its songs are in, what is done once.
    /// Gives when it wants to be called again, and whether an import ended.
    pub(crate) fn tick_coming_in(&mut self) -> (Option<Instant>, bool) {
        // The libraries are saved as a quit begins, and not again.
        if self.quitting.is_some() {
            return (None, false);
        }
        if let Some(due) = self.coming_in.front().and_then(Coming::not_yet) {
            return (Some(due), false);
        }
        let Some(coming) = self.coming_in.pop_front() else { return (None, false) };
        let _stall = crate::stall::inside(crate::stall::Doing::Importing);
        let (rest, ended) = match coming {
            Coming::Songs(coming) if coming.is_in() => {
                self.all_in(*coming);
                (None, true)
            }
            Coming::Songs(mut coming) => {
                let ComingIn { songs, bundle, brought, done, known, into, to, pace, .. } = &mut *coming;
                self.take_slice(pace, |app, until| {
                    if !app.keep_up(known, until) {
                        return true;
                    }
                    let more = app.take_next(songs, bundle, *into, to.by_command, known, brought, done);
                    known.come(app);
                    more
                });
                (Some(Coming::Songs(coming)), false)
            }
            Coming::Pack(waiting) => {
                let (rest, ended) = self.tick_pack(waiting);
                (rest.map(Coming::Pack), ended)
            }
        };
        self.imports_in += u64::from(ended);
        if let Some(rest) = rest {
            self.coming_in.push_front(rest);
        }
        let next = self.coming_in.front().map(|coming| coming.not_yet().unwrap_or_else(Instant::now));
        (next, ended)
    }

    /// Takes in the next song of an import. False when that was the last.
    #[allow(clippy::too_many_arguments)]
    fn take_next(
        &mut self,
        songs: &mut VecDeque<SongRead>,
        bundle: &mut Option<Bundle>,
        into: IntoLibrary,
        by_command: bool,
        known: &mut Known,
        brought: &mut Brought,
        done: &mut Imported,
    ) -> bool {
        let known = (&mut known.have, &mut known.ids);
        let came = done.came.len();
        if let Some(open) = bundle {
            // Its songs one after another, in its order, sharing its pictures and videos.
            if let Some(read) = open.opened.songs.get(open.next) {
                let mut bringing = Bringing {
                    opened: &open.opened,
                    placed: std::mem::take(&mut open.placed),
                    failed: std::mem::take(&mut open.failed),
                };
                let from = Some(Bring::Bundle(&mut bringing, read));
                self.take_song(read.song.clone(), &open.path, &open.library, from, &[], into, known, brought, done);
                (open.placed, open.failed) = (bringing.placed, bringing.failed);
                open.next += 1;
            }
            if open.next >= open.opened.songs.len() {
                say_left_out(open, done);
                *bundle = None;
            }
        } else {
            match songs.pop_front() {
                Some(SongRead::Song { song: Ok(song), path, library }) => {
                    self.take_song(song, &path, &library, None, &[], into, known, brought, done);
                }
                Some(SongRead::Song { song: Err(problem), .. }) => done.problems.push(problem),
                Some(SongRead::Document { read, path, library }) => {
                    let read = *read;
                    let from = read_import_layout(read.shown.as_ref(), read.as_written);
                    self.take_song(read.song, &path, &library, from, &read.other_keys, into, known, brought, done);
                }
                Some(SongRead::Bundle { opened, path, library }) => {
                    let (placed, failed) = (bundle::Placed::new(), Vec::new());
                    *bundle = Some(Bundle { opened, path, library, next: 0, placed, failed });
                }
                None => {}
            }
        }
        // A command's reply names each song made with its revision: worked out here, not for
        // thousands at the end.
        if by_command && let Some(at) = done.came.get(came) {
            crate::control::revs::song_rev(&self.show.presentations()[*at]);
        }
        !songs.is_empty() || bundle.is_some()
    }

    /// All of an import's songs are in: they go into the playlist asked for, the first is opened
    /// if the operator is still where the import was asked for, and it is said what came in.
    fn all_in(&mut self, coming: ComingIn) {
        let began = Instant::now();
        let ComingIn { job, mut done, files, mut to, asked, pace, then, brought, .. } = coming;
        let Asked { by, library, stood, busy, .. } = asked;
        let stood = stood == self.stand();
        // What no song came to show goes again.
        drop(brought);
        self.changed_by(by, |app| {
            let given = std::mem::replace(&mut app.import_library_override, library);
            // What was begun in the window meanwhile isn't closed for it, nor the operator moved.
            let begun = !busy && app.running.as_ref().is_some_and(|running| running.home_state.unfinished());
            to.quiet |= begun || !stood || done.cut_short.is_some();
            // Songs deleted since they came in go nowhere.
            let gone: HashSet<usize> = app.removed_songs().iter().copied().collect();
            done.landed.retain(|at| !gone.contains(at));
            done.came.retain(|at| !gone.contains(at));
            done.first = done.first.filter(|at| !gone.contains(at)).or(done.landed.first().copied());
            done.before = to.by_command.then(|| app.revs_before().without(&done.came));
            if let Some(Some(id)) = to.library {
                let libraries = app.running.as_ref().map(|running| &running.home_state.libraries);
                done.library = libraries.and_then(|all| Some(all.iter().find(|have| have.id == id)?.name.clone()));
            }
            app.put_where_asked(&to, &mut done);
            if let Some(cut_short) = &done.cut_short {
                crate::applog::event("songs", cut_short);
            } else if let Some((files, read_from, read)) = files {
                let here = done.problems.iter().filter(|problem| problem.ends_with(crate::already())).count();
                let (ms, refused) = (read_from.elapsed().as_millis(), (done.refused, done.empty));
                let line = crate::imported_line(done.titles.len(), files, ms, refused, here);
                crate::applog::event("songs", &line);
                app.say_imported(&mut done);
                let (read, end) = (read.as_millis(), began.elapsed().as_millis());
                let took = format!("read in {read} ms; {}, and {end} ms at the end", pace.said());
                crate::applog::event("songs", &took);
            }
            app.import_library_override = given;
            if let Some(then) = then {
                then(app, job, done);
            }
        });
    }

    /// The app quits: no more songs come in. The libraries have those that did, they go where they
    /// were asked for, and who waits is told. Gives what didn't come in whole, for the next start to
    /// say.
    pub(crate) fn stop_coming_in(&mut self) -> Vec<String> {
        // The one of Find too: its songs are in their libraries, and it has its report.
        let mut lost: Vec<String> = self.stop_import(true).into_iter().collect();
        let mut unsaved = false;
        for coming in std::mem::take(&mut self.coming_in) {
            match coming {
                Coming::Songs(mut coming) => {
                    unsaved |= coming.pace.unsaved;
                    lost.extend(coming.cut_short());
                    self.all_in(*coming);
                }
                Coming::Pack(waiting) => {
                    unsaved |= waiting.going.unsaved();
                    lost.extend(self.stop_pack(*waiting));
                }
            }
        }
        lost.extend(self.stop_packs());
        lost.extend(self.stop_songbooks());
        self.with_state(|state| state.libraries_changed |= unsaved);
        lost
    }
}

impl App {
    /// The imports some of whose songs may be in already and others not, in the words the next start
    /// says of them. Kept in the settings while they come, for when the app never gets to quit.
    pub(crate) fn part_in_by_now(&self) -> Vec<String> {
        let coming = self.coming_in.iter().map(|coming| match coming {
            Coming::Songs(coming) => coming.names.join(", "),
            Coming::Pack(waiting) => waiting.opened.name.clone(),
        });
        // (Not one a quit has told of, whose thread is still ending.)
        let on = |job: Option<u64>| self.packs_under_way.iter().any(|(have, _)| Some(*have) == job);
        let copying = self.packs_copying.iter().filter(|copying| on(copying.job));
        let copying = copying.filter_map(|copying| Some(copying.part.as_ref()?.0.clone()));
        let names = coming.chain(copying).chain(self.find_import_names()).filter(|name| !name.is_empty());
        let words = |name: String| {
            crate::i18n::tf(
                "notices.import.some_in",
                "{name} (some of its songs may be in the library)",
                &[("name", &name)],
            )
        };
        names.map(words).collect()
    }
}

/// What the next start says of an import a quit cut short.
pub(crate) fn part_in(name: &str, came: usize, all: usize) -> String {
    let [came, all] = [came, all].map(|n| crate::i18n::count(n as u64));
    let words = [("name", name), ("n", came.as_str()), ("all", all.as_str())];
    crate::i18n::tf("notices.import.part_in", "{name} ({n} of {all} songs are in the library)", &words)
}

/// The same of an import that brings playlists too, made once its songs are in: how many of each came.
pub(crate) fn part_in_with_lists(name: &str, songs: (usize, usize), lists: (usize, usize)) -> String {
    let [came, all, lists, all_lists] = [songs.0, songs.1, lists.0, lists.1].map(|n| crate::i18n::count(n as u64));
    let words = [
        ("name", name),
        ("n", came.as_str()),
        ("all", all.as_str()),
        ("lists", lists.as_str()),
        ("all_lists", all_lists.as_str()),
    ];
    crate::i18n::tf(
        "notices.import.part_in_lists",
        "{name} ({n} of {all} songs and {lists} of {all_lists} playlists are in)",
        &words,
    )
}

/// Testing aid: SOFTPRESENTER_SLOW_SONGS=<ms> takes in one song a pass, that long apart.
fn slow_songs() -> Option<Duration> {
    let slow = crate::testing_aids::var("SOFTPRESENTER_SLOW_SONGS")?;
    slow.trim().parse().ok().map(Duration::from_millis)
}

/// What the bundle left out, said once for it.
fn say_left_out(bundle: &mut Bundle, done: &mut Imported) {
    let mut lost = bundle.opened.left_out.clone();
    lost.append(&mut bundle.failed);
    if lost.is_empty() {
        return;
    }
    let file = crate::file_name(&bundle.path);
    for each in &lost {
        crate::applog::event("songs", &format!("left out of {file}: {each}"));
    }
    const NAMED: usize = 10;
    let more = lost.len().saturating_sub(NAMED);
    lost.truncate(NAMED);
    let more = if more > 0 {
        crate::i18n::tf(
            "notices.bundle.more_in_log",
            " and {n} more (see the log)",
            &[("n", &crate::i18n::count(more as u64))],
        )
    } else {
        String::new()
    };
    done.notes.push(match bundle.opened.songs.as_slice() {
        [one] => crate::i18n::tf(
            "notices.bundle.left_out_song",
            "{title}: left out of the bundle: {list}{more}.",
            &[("title", &one.song.title), ("list", &lost.join(", ")), ("more", &more)],
        ),
        _ => crate::i18n::tf(
            "notices.bundle.left_out",
            "Left out of {file}: {list}{more}.",
            &[("file", &file), ("list", &lost.join(", ")), ("more", &more)],
        ),
    });
}
