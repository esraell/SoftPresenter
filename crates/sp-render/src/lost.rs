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
use std::sync::atomic::{AtomicBool, Ordering};

static LOST: AtomicBool = AtomicBool::new(false);

thread_local! {
    static CAUGHT: Cell<bool> = const { Cell::new(false) };
}

/// Whether the app's graphics device is lost and no other has taken its place.
pub fn device_lost() -> bool {
    LOST.load(Ordering::Acquire)
}

/// Says that the device was lost, or that another is there.
pub fn set_device_lost(lost: bool) {
    LOST.store(lost, Ordering::Release);
}

/// Whether a panic on this thread now is only a drawing met by the loss of the device, which
/// whoever runs the drawing catches: no crash.
pub fn panic_is_the_loss() -> bool {
    device_lost() && CAUGHT.with(Cell::get)
}

/// Runs what draws, on a thread that catches its panics itself ([`panic_is_the_loss`]).
pub fn drawing<R>(draw: impl FnOnce() -> R) -> R {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            CAUGHT.with(|caught| caught.set(self.0));
        }
    }
    let _before = Before(CAUGHT.with(|caught| caught.replace(true)));
    draw()
}

/// What `draw` gives, or `None` with the device lost, before or meanwhile. What it was drawing
/// with is then half done, and goes with the device.
pub fn unless_lost<R>(draw: impl FnOnce() -> R) -> Option<R> {
    if device_lost() {
        return None;
    }
    match catch_unwind(AssertUnwindSafe(|| drawing(draw))) {
        Ok(drawn) => Some(drawn),
        Err(_) if device_lost() => None,
        Err(panic) => resume_unwind(panic),
    }
}
