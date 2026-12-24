//! The app's side of an import's report (`import_report`): what is noted as the songs of Settings ›
//! Song files › Find songs on this computer come in, the report kept when it has ended and read
//! again for the window and `sp songs find --report`, and the import taken back.
//!
//! An import is a step of the app's one Undo (`Added::Whole`), so Undo right after it, Undo Import
//! on the card and `sp songs find --undo` take the same songs away, the same way: those nobody
//! touched since, never one on the screens ([`Whole::judge`]). The last two work after a restart
//! too, when the history has gone: which songs are still as they came is then told from their
//! files, on a thread of its own, as a library may have thousands. No name of a song goes into the
//! log from here.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use sp_model::{Presentation, Uuid};

use crate::file_import::Added;
use crate::find_songs::{Brought, Source};
use crate::i18n::{Language, t, with_language};
use crate::import_report::{self, Came, Replaced, Report, Stayed, Stays, Went, Whole, WholeSong};
use crate::playlists_in::{self, CameList, Found};
use crate::put_song::{Change, Kind};
use crate::removed::Gone;
use crate::service::Item;

/// What was read of the reports kept, for the app to go on with.
pub(crate) enum Answer {
    /// The newest report, for the card.
    Card(Option<Report>),
    /// The report `sp songs find --report` asked for, and how many are kept.
    Say { job: u64, number: usize, names: bool, report: Option<Report>, kept: usize },
    /// The report See Songs asked for, for its window.
    See(Option<Report>),
    /// The import to take back, its songs looked at.
    Back { job: Option<u64>, looked: Result<Looked, String> },
}

/// An import about to be taken back: its songs that are in the library, and those whose file isn't
/// as the import wrote it.
pub(crate) struct Looked {
    report: Report,
    songs: Vec<WholeSong>,
    changed: HashSet<usize>,
}

/// Which of the reports kept: its place, 1 the newest, or its id.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Which {
    Number(usize),
    Id(Uuid),
}

/// What an import under way notes for its report.
pub(crate) struct Gathered {
    /// The report's id, which its playlists are marked with.
    id: Uuid,
    /// The libraries there were before it.
    before: HashSet<Uuid>,
    came: Vec<Came>,
    songs: Vec<WholeSong>,
    replaced: Vec<Replaced>,
    /// What was said of its sources as a whole.
    said: Vec<String>,
    lists: Vec<CameList>,
    /// What else they had that doesn't come ([`Report::behind`]).
    behind: Vec<(String, usize, Vec<String>)>,
    /// The prints of the songs' files, worked out on the library writer's thread as each is
    /// written.
    print: Sender<(Uuid, String)>,
    prints: Receiver<(Uuid, String)>,
}

impl Gathered {
    /// Notes a song of the library's that got the import's version.
    pub(crate) fn went_over(&mut self, at: usize, was: Arc<Presentation>, now: Arc<Presentation>) {
        self.replaced.push(Replaced { at, was, now });
    }

    /// Notes what there is to say of it, a sentence each.
    pub(crate) fn say(&mut self, said: impl IntoIterator<Item = String>) {
        self.said.extend(said);
    }

    /// Puts a playlist that came with the songs (a pack's own) after the others, with the import's
    /// mark. What it is called here.
    pub(crate) fn put_list(
        &mut self,
        services: &mut crate::service::Services,
        list: crate::service::Service,
    ) -> String {
        let key = format!("{}/{}/", self.id, self.lists.len());
        let mut came = CameList { key, name: list.name.clone(), was: list.name.clone(), ..CameList::default() };
        playlists_in::put(services, list, &mut came);
        services.changed = true;
        let name = came.name.clone();
        self.lists.push(came);
        name
    }

    pub(crate) fn has_lists(&self) -> bool {
        !self.lists.is_empty()
    }
}

/// The songs of the library as the look through an import's songs needs them: each one's place,
/// the song and its file, by its id.
type InLibrary = HashMap<Uuid, (usize, Arc<Presentation>, PathBuf)>;

/// Whether a song's file is byte for byte what the import wrote, by its `print`, and holds the song
/// the app has: a newer version of the app may write that song in other bytes.
fn as_it_came(file: &Path, was: &Presentation, print: &str) -> bool {
    let as_written = sp_model::to_library_json(was);
    // No more of it is read than the song may take.
    let most = 2 * as_written.len() as u64 + 64 * 1024;
    if !std::fs::metadata(file).is_ok_and(|meta| meta.len() <= most) {
        return false;
    }
    let Ok(bytes) = std::fs::read(file) else { return false };
    let holds_it = || {
        let text = std::str::from_utf8(&bytes).ok()?;
        sp_model::from_library_json(text).ok().map(|(song, _)| song == *was)
    };
    import_report::print_of(&bytes) == print && (bytes == as_written.as_bytes() || holds_it() == Some(true))
}

/// Looks up the report and through its songs: which are still [`as_it_came`]. Reads the disk.
fn look(folder: &Path, which: Which, mut library: InLibrary) -> Result<Looked, String> {
    let (report, kept) = match which {
        Which::Number(number) => import_report::at(folder, number),
        Which::Id(id) => (import_report::by_id(folder, id), 0),
    };
    let report = report.ok_or_else(|| match which {
        Which::Number(number) if kept > 0 => format!("There is no import {number}: {kept} are kept, 1 the newest."),
        _ => t("settings.import_report.none", "There is no import to take back.").to_owned(),
    })?;
    let (mut songs, mut changed) = (Vec::new(), HashSet::new());
    for came in &report.songs {
        let Some((at, was, file)) = library.remove(&came.id) else { continue };
        let same = as_it_came(&file, &was, &came.print);
        if !same {
            changed.insert(at);
        }
        songs.push(WholeSong { at, was, print: if same { came.print.clone() } else { String::new() } });
    }
    Ok(Looked { report, songs, changed })
}

fn no_folder() -> String {
    t("notices.no_library_folder", "Could not find the library folder.").to_owned()
}

/// Said when looking through an import's songs went wrong.
fn went_wrong() -> String {
    t("settings.import_report.went_wrong", "Something went wrong, so the import was not taken back.").to_owned()
}

/// `body` in the words its answer is for: English for `sp`, else the window's language.
fn for_whom<R>(job: Option<u64>, body: impl FnOnce() -> R) -> R {
    if job.is_some() { with_language(Language::English, body) } else { body() }
}

/// Where a song an import's playlist names is, unless it was deleted while the import went on.
fn still_here(at: Option<usize>, removed: &[usize]) -> Option<usize> {
    at.filter(|at| !removed.contains(at))
}

impl crate::App {
    /// An import starts: what its report needs of the library before it.
    pub(crate) fn gather_import(&self, sources: &[Source]) -> Gathered {
        let (print, prints) = channel();
        let libraries = self.running.iter().flat_map(|running| &running.home_state.libraries);
        let left = sources.iter().flat_map(|source| &source.left);
        Gathered {
            id: Uuid::new_v4(),
            before: libraries.map(|library| library.id).collect(),
            came: Vec::new(),
            songs: Vec::new(),
            replaced: Vec::new(),
            said: sources
                .iter()
                .flat_map(|source| source.said.iter().map(move |said| (source, crate::load::said_words(said))))
                .map(|(source, said)| format!("{}: {said}.", source.name))
                .collect(),
            lists: Vec::new(),
            behind: left.map(|left| (left.kind.name().to_owned(), left.count, left.names.clone())).collect(),
            print,
            prints,
        }
    }

    /// Makes a playlist of one chosen, the import's `at`th, of the songs that are in the library
    /// now: `place` says where a song is by its key there. Notes it for the report.
    pub(crate) fn take_list(
        &mut self,
        found: &Found,
        at: usize,
        gathered: &mut Gathered,
        place: impl Fn(&str) -> Option<usize>,
    ) {
        let Some(running) = self.running.as_mut() else { return };
        let (songs, state) = (self.show.presentations(), &mut running.home_state);
        let song = |key: &str| {
            let at = still_here(place(key), &state.removed_songs)?;
            Some(Item::song(state.song_keys.get(at)?.clone(), songs.get(at)?.title.clone()))
        };
        let (list, mut came) = playlists_in::made(&found.list, playlists_in::mark(gathered.id, at, &found.list), song);
        playlists_in::put(&mut state.services, list, &mut came);
        gathered.lists.push(came);
    }

    /// Notes a song that came in now, at this place among the app's songs, into the library of this
    /// name (or the one `came` names); `came` says what it came without.
    pub(crate) fn gather_song(&self, gathered: &mut Gathered, at: usize, library: Option<&String>, came: Came) {
        let Some(song) = self.show.presentations().get(at).cloned() else { return };
        let mut libraries = self.running.iter().flat_map(|running| &running.home_state.libraries);
        gathered.came.push(Came {
            id: song.id,
            title: song.title.clone(),
            library: library
                .and_then(|name| libraries.find(|have| have.name == *name))
                .map(|have| have.id)
                .or(came.library),
            check: song.slides().filter(|(_, slide)| slide.check.is_some()).count(),
            ..came
        });
        let (print, was) = (gathered.print.clone(), song.clone());
        self.writer.then(Vec::new(), move || {
            let _ = print.send((was.id, import_report::print_of(sp_model::to_library_json(&was).as_bytes())));
            Ok(())
        });
        gathered.songs.push(WholeSong { at, was: song, print: String::new() });
    }

    /// The import has ended: its report is kept and shown on the card, and it is a step to undo when
    /// songs came in. Gives the report's id, if there was anything to report.
    pub(crate) fn end_gathering(
        &mut self,
        gathered: Gathered,
        brought: &Brought,
        problems: &[String],
        (pictures, videos): (usize, usize),
    ) -> Option<Uuid> {
        let Gathered { id, before, came, songs, replaced, said, lists, behind, print, prints } = gathered;
        drop(print);
        let nothing_wrong = brought.out.is_empty() && problems.is_empty() && !brought.failed && !brought.stopped;
        if came.is_empty() && lists.is_empty() && replaced.is_empty() && nothing_wrong {
            return None;
        }
        // Later than the one before it, by which they are kept in order: two may end in one second.
        let now = crate::when::unix_now();
        let last = self.running.as_ref().and_then(|running| running.home_state.find_songs.last.report.as_ref());
        let when =
            last.map(|last| last.when).filter(|last| (now..now + 60).contains(last)).map_or(now, |last| last + 1);
        let used: HashSet<Uuid> = came.iter().filter_map(|song| song.library).collect();
        let libraries = self.running.iter().flat_map(|running| &running.home_state.libraries);
        let report = Report {
            id,
            when,
            from: brought.from.clone(),
            here: brought.left_out,
            by_name: brought.by_name,
            twice: brought.twice,
            stopped: brought.stopped,
            failed: brought.failed,
            songs: came,
            replaced: replaced.iter().map(|song| (song.now.id, song.now.title.clone())).collect(),
            out: brought
                .out
                .iter()
                .map(|(title, why)| (title.clone(), import_report::why_id(*why).to_owned()))
                .collect(),
            problems: problems.to_vec(),
            said,
            made: libraries
                .filter(|library| used.contains(&library.id) && !before.contains(&library.id))
                .map(|library| (library.id, library.name.clone()))
                .collect(),
            pictures,
            videos,
            lists,
            lists_out: brought.lists_out,
            behind,
            ..Report::default()
        };
        self.keep_removed();
        if let Some(running) = self.running.as_mut() {
            if !songs.is_empty() || !report.lists.is_empty() || !replaced.is_empty() {
                let whole = Whole { replaced, ..Whole::of(&report, songs, &running.home_state) };
                self.history.remember_removed(crate::removed::Removed::Import(Box::new(
                    crate::file_import::Added::Whole(whole),
                )));
            }
            running.home_state.find_songs.last.set(Some(report.clone()));
        }
        let folder = import_report::folder()?;
        let save = import_report::to_save(&folder, report, move |report| {
            let mut prints: HashMap<Uuid, String> = prints.try_iter().collect();
            for song in &mut report.songs {
                song.print = prints.remove(&song.id).unwrap_or_default();
            }
        });
        self.write_import_report(save);
        Some(id)
    }

    /// Hands an import's report to the library's writer; one that can't be written is tried again
    /// (`App::save_again`).
    pub(crate) fn write_import_report(&self, save: crate::writer::Save) {
        let file = save.path.clone();
        self.writer.write(save);
        self.writer.then(Vec::new(), move || {
            import_report::after_save(&file);
            Ok(())
        });
    }

    /// See Songs, in the notice that an import is in: its window opens once its report is read.
    pub(crate) fn see_songs_in(&mut self, report: Uuid) {
        let Some(folder) = import_report::folder() else { return };
        self.read_import_report(move || Answer::See(import_report::by_id(&folder, report)));
    }

    /// See Songs in the notice of songs imported by hand, which leave no report.
    pub(crate) fn see_songs_of(&mut self, notice: u64) {
        let here = self.songs_by_id();
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        if let Some((said, songs, stayed)) = state.notices.songs_of(notice) {
            state.songs_in = Some(crate::home::pack_sheet::SongsIn::of_these(said, songs, stayed, &here));
            running.home_window.request_redraw();
        }
    }

    /// The library's songs by their ids, without those deleted.
    fn songs_by_id(&self) -> HashMap<Uuid, Arc<Presentation>> {
        let gone: HashSet<usize> = self.removed_songs().iter().copied().collect();
        let songs = self.show.presentations().iter().enumerate().filter(|(at, _)| !gone.contains(at));
        songs.map(|(_, song)| (song.id, song.clone())).collect()
    }

    /// Reads a report on the library writer's thread, after what is still being written, and hands
    /// what `read` makes of it to [`App::take_in_import_answers`].
    fn read_import_report(&mut self, read: impl FnOnce() -> Answer + Send + 'static) {
        let (answer, waker) = (self.finding.answer(), self.waker.clone());
        self.writer.then(Vec::new(), move || {
            let _ = answer.send(read());
            if let Some(waker) = waker {
                let _ = waker.send_event(crate::AppEvent::FindSongs);
            }
            Ok(())
        });
    }

    /// Reads the newest report for the card, the first time its page is shown.
    pub(crate) fn read_last_import(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let state = &mut running.home_state;
        let shown = state.preferences_open && state.preferences_pane == crate::home::settings::Pane::SongFiles;
        if !shown || std::mem::replace(&mut state.find_songs.last.asked, true) {
            return;
        }
        let Some(folder) = import_report::folder() else { return };
        self.read_import_report(move || Answer::Card(import_report::at(&folder, 1).0));
    }

    /// Reads a report for `sp songs find --report`, which waits for `job`.
    pub(crate) fn say_import_report(&mut self, number: usize, names: bool, job: u64) -> Result<(), String> {
        let folder = import_report::folder().ok_or_else(no_folder)?;
        self.read_import_report(move || {
            let (report, kept) = import_report::at(&folder, number);
            Answer::Say { job, number, names, report, kept }
        });
        Ok(())
    }

    /// Refuses while songs come in. An import, or a song pack, passes over the songs that are here
    /// already, so none of those may be taken out until it has ended: its playlist would miss them.
    pub(crate) fn no_songs_coming(&self) -> Result<(), String> {
        if self.finding.is_importing() || self.library_stands().is_none() {
            return Err(t("settings.find.importing_already", "Songs are being brought in already.").to_owned());
        }
        Ok(())
    }

    /// Starts taking an import back: its report is read and its songs looked through on a thread of
    /// its own, once every save on its way is written; then they go ([`App::take_in_import_answers`]).
    pub(crate) fn start_taking_back(&mut self, which: Which, job: Option<u64>) -> Result<(), String> {
        self.no_songs_coming()?;
        if std::mem::replace(&mut self.finding.going_back, true) {
            return Err(t("settings.import_report.busy", "The import is being taken back already.").to_owned());
        }
        let Some(folder) = import_report::folder() else {
            self.finding.going_back = false;
            return Err(no_folder());
        };
        let library: InLibrary = self
            .import_compares_with()
            .into_iter()
            .filter_map(|(at, song)| Some((song.id, (at, song, self.song_file(at)?))))
            .collect();
        let (answer, waker) = (self.finding.answer(), self.waker.clone());
        let tell = move |looked| {
            let _ = answer.send(Answer::Back { job, looked });
            if let Some(waker) = &waker {
                let _ = waker.send_event(crate::AppEvent::FindSongs);
            }
        };
        let told = tell.clone();
        self.writer.then(Vec::new(), move || {
            let looking = move || {
                let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    for_whom(job, || look(&folder, which, library))
                }));
                tell(looked.unwrap_or_else(|_| Err(for_whom(job, went_wrong))));
            };
            if std::thread::Builder::new().name("import to take back".to_owned()).spawn(looking).is_err() {
                told(Err(for_whom(job, went_wrong)));
            }
            Ok(())
        });
        if let Some(running) = self.running.as_mut() {
            running.home_state.find_songs.last.going_back = true;
        }
        Ok(())
    }

    /// Goes on with the reports read since the last look.
    pub(crate) fn take_in_import_answers(&mut self) {
        while let Some(answer) = self.finding.answered() {
            match answer {
                Answer::Card(report) => {
                    if let Some(running) = self.running.as_mut() {
                        let last = &mut running.home_state.find_songs.last;
                        // An import that ended meanwhile has given its own.
                        if last.report.is_none() {
                            last.set(report);
                        }
                    }
                }
                Answer::See(report) => {
                    let here = self.songs_by_id();
                    let Some(running) = self.running.as_mut() else { continue };
                    let state = &mut running.home_state;
                    match report {
                        Some(report) => {
                            state.songs_in = Some(crate::home::pack_sheet::SongsIn::of(&report, &here));
                        }
                        None => {
                            state.notices.info(t("import.see.gone", "What came in then isn\u{2019}t kept any more."))
                        }
                    }
                    running.home_window.request_redraw();
                }
                Answer::Say { job, number, names, report, kept } => {
                    let said = match report {
                        Some(report) => {
                            let data = serde_json::to_value(&report).unwrap_or_default();
                            self.finding.keep_job_data(job, serde_json::json!({ "report": data, "kept": kept }));
                            Ok(with_language(Language::English, || report.text(names)))
                        }
                        None if kept == 0 => Err("No import has a report yet.".to_owned()),
                        None => Err(format!("The report {number} can't be read: {kept} are kept, 1 the newest.")),
                    };
                    self.finish_job(Some(job), said);
                }
                Answer::Back { job, looked } => {
                    self.finding.going_back = false;
                    if let Some(running) = self.running.as_mut() {
                        running.home_state.find_songs.last.going_back = false;
                    }
                    self.go_back(job, looked);
                }
            }
            self.redraw_settings();
        }
    }

    /// Takes back an import whose songs were looked through, and says how it went: to `job`, or in
    /// a notice.
    fn go_back(&mut self, job: Option<u64>, looked: Result<Looked, String>) {
        // The libraries and playlists are saved as a quit begins, and not again.
        let looked = if self.quitting.is_some() { Err(for_whom(job, went_wrong)) } else { looked };
        // (One may have started to come in while its songs were looked through.)
        let looked = looked.and_then(|looked| for_whom(job, || self.no_songs_coming()).map(|()| looked));
        let here = self.songs_by_id();
        let (mut stayed_of, mut over) = (None, Vec::new());
        // What the log says of it: without the names of its files, which are called as their songs are.
        let mut logged = None;
        let said = looked.and_then(|Looked { report, songs, changed }| {
            let state = &self.running.as_ref().ok_or_else(went_wrong)?.home_state;
            let mut whole = Whole::of(&report, songs, state);
            // (What it went over the history has, until SoftPresenter is started again.)
            whole.replaced = self.history.went_over(report.id);
            // (Those it hasn't stay as the import left them, but for one put back before and one deleted.)
            if whole.replaced.is_empty() {
                let back: HashSet<Uuid> = report.back.iter().flat_map(|back| back.taken.iter().copied()).collect();
                over = report
                    .replaced
                    .iter()
                    .filter(|(id, _)| here.contains_key(id) && !back.contains(id))
                    .map(|(id, title)| Stayed { id: *id, title: title.clone(), why: Stays::WentOver })
                    .collect();
            }
            // The newest may not be the one somebody has in mind.
            let which = for_whom(job, || report.which());
            let went = for_whom(job, || self.take_back_import(&whole, &changed, over, false));
            logged = Some(went.as_ref().map_or_else(Clone::clone, |went| for_whom(job, || went.words())));
            went.map_err(|why| format!("{which}: {why}")).map(|went| {
                for_whom(job, || {
                    let mut said = format!("{which}: {}", went.words());
                    for song in went.stayed.iter().filter(|_| job.is_some()) {
                        said.push_str(&format!("\n  {}  \u{2014}  {}", song.title, song.why.words()));
                    }
                    if job.is_none() && !went.stayed.is_empty() {
                        stayed_of = Some(report.id);
                    }
                    said
                })
            })
        });
        if job.is_none()
            && let Some(running) = self.running.as_mut()
        {
            let notices = &mut running.home_state.notices;
            // Which songs stay, and why, is in the report: See Songs opens it.
            match logged {
                Some(logged) => notices.taken_back(said.clone(), stayed_of, &logged),
                None => notices.outcome(said.clone()),
            }
            running.home_window.request_redraw();
        }
        self.finish_job(job, said);
    }

    /// Takes the songs of an import that are as they came out of the library again, with the
    /// playlists it made that nobody changed (never the one in front) and the libraries it made once
    /// they are empty: how many went, and what stays and why. What
    /// was found on another thread to have `changed` stays, and so does what is on the screens,
    /// which this never touches. Its pictures and videos stay in the media bin. `undo`: a step of
    /// the history being undone; else Undo Import, which leaves the history a step to redo. Songs it went
    /// over are as they were before again; `over`: those of them that nobody knows as they were. An
    /// import by hand comes off the playlist or out of the library it went into first, but for what is on
    /// the screens and what stays anyway.
    pub(crate) fn take_back_import(
        &mut self,
        whole: &Whole,
        changed: &HashSet<usize>,
        over: Vec<Stayed>,
        undo: bool,
    ) -> Result<Went, String> {
        let announced = self.announcing.as_ref().and_then(|on| on.song());
        let up: HashSet<usize> = self.show.live().map(|live| live.presentation).into_iter().chain(announced).collect();
        let Some(running) = self.running.as_ref() else { return Err(went_wrong()) };
        let state = &running.home_state;
        let unsaved: HashSet<usize> = self.unsaved.iter().copied().collect();
        let anyway = match &whole.by_hand {
            Some(_) => whole.stay_anyway(&self.show, state, announced, |at| {
                changed.contains(&at) || unsaved.contains(&at) || self.asked_or_held(at)
            }),
            None => Vec::new(),
        };
        let keep = up.iter().copied().chain(anyway.iter().map(|(at, _)| *at));
        let keep: Vec<String> = keep.filter_map(|at| state.song_keys.get(at)).cloned().collect();
        let off = whole
            .by_hand
            .as_deref()
            .and_then(|added| added.but_for(&keep))
            .filter(|added| self.redo_file_import(added, false));
        let Some(running) = self.running.as_ref() else { return Err(went_wrong()) };
        let state = &running.home_state;
        let (go, mut stay) = whole.judge(&self.show, state, announced, |at| {
            changed.contains(&at) || unsaved.contains(&at) || self.asked_or_held(at)
        });
        let (again, as_they_are) = whole.judge_replaced(&self.show, state, announced, |at| {
            changed.contains(&at) || unsaved.contains(&at) || self.asked_or_held(at)
        });
        // One kept in its playlist stays for what kept it, not for being there.
        for (at, why) in &mut stay {
            if let Some((_, first)) = anyway.iter().find(|(kept, _)| *kept == *at) {
                *why = first.clone();
            }
        }
        let songs = self.show.presentations();
        let still_over: Vec<Replaced> =
            whole.replaced.iter().filter(|song| as_they_are.iter().any(|(at, _)| *at == song.at)).cloned().collect();
        // Songs that were here before an import by hand, on the screens now, keep their place there too.
        let kept_there = up.iter().copied().filter(|at| {
            let key = state.song_keys.get(*at);
            let put = whole.by_hand.as_deref().is_some_and(|added| key.is_some_and(|key| added.put(key)));
            put && !whole.songs.iter().any(|song| song.at == *at)
        });
        let stayed: Vec<Stayed> = stay
            .into_iter()
            .chain(as_they_are)
            .chain(kept_there.map(|at| (at, Stays::OnScreen)))
            .map(|(at, why)| Stayed { id: songs[at].id, title: songs[at].title.clone(), why })
            .chain(over)
            .collect();
        let lists_go = playlists_in::that_go(&state.services, &whole.lists);
        let went = Went {
            songs: go.len(),
            again: again.len(),
            stayed,
            lists: lists_go.iter().map(|at| state.services.list[*at].name.clone()).collect(),
            lists_stayed: playlists_in::that_stay(&state.services, whole.report, &lists_go),
            off_its_list: off.is_some(),
        };
        let mut back = whole.only(&go, state);
        back.replaced.clone_from(&again);
        back.lists = lists_go.iter().map(|at| state.services.list[*at].clone()).collect();
        if whole.by_hand.is_some() {
            back.by_hand = Some(Box::new(off.unwrap_or(Added::AllSongs(Vec::new()))));
            back.all = Some(Box::new(whole.clone()));
            if undo {
                self.history.went_in_part(&back);
            }
            if go.is_empty() && !went.off_its_list {
                return Err(if went.stayed.is_empty() {
                    t(
                        "notices.undo.import_changed",
                        "The playlist or library the import went into has changed since, so that can't be done.",
                    )
                    .to_owned()
                } else {
                    went.words_naming()
                });
            }
        } else if go.is_empty() && lists_go.is_empty() && again.is_empty() {
            // Its songs went in a try before, cut short: a library it made may still be there.
            if went.stayed.is_empty()
                && let Some(running) = self.running.as_mut()
            {
                whole.out_of_libraries(&mut running.home_state);
            }
            return Err(went.words());
        }
        let taken: Vec<Uuid> = go.iter().map(|at| songs[*at].id).chain(again.iter().map(|song| song.now.id)).collect();
        if !undo {
            self.keep_removed();
        }
        if !lists_go.is_empty()
            && let Some(running) = self.running.as_mut()
        {
            let state = &mut running.home_state;
            for at in lists_go.iter().rev() {
                state.services.remove_at(*at);
            }
            state.playlists_moved(|place| crate::service::place_after_taking_out(place, &lists_go));
        }
        if !undo {
            // A later Undo steps to none of the songs gone, and Redo puts these back.
            if !go.is_empty()
                && let Some(running) = self.running.as_ref()
            {
                let gone = crate::removed::GoneSongs::new(&self.show, &running.home_state, &go);
                // No playlist left has them, so no item's place changes.
                let mut places = gone.places_in(&running.home_state.services);
                places.iter_mut().for_each(|list| list.at.clear());
                self.history.forget_gone(&gone, &places);
            }
            self.history.took_back(back.clone(), still_over);
        }
        if !go.is_empty() {
            self.redo_all_songs_import(&go, false, Some(&back));
        }
        for song in &again {
            self.put_own_song(&Change::new(song.at, song.was.clone(), Kind::Imported));
        }
        if !go.is_empty() || !again.is_empty() {
            // A pack compared with the library before is compared again.
            self.imports_in += 1;
        }
        if let Some(running) = self.running.as_mut() {
            back.out_of_libraries(&mut running.home_state);
            running.home_window.request_redraw();
        }
        let (lists, stay) = (went.lists.len(), (went.stayed.len(), went.lists_stayed.len()));
        crate::applog::event(
            "find",
            &format!(
                "took back an import: {} songs gone, {} as they were, {} stay; {lists} playlists gone, {} stay",
                go.len(),
                again.len(),
                stay.0,
                stay.1
            ),
        );
        if whole.by_hand.is_some() {
            return Ok(went);
        }
        let (when, said) = (crate::when::unix_now(), went.clone());
        self.note_in_report(whole.report, move |report| {
            report.taken_back(when, &taken, said.stayed.clone());
            report.lists_taken_back(said.lists.clone(), said.lists_stayed.clone());
        });
        Ok(went)
    }

    /// Puts back what was taken back of an import (Redo), into its libraries, made again if they went,
    /// and its playlists, after the others. False when the playlist or library an import by hand went into
    /// has changed so much that they can't go there: its songs are in the library again.
    pub(crate) fn put_import_back(&mut self, whole: &Whole) -> bool {
        let Some(running) = self.running.as_ref() else { return false };
        // Only what went: a song that stayed is there, and its file is its own.
        let gone: HashSet<usize> = running.home_state.removed_songs.iter().copied().collect();
        let songs: Vec<usize> = whole.songs.iter().map(|song| song.at).filter(|at| gone.contains(at)).collect();
        let as_it_was = |song: &&Replaced| self.show.presentations().get(song.at).is_some_and(|now| **now == *song.was);
        let over: Vec<Replaced> = whole.replaced.iter().filter(as_it_was).cloned().collect();
        let onto = whole.by_hand.as_deref().filter(|added| !matches!(added, Added::AllSongs(_)));
        if songs.is_empty() && whole.lists.is_empty() && over.is_empty() && onto.is_none() {
            return true;
        }
        let back = whole.only(&songs, &running.home_state);
        if !songs.is_empty() {
            self.redo_all_songs_import(&songs, true, None);
        }
        for song in &over {
            self.put_own_song(&Change::new(song.at, song.now.clone(), Kind::Imported));
        }
        if let Some(running) = self.running.as_mut() {
            back.put_in_libraries(&mut running.home_state);
            playlists_in::put_back(&mut running.home_state.services, &back.lists);
            running.home_window.request_redraw();
        }
        if whole.by_hand.is_some() {
            // Onto the playlist or into the library it went into, after its songs are there.
            return onto.is_none_or(|added| self.redo_file_import(added, true));
        }
        let ids: Vec<Uuid> =
            back.songs.iter().map(|song| song.was.id).chain(over.iter().map(|song| song.now.id)).collect();
        self.note_in_report(whole.report, move |report| report.put_back(&ids));
        true
    }

    /// Changes an import's report, as the card shows it and as it is kept.
    pub(crate) fn note_in_report(&mut self, id: Uuid, change: impl Fn(&mut Report) + Send + 'static) {
        if let Some(running) = self.running.as_mut() {
            running.home_state.find_songs.last.change(id, &change);
        }
        let Some(folder) = import_report::folder() else { return };
        self.writer.then(Vec::new(), move || {
            if let Err(error) = import_report::change(&folder, id, change) {
                crate::applog::problem("find", &format!("could not note in an import's report: {error}"));
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;

    /// The newest import is taken back also while its report waits to be written, never the one before it.
    #[test]
    fn the_newest_import_is_the_one_taken_back_while_its_report_waits_to_be_written() {
        let tree = Tree::new("report-waits");
        let folder = tree.0.join("Imports");
        let report = |when: i64| Report { id: Uuid::new_v4(), when, ..Report::default() };
        let before: Vec<Report> = (1..=import_report::KEPT as i64).map(report).collect();
        before.iter().for_each(|report| import_report::keep(&folder, report).unwrap());
        let newest = report(1000);
        // (Its save is made, and doesn't reach the disk.)
        let save = import_report::to_save(&folder, newest.clone(), |_| {});
        let bytes = (save.content)();
        let chosen = |which: Which| look(&folder, which, InLibrary::new()).ok().map(|looked| looked.report.id);
        let choices = || [Which::Number(1), Which::Number(2), Which::Id(newest.id)].map(chosen);
        let last = before.last().map(|report| report.id);
        assert_eq!(choices(), [Some(newest.id), last, Some(newest.id)]);
        assert_eq!(import_report::at(&folder, 1).1, import_report::KEPT, "as many as are kept once it is written");
        // Written: the same, and counted once.
        std::fs::write(&save.path, bytes).unwrap();
        assert_eq!(choices(), [Some(newest.id), last, Some(newest.id)]);
        import_report::after_save(&save.path);
        assert_eq!(choices(), [Some(newest.id), last, Some(newest.id)]);
    }

    #[test]
    fn a_song_deleted_while_its_import_went_on_isnt_there_for_a_playlist() {
        assert_eq!(still_here(Some(3), &[1, 4]), Some(3));
        assert_eq!(still_here(Some(4), &[1, 4]), None);
        assert_eq!(still_here(None, &[]), None);
    }

    /// After a restart, only a file byte for byte as the import wrote it, holding the song the app
    /// has, says that nobody changed the song.
    #[test]
    fn a_song_is_as_it_came_only_while_its_file_is() {
        let tree = Tree::new("import-looked-at");
        let song = |title: &str| Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nOne\n"));
        let songs = ["Harbour", "Lantern", "Morning", "River", "Gone"].map(song);
        let came = |song: &Arc<Presentation>| Came {
            id: song.id,
            title: song.title.clone(),
            print: import_report::print_of(sp_model::to_library_json(song).as_bytes()),
            ..Came::default()
        };
        let songs_came = songs.iter().map(came).collect();
        let report = Report { id: Uuid::new_v4(), when: 1000, songs: songs_came, ..Report::default() };
        let folder = tree.0.join("Imports");
        import_report::keep(&folder, &report).unwrap();
        let mut library = InLibrary::new();
        for (at, song) in songs.iter().enumerate().take(4) {
            let file = tree.write(&format!("Songs/{at}.spsong"), sp_model::to_library_json(song).as_bytes());
            library.insert(song.id, (at, song.clone(), file));
        }
        // Changed in the app and saved.
        let changed = Arc::new(Presentation { title: "Lantern Light".to_owned(), ..(*songs[1]).clone() });
        let file = tree.write("Songs/1.spsong", sp_model::to_library_json(&changed).as_bytes());
        library.insert(changed.id, (1, changed, file));
        // Changed in its file only.
        tree.write("Songs/2.spsong", b"{}");
        // Its file is gone.
        std::fs::remove_file(tree.0.join("Songs/3.spsong")).unwrap();
        let looked = look(&folder, Which::Id(report.id), library.clone()).unwrap();
        assert_eq!(looked.report.id, report.id);
        assert_eq!(looked.songs.iter().map(|song| song.at).collect::<Vec<_>>(), [0, 1, 2, 3], "not the one deleted");
        assert_eq!(looked.changed, HashSet::from([1, 2, 3]));
        // As another version of the app wrote it, it is still the song that came, and goes by its print.
        let otherwise = format!("{}\n", sp_model::to_library_json(&songs[0]));
        tree.write("Songs/0.spsong", otherwise.as_bytes());
        assert!(look(&folder, Which::Number(1), library.clone()).unwrap().changed.contains(&0), "not what it wrote");
        let print = import_report::print_of(otherwise.as_bytes());
        let written = print.clone();
        import_report::change(&folder, report.id, move |report| report.songs[0].print = written.clone()).unwrap();
        let looked = look(&folder, Which::Number(1), library.clone()).unwrap();
        assert_eq!((looked.changed.contains(&0), &looked.songs[0].print), (false, &print));
        assert!(looked.songs[1].print.is_empty(), "a changed song's file is no longer the import's");
        // Without a print, nothing is taken for untouched.
        import_report::change(&folder, report.id, |report| report.songs[0].print.clear()).unwrap();
        let looked = look(&folder, Which::Number(1), library.clone()).unwrap();
        assert!(looked.changed.contains(&0));
        assert!(look(&folder, Which::Number(2), library).is_err());
    }
}
