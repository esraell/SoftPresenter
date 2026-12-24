//! What the system hands the window's thread "to be let go of later" is let go of at the end of
//! each pass, on a Mac.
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
//! not covered. Windows and Linux have no such pools, and there the calls go straight through.

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

/// The app as the event loop is given it: each call is one [`pass`]. Every call the loop can make
/// is passed on, those the app does nothing with too: one left out would be lost without a word.
pub(crate) struct Drained<'a, A>(pub(crate) &'a mut A);

impl<T: 'static, A: ApplicationHandler<T>> ApplicationHandler<T> for Drained<'_, A> {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        pass(|| self.0.new_events(el, cause));
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.resumed(el));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: T) {
        pass(|| self.0.user_event(el, event));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        pass(|| self.0.window_event(el, id, event));
    }

    fn device_event(&mut self, el: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        pass(|| self.0.device_event(el, id, event));
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.about_to_wait(el));
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.suspended(el));
    }

    fn exiting(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.exiting(el));
    }

    fn memory_warning(&mut self, el: &ActiveEventLoop) {
        pass(|| self.0.memory_warning(el));
    }
}

/// Does one pass's work, with what the system autoreleases meanwhile let go of at its end.
#[cfg(target_os = "macos")]
fn pass<R>(work: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| work())
}

#[cfg(not(target_os = "macos"))]
fn pass<R>(work: impl FnOnce() -> R) -> R {
    work()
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
