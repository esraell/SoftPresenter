//! The operator's window's own pictures, held to the pace of graphics that draw in software.
//!
//! There (Windows' WARP, on a PC with no graphics card) every picture of every window is worked
//! out on the processor, one after the other in one line, and one of the operator's window takes
//! about 180 ms. The window system asks for the next one before they are done: while 150 pictures
//! came into the media bin, 34 of the window's own stood in that line, nearly nine seconds' work,
//! and a Clear for the audience stood behind them (29 December 2026). Nothing handed over can be
//! called back, and nothing overtakes. So no more is handed over than [`MOST`] at a time: a
//! drawing that comes before the picture ahead of it is finished is laid out, which takes its
//! clicks and keys, and not drawn. It is owed: the window is drawn again, as it is by then, once
//! there is room ([`Turn::look_again`]). Nothing waits here.
//!
//! With a graphics card nothing is counted, and no drawing is left out.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use sp_render::wgpu;

use crate::surface_setup::LookedAgain;

/// The window's pictures the graphics may have unfinished at once. One: a second would only be
/// older when it is shown, and longer in the way of the screens.
const MOST: u32 = 1;

/// How often the graphics are asked whether they have finished, while a picture is owed.
const LOOK_AGAIN: Duration = Duration::from_millis(8);

/// Whether the window's next picture may be handed to the graphics.
pub(crate) struct Turn {
    /// The graphics draw in software: only then is anything held to a pace.
    software: bool,
    unfinished: Arc<AtomicU32>,
    /// A drawing was left out, and none has been drawn since.
    owed: bool,
    aid: Option<Aid>,
}

/// One picture the graphics have in hand: finished once this is let go, whether they said so or
/// were lost with it.
struct InHand(Arc<AtomicU32>);

impl Drop for InHand {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Turn {
    /// For a window drawn by these graphics.
    pub(crate) fn new(graphics: &wgpu::AdapterInfo) -> Turn {
        let aid = Aid::asked();
        let software = crate::surface_setup::software_graphics(&graphics.name, graphics.device_type);
        Turn { software: software || aid.is_some(), unfinished: Arc::default(), owed: false, aid }
    }

    /// Whether a drawing may be handed over now. One that may not is owed. `ask` has the graphics
    /// look what they have finished, without waiting.
    pub(crate) fn may_draw(&mut self, now: Instant, ask: impl FnOnce()) -> bool {
        self.owed = !self.has_room(now, ask);
        if let Some(aid) = self.aid.as_mut().filter(|_| self.owed) {
            aid.say("left out");
        }
        !self.owed
    }

    fn has_room(&self, now: Instant, ask: impl FnOnce()) -> bool {
        if !self.software {
            return true;
        }
        if self.in_hand(now) >= MOST {
            ask();
        }
        self.in_hand(now) < MOST
    }

    fn in_hand(&self, now: Instant) -> u32 {
        let played = self.aid.as_ref().map_or(0, |aid| aid.unfinished(now));
        self.unfinished.load(Ordering::Acquire).max(played)
    }

    /// A picture was just handed to this queue.
    pub(crate) fn handed(&mut self, queue: &wgpu::Queue) {
        if self.software {
            let in_hand = self.one_more(Instant::now());
            queue.on_submitted_work_done(move || drop(in_hand));
        }
    }

    fn one_more(&mut self, now: Instant) -> InHand {
        self.unfinished.fetch_add(1, Ordering::AcqRel);
        if let Some(aid) = &mut self.aid {
            aid.handed(now);
            let unfinished = self.in_hand(now);
            if let Some(aid) = &mut self.aid {
                aid.say(&format!("handed over, {unfinished} unfinished"));
            }
        }
        InHand(self.unfinished.clone())
    }

    /// Whether the window shows a picture older than its last drawing.
    pub(crate) fn owes(&self) -> bool {
        self.owed
    }

    /// Called each time the window's thread is about to wait: whether the window is to be drawn
    /// now for the picture it is owed, or when to look again. Said once.
    pub(crate) fn look_again(&mut self, now: Instant, ask: impl FnOnce()) -> LookedAgain {
        if !self.owed {
            return LookedAgain::NotNeeded;
        }
        if !self.has_room(now, ask) {
            return LookedAgain::NotYet(now + LOOK_AGAIN);
        }
        self.owed = false;
        LookedAgain::Came
    }
}

/// Has the graphics look what they have finished, without waiting. (Lost ones have nothing in
/// hand any more, and are not to be asked.)
pub(crate) fn look(device: &wgpu::Device) {
    let _ = sp_render::unless_lost(|| device.poll(wgpu::PollType::Poll));
}

/// Testing aid: with SOFTPRESENTER_SLOW_WINDOW_PICTURES=<ms> the graphics count as drawing in
/// software, and as taking that long over each picture of the operator's window, one after the
/// other. The log says of each drawing of the window whether it was handed over, and how many
/// were unfinished then, or left out.
struct Aid {
    each: Duration,
    /// When each picture handed over is finished.
    finished_at: VecDeque<Instant>,
    drawings: u32,
}

impl Aid {
    fn asked() -> Option<Aid> {
        let each = crate::testing_aids::var("SOFTPRESENTER_SLOW_WINDOW_PICTURES")?.trim().parse().ok()?;
        Some(Aid::new(Duration::from_millis(each)))
    }

    fn new(each: Duration) -> Aid {
        Aid { each, finished_at: VecDeque::new(), drawings: 0 }
    }

    fn unfinished(&self, now: Instant) -> u32 {
        self.finished_at.iter().filter(|at| **at > now).count() as u32
    }

    fn handed(&mut self, now: Instant) {
        self.finished_at.retain(|at| *at > now);
        let begins = self.finished_at.back().copied().unwrap_or(now);
        self.finished_at.push_back(begins + self.each);
    }

    fn say(&mut self, what: &str) {
        self.drawings += 1;
        let words = format!("Testing aid: the operator's window's drawing no. {} was {what}", self.drawings);
        crate::applog::event("window", &words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(software: bool) -> Turn {
        Turn { software, unfinished: Arc::default(), owed: false, aid: None }
    }

    /// While the graphics have one picture in hand no other is handed over, however often the
    /// window is drawn; the last change is drawn once they have finished, and asked for once.
    #[test]
    fn a_drawing_in_software_waits_its_turn_and_the_last_change_is_drawn() {
        let mut turn = turn(true);
        let now = Instant::now();
        assert!(turn.may_draw(now, || {}));
        let first = turn.one_more(now);
        assert_eq!(turn.look_again(now, || {}), LookedAgain::NotNeeded, "nothing is owed");
        for _ in 0..30 {
            assert!(!turn.may_draw(now, || {}));
            assert_eq!(turn.unfinished.load(Ordering::Acquire), 1);
        }
        assert!(turn.owes());
        assert_eq!(turn.look_again(now, || {}), LookedAgain::NotYet(now + LOOK_AGAIN));
        drop(first);
        assert_eq!(turn.look_again(now, || {}), LookedAgain::Came);
        assert_eq!(turn.look_again(now, || {}), LookedAgain::NotNeeded, "the drawing is asked for once");
        assert!(turn.may_draw(now, || {}) && !turn.owes());
    }

    /// What the graphics finished is only known once they are asked: they are before a drawing is
    /// left out, and at each look.
    #[test]
    fn the_graphics_are_asked_before_a_drawing_is_left_out() {
        let mut turn = turn(true);
        let now = Instant::now();
        let mut in_hand = Some(turn.one_more(now));
        assert!(turn.may_draw(now, || drop(in_hand.take())));
        let mut in_hand = Some(turn.one_more(now));
        assert!(!turn.may_draw(now, || {}));
        assert_eq!(turn.look_again(now, || drop(in_hand.take())), LookedAgain::Came);
    }

    /// With a graphics card every drawing is handed over, whatever is unfinished, and the graphics
    /// aren't asked.
    #[test]
    fn with_a_graphics_card_no_drawing_is_left_out() {
        let mut turn = turn(false);
        let now = Instant::now();
        let in_hand: Vec<InHand> = (0..5).map(|_| turn.one_more(now)).collect();
        assert!(turn.may_draw(now, || panic!("asked")) && !turn.owes());
        assert_eq!(turn.look_again(now, || panic!("asked")), LookedAgain::NotNeeded);
        drop(in_hand);
    }

    /// The aid's pictures are finished one after the other, as in software.
    #[test]
    fn the_aids_pictures_stand_in_one_line() {
        let ms = Duration::from_millis;
        let (mut aid, now) = (Aid::new(ms(300)), Instant::now());
        aid.handed(now);
        aid.handed(now + ms(100));
        assert_eq!([0, 299, 301, 601].map(|at| aid.unfinished(now + ms(at))), [2, 2, 1, 0]);
    }
}
