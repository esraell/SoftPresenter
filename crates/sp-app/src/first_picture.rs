//! At a start on Windows, the operator's window's first picture and the set-up of a screen's
//! window take turns.
//!
//! Intel's graphics driver could stand still for good when the two met: it shows a window's
//! first picture on a thread of its own, and while the screens' thread was in
//! `vkCreateSwapchainKHR` for the audience's window that thread and another of the driver's
//! waited for each other (stacks and the locks' owners read on a UHD Graphics 770, driver
//! 101.7092). Nothing of ours held a lock. The window's thread met it only at the next window
//! shown or hidden, where the driver has a hook: in the start itself, and the app never came up,
//! or at Quit, and it never ended.
//!
//! So the window comes up (its first picture, the showing, and the picture after it) once the
//! set-ups asked for before it are done, a few milliseconds, and a set-up that comes meanwhile, or
//! just after, waits until the driver has had time to show it ([`SHOWN_WITHIN`]). Neither waits
//! for the other without end ([`WINDOW_WAITS`], [`SET_UP_WAITS`]): one that takes long must not
//! keep the app from coming up. Only the first pictures: windows set up again and again beside a
//! window long since shown met nothing. Not covered: the windows made again after a lost device
//! (`graphics_lost`).

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a set-up leaves the driver to show the picture just handed to it. A guess with room,
/// not a limit the driver keeps: more than three pictures of a display that shows sixty a second.
const SHOWN_WITHIN: Duration = Duration::from_millis(60);

/// The longest the operator's window waits. The screens' thread makes its painter before it comes
/// to a set-up, which can take long at the first start after an install or a new driver. The
/// starting window is up meanwhile.
const WINDOW_WAITS: Duration = Duration::from_secs(3);

/// The longest a set-up waits for the operator's window, before it leaves it [`SHOWN_WITHIN`].
const SET_UP_WAITS: Duration = Duration::from_secs(1);

/// How far the operator's window is with its first picture.
#[derive(Clone, Copy, Default)]
enum Window {
    #[default]
    NotYet,
    Draws,
    Drew(Instant),
}

#[derive(Default)]
struct State {
    /// Set-ups asked of the screens' thread that it hasn't come to yet.
    asked: u32,
    /// The screens' thread is in one, or about to be.
    going: bool,
    window: Window,
}

pub(crate) struct Turns {
    state: Mutex<State>,
    changed: Condvar,
}

/// The app's own: it has one operator's window and one thread for the screens.
static TURNS: Turns = Turns::new();

/// A screen's window is handed to the screens' thread to be set up.
pub(crate) fn set_up_asked() {
    if cfg!(windows) {
        TURNS.set_up_asked();
    }
}

/// The operator's window comes up: its first pictures are drawn and it is shown. Held until that
/// is over.
#[must_use]
pub(crate) struct ComesUp(());

impl Drop for ComesUp {
    fn drop(&mut self) {
        if cfg!(windows) {
            TURNS.window_drew(Instant::now());
        }
    }
}

/// Before the operator's window comes up: waits its turn, and says in the log for how long.
pub(crate) fn window_comes_up() -> ComesUp {
    if cfg!(windows) {
        let (waited, came) = TURNS.window_draws(WINDOW_WAITS);
        if !waited.is_zero() {
            let still = if came { "" } else { ", and went on before they were" };
            crate::applog::event(
                "start",
                &format!(
                    "the window's first picture waited {} ms for the screens' windows to be set up{still}",
                    waited.as_millis()
                ),
            );
        }
    }
    ComesUp(())
}

/// Sets a screen's window up in its turn. `asked`: it is one [`set_up_asked`] told of.
pub(crate) fn set_up<T>(asked: bool, set_up: impl FnOnce() -> T) -> T {
    if !cfg!(windows) {
        return set_up();
    }
    TURNS.set_up_begins(SET_UP_WAITS);
    let done = set_up();
    TURNS.set_up_ended(asked);
    done
}

impl Turns {
    const fn new() -> Turns {
        Turns { state: Mutex::new(State { asked: 0, going: false, window: Window::NotYet }), changed: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set_up_asked(&self) {
        self.state().asked += 1;
    }

    /// How long it waited (nothing when nothing was asked for), and whether its turn had come.
    fn window_draws(&self, at_most: Duration) -> (Duration, bool) {
        let busy = |state: &mut State| state.asked > 0 || state.going;
        let mut state = self.state();
        let mut waited = (Duration::ZERO, true);
        if busy(&mut state) {
            let began = Instant::now();
            state = self
                .changed
                .wait_timeout_while(state, at_most, busy)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
            waited = (began.elapsed(), !busy(&mut state));
        }
        state.window = Window::Draws;
        waited
    }

    fn window_drew(&self, now: Instant) {
        self.state().window = Window::Drew(now);
        self.changed.notify_all();
    }

    fn set_up_begins(&self, at_most: Duration) {
        let draws = |state: &mut State| matches!(state.window, Window::Draws);
        let mut state = self
            .changed
            .wait_timeout_while(self.state(), at_most, draws)
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0;
        // Going from here on, so that nothing is drawn while it leaves the driver its time.
        state.going = true;
        let left = match state.window {
            Window::Drew(at) => SHOWN_WITHIN.saturating_sub(at.elapsed()),
            Window::NotYet | Window::Draws => Duration::ZERO,
        };
        drop(state);
        if !left.is_zero() {
            std::thread::sleep(left);
        }
    }

    fn set_up_ended(&self, asked: bool) {
        let mut state = self.state();
        state.going = false;
        if asked {
            state.asked = state.asked.saturating_sub(1);
        }
        drop(state);
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn with_no_screen_to_set_up_the_first_picture_waits_for_nothing() {
        assert_eq!(Turns::new().window_draws(LONG), (Duration::ZERO, true));
    }

    /// Asked for is enough: the screens' thread may not have come to it yet.
    #[test]
    fn the_first_picture_waits_until_every_set_up_asked_for_is_done() {
        let turns = Arc::new(Turns::new());
        turns.set_up_asked();
        turns.set_up_asked();
        let done = Arc::new(Mutex::new(0));
        let screens = std::thread::spawn({
            let (turns, done) = (turns.clone(), done.clone());
            move || {
                for _ in 0..2 {
                    std::thread::sleep(Duration::from_millis(30));
                    turns.set_up_begins(LONG);
                    *done.lock().unwrap() += 1;
                    turns.set_up_ended(true);
                }
            }
        });
        let (_, came) = turns.window_draws(LONG);
        assert_eq!((*done.lock().unwrap(), came), (2, true));
        screens.join().unwrap();
    }

    #[test]
    fn a_set_up_that_does_not_end_keeps_the_window_only_so_long() {
        let turns = Turns::new();
        turns.set_up_asked();
        let (waited, came) = turns.window_draws(Duration::from_millis(50));
        assert!(!came && waited >= Duration::from_millis(50), "{waited:?}");
    }

    /// One nobody told of (a surface set up again) waits for the picture under way, and then for
    /// the driver to show it.
    #[test]
    fn a_set_up_waits_for_the_picture_being_drawn_and_for_its_showing() {
        let turns = Arc::new(Turns::new());
        turns.window_draws(LONG);
        let screens = std::thread::spawn({
            let turns = turns.clone();
            move || {
                turns.set_up_begins(LONG);
                Instant::now()
            }
        });
        std::thread::sleep(Duration::from_millis(30));
        let drew = Instant::now();
        turns.window_drew(drew);
        let began = screens.join().unwrap();
        assert!(began.duration_since(drew) >= SHOWN_WITHIN, "{:?}", began.duration_since(drew));
    }

    #[test]
    fn a_drawing_that_does_not_end_keeps_a_set_up_only_so_long() {
        let turns = Turns::new();
        turns.window_draws(LONG);
        turns.set_up_begins(Duration::from_millis(50));
        turns.set_up_ended(false);
    }

    /// Later in a service a screen switched on is set up at once.
    #[test]
    fn a_set_up_long_after_the_first_picture_waits_for_nothing() {
        let turns = Turns::new();
        turns.window_draws(LONG);
        let Some(before) = Instant::now().checked_sub(Duration::from_secs(5)) else { return };
        turns.window_drew(before);
        let began = Instant::now();
        turns.set_up_begins(LONG);
        assert!(began.elapsed() < SHOWN_WITHIN, "{:?}", began.elapsed());
    }
}
