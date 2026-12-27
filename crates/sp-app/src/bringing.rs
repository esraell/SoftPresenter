//! Pictures and videos brought into the library, on threads of their own.
//!
//! The window's thread carries out every command and draws the window, Clear included, so it
//! never opens a media file, copies one or starts a program: a large photo, a file on a network
//! drive that has gone or FFmpeg taking its time would hold up all of that. It hands the work
//! over here ([`Bringing::start`]) with what is to be done once it is ready, which runs on the
//! window's thread again ([`App::take_brought`]). What was asked for goes in then, once, as one
//! step for Undo; until then nothing in a song, a prop or a theme names a file that isn't there.
//! Where a picture goes, and what is shown of it until then, is `placing`'s.
//!
//! A file can take long (a large one, a stick, a share) or never come (a drive that has gone):
//! after a while that is said in the window, and what was still under way when the app quits is
//! said at its next start.
//!
//! [`window_reads`] says in the log when the window's thread does such work after all.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use crate::App;
use crate::control::Reply;
use crate::i18n::{t, tf};
use crate::outside::Waiting;

/// How long a command's reply waits for its file: less than the command line waits for it.
const COMMAND_WAITS: Duration = Duration::from_secs(12);

/// Told of an import asked for, or whose songs are still being read, as the app quits.
pub(crate) const SONGS_AT_QUIT: &str = "SoftPresenter is quitting, so its songs didn't come in.";

/// Told of a picture still being copied as the app quits.
const PICTURE_AT_QUIT: &str = "SoftPresenter is quitting, so the picture didn't go in.";

/// Told of slides asked for or still being made as the app quits.
pub(crate) const SLIDES_AT_QUIT: &str = "SoftPresenter is quitting, so its slides didn't come in.";

/// How long a file may take before the window says that it is still being copied.
const LONG: Duration = Duration::from_secs(5);

/// What is to be done on the window's thread once a piece of work is ready; or, given why, when it
/// isn't waited for any more.
pub(crate) type Then = Box<dyn FnOnce(&mut App, Option<String>)>;

/// A piece of work under way.
struct Job {
    then: Then,
    /// The files it brings, as they are called: said when it takes long, and when the app quits
    /// before they are there. None for work nobody waits for.
    names: Vec<String>,
    since: Instant,
    /// The notice that says it takes long.
    told: Option<String>,
    /// What tells it to stop. Only songs being read have it: a picture being copied hasn't.
    stop: Option<Arc<AtomicBool>>,
    /// What `then` is told when the app quits first, so that a job of `sp`'s ends with it too. None
    /// for work whose command only has its reply (`Held::at_quit`).
    at_quit: Option<&'static str>,
}

/// A command's reply, held until its work is ready, and until when at the latest.
struct Held {
    until: Instant,
    /// What it is then.
    late: Reply,
    /// What it is when the app quits first.
    at_quit: Reply,
    /// Whether it tells the state after the change (`data.state`).
    stated: bool,
    /// Whether it is a file's copy ([`Due::copy`]): only `sp` waits for one, and goes on waiting for
    /// a job once this reply can't be held any longer.
    copy: bool,
    send: Box<dyn FnOnce(Reply)>,
}

/// The work under way, and what each piece is for.
pub(crate) struct Bringing {
    done_tx: Sender<u64>,
    done_rx: Receiver<u64>,
    wake: Arc<dyn Fn() + Send + Sync>,
    last: u64,
    waiting: HashMap<u64, Job>,
    replies: HashMap<u64, Held>,
    /// The copies whose reply went before they were done, each with the number of the job (`job N`)
    /// that `sp` waits for since.
    late_copies: HashMap<u64, u64>,
    /// Videos of the media bin that go where they were asked for once their still has been read.
    pub(crate) stills: Vec<crate::placing::AwaitsStill>,
    /// The work the command being carried out waits for.
    pub(crate) reply_due: Option<Due>,
}

/// The work a command's reply waits for.
pub(crate) struct Due {
    pub(crate) job: u64,
    /// A page or an assistant waits for it too. (Else it is answered at once: its next command,
    /// Next, comes after this reply.)
    pub(crate) page_waits: bool,
    /// The reply when it isn't waited for any longer.
    pub(crate) late: Reply,
    /// The reply when the app quits first.
    pub(crate) at_quit: Reply,
}

impl Due {
    /// A file being copied.
    pub(crate) fn copy(job: u64) -> Due {
        let at_quit = Reply::failed(PICTURE_AT_QUIT);
        Due { job, page_waits: false, late: being_copied(), at_quit }
    }
}

impl Bringing {
    /// `wake` is called on a thread of the work's own each time a piece is ready.
    pub(crate) fn new(wake: impl Fn() + Send + Sync + 'static) -> Bringing {
        let (done_tx, done_rx) = channel();
        Bringing {
            done_tx,
            done_rx,
            wake: Arc::new(wake),
            last: 0,
            waiting: HashMap::new(),
            replies: HashMap::new(),
            late_copies: HashMap::new(),
            stills: Vec::new(),
            reply_due: None,
        }
    }

    /// Whether files are being brought in that somebody asked for.
    pub(crate) fn brings_files(&self) -> bool {
        self.waiting.values().any(|job| !job.names.is_empty())
    }

    /// Does `work` on a thread of its own, and `then` with what came of it on the window's.
    /// Each piece has its own thread: one waiting for a drive that has gone holds up no other.
    /// `names` are the files it brings, as they are called. The number given is the piece's.
    pub(crate) fn start<T: Send + 'static>(
        &mut self,
        names: Vec<String>,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut App, u64, Result<T, String>) + 'static,
    ) -> u64 {
        self.last += 1;
        let id = self.last;
        let (result_tx, result_rx) = channel();
        let (done, wake) = (self.done_tx.clone(), Arc::clone(&self.wake));
        let run = move || {
            // A decoder that panics on a strange file is a file that can't be read.
            if let Ok(result) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
                let _ = result_tx.send(result);
            }
            drop(result_tx);
            if done.send(id).is_ok() {
                wake();
            }
        };
        let then: Then = Box::new(move |app: &mut App, stopped: Option<String>| {
            let failed = || t("notices.images.went_wrong", "The file could not be read.").to_owned();
            let result = match stopped {
                Some(why) => Err(why),
                None => result_rx.recv().unwrap_or_else(|_| Err(failed())),
            };
            then(app, id, result);
        });
        self.waiting.insert(id, Job { then, names, since: Instant::now(), told: None, stop: None, at_quit: None });
        if let Err(e) = std::thread::Builder::new().name("bringing a file in".to_owned()).spawn(run) {
            // (The work was let go with its thread: what it was for is told that it failed.)
            crate::applog::event("media", &format!("could not start bringing a file in: {e}"));
            let _ = self.done_tx.send(id);
            (self.wake)();
        }
        id
    }

    /// The same for songs being read: when it takes long, that is what is said, with a Stop. `work`
    /// is given what tells it to stop, by that or as the app quits; `then` is told that too.
    pub(crate) fn start_songs<T: Send + 'static>(
        &mut self,
        names: Vec<String>,
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
        then: impl FnOnce(&mut App, u64, Result<T, String>) + 'static,
    ) -> u64 {
        let stop: Arc<AtomicBool> = Arc::default();
        let told = Arc::clone(&stop);
        let id = self.start(names, move || Ok(work(&told)), then);
        if let Some(job) = self.waiting.get_mut(&id) {
            job.stop = Some(stop);
        }
        self.told_at_quit(id, SONGS_AT_QUIT);
        id
    }

    /// Has this work's `then` told `why` when the app quits before the work is done.
    pub(crate) fn told_at_quit(&mut self, id: u64, why: &'static str) {
        if let Some(job) = self.waiting.get_mut(&id) {
            job.at_quit = Some(why);
        }
    }

    /// Whether a command's reply still waits for this work.
    pub(crate) fn is_waited_for(&self, id: u64) -> bool {
        self.replies.contains_key(&id)
    }

    /// This work goes on as `next`: a command's reply that waits for it waits for that.
    pub(crate) fn goes_on_as(&mut self, id: u64, next: u64) {
        if let Some(held) = self.replies.remove(&id) {
            self.replies.insert(next, held);
        }
    }

    /// Holds a command's reply until its work is ready ([`App::answer_brought`]).
    pub(crate) fn hold(&mut self, due: Due, stated: bool, send: impl FnOnce(Reply) + 'static) {
        let Due { job, page_waits, late, at_quit } = due;
        let until = Instant::now() + COMMAND_WAITS;
        self.replies.insert(job, Held { until, late, at_quit, stated, copy: !page_waits, send: Box::new(send) });
    }

    /// The replies that have waited as long as they may.
    fn replies_due(&self, now: Instant) -> Vec<u64> {
        self.replies.iter().filter(|(_, held)| held.until <= now).map(|(id, _)| *id).collect()
    }

    /// The work that takes long and hasn't been told of, each in words for a notice, and its number
    /// when it can be stopped. (While a command's reply waits for it, that will tell.)
    fn taking_long(&mut self, now: Instant) -> Vec<(String, Option<u64>)> {
        let replies = &self.replies;
        let late = self.waiting.iter_mut().filter(|(id, job)| {
            job.told.is_none()
                && !job.names.is_empty()
                && now.duration_since(job.since) >= LONG
                && !replies.contains_key(id)
        });
        late.map(|(id, job)| {
            let name = [("name", job.names[0].as_str())];
            let words = if job.stop.is_some() {
                tf(
                    "notices.import.takes_long",
                    "{name} is still being read. Its songs come in as soon as it has been.",
                    &name,
                )
            } else {
                tf(
                    "notices.images.takes_long",
                    "{name} is still being copied. It goes in as soon as it is there.",
                    &name,
                )
            };
            (job.told.insert(words).clone(), job.stop.is_some().then_some(*id))
        })
        .collect()
    }

    /// When a reply or a piece of work is to be looked at again.
    fn look_again(&self) -> Option<Instant> {
        let replies = self.replies.values().map(|held| held.until);
        let untold = self
            .waiting
            .iter()
            .filter(|(id, job)| job.told.is_none() && !job.names.is_empty() && !self.replies.contains_key(id));
        replies.chain(untold.map(|(_, job)| job.since + LONG)).min()
    }

    /// The app quits: nothing under way goes in any more, and a copy made for it is deleted
    /// (`Brought`). Whoever waits for one is told. Gives what the files are called that don't
    /// come, and what is to be told so, with its words.
    fn let_go(&mut self) -> (Vec<String>, Vec<(Then, &'static str)>) {
        let mut jobs: Vec<(u64, Job)> = self.waiting.drain().collect();
        jobs.sort_by_key(|(id, _)| *id);
        let (mut lost, mut told) = (Vec::new(), Vec::new());
        for (id, job) in jobs {
            lost.extend(job.names);
            if let Some(stop) = job.stop {
                stop.store(true, Relaxed);
            }
            if let Some(why) = job.at_quit {
                told.push((job.then, why));
            } else if let Some(held) = self.replies.remove(&id) {
                (held.send)(held.at_quit);
            }
        }
        lost.extend(self.stills.drain(..).map(|waits| waits.name));
        (lost, told)
    }

    fn ready(&self) -> Option<u64> {
        self.done_rx.try_recv().ok()
    }
}

/// The reply to a command whose file isn't there yet, when it isn't waited for any longer.
pub(crate) fn being_copied() -> Reply {
    Reply::with(
        "The picture is still being copied. It goes in as soon as it has been.",
        serde_json::json!({"picture": "being_copied"}),
    )
}

impl App {
    /// Does what was waiting for the files that are ready now. False when nothing was.
    pub(crate) fn take_brought(&mut self) -> bool {
        let mut took = self.take_stills();
        while let Some(id) = self.bringing.ready() {
            if let Some(job) = self.bringing.waiting.remove(&id) {
                self.no_longer_long(id, &job);
                (job.then)(self, None);
                took = true;
            }
        }
        took
    }

    /// The notice that a piece of work takes long goes.
    fn no_longer_long(&mut self, id: u64, job: &Job) {
        let (Some(told), Some(running)) = (&job.told, self.running.as_mut()) else { return };
        let notices = &mut running.home_state.notices;
        if job.stop.is_some() {
            notices.settle(Waiting::Import(id));
        } else {
            notices.withdraw_warning(told);
        }
        running.home_window.request_redraw();
    }

    /// Stop was pressed for songs still being read: none of them come in, and whoever asked is
    /// told. A thread that waits for a drive that has gone is left to it.
    pub(crate) fn stop_reading(&mut self, id: u64) {
        let Some(job) = self.bringing.waiting.remove(&id) else { return };
        self.no_longer_long(id, &job);
        if let Some(stop) = &job.stop {
            stop.store(true, Relaxed);
        }
        let name = job.names.join(", ");
        crate::applog::event("songs", "an import was stopped while its files were being read");
        let said = tf("notices.import.stopped", "Stopped: nothing came in from {name}.", &[("name", &name)]);
        (job.then)(self, Some(said));
    }

    /// The app quits: nothing more comes into the library. Done as the quit begins, and again for what
    /// was asked for since, while it waits for the saves (`hand_over_since`). The songs that did go where they were
    /// asked for, and whoever waits is told. Gives what the next start is to say didn't come.
    pub(crate) fn stop_all_coming(&mut self) -> Vec<String> {
        self.stop_library_copies();
        let mut lost = self.leave_files_not_begun();
        let (names, told) = self.bringing.let_go();
        lost.extend(names);
        for (then, why) in told {
            then(self, Some(why.to_owned()));
        }
        for number in std::mem::take(&mut self.bringing.late_copies).into_values() {
            self.finish_job(Some(number), Err(PICTURE_AT_QUIT.to_owned()));
        }
        for number in std::mem::take(&mut self.decks_jobs).into_values() {
            self.finish_job(Some(number), Err(SLIDES_AT_QUIT.to_owned()));
        }
        lost.extend(self.stop_coming_in());
        lost.extend(self.stop_file_imports());
        self.settle_making_slides(true);
        lost
    }

    /// Tells whoever asked for a piece of work what came of it: the command whose reply waits for
    /// it, else, when it failed, whoever is at the computer (also when that command has had its
    /// reply, that it was still being copied).
    pub(crate) fn answer_brought(&mut self, id: u64, result: Result<Reply, String>) {
        if let Some(number) = self.bringing.late_copies.remove(&id) {
            self.finish_job(Some(number), result.as_ref().map(|reply| reply.text.clone()).map_err(Clone::clone));
        }
        match (self.bringing.replies.remove(&id), result) {
            (Some(held), Ok(mut reply)) => {
                if held.stated {
                    reply.put("state", self.state_now());
                }
                (held.send)(reply);
            }
            // With its code, when the refusal noted one.
            (Some(held), Err(why)) => (held.send)(crate::control::refusal_of(why, "")),
            (None, Ok(_)) => {}
            (None, Err(why)) => self.say_trouble(why),
        }
    }

    /// Sends the replies that have waited as long as they may, and says in the window what is
    /// taking long. Has the videos put in that have waited for their still as long as they may. Gives
    /// when to look again.
    pub(crate) fn tick_bringing(&mut self) -> Option<Instant> {
        let now = Instant::now();
        for id in self.bringing.replies_due(now) {
            let Some((mut late, copy)) = self.bringing.replies.get(&id).map(|held| (held.late.clone(), held.copy))
            else {
                continue;
            };
            // A copy becomes a job only now, so that one done in time is answered as ever.
            let number = copy.then(|| self.start_job());
            if let Some(number) = number {
                self.last_job = None;
                late.put("job", serde_json::json!(number));
                late.put("run", serde_json::json!(self.run_word));
                late.put("wait", serde_json::json!(true));
            }
            self.answer_brought(id, Ok(late));
            if let Some(number) = number {
                self.bringing.late_copies.insert(id, number);
            }
        }
        for (words, stops) in self.bringing.taking_long(now) {
            if let Some(running) = self.running.as_mut() {
                match stops {
                    Some(id) => running.home_state.notices.import_takes_long(id, words),
                    None => running.home_state.notices.warning(words),
                }
                running.home_window.request_redraw();
            }
        }
        let stills = || self.bringing.stills.iter().filter_map(crate::placing::AwaitsStill::until);
        if stills().any(|until| until <= now)
            && let Some(waker) = &self.waker
        {
            let _ = waker.send_event(crate::AppEvent::MediaRead);
        }
        self.bringing.look_again().into_iter().chain(stills().filter(|until| *until > now)).min()
    }

    pub(crate) fn say_trouble(&mut self, problem: String) {
        if let Some(running) = self.running.as_mut() {
            running.home_state.notices.trouble(problem);
            running.home_window.request_redraw();
        }
    }
}

/// Whose thread this is, for [`window_reads`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Thread {
    Other,
    Window,
    #[cfg(test)]
    TestOfTheWindow,
}

thread_local! {
    static THREAD: Cell<Thread> = const { Cell::new(Thread::Other) };
}

/// Says that this is the window's thread, as the event loop starts.
pub(crate) fn this_is_the_windows_thread() {
    THREAD.with(|thread| thread.set(Thread::Window));
}

/// Called wherever a media file is opened, compared or copied, or a program is started to read
/// one, with what is done: on the window's thread it is said in the log, once for each. The rule
/// is that it never is. Testing aid: SOFTPRESENTER_SLOW_FILES=<ms> makes each take that much
/// longer, on any thread, as on a slow drive, so a test sees what waits for it.
#[track_caller]
pub(crate) fn window_reads(what: &'static str) {
    let from = std::panic::Location::caller();
    match THREAD.with(Cell::get) {
        Thread::Other => {}
        Thread::Window => {
            static SAID: std::sync::Mutex<Vec<(&str, u32)>> = std::sync::Mutex::new(Vec::new());
            let mut said = SAID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !said.contains(&(from.file(), from.line())) {
                said.push((from.file(), from.line()));
                crate::applog::event("window", &format!("file work on the window's thread: {what} ({from})"));
            }
        }
        #[cfg(test)]
        Thread::TestOfTheWindow => panic!("file work on the window's thread: {what} ({from})"),
    }
    static SLOW: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    let slow = SLOW.get_or_init(|| {
        let ms: u64 = crate::testing_aids::var("SOFTPRESENTER_SLOW_FILES")?.trim().parse().ok()?;
        Some(Duration::from_millis(ms.min(60_000)))
    });
    if let Some(slow) = slow {
        std::thread::sleep(*slow);
    }
}

/// Runs a part of the window's own work in a test: any file work in it is a panic.
#[cfg(test)]
pub(crate) fn as_the_window<T>(work: impl FnOnce() -> T) -> T {
    struct Back(Thread);
    impl Drop for Back {
        fn drop(&mut self) {
            THREAD.with(|thread| thread.set(self.0));
        }
    }
    let _back = Back(THREAD.with(|thread| thread.replace(Thread::TestOfTheWindow)));
    work()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use sp_model::Uuid;

    use super::*;

    fn folder() -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("sp-bringing-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    #[should_panic(expected = "file work on the window's thread")]
    fn a_picture_measured_on_the_windows_thread_is_found() {
        let _ = as_the_window(|| crate::media::picture_size(Path::new("/nowhere/a.png")));
    }

    #[test]
    #[should_panic(expected = "file work on the window's thread")]
    fn a_picture_copied_on_the_windows_thread_is_found() {
        let _ = as_the_window(|| crate::images::copy_into(Path::new("/nowhere/a.png"), Path::new("/nowhere"), "b.png"));
    }

    #[test]
    fn work_is_done_elsewhere_and_a_panic_in_it_is_said_as_a_failure() {
        let (woken, wakes) = channel();
        let woken = std::sync::Mutex::new(woken);
        let mut bringing = Bringing::new(move || {
            let _ = woken.lock().unwrap().send(());
        });
        // Asked for as the window does: were the work done here, it would panic.
        let dir = folder();
        let path = dir.join("a.png");
        image::RgbImage::from_pixel(8, 4, image::Rgb([1, 2, 3])).save(&path).unwrap();
        let (size_tx, size_rx) = channel();
        let first = as_the_window(|| {
            let work = move || {
                let size = crate::media::picture_size(&path);
                let _ = size_tx.send(size.clone());
                size
            };
            bringing.start(Vec::new(), work, |_, _, _| {})
        });
        wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(bringing.ready(), Some(first));
        assert_eq!(size_rx.recv().unwrap(), Ok((8, 4)));
        // One that panics is ready too, so what waits for it hears of it.
        let second = bringing.start(Vec::new(), || -> Result<(), String> { panic!("a strange file") }, |_, _, _| {});
        wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(bringing.ready(), Some(second));
        assert!(bringing.waiting.contains_key(&second));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_under_way_as_the_app_quits_is_let_go_and_named() {
        let dir = folder();
        let copy = dir.join("copy.png");
        std::fs::write(&copy, b"a copy").unwrap();
        struct Made(PathBuf);
        impl Drop for Made {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let mut bringing = Bringing::new(|| {});
        let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let send = |said: &std::rc::Rc<std::cell::RefCell<Vec<Reply>>>| {
            let said = std::rc::Rc::clone(said);
            move |reply: Reply| said.borrow_mut().push(reply)
        };
        // The app quits with a copy made and not yet put anywhere: it is said, and the copy goes.
        let made = Made(copy.clone());
        let job = bringing.start(vec!["Red.png".to_owned()], move || Ok(made), |_, _, _| {});
        bringing.hold(Due::copy(job), false, send(&said));
        // A camera's tile is made, whatever the computer says of the camera: never said to have failed.
        let look = bringing.start(Vec::new(), || Ok(()), |_, _, _| {});
        let now = Reply::done("Added Camera.");
        bringing.hold(Due { job: look, page_waits: true, late: now.clone(), at_quit: now }, false, send(&said));
        let mut ready = [(); 2].map(|()| bringing.done_rx.recv_timeout(Duration::from_secs(10)).unwrap());
        ready.sort_unstable();
        assert_eq!(ready, [job, look]);
        assert!(copy.is_file());
        assert!(bringing.replies_due(Instant::now()).is_empty());
        assert_eq!(bringing.replies_due(Instant::now() + COMMAND_WAITS).len(), 2);
        let (lost, songs) = bringing.let_go();
        assert_eq!((lost, songs.len()), (vec!["Red.png".to_owned()], 0));
        assert!(!copy.exists());
        let said: Vec<(bool, String)> = said.borrow().iter().map(|reply| (reply.ok, reply.text.clone())).collect();
        let picture = "SoftPresenter is quitting, so the picture didn't go in.";
        assert_eq!(said, [(false, picture.to_owned()), (true, "Added Camera.".to_owned())]);
        assert!(bringing.look_again().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Work an `sp` job waits for is told of the quit itself, so that the job ends however long ago
    /// its command had its reply.
    #[test]
    fn work_with_a_job_is_told_that_the_app_quits() {
        let mut bringing = Bringing::new(|| {});
        let why = "SoftPresenter is quitting, so the sample backgrounds didn't go in.";
        let job = bringing.start(vec!["Sample Backgrounds".to_owned()], || Ok(()), |_, _, _| {});
        bringing.told_at_quit(job, why);
        bringing.start(vec!["Red.png".to_owned()], || Ok(()), |_, _, _| {});
        let (lost, told) = bringing.let_go();
        assert_eq!(lost, ["Sample Backgrounds", "Red.png"]);
        assert_eq!(told.iter().map(|(_, why)| *why).collect::<Vec<_>>(), [why]);
    }

    /// Work that takes long is told of once, but not while a command waits for it, nor when
    /// nobody does.
    #[test]
    fn what_takes_long_is_said_once() {
        let mut bringing = Bringing::new(|| {});
        let nothing = || Ok(());
        bringing.start(Vec::new(), nothing, |_, _, _| {});
        assert!(bringing.look_again().is_none(), "nobody waits for it");
        let asked = bringing.start(vec!["Red.png".to_owned()], nothing, |_, _, _| {});
        let by_command = bringing.start(vec!["Blue.png".to_owned()], nothing, |_, _, _| {});
        bringing.hold(Due::copy(by_command), false, |_| {});
        assert_eq!(bringing.look_again(), Some(bringing.waiting[&asked].since + LONG));
        assert!(bringing.taking_long(Instant::now()).is_empty());
        let later = Instant::now() + LONG;
        let said = "Red.png is still being copied. It goes in as soon as it is there.";
        assert_eq!(bringing.taking_long(later), [(said.to_owned(), None)]);
        assert!(bringing.taking_long(later).is_empty());
        // The command has had its reply: from now on the window tells.
        bringing.replies.clear();
        assert_eq!(bringing.taking_long(later).len(), 1);
    }

    /// Songs being read can be stopped, and only those; as the app quits, the reading is told to
    /// stop, and what waits for it is kept to be told.
    #[test]
    fn songs_being_read_can_be_stopped() {
        let mut bringing = Bringing::new(|| {});
        let (stopped_tx, stopped_rx) = channel();
        let read = move |stop: &AtomicBool| {
            let until = Instant::now() + Duration::from_secs(10);
            while !stop.load(Relaxed) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = stopped_tx.send(stop.load(Relaxed));
        };
        let id = bringing.start_songs(vec!["Hymns".to_owned()], read, |_, _, _| {});
        let said = "Hymns is still being read. Its songs come in as soon as it has been.";
        assert_eq!(bringing.taking_long(Instant::now() + LONG), [(said.to_owned(), Some(id))]);
        let (lost, told) = bringing.let_go();
        assert_eq!((lost, told.len()), (vec!["Hymns".to_owned()], 1));
        assert_eq!(told[0].1, SONGS_AT_QUIT);
        assert_eq!(stopped_rx.recv_timeout(Duration::from_secs(10)), Ok(true));
    }
}
