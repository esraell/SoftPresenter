//! Whose turn it is with the window's painter, where the graphics are at one of its pictures at a time
//! (`Thumbs::room_for`). Every picture the window's thread paints asks here, and nothing else decides:
//! the kinds take turns, and the tiles among themselves, so whoever waits has each other one before it
//! at most once. One that failed goes behind those not tried yet, and is tried after a pause of its own
//! (`Small`). Only when the graphics themselves fail, at one picture after another, do they all rest together:
//! a try can hold the window's thread for half a second, and one for each picture would have it stand still.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use sp_model::Uuid;
use sp_render::PaintError;

use super::small::{AGAIN_FIRST, AGAIN_MOST, Try};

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
    /// Which try its picture is at (for the tiles' turn, that of the first of them).
    at: Try,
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
    /// Who was told that its turn has come, and when.
    called: Option<(Who, Instant)>,
    failing: Option<Failing>,
}

/// The last picture tried failed, and none has come since. That may be the picture's own fault, so nobody else
/// waits for it; but once another fails right after it the graphics are at fault, and none is tried for a
/// while: twice as long each time one fails after another.
#[derive(Clone, Copy)]
struct Failing {
    picture: Uuid,
    at: Instant,
    /// The common pause, nothing after a first failure, and when it is over.
    pause: Duration,
    until: Instant,
}

/// A failure this long after the last says nothing of how the graphics did then: the common pause is the
/// shortest again. (Longer than the longest pause and the try after it.)
const LONG_AGO: Duration = Duration::from_secs(20);

impl Turns {
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// `picture` was tried: the same slide's is the same picture, wherever it is shown. (One with too much on
    /// it says nothing of the graphics, and is refused at once.)
    pub fn tried(&mut self, picture: Uuid, went: &Result<(), PaintError>, now: Instant) {
        match went {
            Ok(()) => self.failing = None,
            Err(PaintError::TooHeavy) => {}
            Err(PaintError::NotNow(_) | PaintError::Failed(_)) => {
                let first = Failing { picture, at: now, pause: Duration::ZERO, until: now };
                let Some(last) = self.failing.replace(first) else { return };
                let long_ago = now.saturating_duration_since(last.at) >= LONG_AGO;
                let before = if long_ago { first } else { last };
                let (pause, until) = if last.picture == picture {
                    (before.pause, before.until)
                } else {
                    let pause = (before.pause * 2).clamp(AGAIN_FIRST, AGAIN_MOST);
                    (pause, now + pause)
                };
                self.failing = Some(Failing { pause, until, ..first });
            }
        }
    }

    /// Until when no picture is tried, if so.
    pub fn rests_until(&self, now: Instant) -> Option<Instant> {
        self.failing.map(|failing| failing.until).filter(|until| *until > now)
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

    /// `who` wants a picture and doesn't get it now: it waits, at the place it has or the last, but one not
    /// tried yet before those that failed.
    pub fn wait(&mut self, who: Who, at: Try, frame: u64, now: Instant) {
        let mut one = Waiting { who, at, since: now, asked: frame };
        if let Who::Tile(_) = who {
            join(&mut self.tiles, one);
            one.at = self.tiles.front().map_or(at, |first| first.at);
        }
        join(&mut self.kinds, Waiting { who: who.kind(), ..one });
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
            (kind.at, kind.since, kind.asked) = (next.at, next.since, next.asked.max(kind.asked));
            join(&mut self.kinds, kind);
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
        self.tiles.retain(|one| !gone(one));
        let tiles = !self.tiles.is_empty();
        self.kinds.retain(|one| if let Who::Tile(_) = one.who { tiles } else { !gone(one) });
    }

    /// There is room: tells once whose turn has come, and passes over one who doesn't take it. That one is told
    /// first, to ask again if it still wants its picture: it is in the line no more.
    pub fn call(&mut self, now: Instant) -> [Option<Who>; 2] {
        let mut passed = None;
        // (Another may have come before the one that was told.)
        self.called = self.called.filter(|(who, _)| self.kinds.front().is_some_and(|first| first.who == *who));
        if let Some((first, _)) = self.called.filter(|(_, at)| now.saturating_duration_since(*at) >= PASSED_OVER_AFTER)
        {
            if first == Who::Tile(Uuid::nil()) {
                self.tiles.clear();
            }
            self.took(first);
            passed = Some(first);
        }
        let next = self.kinds.front().map(|one| one.who).filter(|_| self.called.is_none());
        self.called = self.called.or(next.map(|who| (who, now)));
        [passed, next]
    }
}

fn join(line: &mut VecDeque<Waiting>, mut one: Waiting) {
    if let Some(there) = line.iter_mut().find(|there| there.who == one.who) {
        there.asked = one.asked;
        if there.at == one.at {
            return;
        }
        // (It wants another picture by now.)
        one.since = there.since;
        remove(line, one.who);
    }
    let before = line.iter().position(|there| one.at == Try::First && there.at == Try::Failed);
    line.insert(before.unwrap_or(line.len()), one);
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
        everyone.iter().for_each(|who| turns.wait(*who, Try::Again, 0, now));
        let mut painted = Vec::new();
        for frame in 1..=30 {
            turns.frame_begins(frame);
            let next = everyone.iter().copied().find(|who| turns.is_next(*who)).expect("somebody's turn");
            turns.took(next);
            painted.push(next);
            everyone.iter().for_each(|who| turns.wait(*who, Try::Again, frame, now));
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
            turns.wait(who, Try::Again, 1, now);
        }
        turns.frame_begins(2);
        assert!(turns.is_next(tile(1)) && !turns.is_next(tile(2)) && !turns.is_next(Who::Page));
        turns.wait(tile(2), Try::Again, 2, now);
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

    /// One picture that always fails has nobody wait but for its own tries. Only when another fails right after
    /// it do the graphics rest, longer each time another does, until a picture comes; and as at first when the
    /// last failure is long ago. One with too much on it says nothing of them.
    #[test]
    fn failing_graphics_rest_and_a_failing_picture_does_not_have_them() {
        let start = Instant::now();
        let (mut turns, mut now) = (Turns::default(), start);
        let failed = [PaintError::NotNow("slow".to_owned()), PaintError::Failed("odd".to_owned())].map(Err);
        // What is tried next, as the rest before is over: how long the graphics rest after it.
        let mut after = |picture: u128, went: &Result<(), PaintError>, later: u64| {
            now = turns.rests_until(now).unwrap_or(now) + Duration::from_secs(later);
            turns.tried(Uuid::from_u128(picture), went, now);
            turns.tried(Uuid::from_u128(99), &Err(PaintError::TooHeavy), now);
            turns.rests_until(now).map_or(0, |until| (until - now).as_millis())
        };
        for round in 0..8 {
            assert_eq!(after(1, &failed[round % 2], 0), 0, "alone it fails for itself");
        }
        assert_eq!(after(2, &Ok(()), 0), 0);
        assert_eq!([1, 3, 1].map(|picture| after(picture, &failed[0], 0)), [0, 250, 500], "one after another");
        assert_eq!([1, 1].map(|picture| after(picture, &failed[0], 0)), [0, 0], "the same again changes nothing");
        assert_eq!([2, 3, 4, 5, 6].map(|picture| after(picture, &failed[1], 0)), [1000, 2000, 4000, 5000, 5000]);
        assert_eq!(after(7, &Ok(()), 0), 0, "one that comes ends it");
        for _ in 0..8 {
            assert_eq!([after(1, &failed[0], 0), after(2, &Ok(()), 0)], [0, 0], "one bad among good ones");
        }
        assert_eq!([1, 2, 3, 4].map(|picture| after(picture, &failed[0], 0)), [0, 250, 500, 1000]);
        assert_eq!(after(5, &failed[0], 60), 250, "a minute after the last");
        assert_eq!([5, 6].map(|picture| after(picture, &failed[0], 60)), [0, 250]);
        assert_eq!(after(7, &failed[0], 5), 500, "soon after it");
    }

    /// One that failed is behind those not tried yet, whoever came first, of its kind and of the others; not
    /// behind those that come again and again (the preview, a live input), who would keep it waiting for good.
    #[test]
    fn one_that_failed_goes_behind_those_not_tried_yet() {
        let now = Instant::now();
        let mut turns = Turns::default();
        let next = |turns: &mut Turns| {
            let everyone = [Who::Preview, tile(1), tile(2), tile(3), tile(4), Who::Page, Who::Deck];
            let next = everyone.into_iter().find(|who| turns.waits(*who) && turns.is_next(*who))?;
            turns.took(next).map(|_| next)
        };
        turns.wait(Who::Page, Try::Failed, 0, now);
        turns.wait(tile(1), Try::Failed, 0, now);
        assert_eq!(turns.call(now), [None, Some(Who::Page)]);
        turns.wait(Who::Preview, Try::Again, 0, now);
        turns.wait(tile(2), Try::First, 0, now);
        turns.wait(tile(3), Try::First, 0, now);
        turns.wait(tile(4), Try::Again, 0, now);
        assert_eq!(turns.call(now + PASSED_OVER_AFTER), [None, Some(tile(0))], "told anew: another is first now");
        let order: Vec<Who> = std::iter::from_fn(|| next(&mut turns)).collect();
        assert_eq!(order, [tile(2), tile(3), Who::Page, Who::Preview, tile(1), tile(4)]);
        // A page that wants another picture than the one that failed.
        turns.wait(Who::Page, Try::Failed, 0, now);
        turns.wait(Who::Deck, Try::Failed, 0, now);
        turns.wait(Who::Deck, Try::First, 0, now);
        assert_eq!([next(&mut turns), next(&mut turns)], [Some(Who::Deck), Some(Who::Page)]);
    }
}
