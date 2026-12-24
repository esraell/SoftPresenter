//! A copy that runs its screens only (`softpresenter --screens-only`): SoftPresenter on a box
//! behind a room's TVs (SoftPresenter Room), run from a phone through Remote Control or from the
//! command line, with nobody at the box.
//!
//! - **No operator's window at all.** Under a kiosk compositor (cage) only the newest window is
//!   seen, and a window behind it is never told it may draw again. With the operator's window
//!   behind the screen's, its next picture waited for that for ever, on the thread that runs the
//!   app: on a Pi 5 the copy stood still 0.6 s after it started, every command unanswered. Only
//!   the screens' windows open.
//! - **The box's displays are the screens.** No display is kept for an operator: the only
//!   display and the main one are filled too, and a screen left to choose for itself (a fresh
//!   copy's) fills the first display (`displays::NO_OPERATOR`). A TV swapped for another is
//!   filled by the screen of the one that went, and each further TV gets a screen of its own with
//!   the same picture (`screens::fill_a_room`), so nobody sets anything up.
//! - **Remote Control is on from the first start**, with no password, so the waiting screen has the
//!   code to join by (`remote::Remote::wanted_on`); switched off, it stays off.
//! - **The computer is kept awake** while it runs, its TV on or off (`keep_awake::wanted`).
//! - **Nothing is painted for the window:** no Program preview, slide or theme thumbnails or
//!   media strip (a slide's picture a phone page asks for still is). The phone pages' live
//!   preview is the audience window's own picture, copied small as each is painted
//!   (`Output::copy_preview_from`), never painted a second time.
//! - **No pointer and no X** on the screens' windows, whatever they fill.
//! - **Everything else goes on:** the control socket, Remote Control, timers, video, sound and
//!   `status`. What a drawing of the window would have done (a command's change to the screens,
//!   the screens' list brought in line) is done when the loop is next about to wait
//!   (`App::windowless_pass`).

use std::sync::OnceLock;

static ON: OnceLock<bool> = OnceLock::new();

/// Notes, as the app starts, whether this copy runs its screens only.
pub fn set(on: bool) {
    let _ = ON.set(on);
}

/// Whether this copy runs its screens only (see the module's notes).
pub fn on() -> bool {
    ON.get().copied().unwrap_or(false)
}
