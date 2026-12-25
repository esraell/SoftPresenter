//! What gives way as the operator's window gets small, in one place.
//!
//! The layout is made for a window of at least 1100 × 700 points
//! ([`crate::interface_size::HOME_LEAST`]). Everything here depends on the window's size (and
//! the right column's least width on the language in use), never on what is in it or on
//! screen, so nothing moves under the pointer but when the window itself is resized, and then
//! by degrees. In this order:
//!
//! 1. **A window under the least layout is drawn smaller**, in steps of 5%, down to 90%
//!    (`interface_size::automatic`): the whole layout, as at any other size, a little smaller.
//!    Only while Interface size is Automatic: a size chosen on purpose stays what it is. The
//!    names on the keys that must stay (the layer keys, the tool tabs' keys, the notices' key
//!    and the screens' keys) are not made smaller with the rest under 10 of the screen's
//!    points, nor under what they are at 100% ([`key_text`]).
//! 2. **The right column scrolls as one page** ([`RightPage`]) where it is too low for everything
//!    in it: the preview, its readout and rows, the layer keys, Clear All, the tab keys and the
//!    open tab. Nothing in it gets lower for want of height. Clear All never leaves the column: it
//!    stands at the foot until its own place comes into sight, and stops at the top with the tab
//!    keys under it, and from there on only the open tab's list goes on.
//! 3. **The window is held to 950 × 540 points** (`interface_size::HOME_SMALLEST_WINDOW`: the
//!    least such layout, 1056 × 600, at 90%), as it is made and while its edge is dragged. A
//!    display with less room than that (1920 × 1080 at 200%) holds a smaller window.
//!
//! In a middle column of any height the media section shows as many rows as leave the slides
//! their room (`studio::media_rows_that_fit`), and the top bar's name, then its search, give
//! way to its keys (`studio::toolbar`).
//!
//! **The right column is only as wide as what stands in it needs** ([`right_width`]): the
//! smaller of its full width and a quarter of the layout's width, and never under the least width
//! its words need whole (`studio::right_least`: three layer keys in a row with their names at 10
//! points or more, the preview's head line and the tool tabs' keys, measured in the language
//! in use). The middle column has all the rest, and is always the wider of the two. The preview's
//! picture fills the column's width ([`picture`]), at any height of the window. The Edit view's
//! right column keeps its full width: its fields are made for it.
//!
//! **In a small window the right column has a narrow form** ([`is_small`]): the layer keys two in a
//! row, in three rows, as tall as in any other window; the preview's head with its switch alone,
//! and what it said at its right in the readout; the readout's lines under one another, each as
//! wide as the column. Its least width is then about the left column's
//! (`studio::right_least_narrow`), and it takes a fifth of the layout at most. The owner chose it
//! on 24 Dec, from pictures. What stands in the column fits that width in its own way, by the
//! width alone: a card whose keys leave its name too little room has the name on a line over them
//! (`live_tabs::name_line`), the video's box has its captions over its keys
//! (`studio::video_controls`), and the audio player's keys share the row there is.
//!
//! **The box under the preview's video opens at its full height, and the preview and the video's
//! bar don't move for it** (the owner, 25 Dec: "keep the preview screen as is"): what is under it
//! moves down. As the keys move, a click for a moment still means what stood under the pointer
//! before (`studio::keys_moved_catch`).
//!
//! The widths here follow the window's size, the language, and whether more than two screens are
//! set up (the preview's head then has a key more); never what is on screen, and never whether
//! VoxLive's tab is there: its key takes a row of its own under the others.

/// How tall the preview's picture is where the column has room.
pub const PICTURE: f32 = 180.0;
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

/// How tall a layer key is in the right column, and Clear All, in every window.
pub const LAYER_KEY: f32 = 44.0;
pub const CLEAR_ALL: f32 = 50.0;
/// The room there over the first row of layer keys, between two rows, over Clear All, and between
/// Clear All and the tab keys.
const OVER_KEYS: f32 = 12.0;
pub const BETWEEN_KEYS: f32 = 10.0;
const OVER_CLEAR: f32 = 13.0;
pub const OVER_TABS: f32 = 18.0;

/// Where the parts of the right column's page begin, in points from the page's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RightPage {
    /// The box that hangs from the video's bar, when it is open.
    pub open_box: f32,
    /// The first row of layer keys.
    pub keys: f32,
    /// Clear All's own place.
    pub clear: f32,
    /// The tools: the tab keys, and the open tab under them.
    pub tools: f32,
}

impl RightPage {
    /// The page whose preview block is `block` tall, with an open box of `fold` hanging from it, and
    /// `rows` rows of layer keys.
    pub fn new(block: f32, fold: f32, rows: usize) -> Self {
        let rows = rows as f32;
        // (The bar ends as far over the block's foot as the block begins under the page's top.)
        let keys = RIGHT_INSET + block + fold + OVER_KEYS;
        let clear = keys + rows * LAYER_KEY + (rows - 1.0) * BETWEEN_KEYS + OVER_CLEAR;
        Self { open_box: block, keys, clear, tools: clear + CLEAR_ALL + OVER_TABS }
    }

    /// How far the page is scrolled as Clear All stops at the top: what it is scrolled past that
    /// is the open tab's list alone.
    pub fn stops_at(&self) -> f32 {
        self.clear - RIGHT_INSET
    }

    /// Where Clear All stands, from the top of a column `column` tall whose page is scrolled this
    /// far: in its own place, but at the column's foot while that is under it, and at its top once
    /// that is over it.
    pub fn clear_stands(&self, scrolled: f32, column: f32) -> f32 {
        (self.clear - scrolled).min(column - RIGHT_INSET - CLEAR_ALL).max(RIGHT_INSET)
    }
}

/// How much of the layout's width the right column takes at most in its narrow form.
pub const RIGHT_SHARE_NARROW: f32 = 0.2;

/// Whether a window of `window` points, as the screen counts them (not as it is laid out), is
/// a small one: under the least layout in either direction, where Automatic draws it smaller.
/// The right column may take its narrow form there.
pub fn small(window: egui::Vec2) -> bool {
    let least = crate::interface_size::HOME_LEAST;
    window.x < least.x || window.y < least.y
}

/// [`small`] for a window that was one, or not, until its size changed (`None` the first time):
/// it stays what it was while a window a little larger or smaller would be that
/// ([`crate::interface_size::SLACK`], as the factor keeps), so an edge dragged about 1100 or 700
/// points doesn't change the form at every point.
pub fn small_kept(window: egui::Vec2, was: Option<bool>) -> bool {
    use crate::interface_size::SLACK;
    match was {
        Some(was) if small(window * (1.0 - SLACK)) == was || small(window * (1.0 + SLACK)) == was => was,
        _ => small(window),
    }
}

/// Whether the home window is a small one now ([`small_kept`], with what it was kept in `ctx`).
/// Asked twice in a frame, it says the same.
pub fn is_small(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("home window is small");
    let was = ctx.data(|data| data.get_temp::<bool>(id));
    let now = small_kept(ctx.content_rect().size() * ctx.zoom_factor(), was);
    if was != Some(now) {
        ctx.data_mut(|data| data.insert_temp(id, now));
    }
    now
}

/// How much of the layout's width the right column takes at most.
pub const RIGHT_SHARE: f32 = 0.25;
/// What stands left and right of the preview's picture together where it fills its column: the
/// column's own inset and the preview block's, 10 points each, on both sides.
pub const ROUND_PICTURE: f32 = 2.0 * RIGHT_INSET + 20.0;
/// How wide the right column is in a layout `layout_wide` points wide: at most a quarter of the
/// layout and at most `full` (the usual width, which the picture fills at its full height,
/// [`PICTURE`]), and never under `least`, what the words in the column need. It follows the
/// window's width by degrees, and its height not at all.
///
/// Whatever its words need, it is never as wide as the middle column: `others` is what the
/// left column and the room between and round the three take of the layout, and the right
/// column has less than half of the rest. That holds it under `least` only in a window
/// narrower than the least the app keeps its window at ([`crate::interface_size`]), and only
/// in a language whose words are long; the names then show their short forms, and the words
/// at the right of the preview's head are cut short.
///
/// `share` is how much of the layout it takes at most: [`RIGHT_SHARE`], or
/// [`RIGHT_SHARE_NARROW`] in its narrow form.
pub fn right_width(layout_wide: f32, least: f32, full: f32, others: f32, share: f32) -> f32 {
    let wanted = (layout_wide * share).min(full).max(least.min(full));
    wanted.min((layout_wide - others) / 2.0 - 1.0)
}

/// How tall the preview's picture is in a right column `width` points wide: it fills the
/// column's width.
pub fn picture(width: f32) -> f32 {
    ((width - ROUND_PICTURE) * 9.0 / 16.0).min(PICTURE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preview block with its picture whole, as `studio` has it (`PREVIEW_HEIGHT` and the
    /// line under the readout).
    const BLOCK: f32 = 367.0;

    /// Clear All stands whole inside a column of any height, however far its page is scrolled and
    /// whether the box is open: at the foot, then in its own place, then at the top, moving with
    /// the page, never faster.
    #[test]
    fn clear_all_never_leaves_the_column() {
        for (rows, fold) in [(2, 0.0), (2, 236.0), (3, 0.0), (3, 236.0)] {
            let page = RightPage::new(BLOCK, fold, rows);
            assert!(page.keys < page.clear && page.clear < page.tools);
            for column in (300..=1100).step_by(7) {
                let column = column as f32;
                let mut last = page.clear_stands(0.0, column);
                for scrolled in 0..1200 {
                    let stands = page.clear_stands(scrolled as f32, column);
                    let what = format!("{rows} rows, {fold}, a column of {column}, scrolled {scrolled}: {stands}");
                    assert!(stands >= RIGHT_INSET && stands + CLEAR_ALL <= column - RIGHT_INSET, "{what}");
                    assert!((0.0..=1.0).contains(&(last - stands)), "{what}, {last} before");
                    let own = page.clear - scrolled as f32;
                    let at_an_end = stands == RIGHT_INSET || stands == column - RIGHT_INSET - CLEAR_ALL;
                    assert!(stands == own || at_an_end, "{what}, its own place at {own}");
                    assert_eq!(stands == RIGHT_INSET, scrolled as f32 >= page.stops_at(), "{what}");
                    last = stands;
                }
            }
        }
    }

    /// The usual width of the right column, and a least width as the names may make it.
    const FULL: f32 = 360.0;
    const LEAST: f32 = 300.0;
    /// What the left column and the room between and round the three columns take.
    const OTHERS: f32 = 284.0;

    #[test]
    fn the_right_column_is_as_wide_as_what_is_in_it_needs() {
        let right = |wide: f32| right_width(wide, LEAST, FULL, OTHERS, RIGHT_SHARE);
        // A large window: the usual width, and the picture whole.
        assert_eq!((right(1600.0), picture(FULL)), (FULL, PICTURE));
        let mut last = right(800.0);
        for wide in 800..=2000 {
            let width = right(wide as f32);
            let what = format!("{wide}: {width}");
            // Never over a quarter of the layout, never over the usual width, never under the least.
            // (A window under 885 wide has no room for the least beside a wider middle.)
            let held = (wide as f32 - OTHERS) / 2.0 - 1.0 < LEAST;
            assert!((held || width >= LEAST - 0.01) && width <= FULL + 0.01, "{what}");
            assert!(width <= (wide as f32 * RIGHT_SHARE).max(LEAST) + 0.01, "{what}");
            // The middle column is wider than the right one in every layout.
            assert!(wide as f32 - OTHERS - width > width, "{what}");
            // By degrees: a point of the window's width never moves the column's edge by more
            // than half a point.
            assert!((width - last).abs() <= 0.51, "{what}, {last} before");
            last = width;
        }
    }

    #[test]
    fn a_drag_held_at_the_edge_of_a_small_window_keeps_the_form_it_has() {
        for at in [|by: f32| egui::vec2(1100.0 + by, 900.0), |by: f32| egui::vec2(1400.0, 700.0 + by)] {
            for start in [40.0, -40.0] {
                let first = small_kept(at(start), None);
                assert_eq!(first, start < 0.0);
                let mut form = first;
                for by in [1.0, -1.0, 2.0, -3.0, 5.0, -5.0, 0.0] {
                    form = small_kept(at(by), Some(form));
                    assert_eq!(form, first, "from {start}, at {by}");
                }
                assert_eq!(small_kept(at(-start), Some(form)), !first, "past it, from {start}");
            }
        }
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
