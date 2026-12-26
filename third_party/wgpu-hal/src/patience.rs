//! SoftPresenter: how long this thread waits for a surface's next picture.
//!
//! wgpu-core asks every surface with a fixed second (`FRAME_TIMEOUT_MS`), and nothing above it
//! can ask for less. A window drawn on the thread that also takes the keys then keeps them for up
//! to that second. Asking on another thread is no way out on Windows (see SoftPresenter's
//! `surface_setup.rs`), so the thread that asks says here how long it can wait. Only that
//! thread's askings change, and only inside [`with`].

use core::{cell::Cell, time::Duration};
use std::{sync::OnceLock, time::Instant};

/// How long a thread waits for a surface's next picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Patience {
    /// The longest wait, in place of the caller's when that is longer.
    pub most: Duration,
    /// What DirectX 12 does when the wait runs out. The published layer goes on and gives the
    /// next picture all the same: `true` is that. `false` gives up with
    /// [`SurfaceError::Timeout`](crate::SurfaceError::Timeout), with nothing taken, so the same
    /// picture can be asked for again. Vulkan always does the second.
    pub go_on: bool,
}

std::thread_local! {
    static PATIENCE: Cell<Option<Patience>> = const { Cell::new(None) };
}

/// Runs `ask` with every surface this thread asks for a picture meanwhile waited for with this
/// patience.
pub fn with<T>(patience: Patience, ask: impl FnOnce() -> T) -> T {
    /// Puts back what was there, also when `ask` panics.
    struct Before(Option<Patience>);
    impl Drop for Before {
        fn drop(&mut self) {
            let _ = PATIENCE.try_with(|now| now.set(self.0));
        }
    }
    let _before = Before(PATIENCE.with(|now| now.replace(Some(patience))));
    ask()
}

/// The wait for an asking whose caller allows `timeout`, and whether to go on when it runs out.
pub(crate) fn wait_for(timeout: Option<Duration>) -> (Option<Duration>, bool) {
    match PATIENCE.try_with(Cell::get).ok().flatten() {
        Some(Patience { most, go_on }) => (Some(timeout.map_or(most, |timeout| timeout.min(most))), go_on),
        None => (timeout, true),
    }
}

std::thread_local! {
    static LATE: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// A testing aid: the next picture this thread takes from a surface is ready only this long after
/// the window system gave it, as when the GPU is held up. On Windows, through Vulkan (the picture
/// is taken, its fence hasn't come) and DirectX 12 (the wait for it hasn't ended).
pub fn next_picture_late(late: Duration) {
    let _ = LATE.try_with(|next| next.set(late));
}

/// When the picture asked for now is ready, if it is to be late (`next_picture_late`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn late_picture() -> Option<Instant> {
    let late = LATE.try_with(|next| next.replace(Duration::ZERO)).ok()?;
    (!late.is_zero()).then(|| Instant::now() + late)
}

/// Waits for a picture that is late, `most` at most, and says what is left of that; `None` if the
/// picture is not ready by then.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn wait_for_late(ready: Option<Instant>, most: Option<Duration>) -> Option<Option<Duration>> {
    let Some(ready) = ready else {
        return Some(most);
    };
    let left = ready.saturating_duration_since(Instant::now());
    if most.is_some_and(|most| left > most) {
        std::thread::sleep(most.unwrap_or_default());
        return None;
    }
    std::thread::sleep(left);
    Some(most.map(|most| most.saturating_sub(left)))
}

static LEFT_BEHIND: OnceLock<fn()> = OnceLock::new();

/// Has `told` called when a window's surface was let go while the window system still had not
/// given the picture taken from it, so that nothing of it could be destroyed. Only the first call
/// counts.
pub fn tell_left_behind(told: fn()) {
    let _ = LEFT_BEHIND.set(told);
}

#[cfg_attr(not(vulkan), allow(dead_code))]
pub(crate) fn left_behind() {
    log::warn!("A surface was let go with a picture still to come: its swapchain is left as it is");
    if let Some(told) = LEFT_BEHIND.get() {
        told();
    }
}

static QUEUE_AT_WORK: OnceLock<fn(bool)> = OnceLock::new();

/// Has `told` called when DirectX 12's queue was still at work after the longest wait for it, as a
/// surface was let go (`true`: what it was drawn with is left as it is) or set up (`false`: it is
/// to be tried again). Only the first call counts.
pub fn tell_queue_at_work(told: fn(bool)) {
    let _ = QUEUE_AT_WORK.set(told);
}

#[cfg_attr(not(dx12), allow(dead_code))]
pub(crate) fn queue_at_work(let_go: bool) {
    log::warn!("The queue was still at work as a surface was let go ({let_go}) or set up");
    if let Some(told) = QUEUE_AT_WORK.get() {
        told(let_go);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threads_patience_shortens_its_waits_only_while_it_asks() {
        let second = Some(Duration::from_secs(1));
        let short = Patience { most: Duration::from_millis(50), go_on: false };
        assert_eq!(wait_for(second), (second, true));
        with(short, || {
            assert_eq!(wait_for(second), (Some(short.most), false));
            assert_eq!(wait_for(None), (Some(short.most), false));
            assert_eq!(wait_for(Some(Duration::ZERO)), (Some(Duration::ZERO), false));
            let other = std::thread::spawn(move || wait_for(second)).join().unwrap();
            assert_eq!(other, (second, true), "another thread waits as it did");
        });
        assert_eq!(wait_for(second), (second, true));
        assert!(std::panic::catch_unwind(|| with(short, || panic!("in the driver"))).is_err());
        assert_eq!(wait_for(second), (second, true), "put back after a panic too");
    }

    #[test]
    fn a_picture_made_late_is_waited_for_in_parts() {
        let ms = Duration::from_millis;
        assert_eq!(late_picture(), None);
        assert_eq!(wait_for_late(None, Some(ms(50))), Some(Some(ms(50))), "not late: nothing is waited for");
        next_picture_late(ms(60));
        let ready = late_picture();
        assert!(ready.is_some() && late_picture().is_none(), "one picture");
        assert_eq!(wait_for_late(ready, Some(ms(10))), None);
        assert_eq!(wait_for_late(ready, Some(Duration::ZERO)), None);
        let left = wait_for_late(ready, Some(ms(1000))).expect("ready by then").expect("a limit");
        assert!(left >= ms(900) && left <= ms(1000));
        assert!(ready.is_some_and(|ready| Instant::now() >= ready));
        next_picture_late(ms(1));
        assert_eq!(wait_for_late(late_picture(), None), Some(None));
    }
}
