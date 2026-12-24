//! What gives way as the operator's window gets small, in one place.
//!
//! The layout is made for a window of at least 1100 × 700 points
//! ([`crate::interface_size::HOME_LEAST`]). Everything here depends on the window's size alone,
//! never on what is in it or on screen, so nothing moves under the pointer but when the window
//! itself is resized. In this order:
//!
//! 1. **A window under the least layout draws everything smaller**, in steps of 5%, down to 80%
//!    (`interface_size::room`): the whole layout, as at any other size, a little smaller. A
//!    laptop of 1366 × 768 gets 90%, one of 1920 × 1080 at 150% gets 85%.
//! 2. **The window is held to 880 × 560 points**, the least layout at 80%
//!    (`interface_size::HOME_SMALLEST_WINDOW`), as it is made and while its edge is dragged.
//! 3. **A display with less room than that** (1920 × 1080 at 175% or 200%) holds a smaller
//!    window, laid out at 80% with less height than the least layout. There the right column
//!    gives up height ([`right_column`]): its keys are less tall and stand closer, then the
//!    preview's picture gets smaller, then the open tool tab loses height (it scrolls inside
//!    itself), and only then are the tab keys cut off. The slides, the layer keys, Clear All
//!    and the top bar's keys are the last to go: they are whole in a layout 460 points high,
//!    a window of 368.
//!
//! In a middle column of any height the media section shows as many rows as leave the slides
//! their room (`studio::media_rows_that_fit`), and the top bar's name, then its search, give
//! way to its keys (`studio::toolbar`).

/// The least room kept for what is under Clear All (the tool tabs and the open one's
/// contents). In a window too short for it the preview's picture gives up height, so the keys
/// under it move up; this depends only on the window's height, never on what is on screen. Two
/// rows of tab keys, their spacing and the gap before the page take 77 points, leaving 101 for
/// the page; the room kept for the video's rows ([`VIDEO_ROOM_ADDED`]) then comes out of the
/// page, never out of the picture.
pub const LEAST_BODY: f32 = 178.0;
use crate::studio::VIDEO_ROOM_ADDED;
/// How tall the preview's picture is where the column has room.
pub const PICTURE: f32 = 180.0;
/// The least height of the preview's picture in a short window, and in a low one.
pub const LEAST_PICTURE: f32 = 112.0;
pub const LEAST_PICTURE_LOW: f32 = 64.0;
/// A window less tall than this is a short one: the right column's keys are less tall in it.
pub const SHORT_WINDOW: f32 = 780.0;
/// How far in from the right column's panel what is in it stands, on every side.
pub const RIGHT_INSET: f32 = 10.0;

/// The heights of the right column's fixed part, top down: the preview block, the two rows of
/// layer keys, Clear All, and what is left under it for the tool tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RightColumn {
    /// How much height the preview's picture gives up.
    pub picture_less: f32,
    /// The room over the first row of layer keys, between the two rows, and over Clear All.
    pub over_keys: f32,
    pub between_keys: f32,
    pub over_clear: f32,
    /// How tall a layer key is, and Clear All.
    pub key: f32,
    pub clear: f32,
    /// The room between Clear All and the tab keys.
    pub over_tabs: f32,
    /// The room under that for the tool tabs, with the picture at its full height (it may be
    /// less than nothing: the picture then gives up `picture_less` of it).
    pub body_room: f32,
}

impl RightColumn {
    /// The room under Clear All for the tool tabs, the picture having given up what it does.
    pub fn body(&self) -> f32 {
        self.body_room + self.picture_less
    }
}

/// How the right column's fixed part is laid out in a window `window_tall` points high (as
/// laid out) whose right column is `column_tall` high, the preview block being `block` tall
/// with its picture whole. Three forms, by height alone: tall, short (the keys less tall),
/// and low (a display that can't hold the least window: the keys lower still and closer, and
/// the picture down to [`LEAST_PICTURE_LOW`]). The low form begins where the short one can no
/// longer keep the tools their least room, so no window of the least layout or more has it.
pub fn right_column(window_tall: f32, column_tall: f32, block: f32) -> RightColumn {
    let form =
        |over_keys: f32, between_keys: f32, over_clear: f32, key: f32, clear: f32, over_tabs: f32, least: f32| {
            let fixed = RIGHT_INSET + block + over_keys + key + between_keys + key + over_clear + clear + over_tabs;
            let body_room = column_tall - RIGHT_INSET - fixed;
            // The picture gives up the height it would without the video's rows: their room comes
            // out of the page under the tab keys.
            let picture_less = (LEAST_BODY - (body_room + VIDEO_ROOM_ADDED)).clamp(0.0, PICTURE - least);
            RightColumn { picture_less, over_keys, between_keys, over_clear, key, clear, over_tabs, body_room }
        };
    if window_tall >= SHORT_WINDOW {
        return form(12.0, 10.0, 13.0, 44.0, 50.0, 18.0, LEAST_PICTURE);
    }
    let short = form(12.0, 10.0, 13.0, 36.0, 40.0, 12.0, LEAST_PICTURE);
    if short.body() + VIDEO_ROOM_ADDED >= LEAST_BODY {
        return short;
    }
    form(8.0, 6.0, 8.0, 30.0, 34.0, 8.0, LEAST_PICTURE_LOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preview block with its picture whole, as `studio` has it (`PREVIEW_HEIGHT` and the
    /// line under the readout).
    const BLOCK: f32 = 367.0;
    /// The top bar and the room under the columns: what a window's height has over its columns'.
    const ROUND: f32 = 62.0;

    fn at(window: f32) -> RightColumn {
        right_column(window, window - ROUND, BLOCK)
    }

    #[test]
    fn a_window_of_the_least_layout_or_more_keeps_the_forms_it_had() {
        // Tall: the keys at their full height, the picture whole.
        let tall = at(900.0);
        assert_eq!((tall.key, tall.clear, tall.over_tabs, tall.picture_less), (44.0, 50.0, 18.0, 0.0));
        // Short: the keys less tall, and the picture giving up what the tools need.
        let short = at(760.0);
        assert_eq!((short.key, short.clear, short.over_tabs, short.picture_less), (36.0, 40.0, 12.0, 0.0));
        let least = at(700.0);
        assert_eq!((least.key, least.clear), (36.0, 40.0));
        assert!(least.picture_less > 0.0 && least.picture_less <= PICTURE - LEAST_PICTURE);
        // From the least layout up, never the low form: the tools keep their least room.
        for window in 700..=1400 {
            let form = at(window as f32);
            assert!(form.key >= 36.0, "{window}");
            assert!(form.body() + VIDEO_ROOM_ADDED >= LEAST_BODY - 0.01, "{window}: {form:?}");
        }
    }

    #[test]
    fn a_low_window_gives_up_height_in_order_and_keeps_its_keys_whole() {
        let mut last: Option<RightColumn> = None;
        for window in (430..700).rev() {
            let form = at(window as f32);
            // A key stays tall enough to press, and nothing has less than no room.
            assert!(form.key >= crate::studio::LEAST_CLICK && form.clear >= form.key, "{window}");
            assert!(PICTURE - form.picture_less >= LEAST_PICTURE_LOW - 0.01, "{window}");
            // The picture is at its least before the tools have less than their least room.
            if form.body() + VIDEO_ROOM_ADDED < LEAST_BODY - 0.01 {
                assert!(form.key == 30.0 && (PICTURE - form.picture_less - LEAST_PICTURE_LOW).abs() < 0.01, "{window}");
            }
            // Lower never gives the tools more room.
            if let Some(last) = last.filter(|last| last.key == form.key) {
                assert!(form.body() <= last.body() + 0.01, "{window}");
            }
            last = Some(form);
        }
        // The displays that hold less than the least window, laid out at 80%: 1920 × 1080 at
        // 175% (627 points high) keeps the tools their least room; at 200% (535) the tab keys
        // are still whole, and Clear All with them.
        assert!(at(627.0).body() + VIDEO_ROOM_ADDED >= LEAST_BODY - 0.01);
        assert!(at(535.0).body() >= 77.0, "{:?}", at(535.0));
        assert!(at(460.0).body() >= 0.0, "Clear All is whole: {:?}", at(460.0));
    }
}
