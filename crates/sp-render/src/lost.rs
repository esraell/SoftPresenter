//! While the graphics device is lost (its driver restarted, its card gone) nothing is drawn
//! until the app has made another. The app says so here, and the painter then paints nothing.
//!
//! The graphics library answers most calls on a lost device with nothing at all, but ends the
//! program at a few (its `Device::poll`, a staging buffer that can't be made). A thread that
//! draws as the device goes can meet one before anyone could tell it to stop, so what draws is
//! run through [`unless_lost`]: a panic with the device gone is only a picture not drawn, and
//! any other goes on as it would have.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU32, Ordering};

/// How many times the device was lost, or another took its place: odd while it is lost. A drawing
/// that finds it changed since it began had a device that was lost, though another may be there.
static CHANGES: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// While this thread catches its panics itself: `CHANGES` as it began to.
    static CAUGHT: Cell<Option<u32>> = const { Cell::new(None) };
}

/// Whether the app's graphics device is lost and no other has taken its place.
pub fn device_lost() -> bool {
    is_lost(CHANGES.load(Ordering::Acquire))
}

/// Says that the device was lost, or that another is there.
pub fn set_device_lost(lost: bool) {
    // (Said again of the same loss, it changes nothing.)
    let _ = CHANGES.try_update(Ordering::AcqRel, Ordering::Acquire, |changes| {
        (is_lost(changes) != lost).then_some(changes.wrapping_add(1))
    });
}

fn is_lost(changes: u32) -> bool {
    changes % 2 == 1
}

/// Whether the device is lost, or was since `CHANGES` was `began`.
fn lost_since(began: u32) -> bool {
    let now = CHANGES.load(Ordering::Acquire);
    is_lost(now) || now != began
}

/// A question to keep beside a device just made: whether it has been lost since. It goes on saying
/// so once another device has taken its place, which [`device_lost`] doesn't.
pub fn lost_from_now_on() -> impl Fn() -> bool + Send + Sync + 'static {
    let began = CHANGES.load(Ordering::Acquire);
    move || lost_since(began)
}

/// Whether a panic on this thread now is only a drawing met by the loss of the device, which
/// whoever runs the drawing catches: no crash. So it is, too, when a driver held the drawing for
/// so long that another device is there by now.
pub fn panic_is_the_loss() -> bool {
    CAUGHT.with(Cell::get).is_some_and(lost_since)
}

/// Whether this panic, on this thread now, is only a scene with too much on it for the renderer's
/// stages that run on the processor ([`crate::early_stages_on_processor`]): one of them wrote past the
/// end of its room. The renderer catches it, and the scene is refused ([`crate::PaintError::TooHeavy`]):
/// no crash. It catches and refuses for any other panic in there too, but that is a fault of the
/// renderer, to be told as every other.
pub fn panic_is_too_heavy_a_scene(info: &std::panic::PanicHookInfo<'_>) -> bool {
    crate::vello::stage_on_processor_runs()
        && info.payload_as_str().is_some_and(|why| why.contains("index out of bounds"))
}

/// Runs what draws, on a thread that catches its panics itself ([`panic_is_the_loss`]).
pub fn drawing<R>(draw: impl FnOnce() -> R) -> R {
    struct Before(Option<u32>);
    impl Drop for Before {
        fn drop(&mut self) {
            CAUGHT.with(|caught| caught.set(self.0));
        }
    }
    let before = CAUGHT.with(Cell::get);
    // (One within another has the device of the outer one.)
    let began = before.unwrap_or_else(|| CHANGES.load(Ordering::Acquire));
    let _before = Before(before);
    CAUGHT.with(|caught| caught.set(Some(began)));
    draw()
}

/// What `draw` gives, or `None` with the device lost, before or meanwhile. What it was drawing
/// with is then half done, and goes with the device.
pub fn unless_lost<R>(draw: impl FnOnce() -> R) -> Option<R> {
    let began = CHANGES.load(Ordering::Acquire);
    if is_lost(began) {
        return None;
    }
    match catch_unwind(AssertUnwindSafe(|| drawing(draw))) {
        Ok(drawn) => Some(drawn),
        Err(_) if lost_since(began) => None,
        Err(panic) => resume_unwind(panic),
    }
}
