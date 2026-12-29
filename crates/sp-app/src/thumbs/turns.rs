//! Whose turn it is with the window's painter, where the graphics are at one of its pictures at a time
//! (`Thumbs::room_for`). Every picture the window's thread paints asks here, and nothing else decides:
//! the kinds take turns, and the tiles among themselves, so whoever waits has each other one before it
//! at most once. When the graphics fail they all rest together: a try can hold the window's thread for half a
//! second, and one for each picture would have it stand still.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sp_model::Uuid;
use sp_render::PaintError;

use super::small::{AGAIN_FIRST, AGAIN_MOST};

/// Who wants a picture painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The window's own preview.
    Preview,
    /// The slide being edited.
    Canvas,
    /// A thumbnail, by its key.
    Tile(Uuid),
    /// A slide's picture for a page.
    Page,
    /// The face of a Stream Deck's key.
    Deck,
}

impl Who {
    /// The same for every tile: they have one turn together.
    fn kind(self) -> Who {
        if let Who::Tile(_) = self { Who::Tile(Uuid::nil()) } else { self }
    }

    /// Whether it asks only while the window is drawn, and so has gone when it didn't.
    fn asks_as_the_window_is_drawn(self) -> bool {
        matches!(self, Who::Tile(_) | Who::Canvas)
    }
}

/// One whose turn has come and who doesn't take it is passed over after this long: what it wanted may be
/// wanted no more, or the window isn't drawn. (Drawing the window can take long where all this matters.)
const PASSED_OVER_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
struct Waiting {
    who: Who,
    since: Instant,
    /// The window's frame it last asked in.
    asked: u64,
}

/// Those who wait, the next first.
#[derive(Default)]
pub struct Turns {
    /// One of each kind.
    kinds: VecDeque<Waiting>,
    /// The tiles waiting, while their kind does.
    tiles: VecDeque<Waiting>,
    /// When the first was told that its turn has come.
    called: Option<Instant>,
    rest: Option<Rest>,
}

/// The graphics failed at the last picture, whoever's it was: none is tried until then. Twice as long each
/// time, and half as long for each that comes: the simple ones may come while the others go on failing.
#[derive(Clone, Copy)]
struct Rest {
    until: Instant,
    pause: Duration,
}

impl Turns {
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// A picture was tried. (One with too much on it says nothing of the graphics, and is refused at once.)
    pub fn tried(&mut self, went: &Result<(), PaintError>, now: Instant) {
        match went {
            Ok(()) => {
                let less = self.rest.map(|rest| Rest { until: now, pause: rest.pause / 2 });
                self.rest = less.filter(|rest| rest.pause >= AGAIN_FIRST);
            }
            Err(PaintError::TooHeavy) => {}
            Err(PaintError::NotNow(_) | PaintError::Failed(_)) => {
                let pause = self.rest.map_or(AGAIN_FIRST, |rest| (rest.pause * 2).min(AGAIN_MOST));
                self.rest = Some(Rest { until: now + pause, pause });
            }
        }
    }

    /// Until when no picture is tried, if so.
    pub fn rests_until(&self, now: Instant) -> Option<Instant> {
        self.rest.map(|rest| rest.until).filter(|until| *until > now)
    }

    /// How long the one who waits longest has.
    pub fn longest(&self, now: Instant) -> Duration {
        self.kinds.iter().map(|one| now.saturating_duration_since(one.since)).max().unwrap_or_default()
    }

    /// Whether `who` is in the line.
    pub fn waits(&self, who: Who) -> bool {
        let line = if let Who::Tile(_) = who { &self.tiles } else { &self.kinds };
        line.iter().any(|one| one.who == who)
    }

    /// Whether nobody else goes before `who`.
    pub fn is_next(&self, who: Who) -> bool {
        self.kinds.front().is_none_or(|first| first.who == who.kind())
            && (who.kind() != Who::Tile(Uuid::nil()) || self.tiles.front().is_none_or(|first| first.who == who))
    }

    /// `who` wants a picture and doesn't get it now: it waits, at the place it has or the last.
    pub fn wait(&mut self, who: Who, frame: u64, now: Instant) {
        if let Who::Tile(_) = who {
            join(&mut self.tiles, who, frame, now);
        }
        join(&mut self.kinds, who.kind(), frame, now);
    }

    /// `who` still wants the picture it waits for, if it does.
    pub fn still_waits(&mut self, who: Who, frame: u64) {
        let theirs = |one: &&mut Waiting| one.who == who || one.who == who.kind();
        self.tiles.iter_mut().chain(&mut self.kinds).filter(theirs).for_each(|one| one.asked = frame);
    }

    /// `who` has its turn: says since when it waited. The other tiles go on waiting, behind every other kind.
    pub fn took(&mut self, who: Who) -> Option<Instant> {
        let kind = remove(&mut self.kinds, who.kind());
        let since = if let Who::Tile(_) = who { remove(&mut self.tiles, who) } else { kind };
        if let (Some(mut kind), Some(next)) = (kind, self.tiles.front())
            && kind.who == Who::Tile(Uuid::nil())
        {
            (kind.since, kind.asked) = (next.since, next.asked.max(kind.asked));
            self.kinds.push_back(kind);
        }
        self.called = None;
        since.map(|one| one.since)
    }

    /// `who` wants nothing more.
    pub fn leave(&mut self, who: Who) {
        if self.kinds.iter().any(|one| one.who == who.kind()) {
            self.took(who);
        }
    }

    /// As a frame of the window begins, those who didn't ask in the one before leave: what they wanted is
    /// not shown any more.
    pub fn frame_begins(&mut self, frame: u64) {
        let gone = |one: &Waiting| one.who.asks_as_the_window_is_drawn() && one.asked + 1 < frame;
        let first = self.kinds.front().map(|one| one.who);
        self.tiles.retain(|one| !gone(one));
        let tiles = !self.tiles.is_empty();
        self.kinds.retain(|one| if let Who::Tile(_) = one.who { tiles } else { !gone(one) });
        if self.kinds.front().map(|one| one.who) != first {
            self.called = None;
        }
    }

    /// There is room: tells once whose turn has come, and passes over one who doesn't take it. That one is told
    /// first, to ask again if it still wants its picture: it is in the line no more.
    pub fn call(&mut self, now: Instant) -> [Option<Who>; 2] {
        let mut passed = None;
        if self.called.is_some_and(|at| now.saturating_duration_since(at) >= PASSED_OVER_AFTER)
            && let Some(first) = self.kinds.front().map(|one| one.who)
        {
            if first == Who::Tile(Uuid::nil()) {
                self.tiles.clear();
            }
            self.took(first);
            passed = Some(first);
        }
        let first = self.kinds.front().map(|one| one.who);
        let next = first.filter(|_| self.called.replace(self.called.unwrap_or(now)).is_none());
        [passed, next]
    }
}

fn join(line: &mut VecDeque<Waiting>, who: Who, frame: u64, now: Instant) {
    match line.iter_mut().find(|one| one.who == who) {
        Some(one) => one.asked = frame,
        None => line.push_back(Waiting { who, since: now, asked: frame }),
    }
}

fn remove(line: &mut VecDeque<Waiting>, who: Who) -> Option<Waiting> {
    line.iter().position(|one| one.who == who).and_then(|at| line.remove(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(n: u128) -> Who {
        Who::Tile(Uuid::from_u128(n))
    }

    /// Everyone asks at every round, the preview always first, as a clock has it do, and a live input's
    /// tile (1) before the slides': each kind has every fifth picture, and each tile every third of theirs.
    #[test]
    fn whoever_asks_first_the_kinds_take_turns_and_the_tiles_among_themselves() {
        let everyone = [Who::Preview, tile(1), tile(2), tile(3), Who::Canvas, Who::Page, Who::Deck];
        let (mut turns, now) = (Turns::default(), Instant::now());
        everyone.iter().for_each(|who| turns.wait(*who, 0, now));
        let mut painted = Vec::new();
        for frame in 1..=30 {
            turns.frame_begins(frame);
            let next = everyone.iter().copied().find(|who| turns.is_next(*who)).expect("somebody's turn");
            turns.took(next);
            painted.push(next);
            everyone.iter().for_each(|who| turns.wait(*who, frame, now));
        }
        for who in everyone {
            let every = if let Who::Tile(_) = who { 15 } else { 5 };
            let had: Vec<usize> = (0..30).filter(|at| painted[*at] == who).collect();
            assert_eq!(had.len(), 30 / every, "{who:?}: {painted:?}");
            assert!(had[0] < every && had.windows(2).all(|two| two[1] - two[0] == every), "{who:?}: {painted:?}");
        }
    }

    /// Nobody holds the others up: a tile not shown any more leaves, as one kind that doesn't take its turn
    /// is passed over after a while. A window that isn't drawn loses nobody's place but theirs.
    #[test]
    fn one_who_wants_nothing_more_is_passed_over() {
        let (mut turns, now) = (Turns::default(), Instant::now());
        for who in [tile(1), Who::Page, Who::Preview, tile(2)] {
            turns.wait(who, 1, now);
        }
        turns.frame_begins(2);
        assert!(turns.is_next(tile(1)) && !turns.is_next(tile(2)) && !turns.is_next(Who::Page));
        turns.wait(tile(2), 2, now);
        turns.frame_begins(3);
        assert!(turns.is_next(tile(2)), "the one not shown any more has left");
        assert_eq!((turns.call(now), turns.call(now)), ([None, Some(Who::Tile(Uuid::nil()))], [None; 2]), "told once");
        let later = now + PASSED_OVER_AFTER;
        assert_eq!(turns.call(later), [Some(Who::Tile(Uuid::nil())), Some(Who::Page)], "passed over, and told so");
        turns.leave(Who::Page);
        assert_eq!(turns.call(later), [None, Some(Who::Preview)]);
        turns.took(Who::Preview);
        assert!(turns.is_empty() && turns.call(later) == [None; 2]);
        assert!(turns.is_next(tile(9)), "with nobody waiting it is anyone's");
    }

    /// Graphics that fail are left alone for longer and longer, and go on at once when a picture comes; but one
    /// that comes now and then among those that fail doesn't have these tried as often as at first. One with too much on it isn't their failure.
    #[test]
    fn failing_graphics_rest() {
        let (mut turns, now) = (Turns::default(), Instant::now());
        let failed = [PaintError::NotNow("slow".to_owned()), PaintError::Failed("odd".to_owned())].map(Err);
        let mut pauses = Vec::new();
        for went in failed.iter().cycle().take(6) {
            turns.tried(went, now);
            turns.tried(&Err(PaintError::TooHeavy), now);
            pauses.push(turns.rests_until(now).map(|until| (until - now).as_millis()));
        }
        assert_eq!(pauses, [250, 500, 1000, 2000, 4000, 5000].map(Some));
        assert!(turns.rests_until(now + AGAIN_MOST).is_none());
        let pause_after = |turns: &mut Turns, came: usize| {
            for _ in 0..came {
                turns.tried(&Ok(()), now);
                turns.tried(&Err(PaintError::TooHeavy), now);
                assert!(turns.rests_until(now).is_none());
            }
            turns.tried(&failed[0], now);
            turns.rests_until(now).map(|until| (until - now).as_millis())
        };
        assert_eq!([1, 1, 5].map(|came| pause_after(&mut turns, came)), [5000, 5000, 250].map(Some));
    }
}
