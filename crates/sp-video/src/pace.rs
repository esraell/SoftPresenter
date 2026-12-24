//! How evenly a playing video's pictures reach the screens, counted where the screens take each
//! one from the player (whichever engine plays it), for the app to say once a minute while a
//! video plays and when it stops (`Player::take_pace`), and in all, over the minutes taken that
//! way, for anything else that reports on the app (`take_pace_totals`).
//!
//! Each picture carries its time in the video and the moment it was due on screen. When the
//! screens take one:
//! - it is **shown**;
//! - pictures of the video between it and the one taken before were never taken: **dropped**
//!   (a newer one was there first, so the screens didn't look in time);
//! - pictures FFmpeg gave that a newer one replaced before the screens had taken any of their
//!   run (as the video starts, or FFmpeg starts again) were never taken either, and no picture
//!   taken before them counts them as dropped: **never taken at a start**;
//! - taken more than one picture's time after it was due, it is **late** (the decoder or the
//!   screens fell behind);
//! - taken more than one and a half pictures' times after the one before, the picture before was
//!   on screen for longer than its time: each whole picture's time over one is **repeated**.
//!
//! What a pause, a seek, a loop going round or another file taking over leaves between two
//! pictures counts as none of these: the next picture begins afresh. Only a looping video whose
//! next pass FFmpeg starts afresh (its run reached its end) counts the time its last picture
//! stayed up meanwhile, as repeated pictures: a stand on the last picture shows in the log
//! (a loop FFmpeg takes round by itself is one run anyway). **Expected** is the time it
//! played (not paused) times its pictures a second, so a video that kept up shows about as many
//! as expected.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A minute (or the part of one a video played before it stopped) of a video's pictures
/// reaching the screens, or (from [`take_pace_totals`]) all of them since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaceMinute {
    /// Its pictures a second, as the file says.
    pub fps: f64,
    /// How long it played (not paused).
    pub played: Duration,
    /// The pictures it played in that time, at its pictures a second.
    pub expected: u64,
    /// The pictures FFmpeg gave; `None` for the system's player, which gives one only when the
    /// screens ask.
    pub decoded: Option<u64>,
    pub shown: u64,
    pub dropped: u64,
    /// Pictures FFmpeg gave that a newer one replaced before the screens had taken any picture
    /// of their run: not in `dropped`, which counts only between two pictures taken.
    pub never_taken_at_start: u64,
    pub repeated: u64,
    pub late: u64,
    /// The longest time between two pictures taken while it played.
    pub longest_gap: Duration,
}

impl PaceMinute {
    /// The log's words for it, for the video of this name.
    pub fn words(&self, name: &str) -> String {
        let decoded = self.decoded.map_or(String::new(), |decoded| format!("{decoded} decoded, "));
        // Only FFmpeg gives pictures before they are taken: the system's player's line is as it was.
        let at_start =
            self.decoded.map_or(String::new(), |_| format!("{} never taken at a start, ", self.never_taken_at_start));
        let gap = if self.longest_gap.is_zero() {
            String::new()
        } else {
            format!(", longest gap {:.1} ms", self.longest_gap.as_secs_f64() * 1000.0)
        };
        format!(
            "{name} at {} fps, in the {:.0} s it played: {} pictures expected, {decoded}{} shown, {} dropped, \
             {at_start}{} repeated, {} late{gap}",
            fps_words(self.fps),
            self.played.as_secs_f64(),
            self.expected,
            self.shown,
            self.dropped,
            self.repeated,
            self.late,
        )
    }

    /// Adds another's counts to these (the rate becomes the other's).
    fn add(&mut self, other: &PaceMinute) {
        self.fps = other.fps;
        self.played += other.played;
        self.expected += other.expected;
        self.decoded = match (self.decoded, other.decoded) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
        self.shown += other.shown;
        self.dropped += other.dropped;
        self.never_taken_at_start += other.never_taken_at_start;
        self.repeated += other.repeated;
        self.late += other.late;
        self.longest_gap = self.longest_gap.max(other.longest_gap);
    }
}

/// What the screens have done with a video's pictures since it was opened, for whoever compares one
/// part of its play with another (`Frames::taken_so_far`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The pictures taken.
    pub shown: u64,
    /// Those gone by between two taken (**dropped** above).
    pub skipped: u64,
    /// Of the skipped ones, those the screens didn't look for in the time they were due. (The others
    /// they looked for, and the player had none to give.)
    pub not_looked_for: u64,
}

/// How long the screens' looks at a video are remembered: as far back as pictures count as skipped.
const LOOKS_KEPT: Duration = Duration::from_secs(3);

/// How long the video plays between two looks at whether it keeps up.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// How many looks in a row it must have fallen behind at: one hiccup is over by the second.
const LOOKS: u32 = 2;
/// It falls behind when the screens showed fewer than this part of the pictures the eye takes for
/// smooth ([`SMOOTH`], or the video's own if fewer): a 30 fps video is down to 20 pictures a second.
const ENOUGH: f64 = 2.0 / 3.0;
/// More pictures a second than this aren't missed: a 60 fps video on a 30 Hz screen is no fault.
const SMOOTH: f64 = 30.0;
/// The least time between two pictures of a file that both count as there to show: a little under a
/// thirtieth of a second, as times are rounded.
#[cfg(target_os = "macos")]
pub(crate) const SMOOTH_APART: f64 = 1.0 / SMOOTH - 0.002;

/// Pictures so far behind their times, for so long on end, are told of.
const FAR_BEHIND: Duration = Duration::from_secs(3);
const FAR_BEHIND_FOR: Duration = Duration::from_secs(10);
/// A video whose pictures are later than this isn't kept up with, however many are shown.
const IN_STEP: Duration = Duration::from_millis(500);

/// How a playing video falls behind on this computer (see [`crate::Player::take_behind`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Behind {
    /// The screens show too few of its pictures a second, for twenty seconds.
    FewPictures { shown: f64, fps: f64 },
    /// Its pictures come so many seconds after their times (behind its sound, if it has one), more than
    /// three for ten seconds.
    ItsTime(f64),
}

/// Whether the screens keep up with a playing video (see [`Pace::take_behind`]).
#[derive(Debug, Default)]
struct KeepsUp {
    played: Duration,
    shown: u64,
    /// Looks in a row it had fallen behind at, and the pictures a second shown at the last.
    behind: u32,
    /// Looks in a row it had kept up at.
    well: u32,
    a_second: f64,
    /// The stretches of the video the screens took pictures of since the last look: from one
    /// picture's time to a later one's, and how many they took after the first.
    runs: Runs,
    /// A look that found too few pictures shown, and waits for what the file says.
    question: Option<Question>,
    /// A video was being checked since the last look: this one says nothing of the video playing.
    checking: bool,
    /// How late the picture taken last came.
    late: Duration,
    /// When the last picture was taken, and since when all have been [`FAR_BEHIND`].
    came_at: Option<Instant>,
    far_since: Option<Instant>,
    /// No picture was taken for so long that the lag since says nothing of the decoder (no screen showed
    /// the video, or the computer slept), until one is in step again.
    stood: bool,
}

/// Stretches of a video the screens took pictures of (see [`KeepsUp::runs`]).
pub(crate) type Runs = Vec<(f64, f64, u64)>;

/// A look that found too few pictures shown for the video's rate. The file may have no more there: a
/// screen recording has one only when something moves.
#[derive(Debug)]
struct Question {
    /// The pictures a second shown.
    a_second: f64,
    /// It still counts: no later look found that the video keeps up, and no other file took over.
    stands: bool,
}

/// Whether the screens took too few of the pictures the file has in these stretches, `there` of them
/// (no closer than the eye takes for smooth: see [`SMOOTH`]).
pub(crate) fn took_too_few(runs: &[(f64, f64, u64)], there: u64) -> bool {
    let taken: u64 = runs.iter().map(|(_, _, taken)| taken).sum();
    (taken as f64) < there as f64 * ENOUGH
}

impl KeepsUp {
    /// The screens took the picture at `at`, the one before it being at `before`.
    fn took(&mut self, before: f64, at: f64) {
        match self.runs.last_mut() {
            Some((_, to, took)) if *to == before => (*to, *took) = (at, *took + 1),
            _ => self.runs.push((before, at, 1)),
        }
    }

    /// The screens took a picture at `now` that came so `late`.
    fn came(&mut self, late: Duration, now: Instant) {
        let stood = self.came_at.is_some_and(|at| now.saturating_duration_since(at) >= FAR_BEHIND);
        self.stood = (self.stood || stood) && late >= IN_STEP;
        self.far_since = self.far_since.or(Some(now)).filter(|_| late > FAR_BEHIND && !self.stood);
        (self.late, self.came_at) = (late, Some(now));
    }

    /// The next picture says nothing of how late the ones before it came.
    fn new_run(&mut self) {
        (self.late, self.came_at, self.far_since, self.stood) = (Duration::ZERO, None, None, false);
    }

    /// It has played for longer. When a look finds too few pictures shown and the file can be asked
    /// (`askable`), it gives what to ask about, and says nothing until [`KeepsUp::answered`]. One
    /// question is open at a time: a look that would ask another meanwhile says nothing.
    fn played(&mut self, more: Duration, fps: f64, askable: bool) -> Option<Runs> {
        self.played += more;
        if self.played < LOOK_EVERY {
            return None;
        }
        if std::mem::take(&mut self.checking) {
            (self.played, self.shown) = (Duration::ZERO, 0);
            self.runs.clear();
            return None;
        }
        // Testing aid: SOFTPRESENTER_VIDEO_BEHIND=<n> takes the screens to show only n of a
        // video's pictures a second.
        let said = crate::testing_aid("SOFTPRESENTER_VIDEO_BEHIND").and_then(|n| n.trim().parse().ok());
        let a_second = said.unwrap_or(self.shown as f64 / self.played.as_secs_f64());
        // None at all is another thing: no screen is on, or the video gives no picture.
        let seen = fps > 0.0 && self.shown > 0;
        let behind = seen && a_second < fps.min(SMOOTH) * ENOUGH;
        (self.played, self.shown) = (Duration::ZERO, 0);
        let runs = std::mem::take(&mut self.runs);
        if behind && askable && said.is_none() {
            if self.question.is_some() {
                return None;
            }
            self.question = Some(Question { a_second, stands: true });
            return Some(runs);
        }
        self.look(a_second, behind, seen && !behind && self.late < IN_STEP);
        None
    }

    /// What a look found.
    fn look(&mut self, a_second: f64, behind: bool, well: bool) {
        self.a_second = a_second;
        self.behind = if behind { self.behind + 1 } else { 0 };
        self.well = if well { self.well + 1 } else { 0 };
        if !behind {
            self.forget_question();
        }
    }

    /// The question asked no longer counts, but stays open until its answer comes.
    fn forget_question(&mut self) {
        if let Some(question) = &mut self.question {
            question.stands = false;
        }
    }

    /// What the file said to the question asked: whether too few of its pictures were taken; `None`
    /// when it couldn't say. Unless they were, the look says nothing for or against the computer.
    fn answered(&mut self, too_few: Option<bool>) {
        if let Some(Question { a_second, stands: true }) = self.question.take() {
            self.look(a_second, too_few == Some(true), false);
        }
    }
}

/// A rate as the log says it: `30`, `29.97`, `23.976`.
pub fn fps_words(fps: f64) -> String {
    let said = format!("{fps:.3}");
    said.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The sum of every minute taken with `Player::take_pace` since [`take_pace_totals`] was last
/// asked (the app takes them for the video behind the words), for whatever reports on the app;
/// nothing in the app itself asks.
static TOTALS: Mutex<Option<PaceMinute>> = Mutex::new(None);

/// What the pictures of the videos whose minutes were taken (see `Player::take_pace`) did since
/// this was last asked (see [`PaceMinute`]), and begins counting again; `None` when none has
/// played since.
pub fn take_pace_totals() -> Option<PaceMinute> {
    TOTALS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// One player's counts: its engines hand out the pictures (and FFmpeg's says what it decoded),
/// the player says when it plays.
#[derive(Debug, Default)]
pub(crate) struct Pace(Mutex<Counts>);

#[derive(Debug, Default)]
struct Counts {
    minute: PaceMinute,
    /// When this minute's counting began.
    since: Option<Instant>,
    /// The picture taken last, while this run of pictures lasts: its time in the video, and
    /// when it was taken.
    last: Option<(f64, Instant)>,
    /// When that picture was due on screen.
    last_due: Option<Instant>,
    /// A looping video went round by starting its next pass afresh (see [`Pace::went_round`]):
    /// the next picture taken begins a new run, but the time the last stayed up counts.
    went_round: bool,
    /// When the player was last seen playing, to add the time since.
    playing_since: Option<Instant>,
    keeps_up: KeepsUp,
    so_far: Taken,
    /// When the screens looked for a picture lately, whether or not they got one.
    looks: VecDeque<Instant>,
}

impl Counts {
    /// How many of the `skipped` pictures before one due at `due` the screens didn't look for while
    /// they were due, each for the time of one `picture`.
    fn not_looked_for(&self, skipped: u64, due: Instant, picture: Duration) -> u64 {
        let mut until = due;
        let mut count = 0;
        for _ in 0..skipped {
            let Some(from) = until.checked_sub(picture) else { break };
            count += u64::from(!self.looks.iter().any(|look| (from..until).contains(look)));
            until = from;
        }
        count
    }
}

impl Pace {
    fn counts(&self) -> std::sync::MutexGuard<'_, Counts> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The video's pictures a second (another file's, once it takes over).
    pub(crate) fn set_fps(&self, fps: f64) {
        self.counts().minute.fps = fps;
    }

    /// Another file takes over, of this many pictures a second: the next picture begins a new
    /// run, and whether it keeps up is looked at afresh.
    pub(crate) fn takes_over(&self, fps: f64) {
        self.set_fps(fps);
        self.break_run();
        let mut counts = self.counts();
        // An answer still to come is about the file before.
        counts.keeps_up.forget_question();
        let question = counts.keeps_up.question.take();
        counts.keeps_up = KeepsUp { question, ..KeepsUp::default() };
    }

    /// FFmpeg has given a picture.
    pub(crate) fn decoded(&self) {
        let mut counts = self.counts();
        *counts.minute.decoded.get_or_insert(0) += 1;
    }

    /// FFmpeg's newest picture replaced one the screens never took. Counted here only while no
    /// picture of this run has been taken: after one has, the next picture taken counts it as
    /// dropped. Called with the picture's slot held, so no picture is taken in between.
    pub(crate) fn replaced_untaken(&self) {
        let mut counts = self.counts();
        if counts.last.is_none() || counts.went_round {
            counts.minute.never_taken_at_start += 1;
        }
    }

    /// The screens look for a picture.
    pub(crate) fn looked(&self) {
        self.looked_at(Instant::now());
    }

    fn looked_at(&self, now: Instant) {
        let mut counts = self.counts();
        while counts.looks.front().is_some_and(|look| now.saturating_duration_since(*look) > LOOKS_KEPT) {
            counts.looks.pop_front();
        }
        counts.looks.push_back(now);
    }

    /// See [`Taken`].
    pub(crate) fn so_far(&self) -> Taken {
        self.counts().so_far
    }

    /// The screens have taken a picture: `at` is its time in the video, in seconds, and `due` when
    /// it was due on screen.
    pub(crate) fn taken(&self, at: f64, due: Instant) {
        self.taken_now(at, due, Instant::now());
    }

    fn taken_now(&self, at: f64, due: Instant, now: Instant) {
        let mut counts = self.counts();
        counts.since.get_or_insert(now);
        // The first picture of a looping video's next pass, its time stepping back to the start, or
        // the same again where only the first of the pass before was taken (a loop of one picture).
        // The last of the pass before, later than the one taken before it, can still be taken after
        // the pass was started again.
        let first_of_pass = counts.went_round && counts.last.is_none_or(|(before, _)| at <= before);
        if first_of_pass {
            counts.went_round = false;
        }
        counts.keeps_up.shown += 1;
        counts.so_far.shown += 1;
        counts.keeps_up.came(now.saturating_duration_since(due), now);
        // The pictures of one run: as much further on in the video as the time that has passed.
        if let Some((before, taken)) = counts.last
            && at > before
            && at - before < now.saturating_duration_since(taken).as_secs_f64() + 0.5
        {
            counts.keeps_up.took(before, at);
        }
        let fps = counts.minute.fps;
        let minute = &mut counts.minute;
        minute.shown += 1;
        if fps > 0.0 {
            let picture = 1.0 / fps;
            if now.saturating_duration_since(due).as_secs_f64() > picture {
                minute.late += 1;
            }
            // Later in the same run of pictures (a step back, or a long way on, is a new run),
            // or the first of a looping video's next pass: the time the one before stayed up
            // counts as in a run, though nothing between the two was dropped.
            if let Some((before, taken)) = counts.last
                && (first_of_pass || (at > before && at - before < 2.0))
            {
                if !first_of_pass {
                    let skipped = (((at - before) * fps).round() as u64).saturating_sub(1);
                    let not_looked_for = counts.not_looked_for(skipped, due, Duration::from_secs_f64(picture));
                    counts.minute.dropped += skipped;
                    counts.so_far.skipped += skipped;
                    counts.so_far.not_looked_for += not_looked_for;
                }
                let minute = &mut counts.minute;
                let gap = now.saturating_duration_since(taken);
                minute.longest_gap = minute.longest_gap.max(gap);
                if gap.as_secs_f64() > 1.5 * picture {
                    minute.repeated += ((gap.as_secs_f64() * fps).round() as u64).saturating_sub(1);
                }
            }
        }
        counts.last = Some((at, now));
        counts.last_due = Some(due);
    }

    /// When the picture after the one taken last is due on screen; `None` until one of this run of
    /// pictures has been taken (after a start, a pause, a seek or a loop going round).
    pub(crate) fn next_due(&self) -> Option<Instant> {
        let counts = self.counts();
        counts.last.filter(|_| !counts.went_round && counts.minute.fps > 0.0)?;
        let picture = Duration::try_from_secs_f64(1.0 / counts.minute.fps).ok()?;
        counts.last_due?.checked_add(picture)
    }

    /// A pause, a seek or a start: the next picture begins a new run, with nothing counted for
    /// what lies between.
    pub(crate) fn break_run(&self) {
        let mut counts = self.counts();
        counts.last = None;
        counts.went_round = false;
        counts.keeps_up.new_run();
    }

    /// A looping video starts its next pass afresh (FFmpeg started again from its start), its
    /// last picture on the screens until the pass's first comes: the next picture begins a new
    /// run, as after [`Pace::break_run`], but the time the last one stayed up counts as within a
    /// run (each whole picture's time over one is repeated, and it can be the longest gap), so
    /// a stand on the last picture shows in the minute's line. Nothing is dropped between the
    /// two, and pictures of the new pass replaced before one is taken were never taken at a
    /// start.
    pub(crate) fn went_round(&self) {
        let mut counts = self.counts();
        counts.went_round = true;
        counts.keeps_up.new_run();
    }

    /// The player is (or isn't) playing now: the time it has played since it was last seen
    /// playing is added. Called as it is kept going, a few times a second. It gives the stretches to
    /// ask the file about, where it is `askable` and too few pictures seem to have been shown:
    /// [`Pace::answered`] is then to be told what it said.
    pub(crate) fn tick(&self, playing: bool, askable: bool) -> Option<Runs> {
        let since = self.counts().playing_since;
        if since.is_some_and(crate::check::under_way_since) {
            self.checking();
        }
        self.tick_at(playing, askable, Instant::now())
    }

    /// Other videos are being checked as this one plays: whether it keeps up isn't judged by the time
    /// they take.
    fn checking(&self) {
        let mut counts = self.counts();
        counts.keeps_up.checking = true;
        counts.keeps_up.new_run();
    }

    fn tick_at(&self, playing: bool, askable: bool, now: Instant) -> Option<Runs> {
        let mut counts = self.counts();
        let mut ask = None;
        counts.since.get_or_insert(now);
        if let Some(since) = counts.playing_since {
            let (played, fps) = (now.saturating_duration_since(since), counts.minute.fps);
            counts.minute.played += played;
            ask = counts.keeps_up.played(played, fps, askable);
        }
        counts.playing_since = playing.then_some(now);
        if !playing {
            counts.last = None;
            counts.went_round = false;
            counts.keeps_up.new_run();
        }
        ask
    }

    /// The file's answer about the stretches [`Pace::tick`] gave (see [`took_too_few`]); `None` when
    /// it couldn't say.
    pub(crate) fn answered(&self, too_few: Option<bool>) {
        self.counts().keeps_up.answered(too_few);
    }

    /// How a video has steadily fallen behind: too few pictures shown, or all of them far behind
    /// their times; said once, until it falls behind anew.
    pub(crate) fn take_behind(&self) -> Option<Behind> {
        let mut counts = self.counts();
        let (since, last) = (counts.keeps_up.far_since, counts.keeps_up.came_at);
        let far = since.zip(last).is_some_and(|(since, last)| last.saturating_duration_since(since) >= FAR_BEHIND_FOR);
        let said = if counts.keeps_up.behind >= LOOKS {
            Behind::FewPictures { shown: counts.keeps_up.a_second, fps: counts.minute.fps }
        } else if far {
            Behind::ItsTime(counts.keeps_up.late.as_secs_f64())
        } else {
            return None;
        };
        counts.keeps_up.behind = 0;
        counts.keeps_up.far_since = None;
        Some(said)
    }

    /// Whether the screens have steadily kept up with the video, for as long as it takes to say
    /// that they fell behind; said once, until they have for as long again.
    pub(crate) fn take_kept_up(&self) -> bool {
        let mut counts = self.counts();
        let well = counts.keeps_up.well >= LOOKS;
        if well {
            counts.keeps_up.well = 0;
        }
        well
    }

    /// Once a minute of counting has passed, or at once with `now_anyway` (the video is
    /// stopping): what was counted, and counting begins again; `None` before then, or when it
    /// didn't play at all. Every minute taken is added to [`take_pace_totals`]'s.
    pub(crate) fn take(&self, now_anyway: bool) -> Option<PaceMinute> {
        self.take_at(now_anyway, Instant::now())
    }

    fn take_at(&self, now_anyway: bool, now: Instant) -> Option<PaceMinute> {
        let mut counts = self.counts();
        let since = *counts.since.get_or_insert(now);
        if !now_anyway && now.saturating_duration_since(since) < Duration::from_secs(60) {
            return None;
        }
        // The time played up to now belongs to this minute (next to nothing: `tick` came just before).
        if let Some(playing) = counts.playing_since {
            counts.minute.played += now.saturating_duration_since(playing);
            counts.playing_since = Some(now);
        }
        let fps = counts.minute.fps;
        let mut minute = std::mem::replace(&mut counts.minute, PaceMinute { fps, ..PaceMinute::default() });
        counts.since = Some(now);
        drop(counts);
        if minute.played.is_zero() && minute.shown == 0 {
            return None;
        }
        minute.expected = (minute.played.as_secs_f64() * minute.fps).round() as u64;
        let mut totals = TOTALS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        totals.get_or_insert_with(PaceMinute::default).add(&minute);
        Some(minute)
    }
}

#[cfg(test)]
mod tests {
    use super::Behind::{FewPictures, ItsTime};
    use super::*;

    fn pace(fps: f64) -> Pace {
        let pace = Pace::default();
        pace.set_fps(fps);
        pace
    }

    impl Pace {
        /// [`Pace::tick_at`] of a video whose file isn't asked.
        fn tick_now(&self, playing: bool, now: Instant) {
            assert_eq!(self.tick_at(playing, false, now), None);
        }
    }

    #[test]
    fn a_video_that_keeps_up_shows_every_picture_once_and_none_late() {
        let pace = pace(30.0);
        let start = Instant::now();
        pace.tick_now(true, start);
        for n in 0..300u32 {
            let due = start + Duration::from_secs_f64(f64::from(n) / 30.0);
            // Taken 5 ms after it was due, as the screens look every few milliseconds.
            pace.taken_now(f64::from(n) / 30.0, due, due + Duration::from_millis(5));
        }
        let minute = pace.take_at(true, start + Duration::from_secs(10)).expect("it played");
        assert_eq!((minute.expected, minute.shown, minute.dropped, minute.repeated, minute.late), (300, 300, 0, 0, 0));
        assert!((minute.longest_gap.as_secs_f64() - 1.0 / 30.0).abs() < 0.001);
        assert_eq!(
            minute.words("clip.mkv"),
            "clip.mkv at 30 fps, in the 10 s it played: 300 pictures expected, 300 shown, 0 dropped, 0 repeated, \
             0 late, longest gap 33.3 ms"
        );
    }

    #[test]
    fn screens_that_take_every_other_picture_drop_one_and_repeat_one_for_each() {
        let pace = pace(60.0);
        let start = Instant::now();
        pace.tick_now(true, start);
        for n in (0..120u32).step_by(2) {
            let due = start + Duration::from_secs_f64(f64::from(n) / 60.0);
            pace.taken_now(f64::from(n) / 60.0, due, due + Duration::from_millis(2));
        }
        let minute = pace.take_at(true, start + Duration::from_secs(2)).expect("it played");
        assert_eq!((minute.expected, minute.shown, minute.dropped, minute.repeated, minute.late), (120, 60, 59, 59, 0));
    }

    /// Twenty seconds of too few pictures is falling behind, said once; a hiccup of ten isn't, nor is
    /// a 60 fps video on a 30 Hz screen, nor one no screen shows.
    #[test]
    fn a_video_falls_behind_only_when_it_does_steadily() {
        let kept_up = std::cell::Cell::new(false);
        // The pictures a second shown in each second of play.
        // The pictures a second the file says it has, where it says so.
        let every = std::cell::Cell::new(None);
        let look = |fps: f64, seconds: &[u32]| {
            let there = |runs: &Runs, rate: f64| {
                runs.iter().map(|(from, to, _)| ((to - from) * rate).round() as u64).sum::<u64>()
            };
            let (pace, start) = (pace(fps), Instant::now());
            let mut said = Vec::new();
            for (second, shown) in seconds.iter().enumerate() {
                let began = start + Duration::from_secs(second as u64);
                if let Some(runs) = pace.tick_at(true, every.get().is_some(), began) {
                    pace.answered(every.get().map(|rate| took_too_few(&runs, there(&runs, rate))));
                }
                for n in 0..*shown {
                    let at = second as f64 + f64::from(n) / f64::from(*shown);
                    pace.taken_now(at, start + Duration::from_secs_f64(at), start + Duration::from_secs_f64(at));
                }
                said.extend(pace.take_behind());
                kept_up.set(kept_up.get() || pace.take_kept_up());
            }
            said
        };
        assert_eq!(look(30.0, &[30; 60]), []);
        assert!(kept_up.replace(false));
        assert_eq!(look(24.0, &[23; 60]), []);
        assert_eq!(look(60.0, &[30; 60]), [], "a 30 Hz screen");
        kept_up.set(false);
        assert_eq!(look(30.0, &[0; 60]), [], "no screen");
        assert!(!kept_up.get(), "nothing was seen of it");
        let hiccup = [vec![30; 20], vec![5; 10], vec![30; 30]].concat();
        assert_eq!(look(30.0, &hiccup), [], "one hiccup");
        kept_up.set(false);
        assert_eq!(look(30.0, &[12; 25]), [FewPictures { shown: 12.0, fps: 30.0 }]);
        assert!(!kept_up.get());
        // A screen recording that hardly moves gives two pictures a second, and all are shown: that
        // says nothing for or against the computer. Were there thirty, it would be behind.
        every.set(Some(2.0));
        assert_eq!(look(30.0, &[2; 45]), [], "a picture that hardly moves");
        assert!(!kept_up.get());
        every.set(Some(30.0));
        assert_eq!(look(30.0, &[2; 45]).first(), Some(&FewPictures { shown: 2.0, fps: 30.0 }));
        // Most of the few there are is enough; half of them isn't.
        every.set(Some(24.0));
        assert_eq!(look(60.0, &[17; 45]), [], "17 of 24");
        every.set(Some(4.0));
        assert_eq!(look(30.0, &[2; 45]).first(), Some(&FewPictures { shown: 2.0, fps: 30.0 }), "half of what there is");
    }

    /// Plays a video of 60 pictures a second with 30 of them shown each second, `slow` seconds behind for
    /// each second played, and gives what is said, with when. `on` is done before each second.
    fn told(slow: f64, seconds: u32, on: impl Fn(&Pace, u32, Instant)) -> (Vec<(u32, Behind)>, bool) {
        let (pace, start) = (pace(60.0), Instant::now());
        let (mut said, mut kept_up) = (Vec::new(), false);
        for second in 0..seconds {
            let began = start + Duration::from_secs(second.into());
            pace.tick_now(true, began);
            on(&pace, second, began);
            for n in 0..30 {
                let now = f64::from(second) + f64::from(n) / 30.0;
                let at = now * (1.0 - slow);
                pace.taken_now(at, start + Duration::from_secs_f64(at), start + Duration::from_secs_f64(now));
            }
            said.extend(pace.take_behind().map(|behind| (second, behind)));
            kept_up |= pace.take_kept_up();
        }
        (said, kept_up)
    }

    /// A video whose pictures come further and further behind their times is told of, though enough of them
    /// are shown to look smooth: once they were more than three seconds behind for ten. It isn't said to be
    /// kept up with, however slowly it falls back. In step it isn't told of.
    #[test]
    fn pictures_far_behind_their_times_are_told_of() {
        let nothing = |_: &Pace, _: u32, _: Instant| ();
        let (said, kept_up) = told(0.5, 25, nothing);
        assert!(matches!(said[..], [(15 | 16, ItsTime(by))] if (7.5..8.6).contains(&by)), "{said:?}");
        assert!(!kept_up);
        let (said, kept_up) = told(0.07, 60, nothing);
        assert!(matches!(said[..], [(52 | 53, ItsTime(_))]), "{said:?}");
        assert!(!kept_up, "its tile keeps its note");
        assert_eq!(told(0.0, 60, nothing), (vec![], true), "in step");
        assert_eq!(told(0.5, 15, nothing).0, [], "just begun");
    }

    /// What a pause, a seek, a loop's join, another file or another video's check leaves behind isn't held
    /// against the pictures after it, nor is the time in which no screen took any.
    #[test]
    fn pictures_far_behind_are_counted_afresh_after_a_pause_a_seek_or_a_join() {
        type Does = fn(&Pace, Instant);
        let afresh: [(&str, Does); 5] = [
            ("paused", |pace, now| {
                pace.tick_now(false, now);
                pace.tick_now(true, now);
            }),
            ("sought", |pace, _| pace.break_run()),
            ("gone round", |pace, _| pace.went_round()),
            ("another file", |pace, _| pace.takes_over(60.0)),
            ("a check", |pace, _| pace.checking()),
        ];
        for (what, does) in afresh {
            let every_nine = |pace: &Pace, second: u32, now: Instant| {
                if second.is_multiple_of(9) {
                    does(pace, now);
                }
            };
            assert_eq!(told(0.5, 60, every_nine).0, [], "{what}");
        }
        // No picture taken for a minute (held under another, or the computer slept), and then on the
        // screens: behind by what passed meanwhile.
        let (pace, start) = (pace(60.0), Instant::now());
        for now in [18.0, 19.0, 20.0].into_iter().chain((80..120).map(f64::from)) {
            let due = start + Duration::from_secs_f64(now / 2.0);
            pace.taken_now(now / 2.0, due, start + Duration::from_secs_f64(now));
            assert_eq!(pace.take_behind(), None, "at {now} s");
        }
    }

    /// Too few pictures and too far behind is one thing to say, not two.
    #[test]
    fn few_pictures_far_behind_are_told_of_once() {
        let pace = pace(60.0);
        let start = Instant::now();
        let mut said = Vec::new();
        for n in 0..210u32 {
            let now = f64::from(n) / 10.0;
            pace.tick_now(true, start + Duration::from_secs_f64(now));
            pace.taken_now(now / 2.0, start + Duration::from_secs_f64(now / 2.0), start + Duration::from_secs_f64(now));
        }
        said.extend(pace.take_behind());
        said.extend(pace.take_behind());
        assert_eq!(said, [FewPictures { shown: said_of(&said), fps: 60.0 }]);
    }

    fn said_of(said: &[Behind]) -> f64 {
        said.first().map_or(0.0, |said| if let FewPictures { shown, .. } = said { *shown } else { 0.0 })
    }

    /// The file is asked about a look that found too few pictures, and nothing is said before it answers:
    /// one question at a time, and none counts about what is over by then.
    #[test]
    fn a_video_is_not_said_to_fall_behind_before_its_file_has_answered() {
        let (pace, start) = (pace(30.0), Instant::now());
        // Plays the ten seconds from this one, with so many pictures in each, and gives what the file is
        // asked about them.
        let look = |from: u32, shown: u32| {
            for second in from..from + 10 {
                for n in 0..shown {
                    let at = f64::from(second) + f64::from(n) / f64::from(shown);
                    let due = start + Duration::from_secs_f64(at);
                    pace.taken_now(at, due, due);
                }
            }
            pace.tick_at(true, true, start + Duration::from_secs((from + 10).into()))
        };
        assert_eq!(pace.tick_at(true, true, start), None);
        assert!(look(0, 5).is_some());
        assert_eq!(look(10, 5), None, "asked already");
        assert_eq!(look(20, 5), None);
        assert_eq!(pace.take_behind(), None, "not a word before the answer");
        pace.answered(Some(true));
        assert_eq!(pace.take_behind(), None, "one look");
        assert!(look(30, 5).is_some());
        pace.answered(Some(true));
        assert_eq!(pace.take_behind(), Some(FewPictures { shown: 5.0, fps: 30.0 }));
        // It kept up again before the answer came, which then says nothing.
        for from in [40, 60] {
            assert!(look(from, 5).is_some());
            assert_eq!(look(from + 10, 30), None);
            pace.answered(Some(true));
            assert_eq!(pace.take_behind(), None);
        }
        // Another file took over, or the file couldn't say.
        for from in [80, 90] {
            assert!(look(from, 5).is_some());
            pace.takes_over(30.0);
            pace.answered(Some(true));
            assert_eq!(pace.take_behind(), None);
        }
        for from in [100, 110] {
            assert!(look(from, 5).is_some());
            pace.answered(None);
            assert_eq!(pace.take_behind(), None);
        }
    }

    /// What one file did isn't held against the next, which takes over between two looks.
    #[test]
    fn the_file_that_takes_over_is_looked_at_afresh() {
        let (pace, start) = (pace(30.0), Instant::now());
        for second in 0..32u32 {
            let shown = if second < 15 { 5 } else { 30 };
            if second == 15 {
                pace.takes_over(30.0);
            }
            pace.tick_now(true, start + Duration::from_secs(second.into()));
            for n in 0..shown {
                let at = f64::from(second) + f64::from(n) / f64::from(shown);
                let due = start + Duration::from_secs_f64(at);
                pace.taken_now(at, due, due);
            }
            assert_eq!(pace.take_behind(), None, "{second}");
        }
    }

    /// The time other videos are being checked in says nothing of the one that plays.
    #[test]
    fn a_video_is_not_said_to_fall_behind_while_others_are_checked() {
        let (pace, start) = (pace(30.0), Instant::now());
        let play = |seconds: std::ops::Range<u64>, checking: bool| {
            let mut said = Vec::new();
            for second in seconds {
                if checking {
                    pace.checking();
                }
                pace.tick_now(true, start + Duration::from_secs(second));
                for n in 0..12 {
                    let at = second as f64 + f64::from(n) / 12.0;
                    pace.taken_now(at, start + Duration::from_secs_f64(at), start + Duration::from_secs_f64(at));
                }
                said.extend(pace.take_behind());
            }
            said
        };
        assert_eq!(play(0..60, true), []);
        assert_eq!(play(60..95, false).len(), 1, "and it is once they are done");
    }

    #[test]
    fn a_decoder_that_falls_behind_makes_its_pictures_late_and_the_ones_before_repeated() {
        let pace = pace(30.0);
        let start = Instant::now();
        pace.tick_now(true, start);
        // Every picture comes 100 ms or more after it was due, 60 ms apart: each is late, and
        // each before it stays up for a picture's time too long.
        for n in 0..10u32 {
            let due = start + Duration::from_secs_f64(f64::from(n) / 30.0);
            let came = start + Duration::from_millis(100 + 60 * u64::from(n));
            pace.taken_now(f64::from(n) / 30.0, due, came);
        }
        let minute = pace.take_at(true, start + Duration::from_millis(700)).expect("it played");
        assert_eq!((minute.shown, minute.dropped, minute.late), (10, 0, 10));
        assert_eq!(minute.repeated, 9);
    }

    #[test]
    fn a_pause_a_loop_and_a_seek_count_as_nothing_and_paused_time_expects_no_pictures() {
        let pace = pace(25.0);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        pace.tick_now(true, start);
        pace.taken_now(0.0, start, start);
        pace.taken_now(0.04, at(40), at(40));
        // Paused for two seconds: no time played, and the picture after it begins afresh.
        pace.tick_now(false, at(1000));
        pace.tick_now(false, at(2000));
        pace.tick_now(true, at(3000));
        pace.taken_now(0.08, at(3000), at(3000));
        // Round to the start (a step back), and a seek far on: new runs.
        pace.taken_now(0.0, at(3040), at(3040));
        pace.break_run();
        pace.taken_now(9.0, at(3080), at(3080));
        let minute = pace.take_at(true, at(4000)).expect("it played");
        assert_eq!(minute.played, Duration::from_secs(2));
        assert_eq!((minute.expected, minute.shown, minute.dropped, minute.repeated, minute.late), (50, 5, 0, 0, 0));
    }

    /// As a video starts, FFmpeg's first pictures can come faster than the screens take them:
    /// those replaced before the screens took any of their run are never taken at a start; one
    /// replaced after is dropped, counted once. FFmpeg's line says the first; the system's
    /// player's line is as it was.
    #[test]
    fn pictures_replaced_before_the_first_is_taken_are_never_taken_at_a_start_not_dropped() {
        let pace = pace(25.0);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        pace.tick_now(true, start);
        // Four pictures come together and three are replaced before the screens look.
        for _ in 0..4 {
            pace.decoded();
        }
        for _ in 0..3 {
            pace.replaced_untaken();
        }
        pace.taken_now(0.12, at(10), at(10));
        // Then one replaced between two taken: dropped, when the next is taken.
        pace.decoded();
        pace.replaced_untaken();
        pace.decoded();
        pace.taken_now(0.2, at(50), at(50));
        // FFmpeg started again: the run is broken, and one replaced before the next taken is
        // never taken at a start again.
        pace.break_run();
        pace.decoded();
        pace.replaced_untaken();
        pace.decoded();
        pace.taken_now(0.32, at(200), at(200));
        let mut minute = pace.take_at(true, at(240)).expect("it played");
        assert_eq!((minute.shown, minute.dropped, minute.never_taken_at_start), (3, 1, 4));
        assert_eq!(minute.decoded, Some(8));
        assert!(
            minute.words("clip.mkv").contains(" 8 decoded, 3 shown, 1 dropped, 4 never taken at a start, 0 repeated, "),
            "{}",
            minute.words("clip.mkv")
        );
        minute.decoded = None;
        assert!(minute.words("clip.mkv").contains(" 3 shown, 1 dropped, 0 repeated, "), "{}", minute.words("clip.mkv"));
    }

    /// A looping video whose next pass FFmpeg starts afresh stands on its last picture
    /// meanwhile: that while is counted as repeated pictures and as the longest gap, as a stand
    /// within one run is, though the next picture's time steps back to the start, and nothing
    /// is dropped. The last picture of the pass before may still be taken after the pass was
    /// started again. A picture of the new pass replaced before one is taken was never taken at
    /// a start. A seek after it begins afresh, as before.
    #[test]
    fn a_stand_on_the_last_picture_while_a_loop_starts_again_is_repeated_pictures() {
        let pace = pace(25.0);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        pace.tick_now(true, start);
        pace.taken_now(3.92, start, start);
        // Started again from the start, the last picture of the pass before taken after that;
        // the next pass's first comes 360 ms after it.
        pace.went_round();
        pace.taken_now(3.96, at(40), at(40));
        pace.replaced_untaken();
        pace.taken_now(0.04, at(400), at(400));
        pace.taken_now(0.08, at(440), at(440));
        let minute = pace.take_at(true, at(500)).expect("it played");
        assert_eq!((minute.shown, minute.dropped, minute.repeated, minute.never_taken_at_start), (4, 0, 8, 1));
        assert_eq!(minute.longest_gap, Duration::from_millis(360));
        // A seek after going round, before the next picture: nothing is counted for the gap.
        pace.went_round();
        pace.break_run();
        pace.taken_now(2.0, at(2000), at(2000));
        let minute = pace.take_at(true, at(2100)).expect("it played");
        assert_eq!((minute.shown, minute.repeated, minute.longest_gap), (1, 0, Duration::ZERO));
    }

    #[test]
    fn the_next_picture_is_due_one_pictures_time_after_the_last_taken() {
        let pace = pace(25.0);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(pace.next_due(), None, "nothing taken yet");
        // By when it was due, not by when it was taken.
        pace.taken_now(0.0, at(0), at(7));
        assert_eq!(pace.next_due(), Some(at(40)));
        pace.went_round();
        assert_eq!(pace.next_due(), None, "the next pass begins when it begins");
        pace.taken_now(0.0, at(60), at(61));
        assert_eq!(pace.next_due(), Some(at(100)), "a loop of one picture");
        // The last picture of a pass, taken after the next pass was started, says nothing of when
        // that one begins.
        pace.went_round();
        pace.taken_now(0.04, at(100), at(101));
        assert_eq!(pace.next_due(), None, "the last of the pass before");
        pace.taken_now(0.0, at(180), at(181));
        assert_eq!(pace.next_due(), Some(at(220)), "gone round");
        pace.break_run();
        assert_eq!(pace.next_due(), None, "after a seek or a pause");
    }

    /// Pictures 40 ms apart, and a thread held up from 45 to 170 ms: the two that were due and
    /// gone by then were not looked for. One it looked for and wasn't given is told apart.
    #[test]
    fn a_picture_gone_by_was_looked_for_or_not() {
        let pace = pace(25.0);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for ms in [2, 42, 45] {
            pace.looked_at(at(ms));
        }
        pace.taken_now(0.0, at(0), at(2));
        pace.taken_now(0.04, at(40), at(42));
        pace.looked_at(at(170));
        pace.taken_now(0.16, at(160), at(170));
        assert_eq!(pace.so_far(), Taken { shown: 3, skipped: 2, not_looked_for: 2 });
        pace.looked_at(at(210));
        pace.looked_at(at(245));
        pace.taken_now(0.24, at(240), at(245));
        assert_eq!(pace.so_far(), Taken { shown: 4, skipped: 3, not_looked_for: 2 });
        assert_eq!(pace.take_at(true, at(300)).map(|minute| minute.dropped), Some(3), "as the minute says");
        // The minutes begin again, these counts go on.
        assert_eq!(pace.so_far().shown, 4);
    }

    #[test]
    fn a_minute_comes_once_a_minute_and_counting_begins_again() {
        let pace = pace(30.0);
        let start = Instant::now();
        pace.tick_now(true, start);
        assert!(pace.take_at(false, start + Duration::from_secs(30)).is_none());
        let first = pace.take_at(false, start + Duration::from_secs(61)).expect("a minute");
        assert_eq!(first.expected, 1830);
        let second = pace.take_at(true, start + Duration::from_secs(62)).expect("it plays on");
        assert_eq!((second.played, second.expected), (Duration::from_secs(1), 30));
        // Stopped: nothing more played, so no minute.
        pace.tick_now(false, start + Duration::from_secs(62));
        assert!(pace.take_at(true, start + Duration::from_secs(200)).is_none());
    }

    #[test]
    fn rates_are_said_as_people_say_them() {
        assert_eq!(fps_words(30.0), "30");
        assert_eq!(fps_words(30000.0 / 1001.0), "29.97");
        assert_eq!(fps_words(24000.0 / 1001.0), "23.976");
        assert_eq!(fps_words(25.0), "25");
    }
}
