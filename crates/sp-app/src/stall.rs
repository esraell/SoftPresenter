//! Says in the log when the window's thread was busy for long, and with what.
//!
//! A tester's log once went quiet for minutes while a file window held the window's thread, and
//! nothing in it told that from the app sitting idle. The event loop marks when it begins each
//! piece of work it is handed (an event, a drawing, the look round before it sleeps) and when it
//! is done; a thread of its own looks four times a second. Work that lasted over half a second
//! is said once it is over:
//!
//! `[stall] the window's thread was busy 4.3 s (inside: importing songs)`
//!
//! and work still going after five seconds is said every five seconds while it lasts, so a
//! freeze shows in the log as it happens:
//!
//! `[stall] the window's thread has been busy 10 s so far (inside: importing songs)`
//!
//! Long work that comes again and again with the same slow step is said in full the first time
//! only. The ones that follow within a minute are counted, and said together once the minute
//! is over (or as the app quits), for as long as they keep coming:
//!
//! `[stall] the window's thread was busy again 58 times in 60 s, 59.4 s in all, the longest 1.1 s
//! (inside: drawing the window)`
//!
//! A window that could not be shown once filled a nine-day log with one such line a second. Work
//! of five seconds or more is said in full every time, though: it is rare, and counted, three
//! freezes of 20 s in a row at three videos went unsaid, the app quitting before the minute was
//! over.
//!
//! On a Mac the system runs work of its own on the window's thread too (the system's video
//! player sends its notifications there), outside any of the app's marks: such work held the
//! thread 25 s with nothing in the log. So while the app's own work isn't going on, the watcher
//! also puts a small block on the thread's queue once a second, which runs only once the thread
//! is free; one that waits is said like the app's own work, inside "the system's work".
//!
//! "Inside" is the longest of the known slow steps marked with [`inside`] (importing, installing
//! a Bible, waiting for the library's writer…) when it was at least half of the work, or
//! "unknown". The marks are a clock reading and a
//! few atomic stores, on the window's thread only: the screens' thread never marks or logs here,
//! and an idle app (the loop asleep) costs the watcher's four wake-ups a second.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::applog;

/// Work shorter than this is never said.
const SAY_OVER_MS: u64 = 500;
/// Work still going is said after this long, and again each time this much more has passed.
const SO_FAR_EVERY_MS: u64 = 5_000;
/// How often the watcher looks.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Long work with the same slow step as work said less than this long ago is counted, and the
/// count is said once this long has passed.
const AGAIN_WITHIN_MS: u64 = 60_000;

/// A known slow step of the window's thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Doing {
    Unknown = 0,
    Starting,
    Drawing,
    Painting,
    Command,
    Importing,
    Bible,
    Media,
    Saving,
    Dialog,
    /// Work of the system's own, outside the app's marks (see [`Ping`]).
    System,
}

impl Doing {
    const ALL: [Doing; 11] = [
        Doing::Unknown,
        Doing::Starting,
        Doing::Drawing,
        Doing::Painting,
        Doing::Command,
        Doing::Importing,
        Doing::Bible,
        Doing::Media,
        Doing::Saving,
        Doing::Dialog,
        Doing::System,
    ];

    fn of(code: u8) -> Doing {
        Doing::ALL.get(usize::from(code)).copied().unwrap_or(Doing::Unknown)
    }

    fn words(self) -> &'static str {
        match self {
            Doing::Unknown => "unknown",
            Doing::Starting => "starting up",
            Doing::Drawing => "drawing the window",
            Doing::Painting => "painting the window's small pictures of slides",
            Doing::Command => "a command from sp, the phone remote or an assistant",
            Doing::Importing => "importing songs",
            Doing::Bible => "installing a Bible",
            Doing::Media => "adding pictures and videos",
            Doing::Saving => "waiting for the library's writer",
            Doing::Dialog => "opening a file window or question",
            Doing::System => "the system's work, not the app's",
        }
    }
}

/// Where the window's thread is. Times are milliseconds since the app started, plus one, so
/// that nought means "none".
struct Marks {
    /// When the work going on began; nought while the loop waits.
    since: AtomicU64,
    /// How many pieces of work are open inside one another (an event handled within another).
    depth: AtomicU32,
    /// The slow step going on now.
    doing: AtomicU8,
    /// The longest slow step of the work going on, and how long it took.
    longest: AtomicU8,
    longest_ms: AtomicU64,
    /// The last piece of work over half a second, once it was over (taken by the watcher): how
    /// long it took, and its longest slow step.
    ended_ms: AtomicU64,
    ended_doing: AtomicU8,
}

impl Marks {
    const fn new() -> Marks {
        Marks {
            since: AtomicU64::new(0),
            depth: AtomicU32::new(0),
            doing: AtomicU8::new(0),
            longest: AtomicU8::new(0),
            longest_ms: AtomicU64::new(0),
            ended_ms: AtomicU64::new(0),
            ended_doing: AtomicU8::new(0),
        }
    }

    fn begin(&self, now: u64) {
        if self.depth.fetch_add(1, Relaxed) == 0 {
            self.since.store(now, Relaxed);
            self.longest.store(0, Relaxed);
            self.longest_ms.store(0, Relaxed);
        }
    }

    fn end(&self, now: u64) {
        let before = self.depth.fetch_sub(1, Relaxed);
        if before != 1 {
            // Not the outermost (or, should one end twice, never below nought).
            if before == 0 {
                self.depth.store(0, Relaxed);
            }
            return;
        }
        let since = self.since.swap(0, Relaxed);
        let took = now.saturating_sub(since);
        if since > 0 && took >= SAY_OVER_MS {
            // A step is named only when it was at least half of the work.
            let named = self.longest_ms.load(Relaxed) * 2 >= took;
            self.ended_doing.store(if named { self.longest.load(Relaxed) } else { Doing::Unknown as u8 }, Relaxed);
            self.ended_ms.store(took, Relaxed);
        }
    }

    /// A slow step begins; returns the one it is inside, to go back to.
    fn step(&self, doing: Doing) -> u8 {
        self.doing.swap(doing as u8, Relaxed)
    }

    /// The slow step that began at `began` is over: the one before it goes on.
    fn step_done(&self, doing: Doing, before: u8, began: u64, now: u64) {
        self.doing.store(before, Relaxed);
        let took = now.saturating_sub(began);
        if took >= self.longest_ms.load(Relaxed) {
            self.longest_ms.store(took, Relaxed);
            self.longest.store(doing as u8, Relaxed);
        }
    }

    /// What the watcher sees: when the work going on began (nought for none), the slow step
    /// going on, and the last long piece of work if it has ended since the last look.
    fn seen(&self) -> (u64, Doing, Option<(u64, Doing)>) {
        let ended = self.ended_ms.swap(0, Relaxed);
        let ended = (ended > 0).then(|| (ended, Doing::of(self.ended_doing.load(Relaxed))));
        (self.since.load(Relaxed), Doing::of(self.doing.load(Relaxed)), ended)
    }
}

static MARKS: Marks = Marks::new();
static STARTED: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Marks the window's thread busy until it is dropped: held for each event the loop hands over.
pub struct Busy(());

pub fn busy() -> Busy {
    MARKS.begin(now_ms());
    Busy(())
}

impl Drop for Busy {
    fn drop(&mut self) {
        MARKS.end(now_ms());
    }
}

/// Marks a known slow step until it is dropped.
pub struct Inside {
    doing: Doing,
    before: u8,
    began: u64,
}

pub fn inside(doing: Doing) -> Inside {
    Inside { doing, before: MARKS.step(doing), began: now_ms() }
}

impl Drop for Inside {
    fn drop(&mut self) {
        MARKS.step_done(self.doing, self.before, self.began, now_ms());
    }
}

/// What the watcher has said, kept where the quit can reach it too.
static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// The app is quitting: the window's thread soon leaves its loop, after which nothing runs the
/// watcher's block (see [`Ping`]), so none is put there any more.
static QUITTING: AtomicBool = AtomicBool::new(false);

fn watched() -> std::sync::MutexGuard<'static, Option<Watch>> {
    WATCH.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Starts the watcher (once).
pub fn watch() {
    static STARTED_WATCH: OnceLock<()> = OnceLock::new();
    STARTED_WATCH.get_or_init(|| {
        now_ms();
        let _ = std::thread::Builder::new().name("stall watch".to_owned()).spawn(|| {
            #[cfg(target_os = "macos")]
            let mut ping = Ping::default();
            loop {
                std::thread::sleep(LOOK_EVERY);
                let now = now_ms();
                let (since, doing, ended) = MARKS.seen();
                // Work of the system's own that ended (see `Ping`), beside the app's own.
                let system: Option<(u64, Doing)> = None;
                #[cfg(target_os = "macos")]
                let (since, doing, system) = if QUITTING.load(Relaxed) {
                    (since, doing, system)
                } else {
                    let (since, doing, system, send) = ping.fold(now, ping::answered(), since, doing);
                    if send {
                        ping::send();
                    }
                    (since, doing, system)
                };
                let lines = watched().get_or_insert_with(Watch::default).look(
                    now,
                    since,
                    doing,
                    ended.into_iter().chain(system),
                );
                for line in lines {
                    applog::event("stall", &line);
                }
            }
        });
    });
}

/// The app is quitting: long work counted and not said yet is said now, as the log may end
/// before its minute is over.
pub fn quitting() {
    QUITTING.store(true, Relaxed);
    let lines = watched().as_mut().map(|watch| watch.counted(now_ms())).unwrap_or_default();
    for line in lines {
        applog::event("stall", &line);
    }
}

/// Whether the app has begun to quit.
pub fn is_quitting() -> bool {
    QUITTING.load(Relaxed)
}

/// How often, at most, the watcher puts its block on the window's thread's queue (see [`Ping`]).
#[cfg(target_os = "macos")]
const PING_EVERY_MS: u64 = 1_000;

/// The watcher's block on the window's thread's queue: when it was put there, if it hasn't run
/// yet, and whether the app's own work held the thread meanwhile (which the marks say).
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Ping {
    sent: Option<u64>,
    covered: bool,
    last_sent: u64,
}

#[cfg(target_os = "macos")]
impl Ping {
    /// What the marks say of the work going on (`since`, `doing`), with work the block found
    /// outside them: a block still waiting while none of the app's own work goes on is work
    /// since it was put there, inside the system's; one that ran late (`answered`: when the last
    /// block ran) is work that ended, unless the app's own work held it up. That is said even if
    /// the app's own work has begun since (as it does at once, after a long hold), beside any
    /// work of the app's own that ended. Also says whether to put a block there now.
    fn fold(&mut self, now: u64, answered: u64, since: u64, doing: Doing) -> (u64, Doing, Option<(u64, Doing)>, bool) {
        if let Some(sent) = self.sent {
            if answered >= sent {
                self.sent = None;
                let late = answered - sent;
                if !self.covered && late >= SAY_OVER_MS {
                    return (since, doing, Some((late, Doing::System)), false);
                }
            } else if since != 0 {
                self.covered = true;
            } else if self.covered {
                // The app's work that held it is over, and it still waits: from now on it is the
                // system's.
                self.sent = Some(now);
                self.covered = false;
            } else {
                return (sent, Doing::System, None, false);
            }
        }
        let send = self.sent.is_none() && since == 0 && now.saturating_sub(self.last_sent) >= PING_EVERY_MS;
        if send {
            (self.sent, self.covered, self.last_sent) = (Some(now), false, now);
        }
        (since, doing, None, send)
    }
}

/// The block itself, put on the main queue, which the window's thread runs whenever it is free.
#[cfg(target_os = "macos")]
mod ping {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    /// When the last block ran (as `now_ms` counts), nought before the first.
    static ANSWERED: AtomicU64 = AtomicU64::new(0);

    fn run() {
        ANSWERED.store(super::now_ms(), Relaxed);
    }

    pub(super) fn send() {
        sp_video::on_main_queue(run);
    }

    pub(super) fn answered() -> u64 {
        ANSWERED.load(Relaxed)
    }
}

/// Long work with one slow step that has come again since it was last said.
#[derive(Clone, Copy, Default)]
struct Again {
    /// When work with this slow step was last said (in full, or counted with others); nought
    /// when it has not been for a minute or more.
    said_at: u64,
    /// How many came since, how long they took in all, and the longest.
    count: u64,
    total_ms: u64,
    longest_ms: u64,
}

/// What the watcher has said of the work going on.
#[derive(Default)]
struct Watch {
    /// The work it last said "so far" of (when it began), and how long it had been going then.
    told: Option<(u64, u64)>,
    /// Long work that came again within a minute, for each slow step.
    again: [Again; Doing::ALL.len()],
}

impl Watch {
    /// What to say now, at `now`, of the work that began at `since` (nought: none), inside
    /// `doing`, and of the long work that `ended` since the last look.
    fn look(
        &mut self,
        now: u64,
        since: u64,
        doing: Doing,
        ended: impl IntoIterator<Item = (u64, Doing)>,
    ) -> Vec<String> {
        let mut said = Vec::new();
        // The minute's count of long work that came again is said by the clock, so the last of
        // it is said too when no more comes.
        for (again, inside) in self.again.iter_mut().zip(Doing::ALL) {
            if again.said_at == 0 || now.saturating_sub(again.said_at) < AGAIN_WITHIN_MS {
                continue;
            }
            if again.count > 0 {
                said.push(again_line(again, now, inside));
            }
            // A minute with none ends it: the next is said in full again.
            *again = Again { said_at: if again.count > 0 { now } else { 0 }, ..Again::default() };
        }
        for (took, inside) in ended {
            let again = &mut self.again[inside as usize];
            // Work long enough to be said as it went on is said in full each time.
            if again.said_at == 0 || took >= SO_FAR_EVERY_MS {
                if again.said_at == 0 {
                    again.said_at = now;
                }
                said.push(format!(
                    "the window's thread was busy {:.1} s (inside: {})",
                    took as f64 / 1000.0,
                    inside.words()
                ));
            } else {
                again.count += 1;
                again.total_ms += took;
                again.longest_ms = again.longest_ms.max(took);
            }
        }
        if since == 0 {
            self.told = None;
            return said;
        }
        let going = now.saturating_sub(since);
        let due = match self.told {
            Some((began, at)) if began == since => going >= at + SO_FAR_EVERY_MS,
            _ => going >= SO_FAR_EVERY_MS,
        };
        if due {
            // Said in whole steps of five seconds, as they pass.
            let step = going / SO_FAR_EVERY_MS * SO_FAR_EVERY_MS;
            self.told = Some((since, step));
            said.push(format!(
                "the window's thread has been busy {} s so far (inside: {})",
                step / 1000,
                doing.words()
            ));
        }
        said
    }

    /// Long work counted since its minute began, said now, as the app quits.
    fn counted(&mut self, now: u64) -> Vec<String> {
        let mut said = Vec::new();
        for (again, inside) in self.again.iter_mut().zip(Doing::ALL) {
            if again.count > 0 {
                said.push(again_line(again, now, inside));
            }
            *again = Again::default();
        }
        said
    }
}

/// The line for long work that came again since `again` was said.
fn again_line(again: &Again, now: u64, inside: Doing) -> String {
    format!(
        "the window's thread was busy again {} {} in {:.0} s, {:.1} s in all, the longest {:.1} s (inside: {})",
        again.count,
        if again.count == 1 { "time" } else { "times" },
        now.saturating_sub(again.said_at) as f64 / 1000.0,
        again.total_ms as f64 / 1000.0,
        again.longest_ms as f64 / 1000.0,
        inside.words()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_over_half_a_second_is_said_once_it_is_over_with_its_slow_step() {
        let marks = Marks::new();
        let mut watch = Watch::default();
        // A short piece of work says nothing.
        marks.begin(1_000);
        marks.end(1_200);
        let (since, doing, ended) = marks.seen();
        assert!(watch.look(1_250, since, doing, ended).is_empty());
        // A long one, mostly an import, is said as it ends.
        marks.begin(2_000);
        let before = marks.step(Doing::Drawing);
        marks.step_done(Doing::Drawing, before, 2_000, 2_100);
        let before = marks.step(Doing::Importing);
        let (since, doing, ended) = marks.seen();
        assert_eq!((since, doing, ended), (2_000, Doing::Importing, None));
        assert!(watch.look(3_000, since, doing, ended).is_empty(), "under five seconds, nothing yet");
        marks.step_done(Doing::Importing, before, 2_100, 6_200);
        marks.end(6_300);
        let (since, doing, ended) = marks.seen();
        assert_eq!(since, 0);
        assert_eq!(doing, Doing::Unknown);
        assert_eq!(
            watch.look(6_400, since, doing, ended),
            ["the window's thread was busy 4.3 s (inside: importing songs)"]
        );
        // Said once.
        let (since, doing, ended) = marks.seen();
        assert!(watch.look(6_650, since, doing, ended).is_empty());
    }

    #[test]
    fn a_step_that_was_a_small_part_of_long_work_is_not_named() {
        let marks = Marks::new();
        let mut watch = Watch::default();
        marks.begin(1_000);
        let before = marks.step(Doing::Drawing);
        marks.step_done(Doing::Drawing, before, 1_000, 1_050);
        marks.end(2_000);
        let (since, doing, ended) = marks.seen();
        assert_eq!(watch.look(2_100, since, doing, ended), ["the window's thread was busy 1.0 s (inside: unknown)"]);
    }

    #[test]
    fn work_still_going_is_said_every_five_seconds() {
        let mut watch = Watch::default();
        let began = 10_000;
        let mut said = Vec::new();
        // The watcher looks every 250 ms for 16 seconds.
        for at in (0..=16_000).step_by(250) {
            said.extend(watch.look(began + at, began, Doing::Unknown, None));
        }
        assert_eq!(
            said,
            [
                "the window's thread has been busy 5 s so far (inside: unknown)",
                "the window's thread has been busy 10 s so far (inside: unknown)",
                "the window's thread has been busy 15 s so far (inside: unknown)",
            ]
        );
        // Over, and then another long piece of work: counted afresh.
        assert_eq!(
            watch.look(began + 16_250, 0, Doing::Unknown, Some((16_100, Doing::Saving))),
            ["the window's thread was busy 16.1 s (inside: waiting for the library's writer)"]
        );
        assert!(watch.look(40_000, 39_000, Doing::Bible, None).is_empty());
        assert_eq!(
            watch.look(44_000, 39_000, Doing::Bible, None),
            ["the window's thread has been busy 5 s so far (inside: installing a Bible)"]
        );
    }

    #[test]
    fn long_work_that_comes_again_and_again_is_said_once_and_then_counted_each_minute() {
        let mut watch = Watch::default();
        let mut said = Vec::new();
        // A drawing of a second ends every second for three and a half minutes, as when a
        // window can't be shown; the watcher looks four times a second.
        for at in (1_000..=210_000u64).step_by(250) {
            let ended = (at % 1_000 == 0).then_some((if at == 5_000 { 1_100 } else { 1_000 }, Doing::Drawing));
            said.extend(watch.look(at, 0, Doing::Unknown, ended));
        }
        assert_eq!(
            said,
            [
                "the window's thread was busy 1.0 s (inside: drawing the window)",
                "the window's thread was busy again 59 times in 60 s, 59.1 s in all, the longest 1.1 s (inside: drawing \
                 the window)",
                "the window's thread was busy again 60 times in 60 s, 60.0 s in all, the longest 1.0 s (inside: drawing \
                 the window)",
                "the window's thread was busy again 60 times in 60 s, 60.0 s in all, the longest 1.0 s (inside: drawing \
                 the window)",
            ]
        );
        // They stop: what came since the last count is said when its minute is over, though
        // nothing ends then.
        said.clear();
        for at in (210_250..=400_000u64).step_by(250) {
            said.extend(watch.look(at, 0, Doing::Unknown, None));
        }
        assert_eq!(
            said,
            ["the window's thread was busy again 30 times in 60 s, 30.0 s in all, the longest 1.0 s (inside: drawing \
              the window)"]
        );
        // After a minute with none, the next is said in full again.
        assert_eq!(
            watch.look(400_250, 0, Doing::Unknown, Some((700, Doing::Drawing))),
            ["the window's thread was busy 0.7 s (inside: drawing the window)"]
        );
    }

    #[test]
    fn long_work_with_another_slow_step_is_said_in_full_among_the_ones_counted() {
        let mut watch = Watch::default();
        assert_eq!(watch.look(1_000, 0, Doing::Unknown, Some((1_000, Doing::Drawing))).len(), 1);
        assert!(watch.look(2_000, 0, Doing::Unknown, Some((1_000, Doing::Drawing))).is_empty());
        assert_eq!(
            watch.look(3_000, 0, Doing::Unknown, Some((4_300, Doing::Importing))),
            ["the window's thread was busy 4.3 s (inside: importing songs)"]
        );
        assert!(watch.look(4_000, 0, Doing::Unknown, Some((1_000, Doing::Drawing))).is_empty());
        // One came again: said as one time.
        assert_eq!(
            watch.look(62_000, 0, Doing::Unknown, Some((900, Doing::Importing))),
            [
                "the window's thread was busy again 2 times in 61 s, 2.0 s in all, the longest 1.0 s (inside: drawing the \
              window)"
            ]
        );
        assert_eq!(
            watch.look(64_000, 0, Doing::Unknown, None),
            ["the window's thread was busy again 1 time in 61 s, 0.9 s in all, the longest 0.9 s (inside: importing \
              songs)"]
        );
    }

    /// Freezes of 20 s at three videos in a row went unsaid, counted with each other and the app
    /// quitting before the minute was over: work of five seconds or more is said in full each
    /// time, and what is still counted is said as the app quits.
    #[test]
    fn work_of_five_seconds_or_more_is_said_in_full_each_time_and_counts_are_said_at_the_quit() {
        let mut watch = Watch::default();
        assert_eq!(
            watch.look(20_000, 0, Doing::Unknown, Some((17_800, Doing::Unknown))),
            ["the window's thread was busy 17.8 s (inside: unknown)"]
        );
        assert_eq!(
            watch.look(45_000, 0, Doing::Unknown, Some((21_000, Doing::Unknown))),
            ["the window's thread was busy 21.0 s (inside: unknown)"]
        );
        // A short one within the minute is still counted, and said as the app quits; once.
        assert!(watch.look(46_000, 0, Doing::Unknown, Some((900, Doing::Unknown))).is_empty());
        assert_eq!(
            watch.counted(50_000),
            ["the window's thread was busy again 1 time in 30 s, 0.9 s in all, the longest 0.9 s (inside: unknown)"]
        );
        assert!(watch.counted(51_000).is_empty());
    }

    /// The watcher's block, put on the window's thread's queue each second while none of the
    /// app's own work goes on, runs at once when the thread is free. Held by the system's own
    /// work, the block waits, and that is said as the app's own work is, "so far" every five
    /// seconds and in full once the block has run.
    #[cfg(target_os = "macos")]
    #[test]
    fn work_outside_the_apps_marks_is_found_by_the_block_on_the_queue() {
        let (mut ping, mut watch) = (Ping::default(), Watch::default());
        let (mut answered, mut said, mut sent) = (0, Vec::new(), Vec::new());
        // The thread is free until 2_300 ms, held until 27_300 ms, then free again.
        for at in (1_000..=30_000u64).step_by(250) {
            let held = (2_300..27_300).contains(&at);
            if at >= 27_300 && answered < 27_300 && sent.last().is_some_and(|sent| *sent < 27_300) {
                answered = 27_300;
            }
            let (since, doing, ended, send) = ping.fold(at, answered, 0, Doing::Unknown);
            if send {
                sent.push(at);
                if !held {
                    answered = at + 1;
                }
            }
            said.extend(watch.look(at, since, doing, ended));
        }
        assert_eq!(sent[..4], [1_000, 2_000, 3_000, 27_750]);
        assert_eq!(
            said,
            [
                "the window's thread has been busy 5 s so far (inside: the system's work, not the app's)",
                "the window's thread has been busy 10 s so far (inside: the system's work, not the app's)",
                "the window's thread has been busy 15 s so far (inside: the system's work, not the app's)",
                "the window's thread has been busy 20 s so far (inside: the system's work, not the app's)",
                "the window's thread was busy 24.3 s (inside: the system's work, not the app's)",
            ]
        );
    }

    /// The app's own work, which the marks say, holds the block up too: that isn't said twice.
    /// But once the app's work is over, a block still waiting is the system's work from then on.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_apps_own_work_holding_the_block_is_said_by_the_marks_only() {
        let mut ping = Ping::default();
        assert!(ping.fold(1_000, 0, 0, Doing::Unknown).3, "a block is put there");
        // The app's own work, from 1_100 to 9_000: the marks say it, alone.
        assert_eq!(ping.fold(1_250, 0, 1_100, Doing::Importing), (1_100, Doing::Importing, None, false));
        // It ends, and the block runs right after: nothing more is said, and the next block goes.
        assert_eq!(ping.fold(9_250, 9_001, 0, Doing::Unknown), (0, Doing::Unknown, None, true));
        // That one is held by the app's drawing, then by the system's work: counted from the
        // drawing's end.
        assert_eq!(ping.fold(9_500, 9_001, 9_400, Doing::Drawing).0, 9_400);
        assert_eq!(ping.fold(10_000, 9_001, 0, Doing::Unknown), (0, Doing::Unknown, None, false));
        assert_eq!(ping.fold(10_250, 9_001, 0, Doing::Unknown), (10_000, Doing::System, None, false));
        assert_eq!(
            ping.fold(11_250, 11_100, 0, Doing::Unknown),
            (0, Doing::Unknown, Some((1_100, Doing::System)), false)
        );
        // Held by the system's work, then run as the app's own work begins: still said.
        assert!(ping.fold(12_250, 11_100, 0, Doing::Unknown).3);
        assert_eq!(ping.fold(12_500, 11_100, 0, Doing::Unknown), (12_250, Doing::System, None, false));
        assert_eq!(
            ping.fold(21_750, 21_600, 21_650, Doing::Drawing),
            (21_650, Doing::Drawing, Some((9_350, Doing::System)), false)
        );
    }

    /// Work of the app's own and of the system's that both ended since the last look are both
    /// said, neither in place of the other.
    #[test]
    fn work_of_the_apps_and_of_the_systems_ending_in_one_look_are_both_said() {
        let mut watch = Watch::default();
        let ended = [(7_900, Doing::Importing), (9_350, Doing::System)];
        assert_eq!(
            watch.look(21_750, 0, Doing::Unknown, ended),
            [
                "the window's thread was busy 7.9 s (inside: importing songs)",
                "the window's thread was busy 9.3 s (inside: the system's work, not the app's)",
            ]
        );
    }

    #[test]
    fn work_inside_work_counts_once_from_the_outermost() {
        let marks = Marks::new();
        marks.begin(100);
        marks.begin(150);
        marks.end(900);
        assert_eq!(marks.seen().0, 100, "the inner end doesn't end the work");
        marks.end(1_000);
        let (since, _, ended) = marks.seen();
        assert_eq!((since, ended), (0, Some((900, Doing::Unknown))));
        // An end too many is let go.
        marks.end(1_100);
        marks.begin(2_000);
        assert_eq!(marks.seen().0, 2_000);
    }
}
