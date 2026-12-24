//! What gives way as the operator's window gets small, in one place.
//!
//! The layout is made for a window of at least 1100 × 700 points
//! ([`crate::interface_size::HOME_LEAST`]). Everything here depends on the window's size alone,
//! never on what is in it or on screen, so nothing moves under the pointer but when the window
//! itself is resized, and then by degrees. In this order:
//!
//! 1. **A window under the least layout is drawn smaller**, in steps of 5%, down to 90%
//!    (`interface_size::automatic`): the whole layout, as at any other size, a little smaller.
//!    Only while Interface size is Automatic: a size chosen on purpose stays what it is. The
//!    names on the keys that must stay (the layer keys, the tool tabs' keys, the notices' key
//!    and the screens' keys) are not made smaller with the rest under 10 of the screen's
//!    points, nor under what they are at 100% ([`key_text`]).
//! 2. **The right column gives up height** ([`right_column`]) where the layout still has less
//!    than its least height (a laptop of 1920 × 1080 at 150% is laid out 667 points high at
//!    90%): the preview's picture first, down to 64 points; then the room under the preview's
//!    readout where a video's controls come (while a video is on they stand there all the
//!    same, in the readout's place); and only then the keys, which get lower and closer by
//!    degrees. The tool tabs keep their least room all the while, down to a layout 535 points
//!    high.
//! 3. **The window is held to 950 × 540 points** (`interface_size::HOME_SMALLEST_WINDOW`: the
//!    least such layout, 1056 × 600, at 90%), as it is made and while its edge is dragged.
//! 4. **A display with less room than that** (1920 × 1080 at 175% or 200%) holds a smaller
//!    window. 1920 × 1080 at 175% still has all of the above; at 200% (laid out 476 high) the
//!    open tool tab has no room, and its keys are whole. Lower still the tab keys are cut off.
//!    The slides, the layer keys, Clear All and the top bar's keys are the last to go: they
//!    are whole in a layout 395 points high.
//!
//! In a middle column of any height the media section shows as many rows as leave the slides
//! their room (`studio::media_rows_that_fit`), and the top bar's name, then its search, give
//! way to its keys (`studio::toolbar`).

use crate::studio::{VIDEO_ROOM, VIDEO_ROOM_ADDED};

/// The least room kept for what is under Clear All (the tool tabs and the open one's
/// contents). In a window too short for it the keys over it and the preview's picture give up
/// height, so the tab keys move up; this depends only on the window's height, never on what is
/// on screen. Two rows of tab keys, their spacing and the gap before the page take 77 points,
/// leaving 101 for the page; the room kept for the video's rows ([`VIDEO_ROOM_ADDED`]) then
/// comes out of the page, never out of the picture.
pub const LEAST_BODY: f32 = 178.0;
/// How tall the preview's picture is where the column has room.
pub const PICTURE: f32 = 180.0;
/// The least height of the preview's picture: it gives way before any key does (the owner's
/// session, 23 Dec: "the preview gets smaller first, never the keys").
pub const LEAST_PICTURE: f32 = 64.0;
/// A window less tall than this is a short one: the right column's keys are less tall in it.
pub const SHORT_WINDOW: f32 = 780.0;
/// How far in from the right column's panel what is in it stands, on every side.
pub const RIGHT_INSET: f32 = 10.0;
/// The least size, in the screen's own points, of the names on the keys that must stay
/// readable in a window drawn smaller: the tool tabs' keys, the layer keys and the top bar's.
pub const LEAST_KEY_TEXT: f32 = 10.0;

/// The size to set a key's name at so that a window drawn smaller (a factor under 1) still
/// shows it at [`LEAST_KEY_TEXT`] of the screen's points or more, or at the `size` it has at
/// 100% where that is less; its usual `size` at 100% and over, where nothing changes.
pub fn key_text(ctx: &egui::Context, size: f32) -> f32 {
    let zoom = ctx.zoom_factor();
    if zoom < 1.0 { size.max(size.min(LEAST_KEY_TEXT) / zoom) } else { size }
}

/// The heights of the right column's fixed part, top down: the preview block, the two rows of
/// layer keys, Clear All, and what is left under it for the tool tabs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RightColumn {
    /// How much height the preview's picture gives up.
    pub picture_less: f32,
    /// How much of the room under the preview's readout, where a video's two rows come, is
    /// given up (`studio::preview_block` says where the rows stand then).
    pub rows_less: f32,
    /// The room over the first row of layer keys, between the two rows, and over Clear All.
    pub over_keys: f32,
    pub between_keys: f32,
    pub over_clear: f32,
    /// How tall a layer key is, and Clear All.
    pub key: f32,
    pub clear: f32,
    /// The room between Clear All and the tab keys.
    pub over_tabs: f32,
    /// The room under that for the tool tabs.
    pub body: f32,
}

/// What the keys and the room round them give up, at most, in a window lower than the least
/// layout: each layer key and Clear All 6 points (36 to 30, 40 to 34), and the four gaps 4, 4,
/// 5 and 4.
const KEYS_LESS: f32 = 35.0;

/// How the right column's fixed part is laid out in a window `window_tall` points high (as
/// laid out) whose right column is `column_tall` high, the preview block being `block` tall
/// with its picture whole. By height alone: a tall window has its keys at their full height;
/// a short one has them less tall, and its picture gives up what the tools' least room needs,
/// down to [`LEAST_PICTURE`], which is enough in any window of the least layout or more. In a
/// window so low that it is not, the preview block gives up the room under its readout that is
/// empty but while a video is on (all of the preview before any key: the owner's session, 23
/// Dec); then the keys and the room round them give up [`KEYS_LESS`] by degrees; and only then
/// have the tools less than their least room.
pub fn right_column(window_tall: f32, column_tall: f32, block: f32) -> RightColumn {
    let (key, clear, over_tabs) = if window_tall >= SHORT_WINDOW { (44.0, 50.0, 18.0) } else { (36.0, 40.0, 12.0) };
    let (over_keys, between_keys, over_clear) = (12.0, 10.0, 13.0);
    let fixed = RIGHT_INSET + block + over_keys + key + between_keys + key + over_clear + clear + over_tabs;
    let body_room = column_tall - RIGHT_INSET - fixed;
    // What the tools' least room lacks with everything whole. The picture gives it up first
    // (the height it would give without the video's rows: their room comes out of the page
    // under the tab keys), then the rows' room, then the keys.
    let lacks = (LEAST_BODY - (body_room + VIDEO_ROOM_ADDED)).max(0.0);
    let picture_less = lacks.min(PICTURE - LEAST_PICTURE);
    let rows_less = (lacks - picture_less).min(VIDEO_ROOM);
    let keys_less = (lacks - picture_less - rows_less).min(KEYS_LESS);
    let part = keys_less / KEYS_LESS;
    RightColumn {
        picture_less,
        rows_less,
        over_keys: over_keys - 4.0 * part,
        between_keys: between_keys - 4.0 * part,
        over_clear: over_clear - 5.0 * part,
        key: key - 6.0 * part,
        clear: clear - 6.0 * part,
        over_tabs: over_tabs - 4.0 * part,
        body: body_room + picture_less + rows_less + keys_less,
    }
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
        assert_eq!((least.key, least.clear, least.over_keys, least.between_keys), (36.0, 40.0, 12.0, 10.0));
        assert!(least.picture_less > 0.0 && PICTURE - least.picture_less >= 112.0, "as it was: {least:?}");
        // From the least layout up the keys never give anything up, and the tools keep their
        // least room.
        for window in 700..=1400 {
            let form = at(window as f32);
            assert!(form.key >= 36.0 && form.over_clear == 13.0, "{window}");
            assert!(form.body + VIDEO_ROOM_ADDED >= LEAST_BODY - 0.01, "{window}: {form:?}");
        }
    }

    #[test]
    fn a_lower_window_gives_up_height_by_degrees_and_in_order() {
        let mut last = at(700.0);
        for window in (430..700).rev() {
            let form = at(window as f32);
            // By degrees: a point of height never moves a key by more than a point or two.
            assert!((last.key - form.key).abs() <= 1.0 && (last.picture_less - form.picture_less).abs() <= 1.01);
            assert!((last.rows_less - form.rows_less).abs() <= 1.01, "{window}");
            assert!((last.body - form.body).abs() <= 1.01, "{window}");
            // A key stays tall enough to press.
            assert!(form.key >= 30.0 - 0.01 && form.clear >= 34.0 - 0.01, "{window}: {form:?}");
            assert!(form.key >= crate::studio::LEAST_CLICK, "{window}");
            assert!(PICTURE - form.picture_less >= LEAST_PICTURE - 0.01, "{window}");
            // In order: the picture is at its least before the rows' room gives anything up, all
            // of that room is gone before a key is any lower, and the keys are at their lowest
            // before the tools have less than their least room.
            if form.rows_less > 0.0 {
                assert!(PICTURE - form.picture_less <= LEAST_PICTURE + 0.01, "{window}: {form:?}");
            }
            if form.key < 36.0 {
                assert!((form.rows_less - VIDEO_ROOM).abs() < 0.01, "{window}: {form:?}");
            }
            if form.body + VIDEO_ROOM_ADDED < LEAST_BODY - 0.01 {
                assert!((form.key - 30.0).abs() < 0.01, "{window}: {form:?}");
            }
            last = form;
        }
        // The tools keep their least room down to a layout 535 points high: the least window's
        // (600) and 1920 × 1080 at 175% (558) among them. A laptop of 1920 × 1080 at 150%, laid
        // out 667 high, has its keys as tall as ever and a smaller picture; the least window
        // has them as tall too, with some of the rows' room gone.
        for window in 535..700 {
            assert!(at(window as f32).body + VIDEO_ROOM_ADDED >= LEAST_BODY - 0.01, "{window}");
        }
        assert!(at(667.0).key == 36.0 && PICTURE - at(667.0).picture_less < 112.0, "{:?}", at(667.0));
        assert!(at(667.0).rows_less == 0.0 && at(600.0).rows_less > 0.0 && at(600.0).key == 36.0, "{:?}", at(600.0));
        assert!(at(535.0).key < 30.01, "{:?}", at(535.0));
        // 1920 × 1080 at 200% (476 high at 90%) has the tab keys whole (77 points); Clear All is
        // whole down to a layout 395 high.
        assert!(at(476.0).body >= 77.0, "{:?}", at(476.0));
        assert!(at(395.0).body >= 0.0, "{:?}", at(395.0));
    }

    #[test]
    fn a_key_name_is_at_least_ten_points_in_a_window_drawn_smaller() {
        let ctx = egui::Context::default();
        assert_eq!(key_text(&ctx, 10.0), 10.0);
        ctx.options_mut(|options| options.zoom_factor = 1.25);
        assert_eq!(key_text(&ctx, 10.0), 10.0, "larger: as it was");
        for zoom in [0.95, 0.9, 0.8] {
            ctx.options_mut(|options| options.zoom_factor = zoom);
            for size in [10.0, 11.0, 15.0] {
                let set = key_text(&ctx, size);
                assert!(set * zoom >= LEAST_KEY_TEXT - 0.001 && set >= size, "{size} at {zoom}: {set}");
            }
            // A name that is under 10 points at 100% (a long one set smaller to fit its key) is
            // as large on the screen as it is there.
            assert!((key_text(&ctx, 8.5) * zoom - 8.5).abs() < 0.001);
            assert_eq!(key_text(&ctx, 15.0), 15.0);
        }
    }
}
