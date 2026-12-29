//! What a screen owes: the picture it was asked to show and doesn't, why, and when it is tried
//! again.
//!
//! Each window, each screen on a display's planes, each of the operator's two previews, and the
//! pictures for NDI and DeckLink together have a [`Debt`] of their own. Only its own success
//! clears it. Shared by all of them, one screen's good drawing wiped out another's next try (a
//! display that refused the last step of a fade kept the old picture, after a Clear too), and
//! one that refused for good used up the others' tries.
//!
//! While a fade runs, its steps draw the screens, and a debt waits: it is paid as soon as the
//! fade has ended. A debt belongs to one graphics device: a new one starts with none, and has
//! everything drawn.

use std::time::{Duration, Instant};

use super::Undrawn;
use crate::reports::drawing::NotShown;

/// A screen that doesn't show what it should is drawn again this long after, up to this many
/// times one after another. Each try may itself wait four tenths of a second for the GPU (more
/// on a slow one, which is seen to finish what it was given: see `Painter::paint`), so that is
/// up to about three seconds in all on a Mac, with the picture before on the screen meanwhile.
pub(super) const DRAW_AGAIN_AFTER: Duration = Duration::from_millis(150);
pub(super) const DRAW_AGAIN_TRIES: u8 = 5;

/// After those tries the screen is given up on for now and the operator is told, and it is drawn
/// again this often for as long as the picture is still wanted: a GPU that was stuck may answer
/// again, and a display take a picture. Each such try holds the thread for one wait of four
/// tenths of a second at most. They are not the only drawings, though: with a stage screen
/// showing the time, the stage screens are drawn at the start of every second, so behind a GPU
/// that stays stuck the thread waits four tenths of every second.
pub(super) const GIVEN_UP_AGAIN_AFTER: Duration = Duration::from_secs(5);

/// How many times a picture the renderer failed with is tried again, [`GIVEN_UP_AGAIN_AFTER`]
/// apart: a minute. The operator is told at the first failure.
pub(super) const FAILED_AGAIN_TRIES: u8 = 12;

/// How soon the thread looks again whether the GPU has room for the preview's owed picture. The
/// look only asks how far the GPU has got.
pub(super) const BEHIND_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// The same for a picture that was only a playing video's next one: by then the video's own next
/// pictures have normally taken its place, and only its last is ever owed so long.
pub(super) const BEHIND_A_VIDEO_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// Why a screen doesn't show what it should.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The GPU was too slow with its picture, or with one just before it, and it wasn't asked for.
    Slow,
    /// Its display was still taking the picture before, and nothing else was wrong.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Busy,
    /// Its display would not take the picture.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Refused,
    /// Its window was given no picture to draw into: its surface isn't set up, or the system
    /// gave up. The picture itself is painted.
    NoPicture,
    /// Its window's next picture is late. The picture itself is painted, and is shown when that
    /// comes, which the window's own thread says (`output/next_picture.rs`).
    Late,
    /// There is too much to draw.
    TooMuch,
    /// The renderer could not draw it, for a reason the log has.
    Failed,
    /// Its window was uncovered while a fade was under way: the picture it was given while it was
    /// covered may not have reached it.
    Uncovered,
    /// It was the first picture of a new window, which may not be seen ([`First`]).
    First,
    /// A picture or a font it shows has been read since it was drawn.
    Changed,
    /// It was cleared by a plain pass while the graphics were in trouble. Should they have dropped
    /// that work too nobody would hear of it, so it is cleared again a little later. Nothing is
    /// owed as far as is known.
    Cleared,
    /// The operator's preview: the GPU has not finished the preview's pictures before this one,
    /// and nobody waits for a preview. Nothing was tried, so it counts no try.
    Behind,
}

impl Why {
    /// Why a picture could not be painted.
    pub(super) fn of(error: &sp_render::PaintError) -> Why {
        match error {
            sp_render::PaintError::TooHeavy => Why::TooMuch,
            sp_render::PaintError::Failed(_) => Why::Failed,
            sp_render::PaintError::NotNow(_) => Why::Slow,
        }
    }

    /// Why a window that wasn't given its picture owes it. `None` for one that is covered: its
    /// `Uncovered` has it drawn again.
    pub(super) fn not_shown(why: NotShown) -> Option<Why> {
        match why {
            NotShown::Covered => None,
            NotShown::Late => Some(Why::Late),
            NotShown::TimedOut | NotShown::SetUp => Some(Why::NoPicture),
        }
    }

    /// Whether the picture must be painted again: for the others the screen's texture has it.
    fn unpainted(self) -> bool {
        !matches!(self, Why::NoPicture | Why::Late | Why::Uncovered | Why::First | Why::Cleared)
    }

    /// What the operator is told once it is not coming for now.
    fn undrawn(self) -> Undrawn {
        match self {
            Why::TooMuch => Undrawn::TooMuch,
            Why::Failed => Undrawn::Failed,
            _ => Undrawn::NotInTime,
        }
    }
}

/// Whether a picture is a step of a fade, or a whole one that is to stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pace {
    /// The next step is its next try, so it counts none.
    Step,
    Whole,
}

/// How far a window is with its first picture, which is not taken as seen.
///
/// Seen on a Windows PC (Intel UHD 770, Vulkan): a new window's first picture was taken without a
/// complaint, at the window's size, and in more than half of the tries never came up. The display
/// stayed white until the screen was drawn again: a screen switched off and on with a slide up
/// showed no slide before the next one. In every try the window's second picture came up, however
/// soon after. So did the only one given after a change of the window's size, and the first
/// through DirectX 12. Nothing tells a first picture that came up from one that didn't, so a new window
/// owes its picture once more ([`Why::First`]), on every system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum First {
    /// It has been given none.
    #[default]
    Awaited,
    /// It has just been given its first.
    Given,
    /// Its first has been counted as owed: every later one is taken as seen.
    Past,
}

impl First {
    /// The window was given a picture.
    pub(super) fn given(&mut self) {
        if *self == First::Awaited {
            *self = First::Given;
        }
    }

    /// Whether the picture just given was its first: said once.
    pub(super) fn take_given(&mut self) -> bool {
        let given = *self == First::Given;
        if given {
            *self = First::Past;
        }
        given
    }
}

/// What one screen owes (see the module's notes). The default owes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Debt {
    why: Option<Why>,
    /// How many times one after another its picture has been tried in vain.
    tries: u8,
    /// How many times one after another the renderer failed with it.
    failures: u8,
    /// How many times more it is to be cleared, once this clear is shown ([`Why::Cleared`]).
    clears: u8,
    /// When it is drawn again. `None` while nothing is owed, for a picture no try will help, for
    /// a late one, and while it is being drawn.
    again_at: Option<Instant>,
    /// What the operator is told. It holds until the screen shows a picture.
    told: Option<Undrawn>,
}

impl Debt {
    /// How drawing its picture went.
    pub(super) fn hear(&mut self, drawn: Result<(), Why>, pace: Pace, now: Instant) {
        match (drawn, pace) {
            (Ok(()), Pace::Whole) => self.shown(now),
            // A step is drawn from what the fade keeps, which may be older than the change.
            (Ok(()), Pace::Step) if self.changed() => {}
            (Ok(()), Pace::Step) => *self = Debt::default(),
            (Err(Why::Late), _) => self.wait_for_its_window(pace),
            (Err(Why::Behind), _) => self.leave_behind(BEHIND_AGAIN_AFTER, now),
            // Tried again by the next step; should there be none, once the fade has ended.
            (Err(why), Pace::Step) => self.owe(why, now),
            (Err(why), Pace::Whole) => self.not_shown(why, now),
        }
    }

    /// Its picture is about to be drawn: whether that is only a clear (`clears`), which nobody
    /// hears of should it be dropped, and whether another picture of the drawing was in trouble.
    pub(super) fn drawing(&mut self, clears: bool, trouble: bool) {
        if !clears {
            self.clears = 0;
            if self.why == Some(Why::Cleared) {
                *self = Debt::default();
            }
        } else if self.why != Some(Why::Cleared)
            && (trouble || matches!(self.why, Some(Why::Slow | Why::Failed | Why::TooMuch)))
        {
            self.clears = 2;
        }
    }

    /// It shows its picture: nothing is owed, but a clear made in trouble is made again after a
    /// quick try's time and after [`GIVEN_UP_AGAIN_AFTER`], then no more.
    fn shown(&mut self, now: Instant) {
        // (Drawn before the next was due: that one stays.)
        if self.why == Some(Why::Cleared) && self.again_at.is_some_and(|at| at > now) {
            return;
        }
        let clears = self.clears;
        *self = Debt::default();
        if clears > 0 {
            self.why = Some(Why::Cleared);
            self.clears = clears - 1;
            self.again_at = Some(now + if clears > 1 { DRAW_AGAIN_AFTER } else { GIVEN_UP_AGAIN_AFTER });
        }
    }

    /// It is painted, and its window's next picture is still to come: no time is set, as the
    /// window's thread says when it has. The tries stay counted, and what the operator was told
    /// holds: a window that is late each time and then given nothing would otherwise be tried
    /// anew for ever, and nobody told.
    fn wait_for_its_window(&mut self, pace: Pace) {
        // (A step is drawn from what the fade keeps, which may be older than the change.)
        if pace == Pace::Step && self.changed() {
            return;
        }
        self.why = Some(Why::Late);
        self.again_at = None;
    }

    /// The GPU has no room for its picture yet ([`Why::Behind`]): looked at again `after` that long,
    /// or sooner if that was due for one left out before it.
    pub(super) fn leave_behind(&mut self, after: Duration, now: Instant) {
        let due = self.again_at.filter(|at| self.behind() && *at > now);
        self.why = Some(Why::Behind);
        self.again_at = Some(due.map_or(now + after, |due| due.min(now + after)));
    }

    /// Its picture could not be shown. A few quick tries, then the operator is told, and it is
    /// tried now and then.
    fn not_shown(&mut self, why: Why, now: Instant) {
        self.why = Some(why);
        match why {
            Why::TooMuch => {
                (self.again_at, self.told) = (None, Some(why.undrawn()));
                return;
            }
            Why::Failed => return self.failed(now),
            _ => {}
        }
        // Drawn before its next try was due (it shows a video itself, say, and is drawn with each
        // of its pictures): that counts no try, and the time stays. Its quick tries would be gone
        // in five pictures of the video. (A new picture's first failure counts: `new_picture`.)
        if self.tries > 0 && self.again_at.is_some_and(|at| at > now) {
            return;
        }
        let given_up = self.tries >= DRAW_AGAIN_TRIES;
        self.tries = self.tries.saturating_add(1).min(DRAW_AGAIN_TRIES);
        self.again_at = Some(now + if given_up { GIVEN_UP_AGAIN_AFTER } else { DRAW_AGAIN_AFTER });
        if given_up {
            // (What was said before still holds.)
            self.told = self.told.or(Some(why.undrawn()));
        }
    }

    /// The renderer failed with its picture: the operator is told at once, and it is tried again
    /// now and then, [`FAILED_AGAIN_TRIES`] times for one picture asked for, then no more.
    fn failed(&mut self, now: Instant) {
        self.told = Some(Undrawn::Failed);
        // (Drawn before its next try was due: that counts none, as in `not_shown`.)
        if self.again_at.is_some_and(|at| at > now) {
            return;
        }
        self.failures = self.failures.saturating_add(1);
        self.again_at = (self.failures <= FAILED_AGAIN_TRIES).then(|| now + GIVEN_UP_AGAIN_AFTER);
        if self.failures == FAILED_AGAIN_TRIES + 1 {
            let words = "A picture that could not be drawn is not tried again until something else is to be shown";
            crate::applog::event("output", words);
        }
    }

    /// It is to be drawn as soon as no fade runs, with no try counted.
    pub(super) fn owe(&mut self, why: Why, now: Instant) {
        let keeps = self.changed() || (self.unpainted() && !why.unpainted());
        if !keeps {
            self.why = Some(why);
        }
        self.again_at = Some(self.again_at.map_or(now, |at| at.min(now)));
    }

    /// The picture asked for is another one: it gets all its tries.
    pub(super) fn new_picture(&mut self) {
        (self.tries, self.failures) = (0, 0);
    }

    /// Whether anything is owed.
    pub(super) fn owes(self) -> bool {
        self.why.is_some_and(|why| why != Why::Cleared)
    }

    /// Whether it owes a picture that isn't painted.
    pub(super) fn unpainted(self) -> bool {
        self.why.is_some_and(Why::unpainted)
    }

    /// Whether what it shows was read anew since it was drawn.
    pub(super) fn changed(self) -> bool {
        self.why == Some(Why::Changed)
    }

    /// Whether the GPU was still at work on the pictures before the one it owes.
    pub(super) fn behind(self) -> bool {
        self.why == Some(Why::Behind)
    }

    /// When it is to be drawn again.
    pub(super) fn again_at(self) -> Option<Instant> {
        self.again_at
    }

    /// What the operator is to be told of it.
    pub(super) fn told(self) -> Option<Undrawn> {
        self.told
    }

    /// Whether it is due at `now`. Those due within a quick try's time are drawn with it: a
    /// drawing the GPU is too slow for holds the thread once, not once for each screen.
    fn due(self, now: Instant) -> bool {
        self.again_at.is_some_and(|at| at < now + DRAW_AGAIN_AFTER)
    }

    /// Whether it is to be drawn in the drawing about to be made, which takes the time set: the
    /// drawing sets another if it must. One nothing draws after all is then not due for ever.
    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        let due = self.due(now);
        if due {
            self.again_at = None;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_millis(1);

    fn whole(debt: &mut Debt, drawn: Result<(), Why>, now: Instant) {
        debt.hear(drawn, Pace::Whole, now);
    }

    /// A try made when it was due, as the thread makes it: the time is taken, then it is drawn.
    fn tried(debt: &mut Debt, why: Why, now: Instant) {
        debt.take_due(now + GIVEN_UP_AGAIN_AFTER);
        whole(debt, Err(why), now);
    }

    #[test]
    fn a_picture_not_shown_is_tried_a_few_times_then_told_and_tried_now_and_then() {
        for why in [Why::Slow, Why::Busy, Why::Refused, Why::NoPicture] {
            let now = Instant::now();
            let mut debt = Debt::default();
            assert!(!debt.owes() && debt.again_at().is_none());
            for _ in 0..DRAW_AGAIN_TRIES {
                tried(&mut debt, why, now);
                assert_eq!((debt.again_at(), debt.told()), (Some(now + DRAW_AGAIN_AFTER), None), "{why:?}");
            }
            for _ in 0..3 {
                tried(&mut debt, why, now);
                assert_eq!(debt.again_at(), Some(now + GIVEN_UP_AGAIN_AFTER), "{why:?}");
                assert_eq!(debt.told(), Some(Undrawn::NotInTime), "{why:?}");
            }
            // Another picture gets all its tries, and what was told holds until one is shown.
            debt.new_picture();
            whole(&mut debt, Err(why), now);
            assert_eq!(debt.again_at(), Some(now + DRAW_AGAIN_AFTER));
            assert_eq!(debt.told(), Some(Undrawn::NotInTime));
            whole(&mut debt, Ok(()), now);
            assert_eq!(debt, Debt::default());
        }
    }

    #[test]
    fn a_picture_the_gpu_has_no_room_for_counts_no_try() {
        let now = Instant::now();
        let mut debt = Debt::default();
        for _ in 0..DRAW_AGAIN_TRIES * 4 {
            whole(&mut debt, Err(Why::Behind), now);
            assert_eq!((debt.again_at(), debt.told()), (Some(now + BEHIND_AGAIN_AFTER), None));
        }
        assert!(debt.behind() && debt.unpainted());
        whole(&mut debt, Err(Why::Slow), now);
        assert_eq!((debt.again_at(), debt.told()), (Some(now + DRAW_AGAIN_AFTER), None), "its first try");
        whole(&mut debt, Ok(()), now);
        assert_eq!(debt, Debt::default());
    }

    #[test]
    fn a_videos_picture_left_out_is_owed_later_and_puts_off_no_slide() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let mut debt = Debt::default();
        debt.leave_behind(BEHIND_A_VIDEO_AGAIN_AFTER, now);
        debt.leave_behind(BEHIND_A_VIDEO_AGAIN_AFTER, now + ms(40));
        assert_eq!(debt.again_at(), Some(now + BEHIND_A_VIDEO_AGAIN_AFTER), "not put off for ever");
        debt.leave_behind(BEHIND_AGAIN_AFTER, now + ms(50));
        let slide = Some(now + ms(50) + BEHIND_AGAIN_AFTER);
        assert_eq!(debt.again_at(), slide, "a slide is owed at once");
        debt.leave_behind(BEHIND_A_VIDEO_AGAIN_AFTER, now + ms(60));
        assert_eq!(debt.again_at(), slide);
    }

    #[test]
    fn what_no_try_will_help_is_told_at_once_and_not_tried() {
        let now = Instant::now();
        let mut debt = Debt::default();
        whole(&mut debt, Err(Why::TooMuch), now);
        assert_eq!((debt.told(), debt.again_at()), (Some(Undrawn::TooMuch), None));
        // Slow after that: tried again, and what was said stands.
        whole(&mut debt, Err(Why::Slow), now);
        assert_eq!((debt.told(), debt.again_at()), (Some(Undrawn::TooMuch), Some(now + DRAW_AGAIN_AFTER)));
    }

    /// A picture the renderer failed with stayed off the screen until something else was drawn.
    #[test]
    fn a_picture_the_renderer_failed_with_is_tried_every_five_seconds_for_a_minute() {
        let mut now = Instant::now();
        let mut debt = Debt::default();
        // The tries a slow GPU used up are none of these.
        for _ in 0..DRAW_AGAIN_TRIES * 2 {
            tried(&mut debt, Why::Slow, now);
        }
        assert!(debt.take_due(now + GIVEN_UP_AGAIN_AFTER));
        for _ in 0..2 {
            whole(&mut debt, Err(Why::Failed), now);
            for _ in 0..FAILED_AGAIN_TRIES {
                assert_eq!((debt.told(), debt.again_at()), (Some(Undrawn::Failed), Some(now + GIVEN_UP_AGAIN_AFTER)));
                // One drawn meanwhile for something else counts no try, and the time stays.
                whole(&mut debt, Err(Why::Failed), now + DRAW_AGAIN_AFTER);
                assert_eq!(debt.again_at(), Some(now + GIVEN_UP_AGAIN_AFTER));
                now += GIVEN_UP_AGAIN_AFTER;
                assert!(debt.take_due(now));
                whole(&mut debt, Err(Why::Failed), now);
            }
            for _ in 0..300 {
                assert_eq!((debt.told(), debt.again_at()), (Some(Undrawn::Failed), None), "there is an end to it");
                whole(&mut debt, Err(Why::Failed), now);
            }
            // Something else is asked for: counted anew.
            debt.new_picture();
        }
        whole(&mut debt, Ok(()), now);
        assert_eq!(debt, Debt::default());
    }

    #[test]
    fn a_clear_made_in_trouble_is_made_twice_more_and_any_other_once() {
        let now = Instant::now();
        let mut debt = Debt::default();
        let clear = |debt: &mut Debt, trouble: bool, now: Instant| {
            debt.drawing(true, trouble);
            whole(debt, Ok(()), now);
        };
        clear(&mut debt, false, now);
        assert_eq!(debt, Debt::default(), "nothing more of an ordinary one");
        // The graphics dropped what it owed; or, the second time, another picture of the drawing.
        whole(&mut debt, Err(Why::Slow), now);
        for trouble in [false, true] {
            clear(&mut debt, trouble, now);
            assert!(!debt.owes() && debt.told().is_none());
            assert_eq!(debt.again_at(), Some(now + DRAW_AGAIN_AFTER));
            clear(&mut debt, true, now);
            assert_eq!(debt.again_at(), Some(now + DRAW_AGAIN_AFTER), "drawn meanwhile, the time stays");
            let second = now + DRAW_AGAIN_AFTER;
            assert!(debt.take_due(second));
            clear(&mut debt, true, second);
            assert_eq!(debt.again_at(), Some(second + GIVEN_UP_AGAIN_AFTER));
            assert!(debt.take_due(second + GIVEN_UP_AGAIN_AFTER));
            clear(&mut debt, true, second + GIVEN_UP_AGAIN_AFTER);
            assert_eq!(debt, Debt::default(), "then it rests");
        }
        // A window whose picture comes late has its clears after it; a slide put on ends them.
        debt.drawing(true, true);
        whole(&mut debt, Err(Why::Late), now);
        whole(&mut debt, Ok(()), now);
        assert_eq!(debt.again_at(), Some(now + DRAW_AGAIN_AFTER));
        debt.drawing(false, false);
        whole(&mut debt, Ok(()), now);
        assert_eq!(debt, Debt::default());
    }

    /// The fault this replaced: a last step refused was forgotten when another screen went well.
    #[test]
    fn one_screens_success_leaves_anothers_debt() {
        let now = Instant::now();
        let (mut one, mut other) = (Debt::default(), Debt::default());
        whole(&mut one, Err(Why::Refused), now);
        for _ in 0..10 {
            other.hear(Ok(()), Pace::Step, now);
        }
        whole(&mut other, Ok(()), now);
        assert!(one.owes() && !other.owes());
        assert_eq!(one.again_at(), Some(now + DRAW_AGAIN_AFTER));
    }

    #[test]
    fn a_display_that_refuses_for_good_leaves_another_its_quick_tries() {
        let now = Instant::now();
        let (mut never, mut once) = (Debt::default(), Debt::default());
        for _ in 0..DRAW_AGAIN_TRIES * 2 {
            tried(&mut never, Why::Refused, now);
        }
        whole(&mut once, Err(Why::Busy), now);
        assert_eq!((once.told(), once.again_at()), (None, Some(now + DRAW_AGAIN_AFTER)));
        // The one tried now and then isn't drawn each time the other is.
        let next = now + DRAW_AGAIN_AFTER;
        assert!(once.take_due(next) && !never.take_due(next));
        assert!(never.take_due(now + GIVEN_UP_AGAIN_AFTER));
    }

    #[test]
    fn a_step_counts_no_try_and_is_owed_once_the_fade_has_ended() {
        let now = Instant::now();
        let mut debt = Debt::default();
        for _ in 0..DRAW_AGAIN_TRIES * 4 {
            debt.hear(Err(Why::Refused), Pace::Step, now);
        }
        assert_eq!((debt.told(), debt.again_at()), (None, Some(now)));
        // The last picture has all its tries.
        whole(&mut debt, Err(Why::Refused), now);
        assert_eq!((debt.told(), debt.again_at()), (None, Some(now + DRAW_AGAIN_AFTER)));
        debt.hear(Ok(()), Pace::Step, now);
        assert_eq!(debt, Debt::default());
    }

    #[test]
    fn a_picture_read_in_a_fade_is_owed_until_a_whole_picture_is_shown() {
        let now = Instant::now();
        let mut debt = Debt::default();
        debt.owe(Why::Changed, now);
        debt.hear(Ok(()), Pace::Step, now);
        debt.hear(Err(Why::Busy), Pace::Step, now);
        debt.hear(Ok(()), Pace::Step, now);
        assert!(debt.changed() && debt.take_due(now));
        whole(&mut debt, Ok(()), now);
        assert!(!debt.owes());
    }

    #[test]
    fn a_covered_window_owes_nothing_until_it_is_uncovered() {
        assert_eq!(Why::not_shown(NotShown::Covered), None);
        assert_eq!(Why::not_shown(NotShown::Late), Some(Why::Late));
        assert_eq!(Why::not_shown(NotShown::SetUp), Some(Why::NoPicture));
        assert_eq!(Why::not_shown(NotShown::TimedOut), Some(Why::NoPicture));
        // Uncovered, it is owed what it has: nothing is painted, unless that was owed before.
        let now = Instant::now();
        let mut debt = Debt::default();
        debt.owe(Why::Uncovered, now);
        assert!(debt.owes() && !debt.unpainted() && debt.told().is_none());
        whole(&mut debt, Err(Why::Slow), now);
        debt.owe(Why::Uncovered, now + LONG);
        assert!(debt.unpainted());
    }

    /// Late alone it waits for its window's thread, with no time set. Late before each time the
    /// system gives up, it still counts its tries, and the operator is told.
    #[test]
    fn a_late_window_waits_for_its_thread_and_keeps_its_tries() {
        let now = Instant::now();
        let mut debt = Debt::default();
        whole(&mut debt, Err(Why::Late), now);
        assert!(debt.owes() && !debt.unpainted());
        assert_eq!((debt.again_at(), debt.told()), (None, None));
        for _ in 0..DRAW_AGAIN_TRIES {
            whole(&mut debt, Err(Why::NoPicture), now);
            assert_eq!((debt.again_at(), debt.told()), (Some(now + DRAW_AGAIN_AFTER), None));
            whole(&mut debt, Err(Why::Late), now);
            assert_eq!(debt.again_at(), None);
        }
        whole(&mut debt, Err(Why::NoPicture), now);
        assert_eq!((debt.again_at(), debt.told()), (Some(now + GIVEN_UP_AGAIN_AFTER), Some(Undrawn::NotInTime)));
        whole(&mut debt, Err(Why::Late), now);
        assert_eq!(debt.told(), Some(Undrawn::NotInTime));
        whole(&mut debt, Ok(()), now);
        assert_eq!(debt, Debt::default());
        // A late step doesn't make a changed picture less owed.
        debt.owe(Why::Changed, now);
        debt.hear(Err(Why::Late), Pace::Step, now);
        assert!(debt.changed() && debt.again_at() == Some(now));
    }

    /// A screen drawn again and again before its next try is due, as one that shows a video is
    /// with each of its pictures: none of those counts, and its try keeps its time.
    #[test]
    fn a_failure_before_the_next_try_is_due_counts_no_try() {
        let now = Instant::now();
        let mut debt = Debt::default();
        whole(&mut debt, Err(Why::Refused), now);
        for picture in 1..100 {
            whole(&mut debt, Err(Why::Refused), now + DRAW_AGAIN_AFTER * picture / 100);
            assert_eq!((debt.again_at(), debt.told()), (Some(now + DRAW_AGAIN_AFTER), None));
        }
        // Its own tries count, each at its time, and all of them before the operator is told.
        for _ in 1..DRAW_AGAIN_TRIES {
            tried(&mut debt, Why::Refused, now);
            assert_eq!((debt.again_at(), debt.told()), (Some(now + DRAW_AGAIN_AFTER), None));
        }
        tried(&mut debt, Why::Refused, now);
        assert_eq!((debt.again_at(), debt.told()), (Some(now + GIVEN_UP_AGAIN_AFTER), Some(Undrawn::NotInTime)));
        // Given up on, it isn't tried with every picture either.
        whole(&mut debt, Err(Why::Refused), now + DRAW_AGAIN_AFTER);
        assert_eq!(debt.again_at(), Some(now + GIVEN_UP_AGAIN_AFTER));
    }

    /// A time taken by a drawing that then draws nothing for the screen is not due again: the
    /// thread would never rest.
    #[test]
    fn a_debt_is_due_once() {
        let now = Instant::now();
        let mut debt = Debt::default();
        whole(&mut debt, Err(Why::Slow), now);
        assert!(!debt.take_due(now), "not before its time");
        assert!(debt.take_due(now + DRAW_AGAIN_AFTER) && debt.owes());
        assert!(!debt.take_due(now + GIVEN_UP_AGAIN_AFTER * 9) && debt.again_at().is_none());
    }
}
