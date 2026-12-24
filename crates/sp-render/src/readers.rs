//! Threads that read files, which never all wait for one that doesn't answer.
//!
//! A file on a drive or a share that has gone may never answer, and nothing ends an operation the
//! system is in: the thread that asked stays there. Others must not wait behind it, but a reading that
//! only takes long (a large picture being unpacked, or waiting for its turn) is no such thing. So each
//! operation on a file is noted for as long as it lasts ([`ask`]): a file doesn't answer when one
//! single operation on it lasts too long.
//!
//! The media bin's readers and those of the pictures slides show are both [`Readers`].

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Since when a thread has been in the operation on a file it is in, if it is in one: shared by that
/// thread and whoever waits for it.
#[derive(Clone, Debug, Default)]
pub struct AtFile(Arc<Mutex<Option<Instant>>>);

thread_local! {
    static MINE: RefCell<AtFile> = RefCell::default();
}

impl AtFile {
    /// This thread's.
    pub fn mine() -> AtFile {
        MINE.with_borrow(AtFile::clone)
    }

    /// Has this one be the thread's, from now on.
    fn be_mine(self) {
        MINE.set(self);
    }

    pub fn is(&self, other: &AtFile) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn note(&self, since: Option<Instant>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = since;
    }

    /// When its file will not have answered for `within`, if it stays in the operation it is in at `now`,
    /// or goes into one straight after: to be looked at again then. In the past for one that doesn't
    /// answer.
    pub fn due(&self, now: Instant, within: Duration) -> Instant {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).unwrap_or(now) + within
    }

    /// Whether its file hasn't answered for `within`.
    pub fn hangs(&self, now: Instant, within: Duration) -> bool {
        self.due(now, within) <= now
    }
}

/// Does one operation on a file, noted while it lasts.
pub fn ask<T>(operation: impl FnOnce() -> T) -> T {
    struct Noted(AtFile);
    impl Drop for Noted {
        fn drop(&mut self) {
            self.0.note(None);
        }
    }
    let noted = Noted(AtFile::mine());
    noted.0.note(Some(Instant::now()));
    operation()
}

/// The most readings of one set of readers left behind on their threads at once ([`Readers`]).
pub const MOST_LEFT: usize = 3;

/// What a set of readers does.
pub trait Reads<J>: Send + Sync + 'static {
    /// Does one job, on a reader's thread, each operation on its file noted ([`ask`]). It doesn't panic.
    fn read(&self, job: J);

    /// Says something in the log. No lock of the readers' is held then: it may take its time.
    fn say(&self, said: &str);

    /// One left behind has ended while jobs wait: they are to be looked at ([`Readers::look`]), as
    /// another may be left behind now.
    fn look_again(&self);
}

/// The jobs waiting for a set of readers, and those at work on one.
pub struct Line<J> {
    pub jobs: VecDeque<J>,
    pub at_work: Vec<AtWork>,
    /// How many are left behind, each still at a file that hasn't answered.
    left: usize,
    /// The number the last reader started was given.
    last: u64,
    /// Whether it has been said that the jobs wait for files that don't answer.
    said: bool,
}

/// A reader at work, and whether the file it is at answers.
pub struct AtWork {
    pub reader: u64,
    pub at: AtFile,
}

/// Jobs waiting for a reader, and the readers at work. A reader starts when a job comes and every
/// reader is busy, and ends once nothing is left to read, so no thread waits about between readings
/// (and whatever the system keeps for a thread is let go with it).
///
/// A reader that has been in one operation on a file for `answers_within` while others wait is left
/// behind on its thread, and another takes its place ([`MOST_LEFT`] of them at most). What it reads
/// still counts, if it comes; then its thread ends. One that only takes long, or waits for its turn, is
/// never left behind.
pub struct Readers<J, R> {
    name: &'static str,
    most: usize,
    pub answers_within: Duration,
    pub queue: Arc<Mutex<Line<J>>>,
    work: Arc<R>,
}

impl<J: Send + 'static, R: Reads<J>> Readers<J, R> {
    /// At most this many at work at once.
    pub fn new(name: &'static str, most: usize, answers_within: Duration, work: R) -> Readers<J, R> {
        let line = Line { jobs: VecDeque::new(), at_work: Vec::new(), left: 0, last: 0, said: false };
        Readers { name, most, answers_within, queue: Arc::new(Mutex::new(line)), work: Arc::new(work) }
    }

    /// Puts a job in line, at its head when `first`, and starts a reader if none is free. Says when to
    /// [`look`](Readers::look) again.
    pub fn push(&self, job: J, first: bool) -> Option<Instant> {
        if let Ok(mut line) = self.queue.lock() {
            if first {
                line.jobs.push_front(job);
            } else {
                line.jobs.push_back(job);
            }
        }
        self.look(Instant::now())
    }

    /// Has the jobs waiting read: starts a reader if there is room for one, and one in place of each
    /// whose file hasn't answered. Says when to look again.
    pub fn look(&self, now: Instant) -> Option<Instant> {
        let (due, said) = self.looked(now)?;
        for said in said {
            self.work.say(&said);
        }
        due
    }

    /// [`look`](Readers::look), but for saying what is to be said: the line is let go first, as whoever puts
    /// a job in it (the screens' thread) never waits for a log.
    fn looked(&self, now: Instant) -> Option<(Option<Instant>, Vec<String>)> {
        let mut said = Vec::new();
        let mut line = self.queue.lock().ok()?;
        let mut start = usize::from(!line.jobs.is_empty() && line.at_work.len() < self.most);
        while line.left < MOST_LEFT
            && start < line.jobs.len()
            && let Some(at) = line.at_work.iter().position(|reader| reader.at.hangs(now, self.answers_within))
        {
            line.at_work.remove(at);
            line.left += 1;
            start += 1;
            said.push(format!("a file hasn't answered: another of the {} goes on", self.name));
        }
        let mut not_started = None;
        for _ in 0..start {
            line.last += 1;
            let reader = line.last;
            let at = AtFile::default();
            line.at_work.push(AtWork { reader, at: at.clone() });
            let (queue, work) = (Arc::clone(&self.queue), Arc::clone(&self.work));
            let started = std::thread::Builder::new().name(self.name.to_owned()).spawn(move || {
                at.be_mine();
                read_all(&queue, reader, &*work);
            });
            if let Err(e) = started {
                said.push(format!("could not start a reader of the {}: {e}", self.name));
                line.at_work.retain(|at| at.reader != reader);
                // (Tried again then: nobody else may ask.)
                not_started = Some(now + self.answers_within);
            }
        }
        let stuck = self.waits_for_files(&line, now);
        if stuck && !line.said {
            said.push(format!("{} files haven't answered: the other {} wait", MOST_LEFT + self.most, self.name));
        }
        line.said = stuck;
        let due = line.at_work.iter().map(|reader| reader.at.due(now, self.answers_within));
        let due = due.chain(not_started).filter(|due| *due > now).min();
        Some((due.filter(|_| !line.jobs.is_empty()), said))
    }

    /// Whether every reader is at work.
    pub fn busy(&self) -> bool {
        self.queue.lock().is_ok_and(|line| line.at_work.len() >= self.most)
    }

    /// Whether jobs wait that none will read until a file answers: as many as may be are left behind,
    /// and those in their place haven't been answered either.
    pub fn stuck(&self, now: Instant) -> bool {
        self.queue.lock().is_ok_and(|line| self.waits_for_files(&line, now))
    }

    fn waits_for_files(&self, line: &Line<J>, now: Instant) -> bool {
        !line.jobs.is_empty()
            && line.left >= MOST_LEFT
            && line.at_work.len() >= self.most
            && line.at_work.iter().all(|reader| reader.at.hangs(now, self.answers_within))
    }
}

/// A reader: does job after job until none is left. One left behind meanwhile (another has its place)
/// ends once its file has answered.
fn read_all<J, R: Reads<J>>(queue: &Mutex<Line<J>>, reader: u64, work: &R) {
    loop {
        let job = {
            let Ok(mut line) = queue.lock() else { return };
            let Some(at) = line.at_work.iter().position(|at| at.reader == reader) else {
                line.left = line.left.saturating_sub(1);
                let waits = !line.jobs.is_empty();
                drop(line);
                if waits {
                    work.look_again();
                }
                return;
            };
            let Some(job) = line.jobs.pop_front() else {
                line.at_work.remove(at);
                return;
            };
            job
        };
        work.read(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    const WITHIN: Duration = Duration::from_secs(10);
    /// Far longer than anything here takes.
    const PATIENCE: Duration = Duration::from_secs(60);

    /// A job: its number, and for one that is held up, what ends that and whether it is its file that
    /// doesn't answer.
    struct Job(u32, Option<(Receiver<()>, bool)>);

    struct Notes {
        begun: Sender<u32>,
        read: Sender<u32>,
        said: Arc<Mutex<Vec<String>>>,
        looks: Arc<AtomicUsize>,
        /// The line, for a test that takes its lock whenever something is said.
        line: Arc<OnceLock<Arc<Mutex<Line<Job>>>>>,
    }

    impl Reads<Job> for Notes {
        fn read(&self, Job(number, held): Job) {
            let hold = |held: Receiver<()>| {
                self.begun.send(number).unwrap();
                let _ = held.recv();
            };
            match held {
                Some((end, true)) => ask(|| hold(end)),
                Some((end, false)) => hold(end),
                None => {}
            }
            let _ = self.read.send(number);
        }

        fn say(&self, said: &str) {
            if let Some(line) = self.line.get() {
                drop(line.lock().unwrap());
            }
            self.said.lock().unwrap().push(said.to_owned());
        }

        fn look_again(&self) {
            self.looks.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Bench {
        readers: Readers<Job, Notes>,
        begun: Receiver<u32>,
        read: Receiver<u32>,
        said: Arc<Mutex<Vec<String>>>,
        looks: Arc<AtomicUsize>,
        line: Arc<OnceLock<Arc<Mutex<Line<Job>>>>>,
    }

    impl Bench {
        fn new() -> Bench {
            let ((begin, begun), (done, read)) = (channel(), channel());
            let (said, looks, line) = (Arc::default(), Arc::default(), Arc::default());
            let notes = Notes {
                begun: begin,
                read: done,
                said: Arc::clone(&said),
                looks: Arc::clone(&looks),
                line: Arc::clone(&line),
            };
            Bench { readers: Readers::new("pictures", 1, WITHIN, notes), begun, read, said, looks, line }
        }

        /// Has a job held up until what this gives is dropped; it has begun.
        fn hold(&self, number: u32, at_its_file: bool) -> Sender<()> {
            let (end, ended) = channel();
            self.readers.push(Job(number, Some((ended, at_its_file))), false);
            assert_eq!(self.begun.recv_timeout(PATIENCE), Ok(number));
            end
        }

        fn left(&self) -> usize {
            self.readers.queue.lock().unwrap().left
        }

        fn waiting(&self) -> usize {
            self.readers.queue.lock().unwrap().jobs.len()
        }
    }

    /// A reader whose file doesn't answer is left behind, and another reads what waits, but only so many
    /// times: then it is said. What one left behind reads after all still counts, and it frees its place.
    #[test]
    fn a_reader_whose_file_never_answers_leaves_its_place_to_another() {
        let bench = Bench::new();
        let mut ends = Vec::new();
        for left in 0..MOST_LEFT {
            let number = left as u32;
            ends.push(bench.hold(number, true));
            let due = bench.readers.push(Job(100 + number, None), false).expect("looked at again");
            assert!(due <= Instant::now() + WITHIN);
            assert_eq!(bench.left(), left, "it has its time first");
            bench.readers.look(Instant::now() + WITHIN);
            assert_eq!(bench.left(), left + 1);
            assert_eq!(bench.read.recv_timeout(PATIENCE), Ok(100 + number), "the other reads what waits");
        }
        let _last = bench.hold(3, true);
        bench.readers.push(Job(103, None), false);
        assert!(!bench.readers.stuck(Instant::now()));
        let later = Instant::now() + WITHIN;
        for _ in 0..2 {
            assert_eq!(bench.readers.look(later), None);
        }
        assert!(bench.readers.stuck(later));
        assert_eq!((bench.left(), bench.waiting()), (MOST_LEFT, 1), "no more of them");
        let said = bench.said.lock().unwrap().clone();
        assert_eq!(said.iter().filter(|said| said.contains("goes on")).count(), MOST_LEFT, "{said:?}");
        assert_eq!(said.iter().filter(|said| said.contains("wait")).count(), 1, "said once: {said:?}");

        drop(ends.remove(0));
        assert_eq!(bench.read.recv_timeout(PATIENCE), Ok(0), "what it reads after all counts");
        let began = Instant::now();
        while bench.looks.load(Ordering::SeqCst) == 0 {
            assert!(began.elapsed() < PATIENCE, "it says that its place is free");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(bench.left(), MOST_LEFT - 1);
        bench.readers.look(later);
        assert_eq!(bench.read.recv_timeout(PATIENCE), Ok(103));
        assert!(!bench.readers.stuck(later));
    }

    /// Whoever is told what is to be said may look at the readers itself, or take its time (a log on a disk
    /// that has stalled): the line isn't held meanwhile, so nobody who puts a job in it waits.
    #[test]
    fn nothing_is_said_while_the_line_is_held() {
        let bench = Bench::new();
        assert!(bench.line.set(Arc::clone(&bench.readers.queue)).is_ok());
        let (done, looked) = channel();
        // (On a thread of its own: it would wait for itself for ever.)
        std::thread::spawn(move || {
            let mut ends = vec![bench.hold(0, true)];
            for number in 1..=MOST_LEFT as u32 {
                let (end, ended) = channel();
                bench.readers.push(Job(number, Some((ended, true))), false);
                bench.readers.look(Instant::now() + WITHIN);
                assert_eq!(bench.begun.recv_timeout(PATIENCE), Ok(number));
                ends.push(end);
            }
            bench.readers.push(Job(100, None), false);
            bench.readers.look(Instant::now() + WITHIN);
            let said = bench.said.lock().unwrap().len();
            let _ = done.send(said);
        });
        assert_eq!(looked.recv_timeout(PATIENCE), Ok(MOST_LEFT + 1), "each left behind, and that the others wait");
    }

    /// A reader that only takes long (unpacking a large picture, or waiting for its turn to) isn't left
    /// behind however long it does, and nothing is said of its file. It is looked at again.
    #[test]
    fn a_reader_that_only_takes_long_keeps_its_place() {
        let bench = Bench::new();
        let end = bench.hold(0, false);
        bench.readers.push(Job(1, None), false);
        let later = Instant::now() + Duration::from_secs(3600);
        assert!(bench.readers.look(later).is_some_and(|at| at > later));
        assert_eq!((bench.left(), bench.waiting()), (0, 1), "the next waits for it");
        assert!(!bench.readers.stuck(later) && bench.said.lock().unwrap().is_empty());
        drop(end);
        assert_eq!([(); 2].map(|()| bench.read.recv_timeout(PATIENCE)), [Ok(0), Ok(1)]);
    }
}
