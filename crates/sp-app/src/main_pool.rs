//! What the system hands a thread "to be let go of later" is let go of at the end of each pass, on
//! a Mac: the window's thread's, and those of the screens' threads.
//!
//! macOS's frameworks put many of the objects they make or hand over in the thread's autorelease
//! pool, which holds them until it is emptied. The system's own loop empties the window's
//! thread's pool only once it has handled an event (the mouse, a key), but the window library
//! calls the app from inside the loop's wait for the next one: for commands from `sp`, for the
//! clocks, for drawing. With nobody at the computer, whatever those passes left in the pool
//! stayed for hours, finished video players among it.
//!
//! So everything the event loop hands the app goes through [`Drained`], which gives each call a
//! pool of its own. It stands in the one place where the loop's work comes in, around the whole
//! call, so what is made in a pass is good until the pass ends. Whatever is kept for longer is
//! held by a count of its own (`Retained`), as it always had to be: with somebody at the mouse, the
//! system emptied the pool between passes already.
//!
//! Pools nest. A window or menu of the system's that runs a loop of its own within a pass empties
//! its own pools, and a pass made from within such a loop empties only what it put in itself. A
//! panic that unwinds through a pass empties its pool on the way.
//!
//! What the system runs on this thread outside these calls (its own blocks and notifications) is
//! not covered.
//!
//! A thread of the app's own has no loop of the system's at all: its pool is emptied only as it
//! ends. The screens' thread (`output::serve`) and the one that asks for each window's next picture
//! (`output::next_picture`: the screens' windows and the operator's; the graphics library asks the
//! system for the layer's window with each) live as long as the app or the window, so each of their
//! passes is a [`pass`] too, which ends before the thread waits. So is one of any other long-lived thread that
//! has the system's objects in hand: the remote page's reads of a picture, the thumbnails, the
//! Stream Deck's and the sound output's.
//!
//! Windows and Linux have no such pools, and there the calls go straight through.

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

pub(crate) use sp_video::pass;

/// The app as the event loop is given it: each call is one [`pass`]. Every call the loop can make
/// is passed on, those the app does nothing with too: one left out would be lost without a word.
pub(crate) struct Drained<'a, A>(pub(crate) &'a mut A);

impl<T: 'static, A: ApplicationHandler<T>> ApplicationHandler<T> for Drained<'_, A> {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        window_pass(|| self.0.new_events(el, cause));
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.resumed(el));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: T) {
        window_pass(|| self.0.user_event(el, event));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        window_pass(|| self.0.window_event(el, id, event));
    }

    fn device_event(&mut self, el: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        window_pass(|| self.0.device_event(el, id, event));
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        window_pass(|| self.0.about_to_wait(el));
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        window_pass(|| self.0.suspended(el));
    }

    fn exiting(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.exiting(el));
    }

    fn memory_warning(&mut self, el: &ActiveEventLoop) {
        window_pass(|| self.0.memory_warning(el));
    }
}

/// One pass of the window's thread. What emptying the pool takes is the app's own work: it counts in
/// the mark a stall is told by ([`crate::stall`]), which would else call it the system's. Not for the
/// start and the quit, which set their own marks where they want them: the start may wait for a
/// person to answer a message, which is no stall.
fn window_pass<R>(work: impl FnOnce() -> R) -> R {
    #[cfg(target_os = "macos")]
    let _stall = crate::stall::busy();
    pass(work)
}

/// Testing aid: SOFTPRESENTER_COUNT_AUTORELEASED=1 puts an object that nothing else holds in the
/// pool of the screens' thread each time that thread looks for a video's picture, as the system
/// does when it makes a texture of one, and says in the log, every hundred looks, how many of
/// those objects are still in memory: more than the last few when nothing empties the pool.
#[cfg(target_os = "macos")]
pub(crate) fn count_autoreleased() {
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::NSObject;
    thread_local! {
        static LEFT: std::cell::RefCell<(usize, Vec<Weak<NSObject>>)> =
            const { std::cell::RefCell::new((0, Vec::new())) };
    }
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ASKED.get_or_init(|| crate::testing_aids::set("SOFTPRESENTER_COUNT_AUTORELEASED")) {
        return;
    }
    LEFT.with_borrow_mut(|(looks, left)| {
        let made = NSObject::new();
        left.push(Weak::from_retained(&made));
        let _ = Retained::autorelease_ptr(made);
        *looks += 1;
        if looks.is_multiple_of(100) {
            left.retain(|object| object.load().is_some());
            let left = left.len();
            crate::applog::event("output", &format!("Testing aid: {looks} looks for a video's picture, {left} left"));
        }
    });
}

/// For a test of a thread that does the same work again and again: whether the object left in the
/// thread's pool by the call before was let go of by now (true the first time). Leaves another.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn the_last_was_let_go() -> bool {
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::NSObject;
    thread_local! {
        static LAST: std::cell::RefCell<Option<Weak<NSObject>>> = const { std::cell::RefCell::new(None) };
    }
    let made = NSObject::new();
    let last = LAST.replace(Some(Weak::from_retained(&made)));
    let _ = Retained::autorelease_ptr(made);
    last.is_none_or(|last| last.load().is_none())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::NSObject;

    use super::pass;

    /// An object only the thread's pool holds, as the system hands many of its own over.
    fn autoreleased() -> Weak<NSObject> {
        let made = NSObject::new();
        let seen = Weak::from_retained(&made);
        let _ = Retained::autorelease_ptr(made);
        seen
    }

    #[test]
    fn what_a_pass_autoreleases_lasts_the_pass_and_goes_at_its_end() {
        let seen = pass(|| {
            let seen = autoreleased();
            assert!(seen.load().is_some(), "gone before the pass ended");
            seen
        });
        assert!(seen.load().is_none(), "still in memory after the pass");
    }

    /// A pass made while another is under way (from a loop of the system's own within it) lets go
    /// of what it was handed itself, and of nothing the first still has.
    #[test]
    fn a_pass_within_a_pass_lets_go_of_only_its_own() {
        pass(|| {
            let outer = autoreleased();
            let inner = pass(autoreleased);
            assert!(inner.load().is_none(), "the inner pass's was kept");
            assert!(outer.load().is_some(), "the outer pass's went with the inner's");
        });
    }

    #[test]
    fn a_pass_that_panics_lets_go_too() {
        let mut seen = None;
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            pass(|| {
                seen = Some(autoreleased());
                std::panic::resume_unwind(Box::new("a panic, with nothing said of it"));
            });
        }));
        assert!(ended.is_err());
        assert!(seen.is_some_and(|seen| seen.load().is_none()), "still in memory after the panic");
    }
}
