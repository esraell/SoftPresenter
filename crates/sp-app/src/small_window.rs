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
//!
//! **The right column is only as wide as what stands in it needs** ([`right_width`]): the
//! smallest of its full width, a quarter of the layout's width, and the width its preview's
//! picture fills at the height the column has for it; and never under the least width its
//! words need whole (`studio::right_least`: three layer keys in a row with their names at 10
//! points or more, the preview's head line and the tool tabs' keys, measured in the language
//! in use). The middle column has all the rest, and is always the wider of the two. In a column narrower than the usual one the picture fills its
//! width, and the block is as much lower ([`preview`]); where the picture is too low to fill
//! even the least width, it stands in the middle of it. The readout stays under the picture:
//! the room there is the one a video's two rows take in a low window, so beside the picture it
//! would leave that room empty. The Edit view's right column keeps its full width: its fields
//! are made for it.
//!
//! **In a small window the right column has a narrow form** ([`narrow_column`], where the
//! column is high enough for it): the layer keys two in a row, in three lower rows, Clear All
//! lower too; the preview's head with its switch alone, and what it said at its right in the
//! readout; the readout's lines under one another, each as wide as the column. Its least width
//! is then about the left column's (`studio::right_least_narrow`), and it takes a fifth of the
//! layout at most. The owner chose it on 24 Dec, from pictures. What stands in the column fits
//! that width in its own way, by the width alone: a card whose keys leave its name too little
//! room has the name on a line over them (`live_tabs::name_line`), a row of the video's box
//! takes another form where its keys need it (`studio::video_box_form`), and the audio player's
//! keys share the row there is.
//!
//! **Clear All and the layer keys are in sight with the box under the preview's video open too**
//! ([`with_box`]), without scrolling, in any window. In one smaller than 1440 × 900 as it is laid
//! out, the preview's picture gives the box its height first, down to its least; then the tools
//! under Clear All, down to their tab keys; and what the box still lacks it scrolls inside
//! itself, its JUMP keys on top. The keys move down only by what the picture couldn't give. As
//! they move, a click for a moment still means what stood under the pointer before
//! (`studio::keys_moved_catch`).
//!
//! The widths and heights here follow the window's size, the language, and whether more than two
//! screens are set up (the preview's head then has a key more); never what is on screen, and
//! never whether VoxLive's tab is there: its key takes a row of its own under the others.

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
    /// How many layer keys stand in a row: three (two rows), or two (three rows) in the narrow
    /// form ([`narrow_column`]).
    pub keys_in_a_row: usize,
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
        keys_in_a_row: 3,
    }
}

/// The narrow form's keys: a layer key and Clear All, lower than in any other window, so the
/// third row of layer keys costs little; and the room over the first row, between two rows,
/// over Clear All and over the tab keys.
pub const NARROW_KEY: f32 = 30.0;
pub const NARROW_CLEAR: f32 = 36.0;
const NARROW_OVER: f32 = 10.0;
const NARROW_BETWEEN: f32 = 6.0;
/// The least room the tools have in the narrow form: their two rows of tab keys.
pub const NARROW_LEAST_BODY: f32 = 77.0;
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

/// The right column's narrow form in a small window, for a column `column_tall` high whose
/// preview block is `block` tall with its picture whole: the six layer keys two in a row, in
/// three rows of [`NARROW_KEY`], Clear All [`NARROW_CLEAR`] high, and the preview block
/// without the room for a video's two rows (they stand in the readout's place while a video is
/// on, as in any low window). The picture gives up what the tools' least room needs, down to
/// [`LEAST_PICTURE`]; then the tools have less, down to their tab keys
/// ([`NARROW_LEAST_BODY`]). In a column too low for that there is no narrow form (`None`): it
/// has the form of [`right_column`], three keys in a row.
pub fn narrow_column(column_tall: f32, block: f32) -> Option<RightColumn> {
    let (key, clear) = (NARROW_KEY, NARROW_CLEAR);
    let keys = 3.0 * key + 2.0 * NARROW_BETWEEN;
    let fixed = RIGHT_INSET + (block - VIDEO_ROOM) + NARROW_OVER + keys + NARROW_OVER + clear + NARROW_OVER;
    let body_room = column_tall - RIGHT_INSET - fixed;
    let lacks = (LEAST_BODY - (body_room + VIDEO_ROOM_ADDED)).max(0.0);
    let picture_less = lacks.min(PICTURE - LEAST_PICTURE);
    let body = body_room + picture_less;
    (body >= NARROW_LEAST_BODY).then_some(RightColumn {
        picture_less,
        rows_less: VIDEO_ROOM,
        over_keys: NARROW_OVER,
        between_keys: NARROW_BETWEEN,
        over_clear: NARROW_OVER,
        key,
        clear,
        over_tabs: NARROW_OVER,
        body,
        keys_in_a_row: 2,
    })
}

/// How much of the layout's width the right column takes at most.
pub const RIGHT_SHARE: f32 = 0.25;
/// What stands left and right of the preview's picture together where it fills its column: the
/// column's own inset and the preview block's, 10 points each, on both sides.
pub const ROUND_PICTURE: f32 = 2.0 * RIGHT_INSET + 20.0;
/// How wide the right column is in a layout `layout_wide` points wide whose preview's picture
/// has `picture_tall` points of height ([`PICTURE`] less what [`right_column`] takes): the
/// width the picture fills at that height, at most a quarter of the layout and at most `full`
/// (the usual width), and never under `least`, what the words in the column need. Each part
/// follows the window's size by degrees, so the width does too.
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
pub fn right_width(layout_wide: f32, picture_tall: f32, least: f32, full: f32, others: f32, share: f32) -> f32 {
    let filled = picture_tall * 16.0 / 9.0 + ROUND_PICTURE;
    let wanted = filled.min(layout_wide * share).min(full).max(least.min(full));
    wanted.min((layout_wide - others) / 2.0 - 1.0)
}

/// How the preview block stands in a right column `width` points wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewForm {
    /// How tall the picture is.
    pub picture: f32,
    /// How much lower the block is than [`right_column`] left it (`block` less `picture_less`
    /// and `rows_less`); the tools under the keys have that much more room.
    pub less: f32,
}

/// The preview block of a right column `width` wide laid out as `form` says. Where the picture
/// fills the column's width within the height it has, it does, and the block is as much lower
/// as the picture needs less height. Where the column is held wider than that by its least
/// width, the picture keeps the height it has.
pub fn preview(width: f32, form: &RightColumn) -> PreviewForm {
    let has = PICTURE - form.picture_less;
    let fills = (width - ROUND_PICTURE) * 9.0 / 16.0;
    if fills <= has {
        PreviewForm { picture: fills, less: has - fills }
    } else {
        PreviewForm { picture: has, less: 0.0 }
    }
}

/// Whether the preview and the tools give way to the box under a video's (or a video input's)
/// row in this window: one smaller, as it is laid out, than the size the layout was drawn for.
/// In a larger one there is room for the box, and nothing else changes for it. (The size less
/// [`crate::interface_size::SLACK`], as the factor keeps: a window dragged to a size has the
/// same order as one opened at it.)
pub fn box_makes_way(ctx: &egui::Context) -> bool {
    use crate::interface_size::{BASE, SLACK};
    let (window, base) = (ctx.content_rect().size(), BASE * (1.0 - SLACK));
    window.x < base.x || window.y < base.y
}

/// How the column makes room for the open box ([`with_box`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxRoom {
    /// How much height the preview's picture gives up for it.
    pub picture_less: f32,
    /// The room the box has, what is under it in the preview's black too.
    pub fold: f32,
}

impl BoxRoom {
    /// How far the layer keys and Clear All move down when the box opens.
    #[cfg(test)]
    pub fn keys_move(&self) -> f32 {
        self.fold - self.picture_less
    }
}

/// The room for the open box, which `wants` so much, in a column whose picture is `picture` tall
/// and whose tools have `body` under Clear All while it is closed. The picture gives first, down
/// to [`LEAST_PICTURE`], so the keys under the block move as little as they can; then the tools,
/// down to their two rows of tab keys ([`NARROW_LEAST_BODY`]). The box has no more than that and
/// scrolls inside itself; only where that is less than `least`, its first row, do the tools give
/// more. It never has more than there is, so nothing over the tools leaves the column.
pub fn with_box(body: f32, picture: f32, wants: f32, least: f32) -> BoxRoom {
    let picture_less = (picture - LEAST_PICTURE).max(0.0).min(wants);
    let fold = wants.min(picture_less + (body - NARROW_LEAST_BODY).max(0.0)).max(least.min(wants));
    BoxRoom { picture_less, fold: fold.min(picture_less + body.max(0.0)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_box_takes_the_pictures_height_then_the_tools_and_then_scrolls() {
        // Room for all of it from the picture alone: the keys don't move.
        let small = with_box(200.0, 180.0, 100.0, 48.0);
        assert_eq!((small, small.keys_move()), (BoxRoom { picture_less: 100.0, fold: 100.0 }, 0.0));
        // The picture to its least, and the rest from the tools.
        assert_eq!(with_box(200.0, 114.0, 150.0, 48.0), BoxRoom { picture_less: 50.0, fold: 150.0 });
        // The tools down to their tab keys, and the box has no more.
        assert_eq!(with_box(143.0, 85.0, 241.0, 48.0), BoxRoom { picture_less: 21.0, fold: 87.0 });
        // Its first row at least, out of the tab keys' room.
        assert_eq!(with_box(84.0, 64.0, 226.0, 48.0), BoxRoom { picture_less: 0.0, fold: 48.0 });
        for body in -20..300 {
            for picture in [40.0, 64.0, 100.0, 180.0] {
                let room = with_box(body as f32, picture, 241.0, 48.0);
                assert!(room.fold >= 0.0 && room.fold <= 241.0 && room.picture_less >= 0.0, "{body}: {room:?}");
                assert!(room.keys_move() <= (body as f32).max(0.0), "{body}: {room:?}: Clear All stays in the column");
            }
        }
    }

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

    /// The usual width of the right column, and a least width as the names may make it.
    const FULL: f32 = 360.0;
    const LEAST: f32 = 300.0;
    /// What the left column and the room between and round the three columns take.
    const OTHERS: f32 = 284.0;

    /// The right column's width and its preview in a layout of `wide` by `tall`.
    fn right(wide: f32, tall: f32) -> (f32, PreviewForm, RightColumn) {
        let form = at(tall);
        let width = right_width(wide, PICTURE - form.picture_less, LEAST, FULL, OTHERS, RIGHT_SHARE);
        (width, preview(width, &form), form)
    }

    #[test]
    fn the_right_column_is_as_wide_as_what_is_in_it_needs() {
        // A large window: the usual width, the picture whole, the readout under it.
        let (width, shown, _) = right(1600.0, 1000.0);
        assert_eq!((width, shown), (FULL, PreviewForm { picture: PICTURE, less: 0.0 }));
        // Never over a quarter of the layout, never over the usual width, never under the least.
        for wide in (800..=2000).step_by(7) {
            for tall in (420..=1100).step_by(9) {
                let (width, shown, form) = right(wide as f32, tall as f32);
                let what = format!("{wide} x {tall}: {width} {shown:?}");
                // (A window under 885 wide has no room for the least beside a wider middle.)
                let held = (wide as f32 - OTHERS) / 2.0 - 1.0 < LEAST;
                assert!((held || width >= LEAST - 0.01) && width <= FULL + 0.01, "{what}");
                assert!(width <= (wide as f32 * RIGHT_SHARE).max(LEAST) + 0.01, "{what}");
                // The picture is never taller than the column has height for it, nor wider than
                // the column; where it does not fill the column's width the column is at its
                // least.
                let has = PICTURE - form.picture_less;
                let inner = width - ROUND_PICTURE;
                assert!(shown.picture <= has + 0.01 && shown.picture * 16.0 / 9.0 <= inner + 0.01, "{what}");
                assert!(shown.picture >= LEAST_PICTURE.min(inner * 9.0 / 16.0) - 0.01, "{what}");
                if shown.picture * 16.0 / 9.0 < inner - 0.5 {
                    assert!(held || (width - LEAST).abs() < 0.01, "{what}");
                }
                // The block is never taller for any of it, and the picture with what the block
                // is lower by is the height the column had for the picture.
                assert!(shown.less >= 0.0 && (shown.picture + shown.less - has).abs() < 0.01, "{what}");
                // The middle column is wider than the right one in every layout.
                assert!(wide as f32 - OTHERS - width > width, "{what}");
            }
        }
    }

    #[test]
    fn the_right_columns_width_follows_the_window_by_degrees() {
        // A point of the window's width or height never moves the column's edge by more than
        // two points (16/9 of what the picture gives up).
        for tall in [476.0, 558.0, 600.0, 667.0, 700.0, 768.0, 900.0] {
            let mut last = right(800.0, tall).0;
            for wide in 801..=1700 {
                let width = right(wide as f32, tall).0;
                // (A quarter of the layout's width; where the middle column holds it narrower,
                // half of what the window gains.)
                assert!((width - last).abs() <= 0.51, "{wide} x {tall}: {last} to {width}");
                last = width;
            }
        }
        for wide in [889.0, 1022.0, 1171.0, 1369.0, 1600.0] {
            // (Up to where the keys are at their full height, [`SHORT_WINDOW`]: there the keys
            // grow by a step, and the picture gives up a few points for them.)
            let mut last = right(wide, 420.0).0;
            for tall in 421..SHORT_WINDOW as usize {
                let width = right(wide, tall as f32).0;
                assert!((width - last).abs() <= 1.01 * 16.0 / 9.0, "{wide} x {tall}: {last} to {width}");
                last = width;
            }
        }
        // The windows the owner looked at (as they are laid out at 90%): narrower than it was.
        for (wide, tall) in [(889.0, 533.0), (1022.0, 476.0), (1057.0, 600.0), (1171.0, 558.0), (1369.0, 667.0)] {
            assert!(right(wide, tall).0 < FULL - 15.0, "{wide} x {tall}: {}", right(wide, tall).0);
        }
    }

    #[test]
    fn the_narrow_form_has_every_key_and_the_tab_keys_or_is_not_taken() {
        // A column too low for three rows of keys over the tab keys has the other form.
        assert!(narrow_column(414.0, BLOCK).is_none(), "920 × 428: three in a row");
        let mut last: Option<RightColumn> = None;
        for column in 300..=1100 {
            let Some(form) = narrow_column(column as f32, BLOCK) else {
                assert!(last.is_none(), "{column}: once it stands, it stands in every higher column");
                continue;
            };
            assert_eq!((form.keys_in_a_row, form.key, form.clear), (2, NARROW_KEY, NARROW_CLEAR));
            assert!(form.key >= crate::studio::LEAST_CLICK, "a key stays tall enough to press");
            assert!(form.body >= NARROW_LEAST_BODY && PICTURE - form.picture_less >= LEAST_PICTURE - 0.01, "{form:?}");
            // The picture is at its least before the tools have less than their least room.
            if form.body + VIDEO_ROOM_ADDED < LEAST_BODY - 0.01 {
                assert!(PICTURE - form.picture_less <= LEAST_PICTURE + 0.01, "{column}: {form:?}");
            }
            // All of it is as tall as the column, and it changes by degrees.
            let fixed = RIGHT_INSET
                + (BLOCK - form.picture_less - form.rows_less)
                + form.over_keys
                + 3.0 * form.key
                + 2.0 * form.between_keys
                + form.over_clear
                + form.clear
                + form.over_tabs;
            assert!((fixed + form.body + RIGHT_INSET - column as f32).abs() < 0.01, "{column}: {form:?}");
            if let Some(last) = last {
                assert!((last.picture_less - form.picture_less).abs() <= 1.01 && (last.body - form.body).abs() <= 1.01);
            }
            last = Some(form);
        }
        assert!(last.is_some_and(|form| form.picture_less == 0.0));
        // Small: under the least layout in either direction.
        assert!(small(egui::vec2(1232.0, 600.0)) && small(egui::vec2(951.0, 900.0)));
        assert!(!small(egui::vec2(1100.0, 700.0)) && !small(egui::vec2(1366.0, 768.0)));
    }

    /// An edge held at 1100 or 700 and moved a point to and fro keeps one form; moved clearly
    /// past it, the form changes, each way.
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
