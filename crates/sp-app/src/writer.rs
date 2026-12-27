//! The library's files, written on a thread of their own. Each song is a file, and on some
//! computers every new file is slow to write (Windows Defender looks at each one, the disk is
//! busy, the library is on a network folder): the 2,001 songs of a free songbook took minutes,
//! and the window answered nothing meanwhile. Now the main thread only hands each file over;
//! this thread writes them, one at a time, in the order they were handed over:
//!
//! - **Whole or not at all:** each file is written under a name of its own beside it
//!   (`.<name>.saving` for a song, `<name>.part` for the rest, which the library tidy knows as
//!   half-written), flushed to the disk and then renamed into place (`whole_file::replace`), so a
//!   power cut leaves the old file or the new one, never an empty or half-written one. The folder
//!   is flushed once a run of files into it is written (a big import's songs flush the Songs
//!   folder once, not once a song), before anything else is written.
//! - **In order:** a song is on disk before a playlist or library handed over after it, so a
//!   crash never leaves a playlist naming a song that has no file. A save of a file whose last
//!   save is still waiting at the end of the queue takes that save's place, so a song saved
//!   again and again while the disk is busy is written once; with anything handed over in
//!   between, both are written, in order.
//! - **Never over a change made outside the app:** a save carries how the app last saw the file
//!   ([`Guard`]), and is left undone, and said, if the file has changed since.
//! - **A settings file, list or bin something else saved since** is kept beside itself first, and
//!   said; the save goes on (`whole_file::keep_changed_elsewhere`).
//! - **Never over a settings file the start couldn't read** and couldn't keep aside
//!   (`whole_file::refuses`): it is left as it was until the app starts again ([`Done::NotRead`]).
//! - **Never a song larger than the library's readers take** (`whole_file::LARGEST_SONG`), which would be
//!   gone from the library at the next start: its file is left as it was ([`Done::TooLarge`]).
//! - **At quit** the app waits until everything handed over is written. If it is killed, what
//!   was still waiting is lost, as a save under way would have been before.
//!
//! What happened comes back as [`Done`]s, which the main thread takes with
//! [`Writer::finished`]; the thread wakes it when a save fails or the queue empties.
//!
//! Themes and the note of the theme in use are written here too, as songs are. The small
//! settings files (the preferences, the screens, the audio list, macros, timers…) are
//! written here too, so the window never waits for the disk: flushing one takes about 11 ms on an
//! Apple silicon Mac, and a slider dragged changes the settings at every step. [`Paced`] hands
//! each one over at most every [`PACE`]: the first change at once, the last always, and those
//! between them not at all.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::applog::last_run;
use crate::gear::here::LEAVE_WITHIN;
use crate::outside::{self, Stamp};

/// What a file is, which says how its half-written copy is named and what the window says if it
/// can't be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Song,
    Playlists,
    Libraries,
    MediaList,
    /// Which videos' scaling was decided or chosen (`media-scaling.json`).
    MediaScaling,
    /// A theme's file in the Themes folder.
    Theme,
    /// The note of the theme in use and the order of the list (`themes-in-use.txt`).
    ThemesInUse,
    /// The report of an import (`import_report`).
    ImportReport,
    /// One of the small settings files.
    Settings(crate::whole_file::What),
}

impl Kind {
    /// The name the file is written under before it is renamed into place.
    fn temporary(self, path: &Path) -> PathBuf {
        let name = path.file_name().map_or_else(|| "file".into(), |name| name.to_string_lossy().into_owned());
        match self {
            Kind::Song => path.with_file_name(format!(".{name}.saving")),
            Kind::Playlists
            | Kind::Libraries
            | Kind::MediaList
            | Kind::MediaScaling
            | Kind::Theme
            | Kind::ThemesInUse
            | Kind::ImportReport
            | Kind::Settings(_) => path.with_file_name(format!("{name}.part")),
        }
    }

    /// What a file of this kind is, if one that something else changed is kept before a save goes over
    /// it. (A song's or a theme's isn't gone over: [`Guard`]. The note of the theme in use, that of
    /// the videos' scaling and an import's report hold nothing anyone made.)
    fn kept_if_changed(self) -> Option<crate::whole_file::What> {
        use crate::whole_file::What;
        match self {
            Kind::Playlists => Some(What::Playlists),
            Kind::Libraries => Some(What::Libraries),
            Kind::MediaList => Some(What::MediaList),
            Kind::Settings(what) => Some(what),
            Kind::Song | Kind::Theme | Kind::ThemesInUse | Kind::MediaScaling | Kind::ImportReport => None,
        }
    }

    /// What the window says when a file of this kind couldn't be written.
    pub fn problem(self, path: &Path, error: &std::io::Error) -> String {
        match self {
            Kind::Song => crate::i18n::tf(
                "notices.song.change_not_saved",
                "The change was not saved. {error}",
                &[("error", &crate::load::not_saved(path, error))],
            ),
            Kind::Playlists => crate::service::not_saved(error),
            Kind::Libraries => crate::libraries::not_saved(error),
            Kind::MediaList => crate::media::list_not_saved(error),
            Kind::MediaScaling => crate::media::scaling_not_saved(error),
            Kind::Theme => crate::theme_store::not_saved(error),
            Kind::ThemesInUse => crate::theme_store::in_use_not_saved(error),
            Kind::ImportReport => crate::import_report::not_saved(error),
            Kind::Settings(what) => what.not_saved(error),
        }
    }
}

/// When a save may go ahead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// Over whatever is there: Keep mine; a settings file or list, which is kept beside itself first
    /// if something else changed it (`whole_file::keep_changed_elsewhere`).
    Any,
    /// Only if the file is still as this says (`None`: there was none).
    Unchanged(Option<Stamp>),
    /// Only if the file is as this writer's last save of it left it: a save handed over while
    /// another of the same file was still on its way.
    AsLeft,
}

/// The bytes a file holds, made on the writer's thread (a song is turned into its file there,
/// not on the main thread).
pub type Content = Box<dyn FnOnce() -> Vec<u8> + Send>;

/// A file to write.
pub struct Save {
    pub path: PathBuf,
    pub kind: Kind,
    pub guard: Guard,
    /// Make the folder it goes in, if it isn't there (the app's own folders only: a song kept on
    /// a drive that is unplugged must not be saved into a folder made for it on another disk).
    pub make_folder: bool,
    /// A folder the file as it was is copied into first (the library tidy's backup); the save is
    /// left undone if the copy can't be made.
    pub keep_old_in: Option<PathBuf>,
    /// A song as an import brought it, not a change of the user's own ([`Slow::look`]).
    pub import: bool,
    pub content: Content,
}

impl Save {
    pub fn new(path: PathBuf, kind: Kind, guard: Guard, content: impl FnOnce() -> Vec<u8> + Send + 'static) -> Save {
        Save { path, kind, guard, make_folder: false, keep_old_in: None, import: false, content: Box::new(content) }
    }
}

/// What became of something handed over.
#[derive(Debug)]
pub enum Done {
    /// Written; how the file is, as this thread found it straight after.
    Written { path: PathBuf, seq: u64, stamp: Option<Stamp> },
    /// Left undone: the file changed outside the app since it was last read or written.
    ChangedOutside { path: PathBuf, seq: u64 },
    /// Left undone: a settings file there at the start that could be neither read nor kept
    /// aside, never saved over this run (`whole_file::refuses`).
    NotRead { path: PathBuf, seq: u64, kind: Kind },
    /// Left undone: a song larger than the library's readers take (`whole_file::LARGEST_SONG`). The
    /// file is as it was. The rest as in [`Done::Failed`].
    TooLarge { path: PathBuf, seq: u64, keep_old_in: Option<PathBuf>, import: bool },
    /// Couldn't be written. `keep_old_in` is the folder the file as it was was to be copied
    /// into first (the library tidy's backup), for a save tried again to keep it too; `import`,
    /// whether it was an import's ([`Save::import`]).
    Failed { path: PathBuf, seq: u64, kind: Kind, error: std::io::Error, keep_old_in: Option<PathBuf>, import: bool },
    /// A job handed over with [`Writer::delete`] is over: `gone` when the file is, and not when it
    /// is still there (it couldn't be deleted, or had changed outside).
    Deleted { path: PathBuf, seq: u64, gone: bool },
    /// A job handed over with [`Writer::then`] went wrong; what to tell the operator.
    Problem(String),
}

type Job = Box<dyn FnOnce(&AsLeft<'_>) -> Result<(), String> + Send>;

/// How this thread's saves left the files, for a job handed over with [`Writer::then_checking`].
pub struct AsLeft<'a>(&'a HashMap<PathBuf, Left>);

impl AsLeft<'_> {
    /// Whether the file is as the app has it (`guard`, from [`outside::Stamps::guard`]), so a job
    /// may move it: not changed outside the app since, nor kept from a save for that.
    pub fn unchanged(&self, path: &Path, guard: &Guard) -> bool {
        changed_outside(path, guard, self.0).is_ok_and(|changed| !changed)
    }
}

enum Task {
    Save {
        seq: u64,
        save: Save,
    },
    /// With the files it may move or delete.
    Job {
        files: Vec<PathBuf>,
        job: Job,
        /// For one that deletes them for good ([`Writer::delete`]): its number, and how the app had
        /// each of them.
        deletes: Option<(u64, Vec<Guard>)>,
    },
}

impl Task {
    /// The files it writes, moves or deletes.
    fn files(&self) -> &[PathBuf] {
        match self {
            Task::Save { save, .. } => std::slice::from_ref(&save.path),
            Task::Job { files, .. } => files,
        }
    }
}

#[derive(Default)]
struct State {
    queue: VecDeque<Task>,
    /// Something is being done now, out of the queue: for a save, the path, and whether it is an
    /// import's ([`Save::import`]).
    busy: Option<Option<(PathBuf, bool)>>,
    done: Vec<Done>,
    /// The number given to the last save or [`Writer::delete`] handed over.
    seq: u64,
    /// How many were taken out of the queue to be done.
    taken: u64,
    closing: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// Told whenever the queue or what is being done changes.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Testing aid: SOFTPRESENTER_SLOW_WRITES=<ms> makes each file take that much longer to write, as
/// on a computer whose disk or virus scanner is slow (Windows Defender looks at every new file).
/// Only for a copy with its own data folder.
pub(crate) fn slow_testing_aid() -> Option<Duration> {
    crate::testing_aids::var("SOFTPRESENTER_SLOW_WRITES")
        .and_then(|ms| ms.trim().parse::<u64>().ok())
        .map(|ms| Duration::from_millis(ms.min(60_000)))
}

/// The thread that writes the library's files, and the way to it.
pub struct Writer {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Writer {
    /// Starts the thread. `wake` is called (on it) when a save fails or the queue empties, so the
    /// main thread takes what happened.
    pub fn start(wake: impl Fn() + Send + 'static) -> Writer {
        Writer::spawn(Box::new(wake), slow_testing_aid())
    }

    fn spawn(wake: Box<dyn Fn() + Send>, slow: Option<Duration>) -> Writer {
        let shared = Arc::new(Shared::default());
        let working = shared.clone();
        let thread = std::thread::Builder::new()
            .name("library writer".to_owned())
            .spawn(move || work(&working, &*wake, slow))
            .map_err(|e| crate::applog::problem("saving", &format!("could not start the library's writer: {e}")))
            .ok();
        Writer { shared, thread }
    }

    /// Hands a file over to be written, and returns the number it was given. A save of the same
    /// file waiting last in the queue is replaced by this one, which takes its number's place
    /// (and, if that save went over anything, or kept the old file, so does this one; it is an import's
    /// only if both are: a change made over an import's song is the user's, and stays so), unless
    /// this one may only go over the file as the app last saw it ([`Guard::Unchanged`]): the
    /// save waiting isn't the app's own then (a song pack's version written over a song in use),
    /// and this one must find what that one leaves, and be left undone.
    pub fn write(&self, mut save: Save) -> u64 {
        let mut state = self.shared.lock();
        state.seq += 1;
        let seq = state.seq;
        if self.thread.is_none() {
            // No thread to write it (it couldn't be started): written here, as before there was one.
            drop(state);
            let folder = save.path.parent().map(Path::to_path_buf);
            let done = write_one(seq, save, &mut HashMap::new(), None);
            if let Some(folder) = folder.filter(|_| matches!(done, Done::Written { .. })) {
                crate::whole_file::flush_folder(&folder);
            }
            self.shared.lock().done.push(done);
            return seq;
        }
        match state.queue.back_mut() {
            Some(Task::Save { seq: last_seq, save: last })
                if last.path == save.path && !matches!(save.guard, Guard::Unchanged(_)) =>
            {
                if save.guard != Guard::Any {
                    save.guard = last.guard;
                }
                save.keep_old_in = save.keep_old_in.take().or(last.keep_old_in.take());
                save.make_folder |= last.make_folder;
                save.import &= last.import;
                *last_seq = seq;
                *last = save;
            }
            _ => state.queue.push_back(Task::Save { seq, save }),
        }
        self.shared.changed.notify_all();
        seq
    }

    /// Hands over a job to be done once everything handed over before it is written (moving a
    /// deleted song's file to the Trash: after its last save, never before). `files` are all it
    /// may move or delete: a save of one of them handed over later stays behind it
    /// ([`Writer::flush`]). What it returns wrong is told to the operator.
    pub fn then(&self, files: Vec<PathBuf>, job: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.then_checking(files, move |_| job());
    }

    /// Like [`Writer::then`], for a job that asks first whether a file is still as the app has it.
    pub fn then_checking(
        &self,
        files: Vec<PathBuf>,
        job: impl FnOnce(&AsLeft<'_>) -> Result<(), String> + Send + 'static,
    ) {
        if self.thread.is_none() {
            if let Err(problem) = job(&AsLeft(&HashMap::new())) {
                self.shared.lock().done.push(Done::Problem(problem));
            }
            return;
        }
        self.shared.lock().queue.push_back(Task::Job { files, job: Box::new(job), deletes: None });
        self.shared.changed.notify_all();
    }

    /// Like [`Writer::then_checking`], for a job that takes the app's own files away for good (into the
    /// Trash, too), each with how the app has it (from [`outside::Stamps::guard`]). What became of each
    /// is told ([`Done::Deleted`], with the number given back here), and a save of it handed over
    /// meanwhile ([`Guard::AsLeft`]) finds it as this left it: [`outside::Stamps::delete`] is how the
    /// app asks for it.
    pub fn delete(
        &self,
        files: Vec<(PathBuf, Guard)>,
        job: impl FnOnce(&AsLeft<'_>) -> Result<(), String> + Send + 'static,
    ) -> u64 {
        let (files, guards): (Vec<PathBuf>, Vec<Guard>) = files.into_iter().unzip();
        let mut state = self.shared.lock();
        state.seq += 1;
        let seq = state.seq;
        if self.thread.is_none() {
            drop(state);
            let mut left = HashMap::new();
            let problem = job(&AsLeft(&left)).err().map(Done::Problem);
            let deleted = deleted(seq, files, guards, &mut left);
            self.shared.lock().done.extend(deleted.into_iter().chain(problem));
            return seq;
        }
        state.queue.push_back(Task::Job { files, job: Box::new(job), deletes: Some((seq, guards)) });
        self.shared.changed.notify_all();
        seq
    }

    /// What became of what was handed over, since this was last asked.
    pub fn finished(&self) -> Vec<Done> {
        std::mem::take(&mut self.shared.lock().done)
    }

    /// How many files and jobs are waiting or being done.
    pub fn left(&self) -> usize {
        let state = self.shared.lock();
        state.queue.len() + usize::from(state.busy.is_some())
    }

    pub fn is_idle(&self) -> bool {
        self.left() == 0
    }

    /// [`Writer::left`], for another thread to ask.
    #[cfg(unix)]
    pub fn left_asked_elsewhere(&self) -> impl Fn() -> usize + Send + 'static {
        let shared = Arc::clone(&self.shared);
        move || {
            let state = shared.lock();
            state.queue.len() + usize::from(state.busy.is_some())
        }
    }

    /// Waits until everything handed over is done.
    pub fn drain(&self) {
        let _stall = crate::stall::inside(crate::stall::Doing::Saving);
        let mut state = self.shared.lock();
        while self.thread.is_some() && (!state.queue.is_empty() || state.busy.is_some()) {
            state = self.shared.wait(state);
        }
    }

    /// [`Writer::drain`], for no longer than `most`: whether everything is done.
    fn drained_within(&self, most: Duration) -> bool {
        let _stall = crate::stall::inside(crate::stall::Doing::Saving);
        let left = |state: &mut State| self.thread.is_some() && (!state.queue.is_empty() || state.busy.is_some());
        let state = self.shared.lock();
        let waited = self.shared.changed.wait_timeout_while(state, most, left);
        !waited.unwrap_or_else(std::sync::PoisonError::into_inner).1.timed_out()
    }

    /// The number of the last save handed over ([`Writer::write`]).
    pub fn handed(&self) -> u64 {
        self.shared.lock().seq
    }

    /// Which save or job is being done, by its number in turn; `None` when none is.
    fn doing(&self) -> Option<u64> {
        let state = self.shared.lock();
        state.busy.is_some().then_some(state.taken)
    }

    /// The file being written now, or else the first that waits to be.
    fn at(&self) -> Option<PathBuf> {
        let state = self.shared.lock();
        let waiting = state.queue.iter().find_map(|task| match task {
            Task::Save { save, .. } => Some(&save.path),
            Task::Job { .. } => None,
        });
        state.busy.iter().flatten().map(|(path, _)| path).next().or(waiting).cloned()
    }

    /// The files handed over to be saved and not written yet, the one being written, then those waiting:
    /// each once, those with a change of the user's own, and those only an import brought; of both the last
    /// handed over first.
    fn unwritten(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let state = self.shared.lock();
        let waiting = state.queue.iter().filter_map(|task| match task {
            Task::Save { save, .. } => Some((&save.path, save.import)),
            Task::Job { .. } => None,
        });
        let all: Vec<(&PathBuf, bool)> =
            state.busy.iter().flatten().map(|(path, import)| (path, *import)).chain(waiting).collect();
        let mut seen = HashSet::new();
        let mut of = |import: bool| -> Vec<PathBuf> {
            let these = all.iter().rev().filter(|(_, is)| *is == import).map(|(path, _)| *path);
            these.filter(|path| seen.insert(*path)).cloned().collect()
        };
        (of(false), of(true))
    }

    /// Writes a file's waiting saves before anything else, and waits for them (and for one of it
    /// being written now): for reading the file straight after. What was handed over before them
    /// for the same file goes first, as ever (an import's undo deletes the song's file, and its
    /// redo writes it again: the other way round, the file would be gone), and so does what was
    /// handed over before that for any other file it moves or deletes.
    pub fn flush(&self, path: &Path) {
        let _stall = crate::stall::inside(crate::stall::Doing::Saving);
        let mut state = self.shared.lock();
        let names = |task: &Task| matches!(task, Task::Save { save, .. } if save.path == path);
        if let Some(last) = state.queue.iter().rposition(names) {
            let mut files = HashSet::from([path.to_path_buf()]);
            let mut goes_first = vec![false; state.queue.len()];
            for (at, task) in state.queue.iter().enumerate().take(last + 1).rev() {
                if task.files().iter().any(|file| files.contains(file)) {
                    goes_first[at] = true;
                    files.extend(task.files().iter().cloned());
                }
            }
            let mut goes_first = goes_first.into_iter();
            let (mut first, rest): (VecDeque<Task>, VecDeque<Task>) =
                state.queue.drain(..).partition(|_| goes_first.next() == Some(true));
            first.extend(rest);
            state.queue = first;
            self.shared.changed.notify_all();
        }
        while self.thread.is_some()
            && (state.queue.iter().any(names) || state.busy.iter().flatten().any(|(busy, _)| busy == path))
        {
            state = self.shared.wait(state);
        }
    }
}

/// The files a quit has waited for longer than [`LEAVE_WITHIN`], each named for the next start
/// (`last_run::not_saved`), should the app be ended before it is written, until it is.
#[derive(Default)]
pub struct Slow {
    /// Each with its name as the note has it (`last_run::in_a_line`), as those below.
    named: Vec<(PathBuf, String)>,
    /// Those that could be saved nowhere ([`Slow::lost`]).
    lost: Vec<(PathBuf, String)>,
    /// Those of them there was no room to name.
    unsaid: Vec<PathBuf>,
    /// Some of the user's own changes that wait aren't named, as far as is known.
    unnamed: bool,
    /// The songs an import brought that could be saved nowhere and aren't named each.
    lost_import: Vec<PathBuf>,
    /// Some of an import's that wait aren't named, as far as is known.
    import_waits: bool,
    /// What the songs an import brought are called together, while there are some that aren't named each.
    import: Option<&'static str>,
    /// What the user's own changes are called together, while there are some that aren't named each.
    others: Option<&'static str>,
    /// What the writer is doing ([`Writer::doing`]), and since when it is known to.
    standing: Option<(u64, Instant)>,
    looked: Option<Instant>,
}

impl Slow {
    /// The most named at once: an import may have thousands left.
    const MOST: usize = 50;
    /// How often it is looked which are written by now.
    const EVERY: Duration = Duration::from_secs(1);

    /// Names what `writer` still holds of a quit that began at `since`, by `name`, and takes back what is
    /// written by now. The user's own changes come first, the last of them before the others, with one line
    /// for those there is no room for. The songs an import brought are named one by one only while the
    /// writer stands still and there is room for all; else as the one import. To be asked each time the
    /// quit looks, and before what the writer did is taken in: a save that failed is kept in "Not saved"
    /// there, or named ([`Slow::lost`]).
    pub fn look(&mut self, writer: &Writer, since: Instant, name: impl Fn(&Path) -> String) {
        let (now, doing) = (Instant::now(), writer.doing());
        if self.standing.map(|(at, _)| at) != doing {
            self.standing = doing.map(|at| (at, now));
        }
        if since.elapsed() < LEAVE_WITHIN {
            return;
        }
        let idle = writer.is_idle();
        if !idle && self.looked.is_some_and(|at| now.duration_since(at) < Slow::EVERY) {
            return;
        }
        // (What is handed over once the writer had done everything is looked at right away.)
        self.looked = (!idle).then_some(now);
        let (own, imported) = writer.unwritten();
        let (named, written): (Vec<_>, Vec<_>) = std::mem::take(&mut self.named)
            .into_iter()
            .partition(|(path, _)| own.contains(path) || imported.contains(path));
        let first = named.is_empty() && written.is_empty();
        self.named = named;
        for (_, name) in written {
            self.take_back(&name);
        }
        // The last handed over first: behind the many saves of a tidy, say, what was changed since is named.
        // (No further than the first there is no room for: a shorter name behind it would be named and taken
        // back at each look.)
        for (place, path) in own.iter().enumerate().take(Slow::MOST) {
            while !self.add(path, &name) && self.make_room(&own, place) {}
            if !self.names(path) {
                break;
            }
        }
        let some_left = |slow: &Slow, held: &[PathBuf]| !held.iter().all(|path| slow.names(path));
        self.unnamed = some_left(self, &own);
        if self.stands_still() && !self.unnamed && own.len() + imported.len() <= Slow::MOST {
            imported.iter().for_each(|path| _ = self.add(path, &name));
        }
        self.import_waits = some_left(self, &imported);
        self.say_import();
        self.say_others();
        if first
            && !self.named.is_empty()
            && let Some(at) = writer.at()
        {
            let name = name(&at);
            let more = writer.left().saturating_sub(1);
            crate::applog::problem("saving", &format!("quitting still waits for {name} and {more} more"));
        }
    }

    /// Whether the writer has been at one thing for a moment: a folder that is slow to answer, not only
    /// much to write.
    pub fn stands_still(&self) -> bool {
        self.standing.is_some_and(|(_, since)| since.elapsed() >= Slow::EVERY)
    }

    /// Names "songs from an import" while there are some that aren't named, waiting or saved nowhere.
    fn say_import(&mut self) {
        let needed = self.import_waits || !self.lost_import.is_empty();
        stand_for(&mut self.import, needed, lines_for_many()[0]);
    }

    /// Names "other changes" while there are some that aren't named, waiting or saved nowhere.
    fn say_others(&mut self) {
        let needed = self.unnamed || !self.unsaid.is_empty();
        stand_for(&mut self.others, needed, lines_for_many()[1]);
    }

    /// Whether this file is named.
    fn names(&self, path: &Path) -> bool {
        self.named.iter().any(|(named, _)| named == path)
    }

    /// Names a file, if it isn't yet. `false`: there is no room for it.
    fn add(&mut self, path: &Path, name: impl Fn(&Path) -> String) -> bool {
        if self.names(path) {
            return true;
        }
        if self.named.len() >= Slow::MOST {
            return false;
        }
        let name = last_run::in_a_line(&name(path));
        let fits = last_run::not_saved(&name);
        if fits {
            self.named.push((path.to_path_buf(), name));
        }
        fits
    }

    /// Takes one name back for the change at `place` of `own`: an import's song's, or the one furthest
    /// behind it there. `false`: there is none.
    fn make_room(&mut self, own: &[PathBuf], place: usize) -> bool {
        let behind = |path: &PathBuf| own.iter().position(|own| own == path).unwrap_or(usize::MAX);
        let last = self.named.iter().enumerate().map(|(at, (path, _))| (behind(path), at)).max();
        let Some((_, at)) = last.filter(|(behind, _)| *behind > place) else { return false };
        let (_, name) = self.named.remove(at);
        self.take_back(&name);
        true
    }

    /// Waits until `writer` has done everything, naming what it holds meanwhile ([`Slow::look`]);
    /// `meanwhile` is done each time it has looked.
    pub fn drain(&mut self, writer: &Writer, since: Instant, name: impl Fn(&Path) -> String, meanwhile: impl Fn()) {
        self.look(writer, since, &name);
        loop {
            let left = LEAVE_WITHIN.saturating_sub(since.elapsed());
            let done = writer.drained_within(if left.is_zero() { Slow::EVERY } else { left });
            self.look(writer, since, &name);
            if done {
                return;
            }
            if since.elapsed() >= LEAVE_WITHIN {
                meanwhile();
            }
        }
    }

    /// What was to be saved in `path` could be saved nowhere: named for the next start, and not taken
    /// back, but where a later save of it comes through ([`Slow::settled`]). A song an import brought
    /// (`import`) takes no room from the user's own changes: unless it is named already, it is one of
    /// "songs from an import".
    pub fn lost(&mut self, path: &Path, name: &str, import: bool) {
        if import && !self.names(path) && !self.lost.iter().any(|(lost, _)| lost == path) {
            if !self.lost_import.iter().any(|lost| lost == path) {
                self.lost_import.push(path.to_path_buf());
            }
            self.say_import();
            return;
        }
        self.lost_import.retain(|lost| lost != path);
        self.say_import();
        let name = last_run::in_a_line(name);
        self.unsaid.retain(|unsaid| unsaid != path);
        // What still waits makes room for it, "other changes" standing for that before it is taken back.
        while !last_run::not_saved(&name) {
            let waits = self.named.pop();
            match &waits {
                Some(_) => self.unnamed = true,
                None => self.unsaid.push(path.to_path_buf()),
            }
            self.say_others();
            let Some((_, waits)) = waits else { break };
            self.take_back(&waits);
        }
        self.named.retain(|(named, _)| named != path);
        if !self.lost.iter().any(|(lost, _)| lost == path) {
            self.lost.push((path.to_path_buf(), name));
        }
    }

    /// What was to be saved in `path` is, as it is by now, there or in "Not saved".
    pub fn settled(&mut self, path: &Path) {
        self.unsaid.retain(|unsaid| unsaid != path);
        if let Some(at) = self.lost.iter().position(|(lost, _)| lost == path) {
            let (_, name) = self.lost.remove(at);
            self.take_back(&name);
        }
        self.lost_import.retain(|lost| lost != path);
        self.say_import();
        self.say_others();
    }

    /// Takes a name back, unless another file has it too: two songs may have one title.
    fn take_back(&self, name: &str) {
        if !self.named.iter().chain(&self.lost).any(|(_, still)| still == name) {
            last_run::saved(name);
        }
    }

    /// The files named.
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.named.iter().map(|(path, _)| path.as_path())
    }
}

/// What stands for many changes in one line: an import's songs, and the user's own there is no room for.
pub fn lines_for_many() -> [&'static str; 2] {
    [
        crate::i18n::t("notices.quit.import", "songs from an import"),
        crate::i18n::t("notices.quit.others", "other changes"),
    ]
}

/// Names a line that stands for many changes while it is `needed`, and takes it back.
fn stand_for(line: &mut Option<&'static str>, needed: bool, words: &'static str) {
    match (needed, *line) {
        (true, None) => {
            last_run::not_saved_always(words);
            *line = Some(words);
        }
        (false, Some(said)) => {
            last_run::saved(said);
            *line = None;
        }
        _ => {}
    }
}

/// The files a quit kept in "Not saved" as their saves failed, or tried to: each with the number of the
/// last save handed over by then ([`Writer::handed`]), as what the app had then is what was kept.
#[derive(Default)]
pub struct KeptFailed(Vec<(PathBuf, u64)>);

impl KeptFailed {
    /// Whether the save `seq` of `path`, which failed, holds something not kept yet: not one handed over
    /// before the file was last kept. It is counted as kept now, `handed` being the last number given.
    pub fn is_new(&mut self, path: &Path, seq: u64, handed: u64) -> bool {
        match self.0.iter_mut().find(|(kept, _)| kept == path) {
            Some((_, until)) if seq <= *until => return false,
            Some((_, until)) => *until = handed,
            None => self.0.push((path.to_path_buf(), handed)),
        }
        true
    }
}

/// How the notices list what a quit still waits for: the first few.
pub fn listed(names: &[String]) -> String {
    const SHOWN: usize = 5;
    let more = if names.len() > SHOWN { ", \u{2026}" } else { "" };
    format!("{}{more}", names[..names.len().min(SHOWN)].join(", "))
}

/// How long song, theme and playlist edits wait for changes to pause.
pub const SAVE_AFTER: Duration = Duration::from_secs(1);

/// How far apart [`Paced`] hands over saves of one settings file at most.
pub const PACE: Duration = Duration::from_millis(300);

/// Saves of the small settings files, each handed to the [`Writer`] at most once every [`PACE`].
/// The first change of a file goes at once; a change within [`PACE`] of the last save handed over
/// waits, taking the place of any waiting before it, and goes when its time comes
/// ([`Paced::tick`], which says when that is). At quit, [`Paced::flush`] hands over everything
/// waiting.
#[derive(Default)]
pub struct Paced {
    /// When each file's last save was handed over.
    last: HashMap<PathBuf, Instant>,
    /// The newest save of each file waiting for its time.
    waiting: HashMap<PathBuf, Save>,
}

impl Paced {
    /// A settings file changed: its save is handed over now, or waits.
    pub fn save(&mut self, writer: &Writer, save: Save, now: Instant) {
        if self.last.get(&save.path).is_some_and(|last| now < *last + PACE) {
            self.waiting.insert(save.path.clone(), save);
            return;
        }
        self.waiting.remove(&save.path);
        self.last.insert(save.path.clone(), now);
        writer.write(save);
    }

    /// Hands over the saves whose time has come, and says when the next one waiting is due.
    pub fn tick(&mut self, writer: &Writer, now: Instant) -> Option<Instant> {
        let due = |last: Option<&Instant>| last.map(|last| *last + PACE);
        let ready: Vec<PathBuf> =
            self.waiting.keys().filter(|path| due(self.last.get(*path)).is_none_or(|at| at <= now)).cloned().collect();
        for path in ready {
            if let Some(save) = self.waiting.remove(&path) {
                self.last.insert(path, now);
                writer.write(save);
            }
        }
        self.waiting.keys().filter_map(|path| due(self.last.get(path))).min()
    }

    /// Hands over every save waiting, whatever the time: at quit, before the writer is waited for.
    pub fn flush(&mut self, writer: &Writer) {
        let now = Instant::now();
        for (path, save) in std::mem::take(&mut self.waiting) {
            self.last.insert(path, now);
            writer.write(save);
        }
    }
}

/// The longest wait between two tries of a save that keeps failing ([`Retries`]).
pub const RETRY_MOST: Duration = Duration::from_secs(60);

/// How long a save that has failed `tries` times waits before it is tried again: a second, then
/// twice as long each time, up to [`RETRY_MOST`].
pub fn retry_after(tries: u32) -> Duration {
    Duration::from_secs(1u64 << tries.saturating_sub(1).min(6)).min(RETRY_MOST)
}

/// The files whose save failed (songs, themes, settings, playlists, libraries, the media bin and
/// the note of the theme in use), each tried again after [`retry_after`] until a save of it is
/// written: a file another program held for a moment (a virus scanner, a sync tool, the search
/// indexer) is saved once it lets go, and the operator is told once, not at every try. What is
/// still not saved at quit is kept in the library's "Not saved" folder (`main.rs`).
#[derive(Default)]
pub struct Retries {
    files: HashMap<PathBuf, Retry>,
    /// See [`Retries::no_longer_too_large`].
    no_longer_too_large: Vec<String>,
}

/// A file whose save failed: how many saves of it have failed in a row, when the next try is due,
/// what it is (which says how the app makes its save again),
/// the folder the file as it was is to be copied into first (the library tidy's backup),
/// which every try keeps, and whether every save that failed was an import's. `too_large`: the last
/// one was refused for that, which was said of the song by this name.
struct Retry {
    tries: u32,
    due: When,
    too_large: Option<String>,
    kind: Kind,
    keep_old_in: Option<PathBuf>,
    import: bool,
}

/// When a file whose save failed is tried again.
#[derive(Clone, Copy)]
enum When {
    At(Instant),
    /// Only as the app quits: until the song is changed, which saves it anyway, it is as too large as it was.
    AtQuit,
    /// A try is on its way.
    Underway,
}

/// A file whose next try is due ([`Retries::due`]).
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Due {
    pub path: PathBuf,
    pub kind: Kind,
    pub keep_old_in: Option<PathBuf>,
    pub import: bool,
}

impl Retries {
    /// A save of `path`, of this `kind`, failed at `now`: it is tried again later, keeping the
    /// file as it was in `keep_old_in` first if that save was to (and if an earlier one of the
    /// run was), and as an import's (`import`) until one of the user's own fails too. True the first
    /// time in a row, to tell the operator.
    pub fn failed(
        &mut self,
        path: &Path,
        now: Instant,
        kind: Kind,
        keep_old_in: Option<PathBuf>,
        import: bool,
    ) -> bool {
        let (retry, first) = self.once_more(path, kind, keep_old_in, import);
        retry.due = When::At(now + retry_after(retry.tries));
        // (Too large before: it can't be saved for another reason now.)
        let other_reason = retry.too_large.take();
        let told = other_reason.is_some() || first;
        self.no_longer_too_large.extend(other_reason);
        told
    }

    /// A save of `path`, a song, was refused as too large ([`Done::TooLarge`]): the song's next change
    /// saves it, and a quit tries it once more. True the first time in a row, to tell the operator, by this
    /// `name`.
    pub fn too_large(&mut self, path: &Path, name: &str, keep_old_in: Option<PathBuf>, import: bool) -> bool {
        let (retry, _) = self.once_more(path, Kind::Song, keep_old_in, import);
        retry.due = When::AtQuit;
        let first = retry.too_large.is_none();
        retry.too_large.get_or_insert_with(|| name.to_owned());
        first
    }

    /// One more save of `path` that failed, and whether it is the first in a row.
    fn once_more(&mut self, path: &Path, kind: Kind, keep_old_in: Option<PathBuf>, import: bool) -> (&mut Retry, bool) {
        let first = Retry { tries: 0, due: When::Underway, too_large: None, kind, keep_old_in: None, import };
        let retry = self.files.entry(path.to_path_buf()).or_insert(first);
        retry.tries += 1;
        retry.kind = kind;
        retry.import &= import;
        if keep_old_in.is_some() {
            retry.keep_old_in = keep_old_in;
        }
        let first = retry.tries == 1;
        (retry, first)
    }

    /// A save of `path` was written, or it is no longer the app's to write (deleted, read again
    /// from its file, held for a change made outside): no more tries. How many saves of it had
    /// failed, if any.
    pub fn done(&mut self, path: &Path) -> Option<u32> {
        let retry = self.files.remove(path)?;
        self.no_longer_too_large.extend(retry.too_large);
        Some(retry.tries)
    }

    /// The songs that were told as too large and aren't waiting for that any more, by the names they were told
    /// by, once: what was told of them goes. (Not one another song still has.)
    pub fn no_longer_too_large(&mut self) -> Vec<String> {
        let mut names = std::mem::take(&mut self.no_longer_too_large);
        names.retain(|name| !self.files.values().any(|retry| retry.too_large.as_ref() == Some(name)));
        names
    }

    /// The song files whose save waits to be tried again.
    pub fn songs(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().filter(|(_, retry)| retry.kind == Kind::Song).map(|(path, _)| path.as_path())
    }

    /// Whether the last save of `path` failed, and it is to be tried again.
    pub fn waits(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }

    /// Whether any save has failed and is to be tried again.
    pub fn any(&self) -> bool {
        !self.files.is_empty()
    }

    /// The same of what the operator made: an import's report is nothing of theirs.
    pub fn any_change(&self) -> bool {
        self.files.values().any(|retry| retry.kind != Kind::ImportReport)
    }

    /// The files whose next try is due at `now` (all of them, `at_once`, as a quit begins); each
    /// is counted as on its way until it is written or fails again.
    pub fn due(&mut self, now: Instant, at_once: bool) -> Vec<Due> {
        let mut due = Vec::new();
        for (path, retry) in &mut self.files {
            let is_due = match retry.due {
                When::At(at) => at_once || at <= now,
                When::AtQuit => at_once,
                When::Underway => false,
            };
            if is_due {
                retry.due = When::Underway;
                due.push(Due {
                    path: path.clone(),
                    kind: retry.kind,
                    keep_old_in: retry.keep_old_in.clone(),
                    import: retry.import,
                });
            }
        }
        due.sort();
        due
    }

    /// When the next try is due.
    pub fn next(&self) -> Option<Instant> {
        let at = |retry: &Retry| if let When::At(at) = retry.due { Some(at) } else { None };
        self.files.values().filter_map(at).min()
    }
}

impl Writer {
    /// What is still waiting is written, and the thread ends: nothing handed over after this is.
    pub fn finish(&mut self) {
        self.shared.lock().closing = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Writer {
    /// What is still waiting is written before the thread ends, and the app with it.
    fn drop(&mut self) {
        self.finish();
    }
}

/// How this thread's last save of a file left it, for a save of it handed over meanwhile
/// ([`Guard::AsLeft`]).
enum Left {
    As(Option<Stamp>),
    /// Left undone because the file changed outside: a later save of it waits on the operator too.
    Refused,
}

fn work(shared: &Shared, wake: &dyn Fn(), slow: Option<Duration>) {
    let mut left: HashMap<PathBuf, Left> = HashMap::new();
    // A folder files were renamed into whose list isn't flushed to the disk yet: flushed once
    // the next thing to do isn't another file into it, while this thread is still busy (so
    // quitting waits for it too).
    let mut unflushed: Option<PathBuf> = None;
    loop {
        let task = {
            let mut state = shared.lock();
            loop {
                if let Some(task) = state.queue.pop_front() {
                    state.taken += 1;
                    state.busy = Some(match &task {
                        Task::Save { save, .. } => Some((save.path.clone(), save.import)),
                        Task::Job { .. } => None,
                    });
                    break task;
                }
                if state.closing {
                    return;
                }
                state = shared.wait(state);
            }
        };
        let done = match task {
            Task::Save { seq, save } => {
                let folder = save.path.parent().map(Path::to_path_buf);
                let done = write_one(seq, save, &mut left, slow);
                if matches!(done, Done::Written { .. }) && folder != unflushed {
                    if let Some(other) = unflushed.take() {
                        crate::whole_file::flush_folder(&other);
                    }
                    unflushed = folder;
                }
                vec![done]
            }
            Task::Job { files, job, deletes } => {
                let problem = job(&AsLeft(&left)).err().map(Done::Problem);
                let deleted = deletes.map(|(seq, guards)| deleted(seq, files, guards, &mut left));
                deleted.into_iter().flatten().chain(problem).collect()
            }
        };
        if let Some(folder) = &unflushed {
            let more_into_it = matches!(
                shared.lock().queue.front(),
                Some(Task::Save { save, .. }) if save.path.parent() == Some(folder.as_path())
            );
            if !more_into_it {
                crate::whole_file::flush_folder(folder);
                unflushed = None;
            }
        }
        let tell = {
            let mut state = shared.lock();
            state.busy = None;
            let failed =
                done.iter().any(|done| !matches!(done, Done::Written { .. } | Done::Deleted { gone: true, .. }));
            state.done.extend(done);
            shared.changed.notify_all();
            failed || state.queue.is_empty()
        };
        if tell {
            wake();
        }
    }
}

/// What became of the files a job was to delete, and how it left them: gone, or, one still there, as
/// the app had it.
fn deleted(seq: u64, files: Vec<PathBuf>, guards: Vec<Guard>, left: &mut HashMap<PathBuf, Left>) -> Vec<Done> {
    let each = files.into_iter().zip(guards).map(|(path, guard)| {
        let gone = std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        if gone {
            left.insert(path.clone(), Left::As(None));
        } else if let Guard::Unchanged(then) = guard {
            left.insert(path.clone(), Left::As(then));
        }
        Done::Deleted { path, seq, gone }
    });
    each.collect()
}

/// Whether a file changed outside the app, by its guard: `left` is how this thread's saves left
/// theirs.
///
/// With what the file held noted ([`Stamp::is_close`]), it is read and set beside that too: a change
/// made just after the app's save may have left the file its date and size. An error if it can't be.
fn changed_outside(path: &Path, guard: &Guard, left: &HashMap<PathBuf, Left>) -> std::io::Result<bool> {
    let expected = match guard {
        Guard::Any => return Ok(false),
        Guard::Unchanged(then) => *then,
        Guard::AsLeft => match left.get(path) {
            Some(Left::As(then)) => *then,
            Some(Left::Refused) => return Ok(true),
            None => return Ok(false),
        },
    };
    if !outside::same(outside::stamp(path), expected) {
        return Ok(true);
    }
    expected.map_or(Ok(false), |then| Ok(!then.still_holds(path)?))
}

/// Writes one file, unless its guard says it changed outside the app.
fn write_one(seq: u64, save: Save, left: &mut HashMap<PathBuf, Left>, slow: Option<Duration>) -> Done {
    let Save { path, kind, guard, make_folder, keep_old_in, import, content } = save;
    if crate::whole_file::refuses(&path) {
        crate::applog::problem(
            "saving",
            &format!("did not write {}: it couldn't be read at the start", path.display()),
        );
        return Done::NotRead { path, seq, kind };
    }
    match changed_outside(&path, &guard, left) {
        Ok(false) => {}
        Ok(true) => {
            left.insert(path.clone(), Left::Refused);
            return Done::ChangedOutside { path, seq };
        }
        // It can't be read just now, so not whether it changed: tried again, as any failed save.
        Err(error) => {
            crate::applog::problem("saving", &format!("could not look at {}: {error}", path.display()));
            return Done::Failed { path, seq, kind, error, keep_old_in, import };
        }
    }
    if let Some(slow) = slow {
        std::thread::sleep(slow);
    }
    if kind == Kind::Song {
        crate::gear::here::stand_still("songs");
    }
    let bytes = content();
    if kind == Kind::Song && bytes.len() as u64 > crate::whole_file::largest_song() {
        let size = bytes.len();
        crate::applog::problem("saving", &format!("did not write {}: too large ({size} bytes)", path.display()));
        return Done::TooLarge { path, seq, keep_old_in, import };
    }
    let temporary = kind.temporary(&path);
    let written = (|| {
        if let Some(folder) = &keep_old_in
            && path.is_file()
        {
            keep_copy(&path, folder)?;
        }
        if make_folder && let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if let Some(what) = kind.kept_if_changed() {
            crate::whole_file::keep_changed_elsewhere(&path, what, &bytes);
        }
        crate::whole_file::replace(&path, &temporary, &bytes)
    })();
    let stamp = outside::stamp(&path);
    match written {
        Ok(()) => {
            // A song or theme with what this thread wrote, so a change made straight after it is told
            // apart. (The other files aren't watched, only looked at before the next save.)
            if kind.kept_if_changed().is_some() {
                crate::whole_file::note_written(&path, stamp, &bytes);
            }
            let watched = matches!(kind, Kind::Song | Kind::Theme);
            let stamp = stamp.map(|stamp| if watched { stamp.holding(&bytes) } else { stamp });
            left.insert(path.clone(), Left::As(stamp));
            Done::Written { path, seq, stamp }
        }
        Err(error) => {
            // The file is as it was: as it was known to be, where that says more.
            let known = match (&guard, left.get(&path)) {
                (Guard::Unchanged(then), _) | (Guard::AsLeft, Some(Left::As(then))) => *then,
                _ => None,
            };
            left.insert(path.clone(), Left::As(if outside::same(known, stamp) { known } else { stamp }));
            // `replace` took its half-written file away.
            crate::applog::problem("saving", &format!("could not write {}: {error}", path.display()));
            Done::Failed { path, seq, kind, error, keep_old_in, import }
        }
    }
}

/// Copies a file into a folder (made if need be), never over a file there: `song 2.sppres` when
/// `song.sppres` is there already.
fn keep_copy(file: &Path, folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let name = file.file_name().map_or_else(|| "file".into(), |name| name.to_string_lossy().into_owned());
    let (stem, ending) = name.rsplit_once('.').unwrap_or((name.as_str(), ""));
    let target = std::iter::once(folder.join(&name))
        .chain((2..).map(|n| folder.join(format!("{stem} {n}.{ending}"))))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .ok_or_else(|| std::io::Error::other("no free name"))?;
    std::fs::copy(file, &target).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = crate::test_folder::folder().join(format!("softpresenter-writer-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A job that moves files asks, once the saves before it are done, whether each is still as
    /// the app has it: as last read, or as its own save left it, and not one kept from a save.
    #[test]
    fn a_job_is_told_which_files_changed_outside_the_app() {
        let dir = TempDir::new("checking");
        let files =
            ["read", "read, changed", "saved", "saved, changed", "refused", "gone"].map(|name| dir.0.join(name));
        let [read, read_changed, saved, saved_changed, refused, gone] = files.clone();
        files.iter().for_each(|file| std::fs::write(file, "as read").unwrap());
        let seen = |file: &Path| Guard::Unchanged(outside::stamp(file));
        let guards = [seen(&read), seen(&read_changed), Guard::AsLeft, Guard::AsLeft, Guard::AsLeft, seen(&gone)];
        let refused_as = seen(&refused);
        for file in [&read_changed, &refused] {
            std::fs::write(file, "changed outside").unwrap();
        }
        std::fs::remove_file(&gone).unwrap();
        let writer = quiet();
        for file in [&saved, &saved_changed] {
            writer.write(Save::new(file.clone(), Kind::Song, Guard::Any, || b"the app's save".to_vec()));
        }
        writer.write(Save::new(refused, Kind::Song, refused_as, || b"never written".to_vec()));
        writer.then(vec![saved_changed.clone()], move || {
            std::fs::write(saved_changed, "changed after the save").map_err(|e| e.to_string())
        });
        let (tx, rx) = mpsc::channel();
        writer.then_checking(files.to_vec(), move |left| {
            let same: Vec<bool> = files.iter().zip(&guards).map(|(file, guard)| left.unchanged(file, guard)).collect();
            tx.send(same).map_err(|e| e.to_string())
        });
        assert_eq!(rx.recv().unwrap(), [true, false, true, false, false, false]);
    }

    fn quiet() -> Writer {
        Writer::spawn(Box::new(|| {}), None)
    }

    /// A quit names each file the writer still holds after its limit, for the notices and for the next
    /// start (should the app be ended before it is written), and takes each name back once it is; one
    /// whose save failed for good keeps its name.
    #[test]
    fn a_quit_names_what_the_writer_still_holds_until_it_is_written() {
        let _alone = last_run::alone();
        let dir = TempDir::new("slow-quit");
        let [stuck, behind, fails] =
            ["slow-stuck", "slow-behind", "slow-fails"].map(|name| dir.0.join(format!("{name}.sppres")));
        let name = |path: &Path| path.file_stem().unwrap().to_string_lossy().into_owned();
        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("slow-")).collect() };
        let writer = quiet();
        let (answer, answers) = mpsc::channel::<()>();
        writer.write(Save::new(stuck.clone(), Kind::Song, Guard::Any, move || {
            let _ = answers.recv();
            b"stuck".to_vec()
        }));
        writer.write(Save::new(behind.clone(), Kind::Song, Guard::Any, || b"behind".to_vec()));
        // (A folder is in its way.)
        std::fs::create_dir(&fails).unwrap();
        writer.write(Save::new(fails.clone(), Kind::Song, Guard::Any, || b"fails".to_vec()));
        writer.then(vec![], || Ok(()));

        let mut slow = Slow::default();
        slow.look(&writer, Instant::now(), name);
        assert!(slow.files().next().is_none() && named().is_empty(), "not before its limit");
        let since = Instant::now();
        let seen = std::cell::RefCell::new(Vec::<String>::new());
        std::thread::scope(|scope| {
            let (tell, told) = mpsc::channel::<()>();
            scope.spawn(move || {
                let _ = told.recv();
                drop(answer);
            });
            slow.drain(&writer, since, name, || {
                // (The writer may have begun only after the first look.)
                if seen.borrow().is_empty() {
                    seen.borrow_mut().extend(named());
                }
                if !seen.borrow().is_empty() {
                    let _ = tell.send(());
                }
            });
        });
        assert!(since.elapsed() >= LEAVE_WITHIN);
        assert_eq!(seen.into_inner(), ["slow-fails", "slow-behind", "slow-stuck"]);
        assert!(named().is_empty(), "all are done: {:?}", named());
        assert!(slow.files().next().is_none());
        assert_eq!(std::fs::read(&stuck).unwrap(), b"stuck");
        assert_eq!(std::fs::read(&behind).unwrap(), b"behind");

        // Named, then lost for good: the name stays, though the writer holds it no more, also when
        // another file of that name is written; until a later save of the file itself comes through.
        last_run::not_saved("slow-fails");
        slow.named.push((fails.clone(), "slow-fails".to_owned()));
        slow.lost(&fails, "slow-fails", false);
        slow.named.push((dir.0.join("twin.sppres"), "slow-fails".to_owned()));
        slow.look(&writer, since, name);
        assert!(slow.files().next().is_none(), "the twin is written");
        assert_eq!(named(), ["slow-fails"]);
        slow.settled(&stuck);
        assert_eq!(named(), ["slow-fails"]);
        slow.settled(&fails);
        assert!(named().is_empty());

        // An import's song isn't named by itself while the writer goes on, however long the quit takes:
        // only once it has stood still at one file for a moment.
        let (answer, answers) = mpsc::channel::<()>();
        let (began, begins) = mpsc::channel::<()>();
        let mut save = Save::new(stuck, Kind::Song, Guard::Any, move || {
            let _ = began.send(());
            let _ = answers.recv();
            b"stuck".to_vec()
        });
        save.import = true;
        writer.write(save);
        begins.recv().unwrap();
        slow.look(&writer, since, name);
        let going_on = (named(), slow.import.is_some());
        assert!(!slow.stands_still());
        std::thread::sleep(Slow::EVERY + Duration::from_millis(100));
        slow.look(&writer, since, name);
        let standing = (named(), slow.import.is_some());
        assert!(slow.stands_still());
        drop(answer);
        writer.drain();
        slow.look(&writer, since, name);
        assert_eq!(going_on, (vec![], true), "the import as a whole");
        assert_eq!(standing, (vec!["slow-stuck".to_owned()], false), "each");
        assert!(named().is_empty());
    }

    /// Behind a long import that is still being written, what the user changed is named all the same,
    /// one of the import's own songs too; the import's songs only as the one import.
    #[test]
    fn a_quit_names_the_users_own_changes_behind_an_import_that_goes_on() {
        let _alone = last_run::alone();
        let dir = TempDir::new("own-behind");
        let file = |name: &str| dir.0.join(format!("{name}.sppres"));
        let name = |path: &Path| path.file_stem().unwrap().to_string_lossy().into_owned();
        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("behind-")).collect() };
        // Fifteen seconds and more for all.
        let writer = Writer::spawn(Box::new(|| {}), Some(Duration::from_millis(150)));
        let since = Instant::now();
        let mut slow = Slow::default();
        for number in 0..100 {
            let mut save = Save::new(file(&format!("behind-{number}")), Kind::Song, Guard::Any, || b"theirs".to_vec());
            save.import = true;
            writer.write(save);
        }
        writer.write(Save::new(file("behind-own"), Kind::Song, Guard::Any, || b"own".to_vec()));
        writer.write(Save::new(file("behind-95"), Kind::Song, Guard::Any, || b"own".to_vec()));
        slow.look(&writer, since, name);
        assert!(named().is_empty(), "not before its limit");
        std::thread::sleep(LEAVE_WITHIN.saturating_sub(since.elapsed()));
        slow.look(&writer, since, name);
        assert_eq!(named(), ["behind-95", "behind-own"]);
        assert_eq!(slow.files().count(), 2);
        assert!(slow.import.is_some(), "the import as a whole");
        writer.drain();
        slow.look(&writer, since, name);
        assert!(named().is_empty() && slow.import.is_none() && slow.files().next().is_none());
        assert_eq!(std::fs::read(file("behind-95")).unwrap(), b"own");
    }

    /// Behind the many saves of a tidy, say, which are as much the user's own, what was changed last is
    /// named, also once all places are taken; one line stands for those there is no place for.
    #[test]
    fn a_quit_names_the_last_changes_behind_many_saves_and_the_rest_in_one_line() {
        let _alone = last_run::alone();
        let dir = TempDir::new("many-own");
        let file = |name: &str| dir.0.join(format!("{name}.sppres"));
        let name = |path: &Path| path.file_stem().unwrap().to_string_lossy().into_owned();
        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("bulk-")).collect() };
        // It stands still at the first, so all the others wait, however busy the computer is.
        let writer = quiet();
        let (answer, answers) = mpsc::channel::<()>();
        writer.write(Save::new(file("bulk-first"), Kind::Song, Guard::Any, move || {
            let _ = answers.recv();
            b"own".to_vec()
        }));
        let write = |name: &str| writer.write(Save::new(file(name), Kind::Song, Guard::Any, || b"own".to_vec()));
        for number in 1..60 {
            write(&format!("bulk-{number}"));
        }
        write("bulk-edit");
        let since = Instant::now().checked_sub(LEAVE_WITHIN).expect("the computer has run for longer");
        let mut slow = Slow::default();
        slow.look(&writer, since, name);
        let (first, at) = (named(), writer.at());
        let one_line = slow.others.is_some() && slow.import.is_none();
        // Changed once all places are taken.
        write("bulk-later");
        std::thread::sleep(Slow::EVERY + Duration::from_millis(50));
        slow.look(&writer, since, name);
        let then = named();
        drop(answer);
        assert!(["bulk-later", "bulk-edit"].iter().all(|name| then.iter().any(|named| named == name)), "{then:?}");
        assert_eq!((first.len(), first[0].as_str(), then.len()), (Slow::MOST, "bulk-edit", Slow::MOST));
        assert!(one_line, "one line for the rest");
        assert_eq!(at, Some(file("bulk-first")), "the log's line names what the disk stands still at");
        writer.drain();
        slow.look(&writer, since, name);
        assert!(named().is_empty() && slow.others.is_none() && slow.files().next().is_none());
    }

    /// Titles so long that there is room for a dozen: the last changes are named, and stay so while the
    /// writer stands still, with one line for the rest. Two titles alike as far as the note has them are
    /// one name there, which stays until both files are written.
    #[test]
    fn a_quit_names_what_it_can_of_long_titles_and_one_name_for_two_until_both_are_written() {
        let _alone = last_run::alone();
        let dir = TempDir::new("long-titles");
        let words = "Господь ".repeat(38);
        let name = |path: &Path| match path.file_stem().unwrap().to_string_lossy().into_owned() {
            // (Alike but for their ends.)
            twin if twin.starts_with("twin") => format!("long-twin {words}{twin}"),
            other => format!("long-{other} {words}"),
        };
        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("long-")).collect() };
        let writer = quiet();
        // A save that stands still until it is answered.
        let still = |stem: &str| {
            let ((answer, answers), (began, begins)) = (mpsc::channel::<()>(), mpsc::channel::<()>());
            let path = dir.0.join(format!("{stem}.sppres"));
            writer.write(Save::new(path.clone(), Kind::Song, Guard::Any, move || {
                let _ = began.send(());
                let _ = answers.recv();
                b"own".to_vec()
            }));
            (path, answer, begins)
        };
        let (_, first, _begins) = still("first");
        for number in 0..18 {
            let path = dir.0.join(format!("{number}.sppres"));
            writer.write(Save::new(path, Kind::Song, Guard::Any, || b"own".to_vec()));
        }
        let twin = dir.0.join("twin-1.sppres");
        writer.write(Save::new(twin.clone(), Kind::Song, Guard::Any, || b"own".to_vec()));
        let (other_twin, last, last_begins) = still("twin-2");
        let since = Instant::now().checked_sub(LEAVE_WITHIN).expect("the computer has run for longer");
        let mut slow = Slow::default();
        let mut looks = Vec::new();
        for _ in 0..2 {
            slow.look(&writer, since, name);
            looks.push((named(), slow.others.is_some(), slow.names(&twin) && slow.names(&other_twin)));
            std::thread::sleep(Slow::EVERY + Duration::from_millis(50));
        }
        // All but the other twin are written.
        drop(first);
        last_begins.recv().unwrap();
        slow.look(&writer, since, name);
        let (one_left, others) = (named(), slow.others.is_some());
        drop(last);
        writer.drain();
        slow.look(&writer, since, name);
        let twins = last_run::in_a_line(&name(&twin));
        for (names, others, both) in &looks {
            assert_eq!(names.first(), Some(&twins), "the last change");
            assert!(names.len() > 5 && names.len() < 19 && *others && *both, "{names:?}");
        }
        // (One more may have found room, where another test's name went.)
        assert!(looks[1].0.starts_with(&looks[0].0), "{looks:?}");
        assert_eq!((one_left, others), (vec![twins], false), "the other twin still waits");
        assert!(named().is_empty() && slow.others.is_none());
    }

    /// A change that could be saved nowhere takes the room of those that only wait: "other changes" stands
    /// for them at once, and for those saved nowhere there is no room for either, until these are saved.
    #[test]
    fn a_change_saved_nowhere_is_named_before_those_that_wait_and_none_goes_unsaid() {
        let _alone = last_run::alone();
        let file = |number: usize| PathBuf::from(format!("{number}.sppres"));
        let title = |number: usize| format!("long-{number} {}", "Господь ".repeat(38));
        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("long-")).collect() };
        let mut slow = Slow::default();
        // Filled with long titles, then to the brim with short ones.
        let mut waiting = 0;
        for long in [true, false] {
            while slow.add(&file(waiting), |_| if long { title(waiting) } else { format!("long-{waiting}") }) {
                waiting += 1;
            }
        }
        let full = (slow.others.is_none(), waiting < Slow::MOST);
        slow.lost(&file(100), &title(100), false);
        let (one, said) = (named(), slow.others.is_some());
        for number in 101..120 {
            slow.lost(&file(number), &title(number), false);
        }
        let unsaid = (slow.unsaid.len(), slow.named.len());
        // Nothing waits any more; then each is saved after all.
        let since = Instant::now().checked_sub(LEAVE_WITHIN).expect("the computer has run for longer");
        slow.look(&quiet(), since, |_| String::new());
        let still_said = slow.others.is_some();
        (100..120).for_each(|number| slow.settled(&file(number)));
        assert_eq!(full, (true, true));
        assert!(one.contains(&last_run::in_a_line(&title(100))) && said, "{one:?}");
        assert!(unsaid.0 > 0 && unsaid.1 == 0 && still_said, "{unsaid:?}");
        assert!(named().is_empty() && slow.others.is_none(), "without another look");
    }

    /// A change that takes the place of an import's save still waiting is the user's.
    #[test]
    fn a_change_over_an_imports_waiting_save_is_the_users() {
        let dir = TempDir::new("own-over");
        let [first, song] = ["first", "song"].map(|name| dir.0.join(format!("{name}.sppres")));
        let writer = quiet();
        let (answer, answers) = mpsc::channel::<()>();
        let (began, begins) = mpsc::channel::<()>();
        let import = |mut save: Save| {
            save.import = true;
            writer.write(save);
        };
        import(Save::new(first.clone(), Kind::Song, Guard::Any, move || {
            let _ = began.send(());
            let _ = answers.recv();
            b"first".to_vec()
        }));
        begins.recv().unwrap();
        import(Save::new(song.clone(), Kind::Song, Guard::Any, || b"theirs".to_vec()));
        let before = writer.unwritten();
        writer.write(Save::new(song.clone(), Kind::Song, Guard::Any, || b"own".to_vec()));
        let (left, after) = (writer.left(), writer.unwritten());
        drop(answer);
        writer.drain();
        assert_eq!(before, (vec![], vec![song.clone(), first.clone()]));
        assert_eq!((left, after), (2, (vec![song.clone()], vec![first])));
        assert_eq!(std::fs::read(song).unwrap(), b"own");
    }

    /// An import's song whose save failed is the import's still when it is tried again, behind what the
    /// user changed; one the user has changed too is the user's, whichever save failed last. One that can
    /// be saved nowhere is told as the import, and takes no name's room.
    #[test]
    fn an_imports_save_tried_again_is_still_the_imports() {
        let _alone = last_run::alone();
        let dir = TempDir::new("import-again");
        let [first, song, changed, own] =
            ["first", "song", "changed", "own"].map(|name| dir.0.join(format!("again-{name}.sppres")));
        let writer = quiet();
        let save = |file: &Path, import: bool| {
            let mut save = Save::new(file.to_path_buf(), Kind::Song, Guard::Any, || b"song".to_vec());
            save.import = import;
            writer.write(save);
        };
        // (Folders are in their way.)
        for file in [&song, &changed] {
            std::fs::create_dir(file).unwrap();
        }
        for (file, import) in [(&song, true), (&changed, true), (&changed, false), (&changed, true)] {
            save(file, import);
            writer.drain();
        }
        let mut retries = Retries::default();
        for done in writer.finished() {
            let Done::Failed { path, kind, keep_old_in, import, .. } = done else { panic!("each failed") };
            retries.failed(&path, Instant::now(), kind, keep_old_in, import);
        }
        let due = retries.due(Instant::now(), true);
        assert_eq!(
            due.iter().map(|due| (&due.path, due.import)).collect::<Vec<_>>(),
            [(&changed, false), (&song, true)]
        );

        // As a quit hands them over: the user's change, then those tried again.
        let hold = hold(&writer);
        save(&own, false);
        due.iter().for_each(|due| save(&due.path, due.import));
        // (Over a change of the user's that waits, it stays the user's.)
        save(&first, false);
        save(&first, true);
        let unwritten = writer.unwritten();
        drop(hold);
        writer.drain();
        assert_eq!(unwritten, (vec![first, changed, own.clone()], vec![song.clone()]));

        let named =
            || -> Vec<String> { last_run::lost().into_iter().filter(|name| name.starts_with("again-")).collect() };
        let mut slow = Slow::default();
        slow.lost(&song, "again-song", true);
        slow.lost(&own, "again-own", false);
        let told = (named(), slow.import.is_some());
        slow.settled(&song);
        let settled = slow.import.is_some();
        slow.settled(&own);
        assert_eq!((told, settled), ((vec!["again-own".to_owned()], true), false));
        assert!(named().is_empty());
    }

    /// In one quit a save fails and what the app has is kept, the file is changed again, and that save
    /// fails too: the newer change is kept as well. Not one handed over before the file was kept: what
    /// was kept is newer.
    #[test]
    fn a_change_made_after_a_failed_save_was_kept_is_kept_too() {
        let dir = TempDir::new("kept-failed");
        let file = dir.0.join("song.sppres");
        // (A folder is in its way.)
        std::fs::create_dir(&file).unwrap();
        let writer = quiet();
        let fail = || {
            writer.write(Save::new(file.clone(), Kind::Song, Guard::Any, || b"song".to_vec()));
            writer.drain();
            match writer.finished().as_slice() {
                [Done::Failed { seq, .. }] => *seq,
                _ => panic!("one save failed"),
            }
        };
        let mut kept = KeptFailed::default();
        let (first, second) = (fail(), fail());
        assert!(kept.is_new(&file, first, writer.handed()));
        assert!(!kept.is_new(&file, second, writer.handed()), "handed over before the file was kept");
        let third = fail();
        assert!(kept.is_new(&file, third, writer.handed()), "changed since");
        assert!(!kept.is_new(&file, third, writer.handed()), "once");
        assert!(kept.is_new(&dir.0.join("other.sppres"), first, writer.handed()), "each file by itself");
    }

    #[test]
    fn a_quits_notice_lists_the_first_few_it_waits_for() {
        let names: Vec<String> = (1..=6).map(|n| n.to_string()).collect();
        assert_eq!(listed(&names[..2]), "1, 2");
        assert_eq!(listed(&names[..5]), "1, 2, 3, 4, 5");
        assert_eq!(listed(&names), "1, 2, 3, 4, 5, \u{2026}");
    }

    #[test]
    fn a_burst_of_settings_changes_is_written_a_few_times_and_the_last_always() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let dir = TempDir::new("paced");
        let path = dir.0.join("preferences.json");
        let writer = quiet();
        let written = Arc::new(AtomicUsize::new(0));
        let save = |n: u64| {
            let written = written.clone();
            Save::new(path.clone(), Kind::Settings(crate::whole_file::What::Settings), Guard::Any, move || {
                written.fetch_add(1, SeqCst);
                n.to_string().into_bytes()
            })
        };
        let on_disk = || std::fs::read_to_string(&path).unwrap_or_default();
        let mut paced = Paced::default();
        // Thirty changes in a second, as a slider dragged makes them, the loop looking at the
        // clock after each, and the writer keeping up (so each save handed over is a file
        // written, not one the writer's queue let a later one take the place of).
        let t0 = Instant::now();
        for n in 0..30 {
            let now = t0 + Duration::from_millis(n * 1000 / 30);
            paced.save(&writer, save(n), now);
            assert!(paced.tick(&writer, now).is_none_or(|due| due > now), "nothing due is left waiting");
            writer.drain();
        }
        // The last change goes once its time comes, and then nothing waits.
        let end = t0 + Duration::from_secs(1);
        let due = paced.tick(&writer, end).expect("the last change waits for its time");
        assert!(due <= end + PACE);
        assert_eq!(paced.tick(&writer, due), None);
        writer.drain();
        assert_eq!(on_disk(), "29", "the last change is on disk");
        let times = written.load(SeqCst);
        let most = 1 + (1000 / PACE.as_millis()) as usize + 1;
        assert!((2..=most).contains(&times), "written {times} times, not at most {most}");
        // At quit, a change waiting for its time is handed over at once.
        paced.save(&writer, save(30), due + Duration::from_millis(1));
        assert_eq!(on_disk(), "29", "it waits");
        paced.flush(&writer);
        writer.drain();
        assert_eq!(on_disk(), "30", "on disk at quit");
        assert_eq!(paced.tick(&writer, Instant::now()), None);
    }

    #[test]
    fn a_failed_save_is_tried_again_later_and_later_until_one_is_written() {
        // The waits: a second, then twice as long each time, never more than a minute.
        let waits: Vec<u64> = (1..=9).map(|tries| retry_after(tries).as_secs()).collect();
        assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
        assert_eq!(retry_after(u32::MAX), RETRY_MOST);
        let (song, theme) = (Path::new("/l/Songs/a.sppres"), Path::new("/l/Themes/b.sptheme"));
        let mut retries = Retries::default();
        let t0 = Instant::now();
        let report = Path::new("/l/Imports/report.json");
        retries.failed(report, t0, Kind::ImportReport, None, true);
        assert!(retries.any() && !retries.any_change(), "an import's report is no change of the operator's");
        retries.done(report);
        let backup = PathBuf::from("/l/Backup before tidying 2026-11-27");
        let due =
            |path: &Path, kind: Kind, keep_old_in| Due { path: path.to_path_buf(), kind, keep_old_in, import: false };
        assert!(retries.failed(song, t0, Kind::Song, Some(backup.clone()), false), "the first failure is told");
        assert!(retries.any_change());
        assert_eq!(retries.next(), Some(t0 + Duration::from_secs(1)));
        assert!(retries.due(t0, false).is_empty(), "not yet");
        let at = t0 + Duration::from_secs(1);
        assert_eq!(
            retries.due(at, false),
            [due(song, Kind::Song, Some(backup.clone()))],
            "tried again after a second, keeping the old file where the first save was to"
        );
        assert_eq!(retries.next(), None, "on its way, nothing else is due");
        assert!(retries.due(at + Duration::from_secs(5), false).is_empty(), "never twice at once");
        // It fails again: not told again, and it waits twice as long.
        assert!(!retries.failed(song, at, Kind::Song, None, false));
        assert_eq!(retries.next(), Some(at + Duration::from_secs(2)));
        // Another file fails meanwhile; a quit tries every file at once, whatever its wait.
        // A settings file too, which the app makes its save of again from what it has then.
        let timers = Path::new("/l/timers.json");
        let what = Kind::Settings(crate::whole_file::What::Timers);
        assert!(retries.failed(theme, at, Kind::Theme, None, false));
        assert!(retries.failed(timers, at, what, None, false));
        assert_eq!(
            retries.due(at, true),
            [due(song, Kind::Song, Some(backup)), due(theme, Kind::Theme, None), due(timers, what, None)],
            "the backup folder kept across tries, and each file's kind"
        );
        // Written at last: no more tries, and how many failed is said.
        assert_eq!(retries.done(song), Some(2));
        assert_eq!(retries.done(song), None);
        // A song too large isn't tried by the clock, as it is no smaller for that, only as the app
        // quits. Told once, and so is another trouble after it.
        assert!(retries.too_large(song, "Tables", None, false), "told");
        assert!(!retries.too_large(song, "Tables, renamed", None, false), "once");
        assert_eq!(retries.no_longer_too_large(), [""; 0]);
        assert!(retries.waits(song) && retries.any_change(), "its change isn't saved");
        assert_eq!(retries.next(), None);
        assert!(retries.due(at + Duration::from_secs(3600), false).is_empty());
        assert_eq!(retries.due(at, true), [due(song, Kind::Song, None)]);
        assert!(retries.due(at, true).is_empty(), "never twice at once");
        assert!(retries.failed(song, at, Kind::Song, None, false), "a full disk, say");
        assert_eq!(retries.no_longer_too_large(), ["Tables"], "by the name it was told by");
        assert!(retries.next().is_some());
        assert!(retries.too_large(song, "Tables", None, false), "told, whatever failed before");
        let other = Path::new("/l/Songs/c.sppres");
        assert!(retries.too_large(other, "Tables", None, false), "another of the same name");
        assert_eq!(retries.done(song), Some(4));
        assert_eq!(retries.no_longer_too_large(), [""; 0], "still so of the other");
        retries.done(other);
        assert_eq!(retries.no_longer_too_large(), ["Tables"]);
        assert_eq!(retries.no_longer_too_large(), [""; 0], "once");
        // Failing again later starts from a second, and is told again.
        assert!(retries.failed(song, at, Kind::Song, None, false));
        assert_eq!(retries.next(), Some(at + Duration::from_secs(1)));
        assert_eq!(retries.due(at + Duration::from_secs(1), false)[0], due(song, Kind::Song, None));
    }

    fn save(path: &Path, text: &str, guard: Guard) -> Save {
        let text = text.to_owned();
        Save::new(path.to_owned(), Kind::Song, guard, move || text.into_bytes())
    }

    /// Holds the writer at a job until the sender is dropped or sends, so what is handed over
    /// meanwhile waits in the queue.
    fn hold(writer: &Writer) -> mpsc::Sender<()> {
        let (go, wait) = mpsc::channel::<()>();
        let (held, is_held) = mpsc::channel::<()>();
        writer.then(Vec::new(), move || {
            let _ = held.send(());
            let _ = wait.recv();
            Ok(())
        });
        is_held.recv().unwrap();
        go
    }

    fn written(done: &[Done]) -> Vec<(String, u64)> {
        done.iter()
            .filter_map(|done| match done {
                Done::Written { path, seq, .. } => Some((path.file_name()?.to_string_lossy().into_owned(), *seq)),
                _ => None,
            })
            .collect()
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn files_are_written_whole_in_the_order_they_were_handed_over() {
        let dir = TempDir::new("order");
        let writer = quiet();
        let go = hold(&writer);
        let a = writer.write(save(&dir.0.join("a.sppres"), "A", Guard::Unchanged(None)));
        let playlists = dir.0.join("services.json");
        let p = writer.write(Save::new(playlists.clone(), Kind::Playlists, Guard::Any, || b"P".to_vec()));
        let b = writer.write(save(&dir.0.join("b.sppres"), "B", Guard::Any));
        assert_eq!(writer.left(), 4, "three saves wait behind the held job");
        drop(go);
        writer.drain();
        assert!(writer.is_idle());
        let done = writer.finished();
        assert_eq!(
            written(&done),
            [("a.sppres".to_owned(), a), ("services.json".to_owned(), p), ("b.sppres".to_owned(), b)]
        );
        assert_eq!(std::fs::read_to_string(&playlists).unwrap(), "P");
        // Nothing half-written is left beside them.
        assert_eq!(files_in(&dir.0), ["a.sppres", "b.sppres", "services.json"]);
        // A half-written song is named as the library tidy knows it, and so is a settings file.
        assert_eq!(Kind::Song.temporary(Path::new("/l/Songs/a.sppres")), Path::new("/l/Songs/.a.sppres.saving"));
        assert_eq!(Kind::Playlists.temporary(Path::new("/l/services.json")), Path::new("/l/services.json.part"));
    }

    #[test]
    fn a_file_saved_again_while_its_save_waits_last_is_written_once_and_last_wins() {
        let dir = TempDir::new("coalesce");
        let (a, b) = (dir.0.join("a.sppres"), dir.0.join("b.sppres"));
        let writer = quiet();
        let go = hold(&writer);
        writer.write(save(&a, "one", Guard::Any));
        let second = writer.write(save(&a, "two", Guard::Any));
        assert_eq!(writer.left(), 2, "the second took the first's place");
        drop(go);
        writer.drain();
        assert_eq!(written(&writer.finished()), [("a.sppres".to_owned(), second)]);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "two");
        // With another file between them, both are written, in order: the other file never
        // lands before the first save it followed.
        let go = hold(&writer);
        let one = writer.write(save(&a, "three", Guard::Any));
        let other = writer.write(save(&b, "B", Guard::Any));
        let four = writer.write(save(&a, "four", Guard::Any));
        drop(go);
        writer.drain();
        assert_eq!(
            written(&writer.finished()),
            [("a.sppres".to_owned(), one), ("b.sppres".to_owned(), other), ("a.sppres".to_owned(), four)]
        );
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "four");
    }

    #[test]
    fn a_job_handed_over_after_a_save_finds_it_written() {
        // As a deleted song's file goes to the Trash after its last save, never before (when the
        // save would make the file again afterwards).
        let dir = TempDir::new("after");
        let a = dir.0.join("a.sppres");
        let writer = quiet();
        let go = hold(&writer);
        writer.write(save(&a, "new song", Guard::Unchanged(None)));
        let (seen_tx, seen) = mpsc::channel();
        let gone = a.clone();
        writer.then(vec![a.clone()], move || {
            let _ = seen_tx.send(std::fs::read_to_string(&gone).ok());
            std::fs::remove_file(&gone).map_err(|e| e.to_string())
        });
        writer.then(Vec::new(), || Err("the second job says so".to_owned()));
        drop(go);
        writer.drain();
        assert_eq!(seen.recv().unwrap().as_deref(), Some("new song"));
        assert!(!a.exists(), "the job came after the save");
        let done = writer.finished();
        assert!(matches!(done.last(), Some(Done::Problem(said)) if said == "the second job says so"), "{done:?}");
    }

    #[test]
    fn everything_handed_over_is_written_before_the_app_closes() {
        let dir = TempDir::new("drain");
        let writer = Writer::spawn(Box::new(|| {}), Some(Duration::from_millis(5)));
        for n in 0..20 {
            writer.write(save(&dir.0.join(format!("{n:02}.sppres")), &n.to_string(), Guard::Any));
        }
        assert!(writer.left() > 0, "slow writes are still waiting");
        // Quitting waits (`drain`); a writer let go writes what is left before it goes.
        drop(writer);
        assert_eq!(files_in(&dir.0).len(), 20);
        assert_eq!(std::fs::read_to_string(dir.0.join("19.sppres")).unwrap(), "19");
        let writer = Writer::spawn(Box::new(|| {}), Some(Duration::from_millis(5)));
        for n in 20..30 {
            writer.write(save(&dir.0.join(format!("{n:02}.sppres")), "x", Guard::Any));
        }
        writer.drain();
        assert!(writer.is_idle());
        assert_eq!(files_in(&dir.0).len(), 30);
    }

    #[test]
    fn a_file_that_cannot_be_written_is_said_and_the_rest_still_are() {
        let dir = TempDir::new("failed");
        let (woken_tx, woken) = mpsc::channel();
        let writer = Writer::spawn(
            Box::new(move || {
                let _ = woken_tx.send(());
            }),
            None,
        );
        let nowhere = dir.0.join("gone").join("song.sppres");
        let bad = writer.write(save(&nowhere, "x", Guard::Any));
        let fine = dir.0.join("fine.sppres");
        writer.write(save(&fine, "fine", Guard::Any));
        writer.drain();
        woken.recv_timeout(Duration::from_secs(5)).expect("the main thread is woken");
        let done = writer.finished();
        let failed = done.iter().find_map(|done| match done {
            Done::Failed { path, seq, kind, error, .. } => Some((path.clone(), *seq, *kind, error.kind())),
            _ => None,
        });
        assert_eq!(failed, Some((nowhere.clone(), bad, Kind::Song, std::io::ErrorKind::NotFound)));
        assert_eq!(std::fs::read_to_string(&fine).unwrap(), "fine");
        assert_eq!(files_in(&dir.0), ["fine.sppres"], "no half-written file is left");
        // A folder of the app's own is made for its file.
        let mut made = save(&nowhere, "made", Guard::Any);
        made.make_folder = true;
        writer.write(made);
        writer.drain();
        assert_eq!(std::fs::read_to_string(&nowhere).unwrap(), "made");
    }

    /// What a quit leans on (`App::quit`): once the writer says it is idle, everything it did is
    /// there to take, a save that failed as the last one ended included, never handed over a
    /// moment after.
    #[test]
    fn once_the_writer_is_idle_a_save_that_failed_last_is_there_to_take() {
        let dir = TempDir::new("idle");
        let writer = quiet();
        for n in 0..200 {
            writer.write(save(&dir.0.join(format!("{n}.sppres")), "fine", Guard::Any));
            writer.write(save(&dir.0.join("gone").join(format!("{n}.sppres")), "x", Guard::Any));
            while !writer.is_idle() {
                std::thread::yield_now();
            }
            let done = writer.finished();
            assert!(
                matches!(done.as_slice(), [.., Done::Failed { .. }]),
                "try {n}: the failure is there once the writer is idle: {done:?}"
            );
        }
    }

    #[test]
    fn a_save_kept_from_a_file_changed_outside_waits_on_the_operator() {
        let dir = TempDir::new("outside");
        let a = dir.0.join("a.sppres");
        std::fs::write(&a, "read").unwrap();
        let seen = outside::stamp(&a);
        let writer = quiet();
        let go = hold(&writer);
        let first = writer.write(save(&a, "mine", Guard::Unchanged(seen)));
        // Another save of it, with another file between (so not merged): it follows the first.
        writer.write(save(&dir.0.join("b.sppres"), "b", Guard::Any));
        let second = writer.write(save(&a, "mine again", Guard::AsLeft));
        // Someone changes the file while the saves wait.
        std::fs::write(&a, "changed outside, longer").unwrap();
        drop(go);
        writer.drain();
        let refused: Vec<u64> = writer
            .finished()
            .iter()
            .filter_map(|done| match done {
                Done::ChangedOutside { seq, .. } => Some(*seq),
                _ => None,
            })
            .collect();
        assert_eq!(refused, [first, second]);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "changed outside, longer", "never saved over");
        // Keep mine goes over it.
        writer.write(save(&a, "kept", Guard::Any));
        writer.drain();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "kept");
        // A save that follows one of ours compares with what ours left, not with what the app
        // saw before it.
        let go = hold(&writer);
        writer.write(save(&a, "one", Guard::Unchanged(outside::stamp(&a))));
        writer.write(save(&dir.0.join("b.sppres"), "b", Guard::Any));
        writer.write(save(&a, "two, longer", Guard::AsLeft));
        drop(go);
        writer.drain();
        assert!(writer.finished().iter().all(|done| matches!(done, Done::Written { .. })));
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "two, longer");
    }

    #[test]
    fn a_save_of_the_file_as_last_seen_behind_another_programs_version_is_kept_from_it() {
        // A song pack's version written over a song in use (not the app's own save), then the
        // app's save of the song, made from the file as the app last read it: never merged, and
        // left undone once the pack's version is there, so the song waits on Reload or Keep mine.
        let dir = TempDir::new("behind");
        let a = dir.0.join("a.sppres");
        std::fs::write(&a, "read").unwrap();
        let seen = outside::stamp(&a);
        let writer = quiet();
        let go = hold(&writer);
        writer.write(save(&a, "the pack's version", Guard::Any));
        let mine = writer.write(save(&a, "mine", Guard::Unchanged(seen)));
        assert_eq!(writer.left(), 3, "not merged");
        drop(go);
        writer.drain();
        let done = writer.finished();
        assert!(done.iter().any(|done| matches!(done, Done::ChangedOutside { seq, .. } if *seq == mine)), "{done:?}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "the pack's version");
    }

    #[test]
    fn the_old_file_is_kept_before_it_is_written_over() {
        let dir = TempDir::new("backup");
        let a = dir.0.join("a.sppres");
        std::fs::write(&a, "before").unwrap();
        std::fs::create_dir_all(dir.0.join("Backup")).unwrap();
        std::fs::write(dir.0.join("Backup").join("a.sppres"), "older backup").unwrap();
        let writer = quiet();
        let mut tidied = save(&a, "after", Guard::Any);
        tidied.keep_old_in = Some(dir.0.join("Backup"));
        writer.write(tidied);
        writer.drain();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "after");
        assert_eq!(files_in(&dir.0.join("Backup")), ["a 2.sppres", "a.sppres"]);
        assert_eq!(std::fs::read_to_string(dir.0.join("Backup").join("a 2.sppres")).unwrap(), "before");
        // A copy that can't be made leaves the file as it was.
        std::fs::write(dir.0.join("not a folder"), "").unwrap();
        let mut tidied = save(&a, "again", Guard::Any);
        tidied.keep_old_in = Some(dir.0.join("not a folder"));
        writer.write(tidied);
        writer.drain();
        // It says where the old file was to be kept, so a save tried again keeps it too.
        let backup = dir.0.join("not a folder");
        assert!(matches!(
            writer.finished().as_slice(),
            [_, Done::Failed { keep_old_in: Some(folder), .. }] if *folder == backup
        ));
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "after");
    }

    #[test]
    fn a_file_flushed_is_written_before_what_waits_ahead_of_it() {
        let dir = TempDir::new("flush");
        let writer = Writer::spawn(Box::new(|| {}), Some(Duration::from_millis(20)));
        for n in 0..10 {
            writer.write(save(&dir.0.join(format!("{n}.sppres")), "x", Guard::Any));
        }
        let wanted = dir.0.join("wanted.sppres");
        writer.write(save(&wanted, "read me", Guard::Any));
        writer.flush(&wanted);
        assert_eq!(std::fs::read_to_string(&wanted).unwrap(), "read me");
        assert!(writer.left() > 0, "the others still wait");
        writer.drain();
    }

    /// Takes in what the writer did, as the app does.
    fn take(writer: &Writer, stamps: &mut outside::Stamps) {
        writer.drain();
        for done in writer.finished() {
            match done {
                Done::Written { path, seq, stamp } => stamps.written(&path, seq, Some(stamp)),
                Done::Deleted { path, seq, gone } => stamps.written(&path, seq, gone.then_some(None)),
                Done::Problem(_) => {}
                other => panic!("{other:?}"),
            }
        }
    }

    /// A song or theme the app deleted and has again under the same name (a pack brings it back, or it
    /// is made anew) is saved like any new one: whether its delete is over, still to come, or behind a
    /// save of it still on its way.
    #[test]
    fn a_file_the_app_deleted_is_made_again() {
        for (name, over) in [("song.sppres", true), ("song.sppres", false), ("look.sptheme", true)] {
            let dir = TempDir::new("made-again");
            let path = dir.0.join(name);
            let (writer, mut stamps) = (quiet(), outside::Stamps::default());
            let write = |stamps: &mut outside::Stamps, text: &str| {
                let seq = writer.write(save(&path, text, stamps.guard(&path)));
                stamps.writing(&path, seq);
            };
            write(&mut stamps, "one");
            take(&writer, &mut stamps);
            let go = hold(&writer);
            write(&mut stamps, "its last save, on its way as it is deleted");
            let gone = path.clone();
            stamps.delete(&writer, vec![path.clone()], move |_| std::fs::remove_file(gone).map_err(|e| e.to_string()));
            if over {
                drop(go);
                take(&writer, &mut stamps);
                assert_eq!(stamps.last_seen(&path), None, "{name}: gone, though its save told of it after");
                write(&mut stamps, "again");
            } else {
                write(&mut stamps, "again");
                drop(go);
            }
            take(&writer, &mut stamps);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "again", "{name}, {over}");
            assert_eq!(stamps.check(&path), outside::Now::Same);
        }
    }

    /// One that couldn't be deleted is as the app knew it: saved over only while it still is that.
    #[test]
    fn a_file_that_couldnt_be_deleted_is_as_the_app_knew_it() {
        for over in [true, false] {
            let dir = TempDir::new("not-deleted");
            let path = dir.0.join("song.sppres");
            let (writer, mut stamps) = (quiet(), outside::Stamps::default());
            std::fs::write(&path, "one").unwrap();
            stamps.note(&path);
            let known = stamps.last_seen(&path);
            let go = hold(&writer);
            let changed = path.clone();
            stamps.delete(&writer, vec![path.clone()], move |_| {
                std::fs::write(changed, "changed outside").unwrap();
                Err("it can't be deleted (a test)".to_owned())
            });
            if over {
                drop(go);
                take(&writer, &mut stamps);
                assert_eq!(stamps.last_seen(&path), known);
                writer.write(save(&path, "again", stamps.guard(&path)));
            } else {
                writer.write(save(&path, "again", stamps.guard(&path)));
                drop(go);
            }
            writer.drain();
            let done = writer.finished();
            assert!(matches!(done.last(), Some(Done::ChangedOutside { .. })), "{over}: {done:?}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed outside");
        }
    }

    /// A song's file deleted and then made again (an import undone and redone) is there after a
    /// flush, and stays: its save never goes ahead of the job that deletes the file. What waits
    /// for other files still waits.
    #[test]
    fn a_file_flushed_is_never_written_before_the_job_that_deletes_it() {
        let dir = TempDir::new("flush-deleted");
        let writer = Writer::spawn(Box::new(|| {}), Some(Duration::from_millis(20)));
        let song = dir.0.join("song.sppres");
        writer.write(save(&song, "imported", Guard::Any));
        for n in 0..5 {
            writer.write(save(&dir.0.join(format!("{n}.sppres")), "x", Guard::Any));
        }
        let gone = song.clone();
        writer.then(vec![song.clone()], move || std::fs::remove_file(&gone).map_err(|e| e.to_string()));
        for n in 5..10 {
            writer.write(save(&dir.0.join(format!("{n}.sppres")), "x", Guard::Any));
        }
        writer.write(save(&song, "imported again", Guard::Unchanged(None)));
        writer.flush(&song);
        assert_eq!(std::fs::read_to_string(&song).unwrap(), "imported again");
        assert!(writer.left() > 0, "the others still wait");
        writer.drain();
        assert_eq!(std::fs::read_to_string(&song).unwrap(), "imported again", "and it stays");
        assert!(writer.finished().iter().all(|done| matches!(done, Done::Written { .. })));
        assert_eq!(files_in(&dir.0).len(), 11);
    }

    /// A job brought forward with a flushed file still comes after the saves of every other file it
    /// deletes, so none of those is made again after it.
    #[test]
    fn a_job_brought_forward_keeps_behind_the_saves_of_all_it_deletes() {
        let dir = TempDir::new("flush-two");
        let writer = quiet();
        let go = hold(&writer);
        let [kept, gone, other] = ["kept", "gone", "other"].map(|name| dir.0.join(name));
        for file in [&other, &gone, &kept] {
            writer.write(save(file, "first", Guard::Any));
        }
        let both = vec![kept.clone(), gone.clone()];
        writer.then(both.clone(), move || {
            both.iter().try_for_each(std::fs::remove_file).map_err(|error| error.to_string())
        });
        writer.write(save(&kept, "again", Guard::Unchanged(None)));
        drop(go);
        writer.flush(&kept);
        writer.drain();
        assert_eq!(files_in(&dir.0), ["kept", "other"]);
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "again");
        assert!(writer.finished().iter().all(|done| matches!(done, Done::Written { .. })));
    }

    /// A change made outside straight after the app's save, as long and with the same date, is never
    /// saved over, by a save handed over after it or while it was on its way; the app's own is.
    #[test]
    fn a_change_that_keeps_the_date_and_size_is_never_saved_over() {
        let dir = TempDir::new("same-date");
        let writer = Writer::start(|| {});
        let left = |writer: &Writer| {
            writer.drain();
            writer.finished().into_iter().map(|done| match done {
                Done::Written { stamp, .. } => Some(stamp),
                Done::ChangedOutside { .. } => None,
                other => panic!("{other:?}"),
            })
        };
        let change = |path: &Path| {
            let date = std::fs::metadata(path).unwrap().modified().unwrap();
            let before = outside::stamp(path);
            std::fs::write(path, "BB").unwrap();
            std::fs::File::options().write(true).open(path).unwrap().set_modified(date).unwrap();
            assert_eq!(outside::stamp(path), before, "the same date and size");
        };
        for (name, behind) in [("a.sppres", false), ("b.sppres", true)] {
            let path = dir.0.join(name);
            writer.write(save(&path, "A1", Guard::Any));
            let stamp = left(&writer).next_back().unwrap().expect("written");
            writer.write(save(&path, "A2", Guard::Unchanged(stamp)));
            let stamp = left(&writer).next_back().unwrap().expect("the app's own is written over");
            change(&path);
            writer.write(save(&path, "A3", if behind { Guard::AsLeft } else { Guard::Unchanged(stamp) }));
            assert_eq!(left(&writer).next_back().unwrap(), None, "{name}: left undone");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "BB");
        }
    }
}
