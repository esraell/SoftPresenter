//! The app's side of Settings › Song files › Find songs on this computer (the search, the dry
//! run and the card's state are `find_songs`): starting and stopping a search, the folder
//! window, bringing in what was ticked, and `sp songs find`.
//!
//! The window and `sp` share one search and one list, so `sp songs find --import 2` brings in
//! the second row the window lists. An import reads its sources again on a thread of its own,
//! through the import's own readers, and its songs come into the library on the main thread
//! through `App::take_song`, a few milliseconds' worth at a time, as every import's do
//! (`coming_in`), so neither the window nor the screens ever wait: each source into a library of its
//! name, with only its new songs (`only_new`: a song the library has stays where it is).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use crate::coming_in::{Known, Pace};
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::find_songs::{self, Ask, Brought, Ended, Found, Phase, Pick, Source};
use crate::i18n::{t, tf};
use crate::import_report::{self, Came};
use crate::import_report_cli::{Answer, Gathered, Which};
use crate::pack;
use crate::playlists_in;

/// How many songs the reading thread hands over at once.
const BATCH: usize = 50;

/// The search and the import under way, and the `sp` jobs waiting on them.
#[derive(Default)]
pub struct Finding {
    search: Option<find_songs::Search>,
    /// The thread of the search last stopped, which the next search waits for: two never look at
    /// once.
    stopping: Option<std::thread::JoinHandle<()>>,
    /// Whether a look for ProPresenter's libraries still has its thread, which may hang on a drive
    /// that doesn't answer after the search has gone on without it.
    libraries_busy: Arc<AtomicBool>,
    /// The last search's number.
    searches: u64,
    importing: Option<Importing>,
    /// The `sp songs find` waiting for the search to end, and the one waiting for the import.
    find_job: Option<u64>,
    import_job: Option<u64>,
    /// The rows a finished `sp songs find` gives as JSON (`sp job N --json`), by its job.
    job_data: Option<(u64, serde_json::Value)>,
    /// A capture run's Import has been pressed (`find-songs-import`).
    capture_imported: bool,
    /// What is read of the reports kept comes this way (`import_report_cli`).
    answers: Option<(Sender<Answer>, Receiver<Answer>)>,
    /// An import's songs are being looked through, to take it back.
    pub(crate) going_back: bool,
}

impl std::fmt::Debug for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Finding(search {:?}, importing {})", self.search, self.importing.is_some())
    }
}

impl Finding {
    /// The JSON a finished job gives besides its words, if it was a search's.
    pub(crate) fn job_data(&self, job: u64) -> Option<&serde_json::Value> {
        self.job_data.as_ref().filter(|(have, _)| *have == job).map(|(_, data)| data)
    }

    pub(crate) fn keep_job_data(&mut self, job: u64, data: serde_json::Value) {
        self.job_data = Some((job, data));
    }

    pub(crate) fn is_importing(&self) -> bool {
        self.importing.is_some()
    }

    /// Where a thread that read a report says what it read.
    pub(crate) fn answer(&mut self) -> Sender<Answer> {
        self.answers.get_or_insert_with(channel).0.clone()
    }

    /// The next of what was read.
    pub(crate) fn answered(&self) -> Option<Answer> {
        self.answers.as_ref()?.1.try_recv().ok()
    }
}

/// What the import's reading thread hands over.
enum Taken {
    /// What the library has, by the import's key, to look each song up in.
    Have(HashMap<(String, String), usize>),
    /// Songs of a source (its place in the import), each with the file it came from (and what a
    /// song document of pictures shows), and the pictures and videos put in the library for them.
    Songs(usize, Vec<find_songs::ReadSong>, Box<pack::Brought>),
    /// What the operator should be told of a source (a file that couldn't be read).
    Problems(Vec<String>),
    /// What the import has had no more room for, all of it so far.
    NoRoom(Vec<String>),
    /// How many songs of a source (its place in the import) the library has already, and how many of
    /// them it is taken to have by the names of their files: they aren't handed over. And where those
    /// are that its playlists name.
    Here(usize, (usize, usize), Vec<(String, find_songs::There)>),
    /// Songs of a source that can't come in, each with why.
    Out(Vec<find_songs::LeftOut>),
    Done,
    /// Something went wrong on the reading thread (the log says what): no more songs come.
    Failed,
}

/// An import under way.
struct Importing {
    rx: Receiver<Taken>,
    /// Stops the reading thread at the next song it reads.
    stop: Arc<AtomicBool>,
    stopped: bool,
    out: Vec<find_songs::LeftOut>,
    /// Songs that came in without a part that has a name and no words, and those names.
    wordless: Vec<(String, Vec<String>)>,
    /// The sources' names, the libraries their songs go into.
    names: Vec<String>,
    /// The library's songs, and whether the thread has worked out what they are yet.
    known: Known,
    pace: Pace,
    looked: bool,
    queue: VecDeque<(usize, VecDeque<find_songs::ReadSong>, Box<pack::Brought>)>,
    done: crate::Imported,
    /// Songs that came in, by source, and those the library had already.
    came: Vec<usize>,
    left_out: usize,
    /// Those of them taken for the library's by the names of their files.
    by_name: usize,
    /// Where the songs that came in now are in the library, and how many were read again after
    /// one of them had come in (found in two sources, or twice in one).
    brought_at: HashSet<usize>,
    twice: usize,
    problems: Vec<String>,
    /// What there was no room for: told before the other problems.
    no_room: Vec<String>,
    /// How many songs pass through (new and here), and how many have.
    expected: usize,
    taken: usize,
    read_all: bool,
    /// The reading thread went wrong, or ended without a word: not every song came in.
    failed: bool,
    began: Instant,
    /// What its report says of each song.
    gathered: Gathered,
    /// The playlists still to come, each with its source's place in the import: made once every
    /// song is in. And how many there were.
    lists: VecDeque<(usize, playlists_in::Found)>,
    all_lists: usize,
    /// The libraries that come, by name, of a source with others left out: for `sp`.
    only: Vec<String>,
    /// Where the songs are in the library, those here before too, by their source and key there.
    landed: find_songs::Landed,
}

impl Importing {
    /// Whether every song is in, and nothing is left but the playlists.
    fn songs_in(&self) -> bool {
        self.read_all && self.queue.is_empty()
    }

    /// How many of its playlists have been made, and how many it was to make.
    fn lists_made(&self) -> (usize, usize) {
        (self.all_lists.saturating_sub(self.lists.len()), self.all_lists)
    }
}

/// What an `sp` waiting for an import is told when a quit ends it: how many songs came in, whether
/// they were all, and how many of its playlists were made.
fn quit_words(came: usize, all_songs: bool, (made, lists): (usize, usize)) -> String {
    let rest = if all_songs { "" } else { ", and the rest didn't" };
    let lists = if lists > 0 { format!("; {made} of {lists} playlists were made") } else { String::new() };
    format!("SoftPresenter is quitting: {came} songs came in{rest}{lists}.")
}

/// The songs an import takes of those read of a source, in the order they come in: those its playlists
/// chosen name (`wanted`, by their keys), and with its songs ticked all but those `without`. A song that
/// a library left out has too comes from the one that comes, whichever was read first: the first of
/// two alike is the one that comes in.
fn to_take(
    source: &Source,
    mut songs: Vec<find_songs::ReadSong>,
    wanted: &HashSet<String>,
    without: Option<&HashSet<u64>>,
) -> impl Iterator<Item = find_songs::ReadSong> {
    if !source.libraries.out.is_empty() {
        songs.sort_by_key(|(read, _)| source.is_out(read.library.as_deref()));
    }
    songs.into_iter().filter(move |(read, path)| {
        read.key.as_ref().is_some_and(|key| wanted.contains(key))
            || without.is_some_and(|without| {
                without.is_empty() || {
                    let song = crate::load::as_imported(read.song.clone(), path);
                    !without.contains(&find_songs::key_hash(&crate::load::import_key(&song, &read.files())))
                }
            })
    })
}

/// Why nothing of a source is brought in: the library has all of it, some of it by its files' names alone.
pub(crate) fn nothing_new(name: &str, source: &Source) -> String {
    let mut said = format!("{name}: everything here is already in your library.");
    if source.by_name > 0 {
        let known = || find_songs::by_name_words(source.by_name);
        said = format!("{said} {}", crate::i18n::with_language(crate::i18n::Language::English, known));
    }
    said
}

/// The libraries of a source that come, by name, when others of it are left out.
fn libraries_taken(source: &Source) -> Vec<String> {
    if source.libraries.out.is_empty() {
        return Vec::new();
    }
    let come = source.library_counts().into_iter().filter(|(name, _)| !source.is_out(Some(name)));
    come.map(|(name, _)| name.to_string()).collect()
}

/// The sources as `sp` lists them, in English: a line for each, numbered, as the window shows
/// them, and how the search ended when it was before it had looked everywhere.
fn listing(card: &find_songs::Card, ended: Ended) -> (String, serde_json::Value) {
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let places: Vec<String> = card.looked.iter().map(|place| place.words()).collect();
        let found = card.sources.len();
        let mut text = if found == 0 {
            format!("No songbooks, libraries or song files were found in {}.", places.join(", "))
        } else {
            format!(
                "{} in {}:",
                if found == 1 {
                    "1 songbook or library found".to_owned()
                } else {
                    format!("{found} songbooks and libraries found")
                },
                places.join(", "),
            )
        };
        // Nothing found where it looked, or what it found until then.
        if let Some(cut) = ended.words() {
            text = if found == 0 { format!("{cut} Nothing was found until then.") } else { format!("{cut}\n{text}") };
        }
        let mut rows = Vec::new();
        for (at, source) in card.sources.iter().enumerate() {
            let (name, line, count) = find_songs::row_words(source);
            // The card keeps a count with its word; a terminal needs no such space.
            let line = line.replace('\u{a0}', " ");
            text.push_str(&format!("\n  {:>2}  {name}  \u{2014}  {line}  \u{2014}  {}", at + 1, count.to_lowercase()));
            if !source.playlists.is_empty() {
                let lists = source.playlists.len();
                text.push_str(&format!("\n      {lists} playlist{}", if lists == 1 { "" } else { "s" }));
            }
            let libraries = source.library_counts();
            if !libraries.is_empty() {
                let each: Vec<String> = libraries.iter().map(|(name, new)| format!("{name} ({new} new)")).collect();
                text.push_str(&format!("\n      libraries: {}", each.join(", ")));
            }
            if let Some(caution) = source.notes() {
                text.push_str(&format!("\n      {caution}"));
            }
            rows.push(serde_json::json!({
                "number": at + 1,
                "name": name,
                "kind": source.kind.english(),
                "softprojector": source.kind == find_songs::Kind::Songbook,
                "where": source.place.words(),
                "path": source.path.display().to_string(),
                "songs": source.songs,
                "new": source.fresh(),
                "here": source.here,
                "twice": source.twice,
                "libraries": libraries
                    .iter()
                    .map(|(name, new)| {
                        serde_json::json!({ "name": &**name, "new": new, "left_out": source.is_out(Some(name)) })
                    })
                    .collect::<Vec<_>>(),
                "playlists": source
                    .playlists
                    .iter()
                    .map(|found| {
                        serde_json::json!({
                            "name": playlists_in::full_name(&found.list),
                            "items": found.list.items.len(),
                            "missing": found.missing,
                        })
                    })
                    .collect::<Vec<_>>(),
                "cant_come": source
                    .listed
                    .iter()
                    .filter_map(|song| match song.is {
                        find_songs::Is::Out(why) => Some(serde_json::json!({
                            "title": song.title,
                            "why": crate::load::song_pair::no_words(why),
                        })),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                "why": source.why.as_ref().map(crate::load::Why::words),
                "caution": source.notes(),
                "cloud": source.cloud,
                "ticked": card.ticked.get(at).copied().unwrap_or(false),
            }));
        }
        let new = find_songs::new_in(card.sources.iter().filter(|source| source.can_import()));
        if new > 0 {
            text.push_str(&format!(
                "\nsp songs find --import N\u{2026} brings in the new songs of those numbered (or one by its name): {new} new in all. Nothing comes in until then."
            ));
        } else if found > 0 {
            text.push_str("\nNothing here is new to your library.");
        }
        for line in card.libraries.lines() {
            text.push('\n');
            text.push_str(&line);
        }
        let data = serde_json::json!({
            "places": places,
            "sources": rows,
            "propresenter": card.libraries.json(),
            "new": new,
            "stopped": ended != Ended::Everywhere,
            "ended": ended.english(),
        });
        (text, data)
    })
}

impl crate::App {
    /// Redraw the song search while Settings or setup can show its progress.
    pub(crate) fn redraw_settings(&self) {
        if let Some(running) = &self.running
            && (running.home_state.preferences_open || running.home_state.setup.is_some())
        {
            running.home_window.request_redraw();
        }
    }

    /// Starts a search of the places where it looks (the usual ones and the folders added),
    /// against the library as it is now. A search under way stops first. `job`: an `sp songs
    /// find` waiting for it.
    fn start_find(&mut self, job: Option<u64>) -> Result<(), String> {
        if self.finding.importing.is_some() {
            return Err(t("settings.find.busy", "Songs are being brought in; find again once they are in.").to_owned());
        }
        self.end_search(Ended::Stopped);
        let Some(running) = self.running.as_ref() else { return Err("The window isn't open yet.".to_owned()) };
        let card = &running.home_state.find_songs;
        let places = find_songs::places(&card.added);
        let programs = crate::which_library::Asked {
            places: find_songs::program_places(&card.added),
            busy: self.finding.libraries_busy.clone(),
        };
        let songs: Vec<_> = self.import_compares_with().into_iter().map(|(_, song)| song).collect();
        let library = find_songs::Library {
            ids: songs.iter().map(|song| song.id).collect(),
            songs,
            bin: self.import_bin(),
        };
        self.finding.searches += 1;
        let id = self.finding.searches;
        let waker = self.waker.clone();
        let wake = move || {
            if let Some(waker) = &waker {
                let _ = waker.send_event(crate::AppEvent::FindSongs);
            }
        };
        let looked: Vec<find_songs::PlaceName> = places.iter().map(|place| place.name.clone()).collect();
        let after = self.finding.stopping.take();
        let search = find_songs::start(id, places, programs, library, find_songs::never_listed(), after, wake)
            .map_err(|e| tf("settings.find.not_started", "Couldn\u{2019}t start looking: {error}", &[("error", &e)]))?;
        crate::applog::event("find", &format!("looking for songs in {} places", looked.len()));
        self.finding.search = Some(search);
        self.finding.find_job = job;
        if let Some(running) = self.running.as_mut() {
            let card = &mut running.home_state.find_songs;
            card.phase = Phase::Searching;
            card.looking = looked.first().cloned();
            card.looked = looked;
            card.ended = Ended::Everywhere;
            card.clear();
        }
        self.redraw_settings();
        Ok(())
    }

    /// Ends the search under way, keeping what it found: the card lists it, says how it ended
    /// when it was before it had looked everywhere, and an `sp` waiting for it is told.
    fn end_search(&mut self, ended: Ended) {
        let Some(search) = self.finding.search.take() else { return };
        // Its thread stops at once; the next search waits for it to end.
        self.finding.stopping = search.into_thread();
        let Some(running) = self.running.as_mut() else { return };
        let card = &mut running.home_state.find_songs;
        card.phase = Phase::Found;
        card.looking = None;
        card.ended = ended;
        let (text, data) = listing(card, ended);
        let chosen = card.picks();
        if let Some(job) = self.finding.find_job.take() {
            self.finding.job_data = Some((job, data));
            self.finish_job(Some(job), Ok(text));
        }
        self.redraw_settings();
        // Testing aid: SOFTPRESENTER_CAPTURE_PREFERENCES=find-songs-choose opens the songs of the
        // first source that has some to choose from, with one unticked, for a picture of them.
        if crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").as_deref() == Some("find-songs-choose")
            && let Some(running) = self.running.as_mut()
        {
            let card = &mut running.home_state.find_songs;
            if let Some(at) = card.sources.iter().position(|source| source.can_import() && source.can_choose()) {
                let first: Vec<u64> = card.sources[at].new.iter().copied().take(1).collect();
                card.tick_songs(&first, false);
                card.choosing = Some(find_songs::Choosing::of(at));
            }
        }
        // Testing aid: SOFTPRESENTER_CAPTURE_PREFERENCES=find-songs-import presses Import, with
        // what is ticked, once the search Find started has ended, so a picture can catch the
        // card bringing songs in, and done.
        if ended == Ended::Everywhere
            && !std::mem::replace(&mut self.finding.capture_imported, true)
            && crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").as_deref()
                == Some("find-songs-import")
            && let Err(problem) = self.start_import(chosen, None)
        {
            eprintln!("find-songs-import: {problem}");
        }
    }

    /// Starts bringing in these of the card's sources: read again on a thread of their own, their
    /// songs taken in a slice at a time (see `tick_find_songs`), and then their playlists chosen.
    fn start_import(&mut self, chosen: Vec<Pick>, job: Option<u64>) -> Result<usize, String> {
        if self.quitting.is_some() {
            return Err(crate::bringing::SONGS_AT_QUIT.to_owned());
        }
        if self.finding.importing.is_some() {
            return Err(t("settings.find.importing_already", "Songs are being brought in already.").to_owned());
        }
        let Some(running) = self.running.as_ref() else { return Err("The window isn't open yet.".to_owned()) };
        let card = &running.home_state.find_songs;
        let mut sources: Vec<Source> =
            chosen.iter().filter_map(|pick| card.sources.get(pick.source).cloned()).collect();
        if sources.is_empty() {
            return Err(t("settings.find.none_ticked", "Nothing ticked has songs new to your library.").to_owned());
        }
        // The songs unticked one by one stay out.
        let without = card.without.clone();
        let picked = sources.iter().zip(&chosen).filter(|(_, pick)| pick.songs);
        let mut new: HashSet<u64> =
            picked.flat_map(|(source, _)| source.new.iter().copied()).filter(|song| !without.contains(song)).collect();
        new.extend(chosen.iter().flat_map(|pick| &pick.lists).flat_map(|found| found.new.iter().copied()));
        let bringing = new.len();
        // The songs its playlists name come in whatever is ticked, by their keys there.
        let wanted: Vec<HashSet<String>> = chosen.iter().map(|pick| playlists_in::songs_of(&pick.lists)).collect();
        for (source, wanted) in sources.iter_mut().zip(&wanted) {
            if !source.libraries.out.is_empty() {
                source.libraries.but.clone_from(wanted);
            }
        }
        let with_songs: Vec<bool> = chosen.iter().map(|pick| pick.songs).collect();
        let lists: VecDeque<(usize, playlists_in::Found)> = chosen
            .iter()
            .enumerate()
            .flat_map(|(at, pick)| pick.lists.iter().map(move |found| (at, found.clone())))
            .collect();
        let passed: usize = sources
            .iter()
            .zip(&chosen)
            .zip(&wanted)
            .map(|((source, pick), wanted)| {
                let out = source.new.iter().filter(|song| without.contains(song)).count();
                if pick.songs { source.songs.saturating_sub(out + source.passed_over()) } else { wanted.len() }
            })
            .sum();
        if bringing == 0 && lists.is_empty() {
            return Err(t("settings.find.none_ticked", "Nothing ticked has songs new to your library.").to_owned());
        }
        let (known, compare, bin) = (Known::now(self), self.import_compares_with(), self.import_bin());
        let mut ahead =
            crate::import_ahead::Ahead::new(crate::bible_store::data_dir().as_deref(), self.document_copies.clone());
        let (tx, rx) = channel();
        let waker = self.waker.clone();
        let wake = move || {
            if let Some(waker) = &waker {
                let _ = waker.send_event(crate::AppEvent::FindSongs);
            }
        };
        let reading = sources.clone();
        let slow = find_songs::slow();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        std::thread::Builder::new()
            .name("find songs import".to_owned())
            .spawn(move || {
                // A panic in reading a file (ours, or a library's) ends the import as failed,
                // never the app, and never as if every song had come in.
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ids = compare.iter().map(|(at, song)| (song.id, *at)).collect();
                    let have = crate::load::Lookup::new(compare, bin);
                    // (Of those without words, the ones here already aren't handed over.)
                    let _ = tx.send(Taken::Have(have.keys.clone()));
                    let mut look = find_songs::Wanted { have, ids, without, ..Default::default() };
                    wake();
                    let mut room = crate::import_ahead::Room::here();
                    for (at, source) in reading.iter().enumerate() {
                        let mut out = Vec::new();
                        let until = || stopping.load(Ordering::Relaxed);
                        look.named.clone_from(&wanted[at]);
                        look.only_named = !with_songs[at];
                        let (songs, problems) = find_songs::read_within(source, &until, &mut out, &mut look, &mut room);
                        // Told after each, so that what goes wrong in a later one loses none of it.
                        let no_room = room.said();
                        if !no_room.is_empty() {
                            let _ = tx.send(Taken::NoRoom(no_room));
                        }
                        if until() {
                            break;
                        }
                        let here = (std::mem::take(&mut look.here), std::mem::take(&mut look.by_name));
                        let _ = tx.send(Taken::Here(at, here, std::mem::take(&mut look.there)));
                        if !problems.is_empty() {
                            let _ = tx.send(Taken::Problems(problems));
                        }
                        // (Of a source that only gives playlists, what they miss is theirs to say.)
                        if with_songs[at] && !out.is_empty() {
                            let _ = tx.send(Taken::Out(out));
                        }
                        let ticked = with_songs[at].then_some(&look.without);
                        let mut songs = to_take(source, songs, &look.named, ticked).peekable();
                        while songs.peek().is_some() {
                            let batch: Vec<_> = songs.by_ref().take(if slow.is_zero() { BATCH } else { 1 }).collect();
                            if !slow.is_zero() {
                                std::thread::sleep(slow);
                            }
                            for shown in batch.iter().filter_map(|(read, _)| read.shown.as_ref()) {
                                ahead.document(shown);
                            }
                            let brought = Box::new(ahead.hand_over());
                            if tx.send(Taken::Songs(at, batch, brought)).is_err() {
                                return;
                            }
                            wake();
                        }
                    }
                }));
                let _ = tx.send(if read.is_ok() { Taken::Done } else { Taken::Failed });
                wake();
            })
            .map_err(|e| {
                tf("settings.find.not_started", "Couldn\u{2019}t start looking: {error}", &[("error", &e.to_string())])
            })?;
        crate::applog::event("find", &format!("bringing in {bringing} new songs from {} sources", sources.len()));
        self.finding.importing = Some(Importing {
            rx,
            stop,
            stopped: false,
            out: Vec::new(),
            wordless: Vec::new(),
            names: sources.iter().map(|source| source.name.clone()).collect(),
            known,
            pace: Pace::default(),
            looked: false,
            queue: VecDeque::new(),
            done: crate::Imported::default(),
            came: vec![0; sources.len()],
            left_out: 0,
            by_name: 0,
            brought_at: HashSet::new(),
            twice: 0,
            problems: Vec::new(),
            no_room: Vec::new(),
            expected: passed,
            taken: 0,
            read_all: false,
            failed: false,
            began: Instant::now(),
            gathered: self.gather_import(&sources),
            all_lists: lists.len(),
            only: sources.iter().flat_map(libraries_taken).collect(),
            lists,
            landed: find_songs::Landed::default(),
        });
        self.finding.import_job = job;
        if let Some(running) = self.running.as_mut() {
            let card = &mut running.home_state.find_songs;
            for (at, ticked) in card.ticked.iter_mut().enumerate() {
                *ticked = chosen.iter().any(|pick| pick.source == at);
            }
            card.phase = Phase::Importing;
            card.choosing = None;
            card.bringing = bringing;
            card.progress = 0.0;
            card.problem = None;
        }
        self.redraw_settings();
        Ok(bringing)
    }

    /// What the search said since the last look, and a slice of the import's songs taken in.
    /// Called from the idle loop and when their threads wake the app; returns when it next
    /// wants to be called (soon, while songs are waiting to come in).
    pub(crate) fn tick_find_songs(&mut self) -> Option<Instant> {
        if let Some(search) = self.finding.search.as_ref() {
            let said = search.said();
            let mut ended = None;
            // Testing aid: SOFTPRESENTER_CAPTURE_PREFERENCES=find-songs-stop presses Stop once the
            // search has listed two sources, so a picture can show a search that was stopped.
            let stop_now = crate::testing_aids::capture_var("SOFTPRESENTER_CAPTURE_PREFERENCES").as_deref()
                == Some("find-songs-stop");
            if let Some(running) = self.running.as_mut()
                && !said.is_empty()
            {
                let card = &mut running.home_state.find_songs;
                for found in said {
                    match found {
                        Found::Looking(place) => card.looking = Some(place),
                        Found::Libraries(survey) => card.libraries = survey,
                        Found::Source(source) => card.add(*source),
                        Found::Done(how) => ended = Some(how),
                    }
                }
                if stop_now && ended.is_none() && card.sources.len() >= 2 {
                    ended = Some(Ended::Stopped);
                }
                self.redraw_settings();
            }
            if let Some(ended) = ended {
                self.end_search(ended);
            }
        }
        self.take_in_import_answers();
        // The libraries are saved as a quit begins, and not again.
        if self.quitting.is_some() {
            return None;
        }
        let mut importing = self.finding.importing.take()?;
        loop {
            match importing.rx.try_recv() {
                Ok(Taken::Have(have)) => {
                    importing.known.found(Some(have));
                    importing.looked = true;
                }
                Ok(Taken::Songs(at, songs, brought)) => importing.queue.push_back((at, songs.into(), brought)),
                Ok(Taken::Problems(problems)) => importing.problems.extend(problems),
                Ok(Taken::NoRoom(said)) => importing.no_room = said,
                Ok(Taken::Here(at, (songs, by_name), there)) => {
                    importing.by_name += by_name;
                    importing.landed.there(at, there);
                    importing.left_out += songs;
                    importing.taken += songs;
                }
                Ok(Taken::Out(out)) => importing.out.extend(out),
                Ok(Taken::Done) => importing.read_all = true,
                Ok(Taken::Failed) => (importing.read_all, importing.failed) = (true, true),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                // A thread that ended without saying it had read everything went wrong: what
                // it gave comes in, and the import says it stopped part way.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if !importing.read_all {
                        importing.failed = true;
                    }
                    importing.read_all = true;
                    break;
                }
            }
        }
        // (Not once they are all in: a pass with none to take would put off the playlists' own, every time.)
        if importing.looked && !importing.songs_in() && importing.pace.not_yet().is_none() {
            let Importing {
                known,
                pace,
                queue,
                names,
                done,
                came,
                brought_at,
                twice,
                left_out,
                taken,
                wordless,
                gathered,
                landed: places,
                all_lists,
                ..
            } = &mut importing;
            self.take_slice(pace, |app, until| {
                if !app.keep_up(known, until) {
                    return true;
                }
                let Some((at, songs, brought)) = queue.front_mut() else { return false };
                let at = *at;
                let Some((read, path)) = songs.pop_front() else {
                    queue.pop_front();
                    return !queue.is_empty();
                };
                let library = read.library.clone().or_else(|| names.get(at).cloned());
                let shown = read.shown.as_ref();
                let song_came = Came {
                    lost: shown.map(|shown| import_report::lost(&shown.left_out)).unwrap_or_default(),
                    missing: shown.map(|shown| shown.missing()).unwrap_or_default(),
                    wordless: read.wordless.clone(),
                    ..Came::default()
                };
                let wordless_here =
                    (!read.wordless.is_empty()).then(|| (read.song.title.clone(), read.wordless.clone()));
                let (key, hash) = (read.key.clone(), read.hash);
                let (before, landed, not_copied) = (done.titles.len(), done.landed.len(), done.not_copied);
                app.take_song(
                    read.song,
                    &path,
                    &library,
                    crate::read_import_layout(read.shown.as_ref(), read.as_written),
                    &read.other_keys,
                    crate::IntoLibrary { chosen: None, shown: None, only_new: true },
                    (&mut known.have, &mut known.ids),
                    brought,
                    done,
                );
                known.come(app);
                // Where it landed tells a song that came in now (from another source, or earlier
                // in this one) from one the library had before.
                let at_now = done.landed.get(landed).copied();
                if let Some(index) = at_now.filter(|_| *all_lists > 0) {
                    places.came(at, key, hash, index);
                }
                if done.titles.len() > before {
                    came[at] += 1;
                    brought_at.extend(at_now);
                    wordless.extend(wordless_here);
                    if let Some(index) = at_now {
                        let song_came = Came { not_copied: done.not_copied - not_copied, ..song_came };
                        app.gather_song(gathered, index, library.as_ref(), song_came);
                    }
                } else if at_now.is_some_and(|index| brought_at.contains(&index)) {
                    *twice += 1;
                } else {
                    *left_out += 1;
                }
                *taken += 1;
                true
            });
        }
        // Its songs didn't all come: no playlist is made that would miss them.
        let lists_to_come = !importing.lists.is_empty() && !importing.failed;
        if importing.songs_in() && lists_to_come && importing.pace.not_yet().is_none() {
            self.take_lists(&mut importing);
        }
        if importing.songs_in() && (importing.lists.is_empty() || importing.failed) {
            self.finish_import(importing);
            return None;
        }
        let progress = importing.taken as f32 / importing.expected.max(1) as f32;
        if let Some(running) = self.running.as_mut() {
            running.home_state.find_songs.progress = progress.min(1.0);
            running.home_window.request_redraw();
        }
        self.redraw_settings();
        let (busy, due) = (!importing.queue.is_empty() || importing.songs_in(), importing.pace.not_yet());
        self.finding.importing = Some(importing);
        busy.then(|| due.unwrap_or_else(|| Instant::now() + Duration::from_millis(4)))
    }

    /// Makes a slice of the import's playlists, of the songs that are in now.
    fn take_lists(&mut self, importing: &mut Importing) {
        let Importing { pace, lists, landed, gathered, all_lists, .. } = importing;
        let more = self.take_slice(pace, |app, _| {
            let Some((source, found)) = lists.pop_front() else { return false };
            let at = *all_lists - lists.len();
            app.take_list(&found, at, gathered, |key| landed.place(source, key));
            !lists.is_empty()
        });
        // The playlists are saved whole: once, when the last is in.
        if !more && let Some(running) = self.running.as_mut() {
            running.home_state.services.changed = true;
            running.home_window.request_redraw();
        }
    }

    /// What an import of found songs that isn't done takes songs from.
    pub(crate) fn find_import_names(&self) -> Option<String> {
        self.finding.importing.as_ref().map(|importing| importing.names.join(", "))
    }

    /// Stops the import under way: the songs in stay in, and no more come. An `sp` waiting for one
    /// that a quit (`quits`) cuts short is told that. Gives what a quit says at the next start of one
    /// that wasn't whole.
    pub(crate) fn stop_import(&mut self, quits: bool) -> Option<String> {
        let mut importing = self.finding.importing.take()?;
        importing.stop.store(true, Ordering::Relaxed);
        importing.stopped = !(importing.songs_in() && importing.lists.is_empty());
        if importing.lists.len() < importing.all_lists
            && let Some(running) = self.running.as_mut()
        {
            running.home_state.services.changed = true;
        }
        let rest = importing.stopped.then(|| {
            let songs = (importing.taken, importing.expected.max(importing.taken));
            let name = importing.names.join(", ");
            match importing.lists_made() {
                (_, 0) => crate::coming_in::part_in(&name, songs.0, songs.1),
                lists => crate::coming_in::part_in_with_lists(&name, songs, lists),
            }
        });
        if quits && importing.stopped {
            let came = importing.done.titles.len();
            let job = self.finding.import_job.take();
            let said = quit_words(came, importing.songs_in(), importing.lists_made());
            self.finish_job(job, Err(said));
        }
        self.finish_import(importing);
        rest
    }

    /// The import has taken in every song: the card and a notice say what came in, from where,
    /// and how many were left out, and an `sp` waiting for it is told.
    fn finish_import(&mut self, mut importing: Importing) {
        find_songs::tell_first(&mut importing.problems, std::mem::take(&mut importing.no_room));
        let brought = Brought {
            came: importing.done.titles.len(),
            from: importing.names.iter().cloned().zip(importing.came.iter().copied()).collect(),
            left_out: importing.left_out,
            by_name: importing.by_name,
            twice: importing.twice,
            failed: importing.failed,
            stopped: importing.stopped,
            out: importing.out,
            wordless: importing.wordless,
            lists: importing.all_lists - importing.lists.len(),
            lists_out: importing.lists.len(),
        };
        crate::applog::event(
            "find",
            &format!(
                "brought in {} songs and {} playlists from {} sources ({} in the library already, {} found twice, {} could not come) in {} ms{}{}",
                brought.came,
                brought.lists,
                brought.from.len(),
                brought.left_out,
                brought.twice,
                // How many, never which: the log says no song's title or words here.
                brought.out.len(),
                importing.began.elapsed().as_millis(),
                if brought.stopped { " (stopped)" } else { "" },
                if brought.failed { " (the reading thread went wrong)" } else { "" }
            ),
        );
        // Nor of its files, which are called as their songs are: the report names them.
        let logged = format!("an import of songs found ended: {} came in", brought.came);
        let unread = format!("{} files not imported, or read with a caution", importing.problems.len());
        // What the song documents of pictures brought in came without (a picture not on this
        // computer, a live camera), said after what came in.
        let mut said = find_songs::brought_words(&brought).concat();
        for note in &importing.done.notes {
            said.push(' ');
            said.push_str(note);
        }
        let english = crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut said = find_songs::brought_words(&brought).concat();
            if !importing.only.is_empty() {
                said.push_str(&format!(" Libraries taken: {}.", importing.only.join(", ")));
            }
            for (title, why) in &brought.out {
                said.push_str(&format!("\n  {title}  \u{2014}  {}", crate::load::song_pair::no_words(*why)));
            }
            said
        });
        let job = self.finding.import_job.take();
        self.finish_job(job, Ok(english));
        let media = (importing.done.pictures, importing.done.videos);
        let something = brought.came > 0 || brought.lists > 0;
        let report = self.end_gathering(importing.gathered, &brought, &importing.problems, media).filter(|_| something);
        if let Some(running) = self.running.as_mut() {
            let state = &mut running.home_state;
            if importing.pace.unsaved {
                state.libraries_changed = true;
            }
            state.notices.imported(
                crate::notices::Kind::Info,
                said,
                &importing.done.as_written,
                report,
                Vec::new(),
                Some(&logged),
            );
            let trouble = find_songs::problems_words(&importing.problems);
            if let Some(trouble) = &trouble {
                state.notices.trouble_logged_as(trouble.clone(), &unread);
            }
            // The same words for the setup's Ready, which a first start's backdrop keeps the
            // notices from showing.
            state.find_songs.import_ended(brought.failed, trouble.as_deref());
            let card = &mut state.find_songs;
            card.phase = Phase::Done;
            card.progress = 1.0;
            card.brought = Some(brought);
            running.home_window.request_redraw();
        }
        self.redraw_settings();
    }

    /// Carries out what the card asked: Find, Stop, Choose a Folder… (or Search Another Folder…)
    /// and Import. Called after drawing the operator’s window, where Settings and setup can both ask.
    pub(crate) fn handle_find_songs(&mut self) {
        self.read_last_import();
        let Some(running) = self.running.as_mut() else { return };
        let asks = std::mem::take(&mut running.home_state.find_songs.asks);
        for ask in asks {
            let importing = ask == Ask::Import;
            let result = match ask {
                Ask::Find => self.start_find(None),
                Ask::Stop => {
                    self.end_search(Ended::Stopped);
                    self.stop_import(false);
                    Ok(())
                }
                Ask::AnotherFolder => {
                    // The system's own window for choosing a folder, as the app's others are.
                    let chosen = rfd::FileDialog::new()
                        .set_title(t("notices.dialog.find_folder", "Look in one more folder"))
                        .pick_folder();
                    match chosen {
                        Some(folder) => self.add_find_folder(folder),
                        None => Ok(()),
                    }
                }
                Ask::Import => {
                    let chosen = self.running.as_ref().map(|r| r.home_state.find_songs.picks()).unwrap_or_default();
                    self.start_import(chosen, None).map(|_| ())
                }
                Ask::TakeBack(report) => self.start_taking_back(Which::Id(report), None),
            };
            if let Err(problem) = result
                && let Some(running) = self.running.as_mut()
            {
                // Songs that couldn't start coming in are said on the setup's Ready too.
                if importing {
                    running.home_state.find_songs.import_refused(&problem);
                }
                running.home_state.notices.trouble(problem);
            }
        }
    }

    /// Adds a folder to where it looks. Before a search, it joins the line's sentence; after one,
    /// a search starts again at once, so what the card says it looked in stays true.
    fn add_find_folder(&mut self, folder: PathBuf) -> Result<(), String> {
        let Some(running) = self.running.as_mut() else { return Ok(()) };
        let card = &mut running.home_state.find_songs;
        if !card.added.contains(&folder) {
            card.added.push(folder);
        }
        let again = matches!(card.phase, Phase::Found | Phase::Done);
        self.redraw_settings();
        if again { self.start_find(None) } else { Ok(()) }
    }

    /// `songs find [--in FOLDER]…`: looks for songbooks, libraries and song files, as the
    /// window's Find does (a job: `sp` waits for it, and lists what was found, numbered).
    /// `songs find --import N…|NAME`: brings in the new songs of those numbered in the last
    /// search's list (or the one named), as the window's Import does (a job too).
    /// `songs find --report [N] [--names]`: the report of the last import (or the one N back), and
    /// `songs find --undo [N]`: takes that import back, as Undo Import does (jobs too).
    pub(crate) fn ctl_songs_find(&mut self, args: &[String]) -> Result<Reply, String> {
        self.only_at_the_computer(crate::remote::policy::AtComputer::FindSongs)?;
        const USAGE: &str = "songs find [--in FOLDER]…   |   songs find --import N…|NAME [--library NAME…] [--playlists]   |   songs find --report [N] [--names]   |   songs find --undo [N]";
        if let Some(reply) = self.ctl_import_report(args.get(2..).unwrap_or_default(), USAGE) {
            return reply;
        }
        let mut folders = Vec::new();
        let mut picked: Option<Vec<String>> = None;
        let mut with_lists = false;
        let mut libraries: Vec<Vec<String>> = Vec::new();
        let mut words = args.iter().skip(2).peekable();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--in" => folders.push(PathBuf::from(words.next().ok_or(USAGE)?)),
                "--import" => {
                    let mut named = Vec::new();
                    while let Some(next) = words.next_if(|next| !next.starts_with("--")) {
                        named.push(next.clone());
                    }
                    if named.is_empty() {
                        return Err(USAGE.to_owned());
                    }
                    picked = Some(named);
                }
                "--library" if picked.is_some() => {
                    let mut named = Vec::new();
                    while let Some(next) = words.next_if(|next| !next.starts_with("--")) {
                        named.push(next.clone());
                    }
                    if named.is_empty() {
                        return Err(USAGE.to_owned());
                    }
                    libraries.push(named);
                }
                "--playlists" if picked.is_some() => with_lists = true,
                _ => return Err(USAGE.to_owned()),
            }
        }
        if self.running.is_none() {
            return Err("The window isn't open yet.".to_owned());
        }
        if let Some(picked) = picked {
            if !folders.is_empty() {
                return Err("--import picks from the last search's list: run sp songs find --in FOLDER first, then sp songs find --import N.".to_owned());
            }
            let chosen = self.pick_found(&picked, with_lists)?;
            let took = self.take_only_libraries(&chosen, &libraries)?;
            let job = self.start_job();
            match self.start_import(chosen, Some(job)) {
                Ok(bringing) => {
                    let mut data = serde_json::json!({ "wait": true, "new": bringing });
                    let mut from = String::new();
                    if let Some((_, names, _)) = &took {
                        from = format!(" from {}", names.join(", "));
                        data["libraries"] = serde_json::json!(names);
                    }
                    Ok(Reply::with(format!("Bringing in {bringing} new songs{from}\u{2026}"), data))
                }
                Err(problem) => {
                    self.jobs.retain(|(have, _)| *have != job);
                    self.last_job = None;
                    // The window's ticks are as they were.
                    if let (Some(running), Some((at, _, before))) = (self.running.as_mut(), took) {
                        running.home_state.find_songs.put_back(at, before);
                    }
                    Err(problem)
                }
            }
        } else {
            for folder in &folders {
                if !folder.is_dir() {
                    return Err(format!("There is no folder {}.", folder.display()));
                }
            }
            if let Some(running) = self.running.as_mut() {
                let card = &mut running.home_state.find_songs;
                for folder in folders {
                    if !card.added.contains(&folder) {
                        card.added.push(folder);
                    }
                }
            }
            let job = self.start_job();
            if let Err(problem) = self.start_find(Some(job)) {
                self.jobs.retain(|(have, _)| *have != job);
                self.last_job = None;
                return Err(problem);
            }
            Ok(Reply::with("Looking for songs\u{2026}", serde_json::json!({ "wait": true })))
        }
    }

    /// `--report [N] [--names]` and `--undo [N]` of `songs find`; `None` for its other shapes.
    fn ctl_import_report(&mut self, rest: &[String], usage: &str) -> Option<Result<Reply, String>> {
        let (first, more) = rest.split_first()?;
        let undo = first == "--undo";
        if !undo && first != "--report" {
            return None;
        }
        let (mut number, mut names) = (None, false);
        for word in more {
            match word.parse::<usize>() {
                Ok(n) if n > 0 && number.is_none() => number = Some(n),
                _ if word == "--names" && !undo => names = true,
                _ => return Some(Err(usage.to_owned())),
            }
        }
        if self.running.is_none() {
            return Some(Err("The window isn't open yet.".to_owned()));
        }
        let number = number.unwrap_or(1);
        let job = self.start_job();
        let started = if undo {
            self.start_taking_back(Which::Number(number), Some(job))
        } else {
            self.say_import_report(number, names, job)
        };
        Some(match started {
            Ok(()) => {
                let said = if undo { "Taking the import back\u{2026}" } else { "Reading the report\u{2026}" };
                Ok(Reply::with(said, serde_json::json!({ "wait": true })))
            }
            Err(problem) => {
                self.jobs.retain(|(have, _)| *have != job);
                self.last_job = None;
                Err(problem)
            }
        })
    }

    /// The places in the last search's list of the sources picked, by their numbers or one by
    /// its name; each must have something new, or playlists when those come too (`with_lists`: all
    /// of theirs).
    fn pick_found(&self, picked: &[String], with_lists: bool) -> Result<Vec<Pick>, String> {
        let card = &self.running.as_ref().ok_or("The window isn't open yet.")?.home_state.find_songs;
        match card.phase {
            Phase::Searching => {
                return Err("Still looking: sp songs find --import N once the search has ended.".to_owned());
            }
            Phase::Importing => return Err("Songs are being brought in already.".to_owned()),
            Phase::Before | Phase::Done => {
                return Err("Find first: sp songs find lists what there is, numbered.".to_owned());
            }
            Phase::Found => {}
        }
        let names: Vec<String> = card.sources.iter().map(|source| find_songs::row_words(source).0).collect();
        let places: Vec<usize> = if picked.iter().all(|word| word.parse::<usize>().is_ok()) {
            picked
                .iter()
                .map(|word| {
                    let n: usize = word.parse().unwrap_or(0);
                    (1..=card.sources.len()).contains(&n).then(|| n - 1).ok_or_else(|| {
                        format!("There is no {n} in the list; sp songs find lists {} of them.", card.sources.len())
                    })
                })
                .collect::<Result<_, _>>()?
        } else {
            vec![crate::control::find("songbook or library", &names, &picked.join(" "))?]
        };
        for at in &places {
            let source = &card.sources[*at];
            if let Some(why) = &source.why {
                return Err(format!("{} couldn't be read: {}", names[*at], why.english()));
            }
            if !source.can_import() && !(with_lists && !source.playlists.is_empty()) {
                return Err(nothing_new(&names[*at], source));
            }
        }
        let mut places = places;
        places.dedup();
        let lists = |at: usize| if with_lists { card.sources[at].playlists.clone() } else { Vec::new() };
        Ok(places.into_iter().map(|source| Pick { source, songs: true, lists: lists(source) }).collect())
    }

    /// Of the one source picked, only the libraries named come (all with none named). Gives the
    /// source, those libraries' names, and the ticks before, for an import that can't start.
    fn take_only_libraries(
        &mut self,
        chosen: &[Pick],
        named: &[Vec<String>],
    ) -> Result<Option<(usize, Vec<String>, find_songs::Ticks)>, String> {
        if named.is_empty() {
            return Ok(None);
        }
        let [Pick { source: at, .. }] = chosen else {
            return Err("--library names libraries in one source: give one number to --import.".to_owned());
        };
        let card = &mut self.running.as_mut().ok_or("The window isn't open yet.")?.home_state.find_songs;
        take_only(card, *at, named).map(|(names, before)| Some((*at, names, before)))
    }
}

/// Leaves out every library of a source but those `named`, the words after one `--library` or more.
/// Gives the names of those that come, and the ticks before.
fn take_only(
    card: &mut find_songs::Card,
    at: usize,
    named: &[Vec<String>],
) -> Result<(Vec<String>, find_songs::Ticks), String> {
    let source = &card.sources[at];
    let names: Vec<Arc<str>> = source.library_counts().into_iter().map(|(name, _)| name).collect();
    if names.is_empty() {
        return Err(format!("{} is one library: leave --library out.", source.name));
    }
    let mut come = HashSet::new();
    for words in named {
        come.extend(libraries_called(&names, words)?);
    }
    let before = card.ticks(at);
    let (come, out): (Vec<_>, Vec<_>) = names.into_iter().enumerate().partition(|(n, _)| come.contains(n));
    card.leave_only(at, &out.into_iter().map(|(_, name)| name).collect());
    Ok((come.into_iter().map(|(_, name)| name.to_string()).collect(), before))
}

/// The libraries these words name: one by all of them together, or else one by each. By whole names
/// only, whatever their capitals: a part of a name would bring an old copy in beside the library asked
/// for.
fn libraries_called(names: &[Arc<str>], words: &[String]) -> Result<Vec<usize>, String> {
    let called = |typed: &str| -> Vec<usize> {
        let typed = typed.trim();
        // As it is written first: two may differ only in their capitals.
        if let Some(one) = names.iter().position(|name| name.trim() == typed) {
            return vec![one];
        }
        let typed = typed.to_lowercase();
        (0..names.len()).filter(|n| names[*n].trim().to_lowercase() == typed).collect()
    };
    let one = |typed: &str| -> Result<usize, String> {
        let (code, text) = match called(typed).as_slice() {
            [one] => return Ok(*one),
            [] => (Code::NotFound, format!("There is no library called \u{201c}{typed}\u{201d} there.")),
            _ => (
                Code::Ambiguous,
                format!("Several libraries there are called \u{201c}{typed}\u{201d}: type one's capitals as they are."),
            ),
        };
        let text = format!("{text} There are: {}.", names.join(", "));
        crate::control::note_refusal(&text, code, serde_json::json!({ "param": "library" }));
        Err(text)
    };
    let together = words.join(" ");
    if words.len() > 1 && called(&together).is_empty() {
        words.iter().map(|word| one(word)).collect()
    } else {
        Ok(vec![one(&together)?])
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::PathBuf;

    use super::{libraries_taken, quit_words, take_only, to_take};
    use crate::find_songs::tests::two_libraries;

    #[test]
    fn a_library_is_named_whole_and_never_brings_another_with_it() {
        let named = |words: &[&str]| vec![words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>()];
        let take = |words: &[&str]| {
            let mut card = two_libraries();
            let took = take_only(&mut card, 0, &named(words)).map(|(names, _)| names);
            // The reply names what the import takes; a name refused changes no tick.
            let left = libraries_taken(&card.sources[0]);
            assert!(took.as_ref().map_or(left.is_empty(), |names| names.len() == 2 || *names == left), "{took:?}");
            took
        };
        assert_eq!(take(&["main"]).unwrap(), ["Main"]);
        assert_eq!(take(&["Old copy"]).unwrap(), ["Old copy"]);
        // Two words without quotes are one name first, then a name each.
        assert_eq!(take(&["old", "copy"]).unwrap(), ["Old copy"]);
        assert_eq!(take(&["Old copy", "Main"]).unwrap(), ["Main", "Old copy"]);
        for wrong in [&["Old"][..], &["Mai"], &["Youth"], &["Main", "old", "copy"], &[" "]] {
            let why = take(wrong).unwrap_err();
            assert!(why.ends_with("There are: Main, Old copy."), "{wrong:?}: {why}");
        }
        // Alike but for the capitals: only as it is written.
        let mut card = two_libraries();
        card.sources[0].listed.iter_mut().filter(|song| song.library.as_deref() == Some("Old copy")).for_each(|song| {
            song.library = Some("MAIN".into());
        });
        assert!(take_only(&mut card, 0, &named(&["main"])).unwrap_err().starts_with("Several libraries"));
        assert_eq!(take_only(&mut card, 0, &named(&["MAIN"])).unwrap().0, ["MAIN"]);
    }

    /// The first of two songs alike is the one that comes in, so where it comes from is the order.
    #[test]
    fn a_song_in_a_library_left_out_too_comes_from_the_one_that_comes_in_either_order() {
        let mut card = two_libraries();
        card.leave_library(0, "Old copy", true);
        let source = &card.sources[0];
        let read = |library: &str, title: &str| {
            let song = sp_model::parse_song_text(title, "[Verse 1]\nA light on the water");
            let read = crate::load::ImportedFile {
                library: Some(library.to_owned()),
                key: Some(format!("{library}/{title}")),
                ..crate::load::ImportedFile::words(song)
            };
            (read, PathBuf::from("Church"))
        };
        let hash = |(read, path): &crate::find_songs::ReadSong| {
            let song = crate::load::as_imported(read.song.clone(), path);
            crate::find_songs::key_hash(&crate::load::import_key(&song, &read.files()))
        };
        let wanted = HashSet::from(["Old copy/Harbour".to_owned()]);
        let came = |songs: Vec<_>, without: Option<&HashSet<u64>>| -> Vec<String> {
            let mut have = HashSet::new();
            let first = to_take(source, songs, &wanted, without).filter(|read| have.insert(hash(read)));
            first.map(|(read, _)| read.key.unwrap()).collect()
        };
        let both = || [read("Main", "Harbour"), read("Old copy", "Harbour")];
        let [main, old] = both();
        let unticked = HashSet::from([hash(&main)]);
        assert_eq!(hash(&main), hash(&old), "one song");
        for turned in [false, true] {
            let songs = || {
                let mut songs = Vec::from(both());
                if turned {
                    songs.reverse();
                }
                songs
            };
            assert_eq!(came(songs(), Some(&HashSet::new())), ["Main/Harbour"]);
            // Unticked in Main, or with Main's songs not coming, it is the playlist that brings it.
            assert_eq!(came(songs(), Some(&unticked)), ["Old copy/Harbour"]);
            assert_eq!(came(songs(), None), ["Old copy/Harbour"]);
        }
    }

    #[test]
    fn a_refused_import_leaves_the_ticks_as_they_were() {
        let mut card = two_libraries();
        card.tick_songs(&[2, 3], false);
        card.leave_library(0, "Main", true);
        let ticks = |card: &crate::find_songs::Card| (card.sources[0].libraries.out.clone(), card.without.clone());
        let before = ticks(&card);
        assert_eq!((before.0.len(), before.1.len()), (1, 2));
        let (_, was) = take_only(&mut card, 0, &[vec!["Main".to_owned()]]).unwrap();
        assert_ne!(ticks(&card), before, "Main comes, with every song it has");
        card.put_back(0, was);
        assert_eq!(ticks(&card), before);
    }

    #[test]
    fn a_quit_says_what_of_an_import_is_missing() {
        assert_eq!(quit_words(7, false, (0, 0)), "SoftPresenter is quitting: 7 songs came in, and the rest didn't.");
        assert_eq!(
            quit_words(500, true, (1, 3)),
            "SoftPresenter is quitting: 500 songs came in; 1 of 3 playlists were made."
        );
        crate::i18n::with_language(crate::i18n::Language::English, || {
            assert_eq!(
                crate::coming_in::part_in_with_lists("Church", (500, 500), (1, 3)),
                "Church (500 of 500 songs and 1 of 3 playlists are in)"
            );
        });
    }
}
